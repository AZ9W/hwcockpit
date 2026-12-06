// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
// Copyright (C) LibreHardwareMonitor and Contributors.
// Partial Copyright (C) Michael Möller <mmoeller@openhardwaremonitor.org> and Contributors.
//
// Source:  LibreHardwareMonitor 0.9.6 (Directory.Build.props, <Version>)
//          LibreHardwareMonitorLib/Interop/NvApi.cs
//            - Initialize(), lines 60-103: the entry point ids below
//            - MAKE_NVAPI_VERSION, line 277: size | (version << 16)
//            - NvSensor / NvThermalSettings, lines 412-427
//            - NvCooler / NvCoolerSettings, lines 489-540
//            - NvThermalTarget.All = 15, NvCoolerTarget.All = 7
//            - delegate signatures, lines 112, 148, 163, 169, 695, 698
//          LibreHardwareMonitorLib/Hardware/Gpu/NvidiaGpu.cs
//            - which call answers which question, and in what order
//
//          For the readings beyond temperature and coolers ([`Readings`],
//          a measurement for the test machine, 2026-10-17):
//          LibreHardwareMonitorLib/Interop/NvApi.cs
//            - entry point ids, lines 84-102; GetPCIIdentifiers, line 92,
//              its signature, line 160
//          LibreHardwareMonitorLib/Hardware/Gpu/NvidiaGpu.cs
//            - the subsystem as a board's identifier, lines 64-75 and 518-520;
//              the device identifier beside it, lines 1036-1049
//            - NvPowerTopology / NvPowerTopologyEntry, lines 307-323;
//              NvPowerTopologyDomain, lines 200-204
//            - NvDynamicPStatesInfo / NvDynamicPState, lines 453-468
//            - NvUsages / NvUsagesEntry, lines 470-488
//            - NvThermalSensors, lines 560-571
//            - NvMemoryInfoEx, lines 589-605
//            - NvGpuClockFrequencies, lines 621-629; its domain, 668-675;
//              NvGpuPublicClockId, lines 642-649
//            - NvGpuClientVoltRailsStatus, lines 631-639
//          For setting a cooler (ADR-0175, a measurement first):
//          LibreHardwareMonitorLib/Interop/NvApi.cs
//            - SetCoolerLevels, line 87, its signature, line 175
//            - NvLevelPolicy, lines 189-198; NvLevel / NvCoolerLevels,
//              lines 544-558
//          LibreHardwareMonitorLib/Hardware/Gpu/NvidiaGpu.cs
//            - setting a level, lines 1561-1569; handing back, 1588-1594
//          LibreHardwareMonitorLib/Hardware/Gpu/NvidiaGpu.cs
//            - the versions asked, lines 1320-1530; clock versions 1 to 3
//              tried in turn, lines 184-224; the thermal sensors' mask found
//              bit by bit, lines 114-130; kHz, line 671; microvolts in two
//              words, line 767; power in thousandths of a percent, line 757
//          For the newer coolers' interface, read only (2026-10-21, a card
//          that refuses `GetCoolerSettings` and has no tachometer):
//          LibreHardwareMonitorLib/Interop/NvApi.cs
//            - MAX_FAN_CONTROLLER_ITEMS, MAX_FAN_COOLERS_STATUS_ITEMS,
//              lines 12-13
//            - ClientFanCoolersGetStatus, line 95, and
//              ClientFanCoolersGetControl, line 97; their signatures, lines
//              124 and 127
//            - NvFanControlMode, lines 183-187
//            - NvFanCoolerControl / NvFanCoolerControlItem, lines 282-305
//            - NvFanCoolersStatus / NvFanCoolersStatusItem, lines 506-532
//          LibreHardwareMonitorLib/Hardware/Gpu/NvidiaGpu.cs
//            - the fans from the status, else the tachometer, lines 226-250;
//              the controls from the status and the control, else the
//              cooler settings, lines 252-303; read each update, lines
//              676-720; the report's section, lines 1200-1243; version 1 of
//              both structures, lines 1422-1455
//          For setting a cooler through the newer interface (ADR-0188):
//          LibreHardwareMonitorLib/Interop/NvApi.cs
//            - ClientFanCoolersSetControl, line 98, its signature, line 130
//          For telling two cards of one model apart (ADR-0228):
//          LibreHardwareMonitorLib/Interop/NvApi.cs
//            - GetBusId, line 93, its signature, line 142
//          LibreHardwareMonitorLib/Hardware/Gpu/NvidiaGpu.cs
//            - asked once per card, line 82; the answer is the PCI bus
//              number, as NVML is asked by it (`0000:{busId:X2}:00.0`),
//              lines 399-400
//          LibreHardwareMonitorLib/Hardware/Gpu/NvidiaGpu.cs
//            - the whole control table read, the driven entry set to
//              "manual" and its level, the table written back, lines
//              1571-1585; handed back with "auto" and level nought, lines
//              1595-1609

//! Reading an NVIDIA graphics card through NVAPI (ADR-0041).
//!
//! **Reads, and two setting functions.** ADR-0041 put the session 0 read test
//! before any write path; it is done. ADR-0175 put a measurement before the
//! write path itself: what the card reports after a level is set and after it
//! is handed back, each way. [`Nvidia::set_level`] and [`Nvidia::hand_back`]
//! are for that measurement (`examples/nvapi-cooler-test.rs`) and, through
//! [`Coolers`], for the writer of its own that ADR-0175 gives a card's coolers
//! (`crates/hwcockpitd/src/nvidia/writer.rs`), on a card that does not answer
//! the newer interface; [`Nvidia::set_fan_controls`] is that writer's on a card
//! that does (ADR-0188). The writer takes a cooler over only for a proof run on
//! the card's model, or once one has passed (ADR-0177, ADR-0188). [`Coolers`]
//! exists so that the writer's tests can drive a card that is not one.
//!
//! **The newer coolers' interface, and its one setting call (ADR-0188).**
//! A card that refuses `GetCoolerSettings` and measures nothing through
//! `GetTachReading` - a GeForce GTX 1650, 2026-10-21 - may still answer
//! `ClientFanCoolersGetStatus` and `ClientFanCoolersGetControl`
//! ([`Nvidia::fan_coolers`], [`Nvidia::fan_controls`]). Since ADR-0188 such
//! a card - and any card that answers `ClientFanCoolersGetControl` - is
//! written through the third call of that family,
//! `ClientFanCoolersSetControl`, which takes the whole control table at once
//! ([`Nvidia::set_fan_controls`]). This module reads the table and writes it
//! back as a whole, raw ([`ControlTable`]): which entry is changed, and how
//! the rest is held to what was read, is the writer's
//! (`crates/hwcockpitd/src/nvidia/table.rs`). The two setting functions are a
//! closed list (`the_entry_points_are_a_closed_list`).
//!
//! [`Nvidia::fan_coolers`]: crate::gpu::nvapi::Nvidia::fan_coolers
//! [`Nvidia::fan_controls`]: crate::gpu::nvapi::Nvidia::fan_controls
//! [`Nvidia::set_fan_controls`]: crate::gpu::nvapi::Nvidia::set_fan_controls
//! [`ControlTable`]: crate::gpu::nvapi::ControlTable
//!
//! # One caller at a time
//!
//! Whether NVAPI tolerates two threads inside it at once is said nowhere
//! this project may cite, and three threads of the service reach it: the
//! sampler that reads the cards, a request's thread that writes the hardware
//! report ([`probe`]), and the check at start. So every call into the
//! library passes one gate of the process (`GATE`), and no two threads are
//! inside `nvapi64.dll` together, whatever it tolerates. A caller that must
//! not wait for ever behind a call that hangs - a request's thread - waits
//! with a deadline ([`within`]) and is told the driver is busy instead.
//!
//! [`Nvidia::set_level`]: crate::gpu::nvapi::Nvidia::set_level
//! [`Nvidia::hand_back`]: crate::gpu::nvapi::Nvidia::hand_back
//! [`Coolers`]: crate::gpu::nvapi::Coolers
//! [`probe`]: crate::gpu::nvapi::probe
//! [`within`]: crate::gpu::nvapi::within
//!
//! # Why this interface and not NVML
//!
//! NVML is documented and versioned, and it can set a fan. What it cannot do
//! is say where a fan's range begins. A GeForce GT 1030 refuses to run its
//! cooler below 30 %, and a curve that falls under that is raised by the card
//! without telling anybody - so HardwareCockpit would show what somebody meant
//! instead of what the card does. `CurrentMin` comes from NVAPI alone, and
//! F-031 asks for it by name.
//!
//! # How it is reached
//!
//! `nvapi64.dll` exports exactly one useful symbol, `nvapi_QueryInterface`.
//! Everything else is looked up through it by a numeric id. The ids are not
//! documented; they are the ones every Windows tool uses, taken from the
//! source named above.
//!
//! Structures carry their own size in their first field, as `size |
//! (version << 16)`. Get it wrong and the call fails with
//! `IncompatibleStructVersion` - which is a clear answer, not a crash, and
//! [`Probe`](crate::gpu::nvapi::Probe) reports it as such.

use std::ffi::c_void;
use std::marker::PhantomData;
use std::sync::{PoisonError, RwLock};
use std::time::Duration;

use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::core::{PCSTR, w};

use super::gate::Gate;
use crate::HwError;

/// `NvAPI_Initialize`.
const ID_INITIALIZE: Function<FnInitialize> = Function::new(0x0150_E828, "NvAPI_Initialize");

/// `NvAPI_EnumPhysicalGPUs`.
const ID_ENUM_PHYSICAL_GPUS: Function<FnEnumerate> =
    Function::new(0xE5AC_921F, "NvAPI_EnumPhysicalGPUs");

/// `NvAPI_GPU_GetFullName`.
const ID_GET_FULL_NAME: Function<FnFullName> = Function::new(0xCEEE_8E9F, "NvAPI_GPU_GetFullName");

/// `NvAPI_GPU_GetThermalSettings`.
const ID_GET_THERMAL_SETTINGS: Function<FnThermal> =
    Function::new(0xE364_0A56, "NvAPI_GPU_GetThermalSettings");

/// `NvAPI_GPU_GetCoolerSettings`.
const ID_GET_COOLER_SETTINGS: Function<FnCoolers> =
    Function::new(0xDA14_1340, "NvAPI_GPU_GetCoolerSettings");

/// `NvAPI_GPU_SetCoolerLevels`.
const ID_SET_COOLER_LEVELS: Function<FnSetLevels> =
    Function::new(0x891F_A0AE, "NvAPI_GPU_SetCoolerLevels");

/// `NvLevelPolicy.Manual`: the level is the one set.
pub const POLICY_MANUAL: u32 = 1;

/// `NvLevelPolicy.Auto`, which LibreHardwareMonitor writes to hand a cooler
/// back. Whether a card then reports the policy it had before is what the
/// measurement of ADR-0175 finds out.
pub const POLICY_AUTO: u32 = 32;

/// `NvAPI_GPU_GetTachReading`.
const ID_GET_TACH_READING: Function<FnTach> =
    Function::new(0x5F60_8315, "NvAPI_GPU_GetTachReading");

/// `NvAPI_GetInterfaceVersionString`.
const ID_INTERFACE_VERSION: Function<FnVersionString> =
    Function::new(0x0105_3FA5, "NvAPI_GetInterfaceVersionString");

/// `NvAPI_GPU_GetAllClockFrequencies`.
const ID_GET_ALL_CLOCK_FREQUENCIES: Function<FnFill<ClockFrequencies>> =
    Function::new(0xDCB6_16C3, "NvAPI_GPU_GetAllClockFrequencies");

/// `NvAPI_GPU_GetDynamicPstatesInfoEx`.
const ID_GET_DYNAMIC_PSTATES_INFO_EX: Function<FnFill<PstatesInfo>> =
    Function::new(0x60DE_D2ED, "NvAPI_GPU_GetDynamicPstatesInfoEx");

/// `NvAPI_GPU_GetUsages`.
const ID_GET_USAGES: Function<FnFill<Usages>> = Function::new(0x189A_1FDF, "NvAPI_GPU_GetUsages");

/// `NvAPI_GPU_GetMemoryInfoEx`.
const ID_GET_MEMORY_INFO_EX: Function<FnFill<MemoryInfoEx>> =
    Function::new(0xC059_9498, "NvAPI_GPU_GetMemoryInfoEx");

/// `NvAPI_GPU_ClientPowerTopologyGetStatus`.
const ID_POWER_TOPOLOGY_GET_STATUS: Function<FnFill<PowerTopology>> =
    Function::new(0xEDCF_624E, "NvAPI_GPU_ClientPowerTopologyGetStatus");

/// `NvAPI_GPU_ClientVoltRailsGetStatus`.
const ID_VOLT_RAILS_GET_STATUS: Function<FnFill<VoltRails>> =
    Function::new(0x465F_9BCF, "NvAPI_GPU_ClientVoltRailsGetStatus");

/// `NvAPI_GPU_GetThermalSensors`.
const ID_GET_THERMAL_SENSORS: Function<FnFill<ThermalSensors>> =
    Function::new(0x65FE_3AAD, "NvAPI_GPU_GetThermalSensors");

/// `NvAPI_GPU_GetPCIIdentifiers`.
const ID_GET_PCI_IDENTIFIERS: Function<FnPciIdentifiers> =
    Function::new(0x2DDF_B66E, "NvAPI_GPU_GetPCIIdentifiers");

/// `NvAPI_GPU_GetBusId`: the PCI bus the card sits on. Reads.
const ID_GET_BUS_ID: Function<FnBusId> = Function::new(0x1BE0_B8E5, "NvAPI_GPU_GetBusId");

/// `NvAPI_GPU_ClientFanCoolersGetStatus`: per cooler its id, speed and
/// level. Reads.
const ID_FAN_COOLERS_GET_STATUS: Function<FnFill<FanCoolersStatus>> =
    Function::new(0x35AE_D5E8, "NvAPI_GPU_ClientFanCoolersGetStatus");

/// `NvAPI_GPU_ClientFanCoolersGetControl`: per cooler its id, level and
/// control mode. Reads.
const ID_FAN_COOLERS_GET_CONTROL: Function<FnFill<FanCoolerControl>> =
    Function::new(0x814B_209F, "NvAPI_GPU_ClientFanCoolersGetControl");

/// `NvAPI_GPU_ClientFanCoolersSetControl`: the whole control table, every
/// cooler of the card in one call. The second setting function (ADR-0188).
const ID_FAN_COOLERS_SET_CONTROL: Function<FnFill<FanCoolerControl>> =
    Function::new(0xA589_71A5, "NvAPI_GPU_ClientFanCoolersSetControl");

/// Coolers `ClientFanCoolersGetStatus` reports at most
/// (`MAX_FAN_COOLERS_STATUS_ITEMS`).
const MAX_FAN_COOLERS_STATUS_ITEMS: usize = 32;

/// Coolers `ClientFanCoolersGetControl` reports at most
/// (`MAX_FAN_CONTROLLER_ITEMS`).
const MAX_FAN_CONTROLLER_ITEMS: usize = 32;

/// `NvFanControlMode.Auto`: the card's own control.
pub const FAN_CONTROL_AUTO: u32 = 0;

/// `NvFanControlMode.Manual`: a level somebody set.
pub const FAN_CONTROL_MANUAL: u32 = 1;

/// Clock domains `GetAllClockFrequencies` reports.
const MAX_PUBLIC_CLOCKS: usize = 32;

/// Utilisation domains `GetDynamicPstatesInfoEx` and `GetUsages` report.
const MAX_UTILIZATIONS: usize = 8;

/// Power domains `ClientPowerTopologyGetStatus` reports.
const MAX_POWER_TOPOLOGIES: usize = 4;

/// Temperatures `GetThermalSensors` reports.
const THERMAL_SENSOR_TEMPERATURES: usize = 32;

/// Largest number of cards NVAPI will enumerate.
const MAX_PHYSICAL_GPUS: usize = 64;

/// Thermal sensors a card reports through `GetThermalSettings`.
const MAX_THERMAL_SENSORS: usize = 3;

/// Coolers a card reports through `GetCoolerSettings`.
const MAX_COOLERS: usize = 20;

/// Length of NVAPI's own short string type.
const SHORT_STRING: usize = 64;

/// `NvThermalTarget.All` - ask for every sensor at once.
const THERMAL_TARGET_ALL: i32 = 15;

/// `NvCoolerTarget.All` - ask for every cooler at once.
const COOLER_TARGET_ALL: i32 = 7;

/// `NvStatus.OK`.
const STATUS_OK: i32 = 0;

/// `NvStatus.InvalidHandle`, what every call through a handle answers once a
/// driver reset has left it invalid (`NvApi.cs`, line 336; see
/// [`Nvidia::enumerate_again`]).
pub const STATUS_INVALID_HANDLE: i32 = -8;

/// `NvStatus.HandleInvalidated`, the other answer a handle gives once the
/// driver has been reset (`NvApi.cs`, line 338).
pub const STATUS_HANDLE_INVALIDATED: i32 = -10;

/// Whether the driver refused a call because a reset left the card's handle
/// invalid - either of the two statuses NVAPI answers then
/// ([`STATUS_INVALID_HANDLE`], [`STATUS_HANDLE_INVALIDATED`]); the cards are
/// to be enumerated again ([`Nvidia::enumerate_again`]).
#[must_use]
pub fn handle_lost(problem: &HwError) -> bool {
    matches!(
        problem,
        HwError::Refused {
            status: STATUS_INVALID_HANDLE | STATUS_HANDLE_INVALIDATED,
            ..
        }
    )
}

/// How long [`probe`] waits for a call another thread has inside the driver
/// before it says the driver is busy.
///
/// The probe runs on a request's thread, with a window waiting for the
/// report; a call that has held the driver for two seconds is not one that
/// window should wait out.
pub const PATIENCE: Duration = Duration::from_secs(2);

/// One thermal sensor, exactly as NVAPI lays it out.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Sensor {
    controller: i32,
    default_min_temp: u32,
    default_max_temp: u32,
    current_temp: u32,
    target: i32,
}

/// The thermal block: a version, a count, and a fixed array.
#[repr(C)]
struct ThermalSettings {
    version: u32,
    count: u32,
    sensors: [Sensor; MAX_THERMAL_SENSORS],
}

/// One cooler, exactly as NVAPI lays it out. Twelve signed words, no padding.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Cooler {
    kind: i32,
    controller: i32,
    default_min: i32,
    default_max: i32,
    current_min: i32,
    current_max: i32,
    current_level: i32,
    default_policy: i32,
    current_policy: i32,
    target: i32,
    control_type: i32,
    active: i32,
}

/// One cooler's level and the policy it is set to follow.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Level {
    level: i32,
    policy: u32,
}

/// What `SetCoolerLevels` takes: the first entry is the cooler named in the
/// call, the rest unused.
#[repr(C)]
struct CoolerLevels {
    version: u32,
    levels: [Level; MAX_COOLERS],
}

/// The cooler block.
#[repr(C)]
struct CoolerSettings {
    version: u32,
    count: u32,
    coolers: [Cooler; MAX_COOLERS],
}

/// One clock domain: whether it is there (bit 0), and its frequency in kHz.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ClockDomain {
    present: u32,
    khz: u32,
}

/// The clock block. The word after the version chooses the clock type; nought
/// asks for the current frequency, as the template leaves it.
#[repr(C)]
struct ClockFrequencies {
    version: u32,
    clock_type: u32,
    domains: [ClockDomain; MAX_PUBLIC_CLOCKS],
}

/// One utilisation of the performance states. `IsPresent` is a C# `bool`,
/// which a structure marshals as a four byte `BOOL`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Pstate {
    present: u32,
    percent: i32,
}

/// The performance states' block.
#[repr(C)]
struct PstatesInfo {
    version: u32,
    flags: u32,
    utilizations: [Pstate; MAX_UTILIZATIONS],
}

/// One utilisation of the older `GetUsages`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct UsageEntry {
    present: u32,
    percent: u32,
    reserved: [u32; 2],
}

/// The older utilisations' block.
#[repr(C)]
struct Usages {
    version: u32,
    reserved: u32,
    entries: [UsageEntry; MAX_UTILIZATIONS],
}

/// The memory block, in bytes. The version is followed by four bytes of
/// padding before the first 64-bit field, as the C# sequential layout has it.
#[repr(C)]
#[derive(Default)]
struct MemoryInfoEx {
    version: u32,
    dedicated: u64,
    available_dedicated: u64,
    system: u64,
    shared_system: u64,
    current_available_dedicated: u64,
    eviction_size: u64,
    eviction_count: u64,
    promotion_size: u64,
    promotion_count: u64,
}

/// One power domain: which, and its use in thousandths of a percent.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct PowerEntry {
    domain: u32,
    reserved: u32,
    usage: u32,
    reserved_after: u32,
}

/// The power topology's block.
#[repr(C)]
struct PowerTopology {
    version: u32,
    count: u32,
    entries: [PowerEntry; MAX_POWER_TOPOLOGIES],
}

/// The voltage rails' block, 0x4C bytes laid out by offset in the template:
/// the version at 0x00, the core's microvolts at 0x28 and their high word at
/// 0x2C, the rest unknown. Kept as words so that nothing is guessed about the
/// rest.
#[repr(C)]
struct VoltRails {
    words: [u32; 19],
}

/// The thermal sensors' block: a mask of the sensors asked, eight reserved
/// words, and the temperatures in 1/256 °C.
#[repr(C)]
struct ThermalSensors {
    version: u32,
    mask: u32,
    reserved: [i32; 8],
    temperatures: [i32; THERMAL_SENSOR_TEMPERATURES],
}

/// One cooler of `ClientFanCoolersGetStatus`: five words and eight reserved,
/// 52 bytes (`NvFanCoolersStatusItem`).
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct FanCoolerStatusItem {
    cooler_id: u32,
    current_rpm: u32,
    current_min_level: u32,
    current_max_level: u32,
    current_level: u32,
    reserved: [u32; 8],
}

/// The block `ClientFanCoolersGetStatus` fills (`NvFanCoolersStatus`):
/// version and count, four reserved 64-bit words - which put the items at
/// offset 40 and the whole on an eight byte boundary, as `Pack = 8` does in
/// the template - and 32 items.
#[repr(C)]
struct FanCoolersStatus {
    version: u32,
    count: u32,
    reserved: [u64; 4],
    items: [FanCoolerStatusItem; MAX_FAN_COOLERS_STATUS_ITEMS],
}

/// One cooler of `ClientFanCoolersGetControl`: its id, its level, its mode
/// and eight reserved words, 44 bytes (`NvFanCoolerControlItem`).
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct FanCoolerControlItem {
    cooler_id: u32,
    level: u32,
    control_mode: u32,
    reserved: [u32; 8],
}

/// The block `ClientFanCoolersGetControl` fills (`NvFanCoolerControl`): the
/// version, a reserved word, the count, eight reserved words and 32 items.
/// `ClientFanCoolersSetControl` takes the same block back.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct FanCoolerControl {
    version: u32,
    reserved: u32,
    count: u32,
    reserved_after: [u32; 8],
    items: [FanCoolerControlItem; MAX_FAN_CONTROLLER_ITEMS],
}

/// The value NVAPI expects in a structure's first field.
///
/// `MAKE_NVAPI_VERSION` in the source above: the structure's own size in the
/// low half, the version number in the high half. Both structures here are
/// version 2, which is what `NvidiaGpu.cs` asks for.
#[expect(
    clippy::cast_possible_truncation,
    reason = "every NVAPI structure is far below 64 KiB, which the check inside asserts for each structure a version is made for - a larger one would collide with the version in the high half"
)]
const fn version_of<T>(version: u32) -> u32 {
    // A structure that ever grew past 64 KiB would silently collide with the
    // version half. None of NVAPI's do, and this keeps it that way for every
    // structure a version is made for, when the crate is built.
    const {
        assert!(
            size_of::<T>() < 0x1_0000,
            "an NVAPI structure's size has to fit the low half of its version"
        );
    }
    (size_of::<T>() as u32) | (version << 16)
}

// The structures have the sizes of the template's layouts, which
// `Marshal.SizeOf` gives the driver as their version. A field out of place does
// not fail to build on its own: the driver rejects the structure at run time as
// an incompatible version, on a machine nobody sees. So the sizes are asserted
// here, and a wrong one does not build.
const _: () = assert!(size_of::<Sensor>() == 20, "NvSensor");
const _: () = assert!(
    size_of::<ThermalSettings>() == 8 + 3 * 20,
    "NvThermalSettings"
);
const _: () = assert!(size_of::<Cooler>() == 48, "NvCooler");
const _: () = assert!(
    size_of::<CoolerSettings>() == 8 + 20 * 48,
    "NvCoolerSettings"
);
// The version and twenty levels of a level and a policy: 164 bytes, so the
// version word asked for is 0x000100A4.
const _: () = assert!(size_of::<Level>() == 8, "NvLevel");
const _: () = assert!(size_of::<CoolerLevels>() == 4 + 20 * 8, "NvCoolerLevels");
const _: () = assert!(version_of::<CoolerLevels>(1) == 0x0001_00A4);
// The readings. Version and the clock type, then 32 domains of two words.
const _: () = assert!(
    size_of::<ClockFrequencies>() == 8 + 32 * 8,
    "NvGpuClockFrequencies"
);
// Version and flags, then 8 of a four byte BOOL and an int.
const _: () = assert!(
    size_of::<PstatesInfo>() == 8 + 8 * 8,
    "NvDynamicPStatesInfo"
);
// Version and a reserved word, then 8 entries of four words.
const _: () = assert!(size_of::<Usages>() == 8 + 8 * 16, "NvUsages");
// Version, padding to eight, nine 64-bit fields.
const _: () = assert!(size_of::<MemoryInfoEx>() == 8 + 9 * 8, "NvMemoryInfoEx");
// Version and count, then 4 entries of four words.
const _: () = assert!(size_of::<PowerTopology>() == 8 + 4 * 16, "NvPowerTopology");
// `[StructLayout(LayoutKind.Explicit, Size = 0x4C)]`.
const _: () = assert!(size_of::<VoltRails>() == 0x4C, "NvGpuClientVoltRailsStatus");
// Version and mask, 8 reserved, 32 temperatures.
const _: () = assert!(
    size_of::<ThermalSensors>() == 8 + 8 * 4 + 32 * 4,
    "NvThermalSensors"
);
// The newer coolers': `Pack = 8`, 32 items each, the reserved words where the
// template has them. The status block's four 64-bit words put its items at 40
// and its size on a multiple of eight; the control block has no 64-bit field,
// so its items start at 44 and it is not padded.
const _: () = assert!(size_of::<FanCoolerStatusItem>() == 5 * 4 + 8 * 4);
const _: () = assert!(size_of::<FanCoolersStatus>() == 8 + 4 * 8 + 32 * 52);
const _: () = assert!(std::mem::offset_of!(FanCoolersStatus, reserved) == 8);
const _: () = assert!(std::mem::offset_of!(FanCoolersStatus, items) == 40);
const _: () = assert!(align_of::<FanCoolersStatus>() == 8);
const _: () = assert!(version_of::<FanCoolersStatus>(1) == 0x0001_06A8);
const _: () = assert!(size_of::<FanCoolerControlItem>() == 3 * 4 + 8 * 4);
const _: () = assert!(size_of::<FanCoolerControl>() == 12 + 8 * 4 + 32 * 44);
const _: () = assert!(std::mem::offset_of!(FanCoolerControl, count) == 8);
const _: () = assert!(std::mem::offset_of!(FanCoolerControl, items) == 44);
const _: () = assert!(version_of::<FanCoolerControl>(1) == 0x0001_05AC);
const _: () = assert!(MAX_FAN_COOLERS_STATUS_ITEMS == 32 && MAX_FAN_CONTROLLER_ITEMS == 32);

type Handle = *mut c_void;
type FnQuery = unsafe extern "C" fn(u32) -> *mut c_void;
type FnInitialize = unsafe extern "C" fn() -> i32;
type FnEnumerate = unsafe extern "C" fn(*mut Handle, *mut i32) -> i32;
type FnFullName = unsafe extern "C" fn(Handle, *mut u8) -> i32;
type FnThermal = unsafe extern "C" fn(Handle, i32, *mut ThermalSettings) -> i32;
type FnCoolers = unsafe extern "C" fn(Handle, i32, *mut CoolerSettings) -> i32;
type FnSetLevels = unsafe extern "C" fn(Handle, i32, *mut CoolerLevels) -> i32;
type FnTach = unsafe extern "C" fn(Handle, *mut i32) -> i32;
type FnVersionString = unsafe extern "C" fn(*mut u8) -> i32;
/// Every reading below: a handle and one structure to fill.
type FnFill<T> = unsafe extern "C" fn(Handle, *mut T) -> i32;
type FnPciIdentifiers = unsafe extern "C" fn(Handle, *mut u32, *mut u32, *mut u32, *mut u32) -> i32;
type FnBusId = unsafe extern "C" fn(Handle, *mut u32) -> i32;

/// One NVAPI function: its id, its name, and in its type the signature it is
/// called through.
///
/// `nvapi_QueryInterface` hands back a bare address for an id; which type
/// that address is called through is the caller's claim, and NVAPI does not
/// check it. The claim is made once here, where the id is declared - the
/// `ID_` constants above -, and [`entry`] hands the function back as exactly
/// that type: an id asked for under another function's signature, or a
/// structure handed to a function that fills another ([`FnFill`]), does not
/// build. The fields are private, so nothing outside this module makes one.
#[derive(Clone, Copy)]
struct Function<F> {
    /// The id `nvapi_QueryInterface` is asked with.
    id: u32,
    /// Its name, as a missing entry point is named.
    name: &'static str,
    /// The signature, in the type alone.
    signature: PhantomData<F>,
}

impl<F> Function<F> {
    /// The function with this id and name, called as `F`.
    const fn new(id: u32, name: &'static str) -> Self {
        Self {
            id,
            name,
            signature: PhantomData,
        }
    }
}

/// The one gate of the process every call into `nvapi64.dll` passes
/// (`super::gate`). [`within`] holds it across a whole probe, whose every
/// call passes it once more; the gate lets its holder through.
static GATE: Gate = Gate::new();

/// Runs `work` as the only caller of NVAPI in this process, waiting at most
/// `patience` for a call another thread has inside the driver.
///
/// Everything `work` asks of NVAPI passes the gate it holds without waiting
/// again, so a whole report is read as one - and a thread that waits here
/// is never stuck for longer than `patience` behind another's call that
/// does not come back. Where that call is this thread's own, nothing helps:
/// the thread is inside the driver.
///
/// # Errors
///
/// [`HwError::Busy`] saying the driver is busy, when the gate was not
/// free within `patience`.
pub fn within<T>(patience: Duration, work: impl FnOnce() -> T) -> Result<T, HwError> {
    GATE.within(patience, work).ok_or_else(|| {
        HwError::Busy(format!(
            "the NVIDIA driver is busy: another call into it did not come back within {} ms",
            patience.as_millis()
        ))
    })
}

/// `nvapi64.dll`, loaded and initialised once for the life of the process, and
/// never freed.
///
/// **Never freed, on purpose.** Once `NvAPI_Initialize` has run, the library may
/// hold threads and callbacks of its own, and the call that would let go of them,
/// `NvAPI_Unload`, is reached by an interface id that no source this project ports
/// from gives: LibreHardwareMonitor's `NvApi.cs` does not call it either.
/// `FreeLibrary` without it pulls the code out from under whatever the library
/// left running. LibreHardwareMonitor never frees it: it binds the library with
/// `DllImport` (`NvApi.cs:227-232`), which the .NET runtime keeps loaded until the
/// process ends.
///
/// **Once, not per caller.** It used to be loaded, initialised and freed again
/// by every [`probe`] - at every start and every hardware report - and loaded
/// once more by the backend. The comment beside it said it was not loaded and
/// unloaded repeatedly; it was. Now the first caller loads and initialises,
/// and every later one, the backend and the report included, finds it done.
#[derive(Clone, Copy)]
struct Initialised {
    /// `nvapi_QueryInterface`, through which everything else is found.
    query: FnQuery,
    /// What `NvAPI_Initialize` answered.
    status: i32,
}

/// Loads and initialises the library the first time, and says what that came
/// to every time. `Ok(None)` where there is no library to load.
fn initialised() -> Result<Option<Initialised>, HwError> {
    static ONCE: std::sync::OnceLock<Result<Option<Initialised>, String>> =
        std::sync::OnceLock::new();
    // Inside the gate before the `OnceLock`, not only around the calls
    // within it: a thread holding the gate ([`within`]) that waited here for
    // another thread's first load, while that thread waited for the gate to
    // call `NvAPI_Initialize`, would wait for ever. Taken first, whoever
    // loads holds the gate, and nobody holding it waits on the load.
    GATE.pass(|| {
        ONCE.get_or_init(load_and_initialise)
            .clone()
            .map_err(HwError::Access)
    })
}

/// The one load and the one `NvAPI_Initialize` of this process.
fn load_and_initialise() -> Result<Option<Initialised>, String> {
    // SAFETY: the name is a null terminated literal. Loading only from
    // System32 keeps a DLL planted next to HardwareCockpit's binary out of the
    // picture
    // (threat T7 in the security model).
    let Ok(module) =
        (unsafe { LoadLibraryExW(w!("nvapi64.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) })
    else {
        return Ok(None);
    };
    // The module stays loaded from here to the end of the process - see
    // [`Initialised`] - so nothing below has to keep it alive.

    // SAFETY: `module` is loaded, and the name is a null terminated literal.
    let Some(address) =
        (unsafe { GetProcAddress(module, PCSTR(c"nvapi_QueryInterface".as_ptr().cast())) })
    else {
        return Err("nvapi64.dll has no nvapi_QueryInterface".to_owned());
    };
    // SAFETY: the library exports this symbol with the signature the source
    // named in the header declares for it; the transmute only changes the
    // pointer's type.
    let query: FnQuery = unsafe { std::mem::transmute(address) };

    let initialize: FnInitialize =
        entry(query, ID_INITIALIZE).map_err(|error| error.to_string())?;
    // SAFETY: takes no arguments and returns a status.
    let status = GATE.pass(|| unsafe { initialize() });
    Ok(Some(Initialised { query, status }))
}

/// What one card answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    /// The name the driver gives it.
    pub name: String,
    /// One line per thermal sensor: target, current, and the range.
    pub sensors: Vec<String>,
    /// One line per cooler, including the range a level may be set in.
    pub coolers: Vec<String>,
    /// The tachometer reading, or why there is none.
    pub tachometer: String,
    /// One line per cooler `ClientFanCoolersGetStatus` reports, or the one
    /// line saying why it reports none.
    pub fan_coolers: Vec<String>,
    /// One line per cooler `ClientFanCoolersGetControl` reports, or why it
    /// reports none.
    pub fan_controls: Vec<String>,
}

/// What a probe of this machine found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Probe {
    /// Version string of the interface itself.
    pub interface: String,
    /// The cards, in the order NVAPI enumerated them.
    pub cards: Vec<Card>,
}

/// One thermal sensor of a card, as NVAPI reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Thermal {
    /// Which part of the card it sits in, as NVAPI numbers them.
    pub target: i32,
    /// Which controller reads it.
    pub controller: i32,
    /// Degrees Celsius.
    pub celsius: i32,
    /// The lowest this sensor covers.
    pub lowest: i32,
    /// The highest it covers.
    pub highest: i32,
}

/// One cooler of a card.
///
/// The bounds are the reason ADR-0041 chose NVAPI over the alternatives:
/// they are what F-031 needs, and no other interface reports them. The
/// validation card will not go below thirty percent, and a curve that asks
/// for less is raised by the card without saying so.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fan {
    /// What it is set to now, in percent.
    pub level_percent: i32,
    /// The lowest a level may be set to now.
    pub lowest: i32,
    /// The highest it may be set to now.
    pub highest: i32,
    /// The lowest the card was delivered with.
    pub default_lowest: i32,
    /// The highest it was delivered with.
    pub default_highest: i32,
    /// Which policy it follows; sixteen is the card's own automatic.
    pub policy: i32,
    /// How it is controlled.
    pub control: i32,
    /// Whether the card says it is turning.
    pub active: bool,
}

/// One cooler as `ClientFanCoolersGetStatus` reports it - the newer
/// interface, which a card may answer where it refuses `GetCoolerSettings`
/// and its tachometer measures nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FanCooler {
    /// The card's own number for the cooler. What a reading is matched by,
    /// not its position in the answer.
    pub id: u32,
    /// Its speed now, in revolutions per minute.
    pub rpm: u32,
    /// Its level now, in percent.
    pub level: u32,
    /// The lowest level it may be at now.
    pub lowest: u32,
    /// The highest.
    pub highest: u32,
}

/// One cooler as `ClientFanCoolersGetControl` reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FanControl {
    /// The card's own number for the cooler, as [`FanCooler::id`].
    pub id: u32,
    /// The level asked of it, in percent.
    pub level: u32,
    /// Its control mode: [`FAN_CONTROL_AUTO`], [`FAN_CONTROL_MANUAL`], or a
    /// number the template does not name.
    pub mode: u32,
}

/// The whole control table of a card, as `ClientFanCoolersGetControl` filled
/// it and as `ClientFanCoolersSetControl` takes it back (ADR-0188).
///
/// **Raw, and changed in one place only.** The block is kept as the driver
/// filled it - its reserved words, those of every entry, and the entries
/// past the count included - so that writing it back puts back what was
/// read, byte for byte, but for the one entry [`ControlTable::with`] changes,
/// and in that entry its mode and its level alone. Nothing here decides which
/// entry that is, or checks what the card made of it: that is the writer's
/// (`crates/hwcockpitd/src/nvidia/table.rs`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ControlTable {
    raw: FanCoolerControl,
}

impl std::fmt::Debug for ControlTable {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ControlTable")
            .field("entries", &self.entries())
            .finish_non_exhaustive()
    }
}

impl ControlTable {
    /// A table of these entries, the rest of the block nought, its count
    /// that of the entries up to the block's 32.
    ///
    /// Two uses, neither a table a card answered: with no entries, the block
    /// `ClientFanCoolersGetControl` is handed to fill; with entries, what a
    /// made-up card answers in a test - also in `hwcockpitd`'s tests
    /// (`crates/hwcockpitd/src/testing.rs`), which is why it is public. A
    /// table to write back is the one a card answered, changed by
    /// [`Self::with`].
    ///
    /// Every level is bounded to a percentage, as [`Self::with`] bounds the
    /// one it sets: no level outside it can be built this way either.
    #[must_use]
    pub fn of(entries: &[FanControl]) -> Self {
        let mut raw = FanCoolerControl {
            version: version_of::<FanCoolerControl>(1),
            reserved: 0,
            count: 0,
            reserved_after: [0; 8],
            items: [FanCoolerControlItem::default(); MAX_FAN_CONTROLLER_ITEMS],
        };
        for (item, entry) in raw.items.iter_mut().zip(entries) {
            item.cooler_id = entry.id;
            // A percentage, bounded as in `with`, whatever the caller passed.
            item.level = entry.level.min(100);
            item.control_mode = entry.mode;
        }
        raw.count = u32::try_from(entries.len().min(MAX_FAN_CONTROLLER_ITEMS)).unwrap_or(0);
        Self { raw }
    }

    /// The entries the table names: the first `count`, never more than the
    /// block holds.
    #[must_use]
    pub fn entries(&self) -> Vec<FanControl> {
        decode_control(&self.raw)
    }

    /// The entry of the cooler with this id, where the table names one.
    #[must_use]
    pub fn entry(&self, id: u32) -> Option<FanControl> {
        self.entries().into_iter().find(|entry| entry.id == id)
    }

    /// The same table with the entry of the cooler `id` set to `mode` and
    /// `level`, and nothing else changed - as the template changes the entry
    /// it drives (`NvidiaGpu.cs`, lines 1573-1583). `None` where no entry
    /// within the count has that id.
    #[must_use]
    pub fn with(&self, id: u32, mode: u32, level: u32) -> Option<Self> {
        let count = (self.raw.count as usize).min(MAX_FAN_CONTROLLER_ITEMS);
        let mut changed = *self;
        let item = changed
            .raw
            .items
            .iter_mut()
            .take(count)
            .find(|item| item.cooler_id == id)?;
        item.control_mode = mode;
        // A percentage, bounded here as the HID protocols bound theirs, so that
        // no level outside it can be built whatever the caller passed.
        item.level = level.min(100);
        Some(changed)
    }
}

/// What a card answered beyond temperature and coolers, each question for
/// itself.
///
/// Read so far by `probe-nvapi` only: which of these a card answers - the
/// validation card is a GeForce GT 1030 - is to be measured before anything
/// is built on them (2026-10-17). Every field is the answer or what NVAPI
/// said instead, so that one refusal hides none of the others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Readings {
    /// The clock version that answered, and its domains as (public clock id,
    /// kHz): 0 graphics, 4 memory, 7 processor, 8 video.
    pub clocks: Result<(u32, Vec<(usize, u32)>), String>,
    /// The utilisations of the performance states as (domain, percent): 0
    /// the core, 1 the frame buffer, 2 the video engine, 3 the bus.
    pub pstates: Result<Vec<(usize, i32)>, String>,
    /// The same from the older call, which the template falls back to.
    pub usages: Result<Vec<(usize, u32)>, String>,
    /// The memory, in bytes.
    pub memory: Result<Memory, String>,
    /// The power domains as (domain, thousandths of a percent of the
    /// card's limit): 0 the chip, 1 the board.
    pub power: Result<Vec<(u32, u32)>, String>,
    /// The core's voltage in microvolts.
    pub core_microvolts: Result<u64, String>,
    /// The mask of thermal sensors the card accepts, and what they read in
    /// 1/256 °C.
    pub thermal_sensors: Result<(u32, Vec<i32>), String>,
}

/// A card's memory as `GetMemoryInfoEx` reports it, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Memory {
    /// The card's own memory.
    pub dedicated: u64,
    /// Of it, what applications may have.
    pub available_dedicated: u64,
    /// Of that, what is free now.
    pub current_available_dedicated: u64,
    /// System memory set aside for the card.
    pub system: u64,
    /// System memory the card may share.
    pub shared_system: u64,
}

/// One card, with the handle NVAPI answers about it through.
struct Gpu {
    handle: Handle,
    /// The name the driver gives it.
    name: String,
}

/// NVAPI, held open, with the cards it enumerated.
///
/// Opened once and kept. The library behind it is loaded and initialised
/// once for the process and never freed (`Initialised`), so a [`probe`]
/// beside it and the backend share the one load.
///
/// Shared between threads: the handles sit behind a lock of their own, so
/// [`Nvidia::enumerate_again`] replaces them through `&self` while another
/// thread reads through them, and every call into the driver passes the
/// process's gate (the module's head).
pub struct Nvidia {
    query: FnQuery,
    interface: String,
    cards: RwLock<Vec<Gpu>>,
}

// SAFETY: the entry point and the card handles are plain values the library
// hands out for the life of the process (`Initialised`: it is never freed);
// moving them to another thread moves numbers, and nothing about them is
// tied to the thread that enumerated them.
unsafe impl Send for Nvidia {}

// SAFETY: two threads may hold `&Nvidia` at once. What they share is read
// only - the entry point and the interface string - or behind a lock - the
// handles, in `cards`, copied out under it and replaced under it. And every
// call into `nvapi64.dll` through them passes `GATE`, the one gate of the
// process, so no two threads are inside the library at the same time,
// whether NVAPI would tolerate it or not (ADR-0175).
unsafe impl Sync for Nvidia {}

impl std::fmt::Debug for Nvidia {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Nvidia")
            .field("interface", &self.interface)
            .field("cards", &self.card_count())
            .finish_non_exhaustive()
    }
}

impl Nvidia {
    /// Opens NVAPI and enumerates the cards.
    ///
    /// `Ok(None)` where there is nothing to read: no driver, no NVIDIA card,
    /// an interface that will not initialise. That is a normal outcome on
    /// most machines and never an error (AGENTS.md, rule 8).
    ///
    /// # Errors
    ///
    /// [`HwError::Access`] when `nvapi64.dll` loads but does not export
    /// `nvapi_QueryInterface` or does not offer `NvAPI_Initialize` through it,
    /// which is found once and said again to every later caller;
    /// [`HwError::Denied`] with NVAPI's status when `NvAPI_Initialize` or
    /// `NvAPI_EnumPhysicalGPUs` refuses; [`HwError::Unsupported`] when the
    /// driver does not offer `NvAPI_EnumPhysicalGPUs`.
    pub fn open() -> Result<Option<Self>, HwError> {
        let Some(Initialised { query, status }) = initialised()? else {
            return Ok(None);
        };
        if status != STATUS_OK {
            return Err(HwError::Denied(format!(
                "NvAPI_Initialize refused with status {status}"
            )));
        }

        let interface = version_string(query);
        let cards = physical_gpus(query)?
            .into_iter()
            .map(|handle| Gpu {
                handle,
                name: read_name(query, handle),
            })
            .collect();

        Ok(Some(Self {
            query,
            interface,
            cards: RwLock::new(cards),
        }))
    }

    /// Version string of the interface itself.
    #[must_use]
    pub fn interface(&self) -> &str {
        &self.interface
    }

    /// How many cards NVAPI enumerated.
    #[must_use]
    pub fn card_count(&self) -> usize {
        self.read_cards().len()
    }

    /// The name the driver gives one card; `None` for a card it did not
    /// enumerate.
    #[must_use]
    pub fn card_name(&self, card: usize) -> Option<String> {
        self.read_cards().get(card).map(|gpu| gpu.name.clone())
    }

    /// The cards' names, in the order NVAPI enumerated them.
    #[must_use]
    pub fn names(&self) -> Vec<String> {
        self.read_cards()
            .iter()
            .map(|gpu| gpu.name.clone())
            .collect()
    }

    /// The thermal sensors of one card.
    ///
    /// An error is what the card or the driver said, not a failure of this
    /// machine: a card that answers nothing has no sensors, which is a
    /// different thing from a card that reads nought degrees.
    ///
    /// # Errors
    ///
    /// [`HwError::NotFound`] for a card NVAPI did not enumerate;
    /// [`HwError::Unsupported`] when the driver does not offer
    /// `NvAPI_GPU_GetThermalSettings`; [`HwError::Denied`] with NVAPI's status
    /// when the card refuses it.
    pub fn thermals(&self, card: usize) -> Result<Vec<Thermal>, HwError> {
        thermals_of(self.query, self.handle(card)?)
    }

    /// The coolers of one card.
    ///
    /// # Errors
    ///
    /// [`HwError::NotFound`] for a card NVAPI did not enumerate;
    /// [`HwError::Unsupported`] when the driver does not offer
    /// `NvAPI_GPU_GetCoolerSettings`; [`HwError::Refused`] with NVAPI's status
    /// when the card refuses it.
    pub fn fans(&self, card: usize) -> Result<Vec<Fan>, HwError> {
        fans_of(self.query, self.handle(card)?)
    }

    /// Sets one cooler to a level, in percent, with the policy "manual" -
    /// as LibreHardwareMonitor sets it (`NvidiaGpu.cs`, lines 1561-1569).
    ///
    /// Called by the measurement of ADR-0175, and through [`Coolers`] by the
    /// writer, for a card that does not answer the newer interface: the card
    /// keeps the level until it is handed back ([`Self::hand_back`]) or the
    /// driver restarts.
    ///
    /// # Errors
    ///
    /// [`HwError::NotFound`] for a card NVAPI did not enumerate or a cooler
    /// past the twenty a card may have; [`HwError::Unsupported`] when the
    /// driver does not offer `NvAPI_GPU_SetCoolerLevels`; [`HwError::Refused`]
    /// with NVAPI's status when the card refuses the level.
    pub fn set_level(&self, card: usize, cooler: usize, percent: i32) -> Result<(), HwError> {
        set_levels(
            self.query,
            self.handle(card)?,
            cooler,
            Level {
                // Bounded here, not only by the caller.
                level: percent.clamp(0, 100),
                policy: POLICY_MANUAL,
            },
        )
    }

    /// Hands one cooler back to a policy, the level nought - as
    /// LibreHardwareMonitor hands back with [`POLICY_AUTO`] (`NvidiaGpu.cs`,
    /// lines 1588-1594), or with the policy the card reported before.
    ///
    /// # Errors
    ///
    /// As [`Nvidia::set_level`].
    pub fn hand_back(&self, card: usize, cooler: usize, policy: u32) -> Result<(), HwError> {
        set_levels(
            self.query,
            self.handle(card)?,
            cooler,
            Level { level: 0, policy },
        )
    }

    /// The measured speed of one card's fan, where the hardware measures one.
    ///
    /// `Ok(None)` on a card without a tachometer - the case ADR-0041 decided
    /// around, and the usual answer on the validation card. Not an error:
    /// having no tachometer is a property of the hardware, not a fault.
    ///
    /// # Errors
    ///
    /// [`HwError::NotFound`] for a card NVAPI did not enumerate. A card that
    /// does not answer the reading is `Ok(None)`, whatever its reason.
    pub fn tachometer(&self, card: usize) -> Result<Option<i32>, HwError> {
        Ok(tach_of(self.query, self.handle(card)?).ok())
    }

    /// The coolers as `ClientFanCoolersGetStatus` reports them: per cooler
    /// its id, speed and level. Reads only.
    ///
    /// # Errors
    ///
    /// [`HwError::NotFound`] for a card NVAPI did not enumerate;
    /// [`HwError::Refused`] with NVAPI's status where the card refuses -
    /// -104, `NotSupported`, on a card without the interface;
    /// [`HwError::Unsupported`] where the driver does not offer the call.
    pub fn fan_coolers(&self, card: usize) -> Result<Vec<FanCooler>, HwError> {
        fan_coolers_of(self.query, self.handle(card)?)
    }

    /// The coolers as `ClientFanCoolersGetControl` reports them: per cooler
    /// its id, level and control mode. Reads only.
    ///
    /// # Errors
    ///
    /// As [`Nvidia::fan_coolers`].
    pub fn fan_controls(&self, card: usize) -> Result<Vec<FanControl>, HwError> {
        Ok(fan_control_table_of(self.query, self.handle(card)?)?.entries())
    }

    /// The whole control table, raw, as `ClientFanCoolersGetControl` filled
    /// it - what [`Nvidia::set_fan_controls`] writes back (ADR-0188).
    ///
    /// # Errors
    ///
    /// As [`Nvidia::fan_coolers`].
    pub fn fan_control_table(&self, card: usize) -> Result<ControlTable, HwError> {
        fan_control_table_of(self.query, self.handle(card)?)
    }

    /// Writes a whole control table through `ClientFanCoolersSetControl`, as
    /// the template does (`NvidiaGpu.cs`, line 1585): every cooler of the card
    /// in one call (ADR-0188).
    ///
    /// Called by the writer of a card's coolers alone, with the table it has
    /// just read and changed in the one entry it drives
    /// (`crates/hwcockpitd/src/nvidia/table.rs`); the card keeps what it was
    /// given until it is handed back or the driver restarts.
    ///
    /// # Errors
    ///
    /// [`HwError::NotFound`] for a card NVAPI did not enumerate;
    /// [`HwError::Refused`] with NVAPI's status where the card refuses;
    /// [`HwError::Unsupported`] where the driver does not offer the call.
    pub fn set_fan_controls(&self, card: usize, table: &ControlTable) -> Result<(), HwError> {
        set_fan_controls_of(self.query, self.handle(card)?, table)
    }

    /// Everything else a card may answer: clocks, utilisation, memory,
    /// power, voltage, the further thermal sensors (see [`Readings`]).
    ///
    /// # Errors
    ///
    /// [`HwError::NotFound`] for a card NVAPI did not enumerate. A reading the
    /// card refuses fails in its own field of [`Readings`], not here.
    pub fn readings(&self, card: usize) -> Result<Readings, HwError> {
        let handle = self.handle(card)?;
        Ok(Readings {
            clocks: clocks_of(self.query, handle),
            pstates: pstates_of(self.query, handle),
            usages: usages_of(self.query, handle),
            memory: memory_of(self.query, handle),
            power: power_of(self.query, handle),
            core_microvolts: volts_of(self.query, handle),
            thermal_sensors: thermal_mask_of(self.query, handle).and_then(|mask| {
                thermal_sensors_with(self.query, handle, mask).map(|read| (mask, read))
            }),
        })
    }

    /// The clocks: the version that answered, and (public clock id, kHz).
    ///
    /// # Errors
    ///
    /// [`HwError::NotFound`] for a card NVAPI did not enumerate;
    /// [`HwError::Access`] when none of the versions 1 to 3 answers with a
    /// clock domain present, with what each of them answered.
    pub fn clocks(&self, card: usize) -> Result<(u32, Vec<(usize, u32)>), HwError> {
        clocks_of(self.query, self.handle(card)?).map_err(HwError::Access)
    }

    /// The card's memory, in bytes.
    ///
    /// # Errors
    ///
    /// [`HwError::NotFound`] for a card NVAPI did not enumerate;
    /// [`HwError::Access`] when the driver does not offer
    /// `NvAPI_GPU_GetMemoryInfoEx` or the card refuses it, with its status.
    pub fn memory(&self, card: usize) -> Result<Memory, HwError> {
        memory_of(self.query, self.handle(card)?).map_err(HwError::Access)
    }

    /// The core's voltage, in microvolts.
    ///
    /// # Errors
    ///
    /// [`HwError::NotFound`] for a card NVAPI did not enumerate;
    /// [`HwError::Access`] when the driver does not offer
    /// `NvAPI_GPU_ClientVoltRailsGetStatus` or the card refuses it, with its
    /// status.
    pub fn core_microvolts(&self, card: usize) -> Result<u64, HwError> {
        volts_of(self.query, self.handle(card)?).map_err(HwError::Access)
    }

    /// The mask of further thermal sensors the card accepts - found once,
    /// at up to thirty-two calls; then read with [`Nvidia::thermal_sensors`].
    ///
    /// # Errors
    ///
    /// [`HwError::NotFound`] for a card NVAPI did not enumerate;
    /// [`HwError::Access`] when the card refuses even the first sensor, or the
    /// driver does not offer `NvAPI_GPU_GetThermalSensors`.
    pub fn thermal_mask(&self, card: usize) -> Result<u32, HwError> {
        thermal_mask_of(self.query, self.handle(card)?).map_err(HwError::Access)
    }

    /// The further thermal sensors under a mask, in 1/256 °C each.
    ///
    /// # Errors
    ///
    /// [`HwError::NotFound`] for a card NVAPI did not enumerate;
    /// [`HwError::Access`] when the driver does not offer
    /// `NvAPI_GPU_GetThermalSensors` or the card refuses the mask, with its
    /// status.
    pub fn thermal_sensors(&self, card: usize, mask: u32) -> Result<Vec<i32>, HwError> {
        thermal_sensors_with(self.query, self.handle(card)?, mask).map_err(HwError::Access)
    }

    /// The card's PCI device identifier and subsystem, from one question: the
    /// subsystem to find it among Windows' adapters (ADR-0161), the two
    /// together to say which model it is (ADR-0175).
    ///
    /// # Errors
    ///
    /// [`HwError::NotFound`] for a card NVAPI did not enumerate;
    /// [`HwError::Access`] when the driver does not offer
    /// `NvAPI_GPU_GetPCIIdentifiers` or the card refuses it, with its status.
    pub fn identifiers(&self, card: usize) -> Result<(u32, u32), HwError> {
        identifiers_of(self.query, self.handle(card)?).map_err(HwError::Access)
    }

    /// The PCI bus the card sits on: what tells two cards of one model apart,
    /// matched with the bus number Windows gives each adapter (ADR-0228).
    ///
    /// # Errors
    ///
    /// [`HwError::NotFound`] for a card NVAPI did not enumerate;
    /// [`HwError::Access`] when the driver does not offer
    /// `NvAPI_GPU_GetBusId` or the card refuses it, with its status.
    pub fn bus(&self, card: usize) -> Result<u32, HwError> {
        bus_of(self.query, self.handle(card)?).map_err(HwError::Access)
    }

    /// Asks NVAPI for the cards again, after their handles stopped answering.
    ///
    /// A driver reset - a TDR, a driver updated in the running session -
    /// leaves the handles `NvAPI_EnumPhysicalGPUs` gave out invalid, and
    /// every call through them is refused from then on: `InvalidHandle` (-8)
    /// or `HandleInvalidated` (-10) in LibreHardwareMonitor's `NvStatus`
    /// (`NvApi.cs:336`, `:338`). LibreHardwareMonitor enumerates once, when
    /// it starts (`NvidiaGroup.cs:270-275`), and does not come back from it.
    ///
    /// Only the same cards in the same order are taken. What the backend
    /// offers is fixed for the life of the process, and a card in another
    /// place would put its readings under another card's identifiers. Returns
    /// whether the handles were taken.
    ///
    /// # Errors
    ///
    /// [`HwError::Denied`] with NVAPI's status when it refuses to enumerate
    /// at all; [`HwError::Unsupported`] when the driver does not offer
    /// `NvAPI_EnumPhysicalGPUs`.
    pub fn enumerate_again(&self) -> Result<bool, HwError> {
        // Inside the gate for the whole of it, so that no other thread's
        // call lands between the enumeration and the handles it gave out
        // being taken. The lock on the handles is taken inside the gate and
        // never the other way round: a reader copies its handle out and lets
        // go of the lock before it waits for the gate.
        GATE.pass(|| {
            let handles = physical_gpus(self.query)?;
            let names: Vec<String> = handles
                .iter()
                .map(|&handle| read_name(self.query, handle))
                .collect();
            let mut cards = self.cards.write().unwrap_or_else(PoisonError::into_inner);
            let same = names.len() == cards.len()
                && names
                    .iter()
                    .zip(cards.iter())
                    .all(|(name, gpu)| *name == gpu.name);
            if !same {
                return Ok(false);
            }
            for (gpu, handle) in cards.iter_mut().zip(handles) {
                gpu.handle = handle;
            }
            Ok(true)
        })
    }

    /// The cards, under their lock; a lock poisoned by a panic elsewhere is
    /// read as it is - its contents are handles and names, whole either way.
    fn read_cards(&self) -> std::sync::RwLockReadGuard<'_, Vec<Gpu>> {
        self.cards.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// One card's handle, copied out: the lock is let go before the call
    /// through it waits for the gate.
    fn handle(&self, card: usize) -> Result<Handle, HwError> {
        self.read_cards()
            .get(card)
            .map(|gpu| gpu.handle)
            .ok_or_else(|| HwError::NotFound(format!("no card {card}")))
    }
}

/// What a writer of a card's coolers asks of NVAPI, and nothing more
/// (ADR-0175).
///
/// A seam, so that the writer's tests drive a card that is not one: one that
/// answers as the test machine's GeForce GT 1030 was measured to answer, one
/// whose call does not come back, one another program writes to. [`Nvidia`]
/// is the one implementation outside tests. `Send` and `Sync`, because the
/// writer is a thread of its own and the card it writes is read by the
/// sampler as well.
pub trait Coolers: Send + Sync {
    /// How many cards there are.
    fn card_count(&self) -> usize;

    /// The name the driver gives one card; `None` for a card there is not.
    fn card_name(&self, card: usize) -> Option<String>;

    /// One card's PCI device identifier and subsystem - with the name, which
    /// model it is (ADR-0175).
    ///
    /// # Errors
    ///
    /// As [`Nvidia::identifiers`].
    fn identifiers(&self, card: usize) -> Result<(u32, u32), HwError>;

    /// The coolers of one card, as the card reports them now.
    ///
    /// # Errors
    ///
    /// As [`Nvidia::fans`].
    fn fans(&self, card: usize) -> Result<Vec<Fan>, HwError>;

    /// Sets one cooler to a level, in percent, with the policy "manual".
    ///
    /// # Errors
    ///
    /// As [`Nvidia::set_level`].
    fn set_level(&self, card: usize, cooler: usize, percent: i32) -> Result<(), HwError>;

    /// Hands one cooler back to a policy, the level nought - with
    /// [`POLICY_AUTO`], as ADR-0176 decided.
    ///
    /// # Errors
    ///
    /// As [`Nvidia::hand_back`].
    fn hand_back(&self, card: usize, cooler: usize, policy: u32) -> Result<(), HwError>;

    /// Asks for the cards again after a driver reset left their handles
    /// invalid; whether the same cards came back and were taken.
    ///
    /// # Errors
    ///
    /// As [`Nvidia::enumerate_again`].
    fn enumerate_again(&self) -> Result<bool, HwError>;

    /// The coolers as the newer interface reports them, speed, level and
    /// the range a level may be in now, where the card answers it.
    ///
    /// # Errors
    ///
    /// As [`Nvidia::fan_coolers`].
    fn fan_coolers(&self, card: usize) -> Result<Vec<FanCooler>, HwError>;

    /// The newer interface's whole control table, raw (ADR-0188).
    ///
    /// # Errors
    ///
    /// As [`Nvidia::fan_control_table`].
    fn fan_control_table(&self, card: usize) -> Result<ControlTable, HwError>;

    /// Writes a whole control table back through the newer interface
    /// (ADR-0188).
    ///
    /// # Errors
    ///
    /// As [`Nvidia::set_fan_controls`].
    fn set_fan_controls(&self, card: usize, table: &ControlTable) -> Result<(), HwError>;
}

impl Coolers for Nvidia {
    fn card_count(&self) -> usize {
        Self::card_count(self)
    }

    fn card_name(&self, card: usize) -> Option<String> {
        Self::card_name(self, card)
    }

    fn identifiers(&self, card: usize) -> Result<(u32, u32), HwError> {
        Self::identifiers(self, card)
    }

    fn fans(&self, card: usize) -> Result<Vec<Fan>, HwError> {
        Self::fans(self, card)
    }

    fn set_level(&self, card: usize, cooler: usize, percent: i32) -> Result<(), HwError> {
        Self::set_level(self, card, cooler, percent)
    }

    fn hand_back(&self, card: usize, cooler: usize, policy: u32) -> Result<(), HwError> {
        Self::hand_back(self, card, cooler, policy)
    }

    fn enumerate_again(&self) -> Result<bool, HwError> {
        Self::enumerate_again(self)
    }

    fn fan_coolers(&self, card: usize) -> Result<Vec<FanCooler>, HwError> {
        Self::fan_coolers(self, card)
    }

    fn fan_control_table(&self, card: usize) -> Result<ControlTable, HwError> {
        Self::fan_control_table(self, card)
    }

    fn set_fan_controls(&self, card: usize, table: &ControlTable) -> Result<(), HwError> {
        Self::set_fan_controls(self, card, table)
    }
}

/// What the service's backend reads of the cards, beside what their
/// coolers' writer asks ([`Coolers`], which this extends).
///
/// A seam, as [`Coolers`] is, so that the backend's tests read a card that is
/// not one. [`Nvidia`] is the one implementation outside tests; each method
/// is the one of the same name there.
pub trait Cards: Coolers {
    /// The cards' names, in the order NVAPI enumerated them.
    fn names(&self) -> Vec<String>;

    /// The thermal sensors of one card.
    ///
    /// # Errors
    ///
    /// As [`Nvidia::thermals`].
    fn thermals(&self, card: usize) -> Result<Vec<Thermal>, HwError>;

    /// The measured speed of one card's fan, where the hardware measures one.
    ///
    /// # Errors
    ///
    /// As [`Nvidia::tachometer`].
    fn tachometer(&self, card: usize) -> Result<Option<i32>, HwError>;

    /// The card's memory, in bytes.
    ///
    /// # Errors
    ///
    /// As [`Nvidia::memory`].
    fn memory(&self, card: usize) -> Result<Memory, HwError>;

    /// The clocks: the version that answered, and (public clock id, kHz).
    ///
    /// # Errors
    ///
    /// As [`Nvidia::clocks`].
    fn clocks(&self, card: usize) -> Result<(u32, Vec<(usize, u32)>), HwError>;

    /// The core's voltage, in microvolts.
    ///
    /// # Errors
    ///
    /// As [`Nvidia::core_microvolts`].
    fn core_microvolts(&self, card: usize) -> Result<u64, HwError>;

    /// The mask of further thermal sensors the card accepts.
    ///
    /// # Errors
    ///
    /// As [`Nvidia::thermal_mask`].
    fn thermal_mask(&self, card: usize) -> Result<u32, HwError>;

    /// The further thermal sensors under a mask, in 1/256 °C each.
    ///
    /// # Errors
    ///
    /// As [`Nvidia::thermal_sensors`].
    fn thermal_sensors(&self, card: usize, mask: u32) -> Result<Vec<i32>, HwError>;

    /// The PCI bus one card sits on (ADR-0228).
    ///
    /// # Errors
    ///
    /// As [`Nvidia::bus`].
    fn bus(&self, card: usize) -> Result<u32, HwError>;
}

impl Cards for Nvidia {
    fn names(&self) -> Vec<String> {
        Self::names(self)
    }

    fn thermals(&self, card: usize) -> Result<Vec<Thermal>, HwError> {
        Self::thermals(self, card)
    }

    fn tachometer(&self, card: usize) -> Result<Option<i32>, HwError> {
        Self::tachometer(self, card)
    }

    fn memory(&self, card: usize) -> Result<Memory, HwError> {
        Self::memory(self, card)
    }

    fn clocks(&self, card: usize) -> Result<(u32, Vec<(usize, u32)>), HwError> {
        Self::clocks(self, card)
    }

    fn core_microvolts(&self, card: usize) -> Result<u64, HwError> {
        Self::core_microvolts(self, card)
    }

    fn thermal_mask(&self, card: usize) -> Result<u32, HwError> {
        Self::thermal_mask(self, card)
    }

    fn thermal_sensors(&self, card: usize, mask: u32) -> Result<Vec<i32>, HwError> {
        Self::thermal_sensors(self, card, mask)
    }

    fn bus(&self, card: usize) -> Result<u32, HwError> {
        Self::bus(self, card)
    }
}

/// Reads what NVAPI says about the graphics cards of this machine.
///
/// The diagnostic form: one pass, in words, for the report and the log. It
/// reads through the same calls a backend does, so the two cannot come to
/// disagree about what a card said.
///
/// Run as one, inside the gate, waiting at most [`PATIENCE`] for it: it is
/// asked for from a request's thread, which must not hang behind a call of
/// the sampler's that does not come back.
///
/// # Errors
///
/// [`HwError::Access`] when the library does not initialise, or - saying
/// so - when the driver was busy for longer than [`PATIENCE`].
pub fn probe() -> Result<Option<Probe>, HwError> {
    within(PATIENCE, probe_inside)?
}

/// [`probe`], with the gate held.
fn probe_inside() -> Result<Option<Probe>, HwError> {
    let Some(nvidia) = Nvidia::open()? else {
        return Ok(None);
    };
    let cards = nvidia
        .names()
        .into_iter()
        .enumerate()
        .map(|(index, name)| Card {
            name,
            sensors: match nvidia.thermals(index) {
                Ok(found) => found.iter().enumerate().map(say_thermal).collect(),
                Err(problem) => vec![problem.to_string()],
            },
            coolers: match nvidia.fans(index) {
                Ok(found) => found.iter().enumerate().map(say_fan).collect(),
                Err(problem) => vec![problem.to_string()],
            },
            tachometer: match nvidia.tachometer(index) {
                Ok(Some(rpm)) => format!("{rpm} rpm"),
                Ok(None) => "none - this card measures no speed".to_owned(),
                Err(problem) => problem.to_string(),
            },
            fan_coolers: say_fan_coolers(&nvidia.fan_coolers(index)),
            fan_controls: say_fan_controls(&nvidia.fan_controls(index)),
        })
        .collect();
    Ok(Some(Probe {
        interface: nvidia.interface().to_owned(),
        cards,
    }))
}

/// Looks one function up by its id, and hands it back as the type its
/// [`Function`] declares.
///
/// A missing entry point is a driver too old for that call, not a broken
/// installation - so it is named rather than swallowed.
fn entry<F: Copy>(query: FnQuery, function: Function<F>) -> Result<F, HwError> {
    // `transmute_copy` reads `size_of::<F>()` bytes out of a pointer, and takes
    // no interest in whether there are that many. `F` is a function pointer at
    // every call site here, but nothing said so, and an `F` one byte wider
    // would read past the end of a local - quietly, and only sometimes.
    //
    // This says so, and says it at compile time: a call that got it wrong
    // would not build.
    const {
        assert!(
            size_of::<F>() == size_of::<*const ()>(),
            "entry() hands back a function pointer; F has to be pointer-sized"
        );
    }

    let Function { id, name, .. } = function;
    // SAFETY: `query` came from GetProcAddress on the loaded library and
    // takes exactly one id.
    let address = GATE.pass(|| unsafe { query(id) });
    if address.is_null() {
        return Err(HwError::Unsupported(format!(
            "nvapi64.dll does not offer {name} (id 0x{id:08X})"
        )));
    }
    // SAFETY: NVAPI hands back a function pointer for this id with the
    // signature the source declares, which is the `F` the id's `Function`
    // is declared with; the transmute only changes its type, and the size it
    // reads is the size of what is there - see the check above.
    Ok(unsafe { std::mem::transmute_copy(&address) })
}

fn version_string(query: FnQuery) -> String {
    let Ok(version): Result<FnVersionString, _> = entry(query, ID_INTERFACE_VERSION) else {
        return "unknown".to_owned();
    };
    let mut buffer = [0u8; SHORT_STRING];
    // SAFETY: the buffer is the length NVAPI's short string type has.
    let status = GATE.pass(|| unsafe { version(buffer.as_mut_ptr()) });
    if status == STATUS_OK {
        text_of(&buffer)
    } else {
        format!("status {status}")
    }
}

fn read_name(query: FnQuery, handle: Handle) -> String {
    let Ok(full_name): Result<FnFullName, _> = entry(query, ID_GET_FULL_NAME) else {
        return "unknown".to_owned();
    };
    let mut buffer = [0u8; SHORT_STRING];
    // SAFETY: the handle came from EnumPhysicalGPUs and the buffer is the
    // length NVAPI's short string type has.
    let status = GATE.pass(|| unsafe { full_name(handle, buffer.as_mut_ptr()) });
    if status == STATUS_OK {
        text_of(&buffer)
    } else {
        format!("name unavailable (status {status})")
    }
}

/// A bound NVAPI keeps signed in an unsigned field.
///
/// The validation card reports its lowest as 4294967256, which read raw is a
/// temperature no silicon has. It is minus forty.
#[expect(
    clippy::cast_possible_wrap,
    reason = "the field is unsigned and the value in it is not"
)]
const fn signed(raw: u32) -> i32 {
    raw as i32
}

/// The handles of the physical cards, in the order NVAPI enumerates them.
fn physical_gpus(query: FnQuery) -> Result<Vec<Handle>, HwError> {
    let enumerate: FnEnumerate = entry(query, ID_ENUM_PHYSICAL_GPUS)?;

    let mut handles: [Handle; MAX_PHYSICAL_GPUS] = [std::ptr::null_mut(); MAX_PHYSICAL_GPUS];
    let mut found: i32 = 0;
    // SAFETY: the array has the length NVAPI documents as its maximum, and
    // the count is a single out parameter.
    let status = GATE.pass(|| unsafe { enumerate(handles.as_mut_ptr(), &raw mut found) });
    if status != STATUS_OK {
        return Err(HwError::Denied(format!(
            "NvAPI_EnumPhysicalGPUs refused with status {status}"
        )));
    }

    let count = usize::try_from(found).unwrap_or(0).min(MAX_PHYSICAL_GPUS);
    Ok(handles.into_iter().take(count).collect())
}

fn thermals_of(query: FnQuery, handle: Handle) -> Result<Vec<Thermal>, HwError> {
    let thermal: FnThermal = entry(query, ID_GET_THERMAL_SETTINGS)?;
    let mut settings = ThermalSettings {
        version: version_of::<ThermalSettings>(2),
        count: 0,
        sensors: [Sensor::default(); MAX_THERMAL_SENSORS],
    };
    // SAFETY: the version field says how big this structure is, which is how
    // NVAPI decides what it may write into it.
    let status = GATE.pass(|| unsafe { thermal(handle, THERMAL_TARGET_ALL, &raw mut settings) });
    if status != STATUS_OK {
        return Err(HwError::Denied(format!(
            "thermal settings refused (status {status})"
        )));
    }

    let count = (settings.count as usize).min(MAX_THERMAL_SENSORS);
    Ok(settings
        .sensors
        .iter()
        .take(count)
        .map(|sensor| Thermal {
            target: sensor.target,
            controller: sensor.controller,
            celsius: signed(sensor.current_temp),
            lowest: signed(sensor.default_min_temp),
            highest: signed(sensor.default_max_temp),
        })
        .collect())
}

fn fans_of(query: FnQuery, handle: Handle) -> Result<Vec<Fan>, HwError> {
    let coolers: FnCoolers = entry(query, ID_GET_COOLER_SETTINGS)?;
    let mut settings = CoolerSettings {
        version: version_of::<CoolerSettings>(2),
        count: 0,
        coolers: [Cooler::default(); MAX_COOLERS],
    };
    // SAFETY: as above - the version field carries this structure's size.
    let status = GATE.pass(|| unsafe { coolers(handle, COOLER_TARGET_ALL, &raw mut settings) });
    if status != STATUS_OK {
        return Err(HwError::Refused {
            what: "cooler settings",
            status,
        });
    }

    let count = (settings.count as usize).min(MAX_COOLERS);
    Ok(settings
        .coolers
        .iter()
        .take(count)
        .map(|cooler| Fan {
            level_percent: cooler.current_level,
            lowest: cooler.current_min,
            highest: cooler.current_max,
            default_lowest: cooler.default_min,
            default_highest: cooler.default_max,
            policy: cooler.current_policy,
            control: cooler.control_type,
            active: cooler.active != 0,
        })
        .collect())
}

fn set_levels(query: FnQuery, handle: Handle, cooler: usize, level: Level) -> Result<(), HwError> {
    let set: FnSetLevels = entry(query, ID_SET_COOLER_LEVELS)?;
    let index = (cooler < MAX_COOLERS)
        .then(|| i32::try_from(cooler).ok())
        .flatten()
        .ok_or_else(|| HwError::NotFound(format!("no cooler {cooler}")))?;
    let mut levels = CoolerLevels {
        version: version_of::<CoolerLevels>(1),
        levels: [Level::default(); MAX_COOLERS],
    };
    levels.levels[0] = level;
    // SAFETY: the handle came from EnumPhysicalGPUs; the version field
    // carries this structure's size, which is how NVAPI decides how much of
    // it to read; the cooler index is checked against the structure's
    // twenty entries above.
    let status = GATE.pass(|| unsafe { set(handle, index, &raw mut levels) });
    if status == STATUS_OK {
        Ok(())
    } else {
        Err(HwError::Refused {
            what: "cooler levels",
            status,
        })
    }
}

fn tach_of(query: FnQuery, handle: Handle) -> Result<i32, HwError> {
    let tach: FnTach = entry(query, ID_GET_TACH_READING)?;
    let mut rpm: i32 = 0;
    // SAFETY: the handle came from EnumPhysicalGPUs; the reading is a single
    // out parameter.
    let status = GATE.pass(|| unsafe { tach(handle, &raw mut rpm) });
    if status == STATUS_OK {
        Ok(rpm)
    } else {
        // The expected answer on a card without one, and the case ADR-0041
        // decided around: no measured speed, so no measured proof.
        Err(HwError::Access(format!("no tachometer (status {status})")))
    }
}

/// Asks one of the newer coolers' calls: a handle and a structure whose
/// version field is already set, of the type the call's [`Function`] fills.
/// A refusal keeps NVAPI's status as a number ([`HwError::Refused`]); a
/// missing entry point is a driver too old for the call, said as such, and
/// never more than that - the card is then read as before.
fn ask_coolers<T>(
    query: FnQuery,
    handle: Handle,
    (function, what): (Function<FnFill<T>>, &'static str),
    value: &mut T,
) -> Result<(), HwError> {
    let call = entry(query, function)?;
    // SAFETY: the handle came from EnumPhysicalGPUs; the structure is the one
    // the function fills, as its `Function` declares, and its version field
    // carries its size, which is how NVAPI decides what it may read from it
    // and write into it; the sizes are those of the template's layouts,
    // asserted where the crate is built (the `const _` beside `version_of`).
    let status = GATE.pass(|| unsafe { call(handle, value) });
    if status == STATUS_OK {
        Ok(())
    } else {
        Err(HwError::Refused { what, status })
    }
}

fn fan_coolers_of(query: FnQuery, handle: Handle) -> Result<Vec<FanCooler>, HwError> {
    let mut status = FanCoolersStatus {
        version: version_of::<FanCoolersStatus>(1),
        count: 0,
        reserved: [0; 4],
        items: [FanCoolerStatusItem::default(); MAX_FAN_COOLERS_STATUS_ITEMS],
    };
    ask_coolers(
        query,
        handle,
        (ID_FAN_COOLERS_GET_STATUS, "fan coolers status"),
        &mut status,
    )?;
    Ok(decode_status(&status))
}

fn fan_control_table_of(query: FnQuery, handle: Handle) -> Result<ControlTable, HwError> {
    let mut table = ControlTable::of(&[]);
    ask_coolers(
        query,
        handle,
        (ID_FAN_COOLERS_GET_CONTROL, "fan coolers control"),
        &mut table.raw,
    )?;
    Ok(table)
}

/// Writes a whole control table, as read and changed in one entry. A copy
/// goes to the driver, its version field set as the template sets it before
/// it reads (`NvidiaGpu.cs`, lines 1422-1455) - whatever the driver left in
/// it - so that the size the driver reads is this structure's.
fn set_fan_controls_of(
    query: FnQuery,
    handle: Handle,
    table: &ControlTable,
) -> Result<(), HwError> {
    let mut sent = table.raw;
    sent.version = version_of::<FanCoolerControl>(1);
    ask_coolers(
        query,
        handle,
        (ID_FAN_COOLERS_SET_CONTROL, "fan coolers set control"),
        &mut sent,
    )
}

/// The coolers a status block names: the first `count`, never more than
/// the block holds.
fn decode_status(status: &FanCoolersStatus) -> Vec<FanCooler> {
    let count = (status.count as usize).min(MAX_FAN_COOLERS_STATUS_ITEMS);
    status
        .items
        .iter()
        .take(count)
        .map(|item| FanCooler {
            id: item.cooler_id,
            rpm: item.current_rpm,
            level: item.current_level,
            lowest: item.current_min_level,
            highest: item.current_max_level,
        })
        .collect()
}

/// The coolers a control block names, as [`decode_status`].
fn decode_control(control: &FanCoolerControl) -> Vec<FanControl> {
    let count = (control.count as usize).min(MAX_FAN_CONTROLLER_ITEMS);
    control
        .items
        .iter()
        .take(count)
        .map(|item| FanControl {
            id: item.cooler_id,
            level: item.level,
            mode: item.control_mode,
        })
        .collect()
}

/// Asks one of the readings: a handle and a structure whose version field is
/// already set, of the type the reading's [`Function`] fills. The error is
/// the sentence for the probe - a missing entry point, or the status NVAPI
/// answered.
fn fill<T>(
    query: FnQuery,
    handle: Handle,
    function: Function<FnFill<T>>,
    value: &mut T,
) -> Result<(), String> {
    let call = entry(query, function).map_err(|error| error.to_string())?;
    // SAFETY: the handle came from EnumPhysicalGPUs; the structure is the one
    // the function fills, as its `Function` declares, and its version field
    // carries its size, which is how NVAPI decides what it may write into it;
    // the sizes are those of the template's layouts, asserted where the crate
    // is built (the `const _` beside `version_of`).
    let status = GATE.pass(|| unsafe { call(handle, value) });
    if status == STATUS_OK {
        Ok(())
    } else {
        Err(format!("{} refused (status {status})", function.name))
    }
}

/// The clocks, versions 1 to 3 tried in turn as the template does; the
/// first that answers with a domain present counts.
fn clocks_of(query: FnQuery, handle: Handle) -> Result<(u32, Vec<(usize, u32)>), String> {
    let mut refused = Vec::new();
    for version in 1..=3 {
        let mut clocks = ClockFrequencies {
            version: version_of::<ClockFrequencies>(version),
            clock_type: 0,
            domains: [ClockDomain::default(); MAX_PUBLIC_CLOCKS],
        };
        match fill(query, handle, ID_GET_ALL_CLOCK_FREQUENCIES, &mut clocks) {
            Ok(()) => {
                let present: Vec<(usize, u32)> = clocks
                    .domains
                    .iter()
                    .enumerate()
                    .filter(|(_, domain)| domain.present & 1 != 0)
                    .map(|(id, domain)| (id, domain.khz))
                    .collect();
                if !present.is_empty() {
                    return Ok((version, present));
                }
                refused.push(format!("version {version}: no domain present"));
            }
            Err(sentence) => refused.push(format!("version {version}: {sentence}")),
        }
    }
    Err(refused.join("; "))
}

fn pstates_of(query: FnQuery, handle: Handle) -> Result<Vec<(usize, i32)>, String> {
    let mut info = PstatesInfo {
        version: version_of::<PstatesInfo>(1),
        flags: 0,
        utilizations: [Pstate::default(); MAX_UTILIZATIONS],
    };
    fill(query, handle, ID_GET_DYNAMIC_PSTATES_INFO_EX, &mut info)?;
    Ok(info
        .utilizations
        .iter()
        .enumerate()
        .filter(|(_, state)| state.present != 0)
        .map(|(domain, state)| (domain, state.percent))
        .collect())
}

fn usages_of(query: FnQuery, handle: Handle) -> Result<Vec<(usize, u32)>, String> {
    let mut usages = Usages {
        version: version_of::<Usages>(1),
        reserved: 0,
        entries: [UsageEntry::default(); MAX_UTILIZATIONS],
    };
    fill(query, handle, ID_GET_USAGES, &mut usages)?;
    Ok(usages
        .entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| entry.present != 0)
        .map(|(domain, entry)| (domain, entry.percent))
        .collect())
}

fn memory_of(query: FnQuery, handle: Handle) -> Result<Memory, String> {
    let mut info = MemoryInfoEx {
        version: version_of::<MemoryInfoEx>(1),
        ..MemoryInfoEx::default()
    };
    fill(query, handle, ID_GET_MEMORY_INFO_EX, &mut info)?;
    Ok(Memory {
        dedicated: info.dedicated,
        available_dedicated: info.available_dedicated,
        current_available_dedicated: info.current_available_dedicated,
        system: info.system,
        shared_system: info.shared_system,
    })
}

fn power_of(query: FnQuery, handle: Handle) -> Result<Vec<(u32, u32)>, String> {
    let mut topology = PowerTopology {
        version: version_of::<PowerTopology>(1),
        count: 0,
        entries: [PowerEntry::default(); MAX_POWER_TOPOLOGIES],
    };
    fill(query, handle, ID_POWER_TOPOLOGY_GET_STATUS, &mut topology)?;
    let count = (topology.count as usize).min(MAX_POWER_TOPOLOGIES);
    Ok(topology
        .entries
        .iter()
        .take(count)
        .map(|entry| (entry.domain, entry.usage))
        .collect())
}

fn volts_of(query: FnQuery, handle: Handle) -> Result<u64, String> {
    let mut rails = VoltRails { words: [0; 19] };
    rails.words[0] = version_of::<VoltRails>(1);
    fill(query, handle, ID_VOLT_RAILS_GET_STATUS, &mut rails)?;
    // Offsets 0x28 and 0x2C, words 10 and 11.
    Ok((u64::from(rails.words[11]) << 32) | u64::from(rails.words[10]))
}

/// The further thermal sensors, read with a mask: 1/256 °C each.
fn thermal_sensors_with(query: FnQuery, handle: Handle, mask: u32) -> Result<Vec<i32>, String> {
    let mut sensors = ThermalSensors {
        version: version_of::<ThermalSensors>(2),
        mask,
        reserved: [0; 8],
        temperatures: [0; THERMAL_SENSOR_TEMPERATURES],
    };
    fill(query, handle, ID_GET_THERMAL_SENSORS, &mut sensors)?;
    Ok(sensors.temperatures.to_vec())
}

/// The mask of further thermal sensors a card accepts. The template finds it
/// bit by bit - one bit more each time, until a call is refused - and reads
/// with every bit below that one. Thirty-two calls at most, so once per card
/// and not every cycle.
fn thermal_mask_of(query: FnQuery, handle: Handle) -> Result<u32, String> {
    for bit in 0..32 {
        if let Err(sentence) = thermal_sensors_with(query, handle, 1u32 << bit) {
            return if bit == 0 {
                Err(sentence)
            } else {
                Ok((1u32 << bit) - 1)
            };
        }
    }
    Ok(u32::MAX)
}

/// The card's PCI device identifier and subsystem, as NVAPI answers them -
/// the template prints both in its report (`NvidiaGpu.cs`, lines 1036-1049).
/// The subsystem holds the board's maker in the low half and its model in
/// the high half - `0x89EA1043` in the template's table, as Windows writes
/// it in a device instance after `SUBSYS_`.
fn identifiers_of(query: FnQuery, handle: Handle) -> Result<(u32, u32), String> {
    let call: FnPciIdentifiers =
        entry(query, ID_GET_PCI_IDENTIFIERS).map_err(|error| error.to_string())?;
    let (mut device, mut subsystem, mut revision, mut extended) = (0u32, 0u32, 0u32, 0u32);
    // SAFETY: the handle came from EnumPhysicalGPUs; the four answers are
    // single out parameters, as the template declares them.
    let status = GATE.pass(|| unsafe {
        call(
            handle,
            &raw mut device,
            &raw mut subsystem,
            &raw mut revision,
            &raw mut extended,
        )
    });
    if status == STATUS_OK {
        Ok((device, subsystem))
    } else {
        Err(format!(
            "NvAPI_GPU_GetPCIIdentifiers refused (status {status})"
        ))
    }
}

/// The PCI bus the card sits on, as NVAPI answers it - one number, the bus
/// alone, as the template asks NVML for the card at `0000:{bus:X2}:00.0`
/// (`NvidiaGpu.cs`, lines 82 and 399-400).
fn bus_of(query: FnQuery, handle: Handle) -> Result<u32, String> {
    let call: FnBusId = entry(query, ID_GET_BUS_ID).map_err(|error| error.to_string())?;
    let mut bus = 0u32;
    // SAFETY: the handle came from EnumPhysicalGPUs; the answer is a single
    // out parameter, as the template declares it (`NvApi.cs`, line 142).
    let status = GATE.pass(|| unsafe { call(handle, &raw mut bus) });
    if status == STATUS_OK {
        Ok(bus)
    } else {
        Err(format!("NvAPI_GPU_GetBusId refused (status {status})"))
    }
}

fn say_thermal((index, sensor): (usize, &Thermal)) -> String {
    format!(
        "sensor[{index}] target={} controller={} current={} degC range={}..{}",
        sensor.target, sensor.controller, sensor.celsius, sensor.lowest, sensor.highest
    )
}

fn say_fan((index, fan): (usize, &Fan)) -> String {
    format!(
        "cooler[{index}] level={} % range={}..{} % (default {}..{}) policy={} control={} active={}",
        fan.level_percent,
        fan.lowest,
        fan.highest,
        fan.default_lowest,
        fan.default_highest,
        fan.policy,
        fan.control,
        i32::from(fan.active)
    )
}

/// What `ClientFanCoolersGetStatus` answered, a line per cooler - raw, as
/// the template's report prints it - or the one line saying why there is
/// none.
#[must_use]
pub fn say_fan_coolers(answer: &Result<Vec<FanCooler>, HwError>) -> Vec<String> {
    match answer {
        Ok(found) if found.is_empty() => vec!["fan coolers status: no cooler".to_owned()],
        Ok(found) => found
            .iter()
            .enumerate()
            .map(|(index, cooler)| {
                format!(
                    "fan cooler[{index}] id={} rpm={} level={} % range={}..{} %",
                    cooler.id, cooler.rpm, cooler.level, cooler.lowest, cooler.highest
                )
            })
            .collect(),
        Err(problem) => vec![format!("fan coolers status: {problem}")],
    }
}

/// What `ClientFanCoolersGetControl` answered, a line per cooler, or why
/// there is none.
#[must_use]
pub fn say_fan_controls(answer: &Result<Vec<FanControl>, HwError>) -> Vec<String> {
    match answer {
        Ok(found) if found.is_empty() => vec!["fan coolers control: no cooler".to_owned()],
        Ok(found) => found
            .iter()
            .enumerate()
            .map(|(index, control)| {
                let mode = match control.mode {
                    FAN_CONTROL_AUTO => "auto",
                    FAN_CONTROL_MANUAL => "manual",
                    _ => "not named",
                };
                format!(
                    "fan control[{index}] id={} level={} % mode={} ({mode})",
                    control.id, control.level, control.mode
                )
            })
            .collect(),
        Err(problem) => vec![format!("fan coolers control: {problem}")],
    }
}

/// Turns one of NVAPI's fixed length strings into text.
fn text_of(buffer: &[u8]) -> String {
    let text = buffer.split(|&byte| byte == 0).next().unwrap_or_default();
    String::from_utf8_lossy(text).trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The structures have the size NVAPI computes its version from.
    ///
    /// Version and size travel in one field, so a layout that drifted would
    /// not be caught by the compiler - it would be refused by the driver at
    /// run time, on a machine out of the project's sight, as "incompatible struct
    /// version". These are the sizes the C# layout adds up to: 20 bytes per
    /// sensor and 48 per cooler, neither padded, because every field is four
    /// bytes wide and the pack is eight.
    /// Both statuses a reset leaves are a lost handle; any other refusal and
    /// any other error is not.
    #[test]
    fn a_lost_handle_is_told_by_its_status_not_its_words() {
        let refused = |status| HwError::Refused {
            what: "cooler levels",
            status,
        };
        assert!(handle_lost(&refused(STATUS_INVALID_HANDLE)));
        assert!(handle_lost(&refused(STATUS_HANDLE_INVALIDATED)));
        assert!(!handle_lost(&refused(-9)));
        assert!(!handle_lost(&HwError::Denied(
            "cooler levels refused (status -8)".to_owned()
        )));
        assert_eq!(
            refused(-8).to_string(),
            "cooler levels refused (status -8)",
            "the words a log shows stay as they were"
        );
    }

    /// The status decodes to each cooler's id, speed, level and range, the
    /// first `count` of them; a count past the block's 32 items reads the
    /// 32 and nothing beyond.
    #[test]
    fn the_coolers_status_is_decoded_cooler_by_cooler() {
        let mut status = FanCoolersStatus {
            version: version_of::<FanCoolersStatus>(1),
            count: 2,
            reserved: [0; 4],
            items: [FanCoolerStatusItem::default(); MAX_FAN_COOLERS_STATUS_ITEMS],
        };
        status.items[0] = FanCoolerStatusItem {
            cooler_id: 1,
            current_rpm: 1450,
            current_min_level: 30,
            current_max_level: 100,
            current_level: 36,
            reserved: [0; 8],
        };
        status.items[1] = FanCoolerStatusItem {
            cooler_id: 2,
            current_rpm: 0,
            current_min_level: 0,
            current_max_level: 100,
            current_level: 0,
            reserved: [0; 8],
        };
        // A third entry beyond the count is not a cooler.
        status.items[2].cooler_id = 3;
        assert_eq!(
            decode_status(&status),
            [
                FanCooler {
                    id: 1,
                    rpm: 1450,
                    level: 36,
                    lowest: 30,
                    highest: 100
                },
                FanCooler {
                    id: 2,
                    rpm: 0,
                    level: 0,
                    lowest: 0,
                    highest: 100
                },
            ]
        );
        status.count = 0;
        assert_eq!(decode_status(&status), [] as [FanCooler; 0]);
        status.count = 4000;
        assert_eq!(decode_status(&status).len(), MAX_FAN_COOLERS_STATUS_ITEMS);
    }

    /// The control decodes to each cooler's id, level and mode.
    #[test]
    fn the_coolers_control_is_decoded_cooler_by_cooler() {
        let mut control = FanCoolerControl {
            version: version_of::<FanCoolerControl>(1),
            reserved: 0,
            count: 1,
            reserved_after: [0; 8],
            items: [FanCoolerControlItem::default(); MAX_FAN_CONTROLLER_ITEMS],
        };
        control.items[0] = FanCoolerControlItem {
            cooler_id: 1,
            level: 36,
            control_mode: FAN_CONTROL_AUTO,
            reserved: [0; 8],
        };
        assert_eq!(
            decode_control(&control),
            [FanControl {
                id: 1,
                level: 36,
                mode: FAN_CONTROL_AUTO
            }]
        );
        control.count = 99;
        assert_eq!(decode_control(&control).len(), MAX_FAN_CONTROLLER_ITEMS);
    }

    /// The probe's lines: the raw answer per cooler, or the refusal with its
    /// status.
    #[test]
    fn the_coolers_answers_are_said_raw_or_as_their_refusal() {
        assert_eq!(
            say_fan_coolers(&Ok(vec![FanCooler {
                id: 1,
                rpm: 1450,
                level: 36,
                lowest: 30,
                highest: 100
            }])),
            ["fan cooler[0] id=1 rpm=1450 level=36 % range=30..100 %"]
        );
        assert_eq!(
            say_fan_coolers(&Err(HwError::Refused {
                what: "fan coolers status",
                status: -104
            })),
            ["fan coolers status: fan coolers status refused (status -104)"]
        );
        assert_eq!(
            say_fan_coolers(&Ok(Vec::new())),
            ["fan coolers status: no cooler"]
        );
        assert_eq!(
            say_fan_controls(&Ok(vec![
                FanControl {
                    id: 1,
                    level: 36,
                    mode: 0
                },
                FanControl {
                    id: 2,
                    level: 50,
                    mode: 7
                }
            ])),
            [
                "fan control[0] id=1 level=36 % mode=0 (auto)",
                "fan control[1] id=2 level=50 % mode=7 (not named)"
            ]
        );
        assert_eq!(
            say_fan_controls(&Err(HwError::Unsupported(
                "nvapi64.dll does not offer NvAPI_GPU_ClientFanCoolersGetControl (id 0x814B209F)"
                    .to_owned()
            ))),
            ["fan coolers control: nvapi64.dll does not offer \
              NvAPI_GPU_ClientFanCoolersGetControl (id 0x814B209F)"]
        );
    }

    /// The entry points this module binds are a closed list, and of them
    /// two set anything: `SetCoolerLevels`, for the measurement of ADR-0175
    /// and its writer, and `ClientFanCoolersSetControl`, the newer
    /// interface's (ADR-0188). A new entry point fails this test until it is
    /// added to the list, and a new setting one needs an ADR first.
    #[test]
    fn the_entry_points_are_a_closed_list() {
        let source = include_str!("nvapi.rs");
        let bound: Vec<&str> = source
            .lines()
            .filter_map(|line| line.strip_prefix("const ID_"))
            .filter_map(|rest| rest.split(':').next())
            .collect();
        assert_eq!(
            bound,
            [
                "INITIALIZE",
                "ENUM_PHYSICAL_GPUS",
                "GET_FULL_NAME",
                "GET_THERMAL_SETTINGS",
                "GET_COOLER_SETTINGS",
                "SET_COOLER_LEVELS",
                "GET_TACH_READING",
                "INTERFACE_VERSION",
                "GET_ALL_CLOCK_FREQUENCIES",
                "GET_DYNAMIC_PSTATES_INFO_EX",
                "GET_USAGES",
                "GET_MEMORY_INFO_EX",
                "POWER_TOPOLOGY_GET_STATUS",
                "VOLT_RAILS_GET_STATUS",
                "GET_THERMAL_SENSORS",
                "GET_PCI_IDENTIFIERS",
                "GET_BUS_ID",
                "FAN_COOLERS_GET_STATUS",
                "FAN_COOLERS_GET_CONTROL",
                "FAN_COOLERS_SET_CONTROL",
            ]
        );
        let setting: Vec<&&str> = bound
            .iter()
            .filter(|name| name.split('_').any(|word| word == "SET"))
            .collect();
        assert_eq!(
            setting,
            [&"SET_COOLER_LEVELS", &"FAN_COOLERS_SET_CONTROL"],
            "two setting functions"
        );
        assert_eq!(
            ID_FAN_COOLERS_SET_CONTROL.id, 0xA589_71A5,
            "the template's id"
        );
        assert_eq!(ID_GET_BUS_ID.id, 0x1BE0_B8E5, "the template's id");
    }

    /// A table changed for one cooler differs from the one read in that
    /// entry's mode and level alone: every other entry, every reserved word -
    /// of the block and of each entry - and the entries past the count stay
    /// as the driver filled them.
    #[test]
    fn a_table_is_changed_in_the_one_entry_and_nothing_else() {
        let mut read = ControlTable::of(&[
            FanControl {
                id: 1,
                level: 0,
                mode: FAN_CONTROL_AUTO,
            },
            FanControl {
                id: 2,
                level: 55,
                mode: FAN_CONTROL_MANUAL,
            },
        ]);
        // What a driver may leave in the words nobody names.
        read.raw.reserved = 0xDEAD_BEEF;
        read.raw.reserved_after = [7; 8];
        read.raw.items[0].reserved = [0x11; 8];
        read.raw.items[1].reserved = [0x22; 8];
        read.raw.items[2].cooler_id = 99;

        let changed = read.with(1, FAN_CONTROL_MANUAL, 80).expect("cooler 1");
        assert_eq!(
            changed.entry(1),
            Some(FanControl {
                id: 1,
                level: 80,
                mode: FAN_CONTROL_MANUAL
            })
        );
        let mut expected = read.raw;
        expected.items[0].level = 80;
        expected.items[0].control_mode = FAN_CONTROL_MANUAL;
        assert!(changed.raw == expected, "nothing else moved");
        assert_eq!(changed.raw.items[0].reserved, [0x11; 8]);
        assert!(changed.raw.items[1] == read.raw.items[1]);

        assert_eq!(read.with(3, FAN_CONTROL_MANUAL, 80), None, "no cooler 3");
        assert_eq!(
            read.with(99, FAN_CONTROL_MANUAL, 80),
            None,
            "past the count is not an entry"
        );
        assert_eq!(read.entries().len(), 2);
        assert_eq!(ControlTable::of(&[]).entries(), []);
    }

    /// A table built from entries bounds every level to a percentage, as `with`
    /// bounds the one it sets: no level above a hundred can be built either
    /// way. The rest of each entry is as it was given.
    #[test]
    fn a_table_built_from_entries_bounds_every_level_to_a_percentage() {
        let table = ControlTable::of(&[
            FanControl {
                id: 1,
                level: 150,
                mode: FAN_CONTROL_MANUAL,
            },
            FanControl {
                id: 2,
                level: u32::MAX,
                mode: 7,
            },
            FanControl {
                id: 3,
                level: 100,
                mode: FAN_CONTROL_AUTO,
            },
            FanControl {
                id: 4,
                level: 37,
                mode: FAN_CONTROL_MANUAL,
            },
        ]);

        assert_eq!(
            table.entries(),
            [
                FanControl {
                    id: 1,
                    level: 100,
                    mode: FAN_CONTROL_MANUAL,
                },
                FanControl {
                    id: 2,
                    level: 100,
                    mode: 7,
                },
                FanControl {
                    id: 3,
                    level: 100,
                    mode: FAN_CONTROL_AUTO,
                },
                FanControl {
                    id: 4,
                    level: 37,
                    mode: FAN_CONTROL_MANUAL,
                },
            ]
        );
    }

    /// The version field is size and version in one word.
    #[test]
    fn a_version_carries_the_size_in_its_low_half() {
        // 68 bytes and 968 bytes, each with a 2 in the high half.
        assert_eq!(version_of::<ThermalSettings>(2), 0x0002_0044);
        assert_eq!(version_of::<CoolerSettings>(2), 0x0002_03C8);
        // Both fit in the low half with room to spare, which is what keeps
        // the two halves from colliding.
        assert!(size_of::<CoolerSettings>() < 0x1_0000);
    }

    /// The lower bound of a thermal sensor is signed in an unsigned field.
    ///
    /// Not a guess: the validation card, a GeForce GT 1030, answers 4294967256
    /// for a sensor whose range is -40 to 127. Read raw it would be four
    /// billion degrees, and a card that reported that would be believed by
    /// anything that did not know better.
    #[test]
    fn a_bound_below_nought_is_read_as_one() {
        assert_eq!(signed(4_294_967_256), -40, "what the card really answered");
        assert_eq!(signed(127), 127, "and a bound above nought is itself");
        assert_eq!(signed(0), 0);
    }

    /// `Nvidia` is shared between the sampler and the writer of ADR-0175,
    /// so the claim is checked where it is made.
    #[test]
    fn nvidia_may_be_shared_between_threads() {
        fn shared<T: Send + Sync + ?Sized>() {}
        shared::<Nvidia>();
        shared::<dyn Coolers>();
    }

    /// A string that fills its buffer has no terminator, and still reads.
    #[test]
    fn a_name_without_a_terminator_is_still_read() {
        let full = [b'A'; SHORT_STRING];
        assert_eq!(text_of(&full).len(), SHORT_STRING);

        let mut named = [0u8; SHORT_STRING];
        named[..21].copy_from_slice(b"NVIDIA GeForce GT 103");
        assert_eq!(text_of(&named), "NVIDIA GeForce GT 103");
    }
}
