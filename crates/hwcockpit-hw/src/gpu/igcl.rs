// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
//
// Source:  LibreHardwareMonitor, commit dc51e75bd97b15ce17ded0885e67bad47be0765b
//          LibreHardwareMonitorLib/Interop/IntelGcl.cs
//            - constants, lines 9-17; data types, lines 26-41; the integrated
//              flag, lines 54-59; units, lines 142-160
//            - the calls and how they are made, lines 171-212
//            - Initialize() and GetDeviceHandles(), lines 225-289
//            - the structures, lines 318-536
//          LibreHardwareMonitorLib/Hardware/Gpu/IntelIntegratedGpu.cs
//            - lines 46-63 and 188-230: which telemetry is read, and how a
//              value is taken out of its union
//            - FindIgclHandle(), lines 232-263: the integrated adapter
// Intel's own header for this library is under a licence of its own and is
// not used here (`docs/08-legal/licences.md`); everything below is as
// LibreHardwareMonitor declares it.
//
//! Intel's Graphics Control Library, for clock, temperature and voltage
//! (ADR-0024).
//!
//! `ControlLib.dll` comes with Intel's graphics driver and lives in
//! System32. It is loaded at run time and only from there: without it - no
//! Intel driver, an older one - the three readings it gives are missing and
//! nothing else is (AGENTS.md, rule 8).
//!
//! Only reading: `ctlInit`, `ctlEnumerateDevices`, `ctlGetDeviceProperties`,
//! `ctlPowerTelemetryGet` and `ctlClose`. The library can set frequencies and
//! fan speeds as well; none of that is declared here.
//!
//! # The telemetry structure
//!
//! Declared as LibreHardwareMonitor marshals it, and so of the size it hands
//! the library - the size known to be accepted. Only the fields before the
//! first run of flags are read: LibreHardwareMonitor's `bool` becomes four
//! bytes when marshalled, and from that run on its layout is its own rather
//! than the library's. It reads nothing past it either.

use std::ffi::c_void;

use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::core::{PCSTR, w};

use crate::HwError;

/// `CTL_RESULT_SUCCESS`.
const SUCCESS: i32 = 0;

/// `CTL_IMPL_VERSION`: major 1, minor 1.
const IMPLEMENTED_VERSION: u32 = (1 << 16) | 1;

/// `CTL_INIT_FLAG_USE_LEVEL_ZERO`, which the telemetry needs.
const USE_LEVEL_ZERO: u32 = 1;

/// `CTL_DEVICE_TYPE_GRAPHICS`.
const DEVICE_TYPE_GRAPHICS: i32 = 1;

/// `CTL_ADAPTER_PROPERTIES_FLAG_INTEGRATED`.
const ADAPTER_INTEGRATED: u32 = 1;

/// `MAX_DEVICES`: more handles than this are not asked for.
const MAX_DEVICES: u32 = 64;

/// `CTL_UNITS_VOLTAGE_MILLIVOLTS`; volts are `CTL_UNITS_VOLTAGE_VOLTS`.
const UNITS_MILLIVOLTS: i32 = 13;

type Handle = *mut c_void;

#[repr(C)]
#[derive(Default)]
struct ApplicationId {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

#[repr(C)]
#[derive(Default)]
struct InitArgs {
    size: u32,
    version: u8,
    app_version: u32,
    flags: u32,
    supported_version: u32,
    application_uid: ApplicationId,
}

#[repr(C)]
#[derive(Default)]
struct FirmwareVersion {
    major: u64,
    minor: u64,
    build: u64,
}

#[repr(C)]
#[derive(Default)]
struct AdapterBdf {
    bus: u8,
    device: u8,
    function: u8,
}

#[repr(C)]
struct DeviceProperties {
    size: u32,
    version: u8,
    device_id: *mut c_void,
    device_id_size: u32,
    device_type: i32,
    supported_subfunction_flags: u32,
    driver_version: u64,
    firmware_version: FirmwareVersion,
    pci_vendor_id: u32,
    pci_device_id: u32,
    rev_id: u32,
    num_eus_per_sub_slice: u32,
    num_sub_slices_per_slice: u32,
    num_slices: u32,
    name: [u8; 100],
    graphics_adapter_properties: u32,
    frequency: u32,
    pci_subsys_id: u16,
    pci_subsys_vendor_id: u16,
    adapter_bdf: AdapterBdf,
    num_xe_cores: u32,
    reserved: [u8; 112],
}

/// `ctl_oc_telemetry_item_t`: whether a value is there, and the value.
#[repr(C)]
#[derive(Clone, Copy)]
struct Item {
    supported: i32,
    units: i32,
    kind: i32,
    value: u64,
}

/// `ctl_power_telemetry_t` up to the first run of flags, and the rest of it
/// as bytes (see the module comment).
#[repr(C)]
struct PowerTelemetry {
    size: u32,
    version: u8,
    time_stamp: Item,
    gpu_energy_counter: Item,
    gpu_voltage: Item,
    gpu_current_clock_frequency: Item,
    gpu_current_temperature: Item,
    global_activity_counter: Item,
    render_compute_activity_counter: Item,
    media_activity_counter: Item,
    rest: [u8; TELEMETRY_SIZE - 200],
}

/// The size LibreHardwareMonitor's declaration marshals to.
const TELEMETRY_SIZE: usize = 1056;

const _: () = assert!(size_of::<PowerTelemetry>() == TELEMETRY_SIZE);
const _: () = assert!(size_of::<Item>() == 24);
const _: () = assert!(size_of::<DeviceProperties>() == 320);

type FnInit = unsafe extern "C" fn(*mut InitArgs, *mut Handle) -> i32;
type FnEnumerate = unsafe extern "C" fn(Handle, *mut u32, *mut Handle) -> i32;
type FnProperties = unsafe extern "C" fn(Handle, *mut DeviceProperties) -> i32;
type FnTelemetry = unsafe extern "C" fn(Handle, *mut PowerTelemetry) -> i32;
type FnClose = unsafe extern "C" fn(Handle) -> i32;

/// Which of the three readings an adapter gives.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Supported {
    /// The clock of its cores.
    pub clock: bool,
    /// Its temperature.
    pub temperature: bool,
    /// Its voltage.
    pub voltage: bool,
}

/// One reading of the three; `None` where the adapter gave none.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Telemetry {
    /// Megahertz.
    pub clock_mhz: Option<f64>,
    /// Degrees Celsius.
    pub temperature_celsius: Option<f64>,
    /// Volts.
    pub voltage: Option<f64>,
}

/// `ControlLib.dll`, loaded - and never freed, as `nvapi64.dll` and
/// `atiadlxx.dll` are not (`gpu/nvapi.rs`, `gpu/amd/library.rs`).
///
/// `ctlInit` may start threads of the library's own (its Level Zero path among
/// them), and `ctlClose` is not documented to end them. Freeing the module
/// after it pulled the code out from under whatever it left running; kept
/// loaded, the worst a second `find` costs is a reference count.
struct Loaded(HMODULE);

/// The library, initialised, with the integrated adapter it found.
pub struct Library {
    api: Handle,
    adapter: Handle,
    close: FnClose,
    telemetry: FnTelemetry,
    supported: Supported,
    /// The module the functions above live in, which stays loaded.
    _module: Loaded,
}

// SAFETY: the two handles are values the library hands out to be passed back,
// naming the library's own state and nothing of the thread that called
// `ctlInit`: every call takes its handle as its whole context, as the porting
// source declares them (`IntelGcl.cs`, lines 171-212), and none asks for the
// thread it was opened on. The function pointers point into a module that is
// never freed (`Loaded`), and nothing of this crate's is handed to the library
// to keep - `ctlInit`'s arguments are values, filled during the call. Moving
// the value hands all of it over at once; it is not `Sync`, so no two threads
// call into it together.
unsafe impl Send for Library {}

impl std::fmt::Debug for Library {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("igcl::Library")
            .field("supported", &self.supported)
            .finish_non_exhaustive()
    }
}

/// Looks a function up in the library.
macro_rules! resolve {
    ($module:expr, $name:literal, $ty:ty) => {{
        // SAFETY: `$module` is a module handle from LoadLibraryExW that is
        // still loaded; the name is a null terminated literal.
        let address = unsafe { GetProcAddress($module, PCSTR(concat!($name, "\0").as_ptr())) };
        match address {
            // SAFETY: the library exports this symbol with the signature
            // LibreHardwareMonitor declares for it (see the header of this
            // file); the transmute only changes the pointer's type.
            Some(ptr) => unsafe {
                std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(ptr)
            },
            None => {
                return Err(HwError::Unsupported(format!(
                    "ControlLib.dll has no {}",
                    $name
                )));
            }
        }
    }};
}

impl Library {
    /// Loads the library and finds the integrated adapter whose PCI device
    /// is `device_id`.
    ///
    /// `Ok(None)` where there is nothing to read: no library, no such
    /// adapter, or one that reports none of the three values.
    ///
    /// # Errors
    ///
    /// [`HwError::Unsupported`] when the library is there but does not export
    /// one of the five functions read through it.
    pub fn open(device_id: u16) -> Result<Option<Self>, HwError> {
        // SAFETY: the name is a null terminated literal. Loading only from
        // System32 keeps a planted DLL next to HardwareCockpit's binary out of the
        // picture
        // (threat T7 in the security model).
        let Ok(module) =
            (unsafe { LoadLibraryExW(w!("ControlLib.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) })
        else {
            return Ok(None);
        };
        // Whichever way `start` leaves, the module stays loaded ([`Loaded`]).
        Self::start(Loaded(module), device_id)
    }

    fn start(loaded: Loaded, device_id: u16) -> Result<Option<Self>, HwError> {
        let module = loaded.0;
        let init = resolve!(module, "ctlInit", FnInit);
        let enumerate = resolve!(module, "ctlEnumerateDevices", FnEnumerate);
        let properties = resolve!(module, "ctlGetDeviceProperties", FnProperties);
        let telemetry = resolve!(module, "ctlPowerTelemetryGet", FnTelemetry);
        let close = resolve!(module, "ctlClose", FnClose);

        let mut args = InitArgs {
            size: struct_size::<InitArgs>(),
            version: 0,
            app_version: IMPLEMENTED_VERSION,
            flags: USE_LEVEL_ZERO,
            ..InitArgs::default()
        };
        let mut api: Handle = std::ptr::null_mut();
        // SAFETY: both pointers are to live, writable values of the types the
        // function expects; it fills in the handle.
        let result = unsafe { init(&raw mut args, &raw mut api) };
        if result != SUCCESS || api.is_null() {
            return Ok(None);
        }

        let adapter = find(api, enumerate, properties, device_id);
        let Some(adapter) = adapter else {
            // SAFETY: `api` came from ctlInit and is closed exactly once.
            let _ = unsafe { close(api) };
            return Ok(None);
        };

        let mut library = Self {
            api,
            adapter,
            close,
            telemetry,
            supported: Supported::default(),
            _module: loaded,
        };
        let Some(first) = library.raw() else {
            return Ok(None);
        };
        library.supported = Supported {
            clock: first.gpu_current_clock_frequency.supported != 0,
            temperature: first.gpu_current_temperature.supported != 0,
            voltage: first.gpu_voltage.supported != 0,
        };
        if library.supported == Supported::default() {
            return Ok(None);
        }
        Ok(Some(library))
    }

    /// Which of the three readings this adapter gives.
    #[must_use]
    pub fn supported(&self) -> Supported {
        self.supported
    }

    /// Reads the three values now.
    ///
    /// All of them `None` when the library does not answer - which is what
    /// `IntelIntegratedGpu.Update()` does too (lines 124-127).
    #[must_use]
    pub fn read(&self) -> Telemetry {
        let Some(raw) = self.raw() else {
            return Telemetry::default();
        };
        Telemetry {
            clock_mhz: value(raw.gpu_current_clock_frequency),
            temperature_celsius: value(raw.gpu_current_temperature),
            voltage: value(raw.gpu_voltage).map(|volts| {
                if raw.gpu_voltage.units == UNITS_MILLIVOLTS {
                    volts / 1000.0
                } else {
                    volts
                }
            }),
        }
    }

    fn raw(&self) -> Option<PowerTelemetry> {
        let mut telemetry = PowerTelemetry {
            size: struct_size::<PowerTelemetry>(),
            version: 1,
            time_stamp: EMPTY,
            gpu_energy_counter: EMPTY,
            gpu_voltage: EMPTY,
            gpu_current_clock_frequency: EMPTY,
            gpu_current_temperature: EMPTY,
            global_activity_counter: EMPTY,
            render_compute_activity_counter: EMPTY,
            media_activity_counter: EMPTY,
            rest: [0; TELEMETRY_SIZE - 200],
        };
        // SAFETY: the adapter handle came from ctlEnumerateDevices of the API
        // handle that is still open; the structure is live, writable and
        // says its own size, which is at least what the library writes.
        let result = unsafe { (self.telemetry)(self.adapter, &raw mut telemetry) };
        (result == SUCCESS).then_some(telemetry)
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        // SAFETY: the API handle came from ctlInit and is closed exactly
        // once; the module it lives in stays loaded, so the function is
        // there to call.
        let _ = unsafe { (self.close)(self.api) };
    }
}

const EMPTY: Item = Item {
    supported: 0,
    units: 0,
    kind: 0,
    value: 0,
};

/// The size of a structure, as the library wants it in its first field.
fn struct_size<T>() -> u32 {
    u32::try_from(size_of::<T>()).unwrap_or(u32::MAX)
}

/// The integrated graphics adapter of the given PCI device, if the library
/// knows one.
fn find(
    api: Handle,
    enumerate: FnEnumerate,
    properties: FnProperties,
    device_id: u16,
) -> Option<Handle> {
    let mut count: u32 = 0;
    // SAFETY: asking for the count only - a null list with a writable count.
    let result = unsafe { enumerate(api, &raw mut count, std::ptr::null_mut()) };
    if result != SUCCESS || count == 0 {
        return None;
    }
    let mut count = count.min(MAX_DEVICES);
    let mut handles: Vec<Handle> = vec![std::ptr::null_mut(); count as usize];
    // SAFETY: `handles` has room for `count` handles, the number passed.
    let result = unsafe { enumerate(api, &raw mut count, handles.as_mut_ptr()) };
    if result != SUCCESS {
        return None;
    }
    handles.truncate(count as usize);

    handles.into_iter().find(|&handle| {
        let mut described = DeviceProperties {
            size: struct_size::<DeviceProperties>(),
            version: 2,
            device_id: std::ptr::null_mut(),
            device_id_size: 0,
            device_type: 0,
            supported_subfunction_flags: 0,
            driver_version: 0,
            firmware_version: FirmwareVersion::default(),
            pci_vendor_id: 0,
            pci_device_id: 0,
            rev_id: 0,
            num_eus_per_sub_slice: 0,
            num_sub_slices_per_slice: 0,
            num_slices: 0,
            name: [0; 100],
            graphics_adapter_properties: 0,
            frequency: 0,
            pci_subsys_id: 0,
            pci_subsys_vendor_id: 0,
            adapter_bdf: AdapterBdf::default(),
            num_xe_cores: 0,
            reserved: [0; 112],
        };
        // SAFETY: the handle came from ctlEnumerateDevices just now; the
        // structure is live, writable and says its own size. No buffer is
        // offered for the device identifier, so none is written.
        let result = unsafe { properties(handle, &raw mut described) };
        result == SUCCESS
            && described.device_type == DEVICE_TYPE_GRAPHICS
            && described.graphics_adapter_properties & ADAPTER_INTEGRATED != 0
            && described.pci_device_id == u32::from(device_id)
    })
}

/// The number an item holds, as `GetTelemetryValue()` reads it (lines
/// 214-230); `None` where it holds none.
fn value(item: Item) -> Option<f64> {
    if item.supported == 0 {
        return None;
    }
    let bits = item.value;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_precision_loss,
        reason = "the union is read as the member its tag names, which is what these casts do"
    )]
    let number = match item.kind {
        0 => f64::from(bits as u8 as i8),
        1 => f64::from(bits as u8),
        2 => f64::from(bits as u16 as i16),
        3 => f64::from(bits as u16),
        4 => f64::from(bits as u32 as i32),
        5 => f64::from(bits as u32),
        6 => bits as i64 as f64,
        7 => bits as f64,
        8 => f64::from(f32::from_bits(bits as u32)),
        9 => f64::from_bits(bits),
        _ => return None,
    };
    number.is_finite().then_some(number)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: i32, value: u64) -> Item {
        Item {
            supported: 1,
            units: 0,
            kind,
            value,
        }
    }

    #[test]
    fn a_value_is_read_as_its_type() {
        assert_eq!(value(item(8, u64::from(800.0f32.to_bits()))), Some(800.0));
        assert_eq!(value(item(9, 42.5f64.to_bits())), Some(42.5));
        assert_eq!(value(item(5, 1200)), Some(1200.0));
        assert_eq!(
            value(item(4, u64::from((-5i32).cast_unsigned()))),
            Some(-5.0)
        );
        assert_eq!(value(item(10, 0)), None, "a string is no number");
        assert_eq!(
            value(Item {
                supported: 0,
                ..item(8, 0)
            }),
            None
        );
    }

    /// Where the item fields sit is where the library writes them.
    #[test]
    fn the_leading_fields_sit_where_the_library_writes_them() {
        assert_eq!(std::mem::offset_of!(PowerTelemetry, time_stamp), 8);
        assert_eq!(std::mem::offset_of!(PowerTelemetry, gpu_voltage), 56);
        assert_eq!(
            std::mem::offset_of!(PowerTelemetry, gpu_current_clock_frequency),
            80
        );
        assert_eq!(
            std::mem::offset_of!(PowerTelemetry, gpu_current_temperature),
            104
        );
        assert_eq!(std::mem::offset_of!(Item, value), 16);
        assert_eq!(std::mem::offset_of!(DeviceProperties, name), 88);
        assert_eq!(
            std::mem::offset_of!(DeviceProperties, graphics_adapter_properties),
            188
        );
    }
}
