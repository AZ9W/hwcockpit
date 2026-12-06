// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The processor's temperature as a backend (ADR-0020).
//!
//! Sensors and no controls: `cpu/0/temp/package` on Intel, `cpu/0/temp/tctl`
//! on AMD - the source of the emergency rule (`emergency.rs`) and the
//! temperature the presets follow first - and `cpu/0/power/package` where the
//! package counts its energy. Everything that touches the processor's
//! registers is in `hwcockpit_hw`; this only turns a reading into what the
//! engine expects.
//!
//! # Two parts (ADR-0140)
//!
//! What the emergency rule needs - the package's temperature, and the loads
//! its plausibility check reads (ADR-0081) - costs a call or two and binds
//! the thread to nothing. The temperature, voltage and clock of every core
//! cost a visit to each core, and on a machine whose processors are all busy
//! a visit waits its turn. Read in one pass, the first was as old as the
//! second took: up to thirteen seconds under load, by the service's log, and
//! the rule without a source for as long. So the cores are a part of their
//! own ([`Cores`]), handed to the sampler, which reads it on another thread:
//! the cores may then be late without the package being late with them.
//!
//! # A measurement, for now
//!
//! The part that sweeps the cores also asks, once a minute, for the two
//! registers the throttling point is reckoned from, and writes what they say
//! to the log ([`Cores::throttle_asked_again`]). The service reads them once,
//! when it opens the processor, and one machine's firmware changed them hours
//! into a run (seen on 2026-10-13). Whether the service has to follow was left
//! open, to be decided with what these lines show; until then nothing follows
//! from them - the rule, its bounds and what `system.info` says stay those of
//! the start. **Since 2026-10-14 the service follows what they say**
//! (ADR-0151): where the registers say another throttling point, the part
//! takes it for its own reckoning and puts it into the shared
//! [`crate::throttle::Followed`], from which the package's reading on its
//! thread, the rule, `system.info` and the sessions take it.
//!
//! And a second one, since 2026-10-14: what the processor says of itself
//! while its package stands at or above that throttling point
//! ([`AtTheThrottle`]). The window showed a package at 94 °C on a machine
//! whose throttling point reads 92. The word the temperature is made of
//! carries the processor's own account in its low bits, so a line is written
//! when the package reaches the point and one when it is under it again -
//! how long, how hot, and in how many of the passes the processor said it
//! was holding itself back. From the reading the rule's source takes anyway:
//! not one register more is read for it.
//!
//! # The power limits (Intel, since 2026-10-20)
//!
//! What the processor says of its power is read once, when the backend
//! opens, and described in `system.info` as facts: the two power limits
//! with their windows, the design power, and the turbo steps
//! ([`CpuReadings::power_facts`]). The time a power limit held the package,
//! the cores or the memory back is a reading: `cpu/0/limited/package`,
//! `limited/cores` and `limited/memory`, each the share of the time between
//! two readings, in percent, where its register answers
//! ([`LimitedTime`]). Nothing of it feeds the emergency rule, and none of it
//! is written: the power limit is read through the module's read and never
//! through its write, which HardwareCockpit cannot call (`cpu/calls.rs` in
//! `hwcockpit-hw`).
//!
//! # The cores on AMD (ADR-0183, since 2026-10-20)
//!
//! The same part sweeps an AMD processor's cores, through a second handle as
//! on Intel: per core the voltage it asks for (`cpu/0/volt/core-<n>`, named
//! "CPU Core #n VID" because it is a request and not a measurement), its
//! clock (`cpu/0/clock/core-<n>`) and its power (`cpu/0/power/core-<n>`);
//! no temperature per core. And, where the model's words are known and the
//! processor passes them on, the core and SoC voltage the board's regulator
//! reports (`cpu/0/volt/svi2-core`, `cpu/0/volt/svi2-soc`). None of it feeds
//! the emergency rule, whose source stays Tctl (ADR-0020).
//!
//! # The clock while awake (decided on 2026-10-22)
//!
//! A core's clock sensor, `cpu/0/clock/core-<n>`, carries the clock it ran
//! at while it was awake, on AMD and on Intel alike
//! ([`Cores::write_sweep`]). From 2026-10-21 it carried the effective clock
//! instead, sleep included; on 2026-10-22 it was decided to go back, since
//! the effective clock reads 1 to 270 MHz at idle on the notebook's Intel
//! and 4 to 105 MHz on the Ryzen machine, a figure that confuses in the
//! window, and "Takt" is to mean one thing on every machine. The effective
//! clock stays measured ([`CoreReading::effective_mhz`]), for the probe and
//! the diagnostic report, and is not offered as a sensor. The processor's
//! clock on its page is the window's mean over these sensors, so it follows
//! them.
//!
//! # The SMU's power table (ADR-0183, since 2026-10-20)
//!
//! On an AMD processor whose table layout is known, and only while
//! `general.smu_table` is on: TDC, EDC, the fabric, uncore and memory clocks
//! and the SoC's temperature (`cpu/0/current/tdc` and the rest, `smu.rs`).
//! Read by the part that sweeps the cores, after them, on its thread - an SMU
//! command never holds up the package's reading - and offered by this
//! backend only once the part has checked the first table: the backend says
//! it [`changed`](SensorSource::changed) and is enumerated again. Never the
//! emergency rule's source.
//!
//! # The telemetry (ADR-0184, since 2026-10-20)
//!
//! On an Intel processor the module `IntelOOBMSM` loads on: the PCH, the
//! system agent, the IPU, the display, the VPU and the media engine
//! (`cpu/0/temp/pch` and the rest), the package's power by the telemetry's
//! counter and the cores' regulator's (`telemetry.rs`). Settled at the start
//! and read by the part that sweeps the cores, after the SMU's table, on its
//! thread. Never the emergency rule's source.

use hwcockpit_engine::backend::{
    BackendError, Inventory, Readings, SensorDescriptor, SensorSource, SlowPart,
};
use hwcockpit_engine::model::{SensorId, SensorKind, SensorValue};
use hwcockpit_hw::cpu::{
    CoreReading, CoreVoltage, CpuReadings, Limit, PackageStatus, PowerFacts, ThrottleNow, Vendor,
};

use crate::throttle::{Followed, Point};
use hwcockpit_hw::modules::{MODULE_RELEASE, ModuleSource};
use hwcockpit_hw::pawnio::Library;
use hwcockpit_hw::rapl::{self, Domain, EnergyCounter, LimitedTime};
use hwcockpit_ipc::{ModuleInfo, PowerInfo, PowerLimit, PowerLimits, ProcessorInfo};
use std::time::{Duration, Instant};
use tracing::{info, warn};

/// Prefix of this backend's identifiers.
const PREFIX: &str = "cpu/0";

/// How long the throttling point's registers are left alone between two
/// readings of them ([`Cores::throttle_asked_again`]).
const THROTTLE_ASKED_EVERY: Duration = Duration::from_secs(60);

/// The notice for a throttling point that moved and was followed
/// (ADR-0151): from, to, and the offset it came of. A code, so that the ring
/// buffer keeps it whatever the log's level says and the window's events
/// page can show it (ADR-0057).
pub(crate) const THROTTLE_POINT_CHANGED: &str = "throttle_point_changed";

/// What the part that sweeps the cores is called in a report (ADR-0140).
const CORES: &str = "cores";

/// The names of the regulator's two voltages (AMD's SVI2 telemetry,
/// ADR-0183).
const REGULATOR_CORE: &str = "CPU Core (SVI2)";
const REGULATOR_SOC: &str = "CPU SoC (SVI2)";

/// What the package did while it stood at or above its throttling point - a
/// measurement (the module's head says why).
///
/// One stretch at a time: from the pass that finds the package at the point
/// to the first one that finds it under it. A reading that is not valid
/// neither starts nor ends one.
#[derive(Debug, Default)]
struct AtTheThrottle {
    /// The stretch that is running, if one is.
    running: Option<Stretch>,
}

/// One stretch at or above the throttling point.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Stretch {
    since: Instant,
    hottest: f32,
    /// Every status word of the stretch laid over the others.
    seen: u64,
    passes: u32,
    /// The passes in which the processor said it was holding itself back.
    throttling: u32,
    /// The passes in which it said a power limit was holding it back.
    power_limited: u32,
}

/// What a pass has to say, if anything.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Crossed {
    /// The package reached the point with this pass.
    Reached,
    /// It is under it again; the stretch that ended, and how long it was.
    Left(Stretch, Duration),
}

impl AtTheThrottle {
    /// Takes one reading of the package in, against where it throttles.
    fn pass(&mut self, now: Instant, status: &PackageStatus, throttle: f32) -> Option<Crossed> {
        let celsius = status.celsius?;
        if celsius < throttle {
            let ended = self.running.take()?;
            return Some(Crossed::Left(
                ended,
                now.saturating_duration_since(ended.since),
            ));
        }
        let first = self.running.is_none();
        let stretch = self.running.get_or_insert(Stretch {
            since: now,
            hottest: celsius,
            seen: 0,
            passes: 0,
            throttling: 0,
            power_limited: 0,
        });
        stretch.hottest = stretch.hottest.max(celsius);
        stretch.seen |= status.word;
        stretch.passes += 1;
        stretch.throttling += u32::from(status.throttling());
        stretch.power_limited += u32::from(status.power_limited());
        first.then_some(Crossed::Reached)
    }

    /// Writes what a pass had to say.
    ///
    /// `status` is the low half of the word, where everything but the
    /// readout is: written as read, because only three of its bits are
    /// named here and the others may be what explains a line.
    fn say(crossed: Crossed, status: &PackageStatus, throttle: f32) {
        match crossed {
            Crossed::Reached => info!(
                celsius = status.celsius,
                throttle_celsius = throttle,
                status = format_args!("{:#06x}", status.word & 0xFFFF),
                throttling = status.throttling(),
                power_limited = status.power_limited(),
                critical_logged = status.critical_logged(),
                "the package reached its throttling point"
            ),
            Crossed::Left(stretch, lasted) => info!(
                lasted_s = lasted.as_secs_f32(),
                hottest_celsius = stretch.hottest,
                throttle_celsius = throttle,
                passes = stretch.passes,
                throttling_passes = stretch.throttling,
                power_limited_passes = stretch.power_limited,
                status_seen = format_args!("{:#06x}", stretch.seen & 0xFFFF),
                "the package is under its throttling point again"
            ),
        }
    }
}

/// The time a power limit held one domain back, as a sensor (Intel).
struct Limited {
    counter: LimitedTime,
    id: SensorId,
    name: &'static str,
    domain: Domain,
}

/// The domains whose limited time is offered: slug and name.
const LIMITED: [(Domain, &str, &str); 3] = [
    (Domain::Package, "package", "CPU Package Power Limited"),
    (Domain::Cores, "cores", "CPU Cores Power Limited"),
    (Domain::Memory, "memory", "CPU Memory Power Limited"),
];

/// The processor's particulars for `system.info` (ADR-0285): stepping,
/// threads, caches and instruction sets from the processor and Windows, the
/// socket from the firmware's table. Read once at the start; no driver.
pub(crate) fn particulars() -> hwcockpit_ipc::ProcessorParticulars {
    let found = hwcockpit_hw::cpu::particulars::Particulars::this_one();
    // A table Windows does not hand out names no socket; the rest stands.
    let socket = hwcockpit_hw::memory::firmware::read_processor_socket()
        .ok()
        .flatten();
    said_particulars(&found, socket)
}

/// The particulars as the protocol says them.
fn said_particulars(
    found: &hwcockpit_hw::cpu::particulars::Particulars,
    socket: Option<&str>,
) -> hwcockpit_ipc::ProcessorParticulars {
    use hwcockpit_hw::cpu::particulars::Ways;
    hwcockpit_ipc::ProcessorParticulars {
        stepping: found.stepping,
        threads: found.threads,
        socket: socket.map(str::to_owned),
        caches: found
            .caches
            .iter()
            .map(|cache| hwcockpit_ipc::ProcessorCache {
                level: cache.level,
                kind: cache.kind.slug().to_owned(),
                bytes: cache.bytes,
                ways: match cache.ways {
                    Ways::Count(count) => Some(count),
                    Ways::Unknown | Ways::Full => None,
                },
                fully_associative: cache.ways == Ways::Full,
                count: cache.count,
            })
            .collect(),
        instruction_sets: found
            .instruction_sets
            .iter()
            .map(|&slug| slug.to_owned())
            .collect(),
    }
}

/// The processor's temperature, read through PawnIO.
pub(crate) struct CpuBackend {
    temperature: CpuReadings,
    sensor: SensorId,
    /// The measurement of what happens at the throttling point.
    at_the_throttle: AtTheThrottle,
    /// The throttling point of now, where the processor reports one, and
    /// how often it had changed when this handle last took it (ADR-0151).
    followed: Option<(Followed, u64)>,
    /// The package's power and its sensor, where the package counts its
    /// energy.
    power: Option<(EnergyCounter, SensorId)>,
    /// The other domains the processor counts the energy of - the cores, the
    /// memory, the platform - each with its sensor and its name, where the
    /// register answers and has counted (`EnergyCounter::open`).
    domains: Vec<(EnergyCounter, SensorId, &'static str)>,
    /// What the processor said of its power limits, its design power and
    /// its turbo steps when the backend opened: facts for `system.info`.
    facts: PowerFacts,
    /// The time a power limit held the package, the cores or the memory
    /// back, each where its register answers (`LimitedTime::open`).
    limited: Vec<Limited>,
    /// The mean of the loads per core, where they are read: the processor's
    /// load as one number, for a curve or a chart that wants one.
    load_total: Option<SensorId>,
    /// The hottest core and the mean of the cores, with their names - kept
    /// here as well as in the part that reads them, like `core_sensors`,
    /// because the part is handed to the sampler.
    core_summary: Vec<(SensorId, &'static str)>,
    /// One sensor per core, in the order the processor lists them.
    ///
    /// Settled once, when the backend opens: how many cores answered then is
    /// how many sensors there are for the life of the process.
    core_sensors: Vec<SensorId>,
    /// One sensor per core's voltage, in the same order as `core_sensors`.
    ///
    /// Per core and not one for the package: on a hybrid processor the
    /// cores do not share a rail, and the package-wide register reads
    /// nought there (`per_core_voltage`). Shorter than the cores where the
    /// cores at the end give no voltage ([`voltage_cores`]).
    voltage_sensors: Vec<SensorId>,
    /// How the operating system ranks each core, in the same order as
    /// `core_sensors` (ADR-0050).
    ///
    /// Settled when the backend opens, like the sensor lists: a core does not
    /// change class while the machine runs. Empty where the topology could not
    /// be read.
    core_classes: Vec<u8>,
    /// Whether `voltage_sensors` are what each core asks for (AMD's VID,
    /// ADR-0183) rather than what the processor reports it at.
    voltages_requested: bool,
    /// One sensor per core's clock, in the same order as `core_sensors`.
    clock_sensors: Vec<SensorId>,
    /// One sensor per core's power, in the processor's order (AMD).
    power_sensors: Vec<SensorId>,
    /// The regulator's core and SoC voltage, with their names, where the
    /// processor passes them on (AMD, ADR-0183).
    regulator_sensors: Vec<(SensorId, &'static str)>,
    /// One sensor per core's load, in the same order (ADR-0049).
    load_sensors: Vec<SensorId>,
    /// One sensor per chiplet that answered, on AMD (ADR-0045).
    ///
    /// Settled the same way, and named after the chiplet's own index rather
    /// than its place in this list: where chiplet 0 is absent and 1 answers,
    /// the one that answers is still chiplet 1.
    chiplet_sensors: Vec<SensorId>,
    /// The sweep over the cores, until the sampler takes it (ADR-0140).
    ///
    /// `None` where there are no cores to sweep - a topology that could not
    /// be read, a second handle the driver would not give - and from the
    /// moment [`SensorSource::slow_part`] has handed it out. While it is
    /// here, [`SensorSource::read`] reads it with the rest, after everything
    /// else: a backend nobody took the part from still reports its cores.
    cores: Option<Cores>,
    /// The SMU's power table, on an AMD processor it is offered for
    /// (ADR-0183): what it offers now, shared with the part that
    /// reads it. `None` everywhere else.
    smu: Option<crate::smu::Shared>,
    /// How many changes of what the table offers the last enumeration saw.
    smu_seen: u64,
    /// The part that reads the table, until the sampler takes it with the
    /// cores: read on their thread, never on this one (ADR-0140, ADR-0141).
    smu_part: Option<crate::smu::Part>,
    /// The processor's telemetry (ADR-0184): what it offers under this
    /// prefix, settled at the start.
    telemetry_sensors: Vec<SensorDescriptor>,
    /// The share that reads it, until the sampler takes it with the cores:
    /// read on their thread, never on this one (ADR-0140).
    telemetry_part: Option<crate::telemetry::Share>,
    /// The NPU's load (ADR-0215), where the processor has one: its
    /// sensor, settled at the start.
    npu_sensor: Option<SensorDescriptor>,
    /// The part that reads it, until the sampler takes it with the cores.
    npu_part: Option<crate::npu::Part>,
}

/// The cores, the SMU's table and the telemetry, read together on one thread
/// apart from the package (ADR-0140): the cores first, as they were before
/// the others.
struct Apart {
    cores: Option<Cores>,
    smu: Option<crate::smu::Part>,
    telemetry: Option<crate::telemetry::Share>,
    npu: Option<crate::npu::Part>,
}

impl SlowPart for Apart {
    fn name(&self) -> &str {
        CORES
    }

    fn sensors(&self) -> Vec<SensorId> {
        let mut sensors = self.cores.as_ref().map(Cores::sensors).unwrap_or_default();
        if self.smu.is_some() {
            sensors.extend(crate::smu::Part::sensors());
        }
        if let Some(telemetry) = &self.telemetry {
            sensors.extend(telemetry.ids());
        }
        if let Some(npu) = &self.npu {
            sensors.push(npu.id());
        }
        sensors
    }

    fn read(&mut self, out: &mut Readings) -> Result<(), BackendError> {
        let outcome = self.cores.as_mut().map_or(Ok(()), |cores| cores.read(out));
        // After the cores, so that they never wait for the SMU. Its own
        // failures are its own: a value it could not read is missing, and
        // the cores are not.
        if let Some(smu) = &mut self.smu {
            smu.pass(out);
        }
        // And the telemetry, likewise (ADR-0184).
        if let Some(telemetry) = &mut self.telemetry {
            telemetry.read(out);
        }
        // And the NPU's load (ADR-0215).
        if let Some(npu) = &mut self.npu {
            npu.read(out);
        }
        outcome
    }
}

/// The temperature, voltage and clock of every core, read in one sweep.
///
/// With a handle to the driver of its own: it is read on another thread than
/// the package, and a handle belongs to one reader.
struct Cores {
    readings: CpuReadings,
    temperatures: Vec<SensorId>,
    /// The hottest core and the mean of the cores, worked out of each sweep:
    /// what a curve that should follow the cores rather than the package
    /// reads. `None` where there are no core temperatures.
    hottest: Option<SensorId>,
    average: Option<SensorId>,
    voltages: Vec<SensorId>,
    clocks: Vec<SensorId>,
    /// One per core's power, where the processor counts each core's energy
    /// (AMD, ADR-0183).
    powers: Vec<SensorId>,
    /// The core and SoC voltage the board's regulator reports, each where
    /// the processor passed it on when this was settled (AMD, ADR-0183).
    regulator_core: Option<SensorId>,
    regulator_soc: Option<SensorId>,
    /// When the throttling point's registers were last asked for; `None`
    /// until the first sweep on the sampler's thread.
    throttle_asked: Option<Instant>,
    /// Where a throttling point that moved is put for everybody else
    /// (ADR-0151); `None` where the processor reports none.
    followed: Option<Followed>,
}

impl Cores {
    /// Settles what the sweep offers by sweeping once.
    ///
    /// One sensor per core that answered at all, for each quantity the
    /// processor's vendor reads per core ([`CpuReadings::core_kinds`]): a
    /// temperature on Intel, a power on AMD, a voltage on both. A core
    /// whose reading is not valid still gets its sensor - it reports nothing
    /// through it, which is a different thing from not being there
    /// (ADR-0026). Clocks only where the processor gives the ratio they are
    /// reckoned from: the first sweep has none on any machine, so it cannot
    /// be what says.
    ///
    /// **The voltages are the exception** (asked for on 2026-10-24): the
    /// cores at the end of the list that gave no voltage in the first asks
    /// get no voltage sensor ([`voltage_cores`]). On the notebook's Core
    /// Ultra 7 155H the last two cores - by count its two low-power
    /// efficient cores (ADR-0049) - never give one, while the same visit
    /// reads their temperature and clock; the sensors stood there without a
    /// value, Min and Max included, for as long as the service ran.
    ///
    /// The regulator's two voltages where the processor passes them on now:
    /// a model whose words are not read, or a plane that says it does not
    /// report, has no sensor (ADR-0183).
    ///
    /// `None` where the sweep is empty: no topology.
    fn of(mut readings: CpuReadings) -> Option<Self> {
        let first = readings.per_core_sweep();
        let cores = first.len();
        if cores == 0 {
            return None;
        }
        let kinds = readings.core_kinds();
        let named_first = |count: usize, kind: &str| -> Vec<SensorId> {
            (0..count)
                .filter_map(|index| SensorId::new(format!("{PREFIX}/{kind}/core-{index}")).ok())
                .collect()
        };
        let named = |kind: &str| named_first(cores, kind);
        let named_if = |wanted: bool, kind: &str| if wanted { named(kind) } else { Vec::new() };
        let voltages = if kinds.voltage.is_some() {
            let volts: Vec<Option<f32>> = first.iter().map(|core| core.volts).collect();
            named_first(
                voltage_cores(&volts, || readings.per_core_voltage()),
                "volt",
            )
        } else {
            Vec::new()
        };
        let clocks = named_if(readings.clocks_are_read(), "clock");
        let temperatures = named_if(kinds.temperature, "temp");
        let regulator = readings.regulator();
        let plane = |volts: Option<f32>, slug: &str| {
            volts.and_then(|_| SensorId::new(format!("{PREFIX}/volt/{slug}")).ok())
        };
        let summary = |slug: &str| {
            (!temperatures.is_empty())
                .then(|| SensorId::new(format!("{PREFIX}/temp/{slug}")).ok())
                .flatten()
        };
        Some(Self {
            hottest: summary("core-max"),
            average: summary("core-average"),
            temperatures,
            voltages,
            clocks,
            powers: named_if(kinds.power, "power"),
            regulator_core: plane(regulator.core_volts, "svi2-core"),
            regulator_soc: plane(regulator.soc_volts, "svi2-soc"),
            readings,
            throttle_asked: None,
            followed: None,
        })
    }

    /// The throttling point's registers, read again where a minute has
    /// passed since the last time - and with the first sweep.
    ///
    /// `None` where it is not time, on a processor without the registers,
    /// and where the read failed: a measurement that did not come about is
    /// said in the log and is nobody's failure.
    ///
    /// Here and not with the package: this thread is the one that may be
    /// late (ADR-0140), and the rule's source is left to read what the rule
    /// needs and nothing else (ADR-0141).
    fn throttle_asked_again(&mut self, now: Instant) -> Option<ThrottleNow> {
        if self
            .throttle_asked
            .is_some_and(|last| now.saturating_duration_since(last) < THROTTLE_ASKED_EVERY)
        {
            return None;
        }
        self.throttle_asked = Some(now);
        match self.readings.throttle_now() {
            Ok(read) => read,
            Err(error) => {
                info!(
                    problem = %error,
                    "the processor's throttling point could not be read again"
                );
                None
            }
        }
    }

    /// Writes what the registers say now beside what they said at the
    /// start, so that a line can be read by itself.
    fn say_the_throttle(&self, now: &ThrottleNow) {
        // What this part reckons with: the point of the start until one has
        // been followed (ADR-0151), and the last one followed after that.
        let in_force = match self.readings.limit() {
            Limit::Throttle(celsius) => Some(celsius),
            Limit::Stated(_) | Limit::Unreported => None,
        };
        info!(
            temperature_target = format_args!("{:#x}", now.target),
            platform_info = format_args!("{:#x}", now.platform_info),
            tj_max_celsius = now.tj_max,
            tcc_offset_kelvin = now.tcc_offset,
            throttle_celsius = now.throttle(),
            throttle_in_force_celsius = in_force,
            moved = now.throttle() != in_force,
            "the processor's throttling point, read again"
        );
    }

    /// Takes a throttling point the registers say has moved, for this part's
    /// own reckoning and for everybody else (ADR-0151), and says so. Nothing
    /// where it has not moved, and nothing where the processor reports none.
    fn follow(&mut self, now: &ThrottleNow) {
        let (Some(followed), Some(tj_max), Some(throttle)) =
            (&self.followed, now.tj_max, now.throttle())
        else {
            return;
        };
        self.readings.follow(now);
        let point = Point { tj_max, throttle };
        if let Some(before) = followed.take(point) {
            info!(
                code = THROTTLE_POINT_CHANGED,
                from_celsius = before.throttle,
                to_celsius = point.throttle,
                tj_max_celsius = point.tj_max,
                offset_kelvin = point.offset(),
                "the processor's throttling point moved - the service follows it"
            );
        }
    }

    /// One sweep, written into `out`.
    ///
    /// A core the sweep did not come back with leaves its sensors unset, and
    /// whoever publishes the pass marks what is unset unavailable.
    fn read_into(&mut self, out: &mut Readings) {
        let sweep = self.readings.per_core_sweep();
        self.write_sweep(&sweep, out);
        // The regulator's two words, after the cores: three reads of the
        // management network, each under the bus lock (ADR-0183).
        if self.regulator_core.is_some() || self.regulator_soc.is_some() {
            let regulator = self.readings.regulator();
            if let Some(id) = &self.regulator_core {
                out.set(id.clone(), valued(regulator.core_volts));
            }
            if let Some(id) = &self.regulator_soc {
                out.set(id.clone(), valued(regulator.soc_volts));
            }
        }
    }

    /// What one sweep of the cores gave, written into `out`, each core's
    /// readings under its sensors.
    ///
    /// **A core's clock sensor carries its clock while awake**
    /// ([`CoreReading::mhz`]), on AMD and on Intel alike: decided on
    /// 2026-10-22, going back on the decision of 2026-10-21 that had it carry
    /// the effective clock, sleep included ([`CoreReading::effective_mhz`]).
    /// Measured at idle, the effective clock read 1 to 270 MHz on the
    /// notebook's Intel (on 2026-10-22) and 4 to 105 MHz on the Ryzen
    /// machine (on 2026-10-21), which confuses in the window; under load
    /// the two lie within 0.3 % of each other. That a core sleeps at idle the
    /// load and the power beside it show. The effective clock stays in the
    /// sweep, for the probe and the diagnostic report, and is not offered as
    /// a sensor. The identifiers stay `clock/core-<n>`.
    fn write_sweep(&self, sweep: &[CoreReading], out: &mut Readings) {
        // Of the cores that gave a valid temperature in this sweep: a core
        // that gave none is left out of both, and a sweep with none gives
        // neither (ADR-0026).
        let (hottest, mean) = hottest_and_mean(sweep.iter().map(|core| core.celsius));
        if let Some(id) = &self.hottest {
            out.set(id.clone(), valued(hottest));
        }
        if let Some(id) = &self.average {
            out.set(id.clone(), valued(mean));
        }
        for (index, core) in sweep.iter().enumerate() {
            if let Some(id) = self.temperatures.get(index) {
                out.set(id.clone(), valued(core.celsius));
            }
            if let Some(id) = self.voltages.get(index) {
                out.set(id.clone(), valued(core.volts));
            }
            // The first sweep after a start reports none: a clock is a
            // difference, and that sweep is where the pair to measure the
            // next one against is taken. The clock while awake, as above.
            if let Some(id) = self.clocks.get(index) {
                out.set(id.clone(), valued(core.mhz));
            }
            // A power is a difference as well, and the first sweep has none.
            if let Some(id) = self.powers.get(index) {
                out.set(id.clone(), valued(core.watts));
            }
        }
    }
}

/// How often the cores are asked for their voltage, at the most, before the
/// cores at the end of the list that never gave one are taken to have none
/// ([`voltage_cores`]).
const VOLTAGE_ASKS: usize = 3;

/// How many cores, counted from the first, are offered a voltage sensor: up
/// to and including the last one that gave a voltage in any of the first
/// [`VOLTAGE_ASKS`] asks.
///
/// `first` is what the sweep that settles the sensors gave; `again` asks
/// every core once more ([`CpuReadings::per_core_voltage`]) and is called
/// only while the last core has given none - on a processor whose every core
/// answers at once, not at all. A core that answers in one of the asks
/// keeps its sensor, whatever the others said: one that reads now and then
/// is not hidden.
///
/// A core without a voltage between cores with one keeps its sensor, and
/// reports nothing through it, as before. The window lays the lists of the
/// cores beside one another by place - place n is core n + 1 in each of them
/// (`ProcessorInfo::voltages` in `hwcockpit-ipc`) - so a gap would put every
/// later core's voltage beside the core before it.
///
/// LibreHardwareMonitor creates the sensor of every core's voltage and, at
/// every update, takes away the sensor of a core whose `IA32_PERF_STATUS`
/// read fails or whose voltage is nought, and gives it back once it answers
/// (`Hardware/Cpu/IntelCpu.cs`, lines 523-528 and 732-754, commit
/// dc51e75bd97b15ce17ded0885e67bad47be0765b; `Hardware/Hardware.cs`, lines
/// 110-121). The service settles its sensors when it opens, so the
/// question is asked there.
fn voltage_cores(first: &[Option<f32>], mut again: impl FnMut() -> Vec<Option<f32>>) -> usize {
    let mut answered: Vec<bool> = first.iter().map(Option::is_some).collect();
    for _ in 1..VOLTAGE_ASKS {
        if answered.last().is_none_or(|last| *last) {
            break;
        }
        for (slot, volts) in answered.iter_mut().zip(again()) {
            *slot |= volts.is_some();
        }
    }
    answered
        .iter()
        .rposition(|gave| *gave)
        .map_or(0, |last| last + 1)
}

/// A reading of the cores as a sensor's value: unavailable where the core
/// gave none.
fn valued(one: Option<f32>) -> SensorValue {
    one.map_or_else(SensorValue::unavailable, |value| {
        SensorValue::valid(f64::from(value))
    })
}

impl SlowPart for Cores {
    fn name(&self) -> &str {
        CORES
    }

    fn sensors(&self) -> Vec<SensorId> {
        self.temperatures
            .iter()
            .chain(&self.hottest)
            .chain(&self.average)
            .chain(&self.voltages)
            .chain(&self.clocks)
            .chain(&self.powers)
            .chain(&self.regulator_core)
            .chain(&self.regulator_soc)
            .cloned()
            .collect()
    }

    fn read(&mut self, out: &mut Readings) -> Result<(), BackendError> {
        self.read_into(out);
        // After the sweep, so that the cores never wait for it.
        if let Some(now) = self.throttle_asked_again(Instant::now()) {
            self.say_the_throttle(&now);
            self.follow(&now);
        }
        Ok(())
    }
}

impl CpuBackend {
    /// Opens the processor's temperature.
    ///
    /// `Ok(None)` for a processor this build cannot read - which leaves the
    /// emergency rule without a source, and that the caller has to say.
    pub(crate) fn open() -> Result<Option<Self>, hwcockpit_hw::HwError> {
        // The library stays loaded for the life of the process, as for the
        // mainboard (`hardware.rs`).
        let library: &'static Library = Library::shared()?;
        let Some(temperature) = CpuReadings::open(library)? else {
            return Ok(None);
        };
        // A second handle for the sweep over the cores, which is read on a
        // thread of its own (ADR-0140) - on AMD as well since ADR-0183, whose
        // opening reads Tctl and the chiplets once more under the bus lock.
        // Not getting one costs the cores and nothing else - the
        // alternative, reading them through the first handle and in the same
        // pass, is what the rule's source was kept waiting by.
        let cores = match CpuReadings::open(library) {
            Ok(second) => second,
            Err(error) => {
                warn!(
                    problem = %error,
                    "no second handle to the driver - the processor's cores are not read"
                );
                None
            }
        };
        let mut backend = Self::with(temperature, cores)?;
        // Not being able to read the power is no reason to lose the
        // temperature: without a counter, there is simply no power sensor.
        let counter =
            EnergyCounter::open(library, backend.temperature.processor(), Domain::Package)
                .ok()
                .flatten();
        backend.power = counter.and_then(|counter| {
            SensorId::new(format!("{PREFIX}/power/package"))
                .ok()
                .map(|id| (counter, id))
        });
        // The cores, the memory and the platform, each where its register
        // answers and has counted - the template's "CPU Cores", "CPU Memory"
        // and "CPU Platform" (`IntelCpu.cs`, lines 491-512). The graphics'
        // counter is the graphics unit's (`gpu.rs`), as the template reads it
        // there.
        for (domain, slug, name) in [
            (Domain::Cores, "cores", "CPU Cores Power"),
            (Domain::Memory, "memory", "CPU Memory Power"),
            (Domain::Platform, "platform", "CPU Platform Power"),
        ] {
            let opened = EnergyCounter::open(library, backend.temperature.processor(), domain)
                .ok()
                .flatten();
            if let (Some(counter), Ok(id)) =
                (opened, SensorId::new(format!("{PREFIX}/power/{slug}")))
            {
                backend.domains.push((counter, id, name));
            }
        }
        // The time a power limit held each domain back, where its register
        // answers: on a processor without one the read faults, comes back
        // as an error, and that domain has no sensor.
        for (domain, slug, name) in LIMITED {
            let opened = LimitedTime::open(library, backend.temperature.processor(), domain);
            match (opened, SensorId::new(format!("{PREFIX}/limited/{slug}"))) {
                (Ok(Some(counter)), Ok(id)) => backend.limited.push(Limited {
                    counter,
                    id,
                    name,
                    domain,
                }),
                (Err(error), _) => {
                    info!(domain = slug, problem = %error, "no limited time for this domain");
                }
                _ => {}
            }
        }
        backend.say_the_facts();
        Ok(Some(backend))
    }

    /// Writes what the processor said of its power to the log, once.
    fn say_the_facts(&self) {
        let facts = &self.facts;
        if facts == &PowerFacts::default() {
            return;
        }
        let limit = |limit: Option<rapl::PowerLimit>| {
            limit.map_or_else(
                || "none".to_owned(),
                |limit| {
                    format!(
                        "{:.3} W over {:.6} s{}{}",
                        limit.watts,
                        limit.window_s,
                        if limit.enabled { ", enabled" } else { "" },
                        if limit.clamped { ", clamped" } else { "" }
                    )
                },
            )
        };
        info!(
            pl1 = %limit(facts.limits.and_then(|limits| limits.first)),
            pl2 = %limit(facts.limits.and_then(|limits| limits.second)),
            locked = facts.limits.is_some_and(|limits| limits.locked),
            design_watts = ?facts.info.and_then(|info| info.design_watts),
            minimum_watts = ?facts.info.and_then(|info| info.minimum_watts),
            maximum_watts = ?facts.info.and_then(|info| info.maximum_watts),
            maximum_window_s = ?facts.info.and_then(|info| info.maximum_window_s),
            turbo_mhz = ?facts.turbo_mhz,
            limited = ?self.limited.iter().map(|limited| limited.id.as_str()).collect::<Vec<_>>(),
            "the processor's power limits, read"
        );
    }

    /// The cores' voltages, clocks and powers and the regulator's two
    /// voltages, in the inventory's order.
    fn push_core_readings(&self, sensors: &mut Vec<SensorDescriptor>) {
        // On AMD the voltage each core asks for, and named so: "VID", as
        // the template names it, because it is a request and not a
        // measurement (ADR-0183).
        for (index, id) in self.voltage_sensors.iter().enumerate() {
            sensors.push(SensorDescriptor {
                wiring: None,
                id: id.clone(),
                kind: SensorKind::Voltage,
                name: if self.voltages_requested {
                    format!("CPU Core #{} VID", index + 1)
                } else {
                    format!("CPU Core #{}", index + 1)
                },
            });
        }
        // Named as the cores are, because they are the cores. The kind is
        // what tells a megahertz from a degree, and a reader who wants both
        // of one core looks for one name. Each core's power (AMD) likewise.
        for (kind, list) in [
            (SensorKind::Clock, &self.clock_sensors),
            (SensorKind::Power, &self.power_sensors),
        ] {
            for (index, id) in list.iter().enumerate() {
                sensors.push(SensorDescriptor {
                    wiring: None,
                    id: id.clone(),
                    kind,
                    name: format!("CPU Core #{}", index + 1),
                });
            }
        }
        // The regulator's two voltages, which are the package's.
        for (id, name) in &self.regulator_sensors {
            sensors.push(SensorDescriptor {
                wiring: None,
                id: id.clone(),
                kind: SensorKind::Voltage,
                name: (*name).to_owned(),
            });
        }
    }

    /// The regulator's sensor of that name, if it is read.
    fn regulator_sensor(&self, name: &str) -> Option<String> {
        self.regulator_sensors
            .iter()
            .find(|(_, named)| *named == name)
            .map(|(id, _)| id.as_str().to_owned())
    }

    /// The sensor of the time a power limit held `domain` back, if it is
    /// read.
    fn limited_sensor(&self, domain: Domain) -> Option<String> {
        self.limited
            .iter()
            .find(|limited| limited.domain == domain)
            .map(|limited| limited.id.as_str().to_owned())
    }

    /// The throttling point of now, shared, where the processor reports one
    /// (ADR-0151): for the rule and `system.info` to follow.
    pub(crate) fn followed(&self) -> Option<Followed> {
        self.followed.as_ref().map(|(followed, _)| followed.clone())
    }

    /// The sensor of the package's power, if it is read.
    pub(crate) fn power_sensor(&self) -> Option<&SensorId> {
        self.power.as_ref().map(|(_, id)| id)
    }

    /// The sensor the emergency rule watches.
    pub(crate) fn sensor(&self) -> &SensorId {
        &self.sensor
    }

    /// Where the processor's own protection starts, if it says.
    pub(crate) fn limit(&self) -> Limit {
        self.temperature.limit()
    }

    /// The processor, for the log.
    pub(crate) fn temperature(&self) -> &CpuReadings {
        &self.temperature
    }

    /// The processor as `system.info` describes it (ADR-0020).
    pub(crate) fn describe(&self) -> ProcessorInfo {
        let temperature = &self.temperature;
        let processor = temperature.processor();
        ProcessorInfo {
            vendor: match processor.vendor {
                Vendor::Intel => "intel",
                Vendor::Amd => "amd",
                Vendor::Other => "other",
            }
            .to_owned(),
            brand: processor.brand.clone(),
            family: processor.family,
            model: processor.model,
            sensor: self.sensor.as_str().to_owned(),
            reading: temperature.reading().slug().to_owned(),
            tj_max_celsius: temperature.tj_max(),
            tcc_offset_kelvin: temperature.tcc_offset(),
            // Where the processor says it throttles: a figure AMD states
            // for the part is no report of the processor's, and reaches the
            // window as the emergency rule's basis and bound (ADR-0172).
            throttle_celsius: match temperature.limit() {
                Limit::Throttle(celsius) => Some(celsius),
                Limit::Stated(_) | Limit::Unreported => None,
            },
            module: ModuleInfo {
                name: temperature.module().to_owned(),
                release: MODULE_RELEASE.to_owned(),
                file: match temperature.module_source() {
                    Some(ModuleSource::File { path, .. }) => Some(path.display().to_string()),
                    Some(ModuleSource::Embedded) | None => None,
                },
                sha256: match temperature.module_source() {
                    Some(ModuleSource::File { sha256, .. }) => Some(sha256.clone()),
                    Some(ModuleSource::Embedded) | None => None,
                },
            },
            power: self.power_sensor().map(|id| id.as_str().to_owned()),
            cores: self
                .core_sensors
                .iter()
                .map(|id| id.as_str().to_owned())
                .collect(),
            chiplets: self
                .chiplet_sensors
                .iter()
                .map(|id| id.as_str().to_owned())
                .collect(),
            voltages: self
                .voltage_sensors
                .iter()
                .map(|id| id.as_str().to_owned())
                .collect(),
            clocks: self
                .clock_sensors
                .iter()
                .map(|id| id.as_str().to_owned())
                .collect(),
            powers: self
                .power_sensors
                .iter()
                .map(|id| id.as_str().to_owned())
                .collect(),
            voltages_requested: self.voltages_requested && !self.voltage_sensors.is_empty(),
            regulator_core: self.regulator_sensor(REGULATOR_CORE),
            regulator_soc: self.regulator_sensor(REGULATOR_SOC),
            // As the start found it; `system.info` says it as it stands when
            // asked (`about` in `ipc/handlers/report.rs`).
            smu: self.smu.as_ref().and_then(crate::smu::Shared::get),
            telemetry: None,
            loads: self
                .load_sensors
                .iter()
                .map(|id| id.as_str().to_owned())
                .collect(),
            core_classes: self.core_classes.clone(),
            power_limits: self.facts.limits.map(|limits| PowerLimits {
                pl1: limits.first.map(power_limit),
                pl2: limits.second.map(power_limit),
                locked: limits.locked,
            }),
            power_info: self.facts.info.and_then(power_info),
            turbo_mhz: self.facts.turbo_mhz.clone(),
            limited_package: self.limited_sensor(Domain::Package),
            limited_cores: self.limited_sensor(Domain::Cores),
            limited_memory: self.limited_sensor(Domain::Memory),
            npu: self
                .npu_sensor
                .as_ref()
                .map(|sensor| sensor.id.as_str().to_owned()),
            particulars: None,
        }
    }

    /// The package's temperature, as [`CpuReadings::read`] gives it - and,
    /// where the processor has a status word beside it and says where it
    /// throttles, that word handed to the measurement on the way
    /// ([`AtTheThrottle`]). One read of one register either way.
    fn package(&mut self) -> Result<Option<f32>, hwcockpit_hw::HwError> {
        // A throttling point the cores' part has followed since the last
        // pass (ADR-0151): this handle reckons with it from this pass on.
        if let Some((followed, seen)) = &mut self.followed {
            let (count, point) = followed.now();
            if count != *seen {
                *seen = count;
                self.temperature.follow_point(point.tj_max, point.throttle);
            }
        }
        let Limit::Throttle(throttle) = self.temperature.limit() else {
            return self.temperature.read();
        };
        let Some(status) = self.temperature.package_status()? else {
            return self.temperature.read();
        };
        if let Some(crossed) = self.at_the_throttle.pass(Instant::now(), &status, throttle) {
            AtTheThrottle::say(crossed, &status, throttle);
        }
        Ok(status.celsius)
    }

    /// Puts the backend together from the handle the package is read
    /// through and, where the cores are swept, a second one for them.
    fn with(
        mut temperature: CpuReadings,
        cores: Option<CpuReadings>,
    ) -> Result<Self, hwcockpit_hw::HwError> {
        let text = format!("{PREFIX}/temp/{}", temperature.reading().slug());
        let sensor = SensorId::new(text.clone()).map_err(|error| {
            hwcockpit_hw::HwError::Access(format!("identifier {text}: {error}"))
        })?;
        // Settled here like everything else: what answered when the backend
        // opened is what it offers for the life of the process. The lists
        // are kept here as well as in the part, because the inventory and
        // the description are this backend's whoever reads the cores.
        // The throttling point of the start, shared from here on (ADR-0151):
        // the cores' part puts what it reads into it, the package's thread and
        // whoever describes the processor take it out.
        let followed = match (temperature.tj_max(), temperature.limit()) {
            (Some(tj_max), Limit::Throttle(throttle)) => {
                Some(Followed::starting_at(Point { tj_max, throttle }))
            }
            _ => None,
        };
        let cores = cores.and_then(Cores::of).map(|mut cores| {
            cores.followed.clone_from(&followed);
            cores
        });
        let core_summary: Vec<(SensorId, &'static str)> = cores
            .as_ref()
            .map(|cores| {
                cores
                    .hottest
                    .iter()
                    .map(|id| (id.clone(), "Core Max"))
                    .chain(cores.average.iter().map(|id| (id.clone(), "Core Average")))
                    .collect()
            })
            .unwrap_or_default();
        let (core_sensors, voltage_sensors, clock_sensors) = cores.as_ref().map_or_else(
            || (Vec::new(), Vec::new(), Vec::new()),
            |cores| {
                (
                    cores.temperatures.clone(),
                    cores.voltages.clone(),
                    cores.clocks.clone(),
                )
            },
        );
        let power_sensors = cores
            .as_ref()
            .map(|cores| cores.powers.clone())
            .unwrap_or_default();
        let regulator_sensors: Vec<(SensorId, &'static str)> = cores
            .as_ref()
            .map(|cores| {
                cores
                    .regulator_core
                    .iter()
                    .map(|id| (id.clone(), REGULATOR_CORE))
                    .chain(
                        cores
                            .regulator_soc
                            .iter()
                            .map(|id| (id.clone(), REGULATOR_SOC)),
                    )
                    .collect()
            })
            .unwrap_or_default();
        let voltages_requested = temperature.core_kinds().voltage == Some(CoreVoltage::Requested);
        let load_sensors: Vec<SensorId> = (0..temperature.per_core_load().len())
            .filter_map(|index| SensorId::new(format!("{PREFIX}/load/core-{index}")).ok())
            .collect();
        let load_total = (!load_sensors.is_empty())
            .then(|| SensorId::new(format!("{PREFIX}/load/total")).ok())
            .flatten();
        // Read once here rather than per request: the record behind it is
        // walked by the operating system, not by the chip, and a core's class
        // is fixed for the life of the machine.
        let core_classes = temperature.per_core_class();
        // The chiplets of a Zen processor, which are not cores and are not
        // called any (ADR-0045). Empty on Intel.
        let chiplet_sensors = temperature
            .ccd_indices()
            .iter()
            .filter_map(|index| SensorId::new(format!("{PREFIX}/temp/ccd-{index}")).ok())
            .collect();
        // Facts, read once like the lists above: what the processor says of
        // its power limits and turbo steps when the backend opens.
        let facts = temperature.power_facts();

        Ok(Self {
            temperature,
            sensor,
            at_the_throttle: AtTheThrottle::default(),
            followed: followed.map(|followed| (followed, 0)),
            power: None,
            domains: Vec::new(),
            facts,
            limited: Vec::new(),
            load_total,
            core_summary,
            core_sensors,
            core_classes,
            voltage_sensors,
            voltages_requested,
            clock_sensors,
            power_sensors,
            regulator_sensors,
            load_sensors,
            chiplet_sensors,
            cores,
            smu: None,
            smu_seen: 0,
            smu_part: None,
            telemetry_sensors: Vec::new(),
            telemetry_part: None,
            npu_sensor: None,
            npu_part: None,
        })
    }

    /// With the processor's NPU (ADR-0215): its load, read by the part
    /// that sweeps the cores.
    pub(crate) fn with_npu(&mut self, part: crate::npu::Part) {
        self.npu_sensor = Some(part.descriptor());
        self.npu_part = Some(part);
    }

    /// With the processor's telemetry (ADR-0184): what it reads under this
    /// prefix, read by the part that sweeps the cores.
    pub(crate) fn with_telemetry(&mut self, share: crate::telemetry::Share) {
        self.telemetry_sensors = share.descriptors();
        self.telemetry_part = Some(share);
    }

    /// Joules a count of the package's energy counter, where the processor
    /// has one: the unit the telemetry's package energy is counted in
    /// (ADR-0184).
    pub(crate) fn package_energy_unit(&self) -> Option<f64> {
        self.power
            .as_ref()
            .map(|(counter, _)| counter.joules_per_count())
    }

    /// With the SMU's power table (ADR-0183): what it offers, and
    /// the part that reads it where the switch is offered - built once the
    /// configuration with its switch is known.
    pub(crate) fn with_smu(&mut self, shared: crate::smu::Shared, part: Option<crate::smu::Part>) {
        self.smu = Some(shared);
        self.smu_part = part;
    }
}

impl SensorSource for CpuBackend {
    fn id(&self) -> &str {
        PREFIX
    }

    fn enumerate(&mut self) -> Result<Inventory, BackendError> {
        let mut sensors = vec![SensorDescriptor {
            wiring: None,
            id: self.sensor.clone(),
            kind: SensorKind::Temperature,
            name: self.temperature.reading().name().to_owned(),
        }];
        if let Some((_, id)) = &self.power {
            sensors.push(SensorDescriptor {
                wiring: None,
                id: id.clone(),
                kind: SensorKind::Power,
                name: "CPU Package Power".to_owned(),
            });
        }
        for (_, id, name) in &self.domains {
            sensors.push(SensorDescriptor {
                wiring: None,
                id: id.clone(),
                kind: SensorKind::Power,
                name: (*name).to_owned(),
            });
        }
        // A share of time in percent, which is what `load` carries. Not one
        // of the processor's loads: the plausibility check of the rule takes
        // the sensors under `load/` alone (`processor_load` in `control.rs`).
        for limited in &self.limited {
            sensors.push(SensorDescriptor {
                wiring: None,
                id: limited.id.clone(),
                kind: SensorKind::Load,
                name: limited.name.to_owned(),
            });
        }
        for (id, name) in &self.core_summary {
            sensors.push(SensorDescriptor {
                wiring: None,
                id: id.clone(),
                kind: SensorKind::Temperature,
                name: (*name).to_owned(),
            });
        }
        // One per core, where the processor keeps them (F-050). Offered by
        // how many answered at enumeration: a core that appears later would
        // change the layout, and a layout that moves costs every curve and
        // every history its column (ADR-0035, the same reason).
        for (index, id) in self.core_sensors.iter().enumerate() {
            sensors.push(SensorDescriptor {
                wiring: None,
                id: id.clone(),
                kind: SensorKind::Temperature,
                name: format!("CPU Core #{}", index + 1),
            });
        }

        // One per chiplet, named by the chiplet's own number the way the
        // template names them - its `CCD1` starts at one.
        for (index, id) in self
            .temperature
            .ccd_indices()
            .iter()
            .zip(self.chiplet_sensors.iter())
        {
            sensors.push(SensorDescriptor {
                wiring: None,
                id: id.clone(),
                kind: SensorKind::Temperature,
                name: format!("CCD {}", u16::from(*index) + 1),
            });
        }

        self.push_core_readings(&mut sensors);

        if let Some(id) = &self.load_total {
            sensors.push(SensorDescriptor {
                wiring: None,
                id: id.clone(),
                kind: SensorKind::Load,
                name: "CPU Total".to_owned(),
            });
        }
        for (index, id) in self.load_sensors.iter().enumerate() {
            sensors.push(SensorDescriptor {
                wiring: None,
                id: id.clone(),
                kind: SensorKind::Load,
                name: format!("CPU Core #{}", index + 1),
            });
        }

        // The SMU's table, last and only while it is offered (ADR-0183): its
        // switch on and its first table checked. The count is taken first,
        // so that a change after it is seen by the next `changed`.
        if let Some(shared) = &self.smu {
            self.smu_seen = shared.offers();
            sensors.extend(shared.descriptors());
        }
        // The telemetry's, as the start settled them (ADR-0184).
        sensors.extend(self.telemetry_sensors.iter().cloned());
        // The NPU's load, where the processor has one (ADR-0215).
        sensors.extend(self.npu_sensor.iter().cloned());

        Ok(Inventory {
            sensors,
            controls: Vec::new(),
        })
    }

    fn read(&mut self, out: &mut Readings) -> Result<(), BackendError> {
        // What the emergency rule watches, first and by itself: one call,
        // bound to no core. Whatever else this pass reads, it is read after,
        // and what may take long is not read here at all (ADR-0140).
        let package = self.package();
        let value = match &package {
            Ok(Some(celsius)) => SensorValue::valid(f64::from(*celsius)),
            // Not valid is not cool: marked unavailable, which holds an
            // emergency rather than ending one.
            Ok(None) | Err(_) => SensorValue::unavailable(),
        };
        out.set(self.sensor.clone(), value);

        // On its own: a failure of the power leaves the temperature
        // untouched.
        if let Some((counter, id)) = &mut self.power {
            let value = counter
                .read()
                .filter(|watts| watts.is_finite())
                .map_or_else(SensorValue::unavailable, SensorValue::valid);
            out.set(id.clone(), value);
        }

        // With the package, because the check for a source that has stopped
        // reads them (ADR-0081): a temperature held against loads that are
        // seconds older would be held against nothing. Asked of Windows, no
        // register and no core to stand on.
        if !self.load_sensors.is_empty() {
            let loads = self.temperature.per_core_load();
            if let Some(id) = &self.load_total {
                out.set(id.clone(), mean_load(&loads));
            }
            for (id, percent) in self.load_sensors.iter().zip(loads) {
                let value = percent.map_or_else(SensorValue::unavailable, |share| {
                    SensorValue::valid(f64::from(share))
                });
                out.set(id.clone(), value);
            }
        }

        // The other domains' power, each on its own as the package's is.
        for (counter, id, _) in &mut self.domains {
            let value = counter
                .read()
                .filter(|watts| watts.is_finite())
                .map_or_else(SensorValue::unavailable, SensorValue::valid);
            out.set(id.clone(), value);
        }

        // The time a power limit held each domain back, each on its own.
        for limited in &mut self.limited {
            let value = limited
                .counter
                .read()
                .filter(|percent| percent.is_finite())
                .map_or_else(SensorValue::unavailable, SensorValue::valid);
            out.set(limited.id.clone(), value);
        }

        // Breadth for the monitor, on AMD: the chiplets, each a read on the
        // bus the package's own is on.
        if !self.chiplet_sensors.is_empty() {
            for (id, celsius) in self.chiplet_sensors.iter().zip(self.temperature.per_ccd()) {
                let value = celsius.map_or_else(SensorValue::unavailable, |degrees| {
                    SensorValue::valid(f64::from(degrees))
                });
                out.set(id.clone(), value);
            }
        }

        // The cores, only where no sampler took them: last, so that even
        // then nothing above waits for a core.
        if let Some(cores) = &mut self.cores {
            cores.read_into(out);
        }

        package
            .map(|_| ())
            .map_err(|error| BackendError::Access(error.to_string()))
    }

    /// The cores, and with them the SMU's table where it is offered, the
    /// telemetry where it is read and the NPU where there is one: all on the
    /// part's thread, never on the rule's (ADR-0140, ADR-0183, ADR-0184,
    /// ADR-0215).
    fn slow_part(&mut self) -> Option<Box<dyn SlowPart>> {
        let cores = self.cores.take();
        let smu = self.smu_part.take();
        let telemetry = self.telemetry_part.take();
        let npu = self.npu_part.take();
        if smu.is_none() && telemetry.is_none() && npu.is_none() {
            return cores.map(|cores| Box::new(cores) as Box<dyn SlowPart>);
        }
        Some(Box::new(Apart {
            cores,
            smu,
            telemetry,
            npu,
        }))
    }

    /// Whether the SMU's table offers something else since the last
    /// enumeration: switched on and checked, or switched off (ADR-0183).
    /// One load of a counter, on the rule's thread.
    fn changed(&mut self) -> bool {
        self.smu
            .as_ref()
            .is_some_and(|shared| shared.offers() != self.smu_seen)
    }

    /// The emergency rule watches this source's first sensor (ADR-0020), so
    /// its thread comes before the ordinary ones (ADR-0141). Always, and not
    /// only where a rule was armed from it: whether one is, is decided after
    /// this backend is opened, from this very sensor (`startup.rs`).
    fn waited_for(&self) -> bool {
        true
    }
}

/// One of the package's power limits as `system.info` carries it.
fn power_limit(limit: rapl::PowerLimit) -> PowerLimit {
    PowerLimit {
        watts: narrow(limit.watts),
        window_s: narrow(limit.window_s),
        enabled: limit.enabled,
        clamped: limit.clamped,
    }
}

/// The package's design power as `system.info` carries it; none where the
/// processor filled no field of it.
fn power_info(info: rapl::PackageInfo) -> Option<PowerInfo> {
    let carried = PowerInfo {
        design_watts: info.design_watts.map(narrow),
        minimum_watts: info.minimum_watts.map(narrow),
        maximum_watts: info.maximum_watts.map(narrow),
        maximum_window_s: info.maximum_window_s.map(narrow),
    };
    let empty = carried.design_watts.is_none()
        && carried.minimum_watts.is_none()
        && carried.maximum_watts.is_none()
        && carried.maximum_window_s.is_none();
    (!empty).then_some(carried)
}

/// A figure of the registers, as the protocol's `f32` carries it.
fn narrow(value: f64) -> f32 {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "watts and seconds of a power limit register, far inside an f32"
    )]
    let narrowed = value as f32;
    narrowed
}

/// The hottest of the cores' temperatures and their mean, of those that are
/// valid; neither where none is.
fn hottest_and_mean(celsius: impl Iterator<Item = Option<f32>>) -> (Option<f32>, Option<f32>) {
    let valid: Vec<f32> = celsius
        .flatten()
        .filter(|value| value.is_finite())
        .collect();
    if valid.is_empty() {
        return (None, None);
    }
    #[expect(
        clippy::cast_precision_loss,
        reason = "a count of cores is far below where an f32 loses a whole number"
    )]
    let mean = valid.iter().sum::<f32>() / valid.len() as f32;
    (valid.iter().copied().reduce(f32::max), Some(mean))
}

/// The processor's load as one number: the mean of the cores that have a
/// load this pass. None where none has - the first pass, whose counters have
/// nothing to measure against yet.
fn mean_load(loads: &[Option<f32>]) -> SensorValue {
    let valid: Vec<f32> = loads
        .iter()
        .flatten()
        .copied()
        .filter(|share| share.is_finite())
        .collect();
    if valid.is_empty() {
        return SensorValue::unavailable();
    }
    #[expect(
        clippy::cast_precision_loss,
        reason = "a count of cores is far below where an f32 loses a whole number"
    )]
    let mean = valid.iter().sum::<f32>() / valid.len() as f32;
    SensorValue::valid(f64::from(mean))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hwcockpit_engine::model::SensorStatus;
    use hwcockpit_hw::HwError;

    /// The hottest core is the highest of them and the mean their mean, of
    /// the cores that gave a valid reading.
    #[test]
    fn the_hottest_core_and_the_mean_are_of_the_valid_cores() {
        let (hottest, mean) = hottest_and_mean(
            [Some(52.0), None, Some(70.0), Some(61.0), Some(f32::NAN)].into_iter(),
        );
        assert_eq!(hottest, Some(70.0));
        assert_eq!(mean, Some(61.0));
        assert_eq!(hottest_and_mean([None, None].into_iter()), (None, None));
    }

    /// The processor's load is the mean of the cores that have one, and
    /// nothing where none has.
    #[test]
    fn the_total_load_is_the_mean_of_the_cores_that_have_one() {
        let total = mean_load(&[Some(20.0), None, Some(60.0), Some(f32::NAN)]);
        assert!((total.value - 40.0).abs() < 1e-9, "{}", total.value);
        assert_eq!(total.status, SensorStatus::Valid);
        assert_eq!(mean_load(&[None, None]).status, SensorStatus::Unavailable);
        assert_eq!(mean_load(&[]).status, SensorStatus::Unavailable);
    }
    use hwcockpit_hw::cpu::{Processor, Registers};
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    const TEMPERATURE_TARGET: u32 = 0x1A2;
    const PLATFORM_INFO: u32 = 0xCE;
    const PACKAGE_THERM_STATUS: u32 = 0x1B1;
    const THERM_STATUS: u32 = 0x19C;
    const PERF_STATUS: u32 = 0x198;
    const MPERF: u32 = 0xE7;
    const APERF: u32 = 0xE8;

    /// Who asked for which register, in the order it happened.
    type Asked = Arc<Mutex<Vec<(&'static str, u32)>>>;

    /// Register values instead of a processor, which write down who asked.
    struct Told {
        handle: &'static str,
        fixed: HashMap<u32, u64>,
        asked: Asked,
    }

    impl Registers for Told {
        fn read_msr(&self, index: u32) -> Result<u64, HwError> {
            let mut asked = self.asked.lock().expect("the list");
            asked.push((self.handle, index));
            // The counters move with every read, so a second sweep has a
            // stretch to measure.
            let read = asked.len() as u64;
            drop(asked);
            match index {
                MPERF | APERF => Ok(read * 1_000_000),
                _ => self
                    .fixed
                    .get(&index)
                    .copied()
                    .ok_or_else(|| HwError::Denied(format!("MSR 0x{index:X} denied"))),
            }
        }

        fn read_smn(&self, address: u32) -> Result<u32, HwError> {
            Err(HwError::Denied(format!("SMN 0x{address:X} denied")))
        }
    }

    /// A Core Ultra 7 155H, as CPUID describes it.
    fn meteor_lake() -> Processor {
        let name = b"GenuineIntel";
        let word =
            |at: usize| u32::from_le_bytes([name[at], name[at + 1], name[at + 2], name[at + 3]]);
        Processor::from_leaves(
            [0x20, word(0), word(8), word(4)],
            [0x000A_06A4, 0, 0, 0],
            Some([1 << 6, 0, 0, 0]),
            [[0; 4]; 3],
        )
    }

    /// One handle onto a processor at 72 degrees, its cores at 70 and one
    /// volt, with a ratio of 30.
    fn a_handle(handle: &'static str, asked: &Asked) -> CpuReadings {
        a_handle_at(handle, asked, 8_192u64 << 32)
    }

    /// The same handle, with `IA32_PERF_STATUS` reading `perf_status` on
    /// every core.
    fn a_handle_at(handle: &'static str, asked: &Asked, perf_status: u64) -> CpuReadings {
        let fixed = [
            (TEMPERATURE_TARGET, 110 << 16),
            (PLATFORM_INFO, 30 << 8),
            (PACKAGE_THERM_STATUS, (1 << 31) | (38 << 16)),
            (THERM_STATUS, (1 << 31) | (40 << 16)),
            (PERF_STATUS, perf_status),
        ];
        CpuReadings::with(
            meteor_lake(),
            Box::new(Told {
                handle,
                fixed: fixed.into_iter().collect(),
                asked: Arc::clone(asked),
            }),
        )
        .expect("readable")
        .expect("supported")
    }

    /// The backend as the service opens it on Intel: one handle for the
    /// package, one for the cores. The list starts empty.
    fn a_backend() -> (CpuBackend, Asked) {
        let asked: Asked = Arc::new(Mutex::new(Vec::new()));
        let backend =
            CpuBackend::with(a_handle("package", &asked), Some(a_handle("cores", &asked)))
                .expect("identifiers");
        asked.lock().expect("the list").clear();
        (backend, asked)
    }

    fn id(text: &str) -> SensorId {
        SensorId::new(text).expect("identifier")
    }

    /// ADR-0140: once the cores are a part of their own, a pass of the
    /// source is the package's one register and nothing that binds.
    #[test]
    fn with_the_cores_taken_a_pass_asks_for_the_package_alone() {
        let (mut backend, asked) = a_backend();
        let part = backend.slow_part().expect("an Intel processor has cores");
        assert_eq!(part.name(), "cores");
        assert!(backend.slow_part().is_none(), "handed out once");

        let mut out = Readings::new();
        backend.read(&mut out).expect("readable");

        assert_eq!(
            *asked.lock().expect("the list"),
            [("package", PACKAGE_THERM_STATUS)]
        );
        assert_eq!(
            out.get(&id("cpu/0/temp/package")),
            Some(SensorValue::valid(72.0))
        );
        assert!(
            out.get(&id("cpu/0/load/core-0")).is_some(),
            "the loads stay with the package (ADR-0081)"
        );
        assert!(
            out.get(&id("cpu/0/temp/core-0")).is_none(),
            "and the cores are not this pass's to speak for"
        );
    }

    /// The part reads what it says it reads, through its own handle.
    #[test]
    fn the_part_reads_every_core_through_its_own_handle() {
        let (mut backend, asked) = a_backend();
        let cores = backend.describe().cores.len();
        assert!(cores > 0, "the machine that runs this has cores");
        let mut part = backend.slow_part().expect("cores");

        let sensors = part.sensors();
        assert_eq!(
            sensors.len(),
            cores * 3 + 2,
            "temperature, voltage and clock, and the hottest and the mean"
        );

        let mut out = Readings::new();
        part.read(&mut out)
            .expect("a sweep does not fail as a whole");
        part.read(&mut out).expect("nor the second");

        assert!(
            asked
                .lock()
                .expect("the list")
                .iter()
                .all(|(handle, _)| *handle == "cores")
        );
        for sensor in &sensors {
            assert!(out.get(sensor).is_some(), "{} is read", sensor.as_str());
        }
        // Every core of this register table reads 70 °C, so the hottest and
        // the mean are 70 as well - worked out of the same sweep.
        assert_eq!(
            out.get(&id("cpu/0/temp/core-max")),
            Some(SensorValue::valid(70.0))
        );
        assert_eq!(
            out.get(&id("cpu/0/temp/core-average")),
            Some(SensorValue::valid(70.0))
        );
        assert_eq!(
            out.get(&id("cpu/0/temp/core-0")),
            Some(SensorValue::valid(70.0))
        );
        assert_eq!(
            out.get(&id("cpu/0/volt/core-0")),
            Some(SensorValue::valid(1.0))
        );
    }

    /// The voltages of the notebook's Core Ultra 7 155H, as the detailed
    /// report gives them (`Core #1` to `Core #16` in
    /// `docs/03-hardware/register-dumps/detailed-core-ultra-7-155h-2026-10-21.txt`):
    /// the last two cores give none.
    fn the_notebooks_voltages() -> Vec<Option<f32>> {
        [
            1.032, 0.598, 0.598, 0.598, 0.598, 0.588, 0.588, 0.588, 0.588, 1.052, 1.052, 0.680,
            0.680, 1.025,
        ]
        .into_iter()
        .map(Some)
        .chain([None, None])
        .collect()
    }

    /// Asked for on 2026-10-24: the two cores at the end that never give a
    /// voltage get no voltage sensor, after three asks; the fourteen before
    /// them keep theirs.
    #[test]
    fn the_cores_at_the_end_without_a_voltage_get_no_voltage_sensor() {
        let mut asks = 0;
        let offered = voltage_cores(&the_notebooks_voltages(), || {
            asks += 1;
            the_notebooks_voltages()
        });
        assert_eq!(offered, 14);
        assert_eq!(asks, VOLTAGE_ASKS - 1, "asked again before giving up");
    }

    /// Where every core answers in the first sweep, nobody is asked again.
    #[test]
    fn a_processor_whose_cores_all_answer_is_not_asked_again() {
        let mut asks = 0;
        let all = vec![Some(1.0); 16];
        let offered = voltage_cores(&all, || {
            asks += 1;
            Vec::new()
        });
        assert_eq!((offered, asks), (16, 0));
    }

    /// A core that gives a voltage in one of the asks keeps its sensor: one
    /// that reads now and then is not hidden.
    #[test]
    fn a_core_that_answers_on_a_later_ask_keeps_its_voltage_sensor() {
        let mut later = the_notebooks_voltages();
        later[15] = Some(0.7);
        let mut asks = vec![the_notebooks_voltages(), later].into_iter();
        let offered = voltage_cores(&the_notebooks_voltages(), || {
            asks.next().unwrap_or_default()
        });
        assert_eq!(offered, 16);
    }

    /// A core without a voltage between cores with one keeps its sensor, so
    /// that place n stays core n + 1 in every list of the cores.
    #[test]
    fn a_core_without_a_voltage_in_the_middle_keeps_its_place() {
        let mut gap = the_notebooks_voltages();
        gap[3] = None;
        let offered = voltage_cores(&gap, || gap.clone());
        assert_eq!(offered, 14);
        assert_eq!(voltage_cores(&[None, None], || vec![None, None]), 0);
        assert_eq!(voltage_cores(&[], Vec::new), 0);
    }

    /// The backend as a whole: a processor whose cores never give a voltage
    /// offers no voltage sensor, in the inventory, in what `system.info`
    /// says and in the part, and keeps the cores' other sensors.
    #[test]
    fn a_processor_without_core_voltages_offers_none() {
        let asked: Asked = Arc::new(Mutex::new(Vec::new()));
        let mut backend = CpuBackend::with(
            a_handle("package", &asked),
            Some(a_handle_at("cores", &asked, 0)),
        )
        .expect("identifiers");

        let described = backend.describe();
        assert!(described.voltages.is_empty(), "{:?}", described.voltages);
        assert!(!described.voltages_requested);
        assert!(!described.cores.is_empty(), "the temperatures stay");
        assert!(!described.clocks.is_empty(), "and the clocks");
        let inventory = backend.enumerate().expect("an inventory");
        assert!(
            inventory
                .sensors
                .iter()
                .all(|sensor| !sensor.id.as_str().starts_with("cpu/0/volt/")),
            "no voltage in the inventory"
        );
        let part = backend.slow_part().expect("cores");
        assert!(
            part.sensors()
                .iter()
                .all(|sensor| !sensor.as_str().starts_with("cpu/0/volt/"))
        );
        // The first sweep, and the two asks after it, each core once.
        let perf = asked
            .lock()
            .expect("the list")
            .iter()
            .filter(|(handle, index)| *handle == "cores" && *index == PERF_STATUS)
            .count();
        assert_eq!(perf, described.cores.len() * VOLTAGE_ASKS);
    }

    /// Decided on 2026-10-22, going back on 2026-10-21: a core's clock sensor
    /// carries its clock while awake, and not its effective clock, sleep
    /// included, on Intel and on AMD alike; a core with no clock while awake
    /// says none, whatever its effective clock.
    #[test]
    fn a_core_s_clock_sensor_carries_its_clock_while_awake() {
        let idle = CoreReading {
            mhz: Some(3_600.0),
            effective_mhz: Some(40.0),
            ..CoreReading::default()
        };
        let busy = CoreReading {
            mhz: Some(4_200.0),
            effective_mhz: Some(4_195.0),
            ..CoreReading::default()
        };
        let none = CoreReading {
            mhz: None,
            effective_mhz: Some(40.0),
            ..CoreReading::default()
        };
        let intel = a_backend()
            .0
            .cores
            .take()
            .expect("an Intel processor has cores");
        let amd = an_amd_backend(matisse())
            .0
            .cores
            .take()
            .expect("an AMD processor has cores");
        for cores in [intel, amd] {
            assert!(
                !cores.clocks.is_empty(),
                "the machine that runs this has cores"
            );
            let sweep: Vec<CoreReading> = (0..cores.clocks.len())
                .map(|index| [idle, busy, none][index % 3])
                .collect();
            let mut out = Readings::new();
            cores.write_sweep(&sweep, &mut out);
            assert_eq!(
                out.get(&id("cpu/0/clock/core-0")),
                Some(SensorValue::valid(3_600.0)),
                "the clock while awake at idle, where the effective clock reads 40"
            );
            if cores.clocks.len() >= 3 {
                assert_eq!(
                    out.get(&id("cpu/0/clock/core-1")),
                    Some(SensorValue::valid(4_200.0))
                );
                assert_eq!(
                    out.get(&id("cpu/0/clock/core-2")).map(|value| value.status),
                    Some(SensorStatus::Unavailable)
                );
            }
        }
    }

    /// The second measurement of 2026-10-13: a stretch at or above the
    /// throttling point begins with the pass that finds the package there
    /// and ends with the first that finds it under it, and what the
    /// processor said of itself in between is counted.
    #[test]
    fn a_stretch_at_the_throttling_point_is_counted_from_reaching_to_leaving() {
        let valid = 1u64 << 31;
        // TjMax 110: a readout of 18 is 92 degrees, 16 is 94, 30 is 80.
        let at = |readout: u8, low: u64| PackageStatus {
            celsius: Some(110.0 - f32::from(readout)),
            word: valid | (u64::from(readout) << 16) | low,
        };
        let start = Instant::now();
        let second = |n: u64| start + Duration::from_secs(n);
        let mut watch = AtTheThrottle::default();

        assert_eq!(watch.pass(second(0), &at(30, 0), 92.0), None, "cool");
        assert_eq!(
            watch.pass(second(1), &at(18, 0), 92.0),
            Some(Crossed::Reached),
            "at the point is at it"
        );
        assert_eq!(watch.pass(second(2), &at(16, 1), 92.0), None);
        assert_eq!(watch.pass(second(3), &at(17, 1 | (1 << 10)), 92.0), None);
        // Not valid: neither the end of the stretch nor a pass of it.
        let blind = PackageStatus {
            celsius: None,
            word: 0,
        };
        assert_eq!(watch.pass(second(4), &blind, 92.0), None);

        let Some(Crossed::Left(stretch, lasted)) = watch.pass(second(5), &at(19, 0), 92.0) else {
            panic!("91 degrees is under it again");
        };
        assert_eq!(lasted, Duration::from_secs(4));
        assert_eq!(Some(stretch.hottest), Some(94.0));
        assert_eq!(stretch.passes, 3);
        assert_eq!(stretch.throttling, 2);
        assert_eq!(stretch.power_limited, 1);
        assert_eq!(stretch.seen & 0xFFFF, 1 | (1 << 10));

        assert_eq!(watch.pass(second(6), &at(30, 0), 92.0), None, "and done");
    }

    /// The measurement rides on the reading the rule's source takes anyway:
    /// a pass is still the package's one register, hot or not.
    #[test]
    fn a_hot_package_is_still_one_register_a_pass() {
        let asked: Asked = Arc::new(Mutex::new(Vec::new()));
        let hot = [
            (TEMPERATURE_TARGET, (18 << 24) | (110 << 16)),
            (PLATFORM_INFO, (1 << 30) | (30 << 8)),
            // 94 degrees, and the processor says it holds itself back.
            (PACKAGE_THERM_STATUS, (1 << 31) | (16 << 16) | 1),
        ];
        let readings = CpuReadings::with(
            meteor_lake(),
            Box::new(Told {
                handle: "package",
                fixed: hot.into_iter().collect(),
                asked: Arc::clone(&asked),
            }),
        )
        .expect("readable")
        .expect("supported");
        let mut backend = CpuBackend::with(readings, None).expect("identifiers");
        asked.lock().expect("the list").clear();

        let mut out = Readings::new();
        backend.read(&mut out).expect("readable");
        backend.read(&mut out).expect("readable");

        assert_eq!(
            *asked.lock().expect("the list"),
            [
                ("package", PACKAGE_THERM_STATUS),
                ("package", PACKAGE_THERM_STATUS)
            ]
        );
        assert_eq!(
            out.get(&id("cpu/0/temp/package")),
            Some(SensorValue::valid(94.0))
        );
        let running = backend.at_the_throttle.running.expect("a stretch runs");
        assert_eq!((running.passes, running.throttling), (2, 2));
    }

    /// ADR-0151: the cores' part reads a throttling point the package's
    /// handle did not have when it was opened - the offset arrived a minute
    /// late - puts it where everybody takes it, and the package's own
    /// thread reckons with it from its next pass on.
    #[test]
    fn a_throttling_point_that_moved_reaches_the_package_through_the_cores() {
        let asked: Asked = Arc::new(Mutex::new(Vec::new()));
        let handle = |name: &'static str, target: u64| {
            let fixed = [
                (TEMPERATURE_TARGET, target),
                (PLATFORM_INFO, (1 << 30) | (30 << 8)),
                (PACKAGE_THERM_STATUS, (1 << 31) | (16 << 16)),
                (THERM_STATUS, (1 << 31) | (40 << 16)),
                (PERF_STATUS, 8_192u64 << 32),
            ];
            CpuReadings::with(
                meteor_lake(),
                Box::new(Told {
                    handle: name,
                    fixed: fixed.into_iter().collect(),
                    asked: Arc::clone(&asked),
                }),
            )
            .expect("readable")
            .expect("supported")
        };
        // The package's handle opened before the offset was set, the
        // cores' handle reads it.
        let mut backend = CpuBackend::with(
            handle("package", 110 << 16),
            Some(handle("cores", (18 << 24) | (110 << 16))),
        )
        .expect("identifiers");
        let followed = backend.followed().expect("an Intel processor reports one");
        assert_eq!(Some(followed.now().1.throttle), Some(110.0));
        let mut part = backend.slow_part().expect("cores");

        let mut out = Readings::new();
        part.read(&mut out).expect("a sweep");
        assert_eq!(followed.now().0, 1, "moved once");
        assert_eq!(Some(followed.now().1.throttle), Some(92.0));

        backend.read(&mut out).expect("readable");
        assert_eq!(backend.limit(), Limit::Throttle(92.0));
        // 94 degrees is at or above 92: the measurement watches the point of
        // now and not the one of the start.
        assert!(backend.at_the_throttle.running.is_some());

        part.read(&mut out).expect("a sweep");
        assert_eq!(followed.now().0, 1, "the same point again is no change");
    }

    /// The measurement of 2026-10-13: the part asks for the two registers
    /// behind the throttling point with its first sweep and then once a
    /// minute, through its own handle - and the package's is never asked.
    #[test]
    fn the_part_asks_for_the_throttling_point_once_a_minute() {
        let (mut backend, asked) = a_backend();
        let cores = backend
            .cores
            .as_mut()
            .expect("an Intel processor has cores");
        let start = Instant::now();
        let asked_for_the_target = |asked: &Asked| {
            asked
                .lock()
                .expect("the list")
                .iter()
                .filter(|(handle, index)| *handle == "cores" && *index == TEMPERATURE_TARGET)
                .count()
        };

        let first = cores
            .throttle_asked_again(start)
            .expect("asked with the first sweep");
        assert_eq!(first.tj_max, Some(110.0));
        assert_eq!(first.throttle(), Some(110.0));
        assert_eq!(asked_for_the_target(&asked), 1);

        assert!(
            cores
                .throttle_asked_again(start + Duration::from_secs(59))
                .is_none(),
            "not before the minute is over"
        );
        assert_eq!(asked_for_the_target(&asked), 1);

        assert!(
            cores
                .throttle_asked_again(start + Duration::from_secs(60))
                .is_some()
        );
        assert_eq!(asked_for_the_target(&asked), 2);
        assert!(
            asked
                .lock()
                .expect("the list")
                .iter()
                .all(|(handle, _)| *handle == "cores"),
            "the rule's handle is left alone"
        );
    }

    /// A backend nobody took the part from still reports its cores - after
    /// the package, so that even then the rule's reading waits for nothing.
    #[test]
    fn with_the_cores_left_the_package_is_still_read_first() {
        let (mut backend, asked) = a_backend();

        let mut out = Readings::new();
        backend.read(&mut out).expect("readable");

        let asked = asked.lock().expect("the list");
        assert_eq!(asked.first(), Some(&("package", PACKAGE_THERM_STATUS)));
        assert!(asked.iter().skip(1).all(|(handle, _)| *handle == "cores"));
        assert!(out.get(&id("cpu/0/temp/core-0")).is_some());
    }

    /// The layout the interface draws and every history keeps its columns
    /// in: the package, the cores' temperatures, voltages and clocks, then
    /// the loads - whoever reads what.
    #[test]
    fn the_inventory_keeps_its_order_whoever_reads_the_cores() {
        let (mut backend, _) = a_backend();
        let whole: Vec<String> = backend
            .enumerate()
            .expect("an inventory")
            .sensors
            .into_iter()
            .map(|sensor| sensor.id.as_str().to_owned())
            .collect();
        let cores = backend.describe().cores.len();

        let _part = backend.slow_part();
        let after: Vec<String> = backend
            .enumerate()
            .expect("an inventory")
            .sensors
            .into_iter()
            .map(|sensor| sensor.id.as_str().to_owned())
            .collect();

        assert_eq!(whole, after);
        assert_eq!(whole[0], "cpu/0/temp/package");
        // The hottest core and the mean of them, before the cores themselves.
        assert_eq!(whole[1], "cpu/0/temp/core-max");
        assert_eq!(whole[2], "cpu/0/temp/core-average");
        assert_eq!(whole[3], "cpu/0/temp/core-0");
        assert_eq!(whole[3 + cores], "cpu/0/volt/core-0");
        assert_eq!(whole[3 + cores * 2], "cpu/0/clock/core-0");
        // The processor's load as one number, before the cores' loads.
        assert_eq!(whole[3 + cores * 3], "cpu/0/load/total");
        assert_eq!(whole[4 + cores * 3], "cpu/0/load/core-0");
    }

    /// Without a second handle there are no cores, and nothing is swept
    /// through the first one.
    #[test]
    fn without_a_second_handle_the_cores_are_not_read() {
        let asked: Asked = Arc::new(Mutex::new(Vec::new()));
        let mut backend = CpuBackend::with(a_handle("package", &asked), None).expect("identifiers");
        asked.lock().expect("the list").clear();

        assert!(backend.slow_part().is_none());
        assert_eq!(backend.describe().cores, [] as [String; 0]);
        let mut out = Readings::new();
        backend.read(&mut out).expect("readable");
        assert_eq!(
            *asked.lock().expect("the list"),
            [("package", PACKAGE_THERM_STATUS)]
        );
    }

    /// The whole of it, as the service runs it: given to the sampler, the
    /// backend is two readers under one prefix, and both arrive.
    #[test]
    fn the_sampler_reads_the_package_and_the_cores_as_two() {
        use hwcockpit_engine::Sampling;
        use std::time::{Duration, Instant};

        let (backend, _) = a_backend();
        let sampling = Sampling::start(vec![Box::new(backend)], &[], Duration::from_millis(20))
            .expect("one prefix, held once");

        let mut out = Readings::new();
        let reports = sampling.collect(&mut out, Instant::now());

        let who: Vec<String> = reports
            .iter()
            .map(hwcockpit_engine::sampling::Report::who)
            .collect();
        assert_eq!(who, ["cpu/0", "cpu/0 (cores)"]);
        assert_eq!(
            out.get(&id("cpu/0/temp/package")),
            Some(SensorValue::valid(72.0))
        );
        assert_eq!(
            out.get(&id("cpu/0/temp/core-0")),
            Some(SensorValue::valid(70.0))
        );
        assert!(
            sampling
                .inventory()
                .sensors
                .iter()
                .any(|sensor| sensor.id == id("cpu/0/clock/core-0")),
            "the cores stay in the source's inventory"
        );
    }

    /// ADR-0141: this is the source the emergency rule watches, so its
    /// thread is the one that comes first - and the sampler raises it and
    /// not the thread of the cores.
    #[test]
    fn the_processors_own_thread_comes_first_and_the_cores_does_not() {
        use hwcockpit_engine::Sampling;
        use std::time::Duration;

        let (backend, _) = a_backend();
        assert!(backend.waited_for());

        let raised: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let heard = Arc::clone(&raised);
        let _sampling = Sampling::start_with(
            vec![Box::new(backend)],
            &[],
            Duration::from_millis(20),
            &(Arc::new(move |_: &str| {
                let thread = std::thread::current().name().unwrap_or_default().to_owned();
                heard.lock().expect("the list").push(thread);
            }) as hwcockpit_engine::sampling::ComesFirst),
        )
        .expect("one prefix, held once");

        assert_eq!(*raised.lock().expect("the list"), ["sample cpu/0"]);
    }

    /// SMN address of Tctl.
    const TCTL: u32 = 0x0005_9800;
    /// The first chiplet of a Zen 4 desktop processor; the others follow
    /// four bytes apart.
    const CCD_0: u32 = 0x0005_9B08;

    /// The management network of an AMD processor from a table, which
    /// writes down every read - and refuses every model specific register,
    /// writing that down as well.
    struct Zen {
        handle: &'static str,
        smn: HashMap<u32, u32>,
        asked: Asked,
    }

    impl Registers for Zen {
        fn read_msr(&self, index: u32) -> Result<u64, HwError> {
            self.asked.lock().expect("the list").push(("msr", index));
            Err(HwError::Access(format!("MSR 0x{index:X} asked")))
        }

        fn read_smn(&self, address: u32) -> Result<u32, HwError> {
            self.asked
                .lock()
                .expect("the list")
                .push((self.handle, address));
            self.smn
                .get(&address)
                .copied()
                .ok_or_else(|| HwError::Denied(format!("SMN 0x{address:X} denied")))
        }
    }

    /// A Ryzen 9 7950X, family 19h model 61h.
    fn raphael() -> Processor {
        Processor {
            vendor: Vendor::Amd,
            family: 0x19,
            model: 0x61,
            package_thermal: false,
            brand: "AMD Ryzen 9 7950X 16-Core Processor".to_owned(),
        }
    }

    /// A handle onto a Raphael at `tctl` eighths, its chiplets 0 and 2
    /// answering at 45 and 60 degrees and the other six not.
    fn a_zen_handle(handle: &'static str, tctl: u32, asked: &Asked) -> CpuReadings {
        let chiplet = |celsius: u32| (1 << 11) | ((celsius + 49) * 8);
        CpuReadings::with(
            raphael(),
            Box::new(Zen {
                handle,
                smn: [
                    (TCTL, tctl << 21),
                    (CCD_0, chiplet(45)),
                    (CCD_0 + 8, chiplet(60)),
                ]
                .into_iter()
                .collect(),
                asked: Arc::clone(asked),
            }),
        )
        .expect("readable")
        .expect("supported")
    }

    /// What the backend makes of an AMD processor, pinned before the cut of
    /// ADR-0179: Tctl as the rule's sensor, the chiplets that answered by
    /// their own index, no cores, no throttling point to follow - and a
    /// pass that asks the management network for Tctl first and then each
    /// chiplet, and no model specific register at all.
    #[test]
    fn an_amd_backend_reads_tctl_then_its_chiplets_and_no_cores() {
        let asked: Asked = Arc::new(Mutex::new(Vec::new()));
        // 576 eighths: 72 degrees.
        let mut backend =
            CpuBackend::with(a_zen_handle("package", 576, &asked), None).expect("identifiers");
        asked.lock().expect("the list").clear();

        assert_eq!(backend.sensor().as_str(), "cpu/0/temp/tctl");
        // No register reports a limit; AMD states one for this part, the
        // Ryzen 9 7950X, and the table names it since 2026-11-28.
        assert_eq!(backend.limit(), Limit::Stated(95.0));
        assert!(backend.followed().is_none(), "nothing to follow");
        assert!(backend.slow_part().is_none(), "no cores to sweep");

        let inventory = backend.enumerate().expect("an inventory").sensors;
        let named: Vec<(&str, &str)> = inventory
            .iter()
            .map(|sensor| (sensor.id.as_str(), sensor.name.as_str()))
            .collect();
        assert_eq!(
            named[..3],
            [
                ("cpu/0/temp/tctl", "CPU (Tctl)"),
                ("cpu/0/temp/ccd-0", "CCD 1"),
                ("cpu/0/temp/ccd-2", "CCD 3"),
            ]
        );
        assert!(
            inventory[..3]
                .iter()
                .all(|sensor| sensor.kind == SensorKind::Temperature)
        );
        assert!(
            named[3..]
                .iter()
                .all(|(id, _)| id.starts_with("cpu/0/load/")),
            "after the chiplets only the loads: {named:?}"
        );

        let mut out = Readings::new();
        backend.read(&mut out).expect("readable");
        assert_eq!(
            *asked.lock().expect("the list"),
            [
                ("package", TCTL),
                ("package", CCD_0),
                ("package", CCD_0 + 8)
            ]
        );
        assert_eq!(
            out.get(&id("cpu/0/temp/tctl")),
            Some(SensorValue::valid(72.0))
        );
        assert_eq!(
            out.get(&id("cpu/0/temp/ccd-0")),
            Some(SensorValue::valid(45.0))
        );
        assert_eq!(
            out.get(&id("cpu/0/temp/ccd-2")),
            Some(SensorValue::valid(60.0))
        );
        assert!(out.get(&id("cpu/0/temp/core-0")).is_none());
    }

    /// No throttling point is reported on AMD, so a hot Tctl starts no
    /// measurement at it: the pass reads Tctl and nothing beside it.
    #[test]
    fn a_hot_tctl_is_measured_against_nothing() {
        let asked: Asked = Arc::new(Mutex::new(Vec::new()));
        // 920 eighths: 115 degrees.
        let mut backend =
            CpuBackend::with(a_zen_handle("package", 920, &asked), None).expect("identifiers");
        let mut out = Readings::new();
        backend.read(&mut out).expect("readable");
        assert_eq!(
            out.get(&id("cpu/0/temp/tctl")),
            Some(SensorValue::valid(115.0))
        );
        assert!(backend.at_the_throttle.running.is_none());
    }

    /// AMD's per-core registers (ADR-0183), as `hwcockpit-hw` names them.
    const PSTATE_0: u32 = 0xC001_0064;
    const PSTATE_STATUS: u32 = 0xC001_0293;
    const POWER_UNIT: u32 = 0xC001_0299;
    const CORE_ENERGY: u32 = 0xC001_029A;
    const MPERF_RO: u32 = 0xC000_00E7;
    const APERF_RO: u32 = 0xC000_00E8;
    /// The regulator's words on Matisse: which planes report, the core's,
    /// the SoC's.
    const SVI_TELEMETRY: u32 = 0x0005_A008;
    const SVI_CORE: u32 = 0x0005_A010;
    const SVI_SOC: u32 = 0x0005_A00C;

    /// The handle the cores of an AMD processor are swept through: its
    /// model specific registers from a table, the counters moving with every
    /// read, and the management network from another.
    struct ZenCores {
        msr: HashMap<u32, u64>,
        smn: HashMap<u32, u32>,
        asked: Asked,
        reads: std::sync::atomic::AtomicU64,
    }

    impl Registers for ZenCores {
        fn read_msr(&self, index: u32) -> Result<u64, HwError> {
            self.asked.lock().expect("the list").push(("cores", index));
            let read = self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            match index {
                MPERF_RO => Ok(read * 1_000_000),
                APERF_RO => Ok(read * 1_500_000),
                CORE_ENERGY => Ok(read * 65_536),
                _ => self
                    .msr
                    .get(&index)
                    .copied()
                    .ok_or_else(|| HwError::Denied(format!("MSR 0x{index:X} denied"))),
            }
        }

        fn read_smn(&self, address: u32) -> Result<u32, HwError> {
            self.asked
                .lock()
                .expect("the list")
                .push(("cores", address));
            self.smn
                .get(&address)
                .copied()
                .ok_or_else(|| HwError::Denied(format!("SMN 0x{address:X} denied")))
        }
    }

    /// A Ryzen 5 3600, family 17h model 71h - Matisse, the Ryzen machine's.
    fn matisse() -> Processor {
        Processor {
            vendor: Vendor::Amd,
            family: 0x17,
            model: 0x71,
            package_thermal: false,
            brand: "AMD Ryzen 5 3600 6-Core Processor".to_owned(),
        }
    }

    /// The backend as the service opens it on AMD: the package's handle and
    /// one for the cores, which asks P0 for 3600 MHz, the cores for 1.1 V,
    /// and on Matisse finds the regulator reporting both planes.
    fn an_amd_backend(processor: Processor) -> (CpuBackend, Asked) {
        let asked: Asked = Arc::new(Mutex::new(Vec::new()));
        let package = CpuReadings::with(
            processor.clone(),
            Box::new(Zen {
                handle: "package",
                smn: [(TCTL, 576 << 21)].into_iter().collect(),
                asked: Arc::clone(&asked),
            }),
        )
        .expect("readable")
        .expect("supported");
        let cores = CpuReadings::with(
            processor,
            Box::new(ZenCores {
                msr: [
                    (PSTATE_0, 0x90 | (8 << 8)),
                    (PSTATE_STATUS, 0x90 | (8 << 8) | (0x48 << 14)),
                    (POWER_UNIT, 0x000A_1003),
                ]
                .into_iter()
                .collect(),
                smn: [
                    (TCTL, 576 << 21),
                    (SVI_TELEMETRY, 0),
                    (SVI_CORE, 0x48 << 16),
                    (SVI_SOC, 0x70 << 16),
                ]
                .into_iter()
                .collect(),
                asked: Arc::clone(&asked),
                reads: std::sync::atomic::AtomicU64::new(1),
            }),
        )
        .expect("readable")
        .expect("supported");
        let backend = CpuBackend::with(package, Some(cores)).expect("identifiers");
        asked.lock().expect("the list").clear();
        (backend, asked)
    }

    /// ADR-0183: the second handle sweeps an AMD processor's cores - the
    /// voltage each asks for, its clock and its power, no temperature - and
    /// the regulator's two voltages on Matisse, all through the cores' own
    /// handle; the package's pass stays Tctl alone.
    #[test]
    fn an_amd_backend_sweeps_its_cores_through_the_second_handle() {
        let (mut backend, asked) = an_amd_backend(matisse());
        let described = backend.describe();
        let cores = described.voltages.len();
        assert!(cores > 0, "the machine that runs this has cores");
        assert!(described.cores.is_empty(), "no temperature per core");
        assert_eq!(described.clocks.len(), cores);
        assert_eq!(described.powers.len(), cores);
        assert_eq!(described.powers[0], "cpu/0/power/core-0");
        assert!(described.voltages_requested);
        assert_eq!(
            described.regulator_core.as_deref(),
            Some("cpu/0/volt/svi2-core")
        );
        assert_eq!(
            described.regulator_soc.as_deref(),
            Some("cpu/0/volt/svi2-soc")
        );

        let mut part = backend.slow_part().expect("an AMD processor has cores now");
        assert_eq!(part.sensors().len(), cores * 3 + 2);

        let mut out = Readings::new();
        backend.read(&mut out).expect("readable");
        assert_eq!(*asked.lock().expect("the list"), [("package", TCTL)]);
        asked.lock().expect("the list").clear();

        part.read(&mut out).expect("a sweep");
        std::thread::sleep(Duration::from_millis(20));
        part.read(&mut out).expect("a second");
        assert!(
            asked
                .lock()
                .expect("the list")
                .iter()
                .all(|(handle, _)| *handle == "cores")
        );
        let volts = out.get(&id("cpu/0/volt/core-0")).expect("a voltage");
        assert!((volts.value - 1.1).abs() < 1e-5, "{}", volts.value);
        // The clock while awake, P0's 3600 MHz times the counters' one and a
        // half (decided on 2026-10-22;
        // `a_core_s_clock_sensor_carries_its_clock_while_awake`).
        assert_eq!(
            out.get(&id("cpu/0/clock/core-0")),
            Some(SensorValue::valid(5_400.0))
        );
        let watts = out.get(&id("cpu/0/power/core-0")).expect("a power");
        assert_eq!(watts.status, SensorStatus::Valid);
        let core = out
            .get(&id("cpu/0/volt/svi2-core"))
            .expect("the core plane");
        assert!((core.value - 1.1).abs() < 1e-5, "{}", core.value);
        let soc = out.get(&id("cpu/0/volt/svi2-soc")).expect("the SoC plane");
        assert!((soc.value - 0.85).abs() < 1e-5, "{}", soc.value);
        assert!(out.get(&id("cpu/0/temp/core-0")).is_none());
    }

    /// The layout of an AMD processor: Tctl and the chiplets, the cores'
    /// requested voltages, clocks and powers, the regulator's two voltages,
    /// then the loads - whoever reads what; the voltages named as requests.
    #[test]
    fn the_amd_inventory_keeps_its_order_whoever_reads_the_cores() {
        let (mut backend, _) = an_amd_backend(matisse());
        let whole: Vec<(String, String)> = backend
            .enumerate()
            .expect("an inventory")
            .sensors
            .into_iter()
            .map(|sensor| (sensor.id.as_str().to_owned(), sensor.name))
            .collect();
        let cores = backend.describe().voltages.len();

        let _part = backend.slow_part();
        let after: Vec<(String, String)> = backend
            .enumerate()
            .expect("an inventory")
            .sensors
            .into_iter()
            .map(|sensor| (sensor.id.as_str().to_owned(), sensor.name))
            .collect();
        assert_eq!(whole, after);

        let ids: Vec<&str> = whole.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids[0], "cpu/0/temp/tctl");
        // Matisse's chiplet is not in this table, so none answered.
        assert_eq!(ids[1], "cpu/0/volt/core-0");
        assert_eq!(whole[1].1, "CPU Core #1 VID", "a request, named so");
        assert_eq!(ids[1 + cores], "cpu/0/clock/core-0");
        assert_eq!(ids[1 + cores * 2], "cpu/0/power/core-0");
        assert_eq!(whole[1 + cores * 2].1, "CPU Core #1");
        assert_eq!(ids[1 + cores * 3], "cpu/0/volt/svi2-core");
        assert_eq!(ids[2 + cores * 3], "cpu/0/volt/svi2-soc");
        assert_eq!(whole[2 + cores * 3].1, "CPU SoC (SVI2)");
        assert_eq!(ids[3 + cores * 3], "cpu/0/load/total");
        assert_eq!(ids[4 + cores * 3], "cpu/0/load/core-0");
    }

    /// A table of the SMU that answers a Ryzen 5 3600's values, counting its
    /// readings (ADR-0183).
    struct MadeTable(Arc<std::sync::atomic::AtomicU32>);

    impl crate::smu::Reader for MadeTable {
        fn version(&self) -> u32 {
            0x0024_0903
        }

        fn layout(&self) -> Option<&'static hwcockpit_hw::cpu::smu::Layout> {
            hwcockpit_hw::cpu::smu::layout(hwcockpit_hw::cpu::smu::CodeName::Matisse, 0x0024_0903)
        }

        fn read(
            &mut self,
        ) -> Result<
            Vec<(hwcockpit_hw::cpu::smu::Quantity, Option<f32>)>,
            hwcockpit_hw::cpu::smu::SmuError,
        > {
            use hwcockpit_hw::cpu::smu::Quantity;
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(vec![
                (Quantity::Tdc, Some(21.5)),
                (Quantity::Edc, Some(48.25)),
                (Quantity::FabricClock, Some(1600.0)),
                (Quantity::UncoreClock, Some(1600.0)),
                (Quantity::MemoryClock, Some(1600.0)),
                (Quantity::SocTemperature, Some(41.75)),
            ])
        }

        fn resolve(&mut self) -> Result<(), hwcockpit_hw::cpu::smu::SmuError> {
            Ok(())
        }
    }

    /// ADR-0183: the SMU's table is read by the part that sweeps
    /// the cores, after them and never on the package's thread; the backend
    /// offers it only once the part has checked the first table, and says
    /// so through `changed`, at the end of its inventory; switched off, it
    /// leaves the inventory again. The rule's source stays Tctl.
    #[test]
    fn the_smu_s_table_is_offered_once_checked_and_read_beside_the_cores() {
        use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
        let (mut backend, _) = an_amd_backend(matisse());
        let on = Arc::new(AtomicBool::new(true));
        let reads = Arc::new(AtomicU32::new(0));
        let shared = crate::smu::Shared::default();
        let switch_on = Arc::clone(&on);
        let counted = Arc::clone(&reads);
        let part = crate::smu::Part::new(
            (hwcockpit_hw::cpu::smu::CodeName::Matisse, Some(3200)),
            Box::new(move || switch_on.load(Ordering::SeqCst)),
            Box::new(move |_| {
                Ok(Box::new(MadeTable(Arc::clone(&counted))) as Box<dyn crate::smu::Reader>)
            }),
            shared.clone(),
        );
        backend.with_smu(shared, Some(part));

        let before: Vec<String> = backend
            .enumerate()
            .expect("an inventory")
            .sensors
            .iter()
            .map(|sensor| sensor.id.as_str().to_owned())
            .collect();
        assert!(!before.iter().any(|id| id == "cpu/0/temp/soc"));
        assert!(!backend.changed());
        let mut part = backend.slow_part().expect("the cores and the table");
        assert_eq!(part.name(), "cores");
        assert!(part.sensors().contains(&id("cpu/0/current/tdc")));
        assert!(part.sensors().contains(&id("cpu/0/clock/core-0")));

        // The package's pass sends the SMU nothing.
        backend.read(&mut Readings::new()).expect("the package");
        assert_eq!(reads.load(Ordering::SeqCst), 0);

        part.read(&mut Readings::new()).expect("the part");
        assert_eq!(reads.load(Ordering::SeqCst), 1, "the first table, checked");
        assert!(backend.changed(), "offered now");
        let after: Vec<String> = backend
            .enumerate()
            .expect("an inventory")
            .sensors
            .iter()
            .map(|sensor| sensor.id.as_str().to_owned())
            .collect();
        assert!(!backend.changed());
        assert_eq!(after[..before.len()], before[..], "the order kept");
        assert_eq!(
            after[before.len()..],
            [
                "cpu/0/current/tdc",
                "cpu/0/current/edc",
                "cpu/0/clock/fabric",
                "cpu/0/clock/uncore",
                "cpu/0/clock/memory",
                "cpu/0/temp/soc",
            ]
        );
        let mut out = Readings::new();
        part.read(&mut out).expect("the part");
        assert_eq!(
            out.get(&id("cpu/0/clock/memory"))
                .and_then(SensorValue::as_valid),
            Some(1600.0)
        );
        assert!(
            out.get(&id("cpu/0/volt/core-0")).is_some(),
            "the cores as before"
        );
        let said = backend.describe().smu.expect("said");
        assert_eq!(said.state, "reading");
        assert_eq!(said.memory_clock.as_deref(), Some("cpu/0/clock/memory"));

        on.store(false, Ordering::SeqCst);
        part.read(&mut Readings::new()).expect("the part");
        assert!(backend.changed());
        let off = backend.enumerate().expect("an inventory").sensors.len();
        assert_eq!(off, before.len());
        assert_eq!(backend.sensor().as_str(), "cpu/0/temp/tctl");
    }

    /// ADR-0184: the processor's telemetry is offered at the end of the
    /// inventory and read by the part that sweeps the cores, never on the
    /// package's pass; the rule's source stays the processor's own.
    #[test]
    fn the_telemetry_is_offered_and_read_beside_the_cores() {
        let (mut backend, _) = an_amd_backend(matisse());
        let source = backend.sensor().clone();
        let (opened, device) = crate::telemetry::made::opened(1);
        backend.with_telemetry(opened.processor.expect("a share"));
        let ids: Vec<String> = backend
            .enumerate()
            .expect("an inventory")
            .sensors
            .iter()
            .map(|sensor| sensor.id.as_str().to_owned())
            .collect();
        assert_eq!(
            ids[ids.len() - 8..],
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
        let mut part = backend.slow_part().expect("the cores and the telemetry");
        assert!(part.sensors().contains(&id("cpu/0/temp/pch")));
        assert!(part.sensors().contains(&id("cpu/0/clock/core-0")));

        let mut out = Readings::new();
        backend.read(&mut out).expect("the package");
        assert!(
            out.get(&id("cpu/0/temp/pch")).is_none(),
            "not on the package's pass"
        );

        part.read(&mut Readings::new()).expect("the part");
        *device.lock().expect("not poisoned") = Box::new(crate::telemetry::made::image(2));
        let mut out = Readings::new();
        part.read(&mut out).expect("the part");
        assert_eq!(
            out.get(&id("cpu/0/temp/pch"))
                .and_then(SensorValue::as_valid),
            Some(59.0)
        );
        assert!(
            out.get(&id("cpu/0/volt/core-0")).is_some(),
            "the cores as before"
        );
        assert_eq!(backend.sensor(), &source);
    }

    /// ADR-0215: the NPU's load is offered last in the inventory, named
    /// in `system.info`, and read by the part that sweeps the cores - never
    /// on the package's pass.
    #[test]
    fn the_npu_is_offered_and_read_beside_the_cores() {
        let (mut backend, _) = an_amd_backend(matisse());
        let part = crate::npu::Part::new(Box::new(crate::npu::tests::Answers(vec![
            Ok(None),
            Ok(Some(34.4)),
        ])))
        .expect("a part");
        backend.with_npu(part);
        let inventory = backend.enumerate().expect("an inventory");
        let last = inventory.sensors.last().expect("sensors");
        assert_eq!(last.id.as_str(), "cpu/0/load/npu");
        assert_eq!(last.kind, SensorKind::Load);
        assert_eq!(backend.describe().npu.as_deref(), Some("cpu/0/load/npu"));

        let mut part = backend.slow_part().expect("the cores and the NPU");
        assert!(part.sensors().contains(&id("cpu/0/load/npu")));
        let mut out = Readings::new();
        backend.read(&mut out).expect("the package");
        assert!(
            out.get(&id("cpu/0/load/npu")).is_none(),
            "not on the package's pass"
        );

        part.read(&mut Readings::new()).expect("the part");
        let mut out = Readings::new();
        part.read(&mut out).expect("the part");
        let load = out
            .get(&id("cpu/0/load/npu"))
            .and_then(SensorValue::as_valid)
            .expect("a load");
        assert!((load - 34.4).abs() < 1e-4, "{load}");
    }

    /// On a model whose regulator words the template does not read - here
    /// Raphael - the cores are swept and no regulator sensor is offered.
    #[test]
    fn an_amd_model_without_known_planes_has_no_regulator_sensors() {
        let (backend, _) = an_amd_backend(raphael());
        let described = backend.describe();
        assert_ne!(described.powers, [] as [String; 0]);
        assert_eq!(
            (described.regulator_core, described.regulator_soc),
            (None, None)
        );
    }

    /// `system.info`'s processor for each vendor, field by field as the
    /// registers make it.
    #[test]
    fn system_info_describes_each_vendor_as_its_registers_say() {
        let asked: Asked = Arc::new(Mutex::new(Vec::new()));
        let offset = |target: u64| {
            CpuReadings::with(
                meteor_lake(),
                Box::new(Told {
                    handle: "package",
                    fixed: [
                        (TEMPERATURE_TARGET, target),
                        (PLATFORM_INFO, (1 << 30) | (30 << 8)),
                        (PACKAGE_THERM_STATUS, (1 << 31) | (38 << 16)),
                    ]
                    .into_iter()
                    .collect(),
                    asked: Arc::clone(&asked),
                }),
            )
            .expect("readable")
            .expect("supported")
        };

        let intel = CpuBackend::with(offset((18 << 24) | (110 << 16)), None)
            .expect("identifiers")
            .describe();
        assert_eq!(intel.vendor, "intel");
        assert_eq!((intel.family, intel.model), (6, 0xAA));
        assert_eq!(intel.sensor, "cpu/0/temp/package");
        assert_eq!(intel.reading, "package");
        assert_eq!(intel.tj_max_celsius, Some(110.0));
        assert_eq!(intel.tcc_offset_kelvin, Some(18.0));
        assert_eq!(intel.throttle_celsius, Some(92.0));
        assert_eq!(intel.module.name, "IntelMSR");
        assert_eq!(intel.module.release, MODULE_RELEASE);
        assert_eq!((intel.module.file, intel.module.sha256), (None, None));
        assert_eq!(intel.chiplets, [] as [String; 0]);
        assert_eq!(intel.power, None, "no counter opened here");

        let no_offset = CpuBackend::with(offset(110 << 16), None)
            .expect("identifiers")
            .describe();
        assert_eq!(no_offset.tcc_offset_kelvin, Some(0.0), "nought, not none");
        assert_eq!(no_offset.throttle_celsius, Some(110.0));

        let amd = CpuBackend::with(a_zen_handle("package", 576, &asked), None)
            .expect("identifiers")
            .describe();
        assert_eq!(amd.vendor, "amd");
        assert_eq!(amd.brand, "AMD Ryzen 9 7950X 16-Core Processor");
        assert_eq!((amd.family, amd.model), (0x19, 0x61));
        assert_eq!(amd.sensor, "cpu/0/temp/tctl");
        assert_eq!(amd.reading, "tctl");
        assert_eq!(amd.tj_max_celsius, None);
        assert_eq!(amd.tcc_offset_kelvin, None);
        assert_eq!(amd.throttle_celsius, None);
        assert_eq!(amd.module.name, "AMDFamily17");
        assert_eq!(amd.module.release, MODULE_RELEASE);
        assert_eq!(amd.chiplets, ["cpu/0/temp/ccd-0", "cpu/0/temp/ccd-2"]);
        assert!(amd.cores.is_empty() && amd.voltages.is_empty() && amd.clocks.is_empty());
    }

    /// The power limits, the design power and the turbo steps reach
    /// `system.info` as the registers say them, read when the backend
    /// opened; a processor whose power registers fault describes the rest
    /// as before, and AMD describes none.
    #[test]
    fn system_info_carries_the_power_facts_the_registers_give() {
        let asked: Asked = Arc::new(Mutex::new(Vec::new()));
        let handle = |extra: &[(u32, u64)]| {
            let mut fixed: HashMap<u32, u64> = [
                (TEMPERATURE_TARGET, 110 << 16),
                (PLATFORM_INFO, 30 << 8),
                (PACKAGE_THERM_STATUS, (1 << 31) | (38 << 16)),
            ]
            .into_iter()
            .collect();
            fixed.extend(extra.iter().copied());
            CpuReadings::with(
                meteor_lake(),
                Box::new(Told {
                    handle: "package",
                    fixed,
                    asked: Arc::clone(&asked),
                }),
            )
            .expect("readable")
            .expect("supported")
        };

        let described = CpuBackend::with(
            handle(&[
                (0x606, 0x000A_0E03),
                (0x610, 0x8043_8200_00DD_80E0),
                (0x614, 0xE0),
                (0x1AD, 0x2D2D_3030),
            ]),
            None,
        )
        .expect("identifiers")
        .describe();
        let limits = described.power_limits.expect("the limits");
        assert_eq!(
            limits.pl1,
            Some(PowerLimit {
                watts: 28.0,
                window_s: 28.0,
                enabled: true,
                clamped: true,
            })
        );
        assert_eq!(limits.pl2.map(|limit| limit.watts), Some(64.0));
        assert!(limits.locked);
        assert_eq!(
            described.power_info,
            Some(PowerInfo {
                design_watts: Some(28.0),
                minimum_watts: None,
                maximum_watts: None,
                maximum_window_s: None,
            })
        );
        assert_eq!(described.turbo_mhz, [4800.0, 4800.0, 4500.0, 4500.0]);
        assert_eq!(described.limited_package, None, "no counter opened here");
        assert_eq!(
            described.throttle_celsius,
            Some(110.0),
            "the rest as before"
        );

        // Every power register faults, as on a processor without them.
        let bare = CpuBackend::with(handle(&[]), None)
            .expect("identifiers")
            .describe();
        assert_eq!((bare.power_limits, bare.power_info), (None, None));
        assert_eq!(bare.turbo_mhz, [] as [f32; 0]);
        assert_eq!(bare.tj_max_celsius, Some(110.0));

        // A design power of nought in every field is none.
        let blank = CpuBackend::with(handle(&[(0x606, 0x000A_0E03), (0x614, 0)]), None)
            .expect("identifiers")
            .describe();
        assert_eq!(blank.power_info, None);

        let amd = CpuBackend::with(a_zen_handle("package", 576, &asked), None)
            .expect("identifiers")
            .describe();
        assert_eq!((amd.power_limits, amd.power_info), (None, None));
        assert_eq!(amd.turbo_mhz, [] as [f32; 0]);
    }

    /// ADR-0285: the particulars reach the protocol as they were found - a
    /// fully associative cache says so and names no ways, an unknown
    /// associativity names none either.
    #[test]
    fn the_particulars_are_said_as_they_were_found() {
        use hwcockpit_hw::cpu::particulars::{Cache, CacheKind, Particulars, Ways};
        let cache = |level, kind, ways, count| Cache {
            level,
            kind,
            bytes: 32 << 10,
            ways,
            count,
        };
        let found = Particulars {
            stepping: 2,
            threads: Some(24),
            caches: vec![
                cache(1, CacheKind::Data, Ways::Count(8), 12),
                cache(2, CacheKind::Unified, Ways::Full, 1),
                cache(3, CacheKind::Unified, Ways::Unknown, 1),
            ],
            instruction_sets: vec!["sse2", "avx2"],
        };
        let said = said_particulars(&found, Some("AM4"));
        assert_eq!(said.stepping, 2);
        assert_eq!(said.threads, Some(24));
        assert_eq!(said.socket.as_deref(), Some("AM4"));
        assert_eq!(said.instruction_sets, ["sse2", "avx2"]);
        assert_eq!(
            (
                said.caches[0].kind.as_str(),
                said.caches[0].ways,
                said.caches[0].count
            ),
            ("data", Some(8), 12)
        );
        assert!(said.caches[1].fully_associative && said.caches[1].ways.is_none());
        assert!(!said.caches[2].fully_associative && said.caches[2].ways.is_none());
        assert_eq!(said_particulars(&found, None).socket, None);
    }
}
