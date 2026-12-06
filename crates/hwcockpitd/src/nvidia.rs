// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! NVIDIA graphics cards as a backend (ADR-0041).
//!
//! Two halves under one prefix, `gpu/nvidia` (ADR-0175). The readings are
//! [`NvidiaBackend`], a sampled source: a call into the driver can hang, and a
//! hang on a sampler thread holds nothing else up (ADR-0060). The coolers are
//! [`NvidiaCoolers`] (`nvidia/coolers.rs`), on the writable side, written by a
//! thread of their own (`nvidia/writer.rs`) - and shut: no cooler is taken over
//! until a proof has passed on its card's model, but by that proof run
//! (ADR-0177, ADR-0188); until then they hand back a state an earlier run of
//! this boot left. The sampled half says its controls are written apart, so the
//! two may share the prefix.
//!
//! One backend for every card rather than one each, because a single
//! [`Nvidia`] holds the library open and the handles with it - shared by the
//! two halves. The cards are numbered as NVAPI enumerated them:
//! `gpu/nvidia/0/...`.
//!
//! # Why the cooler is a control and not a reading
//!
//! Its level is a percentage, so a sensor would have carried it. But the
//! bounds belong with it - this build's validation card will not go below
//! thirty percent, and a curve that asks for less is raised by the card
//! without saying so (F-031). [`ControlDescriptor`] is the only shape that
//! carries a minimum duty, whether standstill is the card's to decide, and
//! the tachometer that belongs to it. So the cooler is offered as a control
//! that says `writable: false`, and the bounds arrive with it rather than as
//! three sensors nobody can relate to one another.
//!
//! [`ControlDescriptor`]: hwcockpit_engine::backend::ControlDescriptor
//!
//! # Why a card reports no limit of its own
//!
//! Each thermal sensor arrives with a range beside its reading
//! (`Thermal::lowest` and `Thermal::highest` in
//! `crates/hwcockpit-hw/src/gpu/nvapi.rs`, NVAPI's `DefaultMinTemp` and
//! `DefaultMaxTemp`). The backend read the upper end as the card's own
//! maximum once and handed it to the check of a configuration (ADR-0109).
//! ADR-0121 stopped that: the one card measured answers -40 to 127, which is
//! no statement about that card, and the warning held its curves to 117 °C
//! and named the device as the source.
//!
//! The porting source does not take the field as a limit either:
//! `LibreHardwareMonitorLib/Hardware/Gpu/NvidiaGpu.cs` (0.9.6) sets a
//! temperature sensor's value from `CurrentTemp` alone (lines 609-617) and
//! mentions `DefaultMaxTemp` only where it writes its report (lines
//! 1062-1068).
//!
//! So this backend takes the target and the reading from a sensor and nothing
//! else. The range is still printed by the hardware report and at start, where
//! it is a reading and not a rule (`say_thermal` in `nvapi.rs`). A card's limit
//! comes from its driver through Windows instead (ADR-0215): the temperature
//! before damage and the one where throttling begins, which
//! `D3DKMT_ADAPTER_PERFDATACAPS` states for the card it was matched to
//! (`limits` of its `Description`), carried in `system.info`
//! ([`NvidiaBackend::describe`]). Where the card was not matched or its driver
//! says nought, a curve on its temperature is held to the fixed value ADR-0109
//! assumes (`Kind::assumed` in `crates/hwcockpit-config/src/validate/heat.rs`).
//!
//! # Beyond the temperature (ADR-0161)
//!
//! A card shows on the graphics page what the graphics in a processor show,
//! from two sources:
//!
//! - **NVAPI**: the core's and the memory's clock, the size of the card's own
//!   memory, the core's voltage, and a second temperature, the hot spot.
//! - **The graphics kernel's statistics** ([`Adapter`]): the engines, their
//!   load and the highest of them, and the memory resident - read as for the
//!   processor's graphics, so that a load means the same on every unit, and
//!   still read should NVAPI stop answering after a driver update.
//!
//! What answered when the backend opened is what it offers, as for the
//! temperatures. Measured on the test machine's GeForce GT 1030 with
//! `probe-nvapi` (2026-10-17): everything but a power, which that card does
//! not report.
//!
//! **Which of Windows' adapters a card is** is forced where there is one of
//! each; otherwise it is the adapter on the card's PCI bus, where every card is
//! found so (ADR-0228); otherwise the adapter whose device instance carries the
//! card's PCI subsystem, where exactly one does and no second card shares it
//! ([`matched`]). A card that cannot be matched gets no kernel values - one
//! card's load under another's name would be worse than none (ADR-0161, 5.1).
//!
//! # A fan the tachometer does not measure (2026-10-21)
//!
//! A GeForce GTX 1650 refuses `GetCoolerSettings` (-104) and its tachometer
//! measures nothing, and it has fans. Where the tachometer gives nothing
//! when the backend opens, the card's coolers are asked through the newer
//! interface, `ClientFanCoolersGetStatus` ([`cooler_fans_of`]): each cooler
//! it reports is a speed sensor, `fan/<n>`, read every pass by its cooler's
//! id, and marked "from tables" ([`Found::trust`]). Only the speed: no level
//! of an NVIDIA cooler is a reading. A card whose tachometer answers, and the
//! passive GT 1030, which refuses the newer interface, are read as before.
//!
//! # Written through the newer interface wherever it answers (ADR-0188)
//!
//! A card whose `ClientFanCoolersGetControl` and `ClientFanCoolersGetStatus`
//! both answer with a cooler is written through the newer interface,
//! whatever `GetCoolerSettings` says ([`interface_of`]); its coolers are
//! offered from its control table, one per entry the status reports too,
//! the status's minimum their lower limit and the fan of the same id their
//! speed sensor ([`coolers_of`]). Every other card keeps `SetCoolerLevels`
//! and the controls `GetCoolerSettings` gives, as before. Either way a
//! cooler is `writable: false` until a proof has passed on its card's model
//! (ADR-0177); the proof is offered for the coolers of the newer interface
//! ([`Models`]), measured by their own fans' speed.

// The cards' coolers on the writable side, the writer that writes them
// (ADR-0175), and its table of the newer interface (ADR-0188).
mod coolers;
mod table;
mod writer;

pub(crate) use coolers::NvidiaCoolers;
#[cfg(test)]
pub(crate) use coolers::Saved;
use writer::Interface;

use std::sync::{Arc, PoisonError, RwLock};

use crate::proven::Proven;

use crate::graphics::{Found, GraphicsClass};
use crate::slots::{Anchored, Anchors, places};
use hwcockpit_config::{Anchor, Places};
use hwcockpit_engine::backend::{
    BackendError, Inventory, Readings, SensorDescriptor, SensorSource,
};
use hwcockpit_engine::model::{ControlId, SensorId, SensorKind, SensorValue};
use hwcockpit_hw::gpu::d3dkmt::Located;
use hwcockpit_hw::gpu::nvapi::{Cards, Coolers, FanCooler, Memory, Nvidia, Thermal};
use hwcockpit_hw::gpu::{Adapter, Load};
use hwcockpit_ipc::{GraphicsInfo, GraphicsSensors, SourceTrust};
use tracing::{debug, info, warn};

/// Prefix of this backend's identifiers.
const PREFIX: &str = "gpu/nvidia";

/// What the identifier of every cooler of an NVIDIA card begins with.
pub(crate) const COOLERS: &str = "gpu/nvidia/";

/// The NVIDIA cards as one of the graphics classes (ADR-0178): the one class
/// with a writable side, its coolers.
pub(crate) struct Class;

impl GraphicsClass for Class {
    fn section(&self) -> &'static str {
        "gpu_nvidia"
    }

    fn stored<'c>(&self, places: &'c Places) -> &'c Vec<Anchor> {
        &places.gpu_nvidia
    }

    fn stored_mut<'c>(&self, places: &'c mut Places) -> &'c mut Vec<Anchor> {
        &mut places.gpu_nvidia
    }

    fn anchors<'a>(&self, anchored: &'a Anchored) -> &'a Anchors {
        &anchored.gpu_nvidia
    }

    fn open(&self, _driver_usable: bool, anchors: &Anchors) -> Option<Box<dyn Found>> {
        opened_with(anchors, NvidiaBackend::open).map(|cards| Box::new(cards) as Box<dyn Found>)
    }

    fn report_at_start(&self) {
        report_nvapi();
    }

    fn report(&self) -> Option<fn(&mut String)> {
        Some(crate::diagnose::write_graphics)
    }
}

/// The cards found: their readings a sampled source whose controls are written
/// apart, so it shares its prefix with the coolers on the writable side
/// (ADR-0175; `controls_written_apart`).
impl Found for NvidiaBackend {
    fn describe(&self) -> Vec<GraphicsInfo> {
        Self::describe(self)
    }

    /// The cards' coolers, on the writable side and after the mainboard's
    /// outputs - the order the window has drawn them in since they were offered
    /// by the sampled half, whose controls the merged inventory put after the
    /// writable side's (`control::merged`). Written by a thread of their own,
    /// never under the lock, and shut: none is taken over before a proof has
    /// passed on its card's model, but by that proof run (ADR-0175; ADR-0177;
    /// ADR-0188).
    fn written(&self) -> Option<Box<dyn hwcockpit_engine::backend::Backend>> {
        Some(Box::new(self.coolers()))
    }

    fn sampled(self: Box<Self>) -> Vec<Box<dyn SensorSource>> {
        vec![self]
    }

    /// The proofs on this machine, for the coolers it puts on the writable
    /// side: which cards' models are proven, and which cooler a proof run
    /// holds (ADR-0188).
    fn remember(&mut self, proven: &Proven) {
        self.proven = proven.clone();
    }

    /// The coolers a proof run may prove by their card's model.
    fn models(&self) -> Option<Models> {
        Some(self.models.clone())
    }

    /// The cards that cannot be told apart from another (ADR-0228).
    fn unassigned(&self) -> Vec<String> {
        self.cards
            .iter()
            .filter(|card| card.unassigned)
            .map(|card| format!("{PREFIX}/{}", card.slot))
            .collect()
    }

    /// The fans read through the newer coolers' interface carry "from
    /// tables": its layout is the template's, and no card has been seen to
    /// answer it right yet (2026-10-21). A card read by its tachometer
    /// carries nothing, as before.
    fn trust(&self) -> Vec<SourceTrust> {
        self.cards
            .iter()
            .filter(|card| !card.cooler_fans.is_empty())
            .map(|card| SourceTrust {
                prefix: format!("{PREFIX}/{}/fan/", card.slot),
                trust: "from-tables".to_owned(),
            })
            .collect()
    }
}

/// The NVIDIA cards, where there are any (ADR-0041), with the opening handed
/// in: [`NvidiaBackend::open`] at the start, and in a test whatever the
/// machine is to answer.
///
/// No card and no driver is the usual answer and not a problem worth a
/// warning: most machines have no NVIDIA card in them. A driver that is
/// there and refuses is worth one, because then something is wrong that
/// somebody could fix.
pub(crate) fn opened_with(
    anchors: &Anchors,
    open: impl FnOnce(&Anchors) -> Result<Option<NvidiaBackend>, hwcockpit_hw::HwError>,
) -> Option<NvidiaBackend> {
    match open(anchors) {
        Ok(cards) => cards,
        Err(problem) => {
            warn!(problem = %problem, "NVAPI is there and would not answer");
            None
        }
    }
}

/// Says what NVAPI answers here, in the service, in session 0.
///
/// Reads and logs, nothing more. ADR-0041 puts this before the write path:
/// an interface that answers an administrator in a console and stays silent
/// as LocalSystem would otherwise be found by the first attempt to take a
/// fan over, which is the worst moment to find it. The hardware report runs
/// the same probe, so the two lines can be held against each other.
fn report_nvapi() {
    match hwcockpit_hw::gpu::nvapi::probe() {
        Ok(None) => debug!("no NVIDIA driver on this machine"),
        Ok(Some(probe)) => {
            info!(
                interface = probe.interface,
                cards = probe.cards.len(),
                "NVAPI answered in session 0"
            );
            for card in &probe.cards {
                info!(
                    name = card.name,
                    sensors = card.sensors.join("; "),
                    coolers = card.coolers.join("; "),
                    tachometer = card.tachometer,
                    fan_coolers = card.fan_coolers.join("; "),
                    fan_controls = card.fan_controls.join("; "),
                    "NVIDIA card"
                );
            }
        }
        Err(problem) => warn!(problem = %problem, "NVAPI did not answer"),
    }
}

/// What NVAPI calls each thermal target (`NvApi.cs`, `NvThermalTarget`, lines
/// 398-410).
///
/// A target this table does not name is reported under its number rather than
/// guessed at: an unnamed sensor is still a temperature, and calling it
/// "Memory" because it came second would be an invention.
fn target_name(target: i32) -> (String, String) {
    match target {
        1 => ("core".to_owned(), "GPU Core".to_owned()),
        2 => ("memory".to_owned(), "GPU Memory".to_owned()),
        4 => ("power-supply".to_owned(), "GPU Power Supply".to_owned()),
        8 => ("board".to_owned(), "GPU Board".to_owned()),
        9 => ("vcd-board".to_owned(), "GPU VCD Board".to_owned()),
        10 => ("vcd-inlet".to_owned(), "GPU VCD Inlet".to_owned()),
        11 => ("vcd-outlet".to_owned(), "GPU VCD Outlet".to_owned()),
        other => (format!("target-{other}"), format!("GPU Target {other}")),
    }
}

/// A percentage NVAPI reports as a signed integer, as a duty.
///
/// Clamped, because a duty is a percentage: a card answering something
/// outside nought to a hundred is not describing a fan, and the clamp keeps
/// the conversion exact as well - every value in that range is an `i16`, and
/// every `i16` is an `f32` without losing anything.
fn percent(raw: i32) -> f32 {
    f32::from(i16::try_from(raw.clamp(0, 100)).unwrap_or(0))
}

/// What a card's model is called where a proof of it is kept (`crate::proven`,
/// ADR-0175): its PCI device identifier and subsystem, as NVAPI answers them -
/// `nvidia:1F8210DE:3FCA1458`. A model, not a card: nothing in it tells two
/// cards of one model apart.
pub(crate) fn identity_of((device, subsystem): (u32, u32)) -> String {
    format!("nvidia:{device:08X}:{subsystem:08X}")
}

/// Which interface a card is written through (ADR-0188): the newer one wherever
/// `ClientFanCoolersGetControl` and `ClientFanCoolersGetStatus` both answer
/// with a cooler - as the template takes a card's controls from the two
/// together (`NvidiaGpu.cs`, lines 252-278) -, whatever `GetCoolerSettings`
/// says; `SetCoolerLevels` otherwise, as the GT 1030, which refuses the newer
/// interface.
pub(crate) fn interface_of(card: &dyn Coolers, at: usize) -> Interface {
    let table = card.fan_control_table(at).map(|table| table.entries());
    let status = card.fan_coolers(at);
    match (table, status) {
        (Ok(entries), Ok(status)) if !entries.is_empty() && !status.is_empty() => {
            info!(
                card = at,
                coolers = entries.len(),
                "the card's coolers are written through the newer interface (ADR-0188)"
            );
            Interface::Controls(entries.iter().map(|entry| entry.id).collect())
        }
        (table, status) => {
            debug!(
                card = at,
                control = table.err().map(|problem| problem.to_string()),
                status = status.err().map(|problem| problem.to_string()),
                "the card's coolers are written through SetCoolerLevels"
            );
            Interface::Levels
        }
    }
}

/// The NVIDIA coolers a proof run may prove by their card's model
/// (ADR-0188), shared between the readings, which keep each one's level up
/// to date, and the service's protocol, which asks for a proof run's
/// witness, its duty and whether the output waits for it
/// (`crate::ipc::handlers::calibration`).
///
/// The coolers of the newer interface on a card whose model answered: they
/// are measured by their own fans, whose speed the status reports, so the
/// proof can be the measured change of ADR-0014. A card read through
/// `GetCoolerSettings` has none here: a proof by the card's feedback alone
/// is not one (ADR-0177).
#[derive(Debug, Clone, Default)]
pub(crate) struct Models(Arc<RwLock<Vec<Provable>>>);

/// One cooler a proof run may prove.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Provable {
    /// `gpu/nvidia/<slot>/cooler/<n>`.
    pub(crate) control: String,
    /// `gpu/nvidia/<slot>`: what a proof's record names it under.
    pub(crate) prefix: String,
    /// The card's name, as the driver gives it.
    pub(crate) name: String,
    /// The card's model ([`identity_of`]): what a passed proof is kept under.
    pub(crate) identity: String,
    /// The range a level may be in, as the status reported it last.
    pub(crate) lowest: u32,
    pub(crate) highest: u32,
    /// The level the status reported last; `None` before the first read and
    /// while it is refused.
    pub(crate) level: Option<u32>,
}

impl Models {
    /// The cooler `control`, where a proof run may prove it.
    pub(crate) fn of(&self, control: &str) -> Option<Provable> {
        self.read()
            .iter()
            .find(|provable| provable.control == control)
            .cloned()
    }

    /// Every cooler a proof run may prove.
    pub(crate) fn all(&self) -> Vec<Provable> {
        self.read().clone()
    }

    #[cfg(test)]
    pub(crate) fn of_these(provable: Vec<Provable>) -> Self {
        Self(Arc::new(RwLock::new(provable)))
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, Vec<Provable>> {
        self.0.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes in a status a card answered, or - with `None` - its refusal.
    fn heard(&self, prefix: &str, ids: &[(String, u32)], answered: Option<&[FanCooler]>) {
        let mut provable = self.0.write().unwrap_or_else(PoisonError::into_inner);
        for (control, id) in ids {
            let Some(entry) = provable
                .iter_mut()
                .find(|entry| entry.prefix == prefix && entry.control == *control)
            else {
                continue;
            };
            let cooler =
                answered.and_then(|coolers| coolers.iter().find(|cooler| cooler.id == *id));
            entry.level = cooler.map(|cooler| cooler.level);
            if let Some(cooler) = cooler {
                entry.lowest = cooler.lowest;
                entry.highest = cooler.highest;
            }
        }
    }
}

/// One card's sensors and its cooler, settled when the backend opens.
struct Card {
    /// Which card NVAPI calls it.
    ///
    /// For asking NVAPI, and for nothing else. It is the position in an
    /// enumeration that starts afresh every time, so it must not reach an
    /// identifier - [`Card::slot`] is what does.
    at: usize,
    /// Which place it holds in the identifiers, `gpu/nvidia/<slot>`.
    slot: u32,
    /// Whether it cannot be told apart from another card of the machine
    /// (ADR-0228; [`recognised`]): its place is given afresh, and its coolers
    /// are offered and not regulated.
    unassigned: bool,
    /// One sensor per thermal target that answered, with the target it
    /// stands for.
    ///
    /// By target and not by position: the position is NVAPI's order of the
    /// moment, and the identifier was made from the target - a card that
    /// answered in another order after a driver reset would have put one
    /// sensor's degrees under another's name.
    thermals: Vec<(i32, SensorId)>,
    /// The measured speed, where the hardware measures one.
    speed: Option<SensorId>,
    /// The fans read through the newer coolers' interface instead, where
    /// the tachometer measured nothing when the backend opened and that
    /// interface answered ([`cooler_fans_of`]); empty otherwise.
    cooler_fans: Vec<CoolerFan>,
    /// Which interface the card's coolers are written through (ADR-0188).
    interface: Interface,
    /// One control per cooler ([`coolers_of`]).
    coolers: Vec<CardCooler>,
    /// The readings beyond temperature and fan that answered (ADR-0161).
    extras: Vec<ExtraSensor>,
    /// Which further thermal sensors to ask for, as the card accepted them.
    thermal_mask: u32,
    /// The card as Windows' graphics kernel counts it, where it was matched.
    kernel: Option<Adapter>,
    /// Whether the kernel's statistics failed the last read, so that it is
    /// said once.
    kernel_silent: bool,
}

/// One of a card's readings beyond its temperatures and its fan (ADR-0161).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Extra {
    /// A clock, by NVAPI's public clock id: 0 the graphics, 4 the memory.
    Clock(usize),
    /// The size of the card's own memory.
    DedicatedTotal,
    /// The core's voltage.
    Voltage,
    /// A further thermal sensor, by its place in NVAPI's answer.
    Thermal(usize),
    /// The load of the kernel's engine at this position.
    Engine(usize),
    /// The highest load of any engine (ADR-0024).
    Total,
    /// System memory resident for the card.
    SharedUsed,
    /// System memory it may use.
    SharedTotal,
    /// Its own memory resident.
    DedicatedUsed,
}

/// One fan read through the newer coolers' interface
/// (`ClientFanCoolersGetStatus`), a speed sensor of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CoolerFan {
    /// The card's own number for the cooler: what its reading is found by in
    /// every answer, not its position in it.
    cooler: u32,
    /// `gpu/nvidia/<slot>/fan/<n>`, `<n>` its position when the backend
    /// opened.
    id: SensorId,
    /// "GPU Fan", or "GPU Fan <n + 1>" on a card with more than one.
    name: String,
}

/// One cooler of a card, as a control.
#[derive(Debug, Clone, PartialEq, Eq)]
struct CardCooler {
    /// `gpu/nvidia/<slot>/cooler/<position>`.
    id: ControlId,
    /// Its place on the card, as the writer counts it: its position in
    /// `GetCoolerSettings`' answer, or in the newer interface's control table.
    position: usize,
    /// The lowest a level could be set to when the backend opened.
    lowest: i32,
    /// The highest.
    highest: i32,
    /// Its id in the newer interface's control table, where it is written
    /// through that interface.
    cooler_id: Option<u32>,
    /// The speed sensor that measures it, where one does: the tachometer of
    /// a card read through `GetCoolerSettings`, the fan of the same id of
    /// one written through the newer interface.
    tachometer: Option<SensorId>,
}

/// An [`Extra`] as a sensor.
#[derive(Debug, Clone)]
struct ExtraSensor {
    extra: Extra,
    id: SensorId,
    kind: SensorKind,
    name: String,
}

/// What a card answered in one cycle, for [`extra_value`].
#[derive(Debug, Default)]
struct Answers {
    clocks: Option<Vec<(usize, u32)>>,
    memory: Option<Memory>,
    microvolts: Option<u64>,
    thermals: Option<Vec<i32>>,
    load: Option<Load>,
}

/// The NVIDIA cards of this machine, read through NVAPI.
pub(crate) struct NvidiaBackend {
    /// The cards, shared with their coolers ([`NvidiaBackend::coolers`]):
    /// [`Nvidia`] in the service, made-up cards in a test.
    nvidia: Arc<dyn Cards>,
    cards: Vec<Card>,
    /// Each card's PCI device identifier and subsystem, in NVAPI's order,
    /// where it answered when the backend opened.
    identities: Vec<Option<(u32, u32)>>,
    /// Which cards did not answer the last read, so a card that stops is said
    /// once and not every second.
    silent: Vec<bool>,
    /// When the cards were last enumerated again, after one stopped
    /// answering.
    asked_again: Option<std::time::Instant>,
    /// The proofs on this machine, handed on to the coolers
    /// ([`Found::remember`]); none until the start hands them in.
    proven: Proven,
    /// The coolers a proof run may prove, kept up to date by every read.
    models: Models,
}

/// How long between two attempts to enumerate the cards again.
///
/// A driver reset is over in a few seconds; a card that is gone for good is
/// asked about twice a minute, which costs nothing.
const ASK_AGAIN: std::time::Duration = std::time::Duration::from_secs(30);

impl NvidiaBackend {
    /// Opens NVAPI and settles what each card offers.
    ///
    /// `Ok(None)` where there is nothing to read - no driver, no NVIDIA card.
    /// That is the usual outcome and never an error (AGENTS.md, rule 8).
    ///
    /// What answered when the backend opened is what it offers for the life
    /// of the process. A sensor that appeared later would change the layout,
    /// and a layout that moves costs every curve and every history its column
    /// (the same reason as ADR-0035).
    pub(crate) fn open(anchors: &Anchors) -> Result<Option<Self>, hwcockpit_hw::HwError> {
        Self::open_with(
            anchors,
            || {
                Ok(Nvidia::open()?.map(|nvidia| {
                    let cards: Arc<dyn Cards> = Arc::new(nvidia);
                    cards
                }))
            },
            || hwcockpit_hw::gpu::d3dkmt::instances_of(NVIDIA_VENDOR),
            || Adapter::of_vendor(NVIDIA_VENDOR),
        )
    }

    /// [`Self::open`], with the cards, the device instances of Windows'
    /// NVIDIA adapters with their buses and the adapters themselves handed
    /// in - the seam the tests open made-up cards through. Each is asked at
    /// the point [`Self::open`] asked it.
    pub(crate) fn open_with(
        anchors: &Anchors,
        cards: impl FnOnce() -> Result<Option<Arc<dyn Cards>>, hwcockpit_hw::HwError>,
        instances: impl FnOnce() -> Vec<Located>,
        kernel: impl FnOnce() -> Result<Vec<Adapter>, hwcockpit_hw::HwError>,
    ) -> Result<Option<Self>, hwcockpit_hw::HwError> {
        let Some(nvidia) = cards()? else {
            return Ok(None);
        };
        let identities: Vec<Option<(u32, u32)>> = (0..nvidia.card_count())
            .map(|at| nvidia.identifiers(at).ok())
            .collect();
        // The bus each card sits on, where the driver says (ADR-0228): what
        // tells two cards of one model apart.
        let buses: Vec<Option<u32>> = (0..nvidia.card_count())
            .map(|at| match nvidia.bus(at) {
                Ok(bus) => Some(bus),
                Err(problem) => {
                    debug!(card = at, problem = %problem, "this NVIDIA card's bus is not known");
                    None
                }
            })
            .collect();
        let marks = recognised(&identities, &buses, instances);
        // A card that cannot be told apart from another is not regulated until
        // somebody says which is which (ADR-0228): its coolers are offered, and
        // not taken over.
        let unassigned: Vec<bool> = marks
            .iter()
            .map(|mark| mark.is_none() && marks.len() > 1)
            .collect();
        let (given, table) = places(&marks, &anchors.taken());
        anchors.publish(table);
        let kernels = kernel_adapters(&identities, &buses, kernel);
        let cards = given
            .into_iter()
            .zip(kernels)
            .enumerate()
            .map(|(at, (slot, kernel))| {
                let (extras, thermal_mask) = extras_of(nvidia.as_ref(), at, slot, kernel.as_ref());
                let speed = speed_id(nvidia.as_ref(), at, slot);
                // The newer interface only where the tachometer gave
                // nothing: a card read through it so far stays as it was.
                let cooler_fans = if speed.is_none() {
                    cooler_fans_of(nvidia.as_ref(), at, slot)
                } else {
                    Vec::new()
                };
                let interface = interface_of(nvidia.as_ref(), at);
                let coolers = coolers_of(
                    nvidia.as_ref(),
                    (at, slot),
                    &interface,
                    (speed.as_ref(), &cooler_fans),
                );
                Card {
                    at,
                    slot,
                    unassigned: unassigned.get(at).copied().unwrap_or(false),
                    thermals: thermals_of(nvidia.as_ref(), at, slot),
                    speed,
                    cooler_fans,
                    interface,
                    coolers,
                    extras,
                    thermal_mask,
                    kernel,
                    kernel_silent: false,
                }
            })
            .collect::<Vec<_>>();

        for (card, name) in cards.iter().zip(nvidia.names()) {
            info!(
                card = card.at,
                name,
                temperatures = card.thermals.len(),
                coolers = card.coolers.len(),
                tachometer = card.speed.is_some(),
                fans_from_the_newer_interface = card.cooler_fans.len(),
                further = card.extras.len(),
                kernel = card.kernel.is_some(),
                "NVIDIA card read"
            );
        }
        let silent = vec![false; cards.len()];
        let names = nvidia.names();
        let models = Models(Arc::new(RwLock::new(
            cards
                .iter()
                .filter_map(|card| {
                    let identity = identities.get(card.at).copied().flatten()?;
                    let name = names.get(card.at).cloned().unwrap_or_default();
                    Some(provable_of(card, &name, identity))
                })
                .flatten()
                .collect(),
        )));
        Ok(Some(Self {
            nvidia,
            cards,
            identities,
            silent,
            asked_again: None,
            proven: Proven::default(),
            models,
        }))
    }

    /// The cards' coolers, on the writable side, sharing these cards
    /// (ADR-0175) - offered as this backend offered them until 2026-10-19,
    /// through the interface each card is written through, and shut until a
    /// proof has passed on the card's model (ADR-0177, ADR-0188).
    pub(crate) fn coolers(&self) -> NvidiaCoolers {
        self.coolers_every(std::time::Duration::from_millis(u64::from(
            hwcockpit_config::DEFAULT_CYCLE_MS,
        )))
    }

    /// [`NvidiaBackend::coolers`], their writer reading every `cycle` - a
    /// test's milliseconds, the service's cycle.
    pub(crate) fn coolers_every(&self, cycle: std::time::Duration) -> NvidiaCoolers {
        let offered = self
            .cards
            .iter()
            .flat_map(|card| {
                card.coolers.iter().map(|cooler| coolers::Offered {
                    unassigned: card.unassigned,
                    id: cooler.id.clone(),
                    place: writer::Place {
                        card: card.at,
                        cooler: cooler.position,
                    },
                    lowest: cooler.lowest,
                    tachometer: cooler.tachometer.clone(),
                })
            })
            .collect();
        let card: Arc<dyn Coolers> = Arc::clone(&self.nvidia) as Arc<dyn Coolers>;
        let mut interfaces = vec![Interface::Levels; self.nvidia.card_count()];
        for card in &self.cards {
            if let Some(interface) = interfaces.get_mut(card.at) {
                interface.clone_from(&card.interface);
            }
        }
        NvidiaCoolers::new(
            card,
            coolers::Opened {
                identities: self.identities.clone(),
                interfaces,
            },
            offered,
            cycle,
            self.proven.clone(),
        )
    }
}

/// The coolers of a card written through the newer interface, as a proof
/// run may prove them (ADR-0188); none for a card written through
/// `SetCoolerLevels`, and none without a speed sensor to measure them by.
fn provable_of(card: &Card, name: &str, identity: (u32, u32)) -> Vec<Provable> {
    if !matches!(card.interface, Interface::Controls(_)) {
        return Vec::new();
    }
    card.coolers
        .iter()
        .filter(|cooler| cooler.tachometer.is_some())
        .map(|cooler| Provable {
            control: cooler.id.as_str().to_owned(),
            prefix: format!("{PREFIX}/{}", card.slot),
            name: name.to_owned(),
            identity: identity_of(identity),
            lowest: u32::try_from(cooler.lowest).unwrap_or(0),
            highest: u32::try_from(cooler.highest).unwrap_or(100),
            level: None,
        })
        .collect()
}

impl NvidiaBackend {
    /// The cards as `system.info` describes them.
    ///
    /// The load, the engines and the memory resident where the card was
    /// matched to one of Windows' adapters, the rest from NVAPI (ADR-0161).
    /// What did not answer stays empty rather than being filled with
    /// something that resembles it - the power, on the cards measured so far,
    /// and the power module, which is the processor's.
    pub(crate) fn describe(&self) -> Vec<GraphicsInfo> {
        self.cards
            .iter()
            .zip(self.nvidia.names())
            .map(|(card, name)| {
                let id_of = |wanted: Extra| card.extra_id(wanted);
                GraphicsInfo {
                    vendor: "nvidia".to_owned(),
                    name,
                    integrated: false,
                    // From Windows' description where the card was matched to
                    // one; an empty field says it is not known, a guess would
                    // not.
                    pci: card.kernel.as_ref().and_then(|adapter| {
                        let description = adapter.description();
                        description
                            .vendor_id
                            .zip(description.device_id)
                            .map(|(vendor, device)| format!("{vendor:04X}:{device:04X}"))
                    }),
                    prefix: format!("{PREFIX}/{}", card.slot),
                    sensors: GraphicsSensors {
                        total: id_of(Extra::Total),
                        engines: card
                            .extras
                            .iter()
                            .filter(|sensor| matches!(sensor.extra, Extra::Engine(_)))
                            .map(|sensor| sensor.id.as_str().to_owned())
                            .collect(),
                        shared_used: id_of(Extra::SharedUsed),
                        shared_total: id_of(Extra::SharedTotal),
                        dedicated_used: id_of(Extra::DedicatedUsed),
                        dedicated_total: id_of(Extra::DedicatedTotal),
                        power: None,
                        clock: id_of(Extra::Clock(0)),
                        temperature: card.headline().map(|id| id.as_str().to_owned()),
                        voltage: id_of(Extra::Voltage),
                        // The tachometer, else the first fan of the newer
                        // interface.
                        fan_speed: card
                            .speed
                            .as_ref()
                            .or_else(|| card.cooler_fans.first().map(|fan| &fan.id))
                            .map(|id| id.as_str().to_owned()),
                    },
                    power_module: None,
                    library: Some("nvapi64.dll".to_owned()),
                    // What the driver says through Windows (ADR-0215), where
                    // the card was matched - not NVAPI's range, which is the
                    // sensor's (ADR-0121).
                    throttle_celsius: card
                        .kernel
                        .as_ref()
                        .and_then(|adapter| adapter.description().limits.throttle_celsius()),
                    highest_celsius: card
                        .kernel
                        .as_ref()
                        .and_then(|adapter| adapter.description().limits.highest_celsius()),
                }
            })
            .collect()
    }
}

impl Card {
    /// The temperature the card is built round.
    ///
    /// The core where the card names one, otherwise the first that answered.
    /// A card with several sensors has one that stands for it, and which it
    /// is should not depend on the order they arrived in.
    fn headline(&self) -> Option<&SensorId> {
        self.thermals
            .iter()
            .map(|(_, id)| id)
            .find(|id| id.as_str().ends_with("/temp/core"))
            .or_else(|| self.thermals.first().map(|(_, id)| id))
    }

    /// The identifier of one of the further readings, where it answered.
    fn extra_id(&self, wanted: Extra) -> Option<String> {
        self.extras
            .iter()
            .find(|sensor| sensor.extra == wanted)
            .map(|sensor| sensor.id.as_str().to_owned())
    }

    /// Whether any further reading needs this answer.
    fn wants(&self, needs: impl Fn(Extra) -> bool) -> bool {
        self.extras.iter().any(|sensor| needs(sensor.extra))
    }
}

/// Which of Windows' NVIDIA adapters each card is, in NVAPI's order
/// (ADR-0161, 5.1), by the cards' buses and identifiers.
fn kernel_adapters(
    identities: &[Option<(u32, u32)>],
    buses: &[Option<u32>],
    kernel: impl FnOnce() -> Result<Vec<Adapter>, hwcockpit_hw::HwError>,
) -> Vec<Option<Adapter>> {
    let cards = identities.len();
    let mut adapters: Vec<Option<Adapter>> = match kernel() {
        Ok(found) => found.into_iter().map(Some).collect(),
        Err(problem) => {
            warn!(problem = %problem, "the graphics kernel lists no adapters: no engines for NVIDIA cards");
            return (0..cards).map(|_| None).collect();
        }
    };
    let subsystems: Vec<Option<u32>> = identities
        .iter()
        .map(|identity| identity.map(|(_, subsystem)| subsystem))
        .collect();
    let instances: Vec<Located> = adapters
        .iter()
        .flatten()
        .map(|adapter| Located {
            instance: adapter.description().instance.clone(),
            bus: adapter.description().bus,
        })
        .collect();
    let chosen = matched(&subsystems, buses, &instances);
    for (at, choice) in chosen.iter().enumerate() {
        if choice.is_none() {
            info!(
                card = at,
                adapters = instances.len(),
                "this NVIDIA card is not matched to one of Windows' adapters: no engines, no load (ADR-0161)"
            );
        }
    }
    chosen
        .into_iter()
        .map(|choice| choice.and_then(|index| adapters.get_mut(index).and_then(Option::take)))
        .collect()
}

/// The adapter each card is, by position in `instances`.
///
/// One card and one adapter: that one, as [`recognised`] has it. Otherwise by
/// the bus, where every card is found so ([`by_bus`], ADR-0228). Otherwise the
/// one whose device instance carries the card's subsystem after `SUBSYS_` -
/// only where exactly one does, and no other card has the same subsystem: two
/// cards of one model on one machine cannot be told apart this way, and are
/// left unmatched rather than guessed.
fn matched(
    subsystems: &[Option<u32>],
    buses: &[Option<u32>],
    instances: &[Located],
) -> Vec<Option<usize>> {
    if subsystems.len() == 1 && instances.len() == 1 {
        return vec![Some(0)];
    }
    if let Some(chosen) = by_bus(subsystems, buses, instances) {
        return chosen;
    }
    subsystems
        .iter()
        .map(|subsystem| {
            let subsystem = (*subsystem)?;
            let alike = subsystems
                .iter()
                .filter(|other| **other == Some(subsystem))
                .count();
            if alike != 1 {
                return None;
            }
            let mark = format!("SUBSYS_{subsystem:08X}");
            let mut found = instances
                .iter()
                .enumerate()
                .filter(|(_, adapter)| adapter.instance.to_ascii_uppercase().contains(&mark));
            let (first, _) = found.next()?;
            found.next().is_none().then_some(first)
        })
        .collect()
}

/// Every card matched to the adapter on its PCI bus, or none (ADR-0228): the
/// bus NVAPI names for a card (`NvAPI_GPU_GetBusId`) and the one the graphics
/// kernel names for an adapter (`D3DKMT_ADAPTERADDRESS`) are the same number,
/// the bus the card sits in - which two cards of one model do not share.
///
/// All or nothing: where one card's bus is not known, or is on no adapter,
/// or on two, or another card's as well, the cards are matched as before
/// and two of one model stay unmatched. Where the card's subsystem is known
/// and the adapter's instance names one, the two must agree, so that a bus
/// read some other way never puts one model's card on another's adapter.
fn by_bus(
    subsystems: &[Option<u32>],
    buses: &[Option<u32>],
    instances: &[Located],
) -> Option<Vec<Option<usize>>> {
    if buses.is_empty() || buses.len() != subsystems.len() {
        return None;
    }
    let mut chosen = Vec::with_capacity(buses.len());
    for (bus, subsystem) in buses.iter().zip(subsystems) {
        let bus = (*bus)?;
        let mut found = instances
            .iter()
            .enumerate()
            .filter(|(_, adapter)| adapter.bus == Some(bus));
        let (at, adapter) = found.next()?;
        if found.next().is_some() || chosen.contains(&Some(at)) {
            return None;
        }
        if let Some(subsystem) = subsystem {
            let named = adapter.instance.to_ascii_uppercase();
            if named.contains("SUBSYS_") && !named.contains(&format!("SUBSYS_{subsystem:08X}")) {
                return None;
            }
        }
        chosen.push(Some(at));
    }
    Some(chosen)
}

/// Where the hot spot stands among the further thermal sensors, by the
/// card's name, as the template reads them (`NvidiaGpu.cs`, lines 620-651):
/// the second for every card but a GeForce RTX 50, where the second is the
/// core's and the template shows no hot spot.
fn hot_spot_index(name: &str) -> Option<usize> {
    let series_50 = name
        .to_ascii_uppercase()
        .starts_with("NVIDIA GEFORCE RTX 50");
    (!series_50).then_some(1)
}

/// The readings beyond temperature and fan that the card answers, and the
/// mask its further thermal sensors are asked with.
fn extras_of(
    nvidia: &dyn Cards,
    at: usize,
    slot: u32,
    kernel: Option<&Adapter>,
) -> (Vec<ExtraSensor>, u32) {
    let mut extras = Vec::new();
    let mut add = |extra: Extra, path: &str, kind: SensorKind, name: &str| {
        if let Ok(id) = SensorId::new(format!("{PREFIX}/{slot}/{path}")) {
            extras.push(ExtraSensor {
                extra,
                id,
                kind,
                name: name.to_owned(),
            });
        }
    };

    // The same identifiers and names as the processor's graphics
    // (`crates/hwcockpitd/src/gpu.rs`).
    if let Some(adapter) = kernel {
        add(Extra::Total, "load/total", SensorKind::Load, "GPU Load");
        for (index, engine) in adapter.engines().iter().enumerate() {
            add(
                Extra::Engine(index),
                &format!("load/{}", engine.slug),
                SensorKind::Load,
                &format!("GPU {}", engine.name),
            );
        }
        add(
            Extra::SharedUsed,
            "data/shared-used",
            SensorKind::Data,
            "GPU Shared Memory Used",
        );
        add(
            Extra::SharedTotal,
            "data/shared-total",
            SensorKind::Data,
            "GPU Shared Memory Total",
        );
        if adapter.description().dedicated {
            add(
                Extra::DedicatedUsed,
                "data/dedicated-used",
                SensorKind::Data,
                "GPU Dedicated Memory Used",
            );
        }
    }

    match nvidia.memory(at) {
        Ok(memory) if memory.dedicated > 0 => add(
            Extra::DedicatedTotal,
            "data/dedicated-total",
            SensorKind::Data,
            "GPU Dedicated Memory Total",
        ),
        Ok(_) => {}
        Err(problem) => info!(card = at, problem = %problem, "no memory size from this card"),
    }
    match nvidia.clocks(at) {
        Ok((_, domains)) => {
            for (clock, _) in domains {
                match clock {
                    0 => add(Extra::Clock(0), "clock/core", SensorKind::Clock, "GPU Core"),
                    4 => add(
                        Extra::Clock(4),
                        "clock/memory",
                        SensorKind::Clock,
                        "GPU Memory Clock",
                    ),
                    _ => {}
                }
            }
        }
        Err(problem) => info!(card = at, problem = %problem, "no clocks from this card"),
    }
    match nvidia.core_microvolts(at) {
        Ok(microvolts) if microvolts > 0 => {
            add(Extra::Voltage, "volt/core", SensorKind::Voltage, "GPU Core");
        }
        Ok(_) => {}
        Err(problem) => info!(card = at, problem = %problem, "no core voltage from this card"),
    }
    let mask = match nvidia.thermal_mask(at) {
        Ok(mask) => mask,
        Err(problem) => {
            info!(card = at, problem = %problem, "no further thermal sensors on this card");
            0
        }
    };
    let name = nvidia.card_name(at).unwrap_or_default();
    if let Some(index) = hot_spot_index(&name)
        && mask & (1u32 << index) != 0
    {
        add(
            Extra::Thermal(index),
            "temp/hotspot",
            SensorKind::Temperature,
            "GPU Hot Spot",
        );
    }
    (extras, mask)
}

/// One further reading's value in a cycle's answers; `None` where it did not
/// answer.
fn extra_value(extra: Extra, answers: &Answers) -> Option<f64> {
    #[expect(
        clippy::cast_precision_loss,
        reason = "bytes of graphics memory and microvolts, far inside what an f64 holds exactly"
    )]
    let wide = |value: u64| value as f64;
    let load = answers.load.as_ref();
    match extra {
        // kHz, as the template divides them (`NvidiaGpu.cs`, line 671).
        Extra::Clock(wanted) => answers
            .clocks
            .as_ref()?
            .iter()
            .find(|(clock, _)| *clock == wanted)
            .map(|(_, khz)| f64::from(*khz) / 1000.0),
        Extra::DedicatedTotal => answers.memory.map(|memory| wide(memory.dedicated)),
        Extra::Voltage => answers
            .microvolts
            .map(|microvolts| wide(microvolts) / 1_000_000.0),
        // 1/256 °C (`NvidiaGpu.cs`, lines 640-648).
        Extra::Thermal(index) => answers
            .thermals
            .as_ref()?
            .get(index)
            .map(|raw| f64::from(*raw) / 256.0),
        Extra::Engine(index) => load?.engines.get(index).copied().flatten().map(f64::from),
        Extra::Total => load?.total.map(f64::from),
        Extra::SharedUsed => load.map(|load| wide(load.shared_used)),
        Extra::SharedTotal => load?.shared_total.map(wide),
        Extra::DedicatedUsed => load?.dedicated_used.map(wide),
    }
}

/// The PCI vendor NVIDIA registers its adapters under.
const NVIDIA_VENDOR: u16 = 0x10DE;

/// What each card is recognised by across restarts, in NVAPI's order.
///
/// NVAPI numbers the cards it enumerates and offers nothing that outlives a
/// restart - not without an interface id this project has no source for.
/// Windows, looking at the same cards, has the device instance path,
/// `PCI\VEN_10DE&DEV_….&SUBSYS_…\<instance>`, which carries the PCI vendor,
/// device and subsystem. Its last part is the instance Windows gave the device
/// on its parent bus, not the bus number. The bus number is what both sides
/// name: NVAPI for a card (`NvAPI_GPU_GetBusId`), the graphics kernel for an
/// adapter (`D3DKMT_ADAPTERADDRESS`).
///
/// **So the two lists are reconciled only where the answer is certain:** one
/// card, one NVIDIA adapter - then it is that adapter; or, with several cards,
/// each card on the adapter of its bus, where every card is found so
/// ([`by_bus`], ADR-0228: two cards of one model are told apart); or else a
/// card whose subsystem no other card has and exactly one adapter's instance
/// path carries ([`matched`], ADR-0161, 5.1, and ADR-0228: two cards of
/// different models can be told apart). Then the card keeps its place through a
/// driver update or a rebuild of the machine. The fingerprint is the adapter's
/// instance path either way; the bus says only which card is behind it, asked
/// afresh at every start, so a driver update that numbered the cards anew
/// cannot swap them.
///
/// Where a bus cannot be read or matched, two cards of one model are a guess -
/// so neither gets a fingerprint, and both are given a place afresh each time.
/// Their coolers are not regulated until somebody says which is which
/// (ADR-0228; `unassigned` in [`NvidiaBackend::open_with`]): following
/// `crate::slots`, which gives a drive without a serial number a place afresh
/// for the same reason - there is nothing to recognise it by, and inventing one
/// would put a curve on the wrong card rather than on none. A place afresh is
/// an invented one too, so nothing is driven on it.
fn recognised(
    identities: &[Option<(u32, u32)>],
    buses: &[Option<u32>],
    instances: impl FnOnce() -> Vec<Located>,
) -> Vec<Option<String>> {
    let cards = identities.len();
    let instances = instances();
    let subsystems: Vec<Option<u32>> = identities
        .iter()
        .map(|identity| identity.map(|(_, subsystem)| subsystem))
        .collect();
    let marks: Vec<Option<String>> = if cards == 1 && instances.len() == 1 {
        vec![
            instances
                .first()
                .map(|adapter| hwcockpit_hw::fingerprint::of(adapter.instance.as_bytes())),
        ]
    } else if cards > 1 {
        if by_bus(&subsystems, buses, &instances).is_some() {
            info!(
                cards,
                buses = ?buses,
                "NVIDIA cards matched to Windows' adapters by the bus each sits on (ADR-0228)"
            );
        }
        matched(&subsystems, buses, &instances)
            .into_iter()
            .map(|at| {
                at.and_then(|at| instances.get(at))
                    .map(|adapter| hwcockpit_hw::fingerprint::of(adapter.instance.as_bytes()))
            })
            .collect()
    } else {
        vec![None; cards]
    };
    let unrecognised = marks.iter().filter(|mark| mark.is_none()).count();
    if cards > 1 && unrecognised > 0 {
        info!(
            cards,
            adapters = instances.len(),
            unrecognised,
            "NVIDIA cards that cannot be told apart: their places are not kept across restarts, and their coolers are not regulated (ADR-0228)"
        );
    }
    marks
}

/// One sensor per thermal target that answered: the target and the
/// identifier made from it.
fn thermals_of(nvidia: &dyn Cards, at: usize, slot: u32) -> Vec<(i32, SensorId)> {
    match nvidia.thermals(at) {
        Ok(found) => sensors_of(&found, slot),
        Err(problem) => {
            warn!(card = at, problem = %problem, "no temperature from this card");
            Vec::new()
        }
    }
}

/// What the backend keeps of a card's thermal answer: for each sensor its
/// target and the identifier made from it.
///
/// **The range beside the reading is left where it is** (ADR-0121, and the
/// module's head): `Thermal::highest` is the top of what the sensor reports
/// in, not a limit of the card, so nothing made here carries it. A limit
/// reaches the check of a configuration from Windows alone (ADR-0215).
///
/// Apart from [`thermals_of`] so that a test can hand in what a card
/// answered without a card.
pub(crate) fn sensors_of(answered: &[Thermal], slot: u32) -> Vec<(i32, SensorId)> {
    answered
        .iter()
        .filter_map(|thermal| {
            let (slug, _) = target_name(thermal.target);
            let id = SensorId::new(format!("{PREFIX}/{slot}/temp/{slug}")).ok()?;
            Some((thermal.target, id))
        })
        .collect()
}

/// The speed sensor, only where the hardware measures a speed.
///
/// On a card without a tachometer there is no sensor at all rather than one
/// that reads nothing: a card that cannot measure is not a card whose fan
/// stands still (ADR-0026). It is also the case ADR-0041 decided around -
/// without a measured speed there is no measured proof, and the write path will
/// have to lean on the card's own answer instead.
fn speed_id(nvidia: &dyn Cards, at: usize, slot: u32) -> Option<SensorId> {
    match nvidia.tachometer(at) {
        Ok(Some(_)) => SensorId::new(format!("{PREFIX}/{slot}/fan/0")).ok(),
        Ok(None) => {
            info!(card = at, "this card measures no fan speed (ADR-0041)");
            None
        }
        Err(problem) => {
            warn!(card = at, problem = %problem, "the tachometer refused");
            None
        }
    }
}

/// The fans read through the newer coolers' interface, for a card whose
/// tachometer measured nothing: one speed sensor per cooler
/// `ClientFanCoolersGetStatus` reports when the backend opens, as the
/// template reads them (`NvidiaGpu.cs`, lines 226-250, which asks that
/// interface first and the tachometer after it; here the tachometer keeps
/// the first word, so that no card read so far changes).
///
/// A refusal - `NotSupported` (-104) on the test machine's GT 1030 - or a
/// driver without the call leaves the card as it was: no fan, as before.
/// Only speeds: the level that interface reports is not offered, as no
/// level of an NVIDIA cooler is a reading today (ADR-0041; the cooler is a
/// control, `nvidia/coolers.rs`), and nothing of this interface is written.
fn cooler_fans_of(nvidia: &dyn Cards, at: usize, slot: u32) -> Vec<CoolerFan> {
    match nvidia.fan_coolers(at) {
        Ok(found) => {
            let fans = fans_from(&found, slot);
            if !fans.is_empty() {
                info!(
                    card = at,
                    fans = fans.len(),
                    "the card's fans are read through ClientFanCoolersGetStatus, from tables"
                );
            }
            fans
        }
        Err(problem) => {
            info!(card = at, problem = %problem, "the newer coolers' interface gives no speed either");
            Vec::new()
        }
    }
}

/// One fan per cooler of an answer, named as the template names them -
/// `"GPU Fan"`, and `"GPU Fan <n>"` from one on a card with more than one
/// (`NvidiaGpu.cs`, line 236). The identifier is `fan/<position>`, so a
/// card with one fan has the identifier a tachometer would have given it.
///
/// Apart from [`cooler_fans_of`] so that a test hands in an answer
/// without a card.
pub(crate) fn fans_from(found: &[FanCooler], slot: u32) -> Vec<CoolerFan> {
    let several = found.len() > 1;
    found
        .iter()
        .enumerate()
        .filter_map(|(position, cooler)| {
            let id = SensorId::new(format!("{PREFIX}/{slot}/fan/{position}")).ok()?;
            let name = if several {
                format!("GPU Fan {}", position + 1)
            } else {
                "GPU Fan".to_owned()
            };
            Some(CoolerFan {
                cooler: cooler.id,
                id,
                name,
            })
        })
        .collect()
}

/// A fan's speed among what the newer interface answered, found by its
/// cooler's id; unavailable where that cooler is not in the answer or the
/// answer was refused.
fn rpm_of(fan: &CoolerFan, answered: Option<&[FanCooler]>) -> SensorValue {
    answered
        .and_then(|coolers| coolers.iter().find(|cooler| cooler.id == fan.cooler))
        .map_or_else(SensorValue::unavailable, |cooler| {
            SensorValue::valid(f64::from(cooler.rpm))
        })
}

/// One control per cooler, through the interface the card is written
/// through.
///
/// - **`SetCoolerLevels`:** one per cooler `GetCoolerSettings` reports, by
///   its position, the lowest level its `CurrentMin`; measured by the
///   card's tachometer, where it has one, as before.
/// - **The newer interface** (ADR-0188): one per entry of the control
///   table the status reports as well, by its position in the table - as
///   the template offers them (`NvidiaGpu.cs`, lines 252-278) -, the lowest
///   level the status's minimum (ADR-0041), and measured by the fan of
///   the same cooler id read through the status ([`cooler_fans_of`]). A
///   tachometer is named for none of them: the two interfaces number their
///   coolers each in their own way, and nothing says which one it measures.
fn coolers_of(
    nvidia: &dyn Cards,
    (at, slot): (usize, u32),
    interface: &Interface,
    (speed, fans): (Option<&SensorId>, &[CoolerFan]),
) -> Vec<CardCooler> {
    let id_of = |position: usize| ControlId::new(format!("{PREFIX}/{slot}/cooler/{position}")).ok();
    match interface {
        Interface::Levels => match nvidia.fans(at) {
            Ok(found) => found
                .iter()
                .enumerate()
                .filter_map(|(position, fan)| {
                    Some(CardCooler {
                        id: id_of(position)?,
                        position,
                        lowest: fan.lowest,
                        highest: fan.highest,
                        cooler_id: None,
                        tachometer: speed.cloned(),
                    })
                })
                .collect(),
            Err(problem) => {
                warn!(card = at, problem = %problem, "no cooler from this card");
                Vec::new()
            }
        },
        Interface::Controls(ids) => {
            let status = match nvidia.fan_coolers(at) {
                Ok(status) => status,
                Err(problem) => {
                    warn!(card = at, problem = %problem, "no cooler status from this card");
                    return Vec::new();
                }
            };
            let signed = |value: u32| i32::try_from(value).unwrap_or(i32::MAX);
            ids.iter()
                .enumerate()
                .filter_map(|(position, cooler_id)| {
                    let cooler = status.iter().find(|cooler| cooler.id == *cooler_id)?;
                    Some(CardCooler {
                        id: id_of(position)?,
                        position,
                        lowest: signed(cooler.lowest),
                        highest: signed(cooler.highest),
                        cooler_id: Some(*cooler_id),
                        tachometer: fans
                            .iter()
                            .find(|fan| fan.cooler == *cooler_id)
                            .map(|fan| fan.id.clone()),
                    })
                })
                .collect()
        }
    }
}

/// Reading only, and that is not a placeholder.
///
/// The coolers are the other half's, [`NvidiaCoolers`], on the writable side
/// under the same prefix (ADR-0175): this half offers no control and says its
/// controls are written apart. So nothing here pretends to write - which is
/// said by the trait this implements rather than by a `write` that refuses.
impl SensorSource for NvidiaBackend {
    fn id(&self) -> &str {
        PREFIX
    }

    fn enumerate(&mut self) -> Result<Inventory, BackendError> {
        let mut sensors = Vec::new();

        for card in &self.cards {
            // Named from the target the identifier was made from, without
            // asking the card again.
            for (target, id) in &card.thermals {
                let (_, name) = target_name(*target);
                sensors.push(SensorDescriptor {
                    wiring: None,
                    id: id.clone(),
                    kind: SensorKind::Temperature,
                    name,
                });
            }
            if let Some(id) = &card.speed {
                sensors.push(SensorDescriptor {
                    wiring: None,
                    id: id.clone(),
                    kind: SensorKind::Speed,
                    name: "GPU Fan".to_owned(),
                });
            }
            for fan in &card.cooler_fans {
                sensors.push(SensorDescriptor {
                    wiring: None,
                    id: fan.id.clone(),
                    kind: SensorKind::Speed,
                    name: fan.name.clone(),
                });
            }
            for sensor in &card.extras {
                sensors.push(SensorDescriptor {
                    wiring: None,
                    id: sensor.id.clone(),
                    kind: sensor.kind,
                    name: sensor.name.clone(),
                });
            }
        }

        // The coolers are offered by the other half (`coolers`).
        Ok(Inventory {
            sensors,
            controls: Vec::new(),
        })
    }

    /// Yes: the coolers are written apart, by [`NvidiaCoolers`] under the same
    /// prefix on the writable side (ADR-0175).
    fn controls_written_apart(&self) -> bool {
        true
    }

    fn read(&mut self, out: &mut Readings) -> Result<(), BackendError> {
        let mut answered = 0_usize;
        for (card, silent) in self.cards.iter_mut().zip(self.silent.iter_mut()) {
            // A card that stopped answering leaves its sensors unavailable
            // rather than absent: the engine has to notice the failure, and a
            // missing reading is not a cool card. And it is said, once, when it
            // stops and when it answers again: `unwrap_or_default` used to make
            // every refusal an empty answer nobody heard of.
            let mut heard = false;
            let thermals = match self.nvidia.thermals(card.at) {
                Ok(thermals) => {
                    if std::mem::replace(silent, false) {
                        info!(card = card.at, "the card answers again");
                    }
                    heard = true;
                    thermals
                }
                Err(problem) => {
                    if !std::mem::replace(silent, true) {
                        // Every card refuses while the machine goes to sleep
                        // (status -220 on the test machine's GT 1030): the
                        // sleep, not a fault.
                        if crate::machine::going_to_sleep() {
                            info!(card = card.at, problem = %problem, "the card stopped answering - the machine is going to sleep");
                        } else {
                            warn!(card = card.at, problem = %problem, "the card stopped answering");
                        }
                    }
                    Vec::new()
                }
            };
            for (target, id) in &card.thermals {
                out.set(id.clone(), value_of(*target, &thermals));
            }

            if let Some(id) = &card.speed {
                let value = match self.nvidia.tachometer(card.at) {
                    Ok(Some(rpm)) => SensorValue::valid(f64::from(rpm)),
                    Ok(None) | Err(_) => SensorValue::unavailable(),
                };
                out.set(id.clone(), value);
            }

            // The newer interface's status: each fan's speed, and each
            // cooler's level, for a proof run that asks where it stands
            // (ADR-0188).
            let controls: Vec<(String, u32)> = card
                .coolers
                .iter()
                .filter_map(|cooler| Some((cooler.id.as_str().to_owned(), cooler.cooler_id?)))
                .collect();
            if !card.cooler_fans.is_empty() || !controls.is_empty() {
                let answered = self.nvidia.fan_coolers(card.at).ok();
                for fan in &card.cooler_fans {
                    out.set(fan.id.clone(), rpm_of(fan, answered.as_deref()));
                }
                self.models.heard(
                    &format!("{PREFIX}/{}", card.slot),
                    &controls,
                    answered.as_deref(),
                );
            }

            let answers = further(self.nvidia.as_ref(), card);
            // The kernel's statistics answer when NVAPI does not (ADR-0161):
            // a card whose load is still read is not a card that stopped.
            heard |= answers.load.is_some();
            for sensor in &card.extras {
                let value = extra_value(sensor.extra, &answers)
                    .filter(|value| value.is_finite())
                    .map_or_else(SensorValue::unavailable, SensorValue::valid);
                out.set(sensor.id.clone(), value);
            }
            if heard {
                answered += 1;
            }
        }

        if self.silent.iter().any(|silent| *silent) {
            self.ask_again();
        }
        // All of them silent is the backend failing, and said as one; some of
        // them is a card each, said above.
        if answered == 0 && !self.cards.is_empty() {
            return Err(BackendError::Access("no NVIDIA card answers".to_owned()));
        }
        Ok(())
    }
}

/// Asks a card what its further readings need, and nothing they do not.
fn further(nvidia: &dyn Cards, card: &mut Card) -> Answers {
    let at = card.at;
    let load = match card.kernel.as_mut().map(Adapter::read) {
        Some(Ok(load)) => {
            if std::mem::replace(&mut card.kernel_silent, false) {
                info!(card = at, "the graphics kernel answers again for this card");
            }
            Some(load)
        }
        Some(Err(problem)) => {
            if !std::mem::replace(&mut card.kernel_silent, true) {
                warn!(card = at, problem = %problem, "the graphics kernel stopped answering for this card");
            }
            None
        }
        None => None,
    };
    let card = &*card;
    Answers {
        clocks: card
            .wants(|extra| matches!(extra, Extra::Clock(_)))
            .then(|| nvidia.clocks(at).ok().map(|(_, domains)| domains))
            .flatten(),
        memory: card
            .wants(|extra| extra == Extra::DedicatedTotal)
            .then(|| nvidia.memory(at).ok())
            .flatten(),
        microvolts: card
            .wants(|extra| extra == Extra::Voltage)
            .then(|| nvidia.core_microvolts(at).ok())
            .flatten(),
        thermals: card
            .wants(|extra| matches!(extra, Extra::Thermal(_)))
            .then(|| nvidia.thermal_sensors(at, card.thermal_mask).ok())
            .flatten(),
        load,
    }
}

/// The reading of the sensor for `target` among what a card answered, by target
/// and not by position.
fn value_of(target: i32, answered: &[Thermal]) -> SensorValue {
    answered
        .iter()
        .find(|thermal| thermal.target == target)
        .map_or_else(SensorValue::unavailable, |thermal| {
            SensorValue::valid(f64::from(thermal.celsius))
        })
}

impl NvidiaBackend {
    /// Enumerates the cards again, at most every [`ASK_AGAIN`], so that handles
    /// a driver reset left invalid are replaced.
    fn ask_again(&mut self) {
        let now = std::time::Instant::now();
        if self
            .asked_again
            .is_some_and(|before| now.saturating_duration_since(before) < ASK_AGAIN)
        {
            return;
        }
        self.asked_again = Some(now);
        match self.nvidia.enumerate_again() {
            Ok(true) => info!("the NVIDIA cards were enumerated again"),
            Ok(false) => warn!(
                "the NVIDIA cards are not the ones this run started with - their readings stay \
                 unavailable until the service starts again"
            ),
            Err(problem) => {
                warn!(problem = %problem, "the NVIDIA cards could not be enumerated again");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each sensor reads its own target, whatever order the card answers in,
    /// and a target that did not answer is unavailable.
    #[test]
    fn a_sensor_reads_its_own_target() {
        let at = |target: i32, celsius: i32| Thermal {
            target,
            controller: 1,
            celsius,
            lowest: 0,
            highest: 127,
        };
        // Memory first, then the core: the other way round from when the
        // identifiers were made.
        let answered = [at(2, 70), at(1, 55)];
        assert_eq!(value_of(1, &answered).as_valid(), Some(55.0));
        assert_eq!(value_of(2, &answered).as_valid(), Some(70.0));
        assert_eq!(value_of(4, &answered).as_valid(), None, "not answered");
    }

    /// The named targets are the ones NVAPI names, and nothing else is
    /// invented.
    ///
    /// The table comes from `NvApi.cs`, `NvThermalTarget`, lines 398-410. A
    /// number outside it is reported as the number: an unnamed sensor is
    /// still a temperature, and calling it "Memory" because it arrived
    /// second would be a claim about the card.
    #[test]
    fn a_target_nobody_named_keeps_its_number() {
        assert_eq!(target_name(1).0, "core");
        assert_eq!(target_name(2).1, "GPU Memory");
        assert_eq!(target_name(11).0, "vcd-outlet");

        let (slug, name) = target_name(7);
        assert_eq!(slug, "target-7", "not a guess at what seven might be");
        assert_eq!(name, "GPU Target 7");
    }

    /// A bound outside nought to a hundred is not a duty.
    ///
    /// The validation card answers thirty as its lowest, which is the case
    /// this exists for (F-031). A card answering something else is not
    /// describing a fan, and a duty outside the range would be carried into
    /// the curve editor as an unreachable zone of a shape nobody drew.
    #[test]
    fn a_bound_that_is_not_a_percentage_is_brought_into_range() {
        assert!((percent(30) - 30.0).abs() < f32::EPSILON, "the real card");
        assert!((percent(100) - 100.0).abs() < f32::EPSILON);
        assert!((percent(-5) - 0.0).abs() < f32::EPSILON);
        assert!((percent(4000) - 100.0).abs() < f32::EPSILON);
    }

    fn instance(subsystem: &str) -> Located {
        Located::unplaced(format!(
            "PCI\\VEN_10DE&DEV_1D01&SUBSYS_{subsystem}&REV_A1\\4&1A2B3C4D&0&0008"
        ))
    }

    fn on_bus(subsystem: &str, bus: u32) -> Located {
        Located {
            bus: Some(bus),
            ..instance(subsystem)
        }
    }

    /// One card and one adapter are each other's, whatever NVAPI says of
    /// the subsystem - the test machine's case (ADR-0161, 5.1).
    #[test]
    fn one_card_and_one_adapter_are_matched() {
        assert_eq!(
            matched(&[None], &[None], &[instance("85F41043")]),
            vec![Some(0)]
        );
        assert_eq!(
            matched(&[Some(1)], &[Some(7)], &[on_bus("85F41043", 1)]),
            vec![Some(0)]
        );
        assert_eq!(
            matched(&[None], &[None], &[]),
            vec![None],
            "no adapter to match"
        );
    }

    /// Two cards of different boards each find theirs by the subsystem, in
    /// whatever order Windows lists them.
    #[test]
    fn two_boards_are_told_apart_by_their_subsystem() {
        let instances = [instance("12345678"), instance("85f41043")];
        assert_eq!(
            matched(
                &[Some(0x85F4_1043), Some(0x1234_5678)],
                &[None, None],
                &instances
            ),
            vec![Some(1), Some(0)]
        );
    }

    /// Two cards of one model share their subsystem and cannot be told
    /// apart by it: without their buses neither is matched, rather than one
    /// guessed.
    #[test]
    fn two_cards_of_one_model_are_left_unmatched() {
        let instances = [instance("85F41043"), instance("85F41043")];
        assert_eq!(
            matched(
                &[Some(0x85F4_1043), Some(0x85F4_1043)],
                &[None, None],
                &instances
            ),
            vec![None, None]
        );
        // A subsystem that is not there, or an answer refused.
        assert_eq!(
            matched(&[Some(0x1111_2222), None], &[None, None], &instances),
            vec![None, None]
        );
    }

    /// Two cards of one model are each matched to the adapter on its bus, in
    /// whatever order either side lists them (ADR-0228).
    #[test]
    fn two_cards_of_one_model_are_told_apart_by_their_bus() {
        let instances = [on_bus("85F41043", 38), on_bus("85F41043", 1)];
        let model = Some(0x85F4_1043);
        assert_eq!(
            matched(&[model, model], &[Some(1), Some(38)], &instances),
            vec![Some(1), Some(0)]
        );
        assert_eq!(
            matched(&[model, model], &[Some(38), Some(1)], &instances),
            vec![Some(0), Some(1)]
        );
        // A subsystem NVAPI did not say does not stand in the way.
        assert_eq!(
            matched(&[None, model], &[Some(38), Some(1)], &instances),
            vec![Some(0), Some(1)]
        );
    }

    /// Matching by the bus is all or nothing: one card whose bus is not known,
    /// not on any adapter, on two, or shared with another card, and two cards
    /// of one model stay unmatched (ADR-0228). So does a bus whose adapter
    /// names another model.
    #[test]
    fn a_bus_that_does_not_match_every_card_matches_none() {
        let model = Some(0x85F4_1043);
        let both = [model, model];
        let instances = [on_bus("85F41043", 38), on_bus("85F41043", 1)];
        let unmatched = vec![None, None];
        assert_eq!(matched(&both, &[Some(1), None], &instances), unmatched);
        assert_eq!(matched(&both, &[Some(1), Some(2)], &instances), unmatched);
        assert_eq!(matched(&both, &[Some(1), Some(1)], &instances), unmatched);
        let twice = [on_bus("85F41043", 1), on_bus("85F41043", 1)];
        assert_eq!(matched(&both, &[Some(1), Some(38)], &twice), unmatched);
        let unplaced = [on_bus("85F41043", 38), instance("85F41043")];
        assert_eq!(matched(&both, &[Some(1), Some(38)], &unplaced), unmatched);
        let other = [on_bus("85F41043", 38), on_bus("12345678", 1)];
        assert_eq!(matched(&both, &[Some(1), Some(38)], &other), unmatched);
    }

    /// The template's reading of the further thermal sensors.
    #[test]
    fn the_hot_spot_is_the_second_sensor_but_on_an_rtx_50() {
        assert_eq!(hot_spot_index("NVIDIA GeForce GT 1030"), Some(1));
        assert_eq!(hot_spot_index("NVIDIA GeForce RTX 4090"), Some(1));
        assert_eq!(hot_spot_index("NVIDIA GeForce RTX 5080"), None);
    }

    /// The units, from what the test machine's card answered (`probe-nvapi`,
    /// 2026-10-17).
    #[test]
    fn further_readings_are_put_in_their_units() {
        let answers = Answers {
            clocks: Some(vec![(0, 696_000), (4, 810_000)]),
            memory: Some(Memory {
                dedicated: 2_147_483_648,
                available_dedicated: 2_062_610_432,
                current_available_dedicated: 1_415_319_552,
                system: 0,
                shared_system: 8_557_535_232,
            }),
            microvolts: Some(675_000),
            thermals: Some(vec![9864, 11912]),
            load: Some(Load {
                engines: vec![Some(1.7), None],
                total: Some(1.7),
                shared_used: 59_281_408,
                shared_total: Some(8_557_537_280),
                dedicated_used: Some(646_266_880),
            }),
        };
        let value = |extra| extra_value(extra, &answers);
        assert_eq!(value(Extra::Clock(0)), Some(696.0));
        assert_eq!(value(Extra::Clock(4)), Some(810.0));
        assert_eq!(value(Extra::Clock(7)), None, "not answered");
        assert_eq!(value(Extra::DedicatedTotal), Some(2_147_483_648.0));
        assert_eq!(value(Extra::Voltage), Some(0.675));
        assert_eq!(value(Extra::Thermal(1)), Some(46.53125));
        assert_eq!(value(Extra::Engine(0)), Some(f64::from(1.7_f32)));
        assert_eq!(
            value(Extra::Engine(1)),
            None,
            "the first reading has no load"
        );
        assert_eq!(value(Extra::DedicatedUsed), Some(646_266_880.0));
        assert_eq!(value(Extra::SharedTotal), Some(8_557_537_280.0));

        // NVAPI silent, the kernel still answering: the load stays.
        let kernel_only = Answers {
            load: answers.load.clone(),
            ..Answers::default()
        };
        assert_eq!(extra_value(Extra::Clock(0), &kernel_only), None);
        assert_eq!(
            extra_value(Extra::Total, &kernel_only),
            Some(f64::from(1.7_f32))
        );
    }

    /// Every named target gives an identifier that survives `SensorId`.
    ///
    /// The slug is built into a path, so a name with a space or a capital in
    /// it would be refused there and the sensor would vanish without a word.
    #[test]
    fn every_named_target_makes_an_identifier() {
        for target in [1, 2, 4, 8, 9, 10, 11, -1, 15] {
            let (slug, _) = target_name(target);
            let text = format!("{PREFIX}/0/temp/{slug}");
            assert!(
                SensorId::new(text.clone()).is_ok(),
                "{text} is not an identifier"
            );
        }
    }

    // The backend over made-up cards (`crate::testing::FakeCard`), pinned
    // before the graphics classes are cut along one trait (ADR-0178).

    use crate::testing::{
        FakeCard, nvidia_cards, nvidia_cards_located, nvidia_instance, nvidia_kernel_adapter,
        nvidia_kernel_adapter_on_bus, nvidia_on_bus, nvidia_unplaced,
    };
    use hwcockpit_engine::backend::Backend as _;

    /// One card, found where Windows names one NVIDIA adapter.
    fn one_card(card: FakeCard, anchors: &Anchors) -> NvidiaBackend {
        nvidia_cards(vec![card], vec![nvidia_instance(8)], Vec::new(), anchors).expect("one card")
    }

    fn ids(inventory: &Inventory) -> Vec<String> {
        inventory
            .sensors
            .iter()
            .map(|sensor| sensor.id.as_str().to_owned())
            .collect()
    }

    /// No driver is no backend, and no place handed out.
    #[test]
    fn no_driver_is_no_backend() {
        let anchors = Anchors::default();
        let opened = NvidiaBackend::open_with(
            &anchors,
            || Ok(None),
            || panic!("not asked without a driver"),
            || panic!("not asked without a driver"),
        )
        .expect("not an error");
        assert!(opened.is_none());
        assert_eq!(anchors.taken(), [] as [Anchor; 0]);
    }

    /// What one card offers, in this order, and what it reads: one source
    /// for every card, `gpu/nvidia`, whose controls are written apart and so
    /// offers none itself.
    #[test]
    fn a_card_offers_its_sensors_in_this_order_and_reads_them() {
        let mut backend = one_card(FakeCard::new(), &Anchors::default());
        assert_eq!(backend.id(), "gpu/nvidia");
        assert!(backend.controls_written_apart());
        let inventory = backend.enumerate().expect("enumerates");
        assert!(
            inventory.controls.is_empty(),
            "the coolers are the other half's"
        );
        assert_eq!(
            ids(&inventory),
            [
                "gpu/nvidia/0/temp/core",
                "gpu/nvidia/0/data/dedicated-total",
                "gpu/nvidia/0/clock/core",
                "gpu/nvidia/0/clock/memory",
                "gpu/nvidia/0/volt/core",
                "gpu/nvidia/0/temp/hotspot",
            ]
        );

        let mut readings = Readings::new();
        backend.read(&mut readings).expect("reads");
        let value = |id: &str| {
            readings
                .get(&SensorId::new(id).expect("an id"))
                .and_then(SensorValue::as_valid)
        };
        assert_eq!(value("gpu/nvidia/0/temp/core"), Some(35.0));
        assert_eq!(value("gpu/nvidia/0/temp/hotspot"), Some(48.0));
        assert_eq!(value("gpu/nvidia/0/clock/core"), Some(1468.0));
        assert_eq!(value("gpu/nvidia/0/clock/memory"), Some(3004.0));
        assert_eq!(value("gpu/nvidia/0/volt/core"), Some(0.85));
        assert_eq!(
            value("gpu/nvidia/0/data/dedicated-total"),
            Some(2_147_483_648.0)
        );
    }

    /// A tachometer is a sensor of its own, and the cooler's.
    #[test]
    fn a_tachometer_is_a_sensor_and_belongs_to_the_cooler() {
        let mut backend = one_card(FakeCard::new().with_tachometer(1200), &Anchors::default());
        let inventory = backend.enumerate().expect("enumerates");
        assert!(ids(&inventory).contains(&"gpu/nvidia/0/fan/0".to_owned()));
        let mut coolers = backend.coolers();
        let offered = coolers.enumerate().expect("enumerates");
        assert_eq!(
            offered.controls[0]
                .tachometer
                .as_ref()
                .map(SensorId::as_str),
            Some("gpu/nvidia/0/fan/0")
        );
    }

    /// Two coolers as the newer interface reports them, in the order given.
    fn two_fans(first: u32, second: u32) -> Vec<FanCooler> {
        vec![
            FanCooler {
                id: 1,
                rpm: first,
                level: 33,
                lowest: 0,
                highest: 100,
            },
            FanCooler {
                id: 2,
                rpm: second,
                level: 33,
                lowest: 0,
                highest: 100,
            },
        ]
    }

    fn rpm(readings: &Readings, id: &str) -> Option<f64> {
        readings
            .get(&SensorId::new(id).expect("an id"))
            .and_then(SensorValue::as_valid)
    }

    /// The GTX 1650's case: no cooler settings, no tachometer, and the newer
    /// interface answering. Each of its coolers is a speed sensor, named as
    /// the template names them, read by its cooler's id whatever the order
    /// of the answer, unavailable while the answer is refused - and marked
    /// "from tables". No control is offered for them.
    #[test]
    fn a_card_without_a_tachometer_reads_its_fans_through_the_newer_interface() {
        let card = FakeCard::new()
            .without_cooler_settings()
            .with_fan_coolers(two_fans(1180, 1175));
        let mut backend = one_card(card.clone(), &Anchors::default());
        let inventory = backend.enumerate().expect("enumerates");
        let fans: Vec<(&str, &str, SensorKind)> = inventory
            .sensors
            .iter()
            .filter(|sensor| sensor.id.as_str().contains("/fan/"))
            .map(|sensor| (sensor.id.as_str(), sensor.name.as_str(), sensor.kind))
            .collect();
        assert_eq!(
            fans,
            [
                ("gpu/nvidia/0/fan/0", "GPU Fan 1", SensorKind::Speed),
                ("gpu/nvidia/0/fan/1", "GPU Fan 2", SensorKind::Speed),
            ]
        );

        let mut readings = Readings::new();
        backend.read(&mut readings).expect("reads");
        assert_eq!(rpm(&readings, "gpu/nvidia/0/fan/0"), Some(1180.0));
        assert_eq!(rpm(&readings, "gpu/nvidia/0/fan/1"), Some(1175.0));

        // The answer in the other order: each fan still reads its cooler.
        let mut swapped = two_fans(900, 950);
        swapped.reverse();
        card.answer_fan_coolers(Some(swapped));
        let mut readings = Readings::new();
        backend.read(&mut readings).expect("reads");
        assert_eq!(rpm(&readings, "gpu/nvidia/0/fan/0"), Some(900.0));
        assert_eq!(rpm(&readings, "gpu/nvidia/0/fan/1"), Some(950.0));

        // Refused: unavailable, not nought.
        card.answer_fan_coolers(None);
        let mut readings = Readings::new();
        backend
            .read(&mut readings)
            .expect("the temperature still reads");
        let fan = SensorId::new("gpu/nvidia/0/fan/0").expect("an id");
        assert!(
            readings
                .get(&fan)
                .is_some_and(|value| value.as_valid().is_none())
        );

        assert_eq!(
            backend.trust(),
            [SourceTrust {
                prefix: "gpu/nvidia/0/fan/".to_owned(),
                trust: "from-tables".to_owned(),
            }]
        );
        assert_eq!(
            backend.describe()[0].sensors.fan_speed.as_deref(),
            Some("gpu/nvidia/0/fan/0")
        );
        let mut coolers = backend.coolers();
        assert!(
            coolers.enumerate().expect("enumerates").controls.is_empty(),
            "no control for a cooler of the newer interface"
        );
        assert!(card.calls().is_empty(), "nothing asked to change");
    }

    /// One fan through the newer interface has the name and the identifier
    /// a tachometer would have given it.
    #[test]
    fn one_fan_of_the_newer_interface_is_the_gpu_fan() {
        let fans = fans_from(&two_fans(1000, 0)[..1], 3);
        assert_eq!(
            fans,
            [CoolerFan {
                cooler: 1,
                id: SensorId::new("gpu/nvidia/3/fan/0").expect("an id"),
                name: "GPU Fan".to_owned(),
            }]
        );
        assert!(fans_from(&[], 0).is_empty(), "no cooler, no fan");
        assert_eq!(
            rpm_of(&fans[0], Some(&two_fans(0, 700)[1..])).as_valid(),
            None,
            "its cooler is not in the answer"
        );
        assert_eq!(
            rpm_of(&fans[0], Some(&two_fans(0, 700))).as_valid(),
            Some(0.0),
            "a fan that stands still reads nought"
        );
    }

    /// A card whose tachometer answers is read by it alone, as before - the
    /// newer interface is not asked for its fans, and nothing is marked.
    #[test]
    fn a_tachometer_keeps_the_first_word() {
        let card = FakeCard::new()
            .with_tachometer(1200)
            .with_fan_coolers(two_fans(1180, 1175));
        let mut backend = one_card(card, &Anchors::default());
        let inventory = backend.enumerate().expect("enumerates");
        let fans: Vec<&str> = ids(&inventory)
            .into_iter()
            .filter(|id| id.contains("/fan/"))
            .map(|id| {
                if id.ends_with("/fan/0") {
                    "fan/0"
                } else {
                    "other"
                }
            })
            .collect();
        assert_eq!(fans, ["fan/0"]);
        let mut readings = Readings::new();
        backend.read(&mut readings).expect("reads");
        assert_eq!(rpm(&readings, "gpu/nvidia/0/fan/0"), Some(1200.0));
        assert_eq!(backend.trust(), [] as [SourceTrust; 0]);
    }

    /// The passive GT 1030 stays as it was: the newer interface refused, no
    /// fan, nothing marked, its cooler offered shut and without a speed
    /// sensor (ADR-0177).
    #[test]
    fn the_passive_card_stays_as_it_was() {
        let mut backend = one_card(FakeCard::new(), &Anchors::default());
        let inventory = backend.enumerate().expect("enumerates");
        assert!(!ids(&inventory).iter().any(|id| id.contains("/fan/")));
        assert_eq!(backend.trust(), [] as [SourceTrust; 0]);
        assert_eq!(backend.describe()[0].sensors.fan_speed, None);
        let mut coolers = backend.coolers();
        let offered = coolers.enumerate().expect("enumerates");
        assert_eq!(offered.controls.len(), 1);
        assert!(!offered.controls[0].writable);
        assert_eq!(offered.controls[0].tachometer, None);
    }

    /// A card with cooler settings, no tachometer, fans in the newer
    /// interface's status and its control table refused - the GT 1030's
    /// case, with a status: it stays on `SetCoolerLevels`, its cooler from
    /// `GetCoolerSettings`, shut, naming none of those fans as its speed
    /// sensor, offered for no proof - and taken over by nothing.
    #[test]
    fn a_card_that_refuses_the_control_table_stays_on_set_cooler_levels() {
        let card = FakeCard::new().with_fan_coolers(two_fans(1180, 1175));
        let backend = one_card(card.clone(), &Anchors::default());
        assert_eq!(interface_of(&card, 0), Interface::Levels);
        assert!(backend.models.all().is_empty(), "no proof for it");
        let mut coolers = backend.coolers();
        let offered = coolers.enumerate().expect("enumerates");
        assert_eq!(offered.controls.len(), 1);
        let control = &offered.controls[0];
        assert!(!control.writable);
        assert!((control.min_duty.percent() - 30.0).abs() < f32::EPSILON);
        assert_eq!(control.tachometer, None, "a fan of another numbering");
        assert!(matches!(
            coolers.prepare(&control.id),
            Err(BackendError::Unsupported(_))
        ));
        assert!(matches!(
            coolers.write(&control.id, hwcockpit_engine::model::Duty::new(60.0)),
            Err(BackendError::Unsupported(_))
        ));
        assert!(card.calls().is_empty(), "nothing asked to change");
    }

    /// The GTX 1650 (ADR-0188): a control per cooler of the newer interface,
    /// `gpu/nvidia/0/cooler/0` for cooler id 1, shut until its model is
    /// proven, its lower limit the status's minimum (41 %), measured by the
    /// fan of the same id - and offered for a proof by its model, whose level
    /// every read keeps up to date.
    #[test]
    fn a_card_on_the_newer_interface_gets_a_control_per_cooler() {
        let card = FakeCard::gtx_1650();
        let mut backend = one_card(card.clone(), &Anchors::default());
        assert_eq!(interface_of(&card, 0), Interface::Controls(vec![1]));
        let mut coolers = backend.coolers();
        let offered = coolers.enumerate().expect("enumerates");
        let ids: Vec<&str> = offered.controls.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["gpu/nvidia/0/cooler/0"]);
        let control = &offered.controls[0];
        assert!(!control.writable, "ADR-0177: not before the proof");
        assert!((control.min_duty.percent() - 41.0).abs() < f32::EPSILON);
        assert!(!control.supports_zero);
        assert!(control.automatic_of_its_own);
        assert_eq!(
            control.tachometer.as_ref().map(SensorId::as_str),
            Some("gpu/nvidia/0/fan/0")
        );

        let identity = identity_of(card.identifiers(0).expect("answers"));
        assert_eq!(identity, "nvidia:1F8210DE:3FCA1458");
        let provable = backend.models.of("gpu/nvidia/0/cooler/0").expect("offered");
        assert_eq!(provable.identity, identity);
        assert_eq!(provable.name, "NVIDIA GeForce GTX 1650");
        assert_eq!(provable.prefix, "gpu/nvidia/0");
        assert_eq!(provable.level, None, "not read yet");
        let mut readings = Readings::new();
        backend.read(&mut readings).expect("reads");
        let provable = backend.models.of("gpu/nvidia/0/cooler/0").expect("offered");
        assert_eq!(
            (provable.level, provable.lowest, provable.highest),
            (Some(43), 41, 100)
        );
        assert_eq!(rpm(&readings, "gpu/nvidia/0/fan/0"), Some(1990.0));
        assert!(card.calls().is_empty(), "nothing asked to change");
    }

    /// ADR-0188: a card that answers both interfaces is written through the
    /// newer one, `SetCoolerLevels` never called; its control comes from the
    /// control table, the lower limit from the status.
    #[test]
    fn a_card_answering_both_is_written_through_the_newer_interface() {
        let card = FakeCard::new().with_control_table();
        let backend = one_card(card.clone(), &Anchors::default());
        let mut backends = hwcockpit_engine::Backends::new();
        backends
            .add(Box::new(
                backend
                    .coolers_every(std::time::Duration::from_millis(5))
                    .taking_over(),
            ))
            .expect("one backend");
        let (inventory, _) = backends.enumerate();
        assert!((inventory.controls[0].min_duty.percent() - 41.0).abs() < f32::EPSILON);
        let control = inventory.controls[0].id.clone();
        let scratch = crate::testing::Scratch::new();
        let (mut driver, _) = crate::restore::Driver::start(
            crate::restore::Store::at(scratch.store_path(), 1_700_000_000),
            &mut backends,
        );
        assert!(crate::testing::waited_for(|| driver
            .write(
                &mut backends,
                &control,
                hwcockpit_engine::model::Duty::new(60.0)
            )
            .is_ok()));
        assert!(crate::testing::waited_for(
            || card.control(1) == Some((60, 1))
        ));
        assert_eq!(card.state(), (30, crate::testing::POLICY_OWN), "untouched");
        assert!(
            !card.calls().iter().any(|call| matches!(
                call,
                crate::testing::CardCall::SetLevel(_) | crate::testing::CardCall::HandBack(_)
            )),
            "{:?}",
            card.calls()
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        let (failed, _) = driver.finish(&mut backends, &[control], deadline);
        assert!(failed.is_empty(), "{failed:?}");
        assert_eq!(card.control(1), Some((0, 0)), "handed back");
    }

    /// The coolers the service puts on the writable side come from the
    /// readings' backend (`NvidiaBackend::coolers`): under the same prefix,
    /// at the card's place, shut (ADR-0177), with the card's lowest level.
    #[test]
    fn the_coolers_come_from_the_readings_backend_at_the_card_s_place() {
        let anchors = Anchors::default();
        drop(one_card(FakeCard::new(), &anchors));
        let mut written = anchors.taken();
        written[0].slot = 2;
        anchors.publish(written);
        let backend = one_card(FakeCard::new(), &anchors);

        let mut coolers = backend.coolers();
        assert_eq!(coolers.id(), "gpu/nvidia");
        let offered = coolers.enumerate().expect("enumerates");
        let ids: Vec<&str> = offered.controls.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["gpu/nvidia/2/cooler/0"]);
        assert!(!offered.controls[0].writable);
        assert!((offered.controls[0].min_duty.percent() - 30.0).abs() < f32::EPSILON);
        assert_eq!(offered.controls[0].tachometer, None, "a passive card");
        assert_eq!(
            coolers.saved_states(),
            [] as [(ControlId, hwcockpit_engine::backend::OriginalState); 0]
        );
    }

    /// One card and one NVIDIA adapter: the card is recognised by the
    /// adapter's device instance path, and keeps the place written down for
    /// it.
    #[test]
    fn one_card_and_one_adapter_keep_their_place() {
        let anchors = Anchors::default();
        drop(one_card(FakeCard::new(), &anchors));
        let taken = anchors.taken();
        assert_eq!(taken.len(), 1);
        assert_eq!(
            taken[0].fingerprint,
            hwcockpit_hw::fingerprint::of(nvidia_instance(8).as_bytes())
        );

        anchors.publish(vec![Anchor {
            slot: 3,
            fingerprint: taken[0].fingerprint.clone(),
        }]);
        let backend = one_card(FakeCard::new(), &anchors);
        assert_eq!(backend.describe()[0].prefix, "gpu/nvidia/3");
    }

    /// Two cards, or one card and two adapters: nothing to recognise a card by,
    /// so each is given a place afresh and none is written down - and a place
    /// written down before is not handed on.
    #[test]
    fn more_than_one_card_or_adapter_is_given_places_afresh() {
        let held = Anchor {
            slot: 0,
            fingerprint: "aaaaaaaaaaaaaaaa".to_owned(),
        };
        let anchors = Anchors::default();
        anchors.publish(vec![held.clone()]);
        let two = nvidia_cards(
            vec![FakeCard::new(), FakeCard::new()],
            vec![nvidia_instance(8), nvidia_instance(9)],
            Vec::new(),
            &anchors,
        )
        .expect("two cards");
        let prefixes: Vec<String> = two.describe().into_iter().map(|card| card.prefix).collect();
        assert_eq!(prefixes, ["gpu/nvidia/1", "gpu/nvidia/2"]);
        assert_eq!(anchors.taken(), vec![held]);

        let anchors = Anchors::default();
        let one = nvidia_cards(
            vec![FakeCard::new()],
            vec![nvidia_instance(8), nvidia_instance(9)],
            Vec::new(),
            &anchors,
        )
        .expect("one card");
        assert_eq!(one.describe()[0].prefix, "gpu/nvidia/0");
        assert!(anchors.taken().is_empty(), "nothing to recognise it by");
    }

    /// Two cards of one model cannot be told apart: each is given a place
    /// afresh, and its coolers are offered and not regulated until somebody
    /// says which is which (ADR-0228) - not writable even once the model is
    /// proven, and not taken over by a curve.
    #[test]
    fn two_cards_of_one_model_are_offered_and_not_regulated() {
        let scratch = crate::testing::Scratch::new();
        let backend = nvidia_cards(
            vec![FakeCard::new(), FakeCard::new()],
            vec![nvidia_instance(8), nvidia_instance(9)],
            Vec::new(),
            &Anchors::default(),
        )
        .expect("two cards");
        assert_eq!(
            Found::unassigned(&backend),
            ["gpu/nvidia/0", "gpu/nvidia/1"]
        );

        let proven = Proven::at(scratch.path().join("proven.json"));
        proven
            .add_device(crate::proven::DeviceProof {
                identity: identity_of((0x1D01_10DE, 0x85F4_1043)),
                model: "NVIDIA".to_owned(),
                output: "gpu/nvidia/0/cooler/0".to_owned(),
                date: "2026-11-12".to_owned(),
            })
            .expect("kept");
        let mut coolers = backend.coolers().remembering(proven);
        let offered = coolers.enumerate().expect("enumerates");
        assert!(!offered.controls.is_empty(), "the coolers are offered");
        assert!(
            offered.controls.iter().all(|control| !control.writable),
            "and none is writable"
        );
        let first = offered.controls[0].id.clone();
        assert!(
            coolers.prepare(&first).is_err(),
            "a curve takes none of them over"
        );
    }

    /// Two cards of one model whose buses NVAPI and Windows both name are told
    /// apart by them (ADR-0228): each keeps its place across restarts by the
    /// adapter on its bus, finds its kernel adapter, and is regulated as one
    /// card is - writable once the model is proven.
    #[test]
    fn two_cards_of_one_model_on_their_buses_keep_their_places_and_are_regulated() {
        let scratch = crate::testing::Scratch::new();
        let located = vec![nvidia_on_bus(8, 38), nvidia_on_bus(9, 1)];
        let kernel = || {
            vec![
                nvidia_kernel_adapter_on_bus(9, 1),
                nvidia_kernel_adapter_on_bus(8, 38),
            ]
        };
        let anchors = Anchors::default();
        let backend = nvidia_cards_located(
            vec![FakeCard::new().on_bus(1), FakeCard::new().on_bus(38)],
            located.clone(),
            kernel(),
            &anchors,
        )
        .expect("two cards");
        assert!(Found::unassigned(&backend).is_empty(), "both told apart");
        let kept = anchors.taken();
        assert_eq!(kept.len(), 2, "both written down");
        assert_eq!(
            kept[0].fingerprint,
            hwcockpit_hw::fingerprint::of(nvidia_instance(9).as_bytes()),
            "the first card by the adapter on its bus"
        );
        assert_eq!(
            kept[1].fingerprint,
            hwcockpit_hw::fingerprint::of(nvidia_instance(8).as_bytes())
        );
        let kernels: Vec<Option<String>> = backend
            .cards
            .iter()
            .map(|card| {
                card.kernel
                    .as_ref()
                    .map(|adapter| adapter.description().instance.clone())
            })
            .collect();
        assert_eq!(
            kernels,
            [Some(nvidia_instance(9)), Some(nvidia_instance(8))],
            "each card's own kernel adapter"
        );

        let proven = Proven::at(scratch.path().join("proven.json"));
        proven
            .add_device(crate::proven::DeviceProof {
                identity: identity_of((0x1D01_10DE, 0x85F4_1043)),
                model: "NVIDIA".to_owned(),
                output: "gpu/nvidia/0/cooler/0".to_owned(),
                date: "2026-11-12".to_owned(),
            })
            .expect("kept");
        let mut coolers = backend.coolers().remembering(proven);
        let offered = coolers.enumerate().expect("enumerates");
        assert_eq!(offered.controls.len(), 2, "one cooler each");
        assert!(
            offered.controls.iter().all(|control| control.writable),
            "and both writable"
        );

        // The next start, NVAPI listing them the other way round: each finds
        // its place again by its bus.
        let again = Anchors::default();
        again.publish(kept);
        let swapped = nvidia_cards_located(
            vec![FakeCard::new().on_bus(38), FakeCard::new().on_bus(1)],
            located,
            kernel(),
            &again,
        )
        .expect("two cards");
        let prefixes: Vec<String> = swapped
            .describe()
            .into_iter()
            .map(|card| card.prefix)
            .collect();
        assert_eq!(prefixes, ["gpu/nvidia/1", "gpu/nvidia/0"]);
    }

    /// Where one of two cards of one model does not say its bus, or Windows
    /// names no bus for an adapter, neither is told apart: both stay not
    /// assignable, as without buses (ADR-0228).
    #[test]
    fn two_cards_of_one_model_without_every_bus_stay_not_assignable() {
        let backend = nvidia_cards_located(
            vec![FakeCard::new().on_bus(1), FakeCard::new()],
            vec![nvidia_on_bus(8, 38), nvidia_on_bus(9, 1)],
            Vec::new(),
            &Anchors::default(),
        )
        .expect("two cards");
        assert_eq!(
            Found::unassigned(&backend),
            ["gpu/nvidia/0", "gpu/nvidia/1"]
        );

        let backend = nvidia_cards_located(
            vec![FakeCard::new().on_bus(1), FakeCard::new().on_bus(38)],
            vec![nvidia_on_bus(8, 38), nvidia_unplaced(9)],
            Vec::new(),
            &Anchors::default(),
        )
        .expect("two cards");
        assert_eq!(
            Found::unassigned(&backend),
            ["gpu/nvidia/0", "gpu/nvidia/1"]
        );
    }

    /// Two cards of different models are told apart by their subsystem, keep
    /// their places across restarts by the adapter each is matched to, and are
    /// regulated as one card is (ADR-0228; ADR-0161, 5.1).
    #[test]
    fn two_cards_of_different_models_keep_their_places() {
        let first = (0x1D01_10DE, 0x1111_2222);
        let second = (0x1F82_10DE, 0x3333_4444);
        let instances = vec![
            r"PCI\VEN_10DE&DEV_1F82&SUBSYS_33334444&REV_A1\4&0&0&0009".to_owned(),
            r"PCI\VEN_10DE&DEV_1D01&SUBSYS_11112222&REV_A1\4&0&0&0008".to_owned(),
        ];
        let anchors = Anchors::default();
        let backend = nvidia_cards(
            vec![FakeCard::of_model(first), FakeCard::of_model(second)],
            instances.clone(),
            Vec::new(),
            &anchors,
        )
        .expect("two cards");
        assert!(Found::unassigned(&backend).is_empty(), "both told apart");
        let kept = anchors.taken();
        assert_eq!(kept.len(), 2, "both written down");
        assert_eq!(
            kept[0].fingerprint,
            hwcockpit_hw::fingerprint::of(instances[1].as_bytes()),
            "the first card by the adapter that carries its subsystem"
        );

        // The next start, NVAPI listing them the other way round: each finds
        // its place again.
        let again = Anchors::default();
        again.publish(kept);
        let swapped = nvidia_cards(
            vec![FakeCard::of_model(second), FakeCard::of_model(first)],
            instances,
            Vec::new(),
            &again,
        )
        .expect("two cards");
        let prefixes: Vec<String> = swapped
            .describe()
            .into_iter()
            .map(|card| card.prefix)
            .collect();
        assert_eq!(prefixes, ["gpu/nvidia/1", "gpu/nvidia/0"]);
    }

    /// What `system.info` says of a card matched to one of Windows'
    /// adapters (ADR-0161): the engines, the load and the memory resident
    /// from the kernel, the rest from NVAPI, no power.
    #[test]
    fn a_matched_card_is_described_field_by_field() {
        let backend = nvidia_cards(
            vec![FakeCard::new().with_tachometer(1200)],
            vec![nvidia_instance(8)],
            vec![nvidia_kernel_adapter(8)],
            &Anchors::default(),
        )
        .expect("one card");
        let described = serde_json::to_value(backend.describe()).expect("serialises");
        assert_eq!(
            described,
            serde_json::json!([{
                "vendor": "nvidia",
                "name": "NVIDIA GeForce GT 1030",
                "integrated": false,
                "pci": "10DE:1D01",
                "prefix": "gpu/nvidia/0",
                "sensors": {
                    "total": "gpu/nvidia/0/load/total",
                    "engines": ["gpu/nvidia/0/load/3d", "gpu/nvidia/0/load/copy"],
                    "shared_used": "gpu/nvidia/0/data/shared-used",
                    "shared_total": "gpu/nvidia/0/data/shared-total",
                    "dedicated_used": "gpu/nvidia/0/data/dedicated-used",
                    "dedicated_total": "gpu/nvidia/0/data/dedicated-total",
                    "clock": "gpu/nvidia/0/clock/core",
                    "temperature": "gpu/nvidia/0/temp/core",
                    "voltage": "gpu/nvidia/0/volt/core",
                    "fan_speed": "gpu/nvidia/0/fan/0"
                },
                "library": "nvapi64.dll"
            }])
        );
    }

    /// ADR-0215: a matched card whose driver states its limits through
    /// Windows - the GTX 1650's 83 and 92 °C - carries them; NVAPI's range is
    /// not among them (ADR-0121).
    #[test]
    fn a_matched_card_carries_the_limits_its_driver_states() {
        let backend = nvidia_cards(
            vec![FakeCard::new()],
            vec![nvidia_instance(8)],
            vec![crate::testing::nvidia_kernel_adapter_stating(
                8,
                hwcockpit_hw::gpu::d3dkmt::Limits {
                    throttle_tenths: 830,
                    highest_tenths: 920,
                },
            )],
            &Anchors::default(),
        )
        .expect("one card");
        let described = &backend.describe()[0];
        assert_eq!(described.throttle_celsius, Some(83.0));
        assert_eq!(described.highest_celsius, Some(92.0));
        // And a card whose driver says nought, or that was matched to none,
        // carries none.
        let silent = nvidia_cards(
            vec![FakeCard::new()],
            vec![nvidia_instance(8)],
            vec![nvidia_kernel_adapter(8)],
            &Anchors::default(),
        )
        .expect("one card");
        assert_eq!(silent.describe()[0].highest_celsius, None);
        let unmatched = one_card(FakeCard::new(), &Anchors::default());
        assert_eq!(unmatched.describe()[0].throttle_celsius, None);
    }

    /// And of a card matched to none: no load, no engines, no PCI numbers.
    #[test]
    fn an_unmatched_card_is_described_field_by_field() {
        let backend = one_card(FakeCard::new(), &Anchors::default());
        let described = serde_json::to_value(backend.describe()).expect("serialises");
        assert_eq!(
            described,
            serde_json::json!([{
                "vendor": "nvidia",
                "name": "NVIDIA GeForce GT 1030",
                "integrated": false,
                "prefix": "gpu/nvidia/0",
                "sensors": {
                    "engines": [],
                    "dedicated_total": "gpu/nvidia/0/data/dedicated-total",
                    "clock": "gpu/nvidia/0/clock/core",
                    "temperature": "gpu/nvidia/0/temp/core",
                    "voltage": "gpu/nvidia/0/volt/core"
                },
                "library": "nvapi64.dll"
            }])
        );
    }
}
