// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
// Copyright (C) LibreHardwareMonitor and Contributors.
// Partial Copyright (C) Michael Möller <mmoeller@openhardwaremonitor.org> and Contributors.
//
// Source:  LibreHardwareMonitor 0.9.6 (Directory.Build.props, <Version>)
//          LibreHardwareMonitorLib/Interop/AtiAdlxx.cs
//            - UsePmLogForFamily, lines 229-232: the performance log from
//              FAMILY_AI on
//            - ADLPMLogSensors, lines 517-594: the sensor numbers below
//            - GCNFamilies, lines 596-615: FAMILY_AI = 141, FAMILY_NV3 = 145
//          LibreHardwareMonitorLib/Hardware/Gpu/AmdGpuGroup.cs
//            - the constructor, lines 23-148: which of ADL's adapters is
//              read - an identifier, AMD's vendor, one per bus and device,
//              the one with the performance log first and otherwise the one
//              with the most sensors
//            - IsAlreadyAdded, lines 150-160
//          LibreHardwareMonitorLib/Hardware/Gpu/AmdGpu.cs
//            - the sensors and their names, lines 77-110
//            - the memory's size, lines 154-160
//            - starting the performance log, lines 176-209; the sample rate,
//              line 65
//            - the Overdrive level, lines 211-243
//            - the fan's range, lines 245-250
//            - Update(), lines 313-441: which source answers what, per level
//            - IsSensorSupportedByPMLog, lines 443-457
//            - GetAdlSensor, lines 470-537: the log's answer, and when it is
//              too old to believe
//            - GetOD5CurrentActivity, lines 539-584; GetOD5FanSpeed, lines
//              586-598; GetOD5Temperature, lines 600-612
//            - GetODNTemperature, lines 622-642: the range that is believed
//            - GetOD6Power, lines 649-661: 1/256 W
//            - Close(), lines 663-685: the log stopped, its device destroyed
//            - GetReport(), lines 687-987: what the hardware report prints

//! Reading an AMD graphics card through ADL (ADR-0118). **Reads only.**
//!
//! `atiadlxx.dll` comes with AMD's driver; what is known about it is ported
//! from LibreHardwareMonitor under MPL-2.0, as for NVAPI - no vendor SDK is
//! obtained, copied or shipped (ADR-0118). A missing library is a machine
//! without an AMD driver, and no error (AGENTS.md, rule 8).
//!
//! Nothing here sets anything on a card. ADR-0118 decided reading first, and
//! the two setting functions ADL has for a fan, both in the Overdrive5
//! family, are not even bound (`library`).
//!
//! # Which source answers what
//!
//! ADL has grown by generations, and a card answers some of them. The
//! porting source asks in this order, and so does [`Amd::read`]:
//!
//! - **Overdrive5**, where the card says it supports Overdrive at all: the
//!   edge temperature, the fan in rpm and in percent, the engine's and the
//!   memory's clock, the core voltage and the engine's activity.
//! - **Overdrive6**, from level 6: four powers.
//! - **OverdriveN**, from level 7: the edge temperature again, finer, and
//!   the memory's, the voltage regulators', the liquid's, the PLX bridge's
//!   and the hot spot's.
//! - **The logs**, from level 8 or where Overdrive is not supported: the
//!   Overdrive8 log (`ADL2_New_QueryPMLogData_Get`), and from the Vega family
//!   on the performance log the driver keeps in memory once it is started
//!   ([`Logs::Start`]). Clocks, temperatures, the fan, voltages, activity and
//!   powers, by sensor number.
//!
//! A later source that answers replaces an earlier one's value; one that
//! does not leaves it ([`Answer::merge`]).
//!
//! # One caller at a time
//!
//! Every call into the library passes one gate of the process
//! (`library::GATE`); a caller that must not wait for ever - a request's
//! thread writing the hardware report - waits with a deadline ([`within`]).
//!
//! **Not checked on any card:** there is no AMD graphics card on any machine
//! this project is built or tested on (ADR-0118). Every answer below was
//! read against answers written down in the tests.
//!
//! [`Amd::read`]: crate::gpu::amd::Amd::read
//! [`Logs::Start`]: crate::gpu::amd::Logs::Start
//! [`Answer::merge`]: crate::gpu::amd::Answer::merge
//! [`within`]: crate::gpu::amd::within

pub mod adl;
mod library;

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use self::adl::{
    ADL_TRUE, AdapterInfo, Adl, FanSpeedInfo, LOG_SENSORS, LogAddress, LogSample, OdnTemperature,
    PowerKind, SensorData, SpeedType, VENDOR_AMD,
};
use crate::HwError;

/// How long [`probe`] waits for a call another thread has inside the
/// library before it says the driver is busy - as for NVAPI.
pub const PATIENCE: Duration = Duration::from_secs(2);

/// `GCNFamilies.FAMILY_AI`, Vega: from here on the performance log is read.
pub const FAMILY_AI: i32 = 141;

/// `GCNFamilies.FAMILY_NV3`, Navi 3x: from here on the board's power stands
/// for the card's.
pub const FAMILY_NV3: i32 = 145;

/// The performance log's sample rate, in milliseconds (`_pmLogSampleRate`).
const LOG_SAMPLE_RATE_MS: u32 = 1000;

/// The thermal controller and the fan every Overdrive5 call is asked about.
const CONTROLLER: i32 = 0;

/// A log older or newer than this is not believed: two days, in the 100 ns
/// steps of a Windows file time.
const LOG_LIMIT: u64 = 48 * 3600 * 10_000_000;

/// Between 1601 and 1970, in the 100 ns steps of a Windows file time.
const FILE_TIME_AT_UNIX_EPOCH: u64 = 116_444_736_000_000_000;

/// The performance log's sensor numbers read here (`ADLPMLogSensors`).
mod sensor {
    pub(super) const CLK_GFXCLK: u16 = 1;
    pub(super) const CLK_MEMCLK: u16 = 2;
    pub(super) const CLK_SOCCLK: u16 = 3;
    pub(super) const TEMPERATURE_EDGE: u16 = 8;
    pub(super) const TEMPERATURE_MEM: u16 = 9;
    pub(super) const TEMPERATURE_VRVDDC: u16 = 10;
    pub(super) const TEMPERATURE_VRMVDD: u16 = 11;
    pub(super) const TEMPERATURE_LIQUID: u16 = 12;
    pub(super) const TEMPERATURE_PLX: u16 = 13;
    pub(super) const FAN_RPM: u16 = 14;
    pub(super) const FAN_PERCENTAGE: u16 = 15;
    pub(super) const SOC_VOLTAGE: u16 = 16;
    pub(super) const SOC_POWER: u16 = 17;
    pub(super) const INFO_ACTIVITY_GFX: u16 = 19;
    pub(super) const INFO_ACTIVITY_MEM: u16 = 20;
    pub(super) const GFX_VOLTAGE: u16 = 21;
    pub(super) const MEM_VOLTAGE: u16 = 22;
    pub(super) const ASIC_POWER: u16 = 23;
    pub(super) const TEMPERATURE_HOTSPOT: u16 = 27;
    pub(super) const TEMPERATURE_GFX: u16 = 28;
    pub(super) const TEMPERATURE_SOC: u16 = 29;
    pub(super) const GFX_POWER: u16 = 30;
    pub(super) const BOARD_POWER: u16 = 73;
}

/// Runs `work` as the only caller of ADL in this process, waiting at most
/// `patience` for a call another thread has inside the library.
///
/// # Errors
///
/// [`HwError::Busy`] saying the driver is busy, when the gate was not
/// free within `patience`.
pub fn within<T>(patience: Duration, work: impl FnOnce() -> T) -> Result<T, HwError> {
    library::GATE.within(patience, work).ok_or_else(|| {
        HwError::Busy(format!(
            "the AMD driver is busy: another call into it did not come back within {} ms",
            patience.as_millis()
        ))
    })
}

/// Whether a card's performance log is started.
///
/// The service starts it, as the porting source does; the hardware report
/// does not, so that it never starts a second log beside the service's on
/// the same card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Logs {
    /// Start it where the card's family has one.
    Start,
    /// Leave it.
    Leave,
}

/// What one source said of one quantity.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Answer {
    /// No source has it on this card.
    #[default]
    Absent,
    /// A source has it, and gave no value this time - a log that is not yet
    /// written, or written too long ago.
    Silent,
    /// A value, in the quantity's unit.
    Read(f64),
}

impl Answer {
    /// The value, where there is one.
    #[must_use]
    pub const fn value(self) -> Option<f64> {
        match self {
            Self::Read(value) => Some(value),
            Self::Absent | Self::Silent => None,
        }
    }

    /// Whether a source has it at all - what decides whether the backend
    /// offers it.
    #[must_use]
    pub const fn offered(self) -> bool {
        !matches!(self, Self::Absent)
    }

    /// A later source's answer over an earlier one's: a value replaces
    /// whatever was there, and anything else leaves it - the porting
    /// source's `reset: false`.
    #[must_use]
    pub const fn merge(self, later: Self) -> Self {
        match (self, later) {
            (_, Self::Read(_)) => later,
            (Self::Read(_), _) => self,
            (Self::Silent, _) | (_, Self::Silent) => Self::Silent,
            (Self::Absent, Self::Absent) => Self::Absent,
        }
    }
}

/// What a card is read for: the porting source's sensors (`AmdGpu.cs`,
/// lines 77-110) but its frames per second, each in HardwareCockpit's unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Quantity {
    /// The edge temperature, "GPU Core" in the porting source, °C.
    TemperatureEdge,
    /// The memory's, °C.
    TemperatureMemory,
    /// The core voltage regulator's, °C.
    TemperatureVrVddc,
    /// The memory voltage regulator's, °C.
    TemperatureVrMvdd,
    /// The SoC's (`ADL_PMLOG_TEMPERATURE_SOC`), °C.
    TemperatureSoc,
    /// The liquid's, °C.
    TemperatureLiquid,
    /// The PLX bridge's, °C.
    TemperaturePlx,
    /// The hot spot's, °C.
    TemperatureHotSpot,
    /// The core's clock, MHz.
    ClockCore,
    /// The SoC's clock, MHz.
    ClockSoc,
    /// The memory's clock, MHz.
    ClockMemory,
    /// The fan's speed, rpm.
    FanRpm,
    /// The fan's duty, percent.
    FanPercent,
    /// The core's voltage, V.
    VoltageCore,
    /// The memory's voltage, V.
    VoltageMemory,
    /// The SoC's voltage, V.
    VoltageSoc,
    /// The engine's activity, percent.
    LoadCore,
    /// The memory controller's activity, percent.
    LoadMemory,
    /// The core's power, W.
    PowerCore,
    /// The package power tracking's, W.
    PowerPpt,
    /// The SoC's power, W.
    PowerSoc,
    /// The whole card's, "GPU Package" in the porting source, W.
    PowerTotal,
    /// The card's own memory in use, bytes.
    MemoryUsed,
}

impl Quantity {
    /// Every quantity, in the order above.
    pub const ALL: [Self; 23] = [
        Self::TemperatureEdge,
        Self::TemperatureMemory,
        Self::TemperatureVrVddc,
        Self::TemperatureVrMvdd,
        Self::TemperatureSoc,
        Self::TemperatureLiquid,
        Self::TemperaturePlx,
        Self::TemperatureHotSpot,
        Self::ClockCore,
        Self::ClockSoc,
        Self::ClockMemory,
        Self::FanRpm,
        Self::FanPercent,
        Self::VoltageCore,
        Self::VoltageMemory,
        Self::VoltageSoc,
        Self::LoadCore,
        Self::LoadMemory,
        Self::PowerCore,
        Self::PowerPpt,
        Self::PowerSoc,
        Self::PowerTotal,
        Self::MemoryUsed,
    ];

    /// Its place in [`Reading`].
    const fn at(self) -> usize {
        self as usize
    }
}

/// One reading of a card: an [`Answer`] per [`Quantity`].
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    answers: [Answer; Quantity::ALL.len()],
}

impl Default for Reading {
    fn default() -> Self {
        Self {
            answers: [Answer::Absent; Quantity::ALL.len()],
        }
    }
}

impl Reading {
    /// What was answered for one quantity.
    #[must_use]
    pub fn get(&self, quantity: Quantity) -> Answer {
        self.answers.get(quantity.at()).copied().unwrap_or_default()
    }

    /// Whether any quantity has a value.
    #[must_use]
    pub fn answered(&self) -> bool {
        self.answers.iter().any(|answer| answer.value().is_some())
    }

    /// Takes a source's answer over what earlier sources said.
    fn take(&mut self, quantity: Quantity, answer: Answer) {
        if let Some(slot) = self.answers.get_mut(quantity.at()) {
            *slot = slot.merge(answer);
        }
    }

    /// Takes a value, where there is one.
    fn take_value(&mut self, quantity: Quantity, value: Option<f64>) {
        if let Some(value) = value {
            self.take(quantity, Answer::Read(value));
        }
    }
}

/// Whether a card supports Overdrive, and which level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Overdrive {
    /// Whether it does.
    pub supported: bool,
    /// Which level: 5, 6, 7 (OverdriveN), 8; `-1` where nothing answered.
    pub level: i32,
}

/// One card, as it was found when ADL was opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    /// The adapter ADL is asked about it through.
    pub adapter: AdapterInfo,
    /// Its chip's family (`GCNFamilies`), nought where it was not answered.
    pub family: i32,
    /// Its Overdrive level.
    pub overdrive: Overdrive,
    /// Its fan's range, where `ADL2_Overdrive5_FanSpeedInfo_Get` answered.
    pub fan: Option<FanSpeedInfo>,
    /// Its own memory, in bytes, where `ADL2_Adapter_MemoryInfoX4_Get`
    /// answered.
    pub memory_total: Option<u64>,
    /// Whether its performance log runs.
    pub log: bool,
}

/// A card, with what has to be undone when it is let go.
struct Session {
    card: Card,
    /// The performance log's device, where one was created.
    device: Option<u32>,
    /// The sensors the log supports, as the card listed them.
    support: Vec<u16>,
    /// Where the started log keeps its readings.
    address: Option<LogAddress>,
}

/// ADL, held open, with the cards it is read for.
///
/// Opened once and kept: the service reads it on a sampler thread of its
/// own. Dropping it stops the performance logs it started, destroys their
/// devices and the context (`AmdGpu.Close`, `AmdGpuGroup.Close`).
pub struct Amd {
    adl: Box<dyn Adl>,
    sessions: Vec<Session>,
}

impl std::fmt::Debug for Amd {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Amd")
            .field("cards", &self.sessions.len())
            .finish_non_exhaustive()
    }
}

impl Amd {
    /// Opens `atiadlxx.dll` and chooses the cards, starting their
    /// performance logs.
    ///
    /// `Ok(None)` where there is nothing to read: no library - most
    /// machines - or no AMD adapter in it. Never an error for that
    /// (AGENTS.md, rule 8).
    ///
    /// # Errors
    ///
    /// What ADL answered where it is there and would not open or list its
    /// adapters.
    pub fn open() -> Result<Option<Self>, HwError> {
        let Some(library) = library::open()? else {
            return Ok(None);
        };
        Self::open_with(Box::new(library), Logs::Start)
    }

    /// Opens `atiadlxx.dll` as [`Amd::open`] does, but starts no
    /// performance log: for a reader beside the running service - the
    /// detailed hardware report (ADR-0187) - which must not put a second log
    /// beside the service's on the same card, as the report's probe does not
    /// ([`probe`]). What only a log gives is then silent.
    ///
    /// # Errors
    ///
    /// As [`Amd::open`].
    pub fn open_leaving_logs() -> Result<Option<Self>, HwError> {
        let Some(library) = library::open()? else {
            return Ok(None);
        };
        Self::open_with(Box::new(library), Logs::Leave)
    }

    /// Chooses the cards among what `adl` lists, as the porting source
    /// chooses them; `Ok(None)` where it lists no AMD adapter.
    ///
    /// The seam the service's tests open a made-up library through.
    ///
    /// # Errors
    ///
    /// What `adl` answered where it would not count or list its adapters.
    pub fn open_with(adl: Box<dyn Adl>, logs: Logs) -> Result<Option<Self>, HwError> {
        let sessions = choose(adl.as_ref(), logs)?;
        if sessions.is_empty() {
            return Ok(None);
        }
        Ok(Some(Self { adl, sessions }))
    }

    /// How many cards there are.
    #[must_use]
    pub fn card_count(&self) -> usize {
        self.sessions.len()
    }

    /// One card; `None` for a card there is not.
    #[must_use]
    pub fn card(&self, at: usize) -> Option<&Card> {
        self.sessions.get(at).map(|session| &session.card)
    }

    /// Reads one card once; `None` for a card there is not.
    #[must_use]
    pub fn read(&self, at: usize) -> Option<Reading> {
        let session = self.sessions.get(at)?;
        Some(read(self.adl.as_ref(), session, file_time_now()))
    }

    /// The library itself, for a report that asks each call by itself.
    #[must_use]
    pub fn adl(&self) -> &dyn Adl {
        self.adl.as_ref()
    }
}

impl Drop for Amd {
    fn drop(&mut self) {
        for session in &self.sessions {
            close(self.adl.as_ref(), session);
        }
    }
}

/// Which adapters are read, and opened (`AmdGpuGroup`, lines 44-137).
///
/// ADL lists an adapter once per output, so a card is several entries with
/// the same bus and device. An entry is a candidate where it has an
/// identifier and AMD's vendor, and its bus and device are not taken yet.
/// One whose performance log lists sensors is taken at once; the others
/// wait, and of those with one bus and device the one that answers most is
/// taken - the first where two answer as much.
fn choose(adl: &dyn Adl, logs: Logs) -> Result<Vec<Session>, HwError> {
    let count = usize::try_from(adl.adapter_count()?).unwrap_or(0);
    if count == 0 {
        return Ok(Vec::new());
    }
    let infos = adl.adapter_infos(count)?;
    let mut chosen: Vec<Session> = Vec::new();
    let mut waiting: Vec<(AdapterInfo, i32)> = Vec::new();
    for info in infos {
        let family = adl.gcn_info(info.index).map_or(0, |gcn| gcn.family);
        let logged = log_sensor_count(adl, info.index, family);
        if info.udid.is_empty() || info.vendor != VENDOR_AMD || taken(&chosen, &info) {
            continue;
        }
        if logged > 0 {
            chosen.push(open_card(adl, info, family, logs));
        } else {
            waiting.push((info, family));
        }
    }

    // Grouped by bus and device, in the order the groups first appear.
    let mut groups: Vec<Vec<(AdapterInfo, i32)>> = Vec::new();
    for (info, family) in waiting {
        match groups.iter_mut().find(|group| {
            group
                .first()
                .is_some_and(|(first, _)| same_place(first, &info))
        }) {
            Some(group) => group.push((info, family)),
            None => groups.push(vec![(info, family)]),
        }
    }
    for group in groups {
        if group
            .first()
            .is_some_and(|(first, _)| taken(&chosen, first))
        {
            continue;
        }
        let mut best: Option<(usize, Session)> = None;
        for (info, family) in group {
            let session = open_card(adl, info, family, logs);
            let answered = answered_count(adl, &session);
            match &best {
                Some((most, _)) if answered <= *most => close(adl, &session),
                _ => {
                    if let Some((_, beaten)) = best.replace((answered, session)) {
                        close(adl, &beaten);
                    }
                }
            }
        }
        if let Some((_, session)) = best {
            chosen.push(session);
        }
    }
    Ok(chosen)
}

/// Whether two of ADL's entries sit on one bus and device.
fn same_place(one: &AdapterInfo, other: &AdapterInfo) -> bool {
    one.bus == other.bus && one.device == other.device
}

/// `IsAlreadyAdded`: whether a chosen card sits where this entry does.
fn taken(chosen: &[Session], info: &AdapterInfo) -> bool {
    chosen
        .iter()
        .any(|session| same_place(&session.card.adapter, info))
}

/// How many sensors an adapter's performance log lists - its device
/// created to ask, and destroyed again (`AmdGpuGroup`, lines 91-112).
fn log_sensor_count(adl: &dyn Adl, adapter: i32, family: i32) -> usize {
    if family < FAMILY_AI {
        return 0;
    }
    let device = adl.log_device_create(adapter).ok();
    let count = device
        .and_then(|_| adl.log_support(adapter).ok())
        .map_or(0, |support| listed(&support).len());
    if let Some(device) = device.filter(|device| *device != 0) {
        let _ = adl.log_device_destroy(device);
    }
    count
}

/// A log's list up to the nought that ends it.
fn listed(support: &[u16]) -> &[u16] {
    let end = support
        .iter()
        .take(LOG_SENSORS)
        .position(|sensor| *sensor == 0)
        .unwrap_or(support.len().min(LOG_SENSORS));
    support.get(..end).unwrap_or_default()
}

/// How many quantities a card answers - what the porting source counts as
/// its sensors when it chooses among one card's entries.
fn answered_count(adl: &dyn Adl, session: &Session) -> usize {
    let reading = read(adl, session, file_time_now());
    Quantity::ALL
        .iter()
        .filter(|quantity| reading.get(**quantity).value().is_some())
        .count()
        + usize::from(session.card.memory_total.is_some())
}

/// Opens one card: its memory, its performance log, its Overdrive level and
/// its fan's range (`AmdGpu`, lines 154-252, without the frames per second
/// and without the fan's setting).
fn open_card(adl: &dyn Adl, adapter: AdapterInfo, family: i32, logs: Logs) -> Session {
    let index = adapter.index;
    let memory_total = adl
        .memory_info(index)
        .ok()
        .and_then(|memory| u64::try_from(memory.size).ok())
        .filter(|bytes| *bytes > 0);

    let mut device = None;
    let mut support = Vec::new();
    let mut address = None;
    if logs == Logs::Start && family >= FAMILY_AI {
        device = adl.log_device_create(index).ok();
        if let Some(created) = device
            && let Ok(listed_sensors) = adl.log_support(index)
        {
            support = listed_sensors;
            address = adl
                .log_start(index, listed(&support), LOG_SAMPLE_RATE_MS, created)
                .ok();
        }
    }

    let overdrive = overdrive_of(adl, index);
    let fan = adl.od5_fan_speed_info(index, CONTROLLER).ok();
    Session {
        card: Card {
            adapter,
            family,
            overdrive,
            fan,
            memory_total,
            log: address.is_some(),
        },
        device,
        support,
        address,
    }
}

/// The Overdrive level a card answers (`AmdGpu`, lines 211-243): what
/// `ADL2_Overdrive_Caps` says; otherwise 6 where Overdrive6 has
/// capabilities, 5 where Overdrive5 reports activity, `-1` where neither.
fn overdrive_of(adl: &dyn Adl, adapter: i32) -> Overdrive {
    if let Ok(caps) = adl.overdrive_caps(adapter) {
        return Overdrive {
            supported: caps.supported == ADL_TRUE,
            level: caps.version,
        };
    }
    if adl
        .od6_capabilities(adapter)
        .is_ok_and(|capabilities| capabilities > 0)
    {
        return Overdrive {
            supported: true,
            level: 6,
        };
    }
    if adl
        .od5_parameters(adapter)
        .is_ok_and(|parameters| parameters.activity_reporting > 0)
    {
        return Overdrive {
            supported: true,
            level: 5,
        };
    }
    Overdrive {
        supported: false,
        level: -1,
    }
}

/// Lets a card go: its log stopped where it was started, its device
/// destroyed where one was created (`AmdGpu.Close`, lines 674-682).
fn close(adl: &dyn Adl, session: &Session) {
    let index = session.card.adapter.index;
    if let Some(device) = session.device.filter(|device| *device != 0) {
        if session.address.is_some() {
            let _ = adl.log_stop(index, device);
        }
        let _ = adl.log_device_destroy(device);
    }
}

/// Now, as a Windows file time.
fn file_time_now() -> u64 {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let steps = u64::try_from(since.as_nanos() / 100).unwrap_or(u64::MAX);
    steps.saturating_add(FILE_TIME_AT_UNIX_EPOCH)
}

/// Whether a look at the log is to be believed (`AmdGpu`, lines 485-497):
/// written at all, at a sample rate under a day, within two days of now.
fn fresh(sample: &LogSample, now: u64) -> bool {
    sample.last_updated != 0
        && sample.sample_rate <= 86_400_000
        && now.saturating_add(LOG_LIMIT) >= sample.last_updated
        && now.saturating_sub(LOG_LIMIT) <= sample.last_updated
}

/// The two logs of one reading.
struct Logged<'a> {
    /// The sensors the performance log supports, where it runs.
    support: Option<&'a [u16]>,
    /// What the performance log holds now, where it runs and was read.
    sample: Option<LogSample>,
    /// The Overdrive8 log, where it answered.
    od8: Option<Vec<SensorData>>,
    now: u64,
}

impl Logged<'_> {
    /// One sensor of the logs (`GetAdlSensor`): whether either log has it,
    /// and what it says, divided by `divisor` - the porting source's factor
    /// of 0.001 for a millivolt is a divisor of 1000 here, which keeps the
    /// value exact where it is one.
    fn sensor(&self, number: u16, divisor: f64) -> (bool, Answer) {
        let by_log = number != 0
            && self
                .support
                .is_some_and(|support| support.contains(&number));
        let od8 = self.od8.as_deref();
        let by_od8 = od8
            .and_then(|sensors| sensors.get(usize::from(number)))
            .is_some_and(|sensor| sensor.supported);
        if !by_log && !by_od8 {
            return (false, Answer::Absent);
        }
        // A log that runs but was written too long ago, or not at all, is
        // not believed - and then the Overdrive8 log answers, where it can.
        let sample = self
            .sample
            .as_ref()
            .filter(|sample| self.support.is_some() && fresh(sample, self.now));
        if by_log && let Some(sample) = sample {
            let mut found = Answer::Silent;
            for [sensor, value] in sample.values.as_chunks::<2>().0 {
                if *sensor == 0 {
                    break;
                }
                // The last pair that names it, as the porting source reads
                // the whole list.
                if *sensor == u32::from(number) {
                    found = Answer::Read(f64::from(*value) / divisor);
                }
            }
            return (true, found);
        }
        let answer = match od8.and_then(|sensors| sensors.get(usize::from(number))) {
            Some(sensor) if sensor.supported => Answer::Read(f64::from(sensor.value) / divisor),
            _ => Answer::Silent,
        };
        (true, answer)
    }
}

/// One reading of one card, every source in the porting source's order
/// (`AmdGpu.Update`, lines 342-440, without the graphics kernel's part,
/// which the service reads itself, and without the frames per second).
fn read(adl: &dyn Adl, session: &Session, now: u64) -> Reading {
    let card = &session.card;
    let index = card.adapter.index;
    let mut reading = Reading::default();

    // In MB.
    reading.take_value(
        Quantity::MemoryUsed,
        adl.vram_usage_mb(index)
            .ok()
            .map(|megabytes| f64::from(megabytes) * 1_048_576.0),
    );

    if card.overdrive.supported {
        read_overdrive(adl, index, card.overdrive.level, &mut reading);
    }

    if card.overdrive.level >= 8 || !card.overdrive.supported {
        let logged = Logged {
            support: session.address.map(|_| session.support.as_slice()),
            sample: session.address.and_then(|address| adl.log_read(address)),
            od8: adl.od8_log(index).ok(),
            now,
        };
        read_logs(&logged, card.family, &mut reading);
    }
    reading
}

/// Overdrive5, 6 and N, as far as the card's level reaches.
fn read_overdrive(adl: &dyn Adl, index: i32, level: i32, reading: &mut Reading) {
    // GetOD5Temperature: millidegrees.
    reading.take_value(
        Quantity::TemperatureEdge,
        adl.od5_temperature(index, CONTROLLER)
            .ok()
            .map(|millidegrees| f64::from(millidegrees) / 1000.0),
    );
    // GetOD5FanSpeed, in both units.
    reading.take_value(
        Quantity::FanRpm,
        adl.od5_fan_speed(index, CONTROLLER, SpeedType::Rpm)
            .ok()
            .map(f64::from),
    );
    reading.take_value(
        Quantity::FanPercent,
        adl.od5_fan_speed(index, CONTROLLER, SpeedType::Percent)
            .ok()
            .map(f64::from),
    );
    // GetOD5CurrentActivity: clocks in 10 kHz, the voltage in millivolts,
    // each only above nought; the activity at most a hundred.
    if let Ok(activity) = adl.od5_activity(index) {
        let positive = |raw: i32, divisor: f64| (raw > 0).then(|| f64::from(raw) / divisor);
        reading.take_value(Quantity::ClockCore, positive(activity.engine_clock, 100.0));
        reading.take_value(
            Quantity::ClockMemory,
            positive(activity.memory_clock, 100.0),
        );
        reading.take_value(Quantity::VoltageCore, positive(activity.vddc, 1000.0));
        reading.take_value(
            Quantity::LoadCore,
            Some(f64::from(activity.activity_percent.min(100))),
        );
    }

    if level >= 6 {
        // GetOD6Power: 1/256 W, shifted as the porting source shifts it.
        for (kind, quantity) in [
            (PowerKind::Total, Quantity::PowerTotal),
            (PowerKind::Ppt, Quantity::PowerPpt),
            (PowerKind::Socket, Quantity::PowerSoc),
            (PowerKind::Chip, Quantity::PowerCore),
        ] {
            reading.take_value(
                quantity,
                adl.od6_power(index, kind)
                    .ok()
                    .map(|power| f64::from(power >> 8)),
            );
        }
    }

    if level >= 7 {
        for (kind, quantity) in [
            (OdnTemperature::Edge, Quantity::TemperatureEdge),
            (OdnTemperature::Memory, Quantity::TemperatureMemory),
            (OdnTemperature::VrVddc, Quantity::TemperatureVrVddc),
            (OdnTemperature::VrMvdd, Quantity::TemperatureVrMvdd),
            (OdnTemperature::Liquid, Quantity::TemperatureLiquid),
            (OdnTemperature::Plx, Quantity::TemperaturePlx),
            (OdnTemperature::HotSpot, Quantity::TemperatureHotSpot),
        ] {
            reading.take_value(
                quantity,
                adl.odn_temperature(index, kind)
                    .ok()
                    .and_then(|raw| odn_celsius(kind, raw)),
            );
        }
    }
}

/// An OverdriveN temperature in °C, where it is one to believe
/// (`GetODNTemperature`): the edge in millidegrees, the others in degrees,
/// and nothing outside ±256 °C - "some cards report 54000 degrees" for a
/// sensor that is not there.
fn odn_celsius(kind: OdnTemperature, raw: i32) -> Option<f64> {
    let (limit, divisor) = match kind {
        OdnTemperature::Edge => (256_000, 1000.0),
        _ => (256, 1.0),
    };
    (-limit..=limit)
        .contains(&raw)
        .then(|| f64::from(raw) / divisor)
}

/// The two logs, sensor by sensor in the porting source's order
/// (`AmdGpu.Update`, lines 392-440).
fn read_logs(logged: &Logged<'_>, family: i32, reading: &mut Reading) {
    let mut take = |quantity: Quantity, number: u16, divisor: f64| {
        let (supported, answer) = logged.sensor(number, divisor);
        reading.take(quantity, answer);
        supported
    };
    take(Quantity::ClockCore, sensor::CLK_GFXCLK, 1.0);
    take(Quantity::ClockSoc, sensor::CLK_SOCCLK, 1.0);
    take(Quantity::ClockMemory, sensor::CLK_MEMCLK, 1.0);

    if !take(Quantity::TemperatureEdge, sensor::TEMPERATURE_EDGE, 1.0) {
        take(Quantity::TemperatureEdge, sensor::TEMPERATURE_GFX, 1.0);
    }
    take(Quantity::TemperatureMemory, sensor::TEMPERATURE_MEM, 1.0);
    take(Quantity::TemperatureVrVddc, sensor::TEMPERATURE_VRVDDC, 1.0);
    take(Quantity::TemperatureVrMvdd, sensor::TEMPERATURE_VRMVDD, 1.0);
    take(Quantity::TemperatureLiquid, sensor::TEMPERATURE_LIQUID, 1.0);
    take(Quantity::TemperaturePlx, sensor::TEMPERATURE_PLX, 1.0);
    take(
        Quantity::TemperatureHotSpot,
        sensor::TEMPERATURE_HOTSPOT,
        1.0,
    );
    take(Quantity::TemperatureSoc, sensor::TEMPERATURE_SOC, 1.0);

    take(Quantity::FanRpm, sensor::FAN_RPM, 1.0);
    take(Quantity::FanPercent, sensor::FAN_PERCENTAGE, 1.0);

    // Millivolts.
    take(Quantity::VoltageCore, sensor::GFX_VOLTAGE, 1000.0);
    take(Quantity::VoltageSoc, sensor::SOC_VOLTAGE, 1000.0);
    take(Quantity::VoltageMemory, sensor::MEM_VOLTAGE, 1000.0);

    take(Quantity::LoadCore, sensor::INFO_ACTIVITY_GFX, 1.0);
    take(Quantity::LoadMemory, sensor::INFO_ACTIVITY_MEM, 1.0);

    // From Navi 3x on the board's power stands for the card's; before it,
    // the chip's where the card has it, the board's where it has not.
    if family >= FAMILY_NV3 || !take(Quantity::PowerTotal, sensor::ASIC_POWER, 1.0) {
        take(Quantity::PowerTotal, sensor::BOARD_POWER, 1.0);
    }
    take(Quantity::PowerCore, sensor::GFX_POWER, 1.0);
    take(Quantity::PowerSoc, sensor::SOC_POWER, 1.0);
}

/// What the hardware report says about ADL on this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Probe {
    /// One line per adapter ADL lists, and the count before them.
    pub adapters: Vec<String>,
    /// The cards read, each with what every call answered.
    pub cards: Vec<ProbeCard>,
}

/// One card in the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeCard {
    /// What the driver calls it.
    pub name: String,
    /// What each call answered, a line each.
    pub lines: Vec<String>,
}

/// Reads what ADL says about the graphics cards of this machine, for the
/// hardware report - the porting source's report, call by call.
///
/// Run as one, inside the gate, waiting at most [`PATIENCE`] for it. Starts
/// no performance log ([`Logs::Leave`]): the service may have one running on
/// the same card.
///
/// # Errors
///
/// What ADL answered where it would not open, or - saying so - that the
/// driver was busy for longer than [`PATIENCE`].
pub fn probe() -> Result<Option<Probe>, HwError> {
    within(PATIENCE, || {
        let Some(library) = library::open()? else {
            return Ok(None);
        };
        probe_with(Box::new(library))
    })?
}

/// [`probe`], against any [`Adl`].
///
/// # Errors
///
/// As [`Amd::open_with`].
pub fn probe_with(adl: Box<dyn Adl>) -> Result<Option<Probe>, HwError> {
    let adapters = adapter_lines(adl.as_ref());
    let cards = Amd::open_with(adl, Logs::Leave)?.map_or_else(Vec::new, |amd| {
        (0..amd.card_count())
            .filter_map(|at| card_lines(&amd, at))
            .collect()
    });
    Ok(Some(Probe { adapters, cards }))
}

/// A call's status, as the report writes it.
fn status<T>(answer: &Result<T, HwError>) -> String {
    match answer {
        Ok(_) => "OK".to_owned(),
        Err(problem) => problem.to_string(),
    }
}

/// Every adapter ADL lists (`AmdGpuGroup`, lines 37-112).
fn adapter_lines(adl: &dyn Adl) -> Vec<String> {
    let count = adl.adapter_count();
    let mut lines = vec![match &count {
        Ok(count) => format!("adapters: {count}"),
        Err(problem) => format!("adapters: {problem}"),
    }];
    let Some(count) = count.ok().and_then(|count| usize::try_from(count).ok()) else {
        return lines;
    };
    match adl.adapter_infos(count) {
        Ok(infos) => {
            for info in infos {
                let family = adl.gcn_info(info.index).map_or(0, |gcn| gcn.family);
                let active = adl
                    .active(info.index)
                    .map_or_else(|problem| problem.to_string(), |active| active.to_string());
                let id = adl
                    .adapter_id(info.index)
                    .map_or_else(|problem| problem.to_string(), |id| format!("0x{id:X}"));
                lines.push(format!(
                    "[{}] {} vendor=0x{:X} bus={} device={} function={} present={} active={} \
                     id={} family={} log sensors={} udid={} pnp={}",
                    info.index,
                    info.name,
                    info.vendor,
                    info.bus,
                    info.device,
                    info.function,
                    info.present,
                    active,
                    id,
                    family,
                    log_sensor_count(adl, info.index, family),
                    info.udid,
                    info.pnp
                ));
            }
        }
        Err(problem) => lines.push(format!("adapter list: {problem}")),
    }
    lines
}

/// What every call answers for one card (`AmdGpu.GetReport`).
fn card_lines(amd: &Amd, at: usize) -> Option<ProbeCard> {
    let card = amd.card(at)?;
    let adl = amd.adl();
    let index = card.adapter.index;
    let mut lines = vec![
        format!(
            "adapter {index}, family {}, overdrive supported={} level={}",
            card.family, card.overdrive.supported, card.overdrive.level
        ),
        match &card.fan {
            Some(fan) => format!(
                "fan range: {}..{} % {}..{} rpm flags=0x{:X}",
                fan.min_percent, fan.max_percent, fan.min_rpm, fan.max_rpm, fan.flags
            ),
            None => "fan range: not answered".to_owned(),
        },
    ];
    overdrive_lines(adl, index, &mut lines);
    let od8 = adl.od8_log(index);
    lines.push(match &od8 {
        Ok(sensors) => format!(
            "overdrive8 log: OK {}",
            sensors
                .iter()
                .enumerate()
                .filter(|(_, sensor)| sensor.supported)
                .map(|(number, sensor)| format!("[{number}]={}", sensor.value))
                .collect::<Vec<_>>()
                .join(" ")
        ),
        Err(problem) => format!("overdrive8 log: {problem}"),
    });
    let vram = adl.vram_usage_mb(index);
    lines.push(format!(
        "dedicated memory used: {} {:?} MB",
        status(&vram),
        vram.ok()
    ));
    let memory = adl.memory_info(index);
    lines.push(format!("memory: {} {:?}", status(&memory), memory.ok()));
    let reading = amd.read(at)?;
    lines.push(format!(
        "reading: {}",
        Quantity::ALL
            .iter()
            .filter_map(|quantity| reading
                .get(*quantity)
                .value()
                .map(|value| format!("{quantity:?}={value}")))
            .collect::<Vec<_>>()
            .join(" ")
    ));
    Some(ProbeCard {
        name: card.adapter.name.clone(),
        lines,
    })
}

/// What each of the Overdrive calls answers for one adapter.
fn overdrive_lines(adl: &dyn Adl, index: i32, lines: &mut Vec<String>) {
    let caps = adl.overdrive_caps(index);
    lines.push(format!("overdrive caps: {} {:?}", status(&caps), caps.ok()));
    let parameters = adl.od5_parameters(index);
    lines.push(format!(
        "overdrive5 parameters: {} {:?}",
        status(&parameters),
        parameters.ok()
    ));
    let temperature = adl.od5_temperature(index, CONTROLLER);
    lines.push(format!(
        "overdrive5 temperature: {} {:?} m°C",
        status(&temperature),
        temperature.ok()
    ));
    for unit in [SpeedType::Rpm, SpeedType::Percent] {
        let speed = adl.od5_fan_speed(index, CONTROLLER, unit);
        lines.push(format!(
            "overdrive5 fan {unit:?}: {} {:?}",
            status(&speed),
            speed.ok()
        ));
    }
    let activity = adl.od5_activity(index);
    lines.push(format!(
        "overdrive5 activity: {} {:?}",
        status(&activity),
        activity.ok()
    ));
    for kind in PowerKind::ALL {
        let power = adl.od6_power(index, kind);
        lines.push(format!(
            "overdrive6 power {}: {} {:?}",
            kind.name(),
            status(&power),
            power.ok()
        ));
    }
    for kind in OdnTemperature::ALL {
        let temperature = adl.odn_temperature(index, kind);
        lines.push(format!(
            "overdriveN temperature {}: {} {:?}",
            kind.name(),
            status(&temperature),
            temperature.ok()
        ));
    }
    let performance = adl.odn_performance(index);
    lines.push(match &performance {
        Ok(found) => format!(
            "overdriveN performance: OK {}",
            adl::OdnPerformance::NAMES
                .iter()
                .zip(found.values)
                .map(|(name, value)| format!("{name}={value}"))
                .collect::<Vec<_>>()
                .join(" ")
        ),
        Err(problem) => format!("overdriveN performance: {problem}"),
    });
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use super::adl::{
        Activity, GcnInfo, MemoryInfo, Od5Parameters, OdnPerformance, OverdriveCaps, missing,
    };
    use super::*;

    /// A made-up ADL: what each adapter answers, by its index. Every call
    /// not written down answers that the export is missing.
    #[derive(Default)]
    struct Fake {
        infos: Vec<AdapterInfo>,
        family: HashMap<i32, i32>,
        caps: HashMap<i32, OverdriveCaps>,
        od5_temperature: HashMap<i32, i32>,
        rpm: HashMap<i32, i32>,
        percent: HashMap<i32, i32>,
        activity: HashMap<i32, Activity>,
        od6_power: HashMap<i32, i32>,
        odn: HashMap<(i32, i32), i32>,
        od8: HashMap<i32, Vec<SensorData>>,
        support: HashMap<i32, Vec<u16>>,
        sample: Option<LogSample>,
        calls: Mutex<Vec<String>>,
    }

    impl Fake {
        fn said(&self, call: &str) {
            self.calls.lock().unwrap().push(call.to_owned());
        }

        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }
    }

    fn found<T: Copy>(map: &HashMap<i32, T>, adapter: i32, name: &str) -> Result<T, HwError> {
        map.get(&adapter).copied().ok_or_else(|| missing(name))
    }

    impl Adl for std::sync::Arc<Fake> {
        fn adapter_count(&self) -> Result<i32, HwError> {
            Ok(i32::try_from(self.infos.len()).unwrap())
        }
        fn adapter_infos(&self, count: usize) -> Result<Vec<AdapterInfo>, HwError> {
            Ok(self.infos.iter().take(count).cloned().collect())
        }
        fn active(&self, _: i32) -> Result<bool, HwError> {
            Ok(true)
        }
        fn gcn_info(&self, adapter: i32) -> Result<GcnInfo, HwError> {
            found(&self.family, adapter, "ADL2_GcnAsicInfo_Get").map(|family| GcnInfo {
                family,
                ..GcnInfo::default()
            })
        }
        fn adapter_id(&self, adapter: i32) -> Result<i32, HwError> {
            Ok(adapter)
        }
        fn log_device_create(&self, adapter: i32) -> Result<u32, HwError> {
            self.said(&format!("create {adapter}"));
            Ok(u32::try_from(adapter).unwrap() + 100)
        }
        fn log_device_destroy(&self, device: u32) -> Result<(), HwError> {
            self.said(&format!("destroy {device}"));
            Ok(())
        }
        fn log_support(&self, adapter: i32) -> Result<Vec<u16>, HwError> {
            self.support
                .get(&adapter)
                .cloned()
                .ok_or_else(|| missing("ADL2_Adapter_PMLog_Support_Get"))
        }
        fn log_start(
            &self,
            adapter: i32,
            _: &[u16],
            _: u32,
            _: u32,
        ) -> Result<LogAddress, HwError> {
            self.said(&format!("start {adapter}"));
            Ok(LogAddress(0x1000))
        }
        fn log_stop(&self, adapter: i32, _: u32) -> Result<(), HwError> {
            self.said(&format!("stop {adapter}"));
            Ok(())
        }
        fn log_read(&self, _: LogAddress) -> Option<LogSample> {
            self.sample.clone()
        }
        fn memory_info(&self, _: i32) -> Result<MemoryInfo, HwError> {
            Ok(MemoryInfo {
                size: 8 << 30,
                ..MemoryInfo::default()
            })
        }
        fn vram_usage_mb(&self, _: i32) -> Result<i32, HwError> {
            Err(missing("ADL2_Adapter_DedicatedVRAMUsage_Get"))
        }
        fn overdrive_caps(&self, adapter: i32) -> Result<OverdriveCaps, HwError> {
            found(&self.caps, adapter, "ADL2_Overdrive_Caps")
        }
        fn od6_capabilities(&self, _: i32) -> Result<i32, HwError> {
            Err(missing("ADL2_Overdrive6_Capabilities_Get"))
        }
        fn od5_parameters(&self, _: i32) -> Result<Od5Parameters, HwError> {
            Err(missing("ADL2_Overdrive5_ODParameters_Get"))
        }
        fn od5_temperature(&self, adapter: i32, _: i32) -> Result<i32, HwError> {
            found(
                &self.od5_temperature,
                adapter,
                "ADL2_Overdrive5_Temperature_Get",
            )
        }
        fn od5_fan_speed(&self, adapter: i32, _: i32, unit: SpeedType) -> Result<i32, HwError> {
            let map = match unit {
                SpeedType::Rpm => &self.rpm,
                SpeedType::Percent => &self.percent,
            };
            found(map, adapter, "ADL2_Overdrive5_FanSpeed_Get")
        }
        fn od5_fan_speed_info(&self, _: i32, _: i32) -> Result<FanSpeedInfo, HwError> {
            Err(missing("ADL2_Overdrive5_FanSpeedInfo_Get"))
        }
        fn od5_activity(&self, adapter: i32) -> Result<Activity, HwError> {
            found(
                &self.activity,
                adapter,
                "ADL2_Overdrive5_CurrentActivity_Get",
            )
        }
        fn od6_power(&self, adapter: i32, _: PowerKind) -> Result<i32, HwError> {
            found(&self.od6_power, adapter, "ADL2_Overdrive6_CurrentPower_Get")
        }
        fn odn_temperature(&self, adapter: i32, kind: OdnTemperature) -> Result<i32, HwError> {
            self.odn
                .get(&(adapter, kind.code()))
                .copied()
                .ok_or_else(|| missing("ADL2_OverdriveN_Temperature_Get"))
        }
        fn odn_performance(&self, _: i32) -> Result<OdnPerformance, HwError> {
            Err(missing("ADL2_OverdriveN_PerformanceStatus_Get"))
        }
        fn od8_log(&self, adapter: i32) -> Result<Vec<SensorData>, HwError> {
            self.od8
                .get(&adapter)
                .cloned()
                .ok_or_else(|| missing("ADL2_New_QueryPMLogData_Get"))
        }
    }

    fn adapter(index: i32, bus: i32) -> AdapterInfo {
        AdapterInfo {
            index,
            udid: format!("PCI_VEN_1002&DEV_73BF&SUBSYS_0E3A1002&REV_C1_{index}"),
            bus,
            device: 0,
            vendor: VENDOR_AMD,
            name: "AMD Radeon RX 6800".to_owned(),
            pnp: format!("PCI\\VEN_1002&DEV_73BF&SUBSYS_0E3A1002&REV_C1\\4&{bus}"),
            ..AdapterInfo::default()
        }
    }

    fn od8(entries: &[(u16, i32)]) -> Vec<SensorData> {
        let mut sensors = vec![SensorData::default(); LOG_SENSORS];
        for (number, value) in entries {
            sensors[usize::from(*number)] = SensorData {
                supported: true,
                value: *value,
            };
        }
        sensors
    }

    fn open(fake: Fake, logs: Logs) -> (std::sync::Arc<Fake>, Option<Amd>) {
        let fake = std::sync::Arc::new(fake);
        let amd = Amd::open_with(Box::new(std::sync::Arc::clone(&fake)), logs).unwrap();
        (fake, amd)
    }

    /// An Overdrive5 card: the edge in millidegrees, the fan in both units,
    /// the clocks in 10 kHz and the voltage in millivolts.
    #[test]
    fn an_overdrive5_card_is_read_in_its_units() {
        let fake = Fake {
            infos: vec![adapter(0, 3)],
            caps: HashMap::from([(
                0,
                OverdriveCaps {
                    supported: 1,
                    enabled: 1,
                    version: 5,
                },
            )]),
            od5_temperature: HashMap::from([(0, 61_500)]),
            rpm: HashMap::from([(0, 1450)]),
            percent: HashMap::from([(0, 34)]),
            activity: HashMap::from([(
                0,
                Activity {
                    engine_clock: 30_000,
                    memory_clock: 0,
                    vddc: 1_150,
                    activity_percent: 120,
                    ..Activity::default()
                },
            )]),
            ..Fake::default()
        };
        let (_, amd) = open(fake, Logs::Start);
        let amd = amd.expect("one card");
        let reading = amd.read(0).unwrap();
        let value = |quantity| reading.get(quantity).value();
        assert_eq!(value(Quantity::TemperatureEdge), Some(61.5));
        assert_eq!(value(Quantity::FanRpm), Some(1450.0));
        assert_eq!(value(Quantity::FanPercent), Some(34.0));
        assert_eq!(value(Quantity::ClockCore), Some(300.0));
        assert_eq!(value(Quantity::ClockMemory), None, "nought is no clock");
        assert_eq!(value(Quantity::VoltageCore), Some(1.15));
        assert_eq!(value(Quantity::LoadCore), Some(100.0), "at most a hundred");
        assert_eq!(value(Quantity::PowerTotal), None, "level 5 has no power");
        assert_eq!(amd.card(0).unwrap().memory_total, Some(8 << 30));
    }

    /// OverdriveN replaces the edge where it answers, believes nothing
    /// beyond 256 °C, and leaves the Overdrive5 value where it is refused.
    #[test]
    fn overdrive_n_replaces_the_edge_and_is_believed_within_its_range() {
        let fake = Fake {
            infos: vec![adapter(0, 3)],
            caps: HashMap::from([(
                0,
                OverdriveCaps {
                    supported: 1,
                    enabled: 1,
                    version: 7,
                },
            )]),
            od5_temperature: HashMap::from([(0, 60_000)]),
            od6_power: HashMap::from([(0, 150 << 8)]),
            odn: HashMap::from([
                ((0, OdnTemperature::Edge.code()), 62_250),
                ((0, OdnTemperature::HotSpot.code()), 81),
                ((0, OdnTemperature::Memory.code()), 54_000),
            ]),
            ..Fake::default()
        };
        let (_, amd) = open(fake, Logs::Start);
        let reading = amd.unwrap().read(0).unwrap();
        assert_eq!(reading.get(Quantity::TemperatureEdge).value(), Some(62.25));
        assert_eq!(
            reading.get(Quantity::TemperatureHotSpot).value(),
            Some(81.0)
        );
        assert_eq!(
            reading.get(Quantity::TemperatureMemory),
            Answer::Absent,
            "54000 degrees is a sensor that is not there"
        );
        assert_eq!(reading.get(Quantity::PowerTotal).value(), Some(150.0));
    }

    /// A Navi card reads from the logs: the Overdrive8 log where the
    /// performance log is not believed, the performance log where it is.
    #[test]
    fn a_navi_card_reads_its_logs() {
        let now = file_time_now();
        let fake = Fake {
            infos: vec![adapter(0, 3)],
            family: HashMap::from([(0, 143)]),
            caps: HashMap::from([(
                0,
                OverdriveCaps {
                    supported: 1,
                    enabled: 1,
                    version: 8,
                },
            )]),
            support: HashMap::from([(0, vec![8, 27, 14, 0])]),
            od8: HashMap::from([(0, od8(&[(8, 50), (27, 70), (14, 900), (15, 30), (23, 120)]))]),
            sample: Some(LogSample {
                sample_rate: 1000,
                last_updated: now,
                values: vec![8, 52, 27, 73, 0, 0],
            }),
            ..Fake::default()
        };
        let (fake, amd) = open(fake, Logs::Start);
        let amd = amd.unwrap();
        assert!(amd.card(0).unwrap().log, "the log was started");
        let reading = amd.read(0).unwrap();
        let value = |quantity| reading.get(quantity).value();
        assert_eq!(value(Quantity::TemperatureEdge), Some(52.0), "the log's");
        assert_eq!(value(Quantity::TemperatureHotSpot), Some(73.0));
        assert_eq!(
            reading.get(Quantity::FanRpm),
            Answer::Silent,
            "the log lists it and has not written it"
        );
        assert_eq!(
            value(Quantity::FanPercent),
            Some(30.0),
            "the Overdrive8 log's"
        );
        assert_eq!(value(Quantity::PowerTotal), Some(120.0), "the chip's power");
        drop(amd);
        let calls = fake.calls();
        assert!(
            calls.ends_with(&["stop 0".to_owned(), "destroy 100".to_owned()]),
            "the log is stopped and its device destroyed: {calls:?}"
        );
    }

    /// A log written two days ago is not believed, and the Overdrive8 log
    /// answers instead.
    #[test]
    fn a_stale_log_is_not_believed() {
        let now = file_time_now();
        let sample = |last_updated| LogSample {
            sample_rate: 1000,
            last_updated,
            values: Vec::new(),
        };
        assert!(fresh(&sample(now), now));
        assert!(!fresh(&sample(0), now), "never written");
        assert!(!fresh(&sample(now - LOG_LIMIT - 1), now));
        assert!(!fresh(&sample(now + LOG_LIMIT + 1), now));
        assert!(!fresh(
            &LogSample {
                sample_rate: 86_400_001,
                ..sample(now)
            },
            now
        ));
    }

    /// From Navi 3x on, the board's power is the card's even where the
    /// chip's is there.
    #[test]
    fn navi_3x_takes_the_board_s_power() {
        let fake = |family| Fake {
            infos: vec![adapter(0, 3)],
            family: HashMap::from([(0, family)]),
            od8: HashMap::from([(0, od8(&[(23, 120), (73, 200)]))]),
            ..Fake::default()
        };
        let (_, before) = open(fake(143), Logs::Leave);
        let (_, navi3) = open(fake(FAMILY_NV3), Logs::Leave);
        let power = |amd: Option<Amd>| amd.unwrap().read(0).unwrap().get(Quantity::PowerTotal);
        assert_eq!(power(before), Answer::Read(120.0));
        assert_eq!(power(navi3), Answer::Read(200.0));
    }

    /// One card listed once per output is read once; a second card on
    /// another bus is a card of its own; an adapter of another vendor or
    /// without an identifier is not read.
    #[test]
    fn a_card_is_read_once_per_bus_and_device() {
        let mut other_vendor = adapter(3, 9);
        other_vendor.vendor = 0x10DE;
        let mut no_identifier = adapter(4, 10);
        no_identifier.udid.clear();
        let fake = Fake {
            infos: vec![
                adapter(0, 3),
                adapter(1, 3),
                adapter(2, 5),
                other_vendor,
                no_identifier,
            ],
            // The second entry of the first card answers more than the first.
            od5_temperature: HashMap::from([(1, 50_000)]),
            caps: HashMap::from([
                (
                    0,
                    OverdriveCaps {
                        supported: 1,
                        enabled: 1,
                        version: 5,
                    },
                ),
                (
                    1,
                    OverdriveCaps {
                        supported: 1,
                        enabled: 1,
                        version: 5,
                    },
                ),
            ]),
            ..Fake::default()
        };
        let (_, amd) = open(fake, Logs::Start);
        let amd = amd.unwrap();
        let chosen: Vec<i32> = (0..amd.card_count())
            .map(|at| amd.card(at).unwrap().adapter.index)
            .collect();
        assert_eq!(
            chosen,
            vec![1, 2],
            "the entry that answers most, then the next card"
        );
    }

    /// An entry whose performance log lists sensors is taken at once, and
    /// the device made to ask is destroyed again.
    #[test]
    fn an_entry_with_a_log_is_taken_first() {
        let fake = Fake {
            infos: vec![adapter(0, 3), adapter(1, 3)],
            family: HashMap::from([(0, 141), (1, 141)]),
            support: HashMap::from([(1, vec![8, 0])]),
            ..Fake::default()
        };
        let (fake, amd) = open(fake, Logs::Leave);
        let amd = amd.unwrap();
        assert_eq!(amd.card_count(), 1);
        assert_eq!(amd.card(0).unwrap().adapter.index, 1);
        assert!(!amd.card(0).unwrap().log, "left, as the report leaves it");
        let calls = fake.calls();
        assert!(
            !calls.iter().any(|call| call.starts_with("start")),
            "{calls:?}"
        );
        let created = calls
            .iter()
            .filter(|call| call.starts_with("create"))
            .count();
        let destroyed = calls
            .iter()
            .filter(|call| call.starts_with("destroy"))
            .count();
        assert_eq!(created, destroyed, "{calls:?}");
    }

    /// No AMD adapter in the list: nothing to read, and no error.
    #[test]
    fn a_library_without_an_amd_adapter_is_nothing_to_read() {
        let mut other = adapter(0, 1);
        other.vendor = 0x8086;
        let (_, amd) = open(
            Fake {
                infos: vec![other],
                ..Fake::default()
            },
            Logs::Start,
        );
        assert!(amd.is_none());
    }

    /// A later source's value wins; a silence leaves an earlier value.
    #[test]
    fn a_later_answer_replaces_only_with_a_value() {
        use Answer::{Absent, Read, Silent};
        assert_eq!(Read(1.0).merge(Read(2.0)), Read(2.0));
        assert_eq!(Read(1.0).merge(Silent), Read(1.0));
        assert_eq!(Read(1.0).merge(Absent), Read(1.0));
        assert_eq!(Silent.merge(Absent), Silent);
        assert_eq!(Absent.merge(Silent), Silent);
        assert_eq!(Absent.merge(Absent), Absent);
        assert_eq!(Silent.merge(Read(3.0)), Read(3.0));
    }

    /// The report names every call, and what it answered.
    #[test]
    fn the_report_names_every_call() {
        let fake = std::sync::Arc::new(Fake {
            infos: vec![adapter(0, 3)],
            od5_temperature: HashMap::from([(0, 45_000)]),
            caps: HashMap::from([(
                0,
                OverdriveCaps {
                    supported: 1,
                    enabled: 1,
                    version: 5,
                },
            )]),
            ..Fake::default()
        });
        let probe = probe_with(Box::new(std::sync::Arc::clone(&fake)))
            .unwrap()
            .unwrap();
        assert_eq!(probe.adapters[0], "adapters: 1");
        assert!(
            probe.adapters[1].contains("vendor=0x1002"),
            "{:?}",
            probe.adapters
        );
        let lines = &probe.cards[0].lines;
        assert!(
            lines
                .iter()
                .any(|line| line == "overdrive5 temperature: OK Some(45000) m°C"),
            "{lines:?}"
        );
        assert!(
            lines
                .iter()
                .any(|line| line.contains("ADL2_OverdriveN_PerformanceStatus_Get")),
            "a missing export is named: {lines:?}"
        );
    }
}
