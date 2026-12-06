// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The WLAN service, asked through `wlanapi.dll` (ADR-0279).
//!
//! The binding and nothing above it: the module is loaded, a client handle
//! opened, the interfaces listed as Windows gives them, three questions
//! asked of one of them, and a search started and read. It knows nothing of
//! HardwareCockpit's sensors, of the digest an interface is recognised by, or of
//! what a standard is called - that is the hardware layer's, in
//! `hwcockpit-hw`'s `network/wireless.rs`.
//!
//! What it does know is where a frequency lies ([`channel_of`]), because
//! that is a fact of IEEE 802.11 and not a way of drawing: each band counts
//! its channels from its own base, so the number alone says nothing and the
//! frequency says both.
//!
//! **Two callers, one binding** (ADR-0279): the service reads this
//! machine's own connection through the hardware layer (ADR-0157), and the
//! window searches for the networks in range (ADR-0278). The window may do
//! that and the service may not, because the consent to precise location is
//! given to a process in a user's context and never to LocalSystem - which
//! is why this lives here, in the crate the window already depends on, and
//! not in the hardware layer the window must never carry.
//!
//! # Who may read what, as measured
//!
//! Measured on 2026-10-16 with `crates/hwcockpit-hw/examples/probe-wlan.rs`,
//! run as LocalSystem as the service is:
//!
//! - `wlan_intf_opcode_rssi` and `wlan_intf_opcode_channel_number` are
//!   answered whatever the location setting;
//! - `wlan_intf_opcode_current_connection`, where the PHY type comes from,
//!   is answered with location on and refused with `ERROR_ACCESS_DENIED`
//!   with location off - the opcode Microsoft puts behind the consent to
//!   precise location. The code is handed on as it came
//!   ([`ACCESS_DENIED`]), so that the caller can name the setting.
//!
//! The service's queries do not appear in the signed-in user's "recent
//! activity" of location (observed in the settings the same day: the
//! probe's run as the user is listed, its run as LocalSystem not).
//!
//! # Loaded, not linked
//!
//! `wlanapi.dll` is missing where the WLAN service is not installed - a
//! Windows Server without the feature. It is loaded from System32 when the
//! caller starts and every function looked up, as `ControlLib.dll` is in
//! `hwcockpit-hw`'s `gpu/igcl.rs`; without it there is nothing of the radio
//! and nothing else changes (hard rule 8). From System32 only, so that a
//! planted DLL beside the program is never loaded (threat T7 in the
//! security model, ADR-0249).
//!
//! # No identifier
//!
//! The GUID of an interface is handed back, because the caller needs it to
//! ask the next question - and goes no further than the caller's own
//! mapping. Neither the network's name nor the access point's address is
//! read here (ADR-0133).

use core::ffi::c_void;

use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, FreeLibrary, HANDLE, HMODULE};
use windows::Win32::NetworkManagement::WiFi::{
    DOT11_BSS_TYPE, DOT11_SSID, WLAN_BSS_ENTRY, WLAN_BSS_LIST, WLAN_CONNECTION_ATTRIBUTES,
    WLAN_INTERFACE_INFO, WLAN_INTERFACE_INFO_LIST, WLAN_INTF_OPCODE, WLAN_OPCODE_VALUE_TYPE,
    WLAN_RAW_DATA, dot11_BSS_type_any, wlan_interface_state_connected,
    wlan_intf_opcode_channel_number, wlan_intf_opcode_current_connection, wlan_intf_opcode_rssi,
};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::core::{BOOL, GUID, PCSTR, w};

/// What Windows answers a question with when the user has not consented to
/// precise location: `ERROR_ACCESS_DENIED`. A caller tells that refusal
/// apart from every other failure, because only this one has a setting
/// behind it that the user can change.
pub const ACCESS_DENIED: u32 = ERROR_ACCESS_DENIED.0;

/// The band a frequency lies in. The three count their channels from
/// their own base, so a channel's number alone says nothing (ADR-0157,
/// 3.1) - a frequency says both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Band {
    /// 2.4 GHz, channels counted from 2407 MHz.
    TwoPointFour,
    /// 5 GHz, counted from 5000 MHz.
    Five,
    /// 6 GHz, counted from 5950 MHz.
    Six,
}

impl Band {
    /// The band a centre frequency in megahertz lies in, or nothing where
    /// it lies in none this build knows - 60 GHz, or a frequency between
    /// the bands.
    #[must_use]
    pub fn of_megahertz(megahertz: u32) -> Option<Self> {
        match megahertz {
            2400..=2500 => Some(Self::TwoPointFour),
            5150..=5895 => Some(Self::Five),
            5925..=7125 => Some(Self::Six),
            _ => None,
        }
    }

    /// Where the band's channels are counted from, in megahertz.
    #[must_use]
    const fn base(self) -> u32 {
        match self {
            Self::TwoPointFour => 2407,
            Self::Five => 5000,
            Self::Six => 5950,
        }
    }

    /// The language-neutral code the protocol and the preferences carry.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::TwoPointFour => "2.4",
            Self::Five => "5",
            Self::Six => "6",
        }
    }

    /// The band of a code, for what was stored earlier.
    #[must_use]
    pub fn of_code(code: &str) -> Option<Self> {
        match code {
            "2.4" => Some(Self::TwoPointFour),
            "5" => Some(Self::Five),
            "6" => Some(Self::Six),
            _ => None,
        }
    }
}

/// The band and the channel's number of a centre frequency in megahertz,
/// or nothing where the frequency lies in no band this build knows.
///
/// Channels are counted in steps of five megahertz from each band's own
/// base, so the number comes back only for a frequency that sits on such a
/// step: 5580 MHz is channel 116 of 5 GHz, and 5582 MHz is nothing.
#[must_use]
pub fn channel_of(megahertz: u32) -> Option<(Band, u32)> {
    let band = Band::of_megahertz(megahertz)?;
    let above = megahertz.checked_sub(band.base())?;
    (above % 5 == 0 && above > 0).then_some((band, above / 5))
}

/// One network a search found: one BSS, which is one radio of one access
/// point. An access point with three bands is three of these.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    /// The network's name, as its octets decode. Empty where the network
    /// hides it.
    pub name: String,
    /// The centre frequency in megahertz - what the channel's number and
    /// the band are reckoned from.
    pub megahertz: u32,
    /// The signal's strength in dBm.
    pub signal_dbm: i32,
    /// The PHY type, as `DOT11_PHY_TYPE` numbers it.
    pub phy: i32,
    /// Whether the network is encrypted at all. Which kind - WPA2, WPA3,
    /// open - is in other information elements, which are not read.
    pub secured: bool,
    /// How wide its channel is in megahertz, where the beacon says: 20,
    /// 40, 80 or 160. **Nothing where it does not say** - a network of
    /// the 6 GHz band names its width in an element this build does not
    /// read, and one that names none at all is simply silent. A width
    /// that was guessed would be the one thing in a picture of the
    /// spectrum that could be wrong without anybody seeing it.
    pub width_mhz: Option<u32>,
    /// Whether this is the BSS this machine is connected to. Compared
    /// inside this module by the address, which goes no further.
    pub connected: bool,
    /// What Windows makes of the signal, 0 to 100 - its own mapping of
    /// the dBm onto a share, which it also shows in its own list.
    pub quality: u32,
    /// How busy the channel is, in per cent, where the beacon says
    /// (BSS Load). Nothing where it does not.
    pub busy_percent: Option<u32>,
    /// How many stations are on this access point, where the beacon
    /// says (BSS Load).
    pub clients: Option<u32>,
    /// How many spatial streams the access point says it can send,
    /// out of the MCS set of the newest element it carries.
    pub streams: Option<u32>,
    /// The highest rate those streams reach at this width, in tenths
    /// of a megabit a second. **Reckoned from the standard's tables**,
    /// not read: no beacon carries it. What such an access point can
    /// do at its best, not what this machine would get.
    pub top_rate: Option<u32>,
}

/// One wireless interface, as the WLAN service lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// What the card calls itself - the same description the service
    /// reports for the interface, which is how a caller holding two
    /// cards apart says which of them to search with.
    pub description: String,
    /// What names the interface in every further call. Windows' own
    /// identifier; it is not an identifier of the user's and goes no
    /// further than the caller's mapping.
    pub guid: GUID,
    /// Whether the WLAN service calls it connected.
    pub connected: bool,
}

type FnOpen = unsafe extern "system" fn(u32, *const c_void, *mut u32, *mut HANDLE) -> u32;
type FnClose = unsafe extern "system" fn(HANDLE, *const c_void) -> u32;
type FnEnum =
    unsafe extern "system" fn(HANDLE, *const c_void, *mut *mut WLAN_INTERFACE_INFO_LIST) -> u32;
type FnQuery = unsafe extern "system" fn(
    HANDLE,
    *const GUID,
    WLAN_INTF_OPCODE,
    *const c_void,
    *mut u32,
    *mut *mut c_void,
    *mut WLAN_OPCODE_VALUE_TYPE,
) -> u32;
type FnFree = unsafe extern "system" fn(*const c_void);
type FnScan = unsafe extern "system" fn(
    HANDLE,
    *const GUID,
    *const DOT11_SSID,
    *const WLAN_RAW_DATA,
    *const c_void,
) -> u32;
type FnBssList = unsafe extern "system" fn(
    HANDLE,
    *const GUID,
    *const DOT11_SSID,
    DOT11_BSS_TYPE,
    BOOL,
    *const c_void,
    *mut *mut WLAN_BSS_LIST,
) -> u32;

/// The client of Windows Vista and later (`WlanOpenHandle`).
const CLIENT_VERSION: u32 = 2;

/// How long a search may take: the four seconds a driver has to finish a
/// `WlanScan` by Microsoft's logo requirements. The wait itself is the
/// caller's - nothing here sleeps, because the window asks from a thread
/// of its own and the service never asks at all.
pub const SEARCH_SECONDS: u64 = 4;

/// The bit of `usCapabilityInformation` that says a network is encrypted
/// (Privacy, IEEE 802.11). Which kind of encryption is not in it - that is
/// in the information elements, which are not read.
const PRIVACY_BIT: u16 = 0x0010;

/// `wlanapi.dll`, freed when dropped - after the client handle, since a
/// field is dropped after the structure holding it.
struct Module(HMODULE);

impl Drop for Module {
    fn drop(&mut self) {
        // SAFETY: the module came from LoadLibraryExW and is freed once.
        let _ = unsafe { FreeLibrary(self.0) };
    }
}

/// The WLAN service, asked through `wlanapi.dll`.
pub struct Wlan {
    client: HANDLE,
    close: FnClose,
    enumerate: FnEnum,
    query: FnQuery,
    free: FnFree,
    scan: FnScan,
    bss_list: FnBssList,
    /// Held only to be freed, and last.
    _module: Module,
}

// SAFETY: the client handle names a session with the WLAN service, not
// anything of the thread that opened it, and the calls made through it take
// it as their whole context - no notification is registered, so no context
// of this crate's is handed to the service and no callback arrives
// anywhere. The function pointers point into the module this value holds,
// which is freed only after the handle is closed. Moving the value hands
// all of it over at once; it is not `Sync`, so no two threads call into it
// together.
unsafe impl Send for Wlan {}

impl std::fmt::Debug for Wlan {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("wireless::Wlan")
            .finish_non_exhaustive()
    }
}

impl Drop for Wlan {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by `WlanOpenHandle` and is closed
        // once, here, before the module is freed.
        let _ = unsafe { (self.close)(self.client, std::ptr::null()) };
    }
}

/// Looks a function up in the module, or gives up on the whole.
macro_rules! resolve {
    ($module:expr, $name:literal, $ty:ty) => {{
        // SAFETY: `$module` is loaded; the name is a null terminated
        // literal.
        let address = unsafe { GetProcAddress($module, PCSTR(concat!($name, "\0").as_ptr())) };
        // SAFETY: `wlanapi.dll` exports this function with the signature
        // `wlanapi.h` declares, which `$ty` copies from the `windows`
        // crate's own binding; the transmute only changes the pointer's
        // type.
        unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(address?) }
    }};
}

impl Wlan {
    /// The WLAN service, or nothing where there is no `wlanapi.dll` or no
    /// service to open a handle to.
    #[must_use]
    pub fn open() -> Option<Self> {
        // SAFETY: the name is a null terminated literal. From System32
        // only, so that a planted DLL beside the program is never loaded
        // (threat T7 in the security model).
        let module = Module(
            unsafe { LoadLibraryExW(w!("wlanapi.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
                .ok()?,
        );
        let open = resolve!(module.0, "WlanOpenHandle", FnOpen);
        let close = resolve!(module.0, "WlanCloseHandle", FnClose);
        let enumerate = resolve!(module.0, "WlanEnumInterfaces", FnEnum);
        let query = resolve!(module.0, "WlanQueryInterface", FnQuery);
        let free = resolve!(module.0, "WlanFreeMemory", FnFree);
        let scan = resolve!(module.0, "WlanScan", FnScan);
        let bss_list = resolve!(module.0, "WlanGetNetworkBssList", FnBssList);

        let mut negotiated = 0u32;
        let mut client = HANDLE::default();
        // SAFETY: both out-pointers are valid; the reserved one is null.
        let opened = unsafe {
            open(
                CLIENT_VERSION,
                std::ptr::null(),
                &raw mut negotiated,
                &raw mut client,
            )
        };
        (opened == 0).then_some(Self {
            client,
            close,
            enumerate,
            query,
            free,
            scan,
            bss_list,
            _module: module,
        })
    }

    /// The interfaces the WLAN service knows, in the order it lists them.
    #[must_use]
    pub fn interfaces(&self) -> Vec<Found> {
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        // SAFETY: the client is open; `list` receives memory the API
        // allocates, freed below.
        let listed = unsafe { (self.enumerate)(self.client, std::ptr::null(), &raw mut list) };
        if listed != 0 || list.is_null() {
            return Vec::new();
        }
        // SAFETY: the call succeeded, so `list` points at the list it
        // filled in.
        let count = usize::try_from(unsafe { (*list).dwNumberOfItems }).unwrap_or(0);
        // SAFETY: the entries are laid out from `InterfaceInfo` on, the C
        // idiom of an array at the end of a structure.
        let first = unsafe { (&raw const (*list).InterfaceInfo).cast::<WLAN_INTERFACE_INFO>() };
        let mut found = Vec::with_capacity(count);
        for index in 0..count {
            // SAFETY: `index` is below the count the API reported.
            let entry = unsafe { first.add(index) };
            // SAFETY: an entry of the list, read before it is freed.
            let info = unsafe { &*entry };
            found.push(Found {
                description: described(&info.strInterfaceDescription),
                guid: info.InterfaceGuid,
                connected: info.isState == wlan_interface_state_connected,
            });
        }
        // SAFETY: allocated by `WlanEnumInterfaces`, freed once.
        unsafe { (self.free)(list.cast_const().cast()) };
        found
    }

    /// The signal's strength in dBm (`wlan_intf_opcode_rssi`).
    ///
    /// # Errors
    ///
    /// The code Windows refused with, or `0` where it answered with
    /// nothing. This opcode needs no location consent (see the module).
    pub fn rssi(&self, guid: &GUID) -> Result<i32, u32> {
        self.number(guid, wlan_intf_opcode_rssi)
    }

    /// The channel's number (`wlan_intf_opcode_channel_number`).
    ///
    /// # Errors
    ///
    /// As [`Self::rssi`]; this opcode needs no location consent either.
    pub fn channel(&self, guid: &GUID) -> Result<i32, u32> {
        self.number(guid, wlan_intf_opcode_channel_number)
    }

    /// The PHY type of the connection, as `DOT11_PHY_TYPE` numbers it
    /// (`wlan_intf_opcode_current_connection`).
    ///
    /// # Errors
    ///
    /// [`ACCESS_DENIED`] where the user has not consented to precise
    /// location - the one question of the three that is behind that
    /// consent -, another code where Windows refused for another reason,
    /// or `0` where the block it answered with was too small to hold the
    /// attributes.
    pub fn phy_type(&self, guid: &GUID) -> Result<i32, u32> {
        let (pointer, size) = self.block(guid, wlan_intf_opcode_current_connection)?;
        let phy = (size >= size_of::<WLAN_CONNECTION_ATTRIBUTES>()).then(|| {
            // SAFETY: the API answered this opcode with a block at least as
            // large as the structure it documents for it; read, not kept.
            let attributes = unsafe { &*pointer.cast::<WLAN_CONNECTION_ATTRIBUTES>() };
            attributes.wlanAssociationAttributes.dot11PhyType.0
        });
        // SAFETY: allocated by `WlanQueryInterface`, freed once.
        unsafe { (self.free)(pointer) };
        phy.ok_or(0)
    }

    /// Asks the driver to search for the networks in range (`WlanScan`).
    ///
    /// **This transmits.** The driver may send probe requests, and a connection
    /// carrying data is slower while the search runs. It is started only where
    /// a user asked for it (ADR-0278), never by the service and never on a
    /// timer.
    ///
    /// The call returns at once; the result is read with [`Self::seen`]
    /// after at most [`SEARCH_SECONDS`]. The caller does that waiting.
    ///
    /// # Errors
    ///
    /// [`ACCESS_DENIED`] where the user has not consented to precise
    /// location, or another code Windows refused with.
    pub fn search(&self, guid: &GUID) -> Result<(), u32> {
        // SAFETY: the client is open and `guid` names one of its
        // interfaces; no SSID is given, so the driver chooses what it
        // probes, no information element is added to the probe requests,
        // and the reserved pointer is null.
        let code = unsafe {
            (self.scan)(
                self.client,
                guid,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
            )
        };
        if code == 0 { Ok(()) } else { Err(code) }
    }

    /// What the last search found (`WlanGetNetworkBssList`), in the order
    /// Windows lists it.
    ///
    /// The address of each BSS is read and compared with the one this
    /// machine is connected to, and then dropped: it is what tells the own
    /// connection from the rest, and it leaves this module in no other
    /// form (ADR-0133).
    ///
    /// # Errors
    ///
    /// [`ACCESS_DENIED`] where the user has not consented to precise
    /// location, or another code Windows refused with.
    pub fn seen(&self, guid: &GUID) -> Result<Vec<Seen>, u32> {
        let ours = self.connected_bssid(guid);
        let mut list: *mut WLAN_BSS_LIST = std::ptr::null_mut();
        // SAFETY: the client is open and `guid` names one of its
        // interfaces; no SSID narrows the list, every BSS type is asked
        // for, security is not used as a filter, the reserved pointer is
        // null, and `list` receives memory the API allocates, freed below.
        let code = unsafe {
            (self.bss_list)(
                self.client,
                guid,
                std::ptr::null(),
                dot11_BSS_type_any,
                BOOL(0),
                std::ptr::null(),
                &raw mut list,
            )
        };
        if code != 0 {
            if !list.is_null() {
                // SAFETY: allocated by the call even though it failed.
                unsafe { (self.free)(list.cast_const().cast()) };
            }
            return Err(code);
        }
        if list.is_null() {
            return Ok(Vec::new());
        }
        // SAFETY: the call succeeded, so `list` points at the list it
        // filled in.
        let count = usize::try_from(unsafe { (*list).dwNumberOfItems }).unwrap_or(0);
        // SAFETY: the entries are laid out from `wlanBssEntries` on, the C
        // idiom of an array at the end of a structure.
        let first = unsafe { (&raw const (*list).wlanBssEntries).cast::<WLAN_BSS_ENTRY>() };
        let mut seen = Vec::with_capacity(count);
        for index in 0..count {
            // SAFETY: `index` is below the count the API reported.
            let place = unsafe { first.add(index) };
            // SAFETY: an entry of the list, read before it is freed.
            let entry = unsafe { &*place };
            let load = load_of(place, entry.ulIeOffset, entry.ulIeSize);
            let width_mhz = width_of(place, entry.ulIeOffset, entry.ulIeSize);
            let (streams, top_rate) = elements_of(place, entry.ulIeOffset, entry.ulIeSize)
                .map_or((None, None), |elements| {
                    streams_and_rate(elements, width_mhz)
                });
            seen.push(Seen {
                name: name_of(&entry.dot11Ssid),
                megahertz: entry.ulChCenterFrequency / 1000,
                signal_dbm: entry.lRssi,
                phy: entry.dot11BssPhyType.0,
                secured: entry.usCapabilityInformation & PRIVACY_BIT != 0,
                width_mhz,
                quality: entry.uLinkQuality,
                busy_percent: load.map(|(_, busy)| busy),
                clients: load.map(|(clients, _)| clients),
                streams,
                top_rate,
                connected: ours.is_some_and(|ours| ours == entry.dot11Bssid),
            });
        }
        // SAFETY: allocated by `WlanGetNetworkBssList`, freed once.
        unsafe { (self.free)(list.cast_const().cast()) };
        Ok(seen)
    }

    /// The address of the BSS this interface is connected to, where it is
    /// connected and Windows answers. Never leaves this module.
    fn connected_bssid(&self, guid: &GUID) -> Option<[u8; 6]> {
        let (pointer, size) = self.block(guid, wlan_intf_opcode_current_connection).ok()?;
        let address = (size >= size_of::<WLAN_CONNECTION_ATTRIBUTES>()).then(|| {
            // SAFETY: the API answered this opcode with a block at least as
            // large as the structure it documents for it; read, not kept.
            let attributes = unsafe { &*pointer.cast::<WLAN_CONNECTION_ATTRIBUTES>() };
            attributes.wlanAssociationAttributes.dot11Bssid
        });
        // SAFETY: allocated by `WlanQueryInterface`, freed once.
        unsafe { (self.free)(pointer) };
        address
    }

    /// A number one opcode answers with: a LONG or a ULONG, read as the
    /// LONG both fit in for the values these opcodes take.
    fn number(&self, guid: &GUID, opcode: WLAN_INTF_OPCODE) -> Result<i32, u32> {
        let (pointer, size) = self.block(guid, opcode)?;
        let value = (size >= size_of::<i32>()).then(|| {
            // SAFETY: a block of at least four bytes, as the API documents
            // for these two opcodes.
            unsafe { pointer.cast::<i32>().read_unaligned() }
        });
        // SAFETY: allocated by `WlanQueryInterface`, freed once.
        unsafe { (self.free)(pointer) };
        value.ok_or(0)
    }

    /// The block one opcode answers with, or the code it was refused with.
    /// The caller frees the block.
    fn block(&self, guid: &GUID, opcode: WLAN_INTF_OPCODE) -> Result<(*const c_void, usize), u32> {
        let mut size = 0u32;
        let mut data: *mut c_void = std::ptr::null_mut();
        // SAFETY: the client is open, `guid` names one of its interfaces,
        // the out-pointers are valid, the reserved pointer is null and the
        // value type is not asked for.
        let code = unsafe {
            (self.query)(
                self.client,
                guid,
                opcode,
                std::ptr::null(),
                &raw mut size,
                &raw mut data,
                std::ptr::null_mut(),
            )
        };
        if code != 0 {
            if !data.is_null() {
                // SAFETY: allocated by the call even though it failed.
                unsafe { (self.free)(data.cast_const()) };
            }
            return Err(code);
        }
        if data.is_null() {
            return Err(0);
        }
        Ok((data.cast_const(), usize::try_from(size).unwrap_or(0)))
    }
}

/// The identifier of the HT Operation element (IEEE 802.11, table of
/// element IDs), which says whether a channel is 20 or 40 MHz wide.
const HT_OPERATION: u8 = 61;

/// The VHT Operation element, which says 80, 160 or 80+80.
const VHT_OPERATION: u8 = 192;

/// BSS Load: how many stations are on this access point and how busy
/// its channel is. Many send it; it is the one number that says whether
/// a channel is not only full but working.
const BSS_LOAD: u8 = 11;

/// The HT Capabilities element, which carries the supported MCS set:
/// which of the eight rates per stream the access point can send, for
/// as many streams as it has.
const HT_CAPABILITIES: u8 = 45;

/// VHT Capabilities, whose MCS map gives two bits per stream.
const VHT_CAPABILITIES: u8 = 191;

/// HE Capabilities, by its extension identifier, whose MCS map is the
/// VHT one's shape again.
const HE_CAPABILITIES: u8 = 35;

/// The highest rate one stream carries, in tenths of a megabit a
/// second, for each width of each generation - the top of the
/// standard's own MCS tables, at the shortest guard interval the
/// generation allows.
///
/// Read as: a 2x2 access point on 80 MHz of Wi-Fi 6 sends twice 600.4,
/// which is the 1201 Mbit/s such a one reports of itself. Only the top
/// of each table is kept: what a beacon says it can do at its best is
/// the number a list of networks shows, and every lower rate of the
/// same table would need the whole table to be carried.
const TOPS: [(Generation, [u32; 4]); 3] = [
    // 20, 40, 80, 160 MHz. HT has only the first two.
    (Generation::Ht, [722, 1500, 0, 0]),
    (Generation::Vht, [867, 2000, 4333, 8667]),
    (Generation::He, [1434, 2868, 6004, 12010]),
];

/// Which generation a rate is reckoned by: the newest the beacon's
/// elements name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Generation {
    Ht,
    Vht,
    He,
}

/// The identifier that says the real one follows as the first byte of
/// the body: how the standard numbers its newer elements past 255.
const EXTENSION: u8 = 255;

/// HE Operation, of Wi-Fi 6: its last part says how wide a 6 GHz
/// channel is, which no older element names.
const HE_OPERATION: u8 = 36;

/// EHT Operation, of Wi-Fi 7, which adds 320 MHz to the widths.
const EHT_OPERATION: u8 = 106;

/// How wide a BSS's channel is, out of the information elements the
/// beacon carried, or nothing where they do not say.
///
/// The elements lie in the same block the entry does, `ulIeOffset` bytes
/// from its start; each is an identifier, a length and that many bytes.
/// Read: HT Operation for 40 MHz, VHT Operation for 80 and 160, HE
/// Operation for the 6 GHz band, and EHT Operation for Wi-Fi 7 and its
/// 320 MHz. A network whose elements name no width at all comes back
/// without one rather than with 20.
fn width_of(entry: *const WLAN_BSS_ENTRY, offset: u32, size: u32) -> Option<u32> {
    widest(elements_of(entry, offset, size)?)
}

/// The beacon's elements as bytes: they lie in the same block the entry
/// does, `ulIeOffset` from its start and `ulIeSize` long.
///
/// # Safety of the reading
///
/// The slice borrows the block the API allocated for the list, which is
/// alive until it is freed - after every reader has run.
fn elements_of<'a>(entry: *const WLAN_BSS_ENTRY, offset: u32, size: u32) -> Option<&'a [u8]> {
    let (offset, size) = (usize::try_from(offset).ok()?, usize::try_from(size).ok()?);
    if size == 0 {
        return None;
    }
    // SAFETY: the API lays the elements in the block it allocated for
    // the entry, `offset` bytes from the entry's own start, so the
    // place is inside that block.
    let place = unsafe { entry.cast::<u8>().add(offset) };
    // SAFETY: `size` bytes from there are the elements the API put
    // there, read while the list is not yet freed, as bytes and
    // without alignment of any kind.
    Some(unsafe { std::slice::from_raw_parts(place, size) })
}

/// The width a two-bit field of HE's 6 GHz information names, and the
/// two centre frequencies that tell 160 from 80+80 apart.
fn he_width(kind: u8, first: u8, second: u8) -> u32 {
    match kind {
        0 => 20,
        1 => 40,
        2 => 80,
        _ => {
            if second != 0 && first.abs_diff(second) == 8 {
                160
            } else {
                80
            }
        }
    }
}

/// What an HE Operation element says, where it carries the 6 GHz
/// information at all - a 5 GHz access point does not, and names its
/// width in VHT Operation beside this one.
///
/// The fixed part is six bytes; what follows it is there or not by three
/// bits of the first three: VHT Operation Information (three bytes),
/// the co-hosted BSSID indicator (one), and the 6 GHz information (five),
/// in that order.
fn he_operation(body: &[u8]) -> Option<u32> {
    let (&second, &third) = (body.get(1)?, body.get(2)?);
    if third & 0b10 == 0 {
        return None;
    }
    let mut at = 6_usize;
    if second & 0b0100_0000 != 0 {
        at += 3;
    }
    if second & 0b1000_0000 != 0 {
        at += 1;
    }
    // Primary channel, control, the two centres, the lowest rate.
    let control = *body.get(at.checked_add(1)?)?;
    let first = *body.get(at.checked_add(2)?)?;
    let last = *body.get(at.checked_add(3)?)?;
    Some(he_width(control & 0b11, first, last))
}

/// What an EHT Operation element says. Its first byte tells whether the
/// part that carries the width is there; the width is three bits, and
/// Wi-Fi 7 adds 320 MHz to the list.
fn eht_operation(body: &[u8]) -> Option<u32> {
    if body.first()? & 0b1 == 0 {
        return None;
    }
    // One byte of parameters, four of the MCS set, then the control.
    let control = *body.get(5)?;
    Some(match control & 0b111 {
        0 => 20,
        1 => 40,
        2 => 80,
        3 => 160,
        _ => 320,
    })
}

/// How many streams the access point says it can send, out of the MCS
/// set of the newest element it carries, and the highest rate that many
/// streams reach at this width.
///
/// **Reckoned, not read.** The streams come out of the beacon; the rate
/// is what the standard's tables give for that many streams at that
/// width, and no access point sends it as a number. It is what such a
/// one can do at its best, not what this machine would get.
fn streams_and_rate(elements: &[u8], width_mhz: Option<u32>) -> (Option<u32>, Option<u32>) {
    let Some((generation, streams)) = streams_of(elements) else {
        return (None, None);
    };
    let Some(width_mhz) = width_mhz else {
        return (Some(streams), None);
    };
    let place = match width_mhz {
        20 => 0,
        40 => 1,
        80 => 2,
        160 | 320 => 3,
        _ => return (Some(streams), None),
    };
    let top = TOPS
        .iter()
        .find(|(named, _)| *named == generation)
        .and_then(|(_, tops)| tops.get(place).copied())
        .filter(|top| *top > 0);
    (Some(streams), top.map(|top| top * streams))
}

/// The newest generation the elements name and how many streams its MCS
/// set claims.
fn streams_of(mut elements: &[u8]) -> Option<(Generation, u32)> {
    let mut found: Option<(Generation, u32)> = None;
    let mut take = |generation, streams| {
        if streams > 0 && found.is_none_or(|(had, _)| newer(generation, had)) {
            found = Some((generation, streams));
        }
    };
    while let Some((&id, rest)) = elements.split_first() {
        let (&length, rest) = rest.split_first()?;
        let (body, after) = rest.split_at_checked(usize::from(length))?;
        match id {
            // The first four bytes of the supported MCS set are the
            // rates of streams one to four, a byte of eight each; a
            // stream that carries none is not there.
            HT_CAPABILITIES => {
                let streams = body
                    .get(3..7)
                    .map_or(0, |set| set.iter().filter(|&&byte| byte != 0).count());
                take(Generation::Ht, u32::try_from(streams).unwrap_or(0));
            }
            // Two bits a stream, eight streams in two bytes; 3 is "this
            // one is not supported".
            VHT_CAPABILITIES => {
                take(Generation::Vht, mapped(body.get(4..6)));
            }
            // The MCS map stands after the fixed part, which is the
            // extension's identifier, six of capabilities and eleven
            // of PHY.
            EXTENSION if body.first() == Some(&HE_CAPABILITIES) => {
                take(Generation::He, mapped(body.get(18..20)));
            }
            _ => {}
        }
        elements = after;
    }
    found
}

/// How many streams a two-bit map claims: the pairs from the lowest up,
/// counted until the first that says "not supported".
fn mapped(map: Option<&[u8]>) -> u32 {
    let Some(&[low, high]) = map else {
        return 0;
    };
    let map = u16::from_le_bytes([low, high]);
    (0..8)
        .take_while(|stream| (map >> (stream * 2)) & 0b11 != 0b11)
        .count()
        .try_into()
        .unwrap_or(0)
}

/// Whether one generation is newer than another.
fn newer(one: Generation, than: Generation) -> bool {
    let rank = |generation| match generation {
        Generation::Ht => 0,
        Generation::Vht => 1,
        Generation::He => 2,
    };
    rank(one) > rank(than)
}

/// How many stations and how busy the channel is, out of the BSS Load
/// element, or nothing where the beacon does not carry one.
fn load_of(entry: *const WLAN_BSS_ENTRY, offset: u32, size: u32) -> Option<(u32, u32)> {
    loaded(elements_of(entry, offset, size)?)
}

/// The BSS Load element's two numbers: the station count, two bytes, and
/// the channel's use as a 255th, which is said as a share of a hundred.
fn loaded(mut elements: &[u8]) -> Option<(u32, u32)> {
    while let Some((&id, rest)) = elements.split_first() {
        let (&length, rest) = rest.split_first()?;
        let (body, after) = rest.split_at_checked(usize::from(length))?;
        if id == BSS_LOAD {
            let (&low, &high, &busy) = (body.first()?, body.get(1)?, body.get(2)?);
            let clients = u32::from(u16::from_le_bytes([low, high]));
            // 255 is "wholly busy"; said as a share of a hundred, rounded.
            let busy = (u32::from(busy) * 100 + 127) / 255;
            return Some((clients, busy));
        }
        elements = after;
    }
    None
}

/// The width the elements name, read as bytes so that it can be tested
/// without a radio.
fn widest(mut elements: &[u8]) -> Option<u32> {
    let mut width = None;
    while let Some((&id, rest)) = elements.split_first() {
        let (&length, rest) = rest.split_first()?;
        let length = usize::from(length);
        let (body, after) = rest.split_at_checked(length)?;
        match id {
            // The element is there, so the width is named: 20 unless
            // byte 1 says otherwise - bits 0 and 1 where the second
            // channel lies, 0 for nowhere, and bit 2 whether the station
            // may use both.
            //
            // **20 and not "unnamed"**: measured on 2026-11-22, every
            // 2.4 GHz network around this machine sends this element
            // with no second channel, and reading that as "says nothing"
            // left them all without a width.
            HT_OPERATION => {
                let named = body
                    .get(1)
                    .is_some_and(|second| second & 0b11 != 0 && second & 0b100 != 0);
                let named = if named { 40 } else { 20 };
                width = Some(width.map_or(named, |had: u32| had.max(named)));
            }
            // Byte 0: 0 for 20 or 40, 1 for 80, 160 or 80+80, which the
            // two centre frequencies then tell apart - eight channels
            // apart is one 160, further apart is two 80s.
            VHT_OPERATION => {
                if let (Some(&kind), Some(&first), Some(&second)) =
                    (body.first(), body.get(1), body.get(2))
                    && kind == 1
                {
                    let wide = second != 0 && first.abs_diff(second) == 8;
                    width = Some(if wide { 160 } else { 80 });
                }
            }
            // The newer elements, whose real identifier is the first
            // byte of the body.
            EXTENSION => {
                let widest = match body.split_first() {
                    Some((&HE_OPERATION, rest)) => he_operation(rest),
                    Some((&EHT_OPERATION, rest)) => eht_operation(rest),
                    _ => None,
                };
                if let Some(named) = widest {
                    width = Some(width.map_or(named, |had: u32| had.max(named)));
                }
            }
            _ => {}
        }
        elements = after;
    }
    width
}

/// What a card calls itself, out of the wide characters Windows pads the
/// field with.
fn described(field: &[u16]) -> String {
    let end = field
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(field.len());
    String::from_utf16_lossy(field.get(..end).unwrap_or_default())
}

/// A network's name out of the octets Windows reports, which are not
/// promised to be text: read as UTF-8, with whatever is not left as the
/// replacement character. Empty where the network hides its name.
fn name_of(ssid: &DOT11_SSID) -> String {
    let length = usize::try_from(ssid.uSSIDLength)
        .unwrap_or(0)
        .min(ssid.ucSSID.len());
    ssid.ucSSID
        .get(..length)
        .map(|octets| String::from_utf8_lossy(octets).into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The frequencies of 2.4 and 5 GHz are ones the search answered with
    /// on 2026-11-22 (`docs/03-hardware/storage-memory-network.md`, "The
    /// search for networks in range"), which is where the band's reckoning
    /// was measured rather than assumed.
    #[test]
    fn a_frequency_names_its_band_and_its_channel() {
        assert_eq!(channel_of(2412), Some((Band::TwoPointFour, 1)));
        assert_eq!(channel_of(2462), Some((Band::TwoPointFour, 11)));
        assert_eq!(channel_of(5180), Some((Band::Five, 36)));
        assert_eq!(channel_of(5580), Some((Band::Five, 116)));
        assert_eq!(channel_of(6135), Some((Band::Six, 37)));
    }

    #[test]
    fn a_frequency_in_no_band_names_nothing() {
        // Between the bands, below them, and 60 GHz.
        for megahertz in [0, 1000, 2600, 5900, 5920, 60480] {
            assert_eq!(Band::of_megahertz(megahertz), None, "{megahertz}");
            assert_eq!(channel_of(megahertz), None, "{megahertz}");
        }
    }

    /// A frequency that is not on a five megahertz step from its band's
    /// base is no channel of that band, and is said to be none rather than
    /// rounded to the nearest.
    #[test]
    fn a_frequency_beside_the_steps_is_no_channel() {
        assert_eq!(Band::of_megahertz(5582), Some(Band::Five));
        assert_eq!(channel_of(5582), None);
        // The base itself would be channel 0, which no band has.
        assert_eq!(channel_of(5000), None);
    }

    #[test]
    fn the_codes_survive_being_stored_and_read_back() {
        for band in [Band::TwoPointFour, Band::Five, Band::Six] {
            assert_eq!(Band::of_code(band.code()), Some(band), "{band:?}");
        }
        assert_eq!(Band::of_code("2,4"), None);
        assert_eq!(Band::of_code(""), None);
    }

    /// An element is an identifier, a length and that many bytes; the
    /// width comes out of the two that name one, and a run of elements
    /// that names none comes out empty.
    #[test]
    fn the_width_comes_out_of_the_elements_that_name_one() {
        // Nothing at all, and elements that say nothing of width: the
        // SSID (0) and the supported rates (1).
        assert_eq!(widest(&[]), None);
        assert_eq!(
            widest(&[0, 4, b'N', b'e', b't', b'z', 1, 2, 0x82, 0x84]),
            None
        );

        // HT Operation: the second channel above, both of them in use.
        assert_eq!(widest(&[HT_OPERATION, 2, 36, 0b101]), Some(40));
        // The same element with no second channel, or with one the
        // station may not use: 20, which is what it says, and not
        // nothing - every 2.4 GHz network measured sends it this way.
        assert_eq!(widest(&[HT_OPERATION, 2, 36, 0b100]), Some(20));
        assert_eq!(widest(&[HT_OPERATION, 2, 36, 0b001]), Some(20));

        // VHT Operation: one 80 wide, and two centres eight channels
        // apart, which is one 160.
        assert_eq!(widest(&[VHT_OPERATION, 3, 1, 42, 0]), Some(80));
        assert_eq!(widest(&[VHT_OPERATION, 3, 1, 50, 58]), Some(160));
        // Two centres further apart are two 80s, which is 80 here.
        assert_eq!(widest(&[VHT_OPERATION, 3, 1, 42, 106]), Some(80));
        // Kind 0 is 20 or 40, which this element does not decide; HT
        // Operation beside it does.
        assert_eq!(widest(&[VHT_OPERATION, 3, 0, 42, 0]), None);
        assert_eq!(
            widest(&[VHT_OPERATION, 3, 0, 42, 0, HT_OPERATION, 2, 36, 0b101]),
            Some(40)
        );

        // Both, as a 5 GHz access point sends them: the wider wins.
        assert_eq!(
            widest(&[HT_OPERATION, 2, 36, 0b101, VHT_OPERATION, 3, 1, 42, 0]),
            Some(80)
        );
    }

    /// HE Operation names a 6 GHz channel's width, which no older
    /// element does. Its fixed part is six bytes; what stands between it
    /// and the 6 GHz information is there or not by three bits.
    #[test]
    fn he_operation_names_the_width_of_a_6_ghz_channel() {
        // Parameters with the 6 GHz bit alone, then the fixed six bytes,
        // then primary channel, control, the two centres and the rate.
        let plain = |control: u8, first: u8, second: u8| {
            vec![
                EXTENSION,
                12,
                HE_OPERATION,
                0,
                0,
                0b10,
                0,
                0,
                0,
                37,
                control,
                first,
                second,
                0,
            ]
        };
        assert_eq!(widest(&plain(0, 39, 0)), Some(20));
        assert_eq!(widest(&plain(1, 39, 0)), Some(40));
        assert_eq!(widest(&plain(2, 39, 0)), Some(80));
        // Three is 160 where the two centres lie eight channels apart,
        // and two 80s where they lie further.
        assert_eq!(widest(&plain(3, 39, 47)), Some(160));
        assert_eq!(widest(&plain(3, 39, 103)), Some(80));

        // Without the 6 GHz bit the element says nothing: a 5 GHz access
        // point names its width in VHT Operation beside this one.
        let mut without = plain(3, 39, 47);
        if let Some(bit) = without.get_mut(5) {
            *bit = 0;
        }
        assert_eq!(widest(&without), None);
    }

    /// What stands before the 6 GHz information moves it along: VHT
    /// Operation Information is three bytes, the co-hosted indicator one.
    #[test]
    fn he_operation_counts_what_stands_before_its_6_ghz_part() {
        let mut with_both = vec![EXTENSION, 16, HE_OPERATION, 0, 0b1100_0000, 0b10, 0, 0, 0];
        with_both.extend([1, 42, 0]); // VHT Operation Information
        with_both.extend([3]); // the co-hosted indicator
        with_both.extend([37, 2, 39, 0, 0]); // the 6 GHz information
        assert_eq!(widest(&with_both), Some(80));
    }

    /// EHT Operation adds 320 MHz, and says by its first byte whether it
    /// carries the part that names a width at all.
    #[test]
    fn eht_operation_names_the_widths_of_wifi_7() {
        let plain =
            |control: u8| vec![EXTENSION, 9, EHT_OPERATION, 0b1, 0, 0, 0, 0, control, 39, 0];
        for (control, named) in [(0, 20), (1, 40), (2, 80), (3, 160), (4, 320)] {
            assert_eq!(widest(&plain(control)), Some(named), "{control}");
        }
        // Without the bit that says the information is there, nothing.
        let mut without = plain(4);
        if let Some(bit) = without.get_mut(3) {
            *bit = 0;
        }
        assert_eq!(widest(&without), None);
    }

    /// An extension this build does not know is stepped over, and what
    /// another element said is kept.
    #[test]
    fn an_extension_this_build_does_not_know_is_stepped_over() {
        let mut elements = vec![EXTENSION, 3, 23, 0, 0];
        elements.extend([VHT_OPERATION, 3, 1, 42, 0]);
        assert_eq!(widest(&elements), Some(80));
        assert_eq!(widest(&[EXTENSION, 0]), None);
    }

    /// BSS Load: two bytes of stations and one of how busy the channel
    /// is, counted in 255ths and said as a share of a hundred.
    #[test]
    fn bss_load_says_how_many_stations_and_how_busy() {
        assert_eq!(loaded(&[BSS_LOAD, 5, 3, 0, 0, 0, 0]), Some((3, 0)));
        assert_eq!(loaded(&[BSS_LOAD, 5, 3, 0, 255, 0, 0]), Some((3, 100)));
        // A quarter of 255, and a half.
        assert_eq!(loaded(&[BSS_LOAD, 5, 0, 0, 64, 0, 0]), Some((0, 25)));
        assert_eq!(loaded(&[BSS_LOAD, 5, 0, 0, 128, 0, 0]), Some((0, 50)));
        // Two bytes of stations, so more than 255 of them is read whole.
        assert_eq!(loaded(&[BSS_LOAD, 5, 0x2C, 0x01, 0, 0, 0]), Some((300, 0)));
    }

    /// A beacon without the element says nothing of either, and the run
    /// steps over the elements that are not it.
    #[test]
    fn a_beacon_without_the_element_says_nothing_of_the_load() {
        assert_eq!(loaded(&[]), None);
        assert_eq!(loaded(&[0, 4, b'N', b'e', b't', b'z']), None);
        assert_eq!(
            loaded(&[0, 2, b'h', b'i', BSS_LOAD, 5, 7, 0, 51, 0, 0]),
            Some((7, 20)),
            "found after one that is not it"
        );
        // Truncated: nothing rather than half of it.
        assert_eq!(loaded(&[BSS_LOAD, 5, 3, 0]), None);
        assert_eq!(
            loaded(&[BSS_LOAD, 2, 3, 0]),
            None,
            "too short to hold the use"
        );
    }

    /// The MCS set of HT names a stream by a byte that is not zero;
    /// VHT and HE name one by two bits that are not three.
    #[test]
    fn the_mcs_set_says_how_many_streams() {
        // HT Capabilities: two of information, then the set; two
        // streams carry rates, the other two do not.
        let ht = |first: u8, second: u8| {
            vec![
                HT_CAPABILITIES,
                26,
                0,
                0,
                0,
                first,
                second,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
            ]
        };
        assert_eq!(streams_of(&ht(0xFF, 0xFF)), Some((Generation::Ht, 2)));
        assert_eq!(streams_of(&ht(0xFF, 0)), Some((Generation::Ht, 1)));

        // Two bits a stream: 0b1010 is two streams at MCS 0-9 and
        // 0-9, then 0b11 for the rest.
        let map = |value: u16| {
            let [low, high] = value.to_le_bytes();
            vec![
                VHT_CAPABILITIES,
                12,
                0,
                0,
                0,
                0,
                low,
                high,
                0,
                0,
                0,
                0,
                0,
                0,
            ]
        };
        assert_eq!(streams_of(&map(0xFFFA)), Some((Generation::Vht, 2)));
        assert_eq!(streams_of(&map(0xFFFF)), None, "none supported");

        // Nothing that names a stream at all.
        assert_eq!(streams_of(&[0, 2, b'h', b'i']), None);
    }

    /// The newest element wins: an access point that carries HT and VHT
    /// is reckoned by VHT.
    #[test]
    fn the_newest_element_names_the_generation() {
        let mut both = vec![HT_CAPABILITIES, 26, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0];
        both.resize(28, 0);
        both.extend([
            VHT_CAPABILITIES,
            12,
            0,
            0,
            0,
            0,
            0xFA,
            0xFF,
            0,
            0,
            0,
            0,
            0,
            0,
        ]);
        assert_eq!(streams_of(&both), Some((Generation::Vht, 2)));
    }

    /// The rate is the top of the standard's table for that width,
    /// times the streams - the number such an access point reports of
    /// itself. Nothing where the width is unknown.
    #[test]
    fn the_rate_is_the_top_of_the_table_times_the_streams() {
        let he = |streams: u16| {
            let map: u16 = (0..8).fold(0xFFFF, |map, stream| {
                if stream < streams {
                    map & !(0b11 << (stream * 2))
                } else {
                    map
                }
            });
            let [low, high] = map.to_le_bytes();
            // The identifier, six of MAC and eleven of PHY, then the
            // MCS map: eighteen bytes of body before it.
            let mut body = vec![EXTENSION, 20, HE_CAPABILITIES];
            body.resize(20, 0);
            body.push(low);
            body.push(high);
            body
        };
        // Two streams of Wi-Fi 6: 286.8 at 20 MHz, 573.5 at 40, 1201 at 80.
        assert_eq!(streams_and_rate(&he(2), Some(20)), (Some(2), Some(2868)));
        assert_eq!(streams_and_rate(&he(2), Some(40)), (Some(2), Some(5736)));
        assert_eq!(streams_and_rate(&he(2), Some(80)), (Some(2), Some(12008)));
        // One stream, and a width nobody named.
        assert_eq!(streams_and_rate(&he(1), Some(20)), (Some(1), Some(1434)));
        assert_eq!(streams_and_rate(&he(2), None), (Some(2), None));
        // Nothing that names a stream: neither number.
        assert_eq!(streams_and_rate(&[0, 1, b'x'], Some(80)), (None, None));
    }

    /// A length that runs past the end is a truncated element, and the
    /// run stops rather than reading what is not there.
    #[test]
    fn an_element_that_runs_past_the_end_ends_the_reading() {
        assert_eq!(widest(&[HT_OPERATION, 9, 36, 0b101]), None);
        assert_eq!(widest(&[HT_OPERATION]), None);
        // What was read before the broken one is kept.
        assert_eq!(
            widest(&[VHT_OPERATION, 3, 1, 42, 0, HT_OPERATION, 9, 36]),
            None,
            "the run gives up rather than keeping half of it"
        );
    }

    #[test]
    fn a_name_is_as_long_as_it_says_and_no_longer() {
        let mut ssid = DOT11_SSID {
            uSSIDLength: 4,
            ucSSID: [0; 32],
        };
        ssid.ucSSID
            .get_mut(..5)
            .expect("the array is 32 octets long")
            .copy_from_slice(b"Netzx");
        assert_eq!(name_of(&ssid), "Netz", "the fifth octet is past the length");

        ssid.uSSIDLength = 0;
        assert_eq!(name_of(&ssid), "", "a network that hides its name");

        // A length Windows could not mean, and octets that are not UTF-8.
        ssid.uSSIDLength = u32::MAX;
        assert_eq!(name_of(&ssid).len(), 32, "cut to the array it lies in");
        ssid.uSSIDLength = 2;
        ssid.ucSSID
            .get_mut(..2)
            .expect("the array is 32 octets long")
            .copy_from_slice(&[0xFF, 0xFE]);
        assert_eq!(name_of(&ssid), "\u{fffd}\u{fffd}");
    }
}
