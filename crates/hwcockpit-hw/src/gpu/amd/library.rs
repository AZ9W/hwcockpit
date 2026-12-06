// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
// Copyright (C) LibreHardwareMonitor and Contributors.
// Partial Copyright (C) Michael Möller <mmoeller@openhardwaremonitor.org> and Contributors.
//
// Source:  LibreHardwareMonitor 0.9.6 (Directory.Build.props, <Version>)
//          LibreHardwareMonitorLib/Interop/AtiAdlxx.cs
//            - ADL_MAX_PATH = 256, line 36; the library's name, line 43
//            - the memory callback, Marshal.AllocHGlobal, lines 45-52
//            - the exports, cdecl, from System32, and their signatures,
//              lines 54-180
//            - ADL_Method_Exists, lines 182-193: an export is looked up
//              before it is called
//            - ADL2_Adapter_AdapterInfo_Get, lines 195-227: a buffer of
//              Marshal.SizeOf<ADLAdapterInfo>() per adapter
//            - ADLAdapterInfo, lines 334-367 (ByValTStr in an ANSI struct:
//              256 bytes each)
//            - ADLODParameterRange / ADLODParameters, lines 369-388
//            - ADLOD6Capabilities, lines 390-400
//            - ADLPMActivity, lines 402-415; ADLTemperature, lines 417-422
//            - ADLFanSpeedValue, lines 424-431; ADLFanSpeedInfo, lines 433-442
//            - ADLODNPerformanceStatus, lines 465-486
//            - ADLSingleSensorData / ADLPMLogDataOutput, lines 501-515
//            - ADLPMLogSupportInfo, lines 617-628; ADLPMLogStartInput,
//              lines 630-644; ADLPMLogStartOutput, lines 646-653;
//              ADLPMLogData, lines 655-675
//            - ADLGcnInfo, lines 677-689; ADLMemoryInfoX4, lines 691-713
//          LibreHardwareMonitorLib/Hardware/Gpu/AmdGpuGroup.cs
//            - ADL2_Main_Control_Create with the callback and 1, line 27;
//              ADL2_Main_Control_Destroy when it is closed, lines 176-177
//          LibreHardwareMonitorLib/Hardware/Gpu/AmdGpu.cs
//            - the log's memory read where the start said it is, line 405

//! `atiadlxx.dll`, bound (ADR-0118). Reads only.
//!
//! Loaded from System32 alone, once for the process, and never freed - as
//! the porting source binds it through `DllImport`, which the runtime keeps
//! loaded until the process ends. Every export is looked up by name when it
//! is loaded, and one that is not there is never called: [`super::adl::missing`]
//! is what the call answers instead (`ADL_Method_Exists` in the source).
//!
//! **No setting function is bound.** `ADL2_Overdrive5_FanSpeed_Set` and
//! `ADL2_Overdrive5_FanSpeedToDefault_Set` are not looked up at all: ADR-0118
//! decided reading first, and a function that is not bound cannot be
//! called by mistake.
//!
//! **One caller at a time.** Every call passes `GATE`, the one gate of the
//! process for this library ([`super::super::gate`]).

use std::ffi::c_void;
use std::sync::{Mutex, OnceLock, PoisonError};

use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::System::Memory::{LMEM_FIXED, LocalAlloc};
use windows::core::{PCSTR, w};

use super::adl::{
    Activity, AdapterInfo, Adl, FanSpeedInfo, GcnInfo, LOG_SENSORS, LogAddress, LogSample,
    MemoryInfo, Od5Parameters, OdnPerformance, OdnTemperature, OverdriveCaps, PowerKind, Range,
    STATUS_OK, SensorData, SpeedType, missing, vendor_of,
};
use crate::HwError;
use crate::gpu::gate::Gate;

/// The one gate of the process every call into `atiadlxx.dll` passes.
pub(super) static GATE: Gate = Gate::new();

/// `ADL_MAX_PATH`: the length of every string in [`RawAdapterInfo`].
const MAX_PATH: usize = 256;

/// The most adapters asked about: more than any machine carries, and few
/// enough that the buffer for them is never a question.
const MAX_ADAPTERS: usize = 64;

/// `ADLAdapterInfo`, exactly as the porting source lays it out: sequential,
/// four byte fields, the strings 256 ANSI bytes each - 1572 bytes.
#[repr(C)]
#[derive(Clone, Copy)]
struct RawAdapterInfo {
    size: i32,
    adapter_index: i32,
    udid: [u8; MAX_PATH],
    bus_number: i32,
    device_number: i32,
    function_number: i32,
    vendor_id: i32,
    adapter_name: [u8; MAX_PATH],
    display_name: [u8; MAX_PATH],
    present: i32,
    exist: i32,
    driver_path: [u8; MAX_PATH],
    driver_path_ext: [u8; MAX_PATH],
    pnp_string: [u8; MAX_PATH],
    os_display_index: i32,
}

impl RawAdapterInfo {
    const EMPTY: Self = Self {
        size: 0,
        adapter_index: 0,
        udid: [0; MAX_PATH],
        bus_number: 0,
        device_number: 0,
        function_number: 0,
        vendor_id: 0,
        adapter_name: [0; MAX_PATH],
        display_name: [0; MAX_PATH],
        present: 0,
        exist: 0,
        driver_path: [0; MAX_PATH],
        driver_path_ext: [0; MAX_PATH],
        pnp_string: [0; MAX_PATH],
        os_display_index: 0,
    };
}

/// `ADLODParameterRange`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RawRange {
    min: i32,
    max: i32,
    step: i32,
}

/// `ADLODParameters`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RawOdParameters {
    size: i32,
    number_of_performance_levels: i32,
    activity_reporting_supported: i32,
    discrete_performance_levels: i32,
    reserved: i32,
    engine_clock: RawRange,
    memory_clock: RawRange,
    vddc: RawRange,
}

/// `ADLOD6Capabilities`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RawOd6Capabilities {
    capabilities: i32,
    supported_states: i32,
    number_of_performance_levels: i32,
    engine_clock_range: RawRange,
    memory_clock_range: RawRange,
    ext_value: i32,
    ext_mask: i32,
}

/// `ADLPMActivity`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RawActivity {
    size: i32,
    engine_clock: i32,
    memory_clock: i32,
    vddc: i32,
    activity_percent: i32,
    current_performance_level: i32,
    current_bus_speed: i32,
    current_bus_lanes: i32,
    maximum_bus_lanes: i32,
    reserved: i32,
}

/// `ADLTemperature`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RawTemperature {
    size: i32,
    temperature: i32,
}

/// `ADLFanSpeedValue`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RawFanSpeedValue {
    size: i32,
    speed_type: i32,
    fan_speed: i32,
    flags: i32,
}

/// `ADLFanSpeedInfo`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RawFanSpeedInfo {
    size: i32,
    flags: i32,
    min_percent: i32,
    max_percent: i32,
    min_rpm: i32,
    max_rpm: i32,
}

/// `ADLODNPerformanceStatus`: eighteen words.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RawOdnPerformance {
    values: [i32; 18],
}

/// `ADLSingleSensorData`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RawSensorData {
    supported: i32,
    value: i32,
}

/// `ADLPMLogDataOutput`: a size and 256 sensors.
#[repr(C)]
#[derive(Clone, Copy)]
struct RawLogDataOutput {
    size: i32,
    sensors: [RawSensorData; LOG_SENSORS],
}

/// `ADLPMLogSupportInfo`: 256 sensor numbers, sixteen reserved words.
#[repr(C)]
#[derive(Clone, Copy)]
struct RawLogSupportInfo {
    sensors: [u16; LOG_SENSORS],
    reserved: [i32; 16],
}

/// `ADLPMLogStartInput`: 256 sensor numbers, the sample rate, fifteen
/// reserved words.
#[repr(C)]
#[derive(Clone, Copy)]
struct RawLogStartInput {
    sensors: [u16; LOG_SENSORS],
    sample_rate: u32,
    reserved: [i32; 15],
}

/// `ADLPMLogStartOutput`: where the log is, a pointer in eight bytes.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RawLogStartOutput {
    logging_address: u64,
}

/// `ADLPMLogData`: version, sample rate, the time of the last update, 256
/// pairs of sensor and value, 256 reserved words.
#[repr(C)]
#[derive(Clone, Copy)]
struct RawLogData {
    version: u32,
    active_sample_rate: u32,
    last_updated: u64,
    values: [u32; LOG_SENSORS * 2],
    reserved: [u32; 256],
}

/// `ADLGcnInfo`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RawGcnInfo {
    cu_count: i32,
    tex_count: i32,
    rop_count: i32,
    asic_family_id: i32,
    asic_revision_id: i32,
}

/// `ADLMemoryInfoX4`: a 64-bit size, a 256 byte string, seven 64-bit
/// fields - the string ends on an eight byte boundary, so nothing is padded.
#[repr(C)]
#[derive(Clone, Copy)]
struct RawMemoryInfoX4 {
    memory_size: i64,
    memory_type: [u8; MAX_PATH],
    memory_bandwidth: i64,
    hyper_memory_size: i64,
    invisible_memory_size: i64,
    visible_memory_size: i64,
    vram_vendor_rev_id: i64,
    memory_bandwidth_x2: i64,
    memory_bit_rate_x2: i64,
}

// The structures have the sizes the porting source's layouts add up to, which
// is what ADL is handed. A field out of place does not fail to build on its
// own; it is read wrong by the driver at run time, on a machine out of the
// project's sight - and there is no AMD card on any machine this is built on
// to find it. So the sizes are asserted against the layouts in the header's
// lines, and a wrong one does not build.
//
// Two words, the identifier, four words, two names, two words, three paths,
// one word: 7 * 4 + 6 * 256 + 2 * 4.
const _: () = assert!(size_of::<RawAdapterInfo>() == 1572, "ADLAdapterInfo");
const _: () = assert!(size_of::<RawRange>() == 12, "ADLODParameterRange");
const _: () = assert!(
    size_of::<RawOdParameters>() == 5 * 4 + 3 * 12,
    "ADLODParameters"
);
const _: () = assert!(
    size_of::<RawOd6Capabilities>() == 3 * 4 + 2 * 12 + 2 * 4,
    "ADLOD6Capabilities"
);
const _: () = assert!(size_of::<RawActivity>() == 10 * 4, "ADLPMActivity");
const _: () = assert!(size_of::<RawTemperature>() == 8, "ADLTemperature");
const _: () = assert!(size_of::<RawFanSpeedValue>() == 16, "ADLFanSpeedValue");
const _: () = assert!(size_of::<RawFanSpeedInfo>() == 24, "ADLFanSpeedInfo");
const _: () = assert!(
    size_of::<RawOdnPerformance>() == 18 * 4,
    "ADLODNPerformanceStatus"
);
const _: () = assert!(size_of::<RawSensorData>() == 8, "ADLSingleSensorData");
const _: () = assert!(
    size_of::<RawLogDataOutput>() == 4 + 256 * 8,
    "ADLPMLogDataOutput"
);
const _: () = assert!(
    size_of::<RawLogSupportInfo>() == 256 * 2 + 16 * 4,
    "ADLPMLogSupportInfo"
);
const _: () = assert!(
    size_of::<RawLogStartInput>() == 256 * 2 + 4 + 15 * 4,
    "ADLPMLogStartInput"
);
const _: () = assert!(size_of::<RawLogStartOutput>() == 8, "ADLPMLogStartOutput");
const _: () = assert!(
    size_of::<RawLogData>() == 4 + 4 + 8 + 512 * 4 + 256 * 4,
    "ADLPMLogData"
);
const _: () = assert!(size_of::<RawGcnInfo>() == 5 * 4, "ADLGcnInfo");
const _: () = assert!(
    size_of::<RawMemoryInfoX4>() == 8 + 256 + 7 * 8,
    "ADLMemoryInfoX4"
);
// Where a field sits, for the two structures whose layout is least obvious:
// the strings of the adapter's, and the first 64-bit field after the memory's
// string; and the log's.
const _: () = assert!(std::mem::offset_of!(RawAdapterInfo, udid) == 8);
const _: () = assert!(std::mem::offset_of!(RawAdapterInfo, bus_number) == 264);
const _: () = assert!(std::mem::offset_of!(RawAdapterInfo, vendor_id) == 276);
const _: () = assert!(std::mem::offset_of!(RawAdapterInfo, adapter_name) == 280);
const _: () = assert!(std::mem::offset_of!(RawAdapterInfo, present) == 792);
const _: () = assert!(std::mem::offset_of!(RawAdapterInfo, pnp_string) == 1312);
const _: () = assert!(std::mem::offset_of!(RawAdapterInfo, os_display_index) == 1568);
const _: () = assert!(std::mem::offset_of!(RawMemoryInfoX4, memory_bandwidth) == 264);
const _: () = assert!(std::mem::offset_of!(RawLogData, last_updated) == 8);
const _: () = assert!(std::mem::offset_of!(RawLogData, values) == 16);
const _: () = assert!(std::mem::offset_of!(RawLogStartInput, sample_rate) == 512);

type Context = *mut c_void;
/// `ADL_Main_Memory_AllocDelegate`: a size in, memory out.
type Allocate = extern "C" fn(i32) -> *mut c_void;
type FnCreate = unsafe extern "C" fn(Allocate, i32, *mut Context) -> i32;
type FnDestroy = unsafe extern "C" fn(Context) -> i32;
type FnCount = unsafe extern "C" fn(Context, *mut i32) -> i32;
type FnInfos = unsafe extern "C" fn(Context, *mut RawAdapterInfo, i32) -> i32;
/// An adapter's index and one structure or word to fill.
type FnFill<T> = unsafe extern "C" fn(Context, i32, *mut T) -> i32;
type FnDeviceCreate = unsafe extern "C" fn(Context, i32, *mut u32) -> i32;
type FnDeviceDestroy = unsafe extern "C" fn(Context, u32) -> i32;
type FnLogStart =
    unsafe extern "C" fn(Context, i32, *mut RawLogStartInput, *mut RawLogStartOutput, u32) -> i32;
type FnLogStop = unsafe extern "C" fn(Context, i32, u32) -> i32;
type FnCaps = unsafe extern "C" fn(Context, i32, *mut i32, *mut i32, *mut i32) -> i32;
/// An adapter's index, a thermal controller's or a type's number, and one
/// structure or word to fill.
type FnFillBy<T> = unsafe extern "C" fn(Context, i32, i32, *mut T) -> i32;

/// The exports HardwareCockpit calls, each `None` where the library does not have
/// it.
struct Exports {
    create: Option<FnCreate>,
    destroy: Option<FnDestroy>,
    count: Option<FnCount>,
    infos: Option<FnInfos>,
    active: Option<FnFill<i32>>,
    adapter_id: Option<FnFill<i32>>,
    gcn_info: Option<FnFill<RawGcnInfo>>,
    device_create: Option<FnDeviceCreate>,
    device_destroy: Option<FnDeviceDestroy>,
    log_support: Option<FnFill<RawLogSupportInfo>>,
    log_start: Option<FnLogStart>,
    log_stop: Option<FnLogStop>,
    memory_info: Option<FnFill<RawMemoryInfoX4>>,
    vram_usage: Option<FnFill<i32>>,
    overdrive_caps: Option<FnCaps>,
    od6_capabilities: Option<FnFill<RawOd6Capabilities>>,
    od5_parameters: Option<FnFill<RawOdParameters>>,
    od5_temperature: Option<FnFillBy<RawTemperature>>,
    od5_fan_speed: Option<FnFillBy<RawFanSpeedValue>>,
    od5_fan_speed_info: Option<FnFillBy<RawFanSpeedInfo>>,
    od5_activity: Option<FnFill<RawActivity>>,
    od6_power: Option<FnFillBy<i32>>,
    odn_temperature: Option<FnFillBy<i32>>,
    odn_performance: Option<FnFill<RawOdnPerformance>>,
    od8_log: Option<FnFill<RawLogDataOutput>>,
}

/// The names, as the exports are looked up and as a missing one is named.
mod name {
    pub(super) const CREATE: &str = "ADL2_Main_Control_Create";
    pub(super) const DESTROY: &str = "ADL2_Main_Control_Destroy";
    pub(super) const COUNT: &str = "ADL2_Adapter_NumberOfAdapters_Get";
    pub(super) const INFOS: &str = "ADL2_Adapter_AdapterInfo_Get";
    pub(super) const ACTIVE: &str = "ADL2_Adapter_Active_Get";
    pub(super) const ADAPTER_ID: &str = "ADL2_Adapter_ID_Get";
    pub(super) const GCN_INFO: &str = "ADL2_GcnAsicInfo_Get";
    pub(super) const DEVICE_CREATE: &str = "ADL2_Device_PMLog_Device_Create";
    pub(super) const DEVICE_DESTROY: &str = "ADL2_Device_PMLog_Device_Destroy";
    pub(super) const LOG_SUPPORT: &str = "ADL2_Adapter_PMLog_Support_Get";
    pub(super) const LOG_START: &str = "ADL2_Adapter_PMLog_Start";
    pub(super) const LOG_STOP: &str = "ADL2_Adapter_PMLog_Stop";
    pub(super) const MEMORY_INFO: &str = "ADL2_Adapter_MemoryInfoX4_Get";
    pub(super) const VRAM_USAGE: &str = "ADL2_Adapter_DedicatedVRAMUsage_Get";
    pub(super) const OVERDRIVE_CAPS: &str = "ADL2_Overdrive_Caps";
    pub(super) const OD6_CAPABILITIES: &str = "ADL2_Overdrive6_Capabilities_Get";
    pub(super) const OD5_PARAMETERS: &str = "ADL2_Overdrive5_ODParameters_Get";
    pub(super) const OD5_TEMPERATURE: &str = "ADL2_Overdrive5_Temperature_Get";
    pub(super) const OD5_FAN_SPEED: &str = "ADL2_Overdrive5_FanSpeed_Get";
    pub(super) const OD5_FAN_SPEED_INFO: &str = "ADL2_Overdrive5_FanSpeedInfo_Get";
    pub(super) const OD5_ACTIVITY: &str = "ADL2_Overdrive5_CurrentActivity_Get";
    pub(super) const OD6_POWER: &str = "ADL2_Overdrive6_CurrentPower_Get";
    pub(super) const ODN_TEMPERATURE: &str = "ADL2_OverdriveN_Temperature_Get";
    pub(super) const ODN_PERFORMANCE: &str = "ADL2_OverdriveN_PerformanceStatus_Get";
    pub(super) const OD8_LOG: &str = "ADL2_New_QueryPMLogData_Get";
}

/// Loads the library the first time and says what it exports every time;
/// `None` where there is no `atiadlxx.dll` in System32.
fn exports() -> Option<&'static Exports> {
    static ONCE: OnceLock<Option<Exports>> = OnceLock::new();
    // Inside the gate, as the NVIDIA library is loaded: whoever loads holds
    // it, and nobody holding it waits on the load.
    GATE.pass(|| ONCE.get_or_init(load).as_ref())
}

/// The one load of this process.
fn load() -> Option<Exports> {
    // SAFETY: the name is a null terminated literal. Loading only from
    // System32 keeps a DLL planted next to HardwareCockpit's binary out of the
    // picture (threat T7 in the security model), as the porting source's
    // `DefaultDllImportSearchPaths(DllImportSearchPath.System32)` does.
    let module =
        unsafe { LoadLibraryExW(w!("atiadlxx.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }.ok()?;
    // The module stays loaded to the end of the process; nothing below has
    // to keep it alive.
    let find = |name: &str| -> Option<*const c_void> {
        let mut text = name.as_bytes().to_vec();
        text.push(0);
        // SAFETY: `module` is loaded and `text` is null terminated and
        // outlives the call.
        let address = unsafe { GetProcAddress(module, PCSTR(text.as_ptr())) }?;
        Some(address as *const c_void)
    };
    macro_rules! bind {
        ($name:expr) => {
            find($name).map(|address| {
                // SAFETY: the export of that name has the signature the
                // porting source declares for it (the header's lines 54-180),
                // which is the type the field is declared with; the transmute
                // only changes the pointer's type, and a function pointer is
                // as wide as the address it is made from.
                unsafe { std::mem::transmute::<*const c_void, _>(address) }
            })
        };
    }
    Some(Exports {
        create: bind!(name::CREATE),
        destroy: bind!(name::DESTROY),
        count: bind!(name::COUNT),
        infos: bind!(name::INFOS),
        active: bind!(name::ACTIVE),
        adapter_id: bind!(name::ADAPTER_ID),
        gcn_info: bind!(name::GCN_INFO),
        device_create: bind!(name::DEVICE_CREATE),
        device_destroy: bind!(name::DEVICE_DESTROY),
        log_support: bind!(name::LOG_SUPPORT),
        log_start: bind!(name::LOG_START),
        log_stop: bind!(name::LOG_STOP),
        memory_info: bind!(name::MEMORY_INFO),
        vram_usage: bind!(name::VRAM_USAGE),
        overdrive_caps: bind!(name::OVERDRIVE_CAPS),
        od6_capabilities: bind!(name::OD6_CAPABILITIES),
        od5_parameters: bind!(name::OD5_PARAMETERS),
        od5_temperature: bind!(name::OD5_TEMPERATURE),
        od5_fan_speed: bind!(name::OD5_FAN_SPEED),
        od5_fan_speed_info: bind!(name::OD5_FAN_SPEED_INFO),
        od5_activity: bind!(name::OD5_ACTIVITY),
        od6_power: bind!(name::OD6_POWER),
        odn_temperature: bind!(name::ODN_TEMPERATURE),
        odn_performance: bind!(name::ODN_PERFORMANCE),
        od8_log: bind!(name::OD8_LOG),
    })
}

/// The memory callback ADL allocates through: `Marshal.AllocHGlobal` in the
/// porting source, which is `LocalAlloc` with fixed memory.
///
/// Never freed here, as the porting source never frees it: none of the
/// calls bound hands memory allocated this way to the caller, so whatever
/// ADL asks for is ADL's own.
extern "C" fn allocate(size: i32) -> *mut c_void {
    let Ok(bytes) = usize::try_from(size) else {
        return std::ptr::null_mut();
    };
    // SAFETY: LocalAlloc takes a flag and a size and nothing else; a refusal
    // is a null pointer, which is what ADL is told.
    unsafe { LocalAlloc(LMEM_FIXED, bytes) }.map_or(std::ptr::null_mut(), |memory| memory.0)
}

/// ADL, opened: one context of `ADL2_Main_Control_Create`, destroyed when
/// this is dropped.
pub(super) struct Library {
    exports: &'static Exports,
    context: Context,
    /// The logs started through this context, by device, and where each
    /// keeps its readings: [`Adl::log_read`] reads no other address.
    logs: Mutex<Vec<(u32, u64)>>,
}

// SAFETY: the context is a handle ADL hands out for the caller to pass back,
// tied to no thread; every call through it passes `GATE`, so it is never in
// two threads' calls at once; and the logs are behind a lock of their own.
unsafe impl Send for Library {}

/// Opens ADL: `Ok(None)` where there is no `atiadlxx.dll` - most machines,
/// and never an error (AGENTS.md, rule 8).
///
/// # Errors
///
/// [`HwError::Refused`] where `ADL2_Main_Control_Create` refuses, and what
/// [`missing`] says where it is not exported.
pub(super) fn open() -> Result<Option<Library>, HwError> {
    let Some(exports) = exports() else {
        return Ok(None);
    };
    let create = exports.create.ok_or_else(|| missing(name::CREATE))?;
    let mut context: Context = std::ptr::null_mut();
    // SAFETY: the callback has the delegate's signature and lives for the
    // process; the context is a single out parameter.
    let status = GATE.pass(|| unsafe { create(allocate, 1, &raw mut context) });
    if status != STATUS_OK || context.is_null() {
        return Err(HwError::Refused {
            what: name::CREATE,
            status,
        });
    }
    Ok(Some(Library {
        exports,
        context,
        logs: Mutex::new(Vec::new()),
    }))
}

impl Drop for Library {
    fn drop(&mut self) {
        if let Some(destroy) = self.exports.destroy {
            // SAFETY: the context came from ADL2_Main_Control_Create and is
            // destroyed once, here.
            let _ = GATE.pass(|| unsafe { destroy(self.context) });
        }
    }
}

/// A status as an answer.
fn check(what: &'static str, status: i32) -> Result<(), HwError> {
    if status == STATUS_OK {
        Ok(())
    } else {
        Err(HwError::Refused { what, status })
    }
}

/// Text out of one of ADL's fixed length ANSI strings.
fn text_of(buffer: &[u8]) -> String {
    let text = buffer.split(|&byte| byte == 0).next().unwrap_or_default();
    String::from_utf8_lossy(text).trim().to_owned()
}

impl Library {
    /// Calls an export that takes an adapter and fills one value.
    fn fill<T>(
        &self,
        call: Option<FnFill<T>>,
        what: &'static str,
        adapter: i32,
        value: &mut T,
    ) -> Result<(), HwError> {
        let call = call.ok_or_else(|| missing(what))?;
        // SAFETY: the context is open; `value` is the structure the porting
        // source passes, of the size asserted where the crate is built (the
        // `const _` after the structures), and lives for the call.
        let status = GATE.pass(|| unsafe { call(self.context, adapter, value) });
        check(what, status)
    }

    /// Calls an export that takes an adapter, a number and fills one value.
    fn fill_by<T>(
        &self,
        call: Option<FnFillBy<T>>,
        what: &'static str,
        (adapter, number): (i32, i32),
        value: &mut T,
    ) -> Result<(), HwError> {
        let call = call.ok_or_else(|| missing(what))?;
        // SAFETY: as in `fill`; the number is a thermal controller or one of
        // ADL's enumerations, passed as the int the source declares.
        let status = GATE.pass(|| unsafe { call(self.context, adapter, number, value) });
        check(what, status)
    }
}

impl Adl for Library {
    fn adapter_count(&self) -> Result<i32, HwError> {
        let call = self.exports.count.ok_or_else(|| missing(name::COUNT))?;
        let mut count = 0;
        // SAFETY: the context is open; the count is a single out parameter.
        let status = GATE.pass(|| unsafe { call(self.context, &raw mut count) });
        check(name::COUNT, status).map(|()| count)
    }

    fn adapter_infos(&self, count: usize) -> Result<Vec<AdapterInfo>, HwError> {
        let call = self.exports.infos.ok_or_else(|| missing(name::INFOS))?;
        // The count is the driver's, and a buffer is allocated from it: a
        // driver that answers a billion would end the process on a failed
        // allocation, which no panic hook sees and nothing hands back after.
        // The buffer says its size below, so
        // the driver fills no more than it holds.
        let count = count.min(MAX_ADAPTERS);
        let mut raw = vec![RawAdapterInfo::EMPTY; count];
        #[expect(
            clippy::map_err_ignore,
            reason = "an out-of-range conversion says nothing the message does not"
        )]
        let bytes =
            i32::try_from(count.saturating_mul(size_of::<RawAdapterInfo>())).map_err(|_| {
                HwError::Implausible(format!("{count} adapters are more than ADL lists"))
            })?;
        // SAFETY: the buffer holds `count` structures of the size the source
        // computes with `Marshal.SizeOf`, and `bytes` says exactly that.
        let status = GATE.pass(|| unsafe { call(self.context, raw.as_mut_ptr(), bytes) });
        check(name::INFOS, status)?;
        Ok(raw
            .iter()
            .map(|info| {
                let udid = text_of(&info.udid);
                AdapterInfo {
                    index: info.adapter_index,
                    vendor: vendor_of(&udid).unwrap_or(info.vendor_id),
                    udid,
                    bus: info.bus_number,
                    device: info.device_number,
                    function: info.function_number,
                    name: text_of(&info.adapter_name),
                    display: text_of(&info.display_name),
                    present: info.present,
                    exist: info.exist,
                    pnp: text_of(&info.pnp_string),
                }
            })
            .collect())
    }

    fn active(&self, adapter: i32) -> Result<bool, HwError> {
        let mut active = 0;
        self.fill(self.exports.active, name::ACTIVE, adapter, &mut active)?;
        Ok(active != 0)
    }

    fn gcn_info(&self, adapter: i32) -> Result<GcnInfo, HwError> {
        let mut raw = RawGcnInfo::default();
        self.fill(self.exports.gcn_info, name::GCN_INFO, adapter, &mut raw)?;
        Ok(GcnInfo {
            compute_units: raw.cu_count,
            texture_units: raw.tex_count,
            render_backends: raw.rop_count,
            family: raw.asic_family_id,
            revision: raw.asic_revision_id,
        })
    }

    fn adapter_id(&self, adapter: i32) -> Result<i32, HwError> {
        let mut id = -1;
        self.fill(self.exports.adapter_id, name::ADAPTER_ID, adapter, &mut id)?;
        Ok(id)
    }

    fn log_device_create(&self, adapter: i32) -> Result<u32, HwError> {
        let call = self
            .exports
            .device_create
            .ok_or_else(|| missing(name::DEVICE_CREATE))?;
        let mut device = 0u32;
        // SAFETY: the context is open; the device is a single out parameter.
        let status = GATE.pass(|| unsafe { call(self.context, adapter, &raw mut device) });
        check(name::DEVICE_CREATE, status).map(|()| device)
    }

    fn log_device_destroy(&self, device: u32) -> Result<(), HwError> {
        let call = self
            .exports
            .device_destroy
            .ok_or_else(|| missing(name::DEVICE_DESTROY))?;
        // SAFETY: the context is open, and the device came from
        // ADL2_Device_PMLog_Device_Create through it.
        let status = GATE.pass(|| unsafe { call(self.context, device) });
        check(name::DEVICE_DESTROY, status)
    }

    fn log_support(&self, adapter: i32) -> Result<Vec<u16>, HwError> {
        let mut raw = RawLogSupportInfo {
            sensors: [0; LOG_SENSORS],
            reserved: [0; 16],
        };
        self.fill(
            self.exports.log_support,
            name::LOG_SUPPORT,
            adapter,
            &mut raw,
        )?;
        Ok(raw.sensors.to_vec())
    }

    fn log_start(
        &self,
        adapter: i32,
        sensors: &[u16],
        sample_rate_ms: u32,
        device: u32,
    ) -> Result<LogAddress, HwError> {
        let call = self
            .exports
            .log_start
            .ok_or_else(|| missing(name::LOG_START))?;
        let mut input = RawLogStartInput {
            sensors: [0; LOG_SENSORS],
            sample_rate: sample_rate_ms,
            reserved: [0; 15],
        };
        // The list ends with nought; one that fills the array has no room
        // for it and is cut short by one.
        for (slot, sensor) in input
            .sensors
            .iter_mut()
            .zip(sensors.iter().take(LOG_SENSORS - 1))
        {
            *slot = *sensor;
        }
        let mut output = RawLogStartOutput::default();
        // SAFETY: the context is open, the device came from it, and both
        // structures are the porting source's layouts, asserted where the
        // crate is built (the `const _` after the structures).
        let status = GATE.pass(|| unsafe {
            call(
                self.context,
                adapter,
                &raw mut input,
                &raw mut output,
                device,
            )
        });
        check(name::LOG_START, status)?;
        if output.logging_address == 0 {
            return Err(HwError::Access(
                "ADL2_Adapter_PMLog_Start answered no address".to_owned(),
            ));
        }
        let mut logs = self.logs.lock().unwrap_or_else(PoisonError::into_inner);
        logs.retain(|(started, _)| *started != device);
        logs.push((device, output.logging_address));
        Ok(LogAddress(output.logging_address))
    }

    fn log_stop(&self, adapter: i32, device: u32) -> Result<(), HwError> {
        // Forgotten first: whatever the driver answers, the memory is not
        // read again.
        self.logs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|(started, _)| *started != device);
        let call = self
            .exports
            .log_stop
            .ok_or_else(|| missing(name::LOG_STOP))?;
        // SAFETY: the context is open, and the device came from it.
        let status = GATE.pass(|| unsafe { call(self.context, adapter, device) });
        check(name::LOG_STOP, status)
    }

    fn log_read(&self, address: LogAddress) -> Option<LogSample> {
        let known = self
            .logs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .any(|(_, started)| *started == address.0);
        if !known || address.0 == 0 {
            return None;
        }
        let at = usize::try_from(address.0).ok()?;
        let pointer = at as *const RawLogData;
        let data = GATE.pass(|| {
            // Asked right before every read, and under the gate, so that no
            // call of this process into the library frees the log between
            // the two (decided on 2026-11-14):
            // the address came once, from the start, and nothing else says
            // the driver still keeps it. Not readable is no answer, as a
            // failed call is. The porting source reads it with no such look
            // (`AmdGpu.cs`, lines 403-406).
            if !readable(at, size_of::<RawLogData>()) {
                return None;
            }
            // SAFETY: the address is one ADL2_Adapter_PMLog_Start answered
            // through this context and that has not been stopped - checked
            // above -, and every byte of an `ADLPMLogData` from it is
            // committed and readable memory, asked just now (`readable`);
            // the driver keeps the log there while it runs, which is what the
            // porting source reads with `Marshal.PtrToStructure` (`AmdGpu.cs`,
            // line 405). Read unaligned, because nothing here says how the
            // driver aligned it.
            Some(unsafe { pointer.read_unaligned() })
        })?;
        Some(LogSample {
            sample_rate: data.active_sample_rate,
            last_updated: data.last_updated,
            values: data.values.to_vec(),
        })
    }

    fn memory_info(&self, adapter: i32) -> Result<MemoryInfo, HwError> {
        let mut raw = RawMemoryInfoX4 {
            memory_size: 0,
            memory_type: [0; MAX_PATH],
            memory_bandwidth: 0,
            hyper_memory_size: 0,
            invisible_memory_size: 0,
            visible_memory_size: 0,
            vram_vendor_rev_id: 0,
            memory_bandwidth_x2: 0,
            memory_bit_rate_x2: 0,
        };
        self.fill(
            self.exports.memory_info,
            name::MEMORY_INFO,
            adapter,
            &mut raw,
        )?;
        Ok(MemoryInfo {
            size: raw.memory_size,
            kind: text_of(&raw.memory_type),
            bandwidth: raw.memory_bandwidth,
            hyper_memory: raw.hyper_memory_size,
            invisible: raw.invisible_memory_size,
            visible: raw.visible_memory_size,
        })
    }

    fn vram_usage_mb(&self, adapter: i32) -> Result<i32, HwError> {
        let mut used = 0;
        self.fill(
            self.exports.vram_usage,
            name::VRAM_USAGE,
            adapter,
            &mut used,
        )?;
        Ok(used)
    }

    fn overdrive_caps(&self, adapter: i32) -> Result<OverdriveCaps, HwError> {
        let call = self
            .exports
            .overdrive_caps
            .ok_or_else(|| missing(name::OVERDRIVE_CAPS))?;
        let mut caps = OverdriveCaps::default();
        // SAFETY: the context is open; the three answers are single out
        // parameters, as the source declares them.
        let status = GATE.pass(|| unsafe {
            call(
                self.context,
                adapter,
                &raw mut caps.supported,
                &raw mut caps.enabled,
                &raw mut caps.version,
            )
        });
        check(name::OVERDRIVE_CAPS, status).map(|()| caps)
    }

    fn od6_capabilities(&self, adapter: i32) -> Result<i32, HwError> {
        let mut raw = RawOd6Capabilities::default();
        self.fill(
            self.exports.od6_capabilities,
            name::OD6_CAPABILITIES,
            adapter,
            &mut raw,
        )?;
        Ok(raw.capabilities)
    }

    fn od5_parameters(&self, adapter: i32) -> Result<Od5Parameters, HwError> {
        let mut raw = RawOdParameters::default();
        self.fill(
            self.exports.od5_parameters,
            name::OD5_PARAMETERS,
            adapter,
            &mut raw,
        )?;
        let range = |raw: RawRange| Range {
            min: raw.min,
            max: raw.max,
            step: raw.step,
        };
        Ok(Od5Parameters {
            performance_levels: raw.number_of_performance_levels,
            activity_reporting: raw.activity_reporting_supported,
            discrete_levels: raw.discrete_performance_levels,
            engine_clock: range(raw.engine_clock),
            memory_clock: range(raw.memory_clock),
            vddc: range(raw.vddc),
        })
    }

    fn od5_temperature(&self, adapter: i32, controller: i32) -> Result<i32, HwError> {
        // The size left nought, as the porting source leaves it.
        let mut raw = RawTemperature::default();
        self.fill_by(
            self.exports.od5_temperature,
            name::OD5_TEMPERATURE,
            (adapter, controller),
            &mut raw,
        )?;
        Ok(raw.temperature)
    }

    fn od5_fan_speed(
        &self,
        adapter: i32,
        controller: i32,
        unit: SpeedType,
    ) -> Result<i32, HwError> {
        let mut raw = RawFanSpeedValue {
            speed_type: unit.code(),
            ..RawFanSpeedValue::default()
        };
        self.fill_by(
            self.exports.od5_fan_speed,
            name::OD5_FAN_SPEED,
            (adapter, controller),
            &mut raw,
        )?;
        Ok(raw.fan_speed)
    }

    fn od5_fan_speed_info(&self, adapter: i32, controller: i32) -> Result<FanSpeedInfo, HwError> {
        let mut raw = RawFanSpeedInfo::default();
        self.fill_by(
            self.exports.od5_fan_speed_info,
            name::OD5_FAN_SPEED_INFO,
            (adapter, controller),
            &mut raw,
        )?;
        Ok(FanSpeedInfo {
            flags: raw.flags,
            min_percent: raw.min_percent,
            max_percent: raw.max_percent,
            min_rpm: raw.min_rpm,
            max_rpm: raw.max_rpm,
        })
    }

    fn od5_activity(&self, adapter: i32) -> Result<Activity, HwError> {
        let mut raw = RawActivity::default();
        self.fill(
            self.exports.od5_activity,
            name::OD5_ACTIVITY,
            adapter,
            &mut raw,
        )?;
        Ok(Activity {
            engine_clock: raw.engine_clock,
            memory_clock: raw.memory_clock,
            vddc: raw.vddc,
            activity_percent: raw.activity_percent,
            performance_level: raw.current_performance_level,
            bus_speed: raw.current_bus_speed,
            bus_lanes: raw.current_bus_lanes,
            max_bus_lanes: raw.maximum_bus_lanes,
        })
    }

    fn od6_power(&self, adapter: i32, kind: PowerKind) -> Result<i32, HwError> {
        let mut power = 0;
        self.fill_by(
            self.exports.od6_power,
            name::OD6_POWER,
            (adapter, kind.code()),
            &mut power,
        )?;
        Ok(power)
    }

    fn odn_temperature(&self, adapter: i32, kind: OdnTemperature) -> Result<i32, HwError> {
        let mut temperature = 0;
        self.fill_by(
            self.exports.odn_temperature,
            name::ODN_TEMPERATURE,
            (adapter, kind.code()),
            &mut temperature,
        )?;
        Ok(temperature)
    }

    fn odn_performance(&self, adapter: i32) -> Result<OdnPerformance, HwError> {
        let mut raw = RawOdnPerformance::default();
        self.fill(
            self.exports.odn_performance,
            name::ODN_PERFORMANCE,
            adapter,
            &mut raw,
        )?;
        Ok(OdnPerformance { values: raw.values })
    }

    fn od8_log(&self, adapter: i32) -> Result<Vec<SensorData>, HwError> {
        let mut raw = RawLogDataOutput {
            size: 0,
            sensors: [RawSensorData::default(); LOG_SENSORS],
        };
        self.fill(self.exports.od8_log, name::OD8_LOG, adapter, &mut raw)?;
        Ok(raw
            .sensors
            .iter()
            .map(|sensor| SensorData {
                supported: sensor.supported != 0,
                value: sensor.value,
            })
            .collect())
    }
}

/// Whether `size` bytes from `address` are memory this process may read just
/// now: every byte of them committed, with a protection that lets them be
/// read - no guard page, no page that refuses all access (decided
/// on 2026-11-14). Asked of Windows' bookkeeping of
/// the address space (`VirtualQuery`), never of the memory itself; one region
/// after another, where the bytes span more than one.
///
/// It narrows the gap and does not close it: the driver could still unmap the
/// memory between this answer and the read that follows.
fn readable(address: usize, size: usize) -> bool {
    use windows::Win32::System::Memory::{
        MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE,
        PAGE_EXECUTE_WRITECOPY, PAGE_GUARD, PAGE_NOACCESS, PAGE_READONLY, PAGE_READWRITE,
        PAGE_WRITECOPY, VirtualQuery,
    };

    let reading = PAGE_READONLY.0
        | PAGE_READWRITE.0
        | PAGE_WRITECOPY.0
        | PAGE_EXECUTE_READ.0
        | PAGE_EXECUTE_READWRITE.0
        | PAGE_EXECUTE_WRITECOPY.0;
    let Some(end) = address.checked_add(size) else {
        return false;
    };
    let mut at = address;
    while at < end {
        let mut region = MEMORY_BASIC_INFORMATION::default();
        // SAFETY: the call reads the bookkeeping of this process's address
        // space, never the memory at `at`, and writes one
        // `MEMORY_BASIC_INFORMATION` into `region`, a local of the size it is
        // given.
        let written = unsafe {
            VirtualQuery(
                Some(at as *const c_void),
                &raw mut region,
                size_of::<MEMORY_BASIC_INFORMATION>(),
            )
        };
        if written == 0 || region.State != MEM_COMMIT {
            return false;
        }
        let protection = region.Protect.0;
        if protection & (PAGE_GUARD.0 | PAGE_NOACCESS.0) != 0 || protection & reading == 0 {
            return false;
        }
        // On to the region after this one, where the bytes go on there.
        match (region.BaseAddress as usize).checked_add(region.RegionSize) {
            Some(next) if next > at => at = next,
            _ => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A string that fills its buffer has no terminator, and still reads.
    #[test]
    fn a_name_without_a_terminator_is_still_read() {
        let full = [b'A'; MAX_PATH];
        assert_eq!(text_of(&full).len(), MAX_PATH);
        let mut named = [0u8; MAX_PATH];
        named[..18].copy_from_slice(b"AMD Radeon RX 6800");
        assert_eq!(text_of(&named), "AMD Radeon RX 6800");
    }

    /// An address the library did not hand out is not read: the one read
    /// of raw memory in this file reads only what a started log answered.
    #[test]
    fn an_address_nobody_handed_out_is_not_read() {
        // A library value without the library: no export is ever called,
        // the context is never used.
        static NONE: Exports = Exports {
            create: None,
            destroy: None,
            count: None,
            infos: None,
            active: None,
            adapter_id: None,
            gcn_info: None,
            device_create: None,
            device_destroy: None,
            log_support: None,
            log_start: None,
            log_stop: None,
            memory_info: None,
            vram_usage: None,
            overdrive_caps: None,
            od6_capabilities: None,
            od5_parameters: None,
            od5_temperature: None,
            od5_fan_speed: None,
            od5_fan_speed_info: None,
            od5_activity: None,
            od6_power: None,
            odn_temperature: None,
            odn_performance: None,
            od8_log: None,
        };
        let library = Library {
            exports: &NONE,
            context: std::ptr::null_mut(),
            logs: Mutex::new(Vec::new()),
        };
        assert_eq!(library.log_read(LogAddress(0x1000)), None);
        // And a missing export is named, not called.
        let refused = library.od5_temperature(0, 0).expect_err("not exported");
        assert!(
            refused
                .to_string()
                .contains("ADL2_Overdrive5_Temperature_Get"),
            "{refused}"
        );
        // `log_stop` forgets the log even where the export is missing.
        library.logs.lock().unwrap().push((7, 0x2000));
        assert!(library.log_stop(0, 7).is_err());
        assert_eq!(library.log_read(LogAddress(0x2000)), None);
    }

    /// Three pages of this process's own, reserved, the first two committed
    /// for reading and writing, the third left reserved - so that what lies
    /// after the two is known, whatever else the tests allocate meanwhile.
    /// Released when dropped.
    struct Pages(*mut c_void);

    impl Pages {
        const PAGE: usize = 4096;

        fn new() -> Self {
            use windows::Win32::System::Memory::{
                MEM_COMMIT, MEM_RESERVE, PAGE_NOACCESS, PAGE_READWRITE, VirtualAlloc,
            };

            // SAFETY: asks for three fresh pages anywhere in this process;
            // nothing that is there is touched.
            let base = unsafe { VirtualAlloc(None, 3 * Self::PAGE, MEM_RESERVE, PAGE_NOACCESS) };
            assert!(!base.is_null(), "reserved");
            // SAFETY: commits the first two of the pages just reserved.
            let committed = unsafe {
                VirtualAlloc(
                    Some(base.cast_const()),
                    2 * Self::PAGE,
                    MEM_COMMIT,
                    PAGE_READWRITE,
                )
            };
            assert_eq!(committed, base, "committed");
            Self(base)
        }

        fn at(&self, offset: usize) -> usize {
            self.0 as usize + offset
        }

        /// The two committed pages given back, the reservation kept - so
        /// that nobody else is handed the addresses meanwhile.
        fn decommit(&self) {
            use windows::Win32::System::Memory::{MEM_DECOMMIT, VirtualFree};

            // SAFETY: the two pages were committed by `new` and nothing
            // refers to them any more.
            unsafe { VirtualFree(self.0, 2 * Self::PAGE, MEM_DECOMMIT) }.expect("decommitted");
        }
    }

    impl Drop for Pages {
        fn drop(&mut self) {
            use windows::Win32::System::Memory::{MEM_RELEASE, VirtualFree};

            // SAFETY: the reservation was made by `new` and is released
            // once, here, with nothing referring to it.
            let _ = unsafe { VirtualFree(self.0, 0, MEM_RELEASE) };
        }
    }

    /// Memory committed for reading is readable, across the pages of
    /// one region too; memory only reserved, refusing all access, given back,
    /// or ending before the bytes asked for is not.
    #[test]
    fn only_memory_committed_and_readable_is_read() {
        use windows::Win32::System::Memory::{
            PAGE_NOACCESS, PAGE_PROTECTION_FLAGS, PAGE_READONLY, VirtualProtect,
        };

        let page = Pages::PAGE;
        let pages = Pages::new();
        let log = size_of::<RawLogData>();
        assert!(log < page, "a log fits a page: {log}");

        assert!(readable(pages.at(0), log));
        assert!(readable(pages.at(page - 8), 16), "across the two pages");
        assert!(
            !readable(pages.at(2 * page - 8), 16),
            "past the committed pages into the reserved one"
        );
        assert!(!readable(pages.at(2 * page), 8), "reserved only");
        assert!(!readable(usize::MAX - 4, 16), "past the end of everything");

        let mut before = PAGE_PROTECTION_FLAGS::default();
        // SAFETY: the second page is one of this test's own, committed, and
        // nothing reads it while it refuses access.
        unsafe {
            VirtualProtect(
                pages.at(page) as *const c_void,
                page,
                PAGE_NOACCESS,
                &raw mut before,
            )
        }
        .expect("protected");
        assert!(!readable(pages.at(page), 8), "refusing all access");
        assert!(!readable(pages.at(page - 8), 16), "and so not across it");
        // SAFETY: as above; readable again, for reading only.
        unsafe {
            VirtualProtect(
                pages.at(page) as *const c_void,
                page,
                PAGE_READONLY,
                &raw mut before,
            )
        }
        .expect("protected");
        assert!(readable(pages.at(page), 8), "for reading only");

        pages.decommit();
        assert!(!readable(pages.at(0), log), "given back");
    }

    /// A started log whose memory is committed is read as it stands;
    /// once that memory is given back, the same log is no answer - and no
    /// read of memory that is not there.
    #[test]
    fn a_log_whose_memory_was_given_back_is_no_answer() {
        static NONE: Exports = Exports {
            create: None,
            destroy: None,
            count: None,
            infos: None,
            active: None,
            adapter_id: None,
            gcn_info: None,
            device_create: None,
            device_destroy: None,
            log_support: None,
            log_start: None,
            log_stop: None,
            memory_info: None,
            vram_usage: None,
            overdrive_caps: None,
            od6_capabilities: None,
            od5_parameters: None,
            od5_temperature: None,
            od5_fan_speed: None,
            od5_fan_speed_info: None,
            od5_activity: None,
            od6_power: None,
            odn_temperature: None,
            odn_performance: None,
            od8_log: None,
        };
        let pages = Pages::new();
        let mut values = [0u32; LOG_SENSORS * 2];
        values[0] = 7;
        values[1] = 65;
        let written = RawLogData {
            version: 1,
            active_sample_rate: 500,
            last_updated: 42,
            values,
            reserved: [0; 256],
        };
        // SAFETY: the first page is committed for writing and holds a log.
        unsafe { (pages.at(0) as *mut RawLogData).write_unaligned(written) };
        let address = LogAddress(pages.at(0) as u64);
        let library = Library {
            exports: &NONE,
            context: std::ptr::null_mut(),
            logs: Mutex::new(vec![(7, address.0)]),
        };

        let sample = library.log_read(address).expect("read as it stands");
        assert_eq!(sample.sample_rate, 500);
        assert_eq!(sample.last_updated, 42);
        assert_eq!(&sample.values[..2], &[7, 65]);

        pages.decommit();
        assert_eq!(library.log_read(address), None);
    }
}
