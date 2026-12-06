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

//! Asks Windows what it says of this machine's own wireless connection, and
//! prints whether each question was answered (ADR-0133, B: "measure").
//!
//! ```text
//! cargo run -p hwcockpit-hw --example probe-wlan -- [file]
//! ```
//!
//! The question ADR-0133 left open is not what the numbers are but **who may
//! read them**: whether a process running as LocalSystem - as `hwcockpitd`
//! does - is answered at all by `WlanQueryInterface` with the opcode
//! `wlan_intf_opcode_current_connection`, which Microsoft puts behind the
//! user's consent to precise location, and whether the opcodes outside that
//! list (`channel_number`, `rssi`, `statistics`) are answered without it. So
//! the same program is run twice, once as the signed-in user and once as
//! LocalSystem, and the two outputs are compared. With a file name it writes
//! what it prints there as well, for the run as LocalSystem, which has no
//! console anybody sees.
//!
//! # What it does to the machine
//!
//! Nothing but asking. It opens a client handle to the WLAN service, lists
//! the interfaces and queries four opcodes on each; it never scans
//! (`WlanScan`), never lists the networks in range, never connects or
//! changes a setting. A query behind the consent wall may still land in the
//! location recent activity list - that is part of what is measured.
//!
//! # What it prints, and what it leaves out
//!
//! The adapter's description, the interface's state, and per opcode the
//! code Windows answered with - `0` for answered, `5` for
//! `ERROR_ACCESS_DENIED` - with the numbers a reading would use: signal
//! quality, PHY type, the two rates, the channel, the RSSI. **No
//! identifier**: not the SSID, not the BSSID, not the profile's name, not
//! the interface's GUID - HardwareCockpit does not read even its own MAC address
//! (ADR-0133, "What this ADR lays down without a question"), and a probe
//! whose output may be pasted into a note must not carry the neighbourhood
//! or the network's name.
//!
//! # Where the comparison comes from
//!
//! There is none to port. The template's network hardware reads interface
//! statistics only and nothing of the radio
//! (`LibreHardwareMonitorLib/Hardware/Network/Network.cs`). The calls are
//! Microsoft's
//! (`wlanapi.h`: `WlanOpenHandle`, `WlanEnumInterfaces`,
//! `WlanQueryInterface`, `WlanFreeMemory`, `WlanCloseHandle`), the consent
//! wall is Microsoft Learn's "Changes to API behavior for Wi-Fi access and
//! location", as ADR-0133 cites it.

use std::fmt::Write as _;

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

/// Everything the probe saw, as the lines it prints.
#[cfg(windows)]
fn probe() -> String {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::NetworkManagement::WiFi::{
        WLAN_INTERFACE_INFO_LIST, WlanCloseHandle, WlanEnumInterfaces, WlanFreeMemory,
        WlanOpenHandle,
    };

    let mut out = String::new();
    let _ = writeln!(out, "probe-wlan, ADR-0133");
    let _ = writeln!(out, "runs as LocalSystem: {}", runs_as_system());

    let mut negotiated = 0u32;
    let mut client = HANDLE::default();
    // SAFETY: both out-pointers are valid places for what they receive; the
    // reserved pointer is null, as the API asks. Version 2 is the client of
    // Windows Vista and later.
    let opened = unsafe { WlanOpenHandle(2, None, &raw mut negotiated, &raw mut client) };
    let _ = writeln!(out, "WlanOpenHandle: {opened} (version {negotiated})");
    if opened != 0 {
        return out;
    }

    let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
    // SAFETY: `client` was opened above; `list` receives memory the API
    // allocates, freed below with `WlanFreeMemory`.
    let listed = unsafe { WlanEnumInterfaces(client, None, &raw mut list) };
    let _ = writeln!(out, "WlanEnumInterfaces: {listed}");
    if listed == 0 && !list.is_null() {
        // SAFETY: the call succeeded, so `list` points at a list the API
        // filled in; it is read and not kept past the free below.
        let count = unsafe { (*list).dwNumberOfItems } as usize;
        let _ = writeln!(out, "interfaces: {count}");
        // SAFETY: the list holds `dwNumberOfItems` entries laid out from
        // `InterfaceInfo` on, the C idiom of an array at the end of a struct.
        let first = unsafe {
            (&raw const (*list).InterfaceInfo)
                .cast::<windows::Win32::NetworkManagement::WiFi::WLAN_INTERFACE_INFO>()
        };
        for index in 0..count {
            // SAFETY: `index` is below the count the API reported, so the
            // entry lies inside the list.
            let entry = unsafe { first.add(index) };
            // SAFETY: an entry of the list the API filled in, read while the
            // list is not yet freed.
            let info = unsafe { &*entry };
            interface(&mut out, client, index, info);
        }
    }
    if !list.is_null() {
        // SAFETY: allocated by `WlanEnumInterfaces`, freed once.
        unsafe { WlanFreeMemory(list.cast()) };
    }
    // SAFETY: opened above and closed once.
    let closed = unsafe { WlanCloseHandle(client, None) };
    let _ = writeln!(out, "WlanCloseHandle: {closed}");
    out
}

/// Whether this process runs as LocalSystem, by the name Windows gives the
/// account in its environment - which is all the probe needs to say which
/// of its two runs a file is from.
#[cfg(windows)]
fn runs_as_system() -> bool {
    std::env::var("USERNAME")
        .is_ok_and(|name| name.eq_ignore_ascii_case("SYSTEM") || name.ends_with('$'))
}

/// The four questions asked of one interface, and what came back.
#[cfg(windows)]
fn interface(
    out: &mut String,
    client: windows::Win32::Foundation::HANDLE,
    index: usize,
    info: &windows::Win32::NetworkManagement::WiFi::WLAN_INTERFACE_INFO,
) {
    use windows::Win32::NetworkManagement::WiFi::{
        WLAN_CONNECTION_ATTRIBUTES, wlan_intf_opcode_channel_number,
        wlan_intf_opcode_current_connection, wlan_intf_opcode_rssi, wlan_intf_opcode_statistics,
    };

    let end = info
        .strInterfaceDescription
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(info.strInterfaceDescription.len());
    let description = String::from_utf16_lossy(&info.strInterfaceDescription[..end]);
    let _ = writeln!(
        out,
        "interface {index}: {description}, state {}",
        info.isState.0
    );
    let guid = info.InterfaceGuid;

    let (code, data) = query(client, &guid, wlan_intf_opcode_current_connection);
    let _ = write!(out, "  current_connection: {code}");
    if let Some(data) = data.filter(|data| data.size >= size_of::<WLAN_CONNECTION_ATTRIBUTES>()) {
        // SAFETY: the API answered this opcode with a block at least as large
        // as the structure it documents for it; read, not kept.
        let attributes = unsafe { &*data.pointer.cast::<WLAN_CONNECTION_ATTRIBUTES>() };
        let association = &attributes.wlanAssociationAttributes;
        let _ = write!(
            out,
            " - state {}, phy {}, quality {} %, rx {} kbit/s, tx {} kbit/s",
            attributes.isState.0,
            association.dot11PhyType.0,
            association.wlanSignalQuality,
            association.ulRxRate,
            association.ulTxRate,
        );
    }
    let _ = writeln!(out);

    let (code, data) = query(client, &guid, wlan_intf_opcode_channel_number);
    let _ = write!(out, "  channel_number: {code}");
    if let Some(data) = data.filter(|data| data.size >= size_of::<u32>()) {
        // SAFETY: a ULONG, as the API documents for this opcode.
        let channel = unsafe { data.pointer.cast::<u32>().read_unaligned() };
        let _ = write!(out, " - channel {channel}");
    }
    let _ = writeln!(out);

    let (code, data) = query(client, &guid, wlan_intf_opcode_rssi);
    let _ = write!(out, "  rssi: {code}");
    if let Some(data) = data.filter(|data| data.size >= size_of::<i32>()) {
        // SAFETY: a LONG, as the API documents for this opcode.
        let rssi = unsafe { data.pointer.cast::<i32>().read_unaligned() };
        let _ = write!(out, " - {rssi} dBm");
    }
    let _ = writeln!(out);

    let (code, data) = query(client, &guid, wlan_intf_opcode_statistics);
    let _ = writeln!(
        out,
        "  statistics: {code}{}",
        data.map_or(String::new(), |data| format!(" - {} bytes", data.size))
    );
}

/// What one query handed back: the API's block and its size.
#[cfg(windows)]
struct Answered {
    pointer: *const core::ffi::c_void,
    size: usize,
}

#[cfg(windows)]
impl Drop for Answered {
    fn drop(&mut self) {
        // SAFETY: allocated by `WlanQueryInterface` and freed once, here.
        unsafe { windows::Win32::NetworkManagement::WiFi::WlanFreeMemory(self.pointer) };
    }
}

/// Asks one opcode of one interface; the code Windows answered with, and the
/// block where it answered.
#[cfg(windows)]
fn query(
    client: windows::Win32::Foundation::HANDLE,
    guid: &windows::core::GUID,
    opcode: windows::Win32::NetworkManagement::WiFi::WLAN_INTF_OPCODE,
) -> (u32, Option<Answered>) {
    let mut size = 0u32;
    let mut data: *mut core::ffi::c_void = std::ptr::null_mut();
    // SAFETY: `client` is open, `guid` names one of its interfaces, the two
    // out-pointers are valid, the reserved pointer is null and the value
    // type is not asked for.
    let code = unsafe {
        windows::Win32::NetworkManagement::WiFi::WlanQueryInterface(
            client,
            guid,
            opcode,
            None,
            &raw mut size,
            &raw mut data,
            None,
        )
    };
    let answered = (!data.is_null()).then(|| Answered {
        pointer: data.cast_const(),
        size: size as usize,
    });
    (code, answered.filter(|_| code == 0))
}
