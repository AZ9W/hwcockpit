// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The network interfaces of the machine (F-036, ADR-0035).
//!
//! One documented call - `GetIfTable2` - answers for every interface at
//! once: what it is, whether it is connected, how fast its link is, and how
//! many bytes have gone through it. No driver, no vendor library, no
//! elevation, so this reads in the read-only mode as well (F-046).
//!
//! **Nothing here writes.** There is nothing to set on an interface, and a
//! fan controller has no business setting it.
//!
//! # What is counted and what is not
//!
//! `InOctets` and `OutOctets` are counters since the interface started.
//! What a person calls throughput is the difference between two readings
//! over the time between them, and that is worked out where the readings
//! are kept - here there are only the counters, honestly named.
//!
//! **No addresses.** Neither IP nor MAC is read: they identify the machine
//! and its network, and a throughput needs neither (`data-model.md`).
//!
//! # Which interfaces
//!
//! Real hardware only - Ethernet, wireless, mobile broadband - and those
//! whether or not anything is plugged in (ADR-0035). Loopback, tunnels,
//! filter interfaces and endpoint devices are left out: a machine has a
//! dozen of them and none of them is a network anybody watches.
//!
//! An interface that is there but disconnected keeps its place and reports
//! nothing, rather than disappearing: an enumeration that changed with
//! every cable would take the curves and the recorded hour with it.

use std::fmt;

pub mod wireless;

/// What sort of link an interface is, as far as it matters here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Medium {
    /// Cable: `IF_TYPE_ETHERNET_CSMACD`.
    Ethernet,
    /// Wireless: `IF_TYPE_IEEE80211`.
    Wireless,
    /// Mobile broadband: the WWAN and WiMax types.
    Mobile,
    /// Hardware that is none of the three above.
    Other,
}

impl fmt::Display for Medium {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Ethernet => "ethernet",
            Self::Wireless => "wireless",
            Self::Mobile => "mobile",
            Self::Other => "other",
        })
    }
}

/// One interface, as Windows describes it and counts through it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interface {
    /// The number Windows gives it today.
    ///
    /// **Not to be relied on:** Microsoft says plainly that it changes when
    /// an adapter is switched off and on again. It is here for the report
    /// and for a first guess at a place; what an interface is recognised by
    /// is [`Interface::fingerprint`] (ADR-0035).
    pub number: u32,
    /// What the network settings call it: "Ethernet", "WLAN".
    pub name: String,
    /// What the adapter calls itself.
    pub adapter: String,
    /// What sort of link it is.
    pub medium: Medium,
    /// Whether anything is plugged in or associated right now.
    pub connected: bool,
    /// Bits a second the link can receive, where the driver says.
    pub link_in: Option<u64>,
    /// The same for sending.
    pub link_out: Option<u64>,
    /// Bytes received since the interface started.
    pub in_bytes: u64,
    /// Bytes sent since then.
    pub out_bytes: u64,
    /// What this interface is recognised by over a restart (ADR-0035).
    ///
    /// Sixteen hex characters of a digest of the GUID Windows keeps for the
    /// adapter. The GUID itself does not travel: it names this machine's
    /// card, a digest tells two cards apart and identifies neither, and this
    /// goes into the configuration - which travels with bug reports. The
    /// same shape a drive's fingerprint has, for the same reason.
    pub fingerprint: Option<String>,
}

/// The interfaces of this machine, in the order Windows lists them.
#[cfg(windows)]
pub fn list() -> Vec<Interface> {
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::NetworkManagement::IpHelper::{
        FreeMibTable, GetIfTable2, MIB_IF_ROW2, MIB_IF_TABLE2,
    };

    /// The table `GetIfTable2` allocated, freed when dropped.
    ///
    /// A guard and not a call at the end: a panic between the two - a row
    /// `described` trips over - unwinds past a call at the end, and the
    /// table stayed allocated. And the rows are borrowed from the guard, so
    /// nothing read from them can outlive the table; the slice used to have
    /// a lifetime of its own choosing. LibreHardwareMonitor reads the
    /// interfaces through .NET (`Network.cs:102`), which keeps the table to
    /// itself.
    struct Table(*mut MIB_IF_TABLE2);

    impl Table {
        fn rows(&self) -> &[MIB_IF_ROW2] {
            // SAFETY: the table is the one `GetIfTable2` allocated, checked
            // for null before this value was made. `NumEntries` says how many
            // rows follow the header.
            let count = usize::try_from(unsafe { (*self.0).NumEntries }).unwrap_or(0);
            // SAFETY: as above: the place of the first row, inside the table.
            let first = unsafe { (&raw const (*self.0).Table).cast::<MIB_IF_ROW2>() };
            // SAFETY: the rows are contiguous from the first, `count` of them,
            // which is how this table is read; they live as long as `self`,
            // which the returned slice borrows.
            unsafe { std::slice::from_raw_parts(first, count) }
        }
    }

    impl Drop for Table {
        fn drop(&mut self) {
            // SAFETY: the table came from GetIfTable2 and is freed once, here;
            // every borrow of its rows has ended with the borrow of `self`.
            unsafe { FreeMibTable(self.0.cast()) };
        }
    }

    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    // SAFETY: the call writes a pointer to a table it allocated into
    // `table`, or leaves it alone and reports why.
    let outcome = unsafe { GetIfTable2(&raw mut table) };
    if outcome != ERROR_SUCCESS || table.is_null() {
        return Vec::new();
    }
    let table = Table(table);
    table.rows().iter().filter_map(described).collect()
}

/// The interfaces of this machine - a Windows matter (ADR-0002).
#[cfg(not(windows))]
pub fn list() -> Vec<Interface> {
    Vec::new()
}

/// What one row says, or nothing for a row that is no network to watch.
#[cfg(windows)]
fn described(row: &windows::Win32::NetworkManagement::IpHelper::MIB_IF_ROW2) -> Option<Interface> {
    use windows::Win32::NetworkManagement::Ndis::MediaConnectStateConnected;

    /// `InterfaceAndOperStatusFlags`, bit by bit, as the structure declares
    /// them: hardware, filter, connector, not authenticated, not media
    /// connected, paused, low power, endpoint.
    const HARDWARE: u8 = 1 << 0;
    const FILTER: u8 = 1 << 1;
    const ENDPOINT: u8 = 1 << 7;

    /// `IF_TYPE_SOFTWARE_LOOPBACK` and `IF_TYPE_TUNNEL`.
    const LOOPBACK: u32 = 24;
    const TUNNEL: u32 = 131;

    let flags = row.InterfaceAndOperStatusFlags._bitfield;
    if flags & HARDWARE == 0 || flags & FILTER != 0 || flags & ENDPOINT != 0 {
        return None;
    }
    if row.Type == LOOPBACK || row.Type == TUNNEL {
        return None;
    }

    Some(Interface {
        number: row.InterfaceIndex,
        name: text(&row.Alias),
        adapter: text(&row.Description),
        medium: medium_of(row.Type),
        connected: row.MediaConnectState == MediaConnectStateConnected,
        link_in: speed(row.ReceiveLinkSpeed),
        link_out: speed(row.TransmitLinkSpeed),
        in_bytes: row.InOctets,
        out_bytes: row.OutOctets,
        fingerprint: Some(mark_of(&guid_bytes(&row.InterfaceGuid))),
    })
}

/// Which of the media this type is (`ipifcons.h`).
#[cfg(windows)]
fn medium_of(kind: u32) -> Medium {
    match kind {
        6 => Medium::Ethernet,
        71 => Medium::Wireless,
        // Mobile broadband: WiMax, GSM, CDMA.
        237 | 243 | 244 => Medium::Mobile,
        _ => Medium::Other,
    }
}

/// A link speed, or nothing where the driver reports none.
///
/// Some adapters report the largest number there is rather than admit they
/// do not know. A share of that would be nought however busy the link is,
/// so it is no speed at all.
fn speed(bits: u64) -> Option<u64> {
    (bits > 0 && bits != u64::MAX).then_some(bits)
}

/// A NUL-terminated wide string from the structure, as text.
fn text(wide: &[u16]) -> String {
    let text = wide.split(|unit| *unit == 0).next().unwrap_or_default();
    String::from_utf16_lossy(text).trim().to_owned()
}

/// The sixteen bytes of a GUID, in the order the structure holds them.
#[cfg(windows)]
fn guid_bytes(guid: &windows::core::GUID) -> [u8; 16] {
    let mut bytes = [0_u8; 16];
    bytes[0..4].copy_from_slice(&guid.data1.to_le_bytes());
    bytes[4..6].copy_from_slice(&guid.data2.to_le_bytes());
    bytes[6..8].copy_from_slice(&guid.data3.to_le_bytes());
    bytes[8..16].copy_from_slice(&guid.data4);
    bytes
}

/// The digest an interface is recognised by.
fn mark_of(bytes: &[u8]) -> String {
    crate::fingerprint::of(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_speed_nobody_reports_is_no_speed() {
        assert_eq!(speed(1_000_000_000), Some(1_000_000_000));
        assert_eq!(speed(0), None, "a link that reports nothing");
        assert_eq!(speed(u64::MAX), None, "and one that reports everything");
    }

    #[test]
    fn a_name_ends_where_the_nul_is() {
        let mut wide = [0_u16; 8];
        for (place, unit) in wide.iter_mut().zip("WLAN".encode_utf16()) {
            *place = unit;
        }
        assert_eq!(text(&wide), "WLAN", "and the padding is not part of it");
        assert_eq!(text(&[]), "");
    }

    #[test]
    fn the_digest_names_no_adapter() {
        let guid = [
            0x9e, 0x11, 0x6f, 0x4a, 0x2c, 0x77, 0x40, 0x1b, 0x9a, 0x5d, 0x3e, 0x61, 0x08, 0xd4,
            0xb2, 0x07,
        ];
        let mark = mark_of(&guid);

        assert_eq!(mark.len(), crate::fingerprint::FINGERPRINT);
        assert!(
            mark.chars().all(|letter| letter.is_ascii_hexdigit()),
            "{mark}"
        );
        assert_eq!(mark, mark_of(&guid), "and it is the same tomorrow");

        let other = [0x9e, 0x11, 0x6f, 0x4b, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        assert_ne!(mark, mark_of(&other), "one byte apart is a different card");
    }

    #[test]
    #[cfg(windows)]
    fn the_machine_names_its_interfaces() {
        // Reads the running machine: one documented call, no rights,
        // nothing written.
        let found = list();

        for interface in &found {
            assert!(!interface.name.is_empty(), "{interface:?}");
            assert_eq!(
                interface.fingerprint.as_ref().map(String::len),
                Some(crate::fingerprint::FINGERPRINT),
                "{interface:?}"
            );
            assert!(
                interface.link_in.is_none_or(|bits| bits > 0),
                "{interface:?}"
            );
        }

        // A machine that talks to anything has at least one; one that has
        // none is a machine this test cannot say anything about.
        if let Some(connected) = found.iter().find(|interface| interface.connected) {
            assert!(
                connected.in_bytes > 0 || connected.out_bytes > 0,
                "a connected interface has carried something: {connected:?}"
            );
        }
    }

    #[test]
    #[cfg(windows)]
    fn two_interfaces_are_told_apart_and_each_stays_itself() {
        let found = list();
        let marks: Vec<Option<String>> = found
            .iter()
            .map(|interface| interface.fingerprint.clone())
            .collect();

        for (index, mark) in marks.iter().enumerate() {
            assert!(
                !marks[index + 1..].contains(mark),
                "every interface has its own digest: {marks:?}"
            );
        }
        // And reading twice says the same thing.
        let again: Vec<Option<String>> = list()
            .iter()
            .map(|interface| interface.fingerprint.clone())
            .collect();
        assert_eq!(marks, again);
    }
}
