// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
// Copyright (C) LibreHardwareMonitor and Contributors.
//
// Source:  LibreHardwareMonitor, commit dc51e75bd97b15ce17ded0885e67bad47be0765b
//          LibreHardwareMonitorLib/Hardware/D3DDisplayDevice.cs
//            - GetDeviceIdentifiers(), lines 19-36: the display adapters,
//              listed by their device interface (asked through `crate::pnp`)
//            - GetActualDeviceIdentifier(), lines 38-58: from the interface to
//              the device instance
//            - GetDeviceInfoByIdentifier(), lines 60-140: the adapter type,
//              the running time of every engine, and memory counted by
//              whether a segment is an aperture
//            - GetNodeEngineTypeString(), lines 142-170: what the engines are
//              called
//          LibreHardwareMonitorLib/Hardware/Gpu/IntelIntegratedGpu.cs
//            - Update(), lines 164-176: load as running time over elapsed time
// The interface itself is Microsoft's (`d3dkmthk.h`), called through the
// `windows` crate; the bit layout of `D3DKMT_ADAPTERTYPE`, the limits of
// `D3DKMT_ADAPTER_PERFDATACAPS` and the filter of `D3DKMT_ENUMADAPTERS3` are
// from its documentation on Microsoft Learn.
//
//! What Windows' graphics kernel says about an adapter (ADR-0024).
//!
//! D3DKMT is the interface the Task Manager and LibreHardwareMonitor read
//! graphics load from. It needs no driver of HardwareCockpit's and no elevation, and
//! it knows nothing of the vendor: every adapter with a WDDM driver answers
//! the same questions.
//!
//! - **Which adapters there are:** the device interfaces of class
//!   `GUID_DISPLAY_DEVICE_ARRIVAL`, one path each.
//! - **What an adapter is:** `D3DKMTQueryAdapterInfo` - software or not,
//!   integrated or not, which engines it has and what they are.
//! - **What it is doing:** `D3DKMTQueryStatistics` - the time each engine
//!   has spent running since the adapter started, and the memory resident in
//!   each segment. A load is the difference of two such times over the
//!   difference of the clocks they were read at; one reading alone is no load.
//! - **Where it throttles:** `KMTQAITYPE_ADAPTERPERFDATA_CAPS` - the
//!   temperature where the driver's throttling begins and the one before
//!   damage, where the driver states them (ADR-0215). [`Limits`].
//! - **Which compute-only adapters there are:** a neural processing unit has
//!   no display interface and is listed only by `D3DKMTEnumAdapters3` with
//!   `IncludeComputeOnly` set (ADR-0215). [`compute_adapters`].
//! - **Where it sits:** `KMTQAITYPE_ADAPTERADDRESS` - the PCI bus, device and
//!   function, of which the bus number tells two cards of one model apart
//!   (ADR-0228). [`Description::bus`].

use std::time::Instant;

use windows::Wdk::Graphics::Direct3D::{
    D3DKMT_ADAPTER_PERFDATACAPS, D3DKMT_ADAPTERADDRESS, D3DKMT_ADAPTERINFO, D3DKMT_ADAPTERTYPE,
    D3DKMT_CLOSEADAPTER, D3DKMT_ENUMADAPTERS3, D3DKMT_NODEMETADATA,
    D3DKMT_OPENADAPTERFROMDEVICENAME, D3DKMT_QUERY_DEVICE_IDS, D3DKMT_QUERYADAPTERINFO,
    D3DKMT_QUERYSTATISTICS, D3DKMT_QUERYSTATISTICS_ADAPTER, D3DKMT_QUERYSTATISTICS_NODE,
    D3DKMT_QUERYSTATISTICS_RESULT, D3DKMT_QUERYSTATISTICS_SEGMENT, D3DKMT_QUERYSTATISTICS_TYPE,
    D3DKMT_SEGMENTSIZEINFO, D3DKMTCloseAdapter, D3DKMTEnumAdapters3,
    D3DKMTOpenAdapterFromDeviceName, D3DKMTQueryAdapterInfo, D3DKMTQueryStatistics,
    DXGK_ENGINE_TYPE, DXGK_ENGINE_TYPE_3D, DXGK_ENGINE_TYPE_COPY, DXGK_ENGINE_TYPE_CRYPTO,
    DXGK_ENGINE_TYPE_OVERLAY, DXGK_ENGINE_TYPE_SCENE_ASSEMBLY, DXGK_ENGINE_TYPE_VIDEO_DECODE,
    DXGK_ENGINE_TYPE_VIDEO_ENCODE, DXGK_ENGINE_TYPE_VIDEO_PROCESSING, KMTQAITYPE_ADAPTERADDRESS,
    KMTQAITYPE_ADAPTERPERFDATA_CAPS, KMTQAITYPE_ADAPTERTYPE, KMTQAITYPE_GETSEGMENTSIZE,
    KMTQAITYPE_NODEMETADATA, KMTQAITYPE_PHYSICALADAPTERDEVICEIDS, KMTQUERYADAPTERINFOTYPE,
};
use windows::Win32::Devices::Display::GUID_DISPLAY_DEVICE_ARRIVAL;
use windows::Win32::Foundation::LUID;
use windows::core::PCWSTR;

use crate::HwError;

/// `D3DKMT_ADAPTERTYPE`: a device without hardware behind it, such as the
/// Microsoft Basic Render Driver (bit 2).
const SOFTWARE_DEVICE: u32 = 1 << 2;

/// `D3DKMT_ADAPTERTYPE`: the integrated one of a hybrid pair - the graphics
/// in the processor (bit 5).
const HYBRID_INTEGRATED: u32 = 1 << 5;

/// `D3DKMT_ADAPTERTYPE`: an adapter that computes and displays nothing, such
/// as a neural processing unit (bit 11).
const COMPUTE_ONLY: u32 = 1 << 11;

/// `D3DKMT_ENUMADAPTERS_FILTER`: `IncludeComputeOnly`, its first bit.
/// Display-only adapters stay out: an NVIDIA card is listed a second time as
/// one, with the same answers
/// (`docs/03-hardware/register-dumps/perfdata-gtx1650-2026-10-28.txt`).
const INCLUDE_COMPUTE_ONLY: u64 = 1;

/// The most adapters one enumeration hands out; the kernel writes no more
/// than it is given room for.
const MAX_ADAPTERS: u32 = 16;

/// A segment that is an aperture onto system memory rather than memory of
/// the adapter's own (`GetDeviceInfoByIdentifier()`, line 124).
const APERTURE: u32 = 1;

/// The most engines of one adapter asked about. The count is the driver's;
/// bounded, a driver that answers nonsense costs a short loop rather than an
/// allocation the process cannot survive.
const MAX_NODES: u32 = 64;

/// An answer of `D3DKMTQueryAdapterInfo`, tied to the one question it
/// answers.
///
/// The call takes a question and a buffer, and writes into the buffer
/// whatever structure the question's answer is. Which structure goes with
/// which question is said here, once for each, and
/// [`Opened::query_info`] asks the question its buffer's type names: a buffer
/// of the wrong type for a question does not build. The trait is this
/// module's own, so nothing outside it adds a pair.
trait AdapterInfo {
    /// The question whose answer this structure holds.
    const KIND: KMTQUERYADAPTERINFOTYPE;
}

impl AdapterInfo for D3DKMT_ADAPTERTYPE {
    const KIND: KMTQUERYADAPTERINFOTYPE = KMTQAITYPE_ADAPTERTYPE;
}

impl AdapterInfo for D3DKMT_SEGMENTSIZEINFO {
    const KIND: KMTQUERYADAPTERINFOTYPE = KMTQAITYPE_GETSEGMENTSIZE;
}

impl AdapterInfo for D3DKMT_QUERY_DEVICE_IDS {
    const KIND: KMTQUERYADAPTERINFOTYPE = KMTQAITYPE_PHYSICALADAPTERDEVICEIDS;
}

impl AdapterInfo for D3DKMT_NODEMETADATA {
    const KIND: KMTQUERYADAPTERINFOTYPE = KMTQAITYPE_NODEMETADATA;
}

impl AdapterInfo for D3DKMT_ADAPTER_PERFDATACAPS {
    const KIND: KMTQUERYADAPTERINFOTYPE = KMTQAITYPE_ADAPTERPERFDATA_CAPS;
}

impl AdapterInfo for D3DKMT_ADAPTERADDRESS {
    const KIND: KMTQUERYADAPTERINFOTYPE = KMTQAITYPE_ADAPTERADDRESS;
}

/// What an engine is, as the driver says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineKind {
    /// Drawing.
    ThreeD,
    /// Decoding video.
    VideoDecode,
    /// Encoding video.
    VideoEncode,
    /// Scaling and converting video.
    VideoProcessing,
    /// Assembling scenes.
    SceneAssembly,
    /// Copying memory.
    Copy,
    /// Overlays.
    Overlay,
    /// Encryption.
    Crypto,
    /// Something else, and what the driver calls it - often nothing.
    Other(String),
}

impl EngineKind {
    /// What it is called: the words of the engine types in
    /// `GetNodeEngineTypeString()`, without the `D3D` in front of every one.
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Self::ThreeD => "3D",
            Self::VideoDecode => "Video Decode",
            Self::VideoEncode => "Video Encode",
            Self::VideoProcessing => "Video Processing",
            Self::SceneAssembly => "Scene Assembly",
            Self::Copy => "Copy",
            Self::Overlay => "Overlay",
            Self::Crypto => "Crypto",
            Self::Other(name) => name,
        }
    }

    fn of(kind: DXGK_ENGINE_TYPE, friendly: &[u16]) -> Self {
        match kind {
            DXGK_ENGINE_TYPE_3D => Self::ThreeD,
            DXGK_ENGINE_TYPE_VIDEO_DECODE => Self::VideoDecode,
            DXGK_ENGINE_TYPE_VIDEO_ENCODE => Self::VideoEncode,
            DXGK_ENGINE_TYPE_VIDEO_PROCESSING => Self::VideoProcessing,
            DXGK_ENGINE_TYPE_SCENE_ASSEMBLY => Self::SceneAssembly,
            DXGK_ENGINE_TYPE_COPY => Self::Copy,
            DXGK_ENGINE_TYPE_OVERLAY => Self::Overlay,
            DXGK_ENGINE_TYPE_CRYPTO => Self::Crypto,
            // `DXGK_ENGINE_TYPE_OTHER`, and anything newer than this build:
            // the name the driver gives it, which may be none at all.
            _ => {
                let name = friendly.split(|&c| c == 0).next().unwrap_or_default();
                Self::Other(String::from_utf16_lossy(name).trim().to_owned())
            }
        }
    }
}

/// One engine of an adapter, by the number the kernel counts it under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Engine {
    /// Its node number.
    pub node: u32,
    /// What it is.
    pub kind: EngineKind,
}

/// What an adapter is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Description {
    /// Its device interface, the path it is opened by.
    pub interface: String,
    /// Its device instance: `PCI\VEN_8086&DEV_7D55&…\…`.
    pub instance: String,
    /// The PCI vendor, where the instance names one.
    pub vendor_id: Option<u16>,
    /// The PCI device, where the instance names one.
    pub device_id: Option<u16>,
    /// The graphics in the processor, rather than a card of its own.
    pub integrated: bool,
    /// Its engines, in node order.
    pub engines: Vec<Engine>,
    /// Whether it has memory of its own rather than only a share of the
    /// system's.
    pub dedicated: bool,
    /// What its driver says of its temperatures (ADR-0215).
    pub limits: Limits,
    /// The PCI bus it sits on (`D3DKMT_ADAPTERADDRESS`, `BusNumber`), where
    /// the kernel answers - what tells two cards of one model apart, held
    /// against the bus the vendor's library names (ADR-0228).
    pub bus: Option<u32>,
}

/// One adapter of a vendor, as [`instances_of`] lists it: its device
/// instance and the PCI bus it sits on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Located {
    /// Its device instance: `PCI\VEN_10DE&DEV_….&SUBSYS_…\…`.
    pub instance: String,
    /// Its PCI bus, where the kernel answers ([`Description::bus`]).
    pub bus: Option<u32>,
}

impl Located {
    /// An adapter known by its instance alone.
    #[must_use]
    pub fn unplaced(instance: impl Into<String>) -> Self {
        Self {
            instance: instance.into(),
            bus: None,
        }
    }
}

/// Where an adapter's driver says it throttles and where damage begins
/// (`D3DKMT_ADAPTER_PERFDATACAPS`, ADR-0215).
///
/// Counted in tenths of a degree, as the kernel answers. A nought is "not
/// reported": the notebook's Arc graphics answer nought to both
/// (`docs/03-hardware/gpu-intel.md`, the section of the Core Ultra 7 155H),
/// the GTX 1650 830 and 920
/// (`docs/03-hardware/register-dumps/perfdata-gtx1650-2026-10-28.txt`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Limits {
    /// `TemperatureWarning`: where temperature based throttling begins.
    pub throttle_tenths: u32,
    /// `TemperatureMax`: the highest temperature before damage levels occur.
    pub highest_tenths: u32,
}

impl Limits {
    /// Where throttling begins, in degrees Celsius, where the driver says.
    #[must_use]
    pub fn throttle_celsius(&self) -> Option<f32> {
        celsius(self.throttle_tenths)
    }

    /// The temperature before damage, in degrees Celsius, where the driver
    /// says.
    #[must_use]
    pub fn highest_celsius(&self) -> Option<f32> {
        celsius(self.highest_tenths)
    }
}

/// Tenths of a degree as degrees; nought is none.
fn celsius(tenths: u32) -> Option<f32> {
    #[expect(
        clippy::cast_precision_loss,
        reason = "tenths of a degree, far inside the range an f32 holds exactly"
    )]
    (tenths > 0).then(|| tenths as f32 / 10.0)
}

/// A compute-only adapter: a neural processing unit (ADR-0215).
///
/// It has no device interface of class `GUID_DISPLAY_DEVICE_ARRIVAL`, so it
/// is known by the LUID the kernel gave it at this start - which lasts as
/// long as the adapter, and is all [`compute_statistics`] needs.
#[derive(Debug, Clone, PartialEq)]
pub struct Compute {
    luid: LUID,
    /// The PCI vendor, where the kernel says.
    pub vendor_id: Option<u16>,
    /// The PCI device, where the kernel says.
    pub device_id: Option<u16>,
    /// Its engines, in node order - on the notebook's NPU one, "Compute".
    pub engines: Vec<Engine>,
}

/// What an adapter is doing, at one moment.
#[derive(Debug, Clone, PartialEq)]
pub struct Statistics {
    /// When it was read.
    pub at: Instant,
    /// The running time of every engine since the adapter started, in 100
    /// nanosecond units, in node order.
    pub running: Vec<i64>,
    /// How much system memory the adapter may use, in bytes.
    pub shared_limit: u64,
    /// How much of it is resident now.
    pub shared_used: u64,
    /// How much memory of its own is resident now.
    pub dedicated_used: u64,
}

/// The display adapters of this machine, by device interface.
///
/// The Basic Render Driver is among them; [`describe`] says which that is.
/// How the list is asked for, and asked again where it grew in between, is
/// `crate::pnp::present`.
///
/// # Errors
///
/// Where the Plug and Play manager does not answer.
pub fn adapters() -> Result<Vec<String>, HwError> {
    crate::pnp::present(&GUID_DISPLAY_DEVICE_ARRIVAL)
}

/// Describes the adapter behind a device interface.
///
/// `Ok(None)` for a software device: there is no hardware behind it to
/// watch.
///
/// # Errors
///
/// [`HwError::Access`] when the adapter cannot be opened by its device name,
/// or when the kernel answers one of the queries for its type, its engines or
/// its memory segments with a failure status.
pub fn describe(interface: &str) -> Result<Option<Description>, HwError> {
    let adapter = Opened::open(interface)?;

    let mut kind = D3DKMT_ADAPTERTYPE::default();
    adapter.query_info(&mut kind)?;
    // SAFETY: the union is 32 bits wide in both of its readings, and the call
    // above filled it; reading it as the plain value is always defined.
    let bits = unsafe { kind.Anonymous.Value };
    if bits & SOFTWARE_DEVICE != 0 {
        return Ok(None);
    }

    let engines = adapter.engines()?;

    let mut sizes = D3DKMT_SEGMENTSIZEINFO::default();
    adapter.query_info(&mut sizes)?;

    let instance = instance_of(interface);
    let integrated = bits & HYBRID_INTEGRATED != 0;
    Ok(Some(Description {
        interface: interface.to_owned(),
        vendor_id: pci_id(&instance, "VEN_"),
        device_id: pci_id(&instance, "DEV_"),
        instance,
        integrated,
        engines,
        dedicated: has_memory_of_its_own(integrated, &sizes),
        limits: adapter.limits(),
        bus: adapter.bus(),
    }))
}

/// The compute-only adapters of this machine (ADR-0215).
///
/// Every one the kernel lists with `IncludeComputeOnly` and whose type says
/// compute-only; the graphics adapters the same call lists are left to
/// [`adapters`], and a software device is left out. Which of them is the
/// processor's NPU is the caller's to decide - a card in a compute mode
/// would be listed here as well.
///
/// # Errors
///
/// [`HwError::Access`] when the kernel refuses the enumeration - before
/// Windows 10 2004 it does not know it. An adapter that refuses a question
/// after it is left out.
pub fn compute_adapters() -> Result<Vec<Compute>, HwError> {
    Ok(enumerate()?
        .iter()
        .filter_map(|adapter| {
            let mut kind = D3DKMT_ADAPTERTYPE::default();
            adapter.query_info(&mut kind).ok()?;
            // SAFETY: as in `describe`.
            let bits = unsafe { kind.Anonymous.Value };
            if bits & COMPUTE_ONLY == 0 || bits & SOFTWARE_DEVICE != 0 {
                return None;
            }
            let mut ids = D3DKMT_QUERY_DEVICE_IDS::default();
            let ids = adapter.query_info(&mut ids).ok().map(|()| ids.DeviceIds);
            Some(Compute {
                luid: adapter.luid,
                vendor_id: ids.and_then(|ids| u16::try_from(ids.VendorID).ok()),
                device_id: ids.and_then(|ids| u16::try_from(ids.DeviceID).ok()),
                engines: adapter.engines().ok()?,
            })
        })
        .collect())
}

/// Reads the running time of a compute-only adapter's engines now; the
/// memory fields stay nought - an NPU's are not read.
///
/// # Errors
///
/// [`HwError::Access`] when the kernel answers a statistics query with a
/// failure status - the adapter is gone.
pub fn compute_statistics(adapter: &Compute) -> Result<Statistics, HwError> {
    let at = Instant::now();
    let running = adapter
        .engines
        .iter()
        .map(|engine| {
            let answer = query_statistics(adapter.luid, D3DKMT_QUERYSTATISTICS_NODE, |query| {
                query.Anonymous.QueryNode.NodeId = engine.node;
            })?;
            // SAFETY: a node query answers in the node member of the union.
            Ok(unsafe { answer.NodeInformation.GlobalInformation.RunningTime })
        })
        .collect::<Result<Vec<i64>, HwError>>()?;
    Ok(Statistics {
        at,
        running,
        shared_limit: 0,
        shared_used: 0,
        dedicated_used: 0,
    })
}

/// Every adapter `D3DKMTEnumAdapters3` lists with compute-only ones
/// included, each opened; closed again as they are dropped.
fn enumerate() -> Result<Vec<Opened>, HwError> {
    let mut list = vec![D3DKMT_ADAPTERINFO::default(); MAX_ADAPTERS as usize];
    let mut query = D3DKMT_ENUMADAPTERS3 {
        NumAdapters: MAX_ADAPTERS,
        pAdapters: list.as_mut_ptr(),
        ..Default::default()
    };
    query.Filter.Value = INCLUDE_COMPUTE_ONLY;
    // SAFETY: `pAdapters` points at `NumAdapters` writable entries, which
    // outlive the call; the kernel writes at most that many, and the count.
    let status = unsafe { D3DKMTEnumAdapters3(&raw mut query) };
    if status.is_err() {
        return Err(HwError::Access(format!(
            "D3DKMTEnumAdapters3: 0x{:08X}",
            status.0
        )));
    }
    list.truncate(query.NumAdapters.min(MAX_ADAPTERS) as usize);
    Ok(list
        .into_iter()
        .map(|adapter| Opened {
            handle: adapter.hAdapter,
            luid: adapter.AdapterLuid,
        })
        .collect())
}

/// Whether an adapter has memory of its own.
///
/// For the graphics in a processor as `IntelIntegratedGpu` decides it (lines
/// 70-73): by `DedicatedSystemMemorySize`, which `D3DDisplayDevice.cs` calls
/// its dedicated limit (line 113); the video memory such an adapter reports
/// is not memory on a card.
///
/// For a card on the bus by its video memory as well, `DedicatedVideoMemorySize`
/// (`D3DDisplayDevice.cs`, line 112) - the memory soldered onto it. Without
/// that, the test machine's GeForce GT 1030 was described as having none
/// (`probe-nvapi`, 2026-10-17; ADR-0161).
fn has_memory_of_its_own(integrated: bool, sizes: &D3DKMT_SEGMENTSIZEINFO) -> bool {
    sizes.DedicatedSystemMemorySize > 0 || (!integrated && sizes.DedicatedVideoMemorySize > 0)
}

/// Reads what the adapter is doing now.
///
/// # Errors
///
/// [`HwError::Access`] when the adapter cannot be opened by its device name,
/// or when the kernel answers one of the statistics queries for the adapter,
/// its engines or its memory segments with a failure status.
pub fn statistics(interface: &str) -> Result<Statistics, HwError> {
    let adapter = Opened::open(interface)?;
    let at = Instant::now();

    let totals = adapter.statistics(D3DKMT_QUERYSTATISTICS_ADAPTER, |_| {})?;
    // SAFETY: an adapter query answers in the adapter member of the union.
    let (node_count, segment_count) = unsafe {
        let information = totals.AdapterInformation;
        (information.NodeCount.min(MAX_NODES), information.NbSegments)
    };

    let mut running = Vec::with_capacity(node_count as usize);
    for node in 0..node_count {
        let answer = adapter.statistics(D3DKMT_QUERYSTATISTICS_NODE, |query| {
            query.Anonymous.QueryNode.NodeId = node;
        })?;
        // SAFETY: a node query answers in the node member of the union.
        running.push(unsafe { answer.NodeInformation.GlobalInformation.RunningTime });
    }

    let mut sizes = D3DKMT_SEGMENTSIZEINFO::default();
    adapter.query_info(&mut sizes)?;

    let (mut shared_used, mut dedicated_used) = (0u64, 0u64);
    for segment in 0..segment_count {
        let answer = adapter.statistics(D3DKMT_QUERYSTATISTICS_SEGMENT, |query| {
            query.Anonymous.QuerySegment.SegmentId = segment;
        })?;
        // SAFETY: a segment query answers in the segment member of the union.
        let (resident, aperture) = unsafe {
            let information = answer.SegmentInformation;
            (information.BytesResident, information.Aperture)
        };
        if aperture == APERTURE {
            shared_used = shared_used.saturating_add(resident);
        } else {
            dedicated_used = dedicated_used.saturating_add(resident);
        }
    }

    Ok(Statistics {
        at,
        running,
        shared_limit: sizes.SharedSystemMemorySize,
        shared_used,
        dedicated_used,
    })
}

/// How busy an engine was between two readings, in percent.
///
/// `None` where the two cannot be compared: the engine is missing from one
/// of them, or no time passed. A counter that went backwards - the adapter
/// was reset - is no load either.
#[must_use]
pub fn load(before: &Statistics, after: &Statistics, node: usize) -> Option<f32> {
    let (Some(&then), Some(&now)) = (before.running.get(node), after.running.get(node)) else {
        return None;
    };
    // 100 nanosecond units, the unit the running time is counted in.
    let elapsed = after.at.checked_duration_since(before.at)?.as_nanos() / 100;
    if elapsed == 0 || now < then {
        return None;
    }
    #[expect(
        clippy::cast_precision_loss,
        reason = "a ratio of two counts well inside the range an f64 holds exactly enough"
    )]
    let share = (now - then) as f64 / elapsed as f64;
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a percentage, clamped to 0..=100 before it is narrowed"
    )]
    Some((share * 100.0).clamp(0.0, 100.0) as f32)
}

/// Every adapter of one PCI vendor, as device instance paths with the bus
/// each sits on.
///
/// For a class that has no stable identifier of its own to offer.
/// NVAPI numbers the cards it enumerates and gives nothing that outlives a
/// restart; Windows, looking at the same cards, has the instance path. Where
/// the two lists have one entry each the answer is forced, and that is the
/// machine almost everybody has.
///
/// Where they do not, this still returns what it found and the caller decides.
/// The bus number is what both sides name - NVAPI for a card, the kernel for
/// an adapter - and the caller matches the two by it (ADR-0228).
#[must_use]
pub fn instances_of(vendor: u16) -> Vec<Located> {
    let Ok(interfaces) = adapters() else {
        return Vec::new();
    };
    interfaces
        .into_iter()
        .filter_map(|interface| {
            let description = describe(&interface).ok().flatten()?;
            (description.vendor_id == Some(vendor)).then_some(Located {
                instance: description.instance,
                bus: description.bus,
            })
        })
        .collect()
}

/// The device instance behind a device interface.
///
/// `\\?\PCI#VEN_8086&DEV_7D55&SUBSYS_00000000&REV_08#3&0&0&10#{1ca05180-…}`
/// becomes `PCI\VEN_8086&DEV_7D55&SUBSYS_00000000&REV_08\3&0&0&10`: the
/// prefix and the class GUID go, and the separators become backslashes.
#[must_use]
pub fn instance_of(interface: &str) -> String {
    let trimmed = interface.strip_prefix(r"\\?\").unwrap_or(interface);
    let trimmed = if trimmed.ends_with('}') {
        trimmed
            .rfind('{')
            .filter(|&at| at > 0)
            // `get` and not an index: the character before the brace is
            // `#` in every path Windows hands out, but a path is not this
            // module's to promise that about, and slicing off a char boundary panics.
            .and_then(|at| trimmed.get(..at - 1))
            .unwrap_or(trimmed)
    } else {
        trimmed
    };
    trimmed.replace('#', "\\")
}

/// A four digit hexadecimal PCI number after `key` in a device instance.
fn pci_id(instance: &str, key: &str) -> Option<u16> {
    let at = instance.find(key)? + key.len();
    let digits = instance.get(at..at + 4)?;
    u16::from_str_radix(digits, 16).ok()
}

/// An adapter opened for questions, and closed again when dropped.
struct Opened {
    handle: u32,
    luid: LUID,
}

impl Opened {
    fn open(interface: &str) -> Result<Self, HwError> {
        let wide: Vec<u16> = interface.encode_utf16().chain(std::iter::once(0)).collect();
        let mut adapter = D3DKMT_OPENADAPTERFROMDEVICENAME {
            pDeviceName: PCWSTR(wide.as_ptr()),
            ..Default::default()
        };
        // SAFETY: the name is null terminated and outlives the call, which
        // only reads it and fills in the handle and the LUID.
        let status = unsafe { D3DKMTOpenAdapterFromDeviceName(&raw mut adapter) };
        if status.is_err() {
            return Err(HwError::Access(format!(
                "{interface}: D3DKMTOpenAdapterFromDeviceName 0x{:08X}",
                status.0
            )));
        }
        Ok(Self {
            handle: adapter.hAdapter,
            luid: adapter.AdapterLuid,
        })
    }

    /// Its engines, in node order, by what the driver says they are.
    fn engines(&self) -> Result<Vec<Engine>, HwError> {
        let nodes = self.statistics(D3DKMT_QUERYSTATISTICS_ADAPTER, |_| {})?;
        // SAFETY: an adapter query answers in the adapter member of the union.
        let node_count = unsafe { nodes.AdapterInformation.NodeCount }.min(MAX_NODES);
        let mut engines = Vec::with_capacity(node_count as usize);
        for node in 0..node_count {
            let mut metadata = D3DKMT_NODEMETADATA {
                NodeOrdinalAndAdapterIndex: node,
                ..Default::default()
            };
            self.query_info(&mut metadata)?;
            // Copied out by value: the structure is packed, and a reference
            // into it could be misaligned.
            let kind = { metadata.NodeData.EngineType };
            let friendly = { metadata.NodeData.FriendlyName };
            engines.push(Engine {
                node,
                kind: EngineKind::of(kind, &friendly),
            });
        }
        Ok(engines)
    }

    /// What the driver says of its temperatures, of the first physical
    /// adapter. A refusal - Windows before 1803, a driver that does not
    /// answer - is the same as noughts: nothing reported.
    fn limits(&self) -> Limits {
        let mut caps = D3DKMT_ADAPTER_PERFDATACAPS::default();
        match self.query_info(&mut caps) {
            Ok(()) => Limits {
                throttle_tenths: caps.TemperatureWarning,
                highest_tenths: caps.TemperatureMax,
            },
            Err(_) => Limits::default(),
        }
    }

    /// The PCI bus the adapter sits on; `None` where the kernel does not
    /// answer, as for an adapter that is not on a PCI bus.
    fn bus(&self) -> Option<u32> {
        let mut address = D3DKMT_ADAPTERADDRESS::default();
        self.query_info(&mut address)
            .ok()
            .map(|()| address.BusNumber)
    }

    /// Asks the one `D3DKMTQueryAdapterInfo` question whose answer `T` is
    /// ([`AdapterInfo`]), the answer going into `value`.
    fn query_info<T: AdapterInfo>(&self, value: &mut T) -> Result<(), HwError> {
        #[expect(
            clippy::map_err_ignore,
            reason = "the size of an answer structure fits; the conversion's error would say nothing"
        )]
        let size = u32::try_from(size_of::<T>())
            .map_err(|_| HwError::Access("D3DKMTQueryAdapterInfo: answer too large".to_owned()))?;
        let mut info = D3DKMT_QUERYADAPTERINFO {
            hAdapter: self.handle,
            Type: T::KIND,
            pPrivateDriverData: std::ptr::from_mut(value).cast(),
            PrivateDriverDataSize: size,
        };
        // SAFETY: `value` is a live, writable structure of exactly the size
        // passed with it, of the type the question `T::KIND` expects - the
        // pair `AdapterInfo` makes -, and the handle is open until `self` is
        // dropped.
        let status = unsafe { D3DKMTQueryAdapterInfo(&raw mut info) };
        if status.is_err() {
            return Err(HwError::Access(format!(
                "D3DKMTQueryAdapterInfo({}): 0x{:08X}",
                T::KIND.0,
                status.0
            )));
        }
        Ok(())
    }

    /// Asks one `D3DKMTQueryStatistics` question; `set` fills in what the
    /// question is about.
    fn statistics(
        &self,
        kind: D3DKMT_QUERYSTATISTICS_TYPE,
        set: impl FnOnce(&mut D3DKMT_QUERYSTATISTICS),
    ) -> Result<D3DKMT_QUERYSTATISTICS_RESULT, HwError> {
        query_statistics(self.luid, kind, set)
    }
}

/// Asks one `D3DKMTQueryStatistics` question of the adapter with this LUID;
/// `set` fills in what the question is about. It needs no open handle.
fn query_statistics(
    luid: LUID,
    kind: D3DKMT_QUERYSTATISTICS_TYPE,
    set: impl FnOnce(&mut D3DKMT_QUERYSTATISTICS),
) -> Result<D3DKMT_QUERYSTATISTICS_RESULT, HwError> {
    let mut query = D3DKMT_QUERYSTATISTICS {
        Type: kind,
        AdapterLuid: luid,
        ..Default::default()
    };
    set(&mut query);
    // The call writes its answer into `query` although its signature takes
    // a `*const`, so the pointer is made from a mutable place and only
    // then made const: a write through a pointer that was const
    // from the start is a write without permission under Rust's aliasing
    // model. LibreHardwareMonitor passes the same structure by reference
    // and reads the result back from it (`D3DDisplayDevice.cs:222`, `:240`,
    // `:252`).
    //
    // SAFETY: the query is fully initialised - zeroed, then the type, the
    // adapter and the member the type reads - and the call writes only
    // into its result, inside the structure the pointer covers.
    let status = unsafe { D3DKMTQueryStatistics((&raw mut query).cast_const()) };
    if status.is_err() {
        return Err(HwError::Access(format!(
            "D3DKMTQueryStatistics({}): 0x{:08X}",
            kind.0, status.0
        )));
    }
    Ok(query.QueryResult)
}

impl Drop for Opened {
    fn drop(&mut self) {
        let close = D3DKMT_CLOSEADAPTER {
            hAdapter: self.handle,
        };
        // SAFETY: the handle came from D3DKMTOpenAdapterFromDeviceName or
        // D3DKMTEnumAdapters3 and is closed exactly once, here. A failure
        // leaves nothing to undo.
        let _ = unsafe { D3DKMTCloseAdapter(&raw const close) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use windows::Wdk::Graphics::Direct3D::DXGK_ENGINE_TYPE_OTHER;

    /// A card's video memory is memory of its own; the graphics in a
    /// processor are judged by what the firmware sets aside alone.
    #[test]
    fn a_card_with_video_memory_has_memory_of_its_own() {
        let sizes = |video: u64, system: u64| D3DKMT_SEGMENTSIZEINFO {
            DedicatedVideoMemorySize: video,
            DedicatedSystemMemorySize: system,
            SharedSystemMemorySize: 8_557_537_280,
        };
        // The test machine's GT 1030: 2 GiB on the card, nothing set aside.
        assert!(has_memory_of_its_own(false, &sizes(2 << 30, 0)));
        // Processor graphics that report video memory still have none of
        // their own - the rule they were judged by before stays theirs.
        assert!(!has_memory_of_its_own(true, &sizes(128 << 20, 0)));
        assert!(has_memory_of_its_own(true, &sizes(0, 64 << 20)));
        assert!(!has_memory_of_its_own(false, &sizes(0, 0)));
    }

    #[test]
    fn an_interface_becomes_its_instance() {
        assert_eq!(
            instance_of(
                r"\\?\PCI#VEN_8086&DEV_7D55&SUBSYS_00000000&REV_08#3&0&0&10#{1ca05180-a699-450a-9a0c-de4fbe3ddd89}"
            ),
            r"PCI\VEN_8086&DEV_7D55&SUBSYS_00000000&REV_08\3&0&0&10"
        );
        assert_eq!(
            instance_of(r"\\?\ROOT#BasicRender#0000#{1ca05180-a699-450a-9a0c-de4fbe3ddd89}"),
            r"ROOT\BasicRender\0000"
        );
    }

    #[test]
    fn the_pci_numbers_are_read_from_the_instance() {
        let instance = r"PCI\VEN_8086&DEV_7D55&SUBSYS_00000000&REV_08\3&0&0&10";
        assert_eq!(pci_id(instance, "VEN_"), Some(0x8086));
        assert_eq!(pci_id(instance, "DEV_"), Some(0x7D55));
        assert_eq!(pci_id(r"ROOT\BasicRender\0000", "VEN_"), None);
    }

    #[test]
    fn engines_are_named_as_the_driver_says() {
        let gsc: Vec<u16> = "GSC".encode_utf16().chain([0, 0]).collect();
        assert_eq!(EngineKind::of(DXGK_ENGINE_TYPE_3D, &[]).name(), "3D");
        assert_eq!(EngineKind::of(DXGK_ENGINE_TYPE_OTHER, &gsc).name(), "GSC");
        assert_eq!(EngineKind::of(DXGK_ENGINE_TYPE_OTHER, &[0; 32]).name(), "");
    }

    /// The limits as the two machines answered: the GTX 1650's 830 and 920
    /// (`perfdata-gtx1650-2026-10-28.txt`), and the Arc's noughts, which are
    /// nothing reported.
    #[test]
    fn limits_are_tenths_of_a_degree_and_nought_is_none() {
        let card = Limits {
            throttle_tenths: 830,
            highest_tenths: 920,
        };
        assert_eq!(card.throttle_celsius(), Some(83.0));
        assert_eq!(card.highest_celsius(), Some(92.0));
        let arc = Limits::default();
        assert_eq!(arc.throttle_celsius(), None);
        assert_eq!(arc.highest_celsius(), None);
    }

    fn at(start: Instant, millis: u64, running: Vec<i64>) -> Statistics {
        Statistics {
            at: start + Duration::from_millis(millis),
            running,
            shared_limit: 0,
            shared_used: 0,
            dedicated_used: 0,
        }
    }

    /// A second of wall time is ten million units; a quarter of it running is
    /// 25 per cent.
    #[test]
    fn load_is_running_time_over_elapsed_time() {
        let start = Instant::now();
        let before = at(start, 0, vec![0, 100]);
        let after = at(start, 1000, vec![2_500_000, 100]);
        assert_eq!(load(&before, &after, 0), Some(25.0));
        assert_eq!(load(&before, &after, 1), Some(0.0));
        assert_eq!(load(&before, &after, 2), None, "no such engine");
        assert_eq!(load(&after, &before, 0), None, "time ran backwards");
    }
}
