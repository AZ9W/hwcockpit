// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! AMD graphics cards as a backend (ADR-0118). **Read only.**
//!
//! What ADL answers ([`hwcockpit_hw::gpu::amd`]) and what Windows' graphics
//! kernel counts of the same card ([`Adapter`], as for an NVIDIA card,
//! ADR-0161), on a sampler thread of its own: a call into the driver can
//! hang, and a hang there holds nothing else up (ADR-0060).
//!
//! One backend for every card, because one [`Amd`] holds the library open
//! and the cards' performance logs with it. The cards are numbered by their
//! place, `gpu/amd/<slot>/...`.
//!
//! # The cooler
//!
//! Each card whose fan answers is offered one control,
//! `gpu/amd/<slot>/cooler/0`, with `writable: false` - a control and not a
//! reading for the reason an NVIDIA card's cooler is one: its lower bound
//! belongs with it (F-031), and [`ControlDescriptor`] is the shape that
//! carries it. ADR-0118 decided reading first; nothing in this file or below
//! it can set a fan.
//!
//! # What is offered
//!
//! What a source has when the backend opens - a value, or a log that lists
//! the sensor and has not written it yet - is what the backend offers for
//! the life of the process; a layout that moves costs every curve and every
//! history its column (as for the NVIDIA cards).
//!
//! **Not checked on any card:** there is no AMD graphics card on any machine
//! this project is built or tested on. The tests below read a made-up
//! library that answers as the porting source expects a card to.

use hwcockpit_config::{Anchor, Places};
use hwcockpit_engine::backend::{
    BackendError, ControlDescriptor, Inventory, Readings, SensorDescriptor, SensorSource,
};
use hwcockpit_engine::model::{ControlId, Duty, SensorId, SensorKind, SensorValue};
use hwcockpit_hw::gpu::amd::{Amd, Card as AmdCard, Quantity, Reading};
use hwcockpit_hw::gpu::{Adapter, Load};
use hwcockpit_ipc::{GraphicsInfo, GraphicsSensors};
use tracing::{debug, info, warn};

use crate::graphics::{Found, GraphicsClass};
use crate::slots::{Anchored, Anchors, places};

/// Prefix of this backend's identifiers.
const PREFIX: &str = "gpu/amd";

/// The AMD cards as one of the graphics classes (ADR-0178): read only.
pub(crate) struct Class;

impl GraphicsClass for Class {
    fn section(&self) -> &'static str {
        "gpu_amd"
    }

    fn stored<'c>(&self, places: &'c Places) -> &'c Vec<Anchor> {
        &places.gpu_amd
    }

    fn stored_mut<'c>(&self, places: &'c mut Places) -> &'c mut Vec<Anchor> {
        &mut places.gpu_amd
    }

    fn anchors<'a>(&self, anchored: &'a Anchored) -> &'a Anchors {
        &anchored.gpu_amd
    }

    fn open(&self, _driver_usable: bool, anchors: &Anchors) -> Option<Box<dyn Found>> {
        opened_with(anchors, AmdBackend::open).map(|cards| Box::new(cards) as Box<dyn Found>)
    }

    fn report(&self) -> Option<fn(&mut String)> {
        Some(crate::diagnose::write_graphics_amd)
    }
}

/// The cards found: a sampled source and nothing more - ADL is bound read
/// only, and their coolers are offered shut (ADR-0118).
impl Found for AmdBackend {
    fn describe(&self) -> Vec<GraphicsInfo> {
        Self::describe(self)
    }

    fn sampled(self: Box<Self>) -> Vec<Box<dyn SensorSource>> {
        vec![self]
    }
}

/// The AMD cards, where there are any (ADR-0118), with the opening handed
/// in: [`AmdBackend::open`] at the start, and in a test whatever the machine
/// is to answer.
///
/// No `atiadlxx.dll` and no AMD card is the usual answer, said in one line
/// at `debug` and nothing more: most machines have no AMD card in them. A
/// library that is there and refuses is worth a warning.
pub(crate) fn opened_with(
    anchors: &Anchors,
    open: impl FnOnce(&Anchors) -> Result<Option<AmdBackend>, hwcockpit_hw::HwError>,
) -> Option<AmdBackend> {
    match open(anchors) {
        Ok(Some(cards)) => Some(cards),
        Ok(None) => {
            debug!("no AMD graphics on this machine (no atiadlxx.dll, or no AMD adapter in it)");
            None
        }
        Err(problem) => {
            warn!(problem = %problem, "ADL is there and would not answer");
            None
        }
    }
}

/// The PCI vendor AMD registers its adapters under.
const AMD_VENDOR: u16 = 0x1002;

/// What each of ADL's quantities becomes: its path under the card, its kind
/// and its name. The names are the porting source's (`AmdGpu.cs`, lines
/// 77-110) where it has one that says what the reading is; the paths follow
/// the NVIDIA and Intel backends (`data-model.md`, section 1).
const QUANTITIES: [(Quantity, &str, SensorKind, &str); 23] = [
    (
        Quantity::TemperatureEdge,
        "temp/edge",
        SensorKind::Temperature,
        "GPU Core",
    ),
    (
        Quantity::TemperatureMemory,
        "temp/memory",
        SensorKind::Temperature,
        "GPU Memory",
    ),
    (
        Quantity::TemperatureVrVddc,
        "temp/vr-vddc",
        SensorKind::Temperature,
        "GPU VR VDDC",
    ),
    (
        Quantity::TemperatureVrMvdd,
        "temp/vr-mvdd",
        SensorKind::Temperature,
        "GPU VR MVDD",
    ),
    // `ADL_PMLOG_TEMPERATURE_SOC`, which the porting source shows as "GPU VR
    // SoC": the sensor is the SoC's, and so is the name here.
    (
        Quantity::TemperatureSoc,
        "temp/soc",
        SensorKind::Temperature,
        "GPU SoC",
    ),
    (
        Quantity::TemperatureLiquid,
        "temp/liquid",
        SensorKind::Temperature,
        "GPU Liquid",
    ),
    (
        Quantity::TemperaturePlx,
        "temp/plx",
        SensorKind::Temperature,
        "GPU PLX",
    ),
    (
        Quantity::TemperatureHotSpot,
        "temp/hotspot",
        SensorKind::Temperature,
        "GPU Hot Spot",
    ),
    (
        Quantity::ClockCore,
        "clock/core",
        SensorKind::Clock,
        "GPU Core",
    ),
    (
        Quantity::ClockSoc,
        "clock/soc",
        SensorKind::Clock,
        "GPU SoC",
    ),
    (
        Quantity::ClockMemory,
        "clock/memory",
        SensorKind::Clock,
        "GPU Memory Clock",
    ),
    (Quantity::FanRpm, "fan/0", SensorKind::Speed, "GPU Fan"),
    // The duty the card drives its fan at, a reading as a mainboard
    // output's is (`lpc/<chip>/pwm/<n>` in `hardware.rs`).
    (
        Quantity::FanPercent,
        "pwm/0",
        SensorKind::Load,
        "GPU Fan Duty",
    ),
    (
        Quantity::VoltageCore,
        "volt/core",
        SensorKind::Voltage,
        "GPU Core",
    ),
    (
        Quantity::VoltageMemory,
        "volt/memory",
        SensorKind::Voltage,
        "GPU Memory",
    ),
    (
        Quantity::VoltageSoc,
        "volt/soc",
        SensorKind::Voltage,
        "GPU SoC",
    ),
    // ADL's activity, not the kernel's engines: `load/total` is the highest
    // engine, as on every other unit (ADR-0024).
    (
        Quantity::LoadCore,
        "load/core",
        SensorKind::Load,
        "GPU Core",
    ),
    (
        Quantity::LoadMemory,
        "load/memory",
        SensorKind::Load,
        "GPU Memory Controller",
    ),
    (
        Quantity::PowerCore,
        "power/core",
        SensorKind::Power,
        "GPU Core",
    ),
    (
        Quantity::PowerPpt,
        "power/ppt",
        SensorKind::Power,
        "GPU PPT",
    ),
    (
        Quantity::PowerSoc,
        "power/soc",
        SensorKind::Power,
        "GPU SoC",
    ),
    (
        Quantity::PowerTotal,
        "power/total",
        SensorKind::Power,
        "GPU Package",
    ),
    (
        Quantity::MemoryUsed,
        "data/dedicated-used",
        SensorKind::Data,
        "GPU Dedicated Memory Used",
    ),
];

/// Where one offered sensor's value comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// One of ADL's quantities.
    Adl(Quantity),
    /// The size of the card's memory, as ADL answered it when the backend
    /// opened.
    DedicatedTotal,
    /// The load of the kernel's engine at this position.
    Engine(usize),
    /// The highest load of any engine (ADR-0024).
    Total,
    /// System memory resident for the card.
    SharedUsed,
    /// System memory it may use.
    SharedTotal,
    /// Its own memory resident, as the kernel counts it.
    DedicatedUsed,
}

/// A source as a sensor.
#[derive(Debug, Clone)]
struct Offered {
    source: Source,
    id: SensorId,
    kind: SensorKind,
    name: String,
}

/// One card, settled when the backend opens.
struct Card {
    /// Which card [`Amd`] calls it - for asking, and for nothing else; the
    /// identifiers carry [`Card::slot`].
    at: usize,
    /// Which place it holds, `gpu/amd/<slot>`.
    slot: u32,
    /// What it is, as ADL found it.
    found: AmdCard,
    /// Its sensors.
    offered: Vec<Offered>,
    /// Its cooler, where its fan answers.
    cooler: Option<ControlDescriptor>,
    /// The card as Windows' graphics kernel counts it, where it was matched.
    kernel: Option<Adapter>,
    /// Whether the kernel's statistics failed the last read, said once.
    kernel_silent: bool,
}

/// The AMD cards of this machine, read through ADL.
pub(crate) struct AmdBackend {
    amd: Amd,
    cards: Vec<Card>,
    /// Which cards did not answer the last read, so a card that stops is
    /// said once and not every second.
    silent: Vec<bool>,
}

impl AmdBackend {
    /// Opens ADL and settles what each card offers.
    ///
    /// `Ok(None)` where there is nothing to read - no `atiadlxx.dll`, no AMD
    /// card. That is the usual outcome and never an error (AGENTS.md,
    /// rule 8).
    pub(crate) fn open(anchors: &Anchors) -> Result<Option<Self>, hwcockpit_hw::HwError> {
        Self::open_with(anchors, Amd::open, || Adapter::of_vendor(AMD_VENDOR))
    }

    /// [`Self::open`], with the library and Windows' adapters handed in -
    /// the seam the tests open a made-up card through.
    pub(crate) fn open_with(
        anchors: &Anchors,
        amd: impl FnOnce() -> Result<Option<Amd>, hwcockpit_hw::HwError>,
        kernel: impl FnOnce() -> Result<Vec<Adapter>, hwcockpit_hw::HwError>,
    ) -> Result<Option<Self>, hwcockpit_hw::HwError> {
        let Some(amd) = amd()? else {
            return Ok(None);
        };
        let found: Vec<AmdCard> = (0..amd.card_count())
            .filter_map(|at| amd.card(at).cloned())
            .collect();
        let marks: Vec<Option<String>> = found.iter().map(mark).collect();
        let (given, table) = places(&marks, &anchors.taken());
        anchors.publish(table);
        let kernels = kernel_adapters(&found, kernel);

        let cards: Vec<Card> = found
            .into_iter()
            .zip(given)
            .zip(kernels)
            .enumerate()
            .map(|(at, ((found, slot), kernel))| {
                let first = amd.read(at).unwrap_or_default();
                let offered = offered_of(&found, slot, &first, kernel.as_ref());
                let cooler = cooler_of(&found, slot, &offered);
                info!(
                    card = at,
                    slot,
                    name = found.adapter.name,
                    family = found.family,
                    overdrive = found.overdrive.level,
                    log = found.log,
                    sensors = offered.len(),
                    cooler = cooler.is_some(),
                    kernel = kernel.is_some(),
                    "AMD card read"
                );
                Card {
                    at,
                    slot,
                    found,
                    offered,
                    cooler,
                    kernel,
                    kernel_silent: false,
                }
            })
            .collect();
        let silent = vec![false; cards.len()];
        Ok(Some(Self { amd, cards, silent }))
    }

    /// The cards as `system.info` describes them.
    ///
    /// The load, the engines and the memory resident where the card was
    /// matched to one of Windows' adapters, the rest from ADL. What did not
    /// answer stays empty.
    pub(crate) fn describe(&self) -> Vec<GraphicsInfo> {
        self.cards
            .iter()
            .map(|card| {
                let id_of = |wanted: Source| card.id_of(wanted);
                let description = card.kernel.as_ref().map(Adapter::description);
                GraphicsInfo {
                    vendor: "amd".to_owned(),
                    name: card.found.adapter.name.clone(),
                    integrated: description.is_some_and(|description| description.integrated),
                    // From Windows' description where the card was matched;
                    // an empty field says it is not known.
                    pci: description.and_then(|description| {
                        description
                            .vendor_id
                            .zip(description.device_id)
                            .map(|(vendor, device)| format!("{vendor:04X}:{device:04X}"))
                    }),
                    prefix: format!("{PREFIX}/{}", card.slot),
                    sensors: GraphicsSensors {
                        total: id_of(Source::Total),
                        engines: card
                            .offered
                            .iter()
                            .filter(|sensor| matches!(sensor.source, Source::Engine(_)))
                            .map(|sensor| sensor.id.as_str().to_owned())
                            .collect(),
                        shared_used: id_of(Source::SharedUsed),
                        shared_total: id_of(Source::SharedTotal),
                        dedicated_used: id_of(Source::DedicatedUsed)
                            .or_else(|| id_of(Source::Adl(Quantity::MemoryUsed))),
                        dedicated_total: id_of(Source::DedicatedTotal),
                        power: id_of(Source::Adl(Quantity::PowerTotal))
                            .or_else(|| id_of(Source::Adl(Quantity::PowerPpt))),
                        clock: id_of(Source::Adl(Quantity::ClockCore)),
                        temperature: card.headline(),
                        voltage: id_of(Source::Adl(Quantity::VoltageCore)),
                        fan_speed: id_of(Source::Adl(Quantity::FanRpm)),
                    },
                    power_module: None,
                    library: Some("atiadlxx.dll".to_owned()),
                    // What the driver says through Windows (ADR-0215), where
                    // the card was matched.
                    throttle_celsius: description
                        .and_then(|description| description.limits.throttle_celsius()),
                    highest_celsius: description
                        .and_then(|description| description.limits.highest_celsius()),
                }
            })
            .collect()
    }
}

impl Card {
    /// The identifier of one source, where it is offered.
    fn id_of(&self, wanted: Source) -> Option<String> {
        self.offered
            .iter()
            .find(|sensor| sensor.source == wanted)
            .map(|sensor| sensor.id.as_str().to_owned())
    }

    /// The temperature the card is built round: the edge where it is
    /// offered, otherwise the first temperature that is.
    fn headline(&self) -> Option<String> {
        self.id_of(Source::Adl(Quantity::TemperatureEdge))
            .or_else(|| {
                self.offered
                    .iter()
                    .find(|sensor| sensor.kind == SensorKind::Temperature)
                    .map(|sensor| sensor.id.as_str().to_owned())
            })
    }
}

/// What a card is recognised by across restarts: a digest of its device
/// instance path as ADL names it (`PNPString`), which carries the PCI vendor,
/// device, subsystem and bus position - as an Intel adapter is recognised by
/// Windows' instance path. Upper case first, so that two spellings of one path
/// are one card. `None` for a card ADL names no path for: it is given a place
/// afresh every time.
fn mark(card: &AmdCard) -> Option<String> {
    let path = card.adapter.pnp.trim().to_ascii_uppercase();
    (!path.is_empty()).then(|| hwcockpit_hw::fingerprint::of(path.as_bytes()))
}

/// Which of Windows' AMD adapters each card is, in [`Amd`]'s order.
fn kernel_adapters(
    found: &[AmdCard],
    kernel: impl FnOnce() -> Result<Vec<Adapter>, hwcockpit_hw::HwError>,
) -> Vec<Option<Adapter>> {
    let mut adapters: Vec<Option<Adapter>> = match kernel() {
        Ok(listed) => listed.into_iter().map(Some).collect(),
        Err(problem) => {
            warn!(problem = %problem, "the graphics kernel lists no adapters: no engines for AMD cards");
            return found.iter().map(|_| None).collect();
        }
    };
    let paths: Vec<String> = found.iter().map(|card| card.adapter.pnp.clone()).collect();
    let instances: Vec<String> = adapters
        .iter()
        .flatten()
        .map(|adapter| adapter.description().instance.clone())
        .collect();
    let chosen = matched(&paths, &instances);
    for (at, choice) in chosen.iter().enumerate() {
        if choice.is_none() {
            info!(
                card = at,
                adapters = instances.len(),
                "this AMD card is not matched to one of Windows' adapters: no engines, no load (ADR-0161)"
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
/// As the porting source matches them (`AmdGpu.cs`, lines 119-123): the
/// instance path Windows gives the adapter and the one ADL gives the card
/// contain one another, whatever the case. Where the porting source takes
/// the first that does, this takes one only where exactly one does and no
/// other card's path names it too - one card's load under another's name
/// would be worse than none. An empty path matches nothing: it is contained
/// in every string.
fn matched(paths: &[String], instances: &[String]) -> Vec<Option<usize>> {
    let fits = |path: &str, instance: &str| {
        let (path, instance) = (
            path.trim().to_ascii_uppercase(),
            instance.to_ascii_uppercase(),
        );
        !path.is_empty()
            && !instance.is_empty()
            && (instance.contains(&path) || path.contains(&instance))
    };
    paths
        .iter()
        .map(|path| {
            let mut found = instances
                .iter()
                .enumerate()
                .filter(|(_, instance)| fits(path, instance));
            let (index, instance) = found.next()?;
            if found.next().is_some() {
                return None;
            }
            let claimed = paths.iter().filter(|other| fits(other, instance)).count();
            (claimed == 1).then_some(index)
        })
        .collect()
}

/// The sensors a card offers: every quantity a source has when the backend
/// opens, the memory's size, and the kernel's engines and memory where the
/// card was matched.
fn offered_of(
    card: &AmdCard,
    slot: u32,
    first: &Reading,
    kernel: Option<&Adapter>,
) -> Vec<Offered> {
    let mut offered = Vec::new();
    let mut add = |source: Source, path: &str, kind: SensorKind, name: &str| {
        if let Ok(id) = SensorId::new(format!("{PREFIX}/{slot}/{path}")) {
            offered.push(Offered {
                source,
                id,
                kind,
                name: name.to_owned(),
            });
        }
    };
    let dedicated_by_kernel = kernel.is_some_and(|adapter| adapter.description().dedicated);
    for (quantity, path, kind, name) in QUANTITIES {
        // The memory in use from the kernel where the card was matched to
        // one of its adapters, as on an NVIDIA card (ADR-0161); from ADL
        // where it was not.
        if quantity == Quantity::MemoryUsed && dedicated_by_kernel {
            continue;
        }
        if first.get(quantity).offered() {
            add(Source::Adl(quantity), path, kind, name);
        }
    }
    if card.memory_total.is_some() {
        add(
            Source::DedicatedTotal,
            "data/dedicated-total",
            SensorKind::Data,
            "GPU Dedicated Memory Total",
        );
    }
    // The same identifiers and names as the processor's graphics and an
    // NVIDIA card's (`gpu.rs`, `nvidia.rs`).
    if let Some(adapter) = kernel {
        add(Source::Total, "load/total", SensorKind::Load, "GPU Load");
        for (index, engine) in adapter.engines().iter().enumerate() {
            add(
                Source::Engine(index),
                &format!("load/{}", engine.slug),
                SensorKind::Load,
                &format!("GPU {}", engine.name),
            );
        }
        add(
            Source::SharedUsed,
            "data/shared-used",
            SensorKind::Data,
            "GPU Shared Memory Used",
        );
        add(
            Source::SharedTotal,
            "data/shared-total",
            SensorKind::Data,
            "GPU Shared Memory Total",
        );
        if dedicated_by_kernel {
            add(
                Source::DedicatedUsed,
                "data/dedicated-used",
                SensorKind::Data,
                "GPU Dedicated Memory Used",
            );
        }
    }
    offered
}

/// A card's cooler, where its fan answers in either unit or its range does.
///
/// Its lower bound is the range's lowest percentage where the range answered
/// and is one - a percentage between nought and its highest, which is at
/// most a hundred; nought otherwise, which claims no bound rather than a
/// made-up one. Offered `writable: false` (ADR-0118).
fn cooler_of(card: &AmdCard, slot: u32, offered: &[Offered]) -> Option<ControlDescriptor> {
    let has = |quantity| {
        offered
            .iter()
            .find(|sensor| sensor.source == Source::Adl(quantity))
    };
    if has(Quantity::FanRpm).is_none() && has(Quantity::FanPercent).is_none() && card.fan.is_none()
    {
        return None;
    }
    let lowest = card
        .fan
        .filter(|fan| (0..=fan.max_percent).contains(&fan.min_percent) && fan.max_percent <= 100)
        .map_or(0, |fan| fan.min_percent);
    let id = ControlId::new(format!("{PREFIX}/{slot}/cooler/0")).ok()?;
    Some(ControlDescriptor {
        id,
        name: "GPU Fan 1".to_owned(),
        // What the card says it accepts, where it says (F-031).
        min_duty: Duty::new(f32::from(i16::try_from(lowest).unwrap_or(0))),
        // Below its lowest the card stops, and whether it may is the card's
        // own arrangement, which somebody opts into.
        supports_zero: lowest <= 0,
        stopping_needs_release: true,
        automatic_of_its_own: true,
        no_firmware_automatic: false,
        calibrate_first: false,
        consent_first: false,
        prove_first: false,
        consented: false,
        // ADR-0118 decided reading first. Nothing here writes.
        writable: false,
        tachometer: has(Quantity::FanRpm).map(|sensor| sensor.id.clone()),
    })
}

/// One offered sensor's value in a cycle's answers; `None` where it did not
/// answer.
fn value_of(source: Source, card: &AmdCard, reading: &Reading, load: Option<&Load>) -> Option<f64> {
    #[expect(
        clippy::cast_precision_loss,
        reason = "bytes of graphics memory, far inside what an f64 holds exactly"
    )]
    let wide = |value: u64| value as f64;
    match source {
        Source::Adl(quantity) => reading.get(quantity).value(),
        Source::DedicatedTotal => card.memory_total.map(wide),
        Source::Engine(index) => load?.engines.get(index).copied().flatten().map(f64::from),
        Source::Total => load?.total.map(f64::from),
        Source::SharedUsed => load.map(|load| wide(load.shared_used)),
        Source::SharedTotal => load?.shared_total.map(wide),
        Source::DedicatedUsed => load?.dedicated_used.map(wide),
    }
}

/// Reading only, and that is not a placeholder: ADR-0118 binds ADL read
/// only, so this implements the trait that has no write, and the coolers it
/// offers say `writable: false`.
impl SensorSource for AmdBackend {
    fn id(&self) -> &str {
        PREFIX
    }

    fn enumerate(&mut self) -> Result<Inventory, BackendError> {
        let mut sensors = Vec::new();
        let mut controls = Vec::new();
        for card in &self.cards {
            for sensor in &card.offered {
                sensors.push(SensorDescriptor {
                    wiring: None,
                    id: sensor.id.clone(),
                    kind: sensor.kind,
                    name: sensor.name.clone(),
                });
            }
            controls.extend(card.cooler.clone());
        }
        Ok(Inventory { sensors, controls })
    }

    fn read(&mut self, out: &mut Readings) -> Result<(), BackendError> {
        let mut answered = 0_usize;
        for (card, silent) in self.cards.iter_mut().zip(self.silent.iter_mut()) {
            let reading = self.amd.read(card.at).unwrap_or_default();
            let load = kernel_load(card);
            // A card whose ADL is silent and whose kernel statistics answer
            // is still a card that answers (ADR-0161).
            let heard = reading.answered() || load.is_some();
            if heard {
                answered += 1;
                if std::mem::replace(silent, false) {
                    info!(card = card.at, "the AMD card answers again");
                }
            } else if !std::mem::replace(silent, true) {
                warn!(card = card.at, "the AMD card stopped answering");
            }
            // Unavailable rather than absent: the engine has to notice, and
            // a missing reading is not a cool card.
            for sensor in &card.offered {
                let value = value_of(sensor.source, &card.found, &reading, load.as_ref())
                    .filter(|value| value.is_finite())
                    .map_or_else(SensorValue::unavailable, SensorValue::valid);
                out.set(sensor.id.clone(), value);
            }
        }
        if answered == 0 && !self.cards.is_empty() {
            return Err(BackendError::Access("no AMD card answers".to_owned()));
        }
        Ok(())
    }
}

/// The kernel's statistics of a card, where it was matched; a failure is
/// said once.
fn kernel_load(card: &mut Card) -> Option<Load> {
    match card.kernel.as_mut().map(Adapter::read) {
        Some(Ok(load)) => {
            if std::mem::replace(&mut card.kernel_silent, false) {
                info!(
                    card = card.at,
                    "the graphics kernel answers again for this AMD card"
                );
            }
            Some(load)
        }
        Some(Err(problem)) => {
            if !std::mem::replace(&mut card.kernel_silent, true) {
                warn!(card = card.at, problem = %problem, "the graphics kernel stopped answering for this AMD card");
            }
            None
        }
        None => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeAdl;

    fn open(fake: &FakeAdl, anchors: &Anchors) -> Option<AmdBackend> {
        let adl = fake.clone();
        AmdBackend::open_with(
            anchors,
            move || Amd::open_with(Box::new(adl), hwcockpit_hw::gpu::amd::Logs::Start),
            || Ok(Vec::new()),
        )
        .expect("opens")
    }

    fn value(readings: &Readings, id: &str) -> Option<f64> {
        readings
            .get(&SensorId::new(id).expect("an id"))
            .and_then(SensorValue::as_valid)
    }

    /// An OverdriveN card: the edge and the hot spot, the fan in rpm and in
    /// percent, and its cooler offered read only with the card's lowest
    /// percentage.
    #[test]
    fn the_temperatures_and_the_fan_are_read_and_the_cooler_is_offered_shut() {
        let fake = FakeAdl::overdrive_n();
        let mut backend = open(&fake, &Anchors::default()).expect("one card");
        let inventory = backend.enumerate().expect("enumerates");
        let ids: Vec<&str> = inventory.sensors.iter().map(|s| s.id.as_str()).collect();
        for wanted in [
            "gpu/amd/0/temp/edge",
            "gpu/amd/0/temp/hotspot",
            "gpu/amd/0/fan/0",
            "gpu/amd/0/pwm/0",
            "gpu/amd/0/clock/core",
            "gpu/amd/0/load/core",
            "gpu/amd/0/power/total",
            "gpu/amd/0/data/dedicated-total",
        ] {
            assert!(ids.contains(&wanted), "{wanted} missing from {ids:?}");
        }
        let cooler = &inventory.controls[0];
        assert_eq!(cooler.id.as_str(), "gpu/amd/0/cooler/0");
        assert!(!cooler.writable, "ADR-0118: read only");
        assert!((cooler.min_duty.percent() - 20.0).abs() < f32::EPSILON);
        assert!(!cooler.supports_zero);
        assert_eq!(
            cooler.tachometer.as_ref().map(SensorId::as_str),
            Some("gpu/amd/0/fan/0")
        );

        let mut readings = Readings::new();
        backend.read(&mut readings).expect("reads");
        assert_eq!(value(&readings, "gpu/amd/0/temp/edge"), Some(55.5));
        assert_eq!(value(&readings, "gpu/amd/0/temp/hotspot"), Some(71.0));
        assert_eq!(value(&readings, "gpu/amd/0/fan/0"), Some(1250.0));
        assert_eq!(value(&readings, "gpu/amd/0/pwm/0"), Some(33.0));
        assert_eq!(value(&readings, "gpu/amd/0/clock/core"), Some(1800.0));
        assert_eq!(value(&readings, "gpu/amd/0/power/total"), Some(180.0));
        assert_eq!(
            value(&readings, "gpu/amd/0/data/dedicated-total"),
            Some(17_179_869_184.0)
        );
    }

    /// A card whose library lacks an export offers what the others answer,
    /// and nothing for the one that is missing.
    #[test]
    fn a_missing_export_takes_its_readings_and_nothing_else() {
        let fake = FakeAdl::overdrive_n();
        fake.lacks("ADL2_OverdriveN_Temperature_Get");
        let mut backend = open(&fake, &Anchors::default()).expect("one card");
        let inventory = backend.enumerate().expect("enumerates");
        let ids: Vec<&str> = inventory.sensors.iter().map(|s| s.id.as_str()).collect();
        assert!(!ids.contains(&"gpu/amd/0/temp/hotspot"), "{ids:?}");
        assert!(
            ids.contains(&"gpu/amd/0/temp/edge"),
            "Overdrive5 still answers the edge: {ids:?}"
        );
        let mut readings = Readings::new();
        backend.read(&mut readings).expect("reads");
        assert_eq!(
            value(&readings, "gpu/amd/0/temp/edge"),
            Some(55.0),
            "Overdrive5's, in millidegrees"
        );
    }

    /// No `atiadlxx.dll`: no backend, and no error.
    #[test]
    fn no_library_is_no_backend_and_no_error() {
        let anchors = Anchors::default();
        let opened =
            AmdBackend::open_with(&anchors, || Ok(None), || Ok(Vec::new())).expect("not an error");
        assert!(opened.is_none());
        assert!(anchors.taken().is_empty(), "no place handed out");
    }

    /// What `system.info` says of the card.
    #[test]
    fn the_card_is_described_as_amd() {
        let backend = open(&FakeAdl::overdrive_n(), &Anchors::default()).expect("one card");
        let described = backend.describe();
        assert_eq!(described.len(), 1);
        let card = &described[0];
        assert_eq!(card.vendor, "amd");
        assert_eq!(card.name, "AMD Radeon RX 6800");
        assert_eq!(card.prefix, "gpu/amd/0");
        assert_eq!(card.library.as_deref(), Some("atiadlxx.dll"));
        assert_eq!(
            card.sensors.temperature.as_deref(),
            Some("gpu/amd/0/temp/edge")
        );
        assert_eq!(card.sensors.fan_speed.as_deref(), Some("gpu/amd/0/fan/0"));
        assert_eq!(card.sensors.power.as_deref(), Some("gpu/amd/0/power/total"));
        assert_eq!(card.sensors.total, None, "not matched to a kernel adapter");
        assert!(!card.integrated);
    }

    /// The card keeps the place a previous run wrote down for its path.
    #[test]
    fn a_card_keeps_its_place_by_its_path() {
        let fake = FakeAdl::overdrive_n();
        let anchors = Anchors::default();
        drop(open(&fake, &anchors));
        let mut written = anchors.taken();
        assert_eq!(written.len(), 1, "a card with a path is recognised");
        written[0].slot = 2;
        anchors.publish(written);
        let backend = open(&fake, &anchors).expect("one card");
        assert_eq!(backend.describe()[0].prefix, "gpu/amd/2");
    }

    /// A card that stops answering leaves its sensors unavailable, and all
    /// of them silent is the backend failing.
    #[test]
    fn a_card_that_stops_answering_is_unavailable() {
        let fake = FakeAdl::overdrive_n();
        let mut backend = open(&fake, &Anchors::default()).expect("one card");
        fake.go_silent();
        let mut readings = Readings::new();
        assert!(backend.read(&mut readings).is_err());
        assert_eq!(value(&readings, "gpu/amd/0/temp/edge"), None);
        assert!(
            readings
                .get(&SensorId::new("gpu/amd/0/temp/edge").unwrap())
                .is_some(),
            "unavailable, not absent"
        );
    }

    fn path(bus: u8) -> String {
        format!("PCI\\VEN_1002&DEV_73BF&SUBSYS_0E3A1002&REV_C1\\6&2B0B8C8F&0&0000000{bus}")
    }

    /// ADL's path and Windows' instance contain one another, whatever the
    /// case; an empty path matches nothing.
    #[test]
    fn a_card_is_matched_to_the_adapter_its_path_names() {
        let instances = [path(9), path(1).to_ascii_lowercase()];
        assert_eq!(
            matched(&[path(1), path(9)], &instances),
            vec![Some(1), Some(0)]
        );
        assert_eq!(matched(&[String::new()], &instances), vec![None]);
        assert_eq!(matched(&[path(5)], &instances), vec![None]);
    }

    /// Two cards whose paths both name one adapter are left unmatched
    /// rather than one guessed.
    #[test]
    fn an_adapter_two_cards_name_is_neither_s() {
        let short = "PCI\\VEN_1002&DEV_73BF".to_owned();
        let instances = [path(1)];
        assert_eq!(
            matched(&[short.clone(), short], &instances),
            vec![None, None]
        );
    }

    /// Every path makes an identifier that survives `SensorId`.
    #[test]
    fn every_quantity_makes_an_identifier() {
        for (_, path, _, _) in QUANTITIES {
            let text = format!("{PREFIX}/0/{path}");
            assert!(SensorId::new(text.clone()).is_ok(), "{text}");
        }
    }
}
