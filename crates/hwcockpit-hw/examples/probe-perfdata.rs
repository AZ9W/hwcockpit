// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

#![expect(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a command line tool whose whole job is printing what it saw"
)]

//! Asks Windows' graphics kernel what each adapter's driver reports of its
//! temperature, fan, power and clocks, and how busy each engine is - the
//! graphics adapters and the compute-only ones such as a neural processing
//! unit - and prints the answers raw, or the status each question was
//! refused with (asked for on 2026-10-27, for the ADR on what Windows
//! itself reports of a graphics adapter).
//!
//! ```text
//! cargo run -p hwcockpit-hw --example probe-perfdata -- [file]
//! ```
//!
//! HardwareCockpit reads load and memory through D3DKMT already
//! (`hwcockpit_hw::gpu::d3dkmt`, ADR-0024), but finds its adapters by their
//! display device interface, which a compute-only adapter does not have, and
//! asks none of the three performance questions. Whether a driver fills them
//! at all, or answers with noughts, is what this finds out, on the notebook's
//! Arc graphics and NPU, the test machine's GeForce GT 1030 and the Ryzen
//! machine's GeForce GTX 1650. With a file name it writes what it prints
//! there as well.
//!
//! # What it asks, from Microsoft's description (`d3dkmthk.h`)
//!
//! - **The adapters:** `D3DKMTEnumAdapters3` with `IncludeComputeOnly` and
//!   `IncludeDisplayOnly` set - without them the call leaves both kinds out
//!   (`D3DKMT_ENUMADAPTERS3`, Remarks). Windows 10 2004 and later.
//! - **What each is:** `KMTQAITYPE_ADAPTERTYPE` (`ComputeOnly` is bit 11,
//!   `SoftwareDevice` bit 2, `HybridIntegrated` bit 5),
//!   `KMTQAITYPE_ADAPTERREGISTRYINFO` for its name,
//!   `KMTQAITYPE_PHYSICALADAPTERCOUNT` and, per physical adapter,
//!   `KMTQAITYPE_PHYSICALADAPTERDEVICEIDS`.
//! - **Its limits, once:** `KMTQAITYPE_ADAPTERPERFDATA_CAPS` - the highest
//!   memory and PCIe bandwidth per second, the main fan's highest speed, the
//!   temperature before damage and the one where throttling begins, both in
//!   tenths of a degree. Windows 10 1803 (WDDM 2.4) and later.
//! - **Its state, every second:** `KMTQAITYPE_ADAPTERPERFDATA` - the memory
//!   clock in hertz, the memory and PCIe bytes transferred, the main fan's
//!   speed, the power draw **in tenths of a percent** (not in watts), the main
//!   temperature in tenths of a degree, and whether the adapter is powered.
//! - **Each engine's clock and voltage:** `KMTQAITYPE_NODEPERFDATA` - hertz
//!   and millivolts. Microsoft's description ends the structure with a
//!   `Reserved` field the `windows` crate's `D3DKMT_NODE_PERFDATA` does not
//!   have, so it is asked with both sizes, the documented one first, and
//!   the answer says which was taken.
//! - **Each engine's load:** its running time from `D3DKMTQueryStatistics`
//!   at the first and the last sample, over the time between them - as
//!   `d3dkmt::load` computes it for the adapters HardwareCockpit already reads.
//!
//! # What it does to the machine
//!
//! Nothing but asking: seven samples a second apart, every question a read
//! of what the kernel keeps. No driver of HardwareCockpit's own, no elevation
//! needed, nothing written but the file. An engine that nothing uses reads
//! 0 % - to see an NPU's load, something has to run on it meanwhile.
//!
//! # What it prints, and what it leaves out
//!
//! The adapter's name, its type bits, its PCI vendor and device, and the raw
//! numbers with their reading beside them. Not the device instance path, not
//! the subsystem: they say which machine it is, and this output goes into a
//! note.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

#[cfg(windows)]
use windows::Wdk::Graphics::Direct3D::{
    D3DKMT_ADAPTER_PERFDATA, D3DKMT_ADAPTER_PERFDATACAPS, D3DKMT_ADAPTERINFO,
    D3DKMT_ADAPTERREGISTRYINFO, D3DKMT_ADAPTERTYPE, D3DKMT_CLOSEADAPTER, D3DKMT_ENUMADAPTERS3,
    D3DKMT_NODEMETADATA, D3DKMT_QUERY_DEVICE_IDS, D3DKMT_QUERYADAPTERINFO, D3DKMT_QUERYSTATISTICS,
    D3DKMT_QUERYSTATISTICS_ADAPTER, D3DKMT_QUERYSTATISTICS_NODE, D3DKMTCloseAdapter,
    D3DKMTEnumAdapters3, D3DKMTQueryAdapterInfo, D3DKMTQueryStatistics, KMTQAITYPE_ADAPTERPERFDATA,
    KMTQAITYPE_ADAPTERPERFDATA_CAPS, KMTQAITYPE_ADAPTERREGISTRYINFO, KMTQAITYPE_ADAPTERTYPE,
    KMTQAITYPE_NODEMETADATA, KMTQAITYPE_NODEPERFDATA, KMTQAITYPE_PHYSICALADAPTERCOUNT,
    KMTQAITYPE_PHYSICALADAPTERDEVICEIDS, KMTQUERYADAPTERINFOTYPE,
};
#[cfg(windows)]
use windows::Win32::Foundation::LUID;

/// `D3DKMT_ENUMADAPTERS_FILTER`: `IncludeComputeOnly` (bit 0) and
/// `IncludeDisplayOnly` (bit 1), in the order Microsoft lists them.
const INCLUDE_COMPUTE_AND_DISPLAY_ONLY: u64 = 0b11;

/// `D3DKMT_ADAPTERTYPE` bits worth naming in the output.
const TYPE_BITS: [(u32, &str); 5] = [
    (0, "render"),
    (1, "display"),
    (2, "software"),
    (5, "integrated"),
    (11, "compute-only"),
];

/// The most adapters and engines asked about; the counts are the kernel's
/// and the driver's, bounded so that nonsense costs a short loop.
const MAX_ADAPTERS: u32 = 16;
const MAX_NODES: u32 = 64;
const MAX_PHYSICAL: u32 = 4;

/// Seven samples, a second apart: six intervals for the transferred bytes
/// and one load over all of them.
const SAMPLES: usize = 7;
const INTERVAL: Duration = Duration::from_secs(1);

/// `D3DKMT_NODE_PERFDATA` as Microsoft describes it, with the trailing
/// `Reserved` the `windows` crate leaves out: 64 bytes against its 56.
#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
struct NodePerfData {
    node_ordinal: u32,
    physical_adapter_index: u32,
    frequency: u64,
    max_frequency: u64,
    max_frequency_oc: u64,
    voltage: u32,
    voltage_max: u32,
    voltage_max_oc: u32,
    max_transition_latency: u64,
    reserved: u64,
}

/// The same without `Reserved`, the `windows` crate's layout.
#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
struct NodePerfDataShort {
    node_ordinal: u32,
    physical_adapter_index: u32,
    frequency: u64,
    max_frequency: u64,
    max_frequency_oc: u64,
    voltage: u32,
    voltage_max: u32,
    voltage_max_oc: u32,
    max_transition_latency: u64,
}

#[cfg(windows)]
fn main() {
    let report = probe();
    print!("{report}");
    if let Some(path) = std::env::args().nth(1)
        && let Err(error) = std::fs::write(&path, &report)
    {
        eprintln!("could not write {path}: {error}");
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Windows only.");
}

#[cfg(windows)]
fn probe() -> String {
    let mut out = String::new();
    let _ = writeln!(out, "probe-perfdata {}", env!("CARGO_PKG_VERSION"));
    let adapters = match enumerate() {
        Ok(adapters) => adapters,
        Err(status) => {
            let _ = writeln!(out, "D3DKMTEnumAdapters3: 0x{status:08X}");
            return out;
        }
    };
    let _ = writeln!(out, "adapters: {}", adapters.len());
    for adapter in &adapters {
        let _ = writeln!(out);
        adapter_part(&mut out, adapter);
    }
    for adapter in &adapters {
        let close = D3DKMT_CLOSEADAPTER {
            hAdapter: adapter.hAdapter,
        };
        // SAFETY: a handle `D3DKMTEnumAdapters3` opened, closed once.
        let _ = unsafe { D3DKMTCloseAdapter(&raw const close) };
    }
    out
}

/// Every adapter, graphics and compute-only, each with a handle open that
/// the caller closes.
#[cfg(windows)]
fn enumerate() -> Result<Vec<D3DKMT_ADAPTERINFO>, i32> {
    let mut list = vec![D3DKMT_ADAPTERINFO::default(); MAX_ADAPTERS as usize];
    let mut query = D3DKMT_ENUMADAPTERS3 {
        NumAdapters: MAX_ADAPTERS,
        pAdapters: list.as_mut_ptr(),
        ..Default::default()
    };
    query.Filter.Value = INCLUDE_COMPUTE_AND_DISPLAY_ONLY;
    // SAFETY: `pAdapters` points at `NumAdapters` writable entries, which
    // outlive the call; the kernel writes at most that many and the count.
    let status = unsafe { D3DKMTEnumAdapters3(&raw mut query) };
    if status.is_err() {
        return Err(status.0);
    }
    list.truncate(query.NumAdapters.min(MAX_ADAPTERS) as usize);
    Ok(list)
}

/// Asks one `D3DKMTQueryAdapterInfo` question; the failure is the status.
#[cfg(windows)]
fn query<T>(adapter: u32, kind: KMTQUERYADAPTERINFOTYPE, value: &mut T) -> Result<(), i32> {
    let Ok(size) = u32::try_from(size_of::<T>()) else {
        return Err(-1);
    };
    let mut info = D3DKMT_QUERYADAPTERINFO {
        hAdapter: adapter,
        Type: kind,
        pPrivateDriverData: std::ptr::from_mut(value).cast(),
        PrivateDriverDataSize: size,
    };
    // SAFETY: `value` is a live, writable structure of exactly the size
    // passed with it, of the layout the question expects (or, for the node
    // performance data, of one of the two layouts being tried), and the
    // handle is open until the end of `probe`.
    let status = unsafe { D3DKMTQueryAdapterInfo(&raw mut info) };
    if status.is_err() {
        return Err(status.0);
    }
    Ok(())
}

/// The running time of every engine, in 100 nanosecond units, read now.
#[cfg(windows)]
fn running_times(luid: LUID, nodes: u32) -> Vec<Result<i64, i32>> {
    (0..nodes)
        .map(|node| {
            let mut query = D3DKMT_QUERYSTATISTICS {
                Type: D3DKMT_QUERYSTATISTICS_NODE,
                AdapterLuid: luid,
                ..Default::default()
            };
            query.Anonymous.QueryNode.NodeId = node;
            // SAFETY: the query is fully initialised; the call writes only
            // into its result, inside the structure the pointer covers. The
            // pointer is made from a mutable place, as `d3dkmt.rs` does.
            let status = unsafe { D3DKMTQueryStatistics((&raw mut query).cast_const()) };
            if status.is_err() {
                return Err(status.0);
            }
            // SAFETY: a node query answers in the node member of the union.
            Ok(unsafe {
                query
                    .QueryResult
                    .NodeInformation
                    .GlobalInformation
                    .RunningTime
            })
        })
        .collect()
}

#[cfg(windows)]
fn node_count(luid: LUID) -> Result<u32, i32> {
    let mut query = D3DKMT_QUERYSTATISTICS {
        Type: D3DKMT_QUERYSTATISTICS_ADAPTER,
        AdapterLuid: luid,
        ..Default::default()
    };
    // SAFETY: as in `running_times`.
    let status = unsafe { D3DKMTQueryStatistics((&raw mut query).cast_const()) };
    if status.is_err() {
        return Err(status.0);
    }
    // SAFETY: an adapter query answers in the adapter member of the union.
    Ok(unsafe { query.QueryResult.AdapterInformation.NodeCount }.min(MAX_NODES))
}

#[cfg(windows)]
fn adapter_part(out: &mut String, adapter: &D3DKMT_ADAPTERINFO) {
    let handle = adapter.hAdapter;

    let mut registry = D3DKMT_ADAPTERREGISTRYINFO::default();
    let name = match query(handle, KMTQAITYPE_ADAPTERREGISTRYINFO, &mut registry) {
        Ok(()) => wide(&registry.AdapterString),
        Err(status) => format!("(no name: 0x{status:08X})"),
    };
    let _ = writeln!(out, "-- {name}");

    let mut kind = D3DKMT_ADAPTERTYPE::default();
    match query(handle, KMTQAITYPE_ADAPTERTYPE, &mut kind) {
        Ok(()) => {
            // SAFETY: the union is 32 bits wide in both of its readings, and
            // the call above filled it.
            let bits = unsafe { kind.Anonymous.Value };
            let named: Vec<&str> = TYPE_BITS
                .iter()
                .filter(|(bit, _)| bits & (1 << bit) != 0)
                .map(|&(_, word)| word)
                .collect();
            let _ = writeln!(out, "type: 0x{bits:08X} ({})", named.join(", "));
        }
        Err(status) => {
            let _ = writeln!(out, "type: 0x{status:08X}");
        }
    }

    let mut physical: u32 = 0;
    let physical = match query(handle, KMTQAITYPE_PHYSICALADAPTERCOUNT, &mut physical) {
        Ok(()) => physical.clamp(1, MAX_PHYSICAL),
        Err(status) => {
            let _ = writeln!(out, "physical adapters: 0x{status:08X}, asking index 0");
            1
        }
    };
    for index in 0..physical {
        let mut ids = D3DKMT_QUERY_DEVICE_IDS {
            PhysicalAdapterIndex: index,
            ..Default::default()
        };
        match query(handle, KMTQAITYPE_PHYSICALADAPTERDEVICEIDS, &mut ids) {
            // Vendor and device only: the subsystem says whose board it is.
            Ok(()) => {
                let _ = writeln!(
                    out,
                    "physical [{index}]: VEN_{:04X} DEV_{:04X}",
                    ids.DeviceIds.VendorID, ids.DeviceIds.DeviceID
                );
            }
            Err(status) => {
                let _ = writeln!(out, "physical [{index}]: ids 0x{status:08X}");
            }
        }
        caps_part(out, handle, index);
    }

    let nodes = match node_count(adapter.AdapterLuid) {
        Ok(nodes) => nodes,
        Err(status) => {
            let _ = writeln!(out, "engines: statistics 0x{status:08X}");
            0
        }
    };
    let _ = writeln!(out, "engines: {nodes}");
    for node in 0..nodes {
        engine_line(out, handle, node);
    }

    samples_part(out, handle, adapter.AdapterLuid, physical, nodes);
}

#[cfg(windows)]
fn caps_part(out: &mut String, handle: u32, index: u32) {
    let mut caps = D3DKMT_ADAPTER_PERFDATACAPS {
        PhysicalAdapterIndex: index,
        ..Default::default()
    };
    match query(handle, KMTQAITYPE_ADAPTERPERFDATA_CAPS, &mut caps) {
        Ok(()) => {
            let _ = writeln!(
                out,
                "caps [{index}]: max memory bandwidth {} B/s, max PCIe bandwidth {} B/s, \
                 max fan {} rpm, temperature max {} ({}), warning {} ({})",
                caps.MaxMemoryBandwidth,
                caps.MaxPCIEBandwidth,
                caps.MaxFanRPM,
                caps.TemperatureMax,
                deci_celsius(caps.TemperatureMax),
                caps.TemperatureWarning,
                deci_celsius(caps.TemperatureWarning),
            );
        }
        Err(status) => {
            let _ = writeln!(out, "caps [{index}]: 0x{status:08X}");
        }
    }
}

#[cfg(windows)]
fn engine_line(out: &mut String, handle: u32, node: u32) {
    let mut metadata = D3DKMT_NODEMETADATA {
        NodeOrdinalAndAdapterIndex: node,
        ..Default::default()
    };
    let what = match query(handle, KMTQAITYPE_NODEMETADATA, &mut metadata) {
        Ok(()) => {
            // Copied out by value: the structure is packed, and a reference
            // into it could be misaligned (as in `d3dkmt.rs`).
            let kind = { metadata.NodeData.EngineType };
            let friendly = { metadata.NodeData.FriendlyName };
            format!("type {} \"{}\"", kind.0, wide(&friendly))
        }
        Err(status) => format!("metadata 0x{status:08X}"),
    };
    let _ = writeln!(out, "engine [{node}]: {what}; {}", node_perf(handle, node));
}

/// One engine's clock and voltage, asked with the documented layout first.
#[cfg(windows)]
fn node_perf(handle: u32, node: u32) -> String {
    let mut long = NodePerfData {
        node_ordinal: node,
        ..Default::default()
    };
    let first = match query(handle, KMTQAITYPE_NODEPERFDATA, &mut long) {
        Ok(()) => {
            return format!(
                "perf (64 bytes): {} Hz (max {}, oc {}), {} mV (max {}, oc {}), latency {}, reserved {}",
                long.frequency,
                long.max_frequency,
                long.max_frequency_oc,
                long.voltage,
                long.voltage_max,
                long.voltage_max_oc,
                long.max_transition_latency,
                long.reserved,
            );
        }
        Err(status) => status,
    };
    let mut short = NodePerfDataShort {
        node_ordinal: node,
        ..Default::default()
    };
    match query(handle, KMTQAITYPE_NODEPERFDATA, &mut short) {
        Ok(()) => format!(
            "perf (64 bytes 0x{first:08X}; 56 bytes): {} Hz (max {}, oc {}), {} mV (max {}, oc {}), latency {}",
            short.frequency,
            short.max_frequency,
            short.max_frequency_oc,
            short.voltage,
            short.voltage_max,
            short.voltage_max_oc,
            short.max_transition_latency,
        ),
        Err(second) => format!("perf: 64 bytes 0x{first:08X}, 56 bytes 0x{second:08X}"),
    }
}

#[cfg(windows)]
fn samples_part(out: &mut String, handle: u32, luid: LUID, physical: u32, nodes: u32) {
    let started = Instant::now();
    let before = running_times(luid, nodes);
    let mut previous: Vec<Option<D3DKMT_ADAPTER_PERFDATA>> = vec![None; physical as usize];
    for sample in 0..SAMPLES {
        if sample > 0 {
            std::thread::sleep(INTERVAL);
        }
        for index in 0..physical {
            let mut data = D3DKMT_ADAPTER_PERFDATA {
                PhysicalAdapterIndex: index,
                ..Default::default()
            };
            let slot = &mut previous[index as usize];
            match query(handle, KMTQAITYPE_ADAPTERPERFDATA, &mut data) {
                Ok(()) => {
                    let _ = writeln!(
                        out,
                        "sample {sample} [{index}]: {}",
                        perf_line(&data, *slot)
                    );
                    *slot = Some(data);
                }
                Err(status) => {
                    let _ = writeln!(out, "sample {sample} [{index}]: 0x{status:08X}");
                }
            }
        }
    }
    let after = running_times(luid, nodes);
    let elapsed = started.elapsed().as_nanos() / 100;
    for (node, (then, now)) in before.iter().zip(&after).enumerate() {
        let line = match (then, now) {
            (Ok(then), Ok(now)) if elapsed > 0 && now >= then => {
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "a ratio of two counts, printed to one decimal"
                )]
                let share = (now - then) as f64 / elapsed as f64 * 100.0;
                format!("{share:.1} % over {:.1} s", started.elapsed().as_secs_f64())
            }
            (Err(status), _) | (_, Err(status)) => format!("statistics 0x{status:08X}"),
            _ => "no comparable times".to_owned(),
        };
        let _ = writeln!(out, "load engine [{node}]: {line}");
    }
}

#[cfg(windows)]
fn perf_line(data: &D3DKMT_ADAPTER_PERFDATA, previous: Option<D3DKMT_ADAPTER_PERFDATA>) -> String {
    let rates = previous.map_or_else(String::new, |before| {
        format!(
            ", memory +{} B, PCIe +{} B since the last sample",
            data.MemoryBandwidth.wrapping_sub(before.MemoryBandwidth),
            data.PCIEBandwidth.wrapping_sub(before.PCIEBandwidth)
        )
    });
    format!(
        "temperature {} ({}), fan {} rpm, power {} ({}), memory clock {} Hz \
         (max {}, oc {}), memory {} B, PCIe {} B, powered {}{rates}",
        data.Temperature,
        deci_celsius(data.Temperature),
        data.FanRPM,
        data.Power,
        deci_percent(data.Power),
        data.MemoryFrequency,
        data.MaxMemoryFrequency,
        data.MaxMemoryFrequencyOC,
        data.MemoryBandwidth,
        data.PCIEBandwidth,
        data.PowerStateOverride,
    )
}

/// Tenths of a degree, as `Temperature` and the caps' two limits count.
fn deci_celsius(value: u32) -> String {
    format!("{}.{} °C", value / 10, value % 10)
}

/// Tenths of a percent, as `Power` counts.
fn deci_percent(value: u32) -> String {
    format!("{}.{} %", value / 10, value % 10)
}

/// A null-terminated UTF-16 field as text.
fn wide(field: &[u16]) -> String {
    let end = field.iter().position(|&c| c == 0).unwrap_or(field.len());
    String::from_utf16_lossy(&field[..end]).trim().to_owned()
}
