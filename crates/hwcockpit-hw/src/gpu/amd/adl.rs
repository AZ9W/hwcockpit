// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
// Copyright (C) LibreHardwareMonitor and Contributors.
//
// Source:  LibreHardwareMonitor 0.9.6 (Directory.Build.props, <Version>)
//          LibreHardwareMonitorLib/Interop/AtiAdlxx.cs
//            - ADL_DL_FANCTRL_SPEED_TYPE_PERCENT / _RPM, lines 19-20
//            - ADL_OK and ADL_TRUE, lines 27 and 37; ATI_VENDOR_ID, line 39
//            - ADL_PMLOG_MAX_SENSORS, line 41
//            - the exports and their parameters, lines 54-180
//            - ADLAdapterInfo, lines 334-367
//            - ADLODParameterRange / ADLODParameters, lines 369-388
//            - ADLPMActivity, lines 402-415
//            - ADLFanSpeedInfo, lines 433-442
//            - ADLODNCurrentPowerType, lines 444-450
//            - ADLODNPerformanceStatus, lines 465-486
//            - ADLODNTemperatureType, lines 488-499
//            - ADLSingleSensorData, lines 501-506
//            - ADLPMLogData, lines 655-675
//            - ADLGcnInfo, lines 677-689; ADLMemoryInfoX4, lines 691-713

//! What HardwareCockpit asks of ADL, one method per export (ADR-0118).
//!
//! The seam between the library and what is made of its answers: the real
//! `atiadlxx.dll` behind it (`super::library`), or a made-up one in a
//! test. There is no AMD card on any machine this project is built on, so
//! the way the answers are read is tested against answers written down.
//!
//! **Reads only.** No method here sets anything on a card: ADR-0118 binds
//! ADL read only, and `ADL2_Overdrive5_FanSpeed_Set` and
//! `ADL2_Overdrive5_FanSpeedToDefault_Set` are not bound at all. The one
//! thing asked of the driver that is not a question is the performance log
//! ([`Adl::log_start`]): a recording of the card's own sensors the driver
//! keeps in memory, started and stopped as the porting source does it.
//!
//! Every method answers the value, or an error: [`missing`] where the
//! library does not export the function - what the porting source asks
//! with `ADL_Method_Exists` before a call - and [`HwError::Refused`] with
//! ADL's status where it refused.

use crate::HwError;

/// `ADL_OK`: the call did what it was asked.
pub const STATUS_OK: i32 = 0;

/// `ADL_TRUE`.
pub const ADL_TRUE: i32 = 1;

/// `ATI_VENDOR_ID`: the PCI vendor every adapter worth reading names.
pub const VENDOR_AMD: i32 = 0x1002;

/// `ADL_PMLOG_MAX_SENSORS`: the length of the performance log's lists.
pub const LOG_SENSORS: usize = 256;

/// Says that `atiadlxx.dll` does not export `name` - what
/// `ADL_Method_Exists` answers `false` to.
#[must_use]
pub fn missing(name: &str) -> HwError {
    HwError::Unsupported(format!("atiadlxx.dll does not export {name}"))
}

/// A fan's speed in which unit (`ADL_DL_FANCTRL_SPEED_TYPE_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeedType {
    /// Percent of the fan's range.
    Percent,
    /// Revolutions per minute.
    Rpm,
}

impl SpeedType {
    /// The number ADL takes.
    #[must_use]
    pub const fn code(self) -> i32 {
        match self {
            Self::Percent => 1,
            Self::Rpm => 2,
        }
    }
}

/// Which power Overdrive6 is asked for (`ADLODNCurrentPowerType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerKind {
    /// `ODN_GPU_TOTAL_POWER`.
    Total,
    /// `ODN_GPU_PPT_POWER`.
    Ppt,
    /// `ODN_GPU_SOCKET_POWER`.
    Socket,
    /// `ODN_GPU_CHIP_POWER`.
    Chip,
}

impl PowerKind {
    /// Every kind, in ADL's order.
    pub const ALL: [Self; 4] = [Self::Total, Self::Ppt, Self::Socket, Self::Chip];

    /// The number ADL takes.
    #[must_use]
    pub const fn code(self) -> i32 {
        match self {
            Self::Total => 0,
            Self::Ppt => 1,
            Self::Socket => 2,
            Self::Chip => 3,
        }
    }

    /// ADL's name for it, for the report.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Total => "ODN_GPU_TOTAL_POWER",
            Self::Ppt => "ODN_GPU_PPT_POWER",
            Self::Socket => "ODN_GPU_SOCKET_POWER",
            Self::Chip => "ODN_GPU_CHIP_POWER",
        }
    }
}

/// Which temperature OverdriveN is asked for (`ADLODNTemperatureType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OdnTemperature {
    /// `EDGE`, the one the porting source calls the core's.
    Edge,
    /// `MEM`.
    Memory,
    /// `VRVDDC`.
    VrVddc,
    /// `VRMVDD`.
    VrMvdd,
    /// `LIQUID`.
    Liquid,
    /// `PLX`.
    Plx,
    /// `HOTSPOT`.
    HotSpot,
}

impl OdnTemperature {
    /// Every type, in ADL's order.
    pub const ALL: [Self; 7] = [
        Self::Edge,
        Self::Memory,
        Self::VrVddc,
        Self::VrMvdd,
        Self::Liquid,
        Self::Plx,
        Self::HotSpot,
    ];

    /// The number ADL takes.
    #[must_use]
    pub const fn code(self) -> i32 {
        match self {
            Self::Edge => 1,
            Self::Memory => 2,
            Self::VrVddc => 3,
            Self::VrMvdd => 4,
            Self::Liquid => 5,
            Self::Plx => 6,
            Self::HotSpot => 7,
        }
    }

    /// ADL's name for it, for the report.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Edge => "EDGE",
            Self::Memory => "MEM",
            Self::VrVddc => "VRVDDC",
            Self::VrMvdd => "VRMVDD",
            Self::Liquid => "LIQUID",
            Self::Plx => "PLX",
            Self::HotSpot => "HOTSPOT",
        }
    }
}

/// One adapter as `ADL2_Adapter_AdapterInfo_Get` lists it.
///
/// ADL lists an adapter once per output it drives, so one card is several
/// of these with the same bus and device; which one is read is decided as
/// the porting source decides it (`Amd::open_with`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AdapterInfo {
    /// The index every other call names the adapter by.
    pub index: i32,
    /// Its unique device identifier, `PCI_VEN_1002&...` on Windows.
    pub udid: String,
    /// Its PCI bus.
    pub bus: i32,
    /// Its PCI device.
    pub device: i32,
    /// Its PCI function.
    pub function: i32,
    /// The PCI vendor, as read out of [`AdapterInfo::udid`] - the field ADL
    /// fills is wrong on Windows (`vendor_of`).
    pub vendor: i32,
    /// What the driver calls it.
    pub name: String,
    /// The display it drives.
    pub display: String,
    /// Whether it is present.
    pub present: i32,
    /// Whether it exists.
    pub exist: i32,
    /// Its device instance path, `PCI\VEN_1002&DEV_...\...`.
    pub pnp: String,
}

/// What `ADL2_Overdrive_Caps` answers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OverdriveCaps {
    /// Whether Overdrive is supported, [`ADL_TRUE`] for yes.
    pub supported: i32,
    /// Whether it is enabled.
    pub enabled: i32,
    /// Which version of it: 5, 6, 7 (OverdriveN), 8.
    pub version: i32,
}

/// A range an Overdrive5 parameter may be set in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Range {
    /// Lowest.
    pub min: i32,
    /// Highest.
    pub max: i32,
    /// Step.
    pub step: i32,
}

/// What `ADL2_Overdrive5_ODParameters_Get` answers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Od5Parameters {
    /// How many performance levels there are.
    pub performance_levels: i32,
    /// Whether the activity is reported - what makes the porting source
    /// take Overdrive5 for a card's level.
    pub activity_reporting: i32,
    /// Whether the levels are discrete.
    pub discrete_levels: i32,
    /// The engine clock's range.
    pub engine_clock: Range,
    /// The memory clock's range.
    pub memory_clock: Range,
    /// The core voltage's range.
    pub vddc: Range,
}

/// What `ADL2_Overdrive5_FanSpeedInfo_Get` answers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FanSpeedInfo {
    /// What can be read and set, `ADL_DL_FANCTRL_SUPPORTS_*`.
    pub flags: i32,
    /// Lowest percentage.
    pub min_percent: i32,
    /// Highest percentage.
    pub max_percent: i32,
    /// Lowest speed.
    pub min_rpm: i32,
    /// Highest speed.
    pub max_rpm: i32,
}

/// What `ADL2_Overdrive5_CurrentActivity_Get` answers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Activity {
    /// The engine clock, in 10 kHz.
    pub engine_clock: i32,
    /// The memory clock, in 10 kHz.
    pub memory_clock: i32,
    /// The core voltage, in millivolts.
    pub vddc: i32,
    /// How busy the engine is, in percent.
    pub activity_percent: i32,
    /// The performance level now.
    pub performance_level: i32,
    /// The bus speed now.
    pub bus_speed: i32,
    /// The bus lanes now.
    pub bus_lanes: i32,
    /// The bus lanes at most.
    pub max_bus_lanes: i32,
}

/// What `ADL2_OverdriveN_PerformanceStatus_Get` answers, for the report:
/// eighteen words, named by [`OdnPerformance::NAMES`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OdnPerformance {
    /// In the order of the names.
    pub values: [i32; 18],
}

impl OdnPerformance {
    /// The porting source's names for the words, in their order.
    pub const NAMES: [&'static str; 18] = [
        "CoreClock",
        "MemoryClock",
        "DCEFClock",
        "GFXClock",
        "UVDClock",
        "VCEClock",
        "GPUActivityPercent",
        "CurrentCorePerformanceLevel",
        "CurrentMemoryPerformanceLevel",
        "CurrentDCEFPerformanceLevel",
        "CurrentGFXPerformanceLevel",
        "UVDPerformanceLevel",
        "VCEPerformanceLevel",
        "CurrentBusSpeed",
        "CurrentBusLanes",
        "MaximumBusLanes",
        "VDDC",
        "VDDCI",
    ];
}

/// What `ADL2_GcnAsicInfo_Get` answers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GcnInfo {
    /// Compute units.
    pub compute_units: i32,
    /// Texture units.
    pub texture_units: i32,
    /// Render back ends.
    pub render_backends: i32,
    /// The chip's family (`GCNFamilies`), which decides whether the
    /// performance log is read.
    pub family: i32,
    /// The chip's revision.
    pub revision: i32,
}

/// What `ADL2_Adapter_MemoryInfoX4_Get` answers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemoryInfo {
    /// The card's memory, in bytes.
    pub size: i64,
    /// Its type, in words.
    pub kind: String,
    /// The bandwidth of the highest default level, in MB/s.
    pub bandwidth: i64,
    /// HyperMemory, in bytes.
    pub hyper_memory: i64,
    /// Invisible memory, in bytes.
    pub invisible: i64,
    /// Visible memory, in bytes.
    pub visible: i64,
}

/// One sensor of the Overdrive8 log (`ADLSingleSensorData`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SensorData {
    /// Whether the card has it.
    pub supported: bool,
    /// Its value.
    pub value: i32,
}

/// One look at the performance log's memory (`ADLPMLogData`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LogSample {
    /// The driver's sample rate now, in milliseconds.
    pub sample_rate: u32,
    /// When it last wrote, as a Windows file time.
    pub last_updated: u64,
    /// Pairs of a sensor (`ADL_PMLOG_*`) and its value, ended by sensor
    /// nought: `2 * LOG_SENSORS` words.
    pub values: Vec<u32>,
}

/// Where a performance log a card started keeps its readings.
///
/// Only [`Adl::log_start`] hands one out, and only the [`Adl`] that handed
/// it out reads it: the library's own reads memory the driver mapped there,
/// and checks that the address is one it was given and has not stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LogAddress(pub u64);

/// One method per export of `atiadlxx.dll` HardwareCockpit calls, each with the
/// adapter's index where ADL takes one.
///
/// `Send`, because the backend that holds it is read on a sampler thread of
/// its own. Whatever implements it decides how calls are serialised; the
/// library's passes every call through one gate of the process.
pub trait Adl: Send {
    /// `ADL2_Adapter_NumberOfAdapters_Get`.
    ///
    /// # Errors
    ///
    /// What [`missing`] says where the library does not export the function,
    /// and [`HwError::Refused`] with ADL's status where it refuses.
    fn adapter_count(&self) -> Result<i32, HwError>;

    /// `ADL2_Adapter_AdapterInfo_Get`, for `count` adapters, with the
    /// vendor read out of the identifier.
    ///
    /// # Errors
    ///
    /// What [`missing`] says where the library does not export the function,
    /// [`HwError::Refused`] with ADL's status where it refuses, and
    /// [`HwError::Implausible`] where `count` adapters take more bytes than
    /// the call's length parameter can hold.
    fn adapter_infos(&self, count: usize) -> Result<Vec<AdapterInfo>, HwError>;

    /// `ADL2_Adapter_Active_Get`.
    ///
    /// # Errors
    ///
    /// What [`missing`] says where the library does not export the function,
    /// and [`HwError::Refused`] with ADL's status where it refuses.
    fn active(&self, adapter: i32) -> Result<bool, HwError>;

    /// `ADL2_GcnAsicInfo_Get`.
    ///
    /// # Errors
    ///
    /// What [`missing`] says where the library does not export the function,
    /// and [`HwError::Refused`] with ADL's status where it refuses.
    fn gcn_info(&self, adapter: i32) -> Result<GcnInfo, HwError>;

    /// `ADL2_Adapter_ID_Get`.
    ///
    /// # Errors
    ///
    /// What [`missing`] says where the library does not export the function,
    /// and [`HwError::Refused`] with ADL's status where it refuses.
    fn adapter_id(&self, adapter: i32) -> Result<i32, HwError>;

    /// `ADL2_Device_PMLog_Device_Create`: the device a performance log is
    /// kept for.
    ///
    /// # Errors
    ///
    /// What [`missing`] says where the library does not export the function,
    /// and [`HwError::Refused`] with ADL's status where it refuses.
    fn log_device_create(&self, adapter: i32) -> Result<u32, HwError>;

    /// `ADL2_Device_PMLog_Device_Destroy`.
    ///
    /// # Errors
    ///
    /// What [`missing`] says where the library does not export the function,
    /// and [`HwError::Refused`] with ADL's status where it refuses.
    fn log_device_destroy(&self, device: u32) -> Result<(), HwError>;

    /// `ADL2_Adapter_PMLog_Support_Get`: the sensors the log can keep, a
    /// list of [`LOG_SENSORS`] ended by nought.
    ///
    /// # Errors
    ///
    /// What [`missing`] says where the library does not export the function,
    /// and [`HwError::Refused`] with ADL's status where it refuses.
    fn log_support(&self, adapter: i32) -> Result<Vec<u16>, HwError>;

    /// `ADL2_Adapter_PMLog_Start`: the log of `sensors`, every
    /// `sample_rate_ms`; where the driver keeps it.
    ///
    /// # Errors
    ///
    /// What [`missing`] says where the library does not export the function,
    /// [`HwError::Refused`] with ADL's status where it refuses, and
    /// [`HwError::Access`] where it starts the log but answers no address.
    fn log_start(
        &self,
        adapter: i32,
        sensors: &[u16],
        sample_rate_ms: u32,
        device: u32,
    ) -> Result<LogAddress, HwError>;

    /// `ADL2_Adapter_PMLog_Stop`.
    ///
    /// # Errors
    ///
    /// What [`missing`] says where the library does not export the function,
    /// and [`HwError::Refused`] with ADL's status where it refuses.
    fn log_stop(&self, adapter: i32, device: u32) -> Result<(), HwError>;

    /// What a started log holds now; `None` for an address this [`Adl`]
    /// did not hand out or has stopped.
    fn log_read(&self, address: LogAddress) -> Option<LogSample>;

    /// `ADL2_Adapter_MemoryInfoX4_Get`.
    ///
    /// # Errors
    ///
    /// What [`missing`] says where the library does not export the function,
    /// and [`HwError::Refused`] with ADL's status where it refuses.
    fn memory_info(&self, adapter: i32) -> Result<MemoryInfo, HwError>;

    /// `ADL2_Adapter_DedicatedVRAMUsage_Get`, in MB.
    ///
    /// # Errors
    ///
    /// What [`missing`] says where the library does not export the function,
    /// and [`HwError::Refused`] with ADL's status where it refuses.
    fn vram_usage_mb(&self, adapter: i32) -> Result<i32, HwError>;

    /// `ADL2_Overdrive_Caps`.
    ///
    /// # Errors
    ///
    /// What [`missing`] says where the library does not export the function,
    /// and [`HwError::Refused`] with ADL's status where it refuses.
    fn overdrive_caps(&self, adapter: i32) -> Result<OverdriveCaps, HwError>;

    /// `ADL2_Overdrive6_Capabilities_Get`: its `iCapabilities`.
    ///
    /// # Errors
    ///
    /// What [`missing`] says where the library does not export the function,
    /// and [`HwError::Refused`] with ADL's status where it refuses.
    fn od6_capabilities(&self, adapter: i32) -> Result<i32, HwError>;

    /// `ADL2_Overdrive5_ODParameters_Get`.
    ///
    /// # Errors
    ///
    /// What [`missing`] says where the library does not export the function,
    /// and [`HwError::Refused`] with ADL's status where it refuses.
    fn od5_parameters(&self, adapter: i32) -> Result<Od5Parameters, HwError>;

    /// `ADL2_Overdrive5_Temperature_Get`, in millidegrees Celsius.
    ///
    /// # Errors
    ///
    /// What [`missing`] says where the library does not export the function,
    /// and [`HwError::Refused`] with ADL's status where it refuses.
    fn od5_temperature(&self, adapter: i32, controller: i32) -> Result<i32, HwError>;

    /// `ADL2_Overdrive5_FanSpeed_Get`, in the unit asked for.
    ///
    /// # Errors
    ///
    /// What [`missing`] says where the library does not export the function,
    /// and [`HwError::Refused`] with ADL's status where it refuses.
    fn od5_fan_speed(&self, adapter: i32, controller: i32, unit: SpeedType)
    -> Result<i32, HwError>;

    /// `ADL2_Overdrive5_FanSpeedInfo_Get`.
    ///
    /// # Errors
    ///
    /// What [`missing`] says where the library does not export the function,
    /// and [`HwError::Refused`] with ADL's status where it refuses.
    fn od5_fan_speed_info(&self, adapter: i32, controller: i32) -> Result<FanSpeedInfo, HwError>;

    /// `ADL2_Overdrive5_CurrentActivity_Get`.
    ///
    /// # Errors
    ///
    /// What [`missing`] says where the library does not export the function,
    /// and [`HwError::Refused`] with ADL's status where it refuses.
    fn od5_activity(&self, adapter: i32) -> Result<Activity, HwError>;

    /// `ADL2_Overdrive6_CurrentPower_Get`, in 1/256 W.
    ///
    /// # Errors
    ///
    /// What [`missing`] says where the library does not export the function,
    /// and [`HwError::Refused`] with ADL's status where it refuses.
    fn od6_power(&self, adapter: i32, kind: PowerKind) -> Result<i32, HwError>;

    /// `ADL2_OverdriveN_Temperature_Get`, in the unit the type has.
    ///
    /// # Errors
    ///
    /// What [`missing`] says where the library does not export the function,
    /// and [`HwError::Refused`] with ADL's status where it refuses.
    fn odn_temperature(&self, adapter: i32, kind: OdnTemperature) -> Result<i32, HwError>;

    /// `ADL2_OverdriveN_PerformanceStatus_Get`.
    ///
    /// # Errors
    ///
    /// What [`missing`] says where the library does not export the function,
    /// and [`HwError::Refused`] with ADL's status where it refuses.
    fn odn_performance(&self, adapter: i32) -> Result<OdnPerformance, HwError>;

    /// `ADL2_New_QueryPMLogData_Get`: the Overdrive8 log, one entry per
    /// sensor number, [`LOG_SENSORS`] of them.
    ///
    /// # Errors
    ///
    /// What [`missing`] says where the library does not export the function,
    /// and [`HwError::Refused`] with ADL's status where it refuses.
    fn od8_log(&self, adapter: i32) -> Result<Vec<SensorData>, HwError>;
}

/// The PCI vendor in an adapter's identifier.
///
/// The porting source reads it out of the identifier because the field ADL
/// fills "is wrong on Windows systems": first the Windows form
/// `PCI_VEN_1002&...`, hexadecimal; then the Unix form `a:b:vendor:d:e`,
/// decimal. `None` where neither is there, and the field ADL filled stays.
#[must_use]
pub fn vendor_of(udid: &str) -> Option<i32> {
    windows_vendor(udid).or_else(|| unix_vendor(udid))
}

/// `PCI_VEN_([A-Fa-f0-9]{1,4})&`, anywhere in the identifier.
fn windows_vendor(udid: &str) -> Option<i32> {
    const MARK: &[u8] = b"PCI_VEN_";
    let bytes = udid.as_bytes();
    (0..bytes.len()).find_map(|at| {
        let after = bytes.get(at..)?.strip_prefix(MARK)?;
        let digits = after
            .iter()
            .take(4)
            .take_while(|byte| byte.is_ascii_hexdigit())
            .count();
        if digits == 0 || after.get(digits) != Some(&b'&') {
            return None;
        }
        let text = std::str::from_utf8(after.get(..digits)?).ok()?;
        i32::from_str_radix(text, 16).ok()
    })
}

/// `[0-9]+:[0-9]+:([0-9]+):[0-9]+:[0-9]+`, the leftmost match.
fn unix_vendor(udid: &str) -> Option<i32> {
    let bytes = udid.as_bytes();
    (0..bytes.len()).find_map(|start| {
        let mut at = start;
        let mut groups: [(usize, usize); 5] = [(0, 0); 5];
        for (number, group) in groups.iter_mut().enumerate() {
            if number > 0 {
                if bytes.get(at) != Some(&b':') {
                    return None;
                }
                at += 1;
            }
            let begin = at;
            while bytes.get(at).is_some_and(u8::is_ascii_digit) {
                at += 1;
            }
            if at == begin {
                return None;
            }
            *group = (begin, at);
        }
        let (begin, end) = groups[2];
        udid.get(begin..end)?.parse().ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The vendor is read out of the identifier, in either form, as the
    /// porting source reads it.
    #[test]
    fn the_vendor_is_read_out_of_the_identifier() {
        assert_eq!(
            vendor_of("PCI_VEN_1002&DEV_73BF&SUBSYS_0E3A1002&REV_C1_6&2B0B8C8F&0&00000019A"),
            Some(0x1002)
        );
        assert_eq!(vendor_of("PCI_VEN_10DE&DEV_1D01"), Some(0x10DE));
        // Five digits before the ampersand are not a vendor.
        assert_eq!(vendor_of("PCI_VEN_10022&DEV_1"), None);
        // No ampersand after it either.
        assert_eq!(vendor_of("PCI_VEN_1002"), None);
        // The Unix form, decimal: 4098 is 0x1002.
        assert_eq!(vendor_of("0:3:4098:0:0"), Some(4098));
        assert_eq!(vendor_of("x 12:0:4098:5:1 y"), Some(4098));
        assert_eq!(vendor_of(""), None);
        assert_eq!(vendor_of("1:2:3:4"), None);
    }
}
