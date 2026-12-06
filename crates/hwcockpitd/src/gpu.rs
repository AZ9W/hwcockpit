// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The graphics in the processor as a backend (ADR-0024).
//!
//! Sensors only, no controls: the load of every engine and the highest of
//! them, the memory, the power, and clock, temperature and voltage where
//! Intel's library gives them. And on the graphics in a processor whose
//! telemetry is read (ADR-0184, `telemetry.rs`): the die's minimum and
//! maximum temperature (`temp/die-min`, `temp/die-max`) and its regulator's
//! power (`power/vr-gt`). Everything that touches the adapter is in
//! `hwcockpit_hw::gpu`; this only turns a reading into what the engine
//! expects, under identifiers of the form `gpu/intel/<n>/…`.

use hwcockpit_config::{Anchor, Places};
use hwcockpit_engine::backend::{
    BackendError, Inventory, Readings, SensorDescriptor, SensorSource,
};
use hwcockpit_engine::model::{SensorId, SensorKind, SensorValue};
use hwcockpit_hw::gpu::{Graphics, IntelGraphics, Reading};
use hwcockpit_hw::modules::{MODULE_RELEASE, ModuleSource};
use hwcockpit_hw::pawnio::Library;
use hwcockpit_ipc::{GraphicsInfo, GraphicsSensors, ModuleInfo};
use tracing::{info, warn};

use crate::graphics::{Found, GraphicsClass};
use crate::slots::{Anchored, Anchors, places};

/// The graphics in an Intel processor as one of the graphics classes
/// (ADR-0178): one source per adapter, no report section of its own.
pub(crate) struct Class;

impl GraphicsClass for Class {
    fn section(&self) -> &'static str {
        "gpu_intel"
    }

    fn stored<'c>(&self, places: &'c Places) -> &'c Vec<Anchor> {
        &places.gpu_intel
    }

    fn stored_mut<'c>(&self, places: &'c mut Places) -> &'c mut Vec<Anchor> {
        &mut places.gpu_intel
    }

    fn anchors<'a>(&self, anchored: &'a Anchored) -> &'a Anchors {
        &anchored.gpu_intel
    }

    fn open(&self, driver_usable: bool, anchors: &Anchors) -> Option<Box<dyn Found>> {
        let found = opened_with(driver_usable, anchors, GpuBackend::open);
        (!found.is_empty()).then(|| Box::new(found) as Box<dyn Found>)
    }
}

/// The adapters found: each a sampled source of its own (ADR-0024).
impl Found for Vec<GpuBackend> {
    fn describe(&self) -> Vec<GraphicsInfo> {
        self.iter().map(GpuBackend::describe).collect()
    }

    fn sampled(self: Box<Self>) -> Vec<Box<dyn SensorSource>> {
        self.into_iter()
            .map(|adapter| Box::new(adapter) as Box<dyn SensorSource>)
            .collect()
    }

    /// The one adapter without memory of its own: the graphics in the
    /// processor, where the processor's telemetry has its die (ADR-0184).
    /// None where there are two such, or none.
    fn processor_graphics(&self) -> Option<String> {
        let mut integrated = self.iter().filter(|adapter| adapter.integrated());
        let one = integrated.next()?;
        integrated.next().is_none().then(|| one.prefix.clone())
    }

    fn with_telemetry(
        &mut self,
        share: crate::telemetry::Share,
    ) -> Option<crate::telemetry::Share> {
        let Some(prefix) = self.processor_graphics() else {
            return Some(share);
        };
        match self.iter_mut().find(|adapter| adapter.prefix == prefix) {
            Some(adapter) => {
                adapter.telemetry = Some(share);
                None
            }
            None => Some(share),
        }
    }
}

/// The graphics in the processor (ADR-0024), said in the log, with the
/// opening handed in: [`GpuBackend::open`] at the start, and in a test
/// whatever the machine is to answer.
///
/// D3DKMT and Intel's library need no driver from HardwareCockpit; the power does,
/// and is left out without it. The PawnIO library stays loaded for the life of
/// the process, as for the processor (`cpu.rs`).
pub(crate) fn opened_with(
    driver_usable: bool,
    anchors: &Anchors,
    open: impl FnOnce(
        Option<&'static Library>,
        &Anchors,
    ) -> Result<Vec<GpuBackend>, hwcockpit_hw::HwError>,
) -> Vec<GpuBackend> {
    let library: Option<&'static Library> = if driver_usable {
        Library::shared().ok()
    } else {
        None
    };
    match open(library, anchors) {
        Ok(found) => {
            for adapter in &found {
                let described = adapter.describe();
                info!(
                    graphics = adapter.name(),
                    pci = described.pci.as_deref().unwrap_or("?"),
                    sensors = adapter.sensor_count(),
                    power = described.sensors.power.is_some(),
                    library = described.library.is_some(),
                    "graphics bound"
                );
            }
            found
        }
        Err(error) => {
            warn!(problem = %error, "the graphics could not be read");
            Vec::new()
        }
    }
}

/// What one sensor of the adapter is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    /// The load of the engine at this position.
    Engine(usize),
    Total,
    SharedUsed,
    SharedTotal,
    DedicatedUsed,
    Power,
    Clock,
    Temperature,
    Voltage,
}

/// One sensor: its identifier, what it is, and how it is described.
#[derive(Debug, Clone)]
struct Sensor {
    id: SensorId,
    slot: Slot,
    kind: SensorKind,
    name: String,
}

/// The graphics of an Intel processor, read through `hwcockpit_hw`.
pub(crate) struct GpuBackend {
    /// The adapter: [`IntelGraphics`] in the service, a made-up one in a
    /// test.
    graphics: Box<dyn Graphics>,
    prefix: String,
    sensors: Vec<Sensor>,
    /// The processor's telemetry of this adapter's die (ADR-0184), where it
    /// is the graphics in the processor and the telemetry is read.
    telemetry: Option<crate::telemetry::Share>,
}

impl GpuBackend {
    /// The graphics this machine has, each keeping the place it was given.
    ///
    /// `library` is PawnIO, for the power; without it the rest is read all
    /// the same. Nothing at all where D3DKMT cannot be reached - which is
    /// said in the log by the caller.
    ///
    /// **The number is a place, not a position**. It used to be the index in
    /// the enumeration, so a card taken out of a machine moved the one behind
    /// it into curves that were never about it. Now an adapter is recognised by
    /// its device instance path and keeps what it held, and a place whose
    /// adapter is absent stays empty rather than being handed on.
    pub(crate) fn open(
        library: Option<&'static Library>,
        anchors: &Anchors,
    ) -> Result<Vec<Self>, hwcockpit_hw::HwError> {
        let found = IntelGraphics::find(library)?
            .into_iter()
            .map(|graphics| Box::new(graphics) as Box<dyn Graphics>)
            .collect();
        Ok(Self::placed(found, anchors))
    }

    /// The adapters found, each at its place - [`Self::open`] after the
    /// finding, and the seam the tests hand made-up adapters in through.
    pub(crate) fn placed(found: Vec<Box<dyn Graphics>>, anchors: &Anchors) -> Vec<Self> {
        // Recognised by the device instance path, not by where it came in the
        // enumeration (`crate::slots::places`).
        let marks: Vec<_> = found
            .iter()
            .map(|graphics| Some(graphics.fingerprint()))
            .collect();
        let (given, table) = places(&marks, &anchors.taken());
        anchors.publish(table);
        found
            .into_iter()
            .zip(given)
            .filter_map(|(graphics, slot)| Self::with(graphics, slot as usize))
            .collect()
    }

    fn with(graphics: Box<dyn Graphics>, number: usize) -> Option<Self> {
        let prefix = format!("gpu/intel/{number}");
        let mut sensors = Vec::new();
        let mut add = |path: &str, slot: Slot, kind: SensorKind, name: String| -> Option<()> {
            sensors.push(Sensor {
                id: SensorId::new(format!("{prefix}/{path}")).ok()?,
                slot,
                kind,
                name,
            });
            Some(())
        };

        add(
            "load/total",
            Slot::Total,
            SensorKind::Load,
            "GPU Load".to_owned(),
        )?;
        for (index, engine) in graphics.engines().iter().enumerate() {
            add(
                &format!("load/{}", engine.slug),
                Slot::Engine(index),
                SensorKind::Load,
                format!("GPU {}", engine.name),
            )?;
        }
        add(
            "data/shared-used",
            Slot::SharedUsed,
            SensorKind::Data,
            "GPU Shared Memory Used".to_owned(),
        )?;
        add(
            "data/shared-total",
            Slot::SharedTotal,
            SensorKind::Data,
            "GPU Shared Memory Total".to_owned(),
        )?;
        if graphics.dedicated() {
            add(
                "data/dedicated-used",
                Slot::DedicatedUsed,
                SensorKind::Data,
                "GPU Dedicated Memory Used".to_owned(),
            )?;
        }
        if graphics.power_source().is_some() {
            add(
                "power/gt",
                Slot::Power,
                SensorKind::Power,
                "GPU Power".to_owned(),
            )?;
        }
        let telemetry = graphics.telemetry();
        if telemetry.clock {
            add(
                "clock/core",
                Slot::Clock,
                SensorKind::Clock,
                "GPU Core".to_owned(),
            )?;
        }
        if telemetry.temperature {
            add(
                "temp/core",
                Slot::Temperature,
                SensorKind::Temperature,
                "GPU Core".to_owned(),
            )?;
        }
        if telemetry.voltage {
            add(
                "volt/core",
                Slot::Voltage,
                SensorKind::Voltage,
                "GPU Core".to_owned(),
            )?;
        }

        Some(Self {
            graphics,
            prefix,
            sensors,
            telemetry: None,
        })
    }

    /// Whether it has no memory of its own: the graphics in the processor.
    pub(crate) fn integrated(&self) -> bool {
        !self.graphics.dedicated()
    }

    /// The adapter's name, for the log.
    pub(crate) fn name(&self) -> &str {
        self.graphics.name()
    }

    /// How many sensors it has, for the log.
    pub(crate) fn sensor_count(&self) -> usize {
        self.sensors.len()
    }

    /// The adapter as `system.info` describes it (ADR-0024).
    pub(crate) fn describe(&self) -> GraphicsInfo {
        let id_of = |slot: Slot| {
            self.sensors
                .iter()
                .find(|sensor| sensor.slot == slot)
                .map(|sensor| sensor.id.as_str().to_owned())
        };
        let (vendor, device) = self.graphics.pci();
        GraphicsInfo {
            vendor: "intel".to_owned(),
            name: self.graphics.name().to_owned(),
            integrated: true,
            pci: vendor
                .zip(device)
                .map(|(vendor, device)| format!("{vendor:04X}:{device:04X}")),
            prefix: self.prefix.clone(),
            sensors: GraphicsSensors {
                total: id_of(Slot::Total),
                engines: self
                    .sensors
                    .iter()
                    .filter(|sensor| matches!(sensor.slot, Slot::Engine(_)))
                    .map(|sensor| sensor.id.as_str().to_owned())
                    .collect(),
                shared_used: id_of(Slot::SharedUsed),
                shared_total: id_of(Slot::SharedTotal),
                dedicated_used: id_of(Slot::DedicatedUsed),
                // A size comes from a card's own interface (ADR-0161); nothing here reports one.
                dedicated_total: None,
                power: id_of(Slot::Power),
                clock: id_of(Slot::Clock),
                temperature: id_of(Slot::Temperature),
                voltage: id_of(Slot::Voltage),
                // The graphics in a processor has no fan of its own.
                fan_speed: None,
            },
            power_module: self.graphics.power_source().map(|source| ModuleInfo {
                name: hwcockpit_hw::modules::INTEL_MSR.name.to_owned(),
                release: MODULE_RELEASE.to_owned(),
                file: match source {
                    ModuleSource::File { path, .. } => Some(path.display().to_string()),
                    ModuleSource::Embedded => None,
                },
                sha256: match source {
                    ModuleSource::File { sha256, .. } => Some(sha256.clone()),
                    ModuleSource::Embedded => None,
                },
            }),
            library: self
                .sensors
                .iter()
                .any(|sensor| {
                    matches!(sensor.slot, Slot::Clock | Slot::Temperature | Slot::Voltage)
                })
                .then(|| "ControlLib.dll".to_owned()),
            // No card: the limits of ADR-0215 are a card's, and the
            // processor's graphics report none (the Arc answers noughts).
            throttle_celsius: None,
            highest_celsius: None,
        }
    }
}

/// The value of one sensor in a reading.
fn value_of(reading: &Reading, slot: Slot) -> Option<f64> {
    #[expect(
        clippy::cast_precision_loss,
        reason = "bytes of graphics memory, far inside what an f64 holds exactly"
    )]
    let bytes = |value: Option<u64>| value.map(|value| value as f64);
    match slot {
        Slot::Engine(index) => reading.engines.get(index).copied().flatten().map(f64::from),
        Slot::Total => reading.total.map(f64::from),
        Slot::SharedUsed => bytes(reading.shared_used),
        Slot::SharedTotal => bytes(reading.shared_total),
        Slot::DedicatedUsed => bytes(reading.dedicated_used),
        Slot::Power => reading.power_watts,
        Slot::Clock => reading.telemetry.clock_mhz,
        Slot::Temperature => reading.telemetry.temperature_celsius,
        Slot::Voltage => reading.telemetry.voltage,
    }
}

impl SensorSource for GpuBackend {
    fn id(&self) -> &str {
        &self.prefix
    }

    fn enumerate(&mut self) -> Result<Inventory, BackendError> {
        let mut sensors: Vec<SensorDescriptor> = self
            .sensors
            .iter()
            .map(|sensor| SensorDescriptor {
                wiring: None,
                id: sensor.id.clone(),
                kind: sensor.kind,
                name: sensor.name.clone(),
            })
            .collect();
        // The processor's telemetry of its die, after its own (ADR-0184).
        if let Some(telemetry) = &self.telemetry {
            sensors.extend(telemetry.descriptors());
        }
        Ok(Inventory {
            sensors,
            controls: Vec::new(),
        })
    }

    fn read(&mut self, out: &mut Readings) -> Result<(), BackendError> {
        // The telemetry by itself: the adapter's interfaces have nothing to
        // do with it (ADR-0184).
        if let Some(telemetry) = &mut self.telemetry {
            telemetry.read(out);
        }
        match self.graphics.read() {
            Ok(reading) => {
                for sensor in &self.sensors {
                    // Missing is missing, never nought: the first load of an
                    // engine, a power the module could not read.
                    let value = value_of(&reading, sensor.slot)
                        .filter(|value| value.is_finite())
                        .map_or_else(SensorValue::unavailable, SensorValue::valid);
                    out.set(sensor.id.clone(), value);
                }
                Ok(())
            }
            Err(error) => {
                for sensor in &self.sensors {
                    out.set(sensor.id.clone(), SensorValue::unavailable());
                }
                Err(BackendError::Access(error.to_string()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each slot reads its own part of a reading, and an engine without a
    /// value yet is missing rather than idle.
    #[test]
    fn a_reading_is_taken_apart_by_slot() {
        let reading = Reading {
            engines: vec![None, Some(12.5)],
            total: Some(12.5),
            shared_used: Some(1_048_576),
            shared_total: None,
            dedicated_used: None,
            power_watts: Some(0.25),
            telemetry: hwcockpit_hw::gpu::igcl::Telemetry {
                clock_mhz: Some(800.0),
                temperature_celsius: None,
                voltage: None,
            },
        };
        assert_eq!(value_of(&reading, Slot::Engine(0)), None);
        assert_eq!(value_of(&reading, Slot::Engine(1)), Some(12.5));
        assert_eq!(value_of(&reading, Slot::Engine(7)), None);
        assert_eq!(value_of(&reading, Slot::Total), Some(12.5));
        assert_eq!(value_of(&reading, Slot::SharedUsed), Some(1_048_576.0));
        assert_eq!(value_of(&reading, Slot::SharedTotal), None);
        assert_eq!(value_of(&reading, Slot::Power), Some(0.25));
        assert_eq!(value_of(&reading, Slot::Clock), Some(800.0));
        assert_eq!(value_of(&reading, Slot::Temperature), None);
    }

    // The backend over made-up adapters (`crate::testing::FakeIntel`),
    // pinned before the graphics classes are cut along one trait (ADR-0178).

    use crate::testing::{FakeIntel, intel_graphics};

    /// Each adapter is a source of its own, `gpu/intel/<slot>`, with its
    /// sensors in this order, and reads them.
    #[test]
    fn each_adapter_is_a_source_of_its_own() {
        let mut found = intel_graphics(
            vec![FakeIntel::arc().at(1), FakeIntel::arc().at(2)],
            &Anchors::default(),
        );
        let ids: Vec<&str> = found.iter().map(SensorSource::id).collect();
        assert_eq!(ids, ["gpu/intel/0", "gpu/intel/1"]);

        let first = &mut found[0];
        let inventory = first.enumerate().expect("enumerates");
        assert_eq!(
            inventory.controls,
            [] as [hwcockpit_engine::ControlDescriptor; 0]
        );
        let sensors: Vec<&str> = inventory.sensors.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(
            sensors,
            [
                "gpu/intel/0/load/total",
                "gpu/intel/0/load/3d",
                "gpu/intel/0/load/copy",
                "gpu/intel/0/data/shared-used",
                "gpu/intel/0/data/shared-total",
                "gpu/intel/0/power/gt",
                "gpu/intel/0/clock/core",
                "gpu/intel/0/temp/core",
            ]
        );

        let mut readings = Readings::new();
        first.read(&mut readings).expect("reads");
        let value = |id: &str| {
            readings
                .get(&SensorId::new(id).expect("an id"))
                .and_then(SensorValue::as_valid)
        };
        assert_eq!(value("gpu/intel/0/load/total"), Some(12.5));
        assert_eq!(value("gpu/intel/0/power/gt"), Some(1.5));
        assert_eq!(value("gpu/intel/0/temp/core"), Some(45.0));
    }

    /// ADR-0184: the one adapter without memory of its own takes the
    /// processor's telemetry of its die, offers it after its own and reads
    /// it; with two such adapters neither is taken for the processor's, and
    /// the share is handed back.
    #[test]
    fn the_graphics_in_the_processor_takes_its_die_s_telemetry() {
        let (opened, device) = crate::telemetry::made::opened(1);
        let share = opened.graphics.expect("a share");
        let mut found: Box<dyn Found> =
            Box::new(intel_graphics(vec![FakeIntel::arc()], &Anchors::default()));
        assert_eq!(found.processor_graphics().as_deref(), Some("gpu/intel/0"));
        assert!(found.with_telemetry(share).is_none(), "taken");
        let mut sources = found.sampled();
        let adapter = &mut sources[0];
        let sensors: Vec<String> = adapter
            .enumerate()
            .expect("enumerates")
            .sensors
            .iter()
            .map(|sensor| sensor.id.as_str().to_owned())
            .collect();
        assert_eq!(
            sensors[sensors.len() - 3..],
            [
                "gpu/intel/0/temp/die-min",
                "gpu/intel/0/temp/die-max",
                "gpu/intel/0/power/vr-gt",
            ]
        );
        adapter.read(&mut Readings::new()).expect("reads");
        *device.lock().expect("not poisoned") = Box::new(crate::telemetry::made::image(2));
        let mut readings = Readings::new();
        adapter.read(&mut readings).expect("reads");
        let value = |id: &str| {
            readings
                .get(&SensorId::new(id).expect("an id"))
                .and_then(SensorValue::as_valid)
        };
        assert_eq!(value("gpu/intel/0/temp/die-max"), Some(58.0));
        assert_eq!(value("gpu/intel/0/temp/die-min"), Some(55.0));

        let (opened, _) = crate::telemetry::made::opened(1);
        let mut two: Box<dyn Found> = Box::new(intel_graphics(
            vec![FakeIntel::arc().at(1), FakeIntel::arc().at(2)],
            &Anchors::default(),
        ));
        assert_eq!(two.processor_graphics(), None);
        assert!(
            two.with_telemetry(opened.graphics.expect("a share"))
                .is_some()
        );
    }

    /// An adapter keeps its place by its device instance path: the first of two
    /// taken out, the second keeps its place, and a new one does not get the
    /// absent one's.
    #[test]
    fn an_adapter_keeps_its_place_by_its_instance_path() {
        let anchors = Anchors::default();
        drop(intel_graphics(
            vec![FakeIntel::arc().at(1), FakeIntel::arc().at(2)],
            &anchors,
        ));
        assert_eq!(anchors.taken().len(), 2, "both recognised");

        let again = intel_graphics(
            vec![FakeIntel::arc().at(2), FakeIntel::arc().at(3)],
            &anchors,
        );
        let prefixes: Vec<String> = again
            .iter()
            .map(|adapter| adapter.describe().prefix)
            .collect();
        assert_eq!(prefixes, ["gpu/intel/1", "gpu/intel/2"]);
        let slots: Vec<u32> = anchors.taken().iter().map(|anchor| anchor.slot).collect();
        assert_eq!(slots, [0, 1, 2], "the absent one keeps its place");
    }

    /// What `system.info` says of an adapter, field by field.
    #[test]
    fn an_adapter_is_described_field_by_field() {
        let found = intel_graphics(vec![FakeIntel::arc()], &Anchors::default());
        let described = serde_json::to_value(found[0].describe()).expect("serialises");
        assert_eq!(
            described,
            serde_json::json!({
                "vendor": "intel",
                "name": "Intel(R) Arc(TM) Graphics",
                "integrated": true,
                "pci": "8086:7D55",
                "prefix": "gpu/intel/0",
                "sensors": {
                    "total": "gpu/intel/0/load/total",
                    "engines": ["gpu/intel/0/load/3d", "gpu/intel/0/load/copy"],
                    "shared_used": "gpu/intel/0/data/shared-used",
                    "shared_total": "gpu/intel/0/data/shared-total",
                    "power": "gpu/intel/0/power/gt",
                    "clock": "gpu/intel/0/clock/core",
                    "temperature": "gpu/intel/0/temp/core"
                },
                "power_module": {
                    "name": hwcockpit_hw::modules::INTEL_MSR.name,
                    "release": MODULE_RELEASE
                },
                "library": "ControlLib.dll"
            })
        );
    }
}
