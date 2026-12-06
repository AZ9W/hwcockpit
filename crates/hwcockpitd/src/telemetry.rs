// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The processor's telemetry as readings (ADR-0184): temperatures, the
//! regulators' power and the memory's bandwidth from the out-of-band
//! telemetry of an Intel Core Ultra processor, through `IntelOOBMSM`
//! (`hwcockpit_hw::cpu::telemetry`).
//!
//! # Where they are offered
//!
//! Each reading under the prefix of what it measures - two sources may not
//! share a prefix (`prefixes_collide` in `crates/hwcockpit-engine/src/backends.rs`),
//! so each is offered and read by the source that already holds it:
//!
//! - **the processor** (`cpu/0`): the PCH, the system agent, the IPU, the
//!   display engine, the VPU and the media engine (`cpu/0/temp/pch` and the
//!   rest), the package's power by the telemetry's counter
//!   (`cpu/0/power/package-telemetry`) and the cores' regulator's
//!   (`cpu/0/power/vr-ia`). Read by the part that sweeps the cores, on its
//!   thread (ADR-0140): never on the emergency rule's, and never the rule's
//!   source (ADR-0020);
//! - **the memory** (`memory/0`): the DRAM's temperature
//!   (`memory/0/temp/dram`) and the memory's and the I/O's read and write
//!   throughput (`memory/0/throughput/read`, `write`, `io-read`,
//!   `io-write`);
//! - **the graphics in the processor** (`gpu/intel/<n>`, the one adapter
//!   without memory of its own): its die's minimum and maximum
//!   (`temp/die-min`, `temp/die-max`) and its regulator's power
//!   (`power/vr-gt`). Where no such adapter is read, under the processor:
//!   `cpu/0/temp/graphics-min`, `graphics-max`, `cpu/0/power/vr-gt`.
//!
//! What each source offers is settled at the start, by the discovery: a
//! pair of regions the table knows, its normal region's samples, and the
//! package's energy only where the processor's own counter gave the unit.
//!
//! # One device, three readers
//!
//! The module is loaded once. Its executor sits behind a lock of this
//! process ([`Shared`]), and each of the three sources reads its own words
//! through it, with a [`Sampler`] of its own - its own heartbeat, its own
//! counters - on its own thread. A read of BAR0 is a memory access and takes
//! no bus lock; the lock here only keeps the three from using the executor
//! at once.
//!
//! # What is said
//!
//! `system.info` carries the discovery in `processor.telemetry`
//! ([`ProcessorTelemetry`]): every region's GUID, which are read and why
//! not, the sensors. On a processor the module does not load on, nothing is
//! said at all. Readings that rest on Intel's description alone - every
//! GUID but Meteor Lake's two - and Meteor Lake's throughputs - the
//! memory's until a second machine confirms its scale, the I/O's not yet
//! judged - carry "from tables" ([`trust`]).

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use hwcockpit_engine::backend::{Readings, SensorDescriptor};
use hwcockpit_engine::model::{SensorId, SensorKind, SensorValue};
use hwcockpit_hw::cpu::telemetry::discovery::{Found, NotRead};
use hwcockpit_hw::cpu::telemetry::table::{self, Measure, Quantity};
use hwcockpit_hw::cpu::telemetry::{self, Discovery, Identity, Sampler, TelemetryError, Words};
use hwcockpit_hw::cpu::{Processor, Vendor};
use hwcockpit_ipc::{ProcessorTelemetry, SourceTrust, TelemetryRegion, TelemetrySensors};
use tracing::{info, warn};

/// The device, shared by the sources that read it.
pub(crate) type Shared = Arc<Mutex<Box<dyn Words + Send>>>;

/// Which source a reading belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Host {
    /// `cpu/0`.
    Processor,
    /// `memory/0`.
    Memory,
    /// The graphics in the processor, `gpu/intel/<n>`.
    Graphics,
}

/// Where a quantity goes, by whether the graphics in the processor is read:
/// its host and the end of its identifier.
fn placed(quantity: Quantity, graphics: bool) -> Option<(Host, &'static str, &'static str)> {
    use Quantity as Q;
    Some(match quantity {
        Q::PchTemperature => (Host::Processor, "temp/pch", "PCH"),
        Q::SystemAgentTemperature => (Host::Processor, "temp/system-agent", "System Agent"),
        Q::IpuTemperature => (Host::Processor, "temp/ipu", "IPU"),
        Q::DisplayTemperature => (Host::Processor, "temp/display", "Display Engine"),
        Q::VpuTemperature => (Host::Processor, "temp/vpu", "VPU"),
        Q::MediaTemperature => (Host::Processor, "temp/media", "Media Engine"),
        Q::PackageEnergy => (
            Host::Processor,
            "power/package-telemetry",
            "CPU Package Power (Telemetry)",
        ),
        Q::IaEnergy => (Host::Processor, "power/vr-ia", "CPU IA Regulator Power"),
        Q::DramTemperature => (Host::Memory, "temp/dram", "DRAM"),
        Q::MemoryRead => (Host::Memory, "throughput/read", "Memory Read"),
        Q::MemoryWrite => (Host::Memory, "throughput/write", "Memory Write"),
        Q::IoRead => (Host::Memory, "throughput/io-read", "I/O Read"),
        Q::IoWrite => (Host::Memory, "throughput/io-write", "I/O Write"),
        Q::GraphicsMinimum if graphics => (Host::Graphics, "temp/die-min", "GPU Die Min"),
        Q::GraphicsMaximum if graphics => (Host::Graphics, "temp/die-max", "GPU Die Max"),
        Q::GtEnergy if graphics => (Host::Graphics, "power/vr-gt", "GPU GT Regulator Power"),
        Q::GraphicsMinimum => (Host::Processor, "temp/graphics-min", "GPU Die Min"),
        Q::GraphicsMaximum => (Host::Processor, "temp/graphics-max", "GPU Die Max"),
        Q::GtEnergy => (Host::Processor, "power/vr-gt", "GPU GT Regulator Power"),
        Q::Crystal => return None,
    })
}

/// The engine's kind for a quantity.
fn kind_of(quantity: Quantity) -> SensorKind {
    match quantity.measure() {
        Measure::Power => SensorKind::Power,
        Measure::Throughput => SensorKind::Throughput,
        Measure::Temperature | Measure::Heartbeat => SensorKind::Temperature,
    }
}

/// One sensor of a share.
#[derive(Debug, Clone)]
struct Sensor {
    quantity: Quantity,
    id: SensorId,
    name: &'static str,
}

/// What one source reads of the telemetry: its sensors and a sampler of its
/// own, over the shared device.
pub(crate) struct Share {
    device: Shared,
    sampler: Sampler,
    sensors: Vec<Sensor>,
}

impl std::fmt::Debug for Share {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Share")
            .field("sensors", &self.sensors)
            .finish_non_exhaustive()
    }
}

impl Share {
    /// The sensors, as the source describes them.
    pub(crate) fn descriptors(&self) -> Vec<SensorDescriptor> {
        self.sensors
            .iter()
            .map(|sensor| SensorDescriptor {
                wiring: None,
                id: sensor.id.clone(),
                kind: kind_of(sensor.quantity),
                name: sensor.name.to_owned(),
            })
            .collect()
    }

    /// Their identifiers.
    pub(crate) fn ids(&self) -> Vec<SensorId> {
        self.sensors
            .iter()
            .map(|sensor| sensor.id.clone())
            .collect()
    }

    /// One pass: every sensor written, a value or missing.
    pub(crate) fn read(&mut self, out: &mut Readings) {
        let values = {
            let device = self.device.lock().unwrap_or_else(PoisonError::into_inner);
            self.sampler.read(device.as_ref(), Instant::now())
        };
        for sensor in &self.sensors {
            let value = values
                .iter()
                .find(|(quantity, _)| *quantity == sensor.quantity)
                .and_then(|(_, value)| *value)
                .filter(|value| value.is_finite())
                .map_or_else(SensorValue::unavailable, SensorValue::valid);
            out.set(sensor.id.clone(), value);
        }
    }
}

/// What the start found: what `system.info` says, and each source's share.
#[derive(Debug, Default)]
pub(crate) struct Opened {
    /// For `processor.telemetry`; `None` where the module does not load.
    pub(crate) facts: Option<ProcessorTelemetry>,
    pub(crate) processor: Option<Share>,
    pub(crate) memory: Option<Share>,
    pub(crate) graphics: Option<Share>,
}

/// Opens the telemetry (ADR-0184): on an Intel processor with the driver
/// usable, loads the module and walks the discovery, each under
/// `Global\Access_PCI`. `package_unit` is the joules a count of the
/// processor's own energy counter, `graphics` the prefix of the graphics in
/// the processor where it is read. A failure is said and ends nothing.
pub(crate) fn open(
    processor: &Processor,
    driver_usable: bool,
    package_unit: Option<f64>,
    graphics: Option<&str>,
) -> Opened {
    if processor.vendor != Vendor::Intel || !driver_usable {
        return Opened::default();
    }
    let library = match hwcockpit_hw::pawnio::Library::shared() {
        Ok(library) => library,
        Err(problem) => {
            warn!(%problem, "the processor's telemetry cannot be read without PawnIO");
            return Opened::default();
        }
    };
    let device = match telemetry::open(library) {
        Ok(device) => device,
        Err(TelemetryError::NotLoaded(problem)) => {
            // The usual answer on every processor the module does not name:
            // nothing is shown and nothing is said beyond this line.
            info!(%problem, "the telemetry's module does not load on this machine - nothing is read (ADR-0184)");
            return Opened::default();
        }
        Err(problem) => {
            warn!(%problem, "the processor's telemetry could not be opened");
            return Opened::default();
        }
    };
    let identity = device.identity();
    let discovery = device.discover();
    let device: Shared = Arc::new(Mutex::new(Box::new(device)));
    opened_with(identity, discovery, &device, package_unit, graphics)
}

/// Past the opening: what the discovery says, and the shares - apart, so a
/// test can hand in a built image.
pub(crate) fn opened_with(
    identity: Identity,
    discovery: Result<Discovery, TelemetryError>,
    device: &Shared,
    package_unit: Option<f64>,
    graphics: Option<&str>,
) -> Opened {
    let name = format!("{:04X}:{:04X}", identity.vendor, identity.device);
    let said =
        |state: &str, reason: Option<&str>, regions: Vec<TelemetryRegion>| ProcessorTelemetry {
            state: state.to_owned(),
            reason: reason.map(str::to_owned),
            device: name.clone(),
            family: None,
            measured: false,
            regions,
            sensors: TelemetrySensors::default(),
        };
    let discovery = match discovery {
        Ok(discovery) => discovery,
        Err(problem) => {
            warn!(%problem, "the telemetry's discovery could not be read - nothing is read (ADR-0184)");
            let reason = match problem {
                TelemetryError::Lock(_) => "lock",
                TelemetryError::NotLoaded(_) | TelemetryError::Module(_) => "module",
            };
            return Opened {
                facts: Some(said("failed", Some(reason), Vec::new())),
                ..Opened::default()
            };
        }
    };
    let regions: Vec<TelemetryRegion> = discovery
        .regions
        .iter()
        .map(|region| TelemetryRegion {
            guid: region.entry.guid,
            offset: region.entry.offset,
            known: region.layout.is_some(),
            read: region.not_read.is_none(),
            reason: region.not_read.map(|why| why.code().to_owned()),
        })
        .collect();
    for region in &discovery.regions {
        info!(
            guid = format!("{:#010x}", region.entry.guid),
            offset = format!("{:#x}", region.entry.offset),
            read = region.not_read.is_none(),
            reason = region.not_read.map(NotRead::code),
            "a telemetry region"
        );
    }
    if let Some(problem) = discovery.problem {
        warn!(
            problem,
            "the telemetry's discovery table was not walked - nothing is read"
        );
        return Opened {
            facts: Some(said("not_walked", Some(problem), regions)),
            ..Opened::default()
        };
    }
    let Some(found) = discovery.found().first().copied() else {
        info!(
            "the telemetry names no pair of regions HardwareCockpit's table knows - nothing is read (ADR-0184)"
        );
        return Opened {
            facts: Some(said("unknown", None, regions)),
            ..Opened::default()
        };
    };

    let mut facts = said("reading", None, regions);
    facts.family = Some(found.family.slug.to_owned());
    facts.measured = found.family.normal.measured;
    let processor = share(found, device, Host::Processor, package_unit, graphics);
    let memory = share(found, device, Host::Memory, package_unit, graphics);
    let graphics_share = share(found, device, Host::Graphics, package_unit, graphics);
    for share in [&processor, &memory, &graphics_share].into_iter().flatten() {
        for sensor in &share.sensors {
            say(&mut facts.sensors, sensor.quantity, sensor.id.as_str());
        }
    }
    info!(
        family = found.family.slug,
        measured = facts.measured,
        sensors = [&processor, &memory, &graphics_share]
            .into_iter()
            .flatten()
            .map(|share| share.sensors.len())
            .sum::<usize>(),
        "the processor's telemetry is read - never the emergency rule's source (ADR-0184)"
    );
    Opened {
        facts: Some(facts),
        processor,
        memory,
        graphics: graphics_share,
    }
}

/// The share of `host`: its quantities of the pair, or `None` where it has
/// none.
fn share(
    found: Found,
    device: &Shared,
    host: Host,
    package_unit: Option<f64>,
    graphics: Option<&str>,
) -> Option<Share> {
    let prefix = match host {
        Host::Processor => "cpu/0",
        Host::Memory => "memory/0",
        Host::Graphics => graphics?,
    };
    let wanted: Vec<Quantity> = Quantity::SENSORS
        .into_iter()
        .filter(|quantity| {
            placed(*quantity, graphics.is_some()).is_some_and(|(at, _, _)| at == host)
        })
        .collect();
    let sampler = Sampler::new(found, &wanted, package_unit);
    let sensors: Vec<Sensor> = sampler
        .offered()
        .into_iter()
        .filter_map(|quantity| {
            let (_, end, name) = placed(quantity, graphics.is_some())?;
            let id = SensorId::new(format!("{prefix}/{end}")).ok()?;
            Some(Sensor { quantity, id, name })
        })
        .collect();
    (!sensors.is_empty()).then(|| Share {
        device: Arc::clone(device),
        sampler,
        sensors,
    })
}

/// Puts a sensor into what `system.info` says.
fn say(sensors: &mut TelemetrySensors, quantity: Quantity, id: &str) {
    let id = Some(id.to_owned());
    match quantity {
        Quantity::PchTemperature => sensors.pch = id,
        Quantity::SystemAgentTemperature => sensors.system_agent = id,
        Quantity::IpuTemperature => sensors.ipu = id,
        Quantity::DisplayTemperature => sensors.display = id,
        Quantity::VpuTemperature => sensors.vpu = id,
        Quantity::MediaTemperature => sensors.media = id,
        Quantity::DramTemperature => sensors.dram = id,
        Quantity::GraphicsMinimum => sensors.graphics_min = id,
        Quantity::GraphicsMaximum => sensors.graphics_max = id,
        Quantity::PackageEnergy => sensors.package_power = id,
        Quantity::IaEnergy => sensors.ia_power = id,
        Quantity::GtEnergy => sensors.gt_power = id,
        Quantity::MemoryRead => sensors.memory_read = id,
        Quantity::MemoryWrite => sensors.memory_write = id,
        Quantity::IoRead => sensors.io_read = id,
        Quantity::IoWrite => sensors.io_write = id,
        Quantity::Crystal => {}
    }
}

/// The sensors that carry "from tables" (ADR-0184), per quantity and pair as
/// the table says ([`Layout::unproven`](hwcockpit_hw::cpu::telemetry::table::Layout::unproven)):
/// on Meteor Lake the memory's and the I/O's throughput, on every other pair
/// every sensor. A pair the table does not name has every sensor marked.
pub(crate) fn trust(telemetry: &ProcessorTelemetry) -> Vec<SourceTrust> {
    use Quantity as Q;
    let layout = telemetry
        .family
        .as_deref()
        .and_then(table::family)
        .map(|family| family.normal);
    let sensors = &telemetry.sensors;
    [
        (Q::PchTemperature, &sensors.pch),
        (Q::SystemAgentTemperature, &sensors.system_agent),
        (Q::IpuTemperature, &sensors.ipu),
        (Q::DisplayTemperature, &sensors.display),
        (Q::VpuTemperature, &sensors.vpu),
        (Q::MediaTemperature, &sensors.media),
        (Q::DramTemperature, &sensors.dram),
        (Q::GraphicsMinimum, &sensors.graphics_min),
        (Q::GraphicsMaximum, &sensors.graphics_max),
        (Q::PackageEnergy, &sensors.package_power),
        (Q::IaEnergy, &sensors.ia_power),
        (Q::GtEnergy, &sensors.gt_power),
        (Q::MemoryRead, &sensors.memory_read),
        (Q::MemoryWrite, &sensors.memory_write),
        (Q::IoRead, &sensors.io_read),
        (Q::IoWrite, &sensors.io_write),
    ]
    .into_iter()
    .filter(|(quantity, _)| layout.is_none_or(|layout| layout.unproven(*quantity)))
    .filter_map(|(_, id)| id.clone())
    .map(|id| SourceTrust {
        prefix: id,
        trust: "from-tables".to_owned(),
    })
    .collect()
}

/// The notebook's telemetry, built for the tests of this and the sources
/// that read it.
#[cfg(test)]
pub(crate) mod made {
    use super::*;
    use hwcockpit_hw::HwError;

    /// The notebook's device as a built image: the two Meteor Lake regions,
    /// their samples set by `words`.
    pub(crate) struct Image {
        words: std::collections::HashMap<u32, u32>,
        crystal: u64,
    }

    impl Words for Image {
        fn word(&self, offset: u32) -> Result<u32, HwError> {
            // The crystal count of Meteor Lake's fixed region (`0x6000 + 8`).
            if offset == 0x6008 {
                return Ok(u32::try_from(self.crystal & 0xFFFF_FFFF).unwrap_or(0));
            }
            if offset == 0x600C {
                return Ok(u32::try_from(self.crystal >> 32).unwrap_or(0));
            }
            Ok(self.words.get(&offset).copied().unwrap_or(0))
        }
    }

    pub(crate) fn image(crystal: u64) -> Image {
        let mut words = std::collections::HashMap::new();
        // Container 19 of the normal region at 0x62E8: PCH 59, DRAM 62, SA
        // 62, IPU, display, VPU, media 60.
        words.insert(0x62E8 + 19 * 8, 0x3C3E_3E3B);
        words.insert(0x62E8 + 19 * 8 + 4, 0x003C_3C3C);
        // Container 20: the graphics die 55 and 58.
        words.insert(0x62E8 + 20 * 8, 0x0000_3A37);
        Image { words, crystal }
    }

    pub(crate) fn identity() -> Identity {
        Identity {
            vendor: 0x8086,
            device: 0x7D0D,
            place: (0, 0x0A, 0),
            bar: 0,
            mapped: 0x1_0000,
        }
    }

    /// The notebook's discovery, built as its dump lays it out.
    pub(crate) fn notebook() -> Discovery {
        use hwcockpit_hw::cpu::telemetry::discovery::{Entry, NotRead, Region};
        use hwcockpit_hw::cpu::telemetry::table;
        let region = |guid: u32, offset: u32, not_read: Option<NotRead>| Region {
            entry: Entry {
                at: 0x9000,
                access: 2,
                kind: 0,
                version: 0,
                records: 0,
                record_dwords: 0,
                guid,
                bar: 0,
                offset,
            },
            layout: table::layout(guid),
            not_read,
        };
        Discovery {
            dvsec: None,
            problem: None,
            regions: vec![
                region(0x1306_70B2, 0x62E8, None),
                region(0x1A06_7002, 0x1_60C8, Some(NotRead::UnknownGuid)),
                region(0x1306_71B2, 0x6000, None),
                region(0x1A06_7102, 0x1_6000, Some(NotRead::UnknownGuid)),
            ],
        }
    }

    pub(crate) fn shared(crystal: u64) -> Shared {
        Arc::new(Mutex::new(Box::new(image(crystal)) as Box<dyn Words + Send>))
    }

    /// The notebook's shares, the graphics read as `gpu/intel/0`, over a
    /// device whose crystal count is `crystal`.
    pub(crate) fn opened(crystal: u64) -> (Opened, Shared) {
        let device = shared(crystal);
        let opened = opened_with(
            identity(),
            Ok(notebook()),
            &device,
            Some(1.0 / 16384.0),
            Some("gpu/intel/0"),
        );
        (opened, device)
    }
}

#[cfg(test)]
mod tests {
    use super::made::{identity, image, notebook, shared};
    use super::*;
    use hwcockpit_hw::HwError;
    use std::time::Duration;

    fn ids(share: Option<&Share>) -> Vec<String> {
        share.map_or_else(Vec::new, |share| {
            share
                .ids()
                .iter()
                .map(|id| id.as_str().to_owned())
                .collect()
        })
    }

    /// On the notebook, with the graphics read as `gpu/intel/0`: each
    /// reading under the prefix of what it measures.
    #[test]
    fn the_sensors_are_where_they_belong() {
        let device = shared(1);
        let opened = opened_with(
            identity(),
            Ok(notebook()),
            &device,
            Some(1.0 / 16384.0),
            Some("gpu/intel/0"),
        );
        assert_eq!(
            ids(opened.processor.as_ref()),
            [
                "cpu/0/temp/pch",
                "cpu/0/temp/system-agent",
                "cpu/0/temp/ipu",
                "cpu/0/temp/display",
                "cpu/0/temp/vpu",
                "cpu/0/temp/media",
                "cpu/0/power/package-telemetry",
                "cpu/0/power/vr-ia",
            ]
        );
        assert_eq!(
            ids(opened.memory.as_ref()),
            [
                "memory/0/temp/dram",
                "memory/0/throughput/io-read",
                "memory/0/throughput/io-write",
                "memory/0/throughput/write",
                "memory/0/throughput/read",
            ]
        );
        assert_eq!(
            ids(opened.graphics.as_ref()),
            [
                "gpu/intel/0/temp/die-min",
                "gpu/intel/0/temp/die-max",
                "gpu/intel/0/power/vr-gt",
            ]
        );
        let facts = opened.facts.expect("said");
        assert_eq!(facts.state, "reading");
        assert_eq!(facts.device, "8086:7D0D");
        assert_eq!(facts.family.as_deref(), Some("meteor_lake"));
        assert!(facts.measured);
        assert_eq!(facts.regions.len(), 4);
        assert_eq!(
            facts
                .regions
                .iter()
                .map(|region| (region.guid, region.read, region.known))
                .collect::<Vec<_>>(),
            [
                (0x1306_70B2, true, true),
                (0x1A06_7002, false, false),
                (0x1306_71B2, true, true),
                (0x1A06_7102, false, false),
            ]
        );
        assert_eq!(facts.regions[1].reason.as_deref(), Some("unknown_guid"));
        assert_eq!(facts.sensors.dram.as_deref(), Some("memory/0/temp/dram"));
        assert_eq!(
            facts.sensors.graphics_max.as_deref(),
            Some("gpu/intel/0/temp/die-max")
        );
        // The rule's source is not among them.
        for share in [&opened.processor, &opened.memory, &opened.graphics]
            .into_iter()
            .flatten()
        {
            assert!(
                share
                    .ids()
                    .iter()
                    .all(|id| id.as_str() != "cpu/0/temp/package"),
            );
        }
    }

    /// Without the graphics read, its three go under the processor; without
    /// the package's unit, the package's power is not offered.
    #[test]
    fn without_the_graphics_and_the_unit_the_rest_stays() {
        let device = shared(1);
        let opened = opened_with(identity(), Ok(notebook()), &device, None, None);
        let processor = ids(opened.processor.as_ref());
        assert!(processor.contains(&"cpu/0/temp/graphics-min".to_owned()));
        assert!(processor.contains(&"cpu/0/temp/graphics-max".to_owned()));
        assert!(processor.contains(&"cpu/0/power/vr-gt".to_owned()));
        assert!(!processor.contains(&"cpu/0/power/package-telemetry".to_owned()));
        assert!(opened.graphics.is_none());
    }

    /// The readings, a moving heartbeat apart; missing while it stands.
    #[test]
    fn a_share_reads_and_a_standing_heartbeat_is_missing() {
        let device = shared(100);
        let opened = opened_with(identity(), Ok(notebook()), &device, None, None);
        let mut processor = opened.processor.expect("a share");
        let pch = SensorId::new("cpu/0/temp/pch").expect("an id");
        let mut out = Readings::default();
        processor.read(&mut out);
        assert_eq!(
            out.get(&pch).and_then(SensorValue::as_valid),
            None,
            "first pass"
        );
        std::thread::sleep(Duration::from_millis(20));
        *device.lock().expect("not poisoned") = Box::new(image(200));
        let mut out = Readings::default();
        processor.read(&mut out);
        assert_eq!(out.get(&pch).and_then(SensorValue::as_valid), Some(59.0));
        let mut out = Readings::default();
        processor.read(&mut out);
        assert_eq!(
            out.get(&pch).and_then(SensorValue::as_valid),
            None,
            "standing"
        );
    }

    /// Meteor Lake's temperatures and powers are measured and carry no mark;
    /// its throughputs carry "from tables". Every sensor of another pair
    /// does, and every sensor of a pair the table does not name.
    #[test]
    fn the_unproven_and_the_unmeasured_carry_from_tables() {
        let device = shared(1);
        let facts = opened_with(
            identity(),
            Ok(notebook()),
            &device,
            Some(1.0 / 16384.0),
            Some("gpu/intel/0"),
        )
        .facts
        .expect("said");
        let marked: Vec<String> = trust(&facts)
            .into_iter()
            .map(|source| source.prefix)
            .collect();
        assert_eq!(
            marked,
            [
                "memory/0/throughput/read",
                "memory/0/throughput/write",
                "memory/0/throughput/io-read",
                "memory/0/throughput/io-write",
            ]
        );
        for family in [
            Some("lunar_lake"),
            Some("nova_lake"),
            Some("arrow_lake"),
            None,
        ] {
            let mut other = facts.clone();
            other.family = family.map(str::to_owned);
            let all = trust(&other);
            assert_eq!(all.len(), 16, "{family:?}");
            assert!(all.iter().all(|source| source.trust == "from-tables"));
        }
    }

    /// A discovery that names no pair the table knows is said, and nothing is
    /// offered; one that could not be read is said as failed.
    #[test]
    fn nothing_known_is_said_and_offers_nothing() {
        let device = shared(1);
        let mut unknown = notebook();
        unknown
            .regions
            .retain(|region| region.entry.guid != 0x1306_71B2);
        let opened = opened_with(identity(), Ok(unknown), &device, None, None);
        assert!(opened.processor.is_none() && opened.memory.is_none());
        assert_eq!(opened.facts.expect("said").state, "unknown");
        let failed = opened_with(
            identity(),
            Err(TelemetryError::Lock(HwError::Busy("busy".to_owned()))),
            &device,
            None,
            None,
        );
        let facts = failed.facts.expect("said");
        assert_eq!(
            (facts.state.as_str(), facts.reason.as_deref()),
            ("failed", Some("lock"))
        );
    }
}
