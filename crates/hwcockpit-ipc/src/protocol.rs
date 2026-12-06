// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Messages of the protocol.
//!
//! Built on JSON-RPC 2.0 so third-party software can connect with standard
//! libraries (F-044). This module starts with the session handshake and the
//! error codes; the remaining methods follow with the service in M1.

use serde::{Deserialize, Serialize};

/// Version of the protocol.
///
/// Before 1.0 it must match exactly; afterwards new methods and fields are
/// compatible (`docs/02-architecture/ipc.md`).
pub const PROTOCOL_VERSION: u32 = 1;

/// Permission level of a session (ADR-0006).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub enum Right {
    /// Read: every interactively logged-on user.
    Read,
    /// Operate: controls, curves, profiles, calibration.
    Operate,
    /// Manage: permissions, emergency limits, hardware limits (ADR-0225).
    Manage,
    /// A right a newer service grants that this build does not know
    /// (ADR-0086). Shown as unknown by a client; never granted by this
    /// service, and never enough for anything it checks.
    #[serde(other)]
    Unknown,
}

/// Kind of client.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub enum ClientKind {
    /// HardwareCockpit's own user interface.
    Ui,
    /// HardwareCockpit's own command line.
    Cli,
    /// Third-party software.
    Api,
    /// Anything a newer service or client says that this build does not
    /// know (ADR-0086): read as this rather than failing the whole message.
    #[serde(other)]
    Unknown,
}

/// How a client introduces itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ClientInfo {
    /// Kind of client.
    pub kind: ClientKind,
    /// Name used for display and logging.
    pub name: String,
    /// Version of the client.
    pub version: String,
}

/// First message of a session (`session.hello`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct Hello {
    /// Protocol version spoken by the client.
    pub protocol: u32,
    /// Who is connecting.
    pub client: ClientInfo,
}

/// Service answer to [`Hello`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct HelloResult {
    /// Protocol version of the service.
    pub protocol: u32,
    /// Version of the service.
    pub server: String,
    /// Logged-on user as determined by the service.
    pub user: String,
    /// Permissions of this session.
    pub rights: Vec<Right>,
}

/// Answer to `system.info`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct SystemInfo {
    /// Version of the service.
    pub service: String,
    /// Protocol version it speaks.
    pub protocol: u32,
    /// Whether the kernel driver is usable, and which version.
    pub driver: DriverInfo,
    /// The monitoring chips that were found.
    pub chips: Vec<ChipInfo>,
    /// Every source that declares how far its readings are to be trusted
    /// (ADR-0047): the chips among them, and the processor where its register
    /// path is not the vendor's. Absent where there is none, and from a service
    /// before ADR-0047 was built.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<SourceTrust>,
    /// Language-neutral codes for anything the interface should point out.
    ///
    /// Codes, not sentences: the service does not translate (NF-012).
    pub warnings: Vec<String>,
    /// Where the service keeps its log, and whether the setting decides how
    /// much goes into it (ADR-0017).
    #[serde(default)]
    pub logging: LoggingInfo,
    /// The processor whose temperature the emergency rule watches
    /// (ADR-0020). Absent when that temperature cannot be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub processor: Option<ProcessorInfo>,
    /// The emergency rule as it is armed. Absent when it has no source - then
    /// nothing is taken over, and `warnings` says `emergency_unarmed`
    /// (ADR-0020). Nothing is taken over either when the watchdog or the
    /// suspend notification did not start, and then `warnings` says `unguarded`
    /// (ADR-0082), nor when the data directory could not be made the service's
    /// own, and then it says `data_directory_unsafe` (ADR-0221).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emergency: Option<EmergencyInfo>,
    /// The emergency rules of the graphics cards and the drives, beside the
    /// processor's (ADR-0253): one per device, with the limit it reports
    /// where it reports one, the cards first. As the devices stand when the
    /// question is asked - a drive's own warning temperature comes a minute
    /// after it is first read, and a drive may come or go. A rule whose
    /// `source` the layout does not hold has no reading, and watches
    /// nothing until it has one (NF-014).
    ///
    /// Absent where the machine has neither, and from a service before
    /// 2026-11-20, which had the processor's rule alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub emergency_devices: Vec<DeviceRuleInfo>,
    /// The graphics the service reads (ADR-0024). Absent when there are
    /// none - today that means no Intel graphics in the processor.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub graphics: Vec<GraphicsInfo>,
    /// The memory devices the firmware names, in its order (ADR-0154). Read
    /// once when the service starts. Absent where the firmware names none,
    /// and from a service before 2026-10-15.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub memory_modules: Vec<MemoryModule>,
    /// The memory modules' temperatures over the SMBus (ADR-0180): which
    /// modules answered on the bus, the sensor of each that can be read and
    /// why each other cannot. Absent where the firmware names no DDR3, DDR4
    /// or DDR5 - soldered memory has nothing on the bus, and the bus is not
    /// touched -, and from a service before 2026-10-20.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module_temperatures: Option<ModuleTemperatures>,
    /// The board as the firmware names it in its SMBIOS table, for the head of
    /// the system state (ADR-0159). Read once when the service starts. Absent
    /// where the firmware names none, and from a service before 2026-10-17.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub board: Option<BoardInfo>,
    /// The USB devices the service found among those it knows by vendor and
    /// product (ADR-0182): the ones it reads, with the prefix of their
    /// sensors, and the ones it does not, with the reason. As the service
    /// found them last - at its start, at a rescan, or when one came or went;
    /// `system.changed` says when the list changed. Absent where there are
    /// none, and from a service before 2026-10-20.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub usb: Vec<UsbDevice>,
    /// The batteries the service reads (ADR-0186): what is static of each -
    /// capacities, chemistry, cycles -, and what it is doing now, as the
    /// service read it last; `system.changed` says when any of it changed -
    /// a new tag, the mains plugged or pulled, battery saver switched.
    /// Absent where the machine has none - a desktop -, and from a service
    /// before 2026-10-20.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub batteries: Vec<BatteryInfo>,
    /// The board's embedded controller (ADR-0181): whether the board is one
    /// whose EC map the service has, and what it does with it now. Follows
    /// the switch `general.embedded_controller`; `system.changed` says when
    /// it changed. Absent from a service before 2026-10-20, and from a
    /// recovery run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embedded_controller: Option<EmbeddedController>,
    /// An ASUS notebook's fans, read through its firmware (ADR-0185): the
    /// model, whether it is listed, and what the service does with them now.
    /// On a model not listed it follows the switch
    /// `general.asus_firmware_fans`; `system.changed` says when it changed.
    /// Absent from a service before 2026-10-21, and from a recovery run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notebook_fans: Option<NotebookFans>,
    /// Which build the service is (ADR-0128). Absent from a service built
    /// before it said so; `service` alone is the same string for every
    /// build of a version and tells nobody that a service is older than the
    /// window talking to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<Build>,
    /// The Windows the service runs on (ADR-0210), read once when it
    /// starts. Absent from a service before 2026-10-25.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub windows: Option<WindowsInfo>,
    /// The power plan and mode Windows runs under now, and where they changed
    /// in the last hour (ADR-0210). Absent where nothing was heard of them,
    /// and from a service before 2026-10-25.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power_plan: Option<PowerPlanInfo>,
}

/// An ASUS notebook's fans read through the firmware's ATK interface, as
/// `system.info` says it (ADR-0185).
///
/// A model whose firmware tables were read is listed and read without a
/// switch; another ASUS model with the interface is read only while
/// `general.asus_firmware_fans` is on; any other machine never. Only the
/// firmware's status query is ever called, for a closed set of IDs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct NotebookFans {
    /// The maker the firmware names, `ASUSTeK COMPUTER INC.`, where it names
    /// one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maker: Option<String>,
    /// The product the firmware names, `S5606MA`, where it names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Whether the model is one whose firmware tables were read: read
    /// without a switch. The switch is offered only where it is not, and
    /// `state` is not `unlisted` or `no_interface`.
    pub listed: bool,
    /// The firmware's version, `S5606MA.318`, where the firmware names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub firmware: Option<String>,
    /// On a listed model: whether the firmware is the version its tables
    /// were read on - a record, not a condition. Absent on a model not
    /// listed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub same_firmware: Option<bool>,
    /// What the service does, a language-neutral code: `unlisted` - not an
    /// ASUS machine, never asked, no switch -, `off` - an ASUS model not
    /// listed, with the interface, switched off: nothing asked -,
    /// `reading`, `stopped` - no longer asked in this run, for the reason in
    /// `reason` -, or `no_interface` - an ASUS machine without the
    /// firmware's interface, or one it could not be opened on, for the
    /// reason in `reason`.
    pub state: String,
    /// Why, a language-neutral code. With `stopped`: `no_answer` - several
    /// passes in a row without an answer in time - or `failed` - several in
    /// a row refused. With `no_interface`: `no_class` - the firmware offers
    /// no such interface -, `no_instance` - the interface belongs to
    /// another device -, `access_denied`, or `failed`. Absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The identifiers of the fans offered, `acpi/asus/fan/cpu`: each fan
    /// the firmware reports, asked once when reading began. Empty unless
    /// `reading` or `stopped`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sensors: Vec<String>,
}

/// The board's embedded controller, as `system.info` says it (ADR-0181).
///
/// Read only on a board the service has a map for, and there only while
/// `general.embedded_controller` is on; on every other board the EC's ports
/// are never touched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct EmbeddedController {
    /// Whether the board the firmware names is one whose EC map the service
    /// has: the switch is offered only where it is.
    pub listed: bool,
    /// The board as the map knows it, `ROG_CROSSHAIR_VIII_HERO`, where it is
    /// listed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// What the service does with it, a language-neutral code: `unlisted` -
    /// no map, nothing touched -, `off` - listed and switched off, nothing
    /// touched -, `reading`, `no_driver` - switched on, and the driver or
    /// its module could not be used -, or `stopped` - switched on, and no
    /// longer read in this run, for the reason in `reason`.
    pub state: String,
    /// Why it stopped, a language-neutral code: `no_answer` - the EC did not
    /// answer several cycles in a row - or `bank_not_restored` - the bank it
    /// was found on could not be put back. Absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The prefix its sensors' identifiers start with, `ec/asus`, where it
    /// is listed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
}

/// A USB device the service knows by vendor and product (ADR-0182).
///
/// Every one found is listed, read or not: a device the service does not read
/// is known to be there, so the window can say so where its readings would
/// stand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct UsbDevice {
    /// Maker and model: `NZXT Kraken X`, `Corsair HX850i`.
    pub name: String,
    /// The prefix its sensors' identifiers start with, `hid/<model>/<n>`,
    /// e.g. `hid/kraken-x/0`, where it is read. Absent where it is not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    /// Why it is not read, a language-neutral code: `not_read` - HardwareCockpit
    /// has no reading for it -, or `held` - another program holds it, so
    /// it cannot be opened (ADR-0015). Absent where it is read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub absent: Option<String>,
    /// USB vendor identifier.
    pub vendor_id: u16,
    /// USB product identifier.
    pub product_id: u16,
    /// The firmware version the device answered with, `6.2.0`, where it is
    /// one that is asked: the Kraken X42 to X72, which is written only at
    /// the version the write is known for (ADR-0288). Absent for every other
    /// device, and for a Kraken X that did not answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub firmware: Option<String>,
}

/// A battery the service reads (ADR-0186), read through Windows' battery
/// class on a handle that can only read.
///
/// Its readings are sensors under `prefix` - `level/charge`,
/// `energy/remaining`, `energy/full`, `power/rate`, `volt/terminal`,
/// `duration/remaining`, `temp/battery` where each is reported. Its serial
/// number, unique ID and manufacture date are never asked for, so nothing
/// here carries them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct BatteryInfo {
    /// The prefix its sensors' identifiers start with, `battery/0` - its
    /// place in the order Windows lists battery interfaces in.
    pub prefix: String,
    /// The name the battery gives itself. Absent where it gives none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Its maker's name. Absent where it gives none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maker: Option<String>,
    /// Its chemistry, a language-neutral code where Microsoft's list names
    /// it: `lithium_ion`, `lead_acid`, `nickel_cadmium`,
    /// `nickel_metal_hydride`, `nickel_zinc`, `alkaline_manganese`. Absent
    /// otherwise - the notebook's says `OTI0`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chemistry: Option<String>,
    /// Whether it reports capacity and rate in no unit
    /// (`BATTERY_CAPACITY_RELATIVE`): then there are no watt-hours, no watts
    /// and no rate, and the full charge is said only as a share of the design
    /// (ADR-0186).
    pub relative: bool,
    /// The design capacity in Wh. Absent where it is unknown or relative.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub design_wh: Option<f64>,
    /// The full-charge capacity in Wh. Absent where it is unknown or
    /// relative.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_wh: Option<f64>,
    /// The full charge as a share of the design capacity, in percent:
    /// unclamped - the notebook's is 100.04 -, and without a verdict
    /// (ADR-0186). Absent where either is unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_percent: Option<f64>,
    /// How many charge cycles it counted. Absent where it reports nought, which
    /// Microsoft says means it has no counter (ADR-0186).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cycles: Option<u32>,
    /// What it is doing, a language-neutral code: `charging`,
    /// `discharging`, `idle` - on mains and doing neither - or `unknown`.
    pub state: String,
    /// Whether the machine runs on mains, as the battery says it.
    pub on_mains: bool,
    /// Whether the battery's own hardware calls it critical
    /// (`BATTERY_CRITICAL`) - not an alarm of HardwareCockpit's.
    pub critical: bool,
    /// Whether Windows' battery saver is on (`GetSystemPowerStatus`).
    /// Absent where Windows did not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saver: Option<bool>,
}

/// Which build a program is: the commit it was built from and the day of
/// that commit (ADR-0128).
///
/// Both are what `git` said when the program was built
/// (`build/identity.rs`), and both are the word `unbekannt` where nothing
/// could be asked - a build without a checkout. The day belongs to the
/// commit, not to the moment of building, so two programs can be told older
/// from newer by it; a commit that ends in `-dirty` was built from a tree
/// that had been edited, and its day is that of a commit the code is newer
/// than.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct Build {
    /// `git describe --always --dirty`, e.g. `a1b2c3d` or `a1b2c3d-dirty`.
    pub commit: String,
    /// The committer's day of that commit, e.g. `2026-10-11`.
    pub committed: String,
}

/// The power plan and mode Windows runs under (ADR-0210).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct PowerPlanInfo {
    /// The plan's name, in the language Windows is set to: `Ausbalanciert`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    /// The plan's identifier, its GUID.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_id: Option<String>,
    /// The effective power mode, a code: `battery_saver`, `better_battery`,
    /// `balanced`, `high_performance`, `max_performance`, `game_mode`,
    /// `mixed_reality`, `other`. Absent where Windows does not report it to
    /// the service.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// Where the plan or the mode changed in the last hour, oldest first, at
    /// most 32.
    #[serde(default)]
    pub changes: Vec<PowerPlanChange>,
}

/// One change of the power plan or mode, and what they were after it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct PowerPlanChange {
    /// When, in milliseconds since 1970 - the clock of a frame's `t`.
    pub at: u64,
    /// The plan's name after it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    /// The mode after it, as [`PowerPlanInfo::mode`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
}

/// The Windows the service runs on, as it says itself (ADR-0210).
///
/// What Windows does not say is absent (ADR-0026). Nothing in it names the
/// person or the machine: no user, no computer name, no product key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct WindowsInfo {
    /// Its name with the edition: `Windows 11 Pro`.
    pub name: String,
    /// Its feature update: `24H2`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_version: Option<String>,
    /// Major, minor and build: `10.0.26100`.
    pub version: String,
    /// The build alone: `26100`.
    pub build: u32,
    /// The update revision of the build: `6899` of `26100.6899`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<u32>,
    /// The firmware it was started by: `uefi`, `bios` or `unknown`.
    pub firmware: String,
    /// Whether Secure Boot is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secure_boot: Option<bool>,
    /// Whether memory integrity - hypervisor-protected code integrity - is
    /// switched on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_integrity: Option<bool>,
    /// Whether the blocklist of vulnerable drivers is in force.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub driver_blocklist: Option<bool>,
    /// When it was started, in seconds since 1970 (UTC).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub booted: Option<u64>,
}

/// The board as the firmware's SMBIOS table names it (ADR-0159; DMTF DSP0134,
/// Baseboard, type 2).
///
/// What the firmware left empty is absent (ADR-0026). The serial number and
/// the asset tag are not read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct BoardInfo {
    /// The maker: `ASUSTeK COMPUTER INC.`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maker: Option<String>,
    /// The product: `P8Z77-I DELUXE`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub product: Option<String>,
}

/// What a maker's profile made of a SATA drive's attributes (ADR-0162).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct DriveProfile {
    /// The profile, as a language-neutral code: `samsung`.
    pub name: String,
    /// The attribute the life left comes from: 177 on a Samsung.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub life: Option<u8>,
    /// The attribute the amount written comes from: 241 on a Samsung.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub written: Option<u8>,
    /// The attribute the amount read comes from: 242 on a Samsung.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read: Option<u8>,
}

/// One memory device as the firmware's SMBIOS table names it: a socket with
/// or without a module, or a soldered package (ADR-0154; DMTF DSP0134,
/// Memory Device, type 17).
///
/// Every field is what the firmware filled in, but for a maker taken from the
/// part number (`maker_from_part`); one it left empty, "unknown" or another
/// placeholder is absent (ADR-0026). The serial number and the asset tag are
/// not read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct MemoryModule {
    /// Where it sits, in the firmware's words: `Controller0-ChannelA`,
    /// `DIMM_A1`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    /// The bank, in the firmware's words: `BANK 0`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bank: Option<String>,
    /// Its size in bytes; nought where the socket is empty, absent where the
    /// firmware says the size is unknown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    /// The form, as a language-neutral code: `dimm`, `sodimm`,
    /// `row_of_chips` (memory soldered to the board), `chip` …
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<String>,
    /// The kind of memory by the specification's name: `DDR4`, `LPDDR5` …
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The fastest it is rated for, in MT/s.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<u32>,
    /// The speed it is configured to, in MT/s.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configured: Option<u32>,
    /// The maker by name: as the firmware names it, or the maker its JEDEC
    /// code stands for where it wrote one (ADR-0168), or, where it wrote
    /// neither, the maker the part number's prefix stands for
    /// (`maker_from_part`). A service before 2026-10-17 sends the code here
    /// as it came.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maker: Option<String>,
    /// The JEDEC code the firmware wrote for the maker, where `maker` is
    /// named after it: `04CD`. Absent where the firmware wrote a name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maker_code: Option<String>,
    /// Whether `maker` was taken from the part number's prefix, because the
    /// firmware's maker field named none - empty, or a placeholder such as
    /// "Unknown": `CMK16GX4M2B3200C16` is Corsair's. Absent means the maker,
    /// where there is one, is the firmware's; a service before 2026-10-21
    /// never sends it, and sends the placeholder in `maker`.
    #[serde(default, skip_serializing_if = "is_off")]
    pub maker_from_part: bool,
    /// The part number, as the firmware names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
}

/// The memory modules' temperatures over the SMBus, as the scan at start
/// found them (ADR-0180).
///
/// Read only: nothing on the bus is written, and a module whose temperature
/// would need a write says so in `reason` instead of being read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ModuleTemperatures {
    /// The SMBus controller the bus was reached through, as a code: `i801`
    /// (Intel) or `piix4` (AMD). Absent where none was opened.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub controller: Option<String>,
    /// Why the bus was not scanned, as a language-neutral code:
    /// `no_driver`, `no_controller`, `bus_busy`, `bus_refused`, `no_lock`,
    /// `other_port`. Absent where it was; `modules` is then what answered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The modules that answered on the bus, by their place on it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modules: Vec<ModuleTemperature>,
}

/// One module that answered on the bus (ADR-0180).
///
/// Named by its place on the bus, never matched to the firmware's place
/// names: nothing read without a page says which socket a bus address is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ModuleTemperature {
    /// Its place on the bus, 0 to 7: the SPD address less 50h.
    pub slot: u8,
    /// What its temperature is read from: `jc42` for a DDR3 or DDR4
    /// module's thermal sensor, `spd5118` for a DDR5 module's hub. Absent
    /// where there is nothing to read it from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    /// Its sensor's identifier, `memory/dimm-2/temp/module`, where its
    /// temperature is read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sensor: Option<String>,
    /// Why it is not read, as a language-neutral code: `no_sensor`,
    /// `sensor_disabled`, `registers_hidden`, `two_byte_addressing`.
    /// Absent where `sensor` is there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// A graphics adapter, as far as the service reads it (ADR-0024).
///
/// Read only: nothing of it is driven.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct GraphicsInfo {
    /// `intel`, `nvidia` or `amd`.
    pub vendor: String,
    /// What the device manager calls it.
    pub name: String,
    /// The graphics in the processor, rather than a card of its own.
    pub integrated: bool,
    /// PCI vendor and device, `8086:7D55`, where the device says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pci: Option<String>,
    /// Where its sensors' identifiers begin: `gpu/intel/0`.
    pub prefix: String,
    /// Its sensors, by what they are.
    pub sensors: GraphicsSensors,
    /// The PawnIO module the power is read through. Absent when the power
    /// is not read - no driver, or no right to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power_module: Option<ModuleInfo>,
    /// The vendor's library the readings come from - `ControlLib.dll` on
    /// Intel (ADR-0024), `nvapi64.dll` on NVIDIA (ADR-0041), `atiadlxx.dll`
    /// on AMD (ADR-0118). Absent when none answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library: Option<String>,
    /// Where its driver says it begins to throttle, in degrees Celsius
    /// (ADR-0215): `TemperatureWarning` of Windows' graphics kernel, 83 °C on
    /// the GTX 1650. For a card matched to one of Windows' adapters; absent
    /// where the driver says nought - as the Arc graphics' does -, for the
    /// graphics in a processor, and from a service before 2026-10-28.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub throttle_celsius: Option<f32>,
    /// The highest temperature before damage its driver states, in degrees
    /// Celsius (ADR-0215): `TemperatureMax`, 92 °C on the GTX 1650. The card's
    /// own maximum, which the check of a configuration takes for the sensor
    /// `sensors.temperature` (ADR-0109). Absent as `throttle_celsius` is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highest_celsius: Option<f32>,
}

/// The sensors of a graphics adapter, by what they are (ADR-0024).
///
/// Identifiers, as they stand in the layout. What is absent is not read on
/// this machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct GraphicsSensors {
    /// The highest load of any engine, in percent.
    ///
    /// From the graphics kernel's statistics, for the graphics in a
    /// processor and for an NVIDIA or AMD card alike (ADR-0161, ADR-0118).
    /// Absent where this build does not read them - a card it could not
    /// match to one of Windows' adapters - so that the card is built round its
    /// temperature instead: a field of dashes where a load would stand
    /// would claim one exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<String>,
    /// The load of each engine, in the order the driver counts them.
    pub engines: Vec<String>,
    /// System memory resident for it, in bytes. Absent where it is not read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_used: Option<String>,
    /// System memory it may use, in bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_total: Option<String>,
    /// Memory of its own resident, in bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dedicated_used: Option<String>,
    /// Memory of its own, in bytes: what a card has soldered on, as its
    /// vendor's interface reports it (ADR-0161). Absent for the graphics in
    /// a processor, which have none, and from a service before 2026-10-17.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dedicated_total: Option<String>,
    /// Watts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power: Option<String>,
    /// The clock of its cores, in megahertz.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock: Option<String>,
    /// Degrees Celsius.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<String>,
    /// Volts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voltage: Option<String>,
    /// The measured speed of its fan, in revolutions per minute.
    ///
    /// Only where the hardware measures one. A card without a tachometer has no
    /// sensor at all rather than one that never reads: a card that cannot
    /// measure is not a card whose fan stands still (ADR-0026), and it is the
    /// case ADR-0041 was decided around.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fan_speed: Option<String>,
}

/// What `log.tail` is asked for: how deep, and how many (ADR-0034).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct LogTail {
    /// The least severe level to return: `error`, `warn`, `info`, `debug` or
    /// `trace`. Absent means `info`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
    /// How many lines at the most, newest first as they are picked and
    /// oldest first as they come back. The service has a ceiling of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// What it answers: the lines themselves, oldest first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct LogEntries {
    /// The lines, oldest first, so that a viewer appends rather than
    /// prepends.
    pub entries: Vec<LogEntry>,
}

/// One line the service said (ADR-0034).
///
/// What it holds is what `tracing` gave it, not a sentence somebody wrote
/// for a reader: the message and the fields are English and land in bug
/// reports that way (AGENTS.md). The exception is [`code`](Self::code) -
/// that one is language-neutral and the interface translates it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct LogEntry {
    /// When it was said, in milliseconds since the Unix epoch - the clock a
    /// frame is stamped with, so a line and a reading can be held against
    /// each other.
    pub at: u64,
    /// `error`, `warn`, `info`, `debug` or `trace`.
    pub level: String,
    /// Which part of the service said it.
    pub target: String,
    /// What it said - English, as it stands in a bug report.
    pub message: String,
    /// The occasion, for the lines that have one: `emergency_on`,
    /// `panicked` and the others of ADR-0030. These are the entries the
    /// interface shows as events rather than as log. Language-neutral; the
    /// interface translates it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// The other fields of the line, as text: `revision=21 drives=1`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub fields: String,
}

/// What `storage.list` answers: every drive the service found (F-034,
/// ADR-0033).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct DriveList {
    /// The drives, in the order Windows numbers them.
    pub drives: Vec<DriveInfo>,
}

/// One drive, and what it last said about itself.
///
/// The readings a curve may follow are sensors like any other; this is what
/// belongs beside them on a drive's card: what the drive is, and the table
/// it keeps about its own health.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct DriveInfo {
    /// Where its sensors' identifiers begin: `storage/0`.
    pub prefix: String,
    /// The number Windows gave it.
    pub number: u32,
    /// Vendor and product as the drive names itself.
    pub model: String,
    /// Its serial number, by which it is recognised when the numbers shift
    /// (ADR-0033). Absent where the drive keeps none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub serial: Option<String>,
    /// How it is attached: `nvme`, `ata`, `usb` or `other`.
    pub bus: String,
    /// How large it is, in bytes, where Windows says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    /// Whether the medium can be taken out.
    pub removable: bool,
    /// Whether a medium is in it, for a drive whose medium can be taken out
    /// (`hwcockpit_hw::storage::Drive::medium`). `false` is a card reader
    /// with no card in it: it stays listed, and has nothing to read - the
    /// interface says "no medium" in place of its readings. Asked when the
    /// drives are looked at, not in between. Absent for every other drive,
    /// where the answer said neither, and from a service before 2026-10-22.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub medium: Option<bool>,
    /// Above this the drive warns, in degrees Celsius.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning: Option<f64>,
    /// Above this it calls itself critical.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub critical: Option<f64>,
    /// Why there is no table, as a language-neutral code the interface
    /// translates: `needs_service` where the health wants rights this
    /// process has not, `drive_silent` where the drive answered nothing,
    /// `gone: ` and the reason where it is no longer there
    /// (`hwcockpit_hw::storage::Unreadable`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// When the table was last read, in milliseconds since the Unix epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_at: Option<u64>,
    /// Everything the drive said about its health, row by row.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attributes: Vec<DriveAttribute>,
    /// Which maker's profile named the rows and gave the life and the
    /// amounts, and from which attribute each comes (ADR-0162). Absent where
    /// no profile with meanings applies, and from a service before
    /// 2026-10-17.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<DriveProfile>,
    /// The drive letters that sit on it, in the order of the alphabet, with
    /// how large and how full each is (ADR-0042, ADR-0149).
    ///
    /// Read again with the health, once a minute. A figure for a card and
    /// nothing else: no sensor, no history, nothing a curve can follow.
    /// Empty where the partition table could not be read, where nothing on
    /// the drive has a letter, and from a service older than this field.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub volumes: Vec<DriveVolume>,
    /// The firmware revision, as the drive reports it in its descriptor
    /// (`hwcockpit_hw::storage::Drive::firmware`). A version and not an
    /// identifier: every drive of a model and a revision carries the same.
    /// Absent where the drive names none, and from a service before
    /// 2026-10-23.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub firmware: Option<String>,
    /// The style of the drive's partition table, as a language-neutral code:
    /// `gpt`, `mbr`, or `raw` for a disk without one (ADR-0042). Absent where
    /// the table could not be read - a service without rights, a card reader
    /// without a card - and from a service before 2026-10-23.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partition_style: Option<String>,
    /// The partitions in that table, in the order the table keeps them, with
    /// the letter where one begins on a partition (ADR-0042).
    ///
    /// Read once, when the drive is found: a partition table is not a
    /// measurement. The letters are put on again with `volumes`, once a
    /// minute. No identifier of a partition or of the disk crosses: neither
    /// the GPT entries' own GUIDs nor the disk's signature are read. Empty
    /// where the table could not be read, for a disk without one, and from a
    /// service before 2026-10-23.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub partitions: Vec<DrivePartition>,
    /// Whether the drive spins, as Windows says (ADR-0166). Absent where
    /// Windows does not say - such a drive is treated as a hard disk - and
    /// from a service before 2026-10-17.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spins: Option<bool>,
    /// Since when a hard disk has been asleep, in milliseconds since the
    /// Unix epoch (ADR-0166). It is not read while it sleeps: the table and
    /// `read_at` are those of the last reading, and its temperature is not
    /// valid. Absent while it runs, for a drive that does not spin, and
    /// from a service before 2026-10-17.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asleep_since: Option<u64>,
    /// How a hard disk stands by its attributes, and which one says so
    /// (ADR-0166). Absent for every other drive, which the interface judges
    /// itself, and from a service before 2026-10-17.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub judged: Option<DriveJudged>,
}

/// How a hard disk stands, as the service judged it from its attributes
/// (ADR-0166, `hwcockpit_hw::storage::judge`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct DriveJudged {
    /// `healthy`, `watch` or `serious` - the interface's own three words.
    pub verdict: String,
    /// The attribute the verdict rests on: C5h for pending sectors. Absent
    /// for `healthy`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribute: Option<u8>,
}

/// One drive letter on a drive, and how full it is.
///
/// The letter is an answer and not an assurance (ADR-0042): a volume can
/// span several drives and is named here by where it begins.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct DriveVolume {
    /// The letter, upper case and without its colon: `C`.
    pub letter: String,
    /// How large the file system calls itself, in bytes - a little under
    /// its partition. Absent where it did not answer: a card reader without
    /// a card (ADR-0026).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
    /// How much of that is free, in bytes. Absent with `total`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub free: Option<u64>,
}

/// One partition of a drive, as its table keeps it (ADR-0042).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct DrivePartition {
    /// Its number in the table, as Windows names it: from one, and nought
    /// for the extended frame of an MBR disk, which holds the logical
    /// partitions and is no partition of its own number.
    pub number: u32,
    /// How long it is, in bytes.
    pub bytes: u64,
    /// What it is for, by its type in the table, as a language-neutral code
    /// the interface translates: `data`, `efi`, `reserved`, `recovery`,
    /// `dynamic`, `extended` or `other` (`hwcockpit_hw::storage::Kind`).
    pub kind: String,
    /// The letter that begins on it, upper case and without its colon, where
    /// one does. An answer and not an assurance (ADR-0042): a partition
    /// without one may well be in use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub letter: Option<String>,
}

/// Parameters of `memory.programs` (F-035, ADR-0153).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ProgramsAsked {
    /// How many programs the answer should name at most: five for the
    /// overview's card, ten for the memory page. The service holds it to
    /// [`MAX_PROGRAMS`].
    pub limit: u32,
}

/// The most programs `memory.programs` names in one answer, whatever is
/// asked for.
pub const MAX_PROGRAMS: u32 = 20;

/// What `memory.programs` answers: the programs that hold the most memory,
/// as the service read them when it was asked (F-035, ADR-0153).
///
/// A picture of the moment and not a reading: no sensor, no history,
/// nothing a curve can follow. The service reads it when asked and not
/// with the cycle.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ProgramsHeld {
    /// The programs, the one holding the most first; no more than were
    /// asked for. Empty where the list could not be read - `why` then says
    /// why.
    pub programs: Vec<ProgramHeld>,
    /// How many processes were listed and could not be read. Left out of
    /// every sum rather than counted as nought (ADR-0026).
    #[serde(default)]
    pub unread: u32,
    /// Why there is no list, as a language-neutral code the window
    /// translates: `unsupported` (this Windows does not report the figure),
    /// `failed`. Absent where there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

/// One program and the memory it holds (ADR-0153).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ProgramHeld {
    /// The executable's file name as Windows lists it: `editor.exe`.
    pub name: String,
    /// How many of its processes were read and are summed here.
    pub processes: u32,
    /// The sum of their private working sets, in bytes - the Task
    /// Manager's "Arbeitsspeicher" (ADR-0137).
    pub bytes: u64,
}

/// What `processor.programs` answers: the programs that used the most of
/// the processor since the service was last asked (F-033, ADR-0155).
///
/// Asked with [`ProgramsAsked`]. A share needs two readings of each
/// process's processor time, and the service keeps the last one: the first
/// question after a while has nothing to compare with and is answered with
/// `measuring`, the next with the list.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ProgramsBusy {
    /// The programs, the busiest first; no more than were asked for. Empty
    /// while `measuring`, and where the list could not be read - `why` then
    /// says why.
    pub programs: Vec<ProgramBusy>,
    /// No interval yet: this question is the first reading, the next one
    /// will have the list.
    #[serde(default)]
    pub measuring: bool,
    /// Why there is no list, as a language-neutral code: `unsupported`,
    /// `failed`. Absent where there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

/// One program and its share of the processor (ADR-0155).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ProgramBusy {
    /// The executable's file name as Windows lists it: `editor.exe`.
    pub name: String,
    /// How many of its processes are summed here.
    pub processes: u32,
    /// Its share of the whole processor over the interval, in per cent -
    /// the Task Manager's column "CPU": one of 22 logical processors kept
    /// busy is 4.5.
    pub share: f64,
}

/// What `network.list` answers: every interface the service watches
/// (F-036, ADR-0035).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct NetworkList {
    /// The interfaces, in the order Windows lists them.
    pub interfaces: Vec<NetworkInfo>,
}

/// One network interface, and what it says about itself.
///
/// The throughput a curve may follow is a sensor like any other; this is
/// what belongs beside it on a card: what the interface is, whether
/// anything is plugged in, and how fast the link is.
///
/// **No addresses.** Neither IP nor MAC crosses this protocol: they
/// identify the machine and its network, and a throughput needs neither
/// (`data-model.md`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct NetworkInfo {
    /// Where its sensors' identifiers begin: `network/0`.
    pub prefix: String,
    /// The number Windows gave it this time. Not lasting - Microsoft says so
    /// itself - which is why it is not the identifier (ADR-0035).
    pub number: u32,
    /// What the network settings call it: "Ethernet", "WLAN".
    pub name: String,
    /// What the adapter calls itself.
    pub adapter: String,
    /// What sort of link it is: `ethernet`, `wireless`, `mobile`, `other`.
    pub medium: String,
    /// Whether anything is plugged in or associated right now. An interface
    /// that is not connected reports no readings at all (ADR-0026).
    pub connected: bool,
    /// Bits a second the link can receive, where the driver says. On Wi-Fi this
    /// moves with the radio, which is what the load is measured against and why
    /// it carries a footnote (ADR-0035).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_in: Option<u64>,
    /// The same for sending.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_out: Option<u64>,
    /// The channel's number of a connected wireless interface (ADR-0157):
    /// a number only, since the same number belongs to more than one band
    /// and Windows does not say which.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<u32>,
    /// The standard of a connected wireless interface's connection, as a
    /// code: `wifi7`, `wifi6` (also 6E, which Windows does not tell apart),
    /// `wifi5`, `wifi4`, `older` or `other` (ADR-0157). Asked when the
    /// interface connects and every five minutes after.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standard: Option<String>,
    /// Why a connected wireless interface has no [`standard`](Self::standard),
    /// as a code: `location` - Windows withholds it from the service while
    /// location is off in its settings (measured on 2026-10-16, ADR-0157).
    /// Absent where there is a standard, and where it was not asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standard_missing: Option<String>,
}

/// One row of a drive's health table (ADR-0033).
///
/// What the drive said, not what the service made of it. The interface
/// translates [`key`](Self::key) and writes [`raw`](Self::raw) in the unit
/// [`quantity`](Self::quantity) names.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct DriveAttribute {
    /// A language-neutral code, such as `power-on-hours`. Empty for an ATA
    /// attribute nobody has named; then only the number says what it is.
    pub key: String,
    /// The attribute number, where there is one. NVMe has named fields, ATA
    /// numbered ones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<u8>,
    /// What the raw value is: `flags`, `kelvin`, `percent`, `count`,
    /// `hours`, `minutes`, `seconds` or `bytes`.
    pub quantity: String,
    /// The value as the drive keeps it.
    pub raw: u64,
    /// The normalised value, where the drive keeps one (ATA).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<u8>,
    /// The worst it has been.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worst: Option<u8>,
    /// Below which the drive calls the attribute failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threshold: Option<u8>,
}

/// The processor, as far as the service reads it (ADR-0020).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ProcessorInfo {
    /// `intel` or `amd`.
    pub vendor: String,
    /// Its name as CPUID reports it.
    pub brand: String,
    /// Family, the extended family included.
    pub family: u32,
    /// Model, the extended model included.
    pub model: u32,
    /// The sensor its temperature is reported as, e.g. `cpu/0/temp/package`.
    pub sensor: String,
    /// Which temperature that is: `package` on Intel, `tctl` on AMD.
    pub reading: String,
    /// `TjMax`, where the processor reports one (Intel).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tj_max_celsius: Option<f32>,
    /// The TCC offset, where the processor reports `TjMax` (Intel): how far
    /// below it throttling begins. Zero where it is not programmable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tcc_offset_kelvin: Option<f32>,
    /// Where the processor starts to throttle, where it says (Intel):
    /// `TjMax` less the TCC offset. Absent on AMD, where no register tells.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub throttle_celsius: Option<f32>,
    /// The PawnIO module the temperature is read through.
    pub module: ModuleInfo,
    /// The sensor of the package's power, e.g. `cpu/0/power/package`, read
    /// from the energy counter through the same module. Absent where the
    /// processor has none the module can read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power: Option<String>,
    /// The sensor of each core's temperature, in the order the processor
    /// lists its cores: `cpu/0/temp/core-0` and up. Empty on a processor
    /// whose cores this build does not read.
    ///
    /// Carried as the sensors they are, the way `power` is and the way an
    /// adapter carries its engines. A reader left to find them by the shape
    /// of an identifier would sort `core-10` in front of `core-2` the first
    /// time it tried, and a processor with ten cores is not unusual.
    // Sent even when empty. `skip_serializing_if` left the field out of
    // the message altogether, and a reader whose type says "a list of
    // identifiers" then held no list at all. It caused a defect: the
    // interface went through `chiplets` to work out what to keep an hour
    // of, every Intel machine has none, and the failure was reported as
    // "no connection" while the service was answering fine. Four bytes on
    // the wire against a type that tells the truth.
    #[serde(default)]
    pub cores: Vec<String>,
    /// The sensor of each chiplet's temperature, in the order the processor
    /// numbers them: `cpu/0/temp/ccd-0` and up. Empty on Intel and on a
    /// processor whose chiplets this build does not read.
    ///
    /// A field of its own and not a second meaning for `cores` (ADR-0045). A
    /// chiplet holds up to eight cores, so two of them announced as "cores"
    /// would stand for sixteen - a claim about the machine, and the kind
    /// ADR-0044 was written against. One field whose contents mean something
    /// else depending on the vendor is how two `u16` that seemed to mean the
    /// same thing caused a defect.
    ///
    /// These are Tdie where the package reading is Tctl: not the same
    /// reference, which is why nothing here averages one into the other
    /// (ADR-0046).
    #[serde(default)]
    pub chiplets: Vec<String>,
    /// The sensor of each core's voltage, in the same order as `cores`,
    /// e.g. `cpu/0/volt/core-0`.
    ///
    /// One per core and not one for the package. This was a single sensor on
    /// the stated grounds that the cores share a rail; on a hybrid processor
    /// they do not, and the package-wide register reads nought there - so the
    /// one sensor was never offered and no voltage reached the page at all
    /// (`per_core_voltage` in `hwcockpit-hw`, which names the report this was
    /// found in).
    ///
    /// On AMD (since 2026-10-20, ADR-0183) these are the voltages each core
    /// asks for, and `voltages_requested` says so; `cores` is empty there,
    /// since no temperature per core is read, and this list is one per core
    /// in the processor's order all the same - as are `clocks`, `loads` and
    /// `powers`.
    ///
    /// Empty where this build reads none, which is a topology that could
    /// not be read, a processor none of whose cores gave a voltage, and an
    /// AMD processor under a service from before 2026-10-20.
    ///
    /// **Shorter than the list of cores** where the cores at its end gave no
    /// voltage in the service's first asks (since 2026-10-24,
    /// `voltage_cores` in `hwcockpitd`): on the Core Ultra 7 155H the last two
    /// cores give a temperature and a clock but never a voltage, and their
    /// sensors stood without a value. A core without a voltage between cores
    /// with one keeps a sensor that reports nothing, so that place n is core
    /// n + 1 here as in the other lists.
    #[serde(default)]
    pub voltages: Vec<String>,
    /// The sensor of each core's clock, in the same order as `cores`.
    ///
    /// Empty where this build reads none. A clock is not a register that can
    /// be read: it is how far one counter got against another over a stretch
    /// of time, so the first cycle after a start reports none.
    #[serde(default)]
    pub clocks: Vec<String>,
    /// The sensor of how busy each core has been, in the same order as
    /// `cores`. Empty where this build reads none.
    ///
    /// Per core and not per thread, so that the three lists of a processor -
    /// temperature, clock, load - are the same list read three ways (ADR-0049).
    #[serde(default)]
    pub loads: Vec<String>,
    /// How the operating system ranks each core, in the same order as `cores`
    /// (ADR-0050).
    ///
    /// A **number**, not a name: 0 is the least capable class, higher is more
    /// capable. It is relative and open ended - how many classes a processor
    /// has is only told by the answer - so it says "this core is ranked above
    /// that one" and never which microarchitecture it belongs to. Naming the
    /// ranks is the interface's job, because a name is a decision about words
    /// and this is a reading (ADR-0044).
    ///
    /// The reason it is here at all: sixteen clocks under each other, four of
    /// them stuck at 1.1 GHz, read as "those four are idling". They are not.
    ///
    /// Empty where the topology could not be read. All zero on a processor
    /// whose cores are alike, and then the interface shows nothing - there is
    /// no rank to tell when there is only one.
    #[serde(default)]
    pub core_classes: Vec<u8>,
    /// The package's power limits as the processor holds them (Intel,
    /// `MSR_PKG_POWER_LIMIT`), read when the service opened the processor.
    /// Absent where the register is not there or not read - AMD, and a
    /// service from before 2026-10-20.
    ///
    /// A fact of the start and not a reading: what the firmware sets later
    /// is not followed. HardwareCockpit reads the register and never writes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power_limits: Option<PowerLimits>,
    /// What the package is designed for (Intel, `MSR_PKG_POWER_INFO`), read
    /// when the service opened the processor. Absent where the register is
    /// not there or not read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub power_info: Option<PowerInfo>,
    /// The turbo ratio limits in megahertz, as `MSR_TURBO_RATIO_LIMIT`
    /// holds them (Intel): the highest first, then each step after it.
    ///
    /// Steps and not cores: before the hybrid processors the first is the
    /// clock with one core active, the second with two; on the others the
    /// steps are groups whose sizes the service cannot read. Empty where the
    /// register is not there, on AMD, and from a service before 2026-10-20.
    ///
    /// Left out when empty, unlike the lists of sensors above: those are
    /// typed as always there, and a reader trusts that; this one is typed as
    /// optional on both sides of the wire, so a reader that finds none was
    /// told it might.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub turbo_mhz: Vec<f32>,
    /// The sensor of the share of time a power limit held the package
    /// back, in percent per reading (Intel, `MSR_PKG_PERF_STATUS`):
    /// `cpu/0/limited/package`. Absent where the register is not there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limited_package: Option<String>,
    /// The same for the cores (`MSR_PP0_PERF_STATUS`):
    /// `cpu/0/limited/cores`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limited_cores: Option<String>,
    /// The same for the memory (`MSR_DRAM_PERF_STATUS`):
    /// `cpu/0/limited/memory`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limited_memory: Option<String>,
    /// The sensor of each core's power, one per core in the order the
    /// processor lists its cores: `cpu/0/power/core-0` and up (AMD, from
    /// each core's energy counter, ADR-0183). Empty where this build reads
    /// none - Intel, and a service from before 2026-10-20.
    ///
    /// Sent even when empty, as the other lists of sensors are.
    #[serde(default)]
    pub powers: Vec<String>,
    /// Whether `voltages` are what each core asks the regulator for - AMD's
    /// VID, a request and not a measurement (ADR-0183) - rather than what
    /// the processor reports the core at (Intel). False where there are
    /// none, and from a service before 2026-10-20.
    #[serde(default)]
    pub voltages_requested: bool,
    /// The sensor of the core voltage the board's regulator reports to the
    /// processor (AMD's SVI2 telemetry): `cpu/0/volt/svi2-core`. Absent
    /// where the processor does not pass it on, or on a model whose words
    /// this build does not read (ADR-0183).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regulator_core: Option<String>,
    /// The same for the SoC: `cpu/0/volt/svi2-soc`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regulator_soc: Option<String>,
    /// The power table of the processor's system management unit (ADR-0183):
    /// whether the switch `general.smu_table` is offered, and what the service
    /// does with the table now. On an AMD processor of families 17h to 1Ah;
    /// absent on any other, and from a service before 2026-10-20. Said as it
    /// stands when asked; `system.changed` says when it changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smu: Option<SmuTable>,
    /// The out-of-band telemetry of an Intel Core Ultra processor (ADR-0184):
    /// what the discovery found, which regions are read, and the sensors
    /// they give. Absent where the module `IntelOOBMSM` does not load - on
    /// every processor it does not name -, and from a service before
    /// 2026-10-20. Settled at the start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub telemetry: Option<ProcessorTelemetry>,
    /// The sensor of the load of the processor's neural processing unit, the
    /// busiest of its engines in percent (ADR-0215): `cpu/0/load/npu`. From
    /// Windows' graphics kernel, which lists the unit as a compute-only adapter
    /// of the processor's vendor. Absent where there is none - a processor
    /// without one, a Windows before 10 2004 -, and from a service before
    /// 2026-10-28.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub npu: Option<String>,
    /// What the processor is, beyond its name, family and model: stepping,
    /// threads, socket, caches and instruction sets (ADR-0285). Looked up
    /// once when the service opened the processor. Absent from a service
    /// before 2026-11-28.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub particulars: Option<ProcessorParticulars>,
}

/// The processor's particulars, as far as the machine itself says them
/// (ADR-0285): nothing here comes from a table of models, and what the machine
/// does not say is absent.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ProcessorParticulars {
    /// The stepping, as CPUID reports it beside the family and the model.
    pub stepping: u32,
    /// How many threads the cores have together. Absent where the topology
    /// could not be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threads: Option<u32>,
    /// The socket or package as the firmware names it: `AM4`, `LGA1700`,
    /// `BGA1744`. Absent where the firmware says "other" or "unknown" or
    /// its table could not be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub socket: Option<String>,
    /// The caches, by level and then kind, alike ones counted. Empty where
    /// the operating system names none.
    #[serde(default)]
    pub caches: Vec<ProcessorCache>,
    /// The instruction sets the processor implements, language-neutral
    /// codes in a fixed order: `mmx`, `sse`, `sse2`, `sse3`, `ssse3`,
    /// `sse4_1`, `sse4_2`, `sse4a`, `x86_64`, `aes`, `avx`, `avx2`,
    /// `avx512f`, `fma3`, `sha`. What the processor says it has, not what
    /// the operating system has switched on; not the virtualisation
    /// extensions, which a hypervisor hides. A reader shows a code it does
    /// not know as it stands.
    #[serde(default)]
    pub instruction_sets: Vec<String>,
}

/// The caches of one level, kind, size and associativity (ADR-0285).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ProcessorCache {
    /// The level, from one.
    pub level: u8,
    /// What it holds, a language-neutral code: `data`, `instruction`,
    /// `unified` or `trace`.
    pub kind: String,
    /// The size of one such cache, in bytes.
    pub bytes: u32,
    /// How many ways it has. Absent where the operating system does not
    /// say, and where `fully_associative` says it instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ways: Option<u8>,
    /// Whether it is fully associative. Left out where it is not.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fully_associative: bool,
    /// How many such caches the processor has: twelve first-level data
    /// caches of twelve cores are one entry with the count twelve.
    pub count: u32,
}

/// The out-of-band telemetry of an Intel processor, as `system.info` says it
/// (ADR-0184).
///
/// Only read, through the module `IntelOOBMSM`, whose every function reads;
/// no switch. Never a source of the emergency rule.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ProcessorTelemetry {
    /// What the service does with it, a language-neutral code: `reading` -
    /// a pair of regions the table knows is read -, `unknown` - the
    /// discovery table names no pair the table knows, nothing is read -,
    /// `not_walked` - the discovery table could not be walked, for the
    /// reason in `reason` -, or `failed` - the discovery could not be read,
    /// for the reason in `reason`.
    pub state: String,
    /// Why, a language-neutral code. With `not_walked`: `no_telemetry` (no
    /// telemetry DVSEC), `other_bar`, `entry_size` or `past_window` (the
    /// table lies outside what the module maps). With `failed`: `lock` or
    /// `module`. Absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The device at 00:0A.0, vendor and device: `8086:7D0D`.
    pub device: String,
    /// The pair that is read, a slug: `meteor_lake`, `lunar_lake`,
    /// `panther_lake`, `wildcat_lake` or `nova_lake`. Absent unless
    /// `reading`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    /// Whether that pair's table was laid over a reading of real hardware -
    /// Meteor Lake's, on the notebook - or rests on Intel's description
    /// alone ("from tables").
    #[serde(default)]
    pub measured: bool,
    /// Every region the discovery table names, in its order.
    pub regions: Vec<TelemetryRegion>,
    /// The sensor of each quantity read, where one is.
    pub sensors: TelemetrySensors,
}

/// One region of the telemetry's discovery table (ADR-0184).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct TelemetryRegion {
    /// The GUID it reports: `0x130670B2` is 319189170.
    pub guid: u32,
    /// Its offset in BAR0.
    pub offset: u32,
    /// Whether the table has a layout for its GUID.
    pub known: bool,
    /// Whether it is read.
    pub read: bool,
    /// Why not, a language-neutral code: `unknown_guid`, `access_type`,
    /// `other_bar`, `past_window` (its end lies past the 64 KiB the module
    /// maps), `duplicate`, or `unpaired` (its pair's other region is not
    /// read). Absent where it is read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// The sensors the telemetry gives (ADR-0184), each where it is read.
///
/// Temperatures where they belong: the parts around the cores under the
/// processor, the DRAM under the memory, the graphics die under the
/// graphics in the processor where it is read, else under the processor.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct TelemetrySensors {
    /// The PCH: `cpu/0/temp/pch`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pch: Option<String>,
    /// The system agent: `cpu/0/temp/system-agent`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_agent: Option<String>,
    /// The image processing unit: `cpu/0/temp/ipu`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ipu: Option<String>,
    /// The display engine: `cpu/0/temp/display`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<String>,
    /// The neural processing unit: `cpu/0/temp/vpu`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vpu: Option<String>,
    /// The media engine: `cpu/0/temp/media`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<String>,
    /// The memory: `memory/0/temp/dram`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dram: Option<String>,
    /// The graphics die's coolest point: `gpu/intel/0/temp/die-min`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graphics_min: Option<String>,
    /// Its hottest point: `gpu/intel/0/temp/die-max`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graphics_max: Option<String>,
    /// The package's power from the telemetry's energy counter:
    /// `cpu/0/power/package-telemetry`. Unproven (ADR-0184).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package_power: Option<String>,
    /// The cores' regulator's power: `cpu/0/power/vr-ia`. Unproven.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ia_power: Option<String>,
    /// The graphics' regulator's power: `gpu/intel/0/power/vr-gt`. Unproven.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gt_power: Option<String>,
    /// The memory's read throughput: `memory/0/throughput/read`. Unproven.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_read: Option<String>,
    /// Its write throughput: `memory/0/throughput/write`. Unproven.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_write: Option<String>,
    /// The I/O's read throughput: `memory/0/throughput/io-read`. Unproven.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub io_read: Option<String>,
    /// The I/O's write throughput: `memory/0/throughput/io-write`. Unproven.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub io_write: Option<String>,
}

/// The power table of an AMD processor's system management unit, as
/// `system.info` says it (ADR-0183).
///
/// Read only where the processor is one whose table layout the service
/// knows, and there only while `general.smu_table` is on; reading it sends
/// the SMU the fixed commands that ask for the table, and nothing else.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct SmuTable {
    /// Whether the switch is offered: a processor whose code name one of the
    /// four known table layouts is for, with the driver usable.
    pub offered: bool,
    /// What the service does with the table, a language-neutral code:
    /// `unlisted` - no layout is known for this processor, nothing is sent -,
    /// `off` - switched off, nothing is sent -, `reading`,
    /// `unknown_version` - the table's version is none of the four layouts,
    /// nothing more is sent -, `implausible` - the table failed the check of its memory
    /// clock, for the reason in `reason`, and nothing more is sent -,
    /// `no_driver` - the driver or its module could not be used -, or
    /// `stopped` - no longer read in this run, for the reason in `reason`.
    pub state: String,
    /// The processor's code name as the module knows it, a slug:
    /// `matisse`, `vermeer`, `raphael` … Absent where it is `unlisted`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_name: Option<String>,
    /// The table's version as the SMU answered it, once it has been asked:
    /// `0x00240903` is 2361603.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<u32>,
    /// Why, a language-neutral code. With `implausible`: `memory_clock` - the
    /// table's memory clock is not half the speed the firmware names for the
    /// modules - or `memory_speed_unknown` - the firmware names no single
    /// speed to check it against. With `stopped`: `no_table` - the table
    /// could not be read several times in a row -, `code_name` - the module
    /// took the processor for another one -, or `version_moved` - the table
    /// changed its version during the run. Absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// With `memory_clock`: the memory clock the table showed, in MHz.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub found_mhz: Option<f32>,
    /// With `memory_clock`: the one it should have shown - half the speed
    /// the firmware names - in MHz.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_mhz: Option<f32>,
    /// While `reading`, the sensor of each quantity the layout has:
    /// `cpu/0/current/tdc`. Absent otherwise, and where the layout has no
    /// such word.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tdc: Option<String>,
    /// `cpu/0/current/edc`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edc: Option<String>,
    /// The fabric clock, FCLK: `cpu/0/clock/fabric`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fabric_clock: Option<String>,
    /// The memory controller's clock, UCLK: `cpu/0/clock/uncore`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uncore_clock: Option<String>,
    /// The memory clock, MCLK: `cpu/0/clock/memory`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_clock: Option<String>,
    /// The SoC's temperature: `cpu/0/temp/soc`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub soc_temperature: Option<String>,
}

/// One of the package's two power limits (Intel, `MSR_PKG_POWER_LIMIT`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct PowerLimit {
    /// The limit, in watts.
    pub watts: f32,
    /// The window the package's power is averaged over against it, in
    /// seconds.
    pub window_s: f32,
    /// Whether the processor holds the package to it.
    pub enabled: bool,
    /// Whether it may go below the performance the operating system asked
    /// for to hold it ("clamping").
    pub clamped: bool,
}

/// The package's power limits (Intel, `MSR_PKG_POWER_LIMIT`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct PowerLimits {
    /// The first limit, PL1: what the package may draw on average over its
    /// window. Absent where the register holds nought for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pl1: Option<PowerLimit>,
    /// The second limit, PL2: what it may draw for a short while above the
    /// first. Absent where the register holds nought for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pl2: Option<PowerLimit>,
    /// Whether the firmware locked the register until the next reset.
    pub locked: bool,
}

/// What the package is designed for (Intel, `MSR_PKG_POWER_INFO`). Each
/// field is absent where the processor leaves it at nought.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct PowerInfo {
    /// The thermal design power - the TDP -, in watts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub design_watts: Option<f32>,
    /// The least the first limit may be set to, in watts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimum_watts: Option<f32>,
    /// The most the first limit may be set to, in watts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maximum_watts: Option<f32>,
    /// The longest window the first limit allows, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maximum_window_s: Option<f32>,
}

/// A PawnIO module the service runs in the driver.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ModuleInfo {
    /// Its name in the release, e.g. `IntelMSR`.
    pub name: String,
    /// The PawnIO.Modules release the embedded blob comes from.
    pub release: String,
    /// The file that replaced the embedded blob. Absent while the embedded
    /// one, checked against its digest, is in use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// SHA-256 of the bytes that were loaded, when `file` names one.
    ///
    /// A replacement has no pinned digest to be checked against - that is what
    /// makes it a replacement - so this is not a verdict but a record of which
    /// bytes went into the kernel. Absent for the embedded blob, whose digest
    /// is pinned in the build and checked before every load.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}

/// The emergency rule as the service armed it (ADR-0020).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct EmergencyInfo {
    /// The sensors it watches.
    pub sources: Vec<String>,
    /// At or above this, every fan goes to full.
    pub enter_celsius: f32,
    /// Every source must be below this before it lets go.
    pub exit_celsius: f32,
    /// How long `enter_celsius` has to be held before the rule takes hold,
    /// in seconds.
    ///
    /// Seconds and not passes of the control loop: a pass is not a unit, and
    /// the same count meant a different wait on every machine (ADR-0060). Ten
    /// since ADR-0076 (`HOLD_S` in the service).
    pub hold_s: f32,
    /// Where the thresholds come from: `throttle` - where the processor says
    /// it starts to throttle (Intel); `near_limit` - five kelvin under the
    /// limit it reports, because its firmware has it throttle earlier than
    /// that (Intel, ADR-0142); `stated` - no register tells, so the limit
    /// AMD states for the part, in Tctl (AMD Zen, ADR-0172); `assumed` - no
    /// register tells and no figure is known for the part, so 95 degrees
    /// Tctl (AMD Zen); `set` - somebody set them (ADR-0142); `simulator` -
    /// the stand-in when there is no hardware. A service older than
    /// 2026-10-19 never says `stated`.
    pub basis: String,
    /// What the rule does by itself on this machine, whether or not somebody
    /// has set something else (ADR-0142): a threshold that was moved must be
    /// seen beside the one it was moved from.
    ///
    /// Absent from a service older than 2026-10-13, which had nothing to
    /// set: what it reports above is what it does by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by_itself: Option<EmergencyByItself>,
    /// Within which bounds the thresholds may be set (ADR-0142). The upper
    /// bound of the entry is this machine's. Absent from an older service.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds: Option<EmergencyBounds>,
}

/// The emergency rule of one graphics card or one drive (ADR-0253).
///
/// When it holds, it does what the processor's does: every regulated output at
/// 100 %, or back with its device's own automatic where it has one, with the
/// reason `emergency` (ADR-0041). Its thresholds are the service's: nothing
/// sets them (ADR-0253).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct DeviceRuleInfo {
    /// The temperature it watches: a card's own, a drive's composite.
    pub source: String,
    /// What the device is: `graphics` - a card of its own, never the
    /// graphics in a processor, whose rule is the processor's -,
    /// `hard_disk` - one that spins, or of which Windows does not say -, or
    /// `solid_state` - NVMe, or a drive Windows says does not spin.
    pub device: String,
    /// What the device is called: the card as the device manager names it,
    /// the drive as it names itself.
    pub name: String,
    /// At or above this, held for `hold_s`, every regulated output goes to
    /// full.
    pub enter_celsius: f32,
    /// Its source must be below this before it lets go.
    pub exit_celsius: f32,
    /// How long `enter_celsius` has to be held, in seconds of readings.
    pub hold_s: f32,
    /// Where `enter_celsius` comes from: `throttle` - where the card's
    /// driver says it throttles (`TemperatureWarning`); `below_highest` -
    /// ten kelvin under the highest temperature the card's driver states
    /// (`TemperatureMax`), where it states no throttling point; `warning` -
    /// the warning temperature the drive reports; `assumed` - the device
    /// reports none: 85 °C for a card, 55 °C for a hard disk, 70 °C for a
    /// drive that does not spin.
    pub basis: String,
}

/// The emergency rule's thresholds as the machine gives them (ADR-0142).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct EmergencyByItself {
    /// Where it would enter.
    pub enter_celsius: f32,
    /// Below which it would let go.
    pub exit_celsius: f32,
    /// How long the entry would have to be held, in seconds.
    pub hold_s: f32,
    /// Where those come from: `throttle`, `near_limit`, `stated`, `assumed`
    /// or `simulator`, as in [`EmergencyInfo::basis`].
    pub basis: String,
}

/// Within which bounds the emergency rule's thresholds may be set
/// (ADR-0142).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct EmergencyBounds {
    /// The lowest entry.
    pub enter_min_celsius: f32,
    /// The highest entry: the limit the processor reports, the one AMD
    /// states for the part (ADR-0172), or what is assumed where neither is
    /// known.
    pub enter_max_celsius: f32,
    /// The least the exit may lie below the entry, in kelvin.
    pub exit_below_min_kelvin: f32,
    /// The most it may.
    pub exit_below_max_kelvin: f32,
    /// The longest hold, in seconds. The shortest is nought.
    pub hold_max_s: f32,
}

/// The service's log file, as a settings page needs to describe it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct LoggingInfo {
    /// The folder the log files are written to.
    ///
    /// Absent when there is no log file, because the data directory could not
    /// be secured (`data-model.md`, section 7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directory: Option<String>,
    /// Whether the variable `HWCOCKPIT_LOG` decides what is written, so that
    /// `general.log_level` has no effect until it is removed.
    #[serde(default)]
    pub overridden: bool,
}

/// State of the kernel driver.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct DriverInfo {
    /// Whether hardware can be reached through it at all.
    pub usable: bool,
    /// Version of the library, when it could be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Why it is not usable, as a language-neutral code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// Version of the installed package, as its installer recorded it.
    ///
    /// Not the library's [`DriverInfo::version`], which is the interface's:
    /// a package 2.2.0.0 has a library that says 2.0.0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed: Option<String>,
    /// The oldest package the service uses (ADR-0013). Absent from a service
    /// that knows no minimum.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimum: Option<String>,
}

/// A source of readings that declares how far they are to be trusted
/// (ADR-0047): every reading whose identifier starts with `prefix`.
///
/// Only reverse-engineered register paths declare one: the mainboard chips not
/// confirmed against a dump, and on AMD the processor's temperatures. Where the
/// vendor documents what a number means there is nothing to declare.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct SourceTrust {
    /// What the identifiers start with, ending in `/`, e.g. `cpu/0/temp/`.
    pub prefix: String,
    /// The level, as [`ChipInfo::trust`] says it.
    pub trust: String,
}

/// A monitoring chip as the interface should show it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ChipInfo {
    /// Human readable designation, e.g. `Nuvoton NCT6791D`.
    pub model: String,
    /// Prefix its identifiers start with, e.g. `lpc/nct6779d`.
    pub prefix: String,
    /// Whether this build is allowed to write to it (ADR-0014).
    pub writable: bool,
    /// How far its readings are to be trusted (ADR-0043).
    ///
    /// A language-neutral code the interface translates: `contradicted`,
    /// `from-tables`, `self-checked`, `read-verified` or `write-verified`. A
    /// string rather than a closed set, for the same reason
    /// [`SensorInfo::kind`] is one - a level added later should reach an
    /// older interface as something unknown rather than lose the message.
    pub trust: String,
    /// What writing to it rests on (ADR-0173): `proven` on a machine,
    /// `unproven` - written on the family's published register map before a
    /// machine has proven it -, or `never`. Absent from a service before that
    /// decision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub writing: Option<String>,
    /// For a chip behind an EC window, whose first takeover on this machine is
    /// asked for (ADR-0173): `awaiting` until somebody agreed
    /// (`controls.consent`), then `given`. Absent for every other chip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consent: Option<String>,
}

impl ChipInfo {
    /// Whether a reading of this chip may be shown without a marking.
    ///
    /// The two levels that rest on a register dump of real hardware. The others
    /// rest on the chip agreeing with itself, on nothing at all, or - for
    /// `contradicted` - on the chip disagreeing, and each of those has to be
    /// said at the number (ADR-0043). Mirrors `Verification::trustworthy` in
    /// `hwcockpit-hw`; the two are kept apart because the protocol speaks codes
    /// and the hardware crate speaks types.
    #[must_use]
    pub fn trusted(&self) -> bool {
        matches!(self.trust.as_str(), "read-verified" | "write-verified")
    }
}

/// Answer to `system.status`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct SystemStatus {
    /// Whether the control loop is regulating right now.
    pub regulating: bool,
    /// Why it is not, when it is not - a language-neutral code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holding: Option<String>,
    /// Whether there is an emergency: the emergency rule holds **and** puts at
    /// least one control to 100 % or back to its own automatic (ADR-0139,
    /// ADR-0175).
    ///
    /// Until 2026-10-12 this said whether the rule was in force, whatever it
    /// moved - also on a machine where it has no control to move, which was
    /// in alarm some seventy times a day for a state in which nothing is done
    /// and nothing can be done. What is called an emergency is the rule
    /// moving something; that the rule holds is `emergency_state` below, as
    /// before. The service decides which of the two it is, once, and every
    /// client reads it here (`crates/hwcockpitd/src/control.rs`,
    /// `moved_by_the_rule`).
    ///
    /// A graphics card's or a drive's own rule that stands through a gap in
    /// its reading shorter than the grace of a lost source, after it moved
    /// outputs, is still that emergency (decided on 2026-11-21): `true`
    /// here through the gap, beside an `emergency_controls` of nought where
    /// no other rule holds - the outputs follow their curves for the gap,
    /// and the frame says so. It ends when the rule lets go: at a reading
    /// under its exit, or when the silence reaches the grace
    /// (`device_holds` in `crates/hwcockpitd/src/control.rs`,
    /// `Board::status` in `crates/hwcockpitd/src/ipc/board.rs`).
    ///
    /// A service from before that day says `true` here whenever the rule
    /// holds. [`SystemStatus::with_the_emergency_decided`] reads its status
    /// as this build means it.
    pub emergency: bool,
    /// What the emergency rule is doing, as a language-neutral code:
    /// `unarmed`, `armed`, `active`, `source_lost` (ADR-0059, NF-012).
    ///
    /// `emergency` above says only whether there is an emergency. This says
    /// what the rule itself is doing, and whether it still *could* take hold:
    /// a rule whose sources have all gone quiet is not a safeguard, and
    /// before this there was no way to find that out except by restarting
    /// the service and reading `system.info`.
    ///
    /// `active` beside `emergency: false` is the quiet state of ADR-0139: the
    /// processor stands at the rule's threshold, the rule holds, and it has
    /// no control to move.
    ///
    /// Empty when the service did not say - an older one than this.
    #[serde(default)]
    pub emergency_state: String,
    /// How many controls the emergency rule moved in this cycle (ADR-0139): the
    /// outputs whose reason in the frame is `emergency` - at 100 %, or with no
    /// duty where the rule handed one back to its own automatic, an NVIDIA
    /// card's cooler (ADR-0175).
    ///
    /// Nought while the rule does not hold, and nought while it holds and
    /// has nothing to move - no control the machine offers, none with a
    /// curve, or all of them handed to the BIOS. `emergency` above is this
    /// number above nought, so the two cannot disagree - except through a
    /// gap in a device's reading, in which its rule stands and moves
    /// nothing for the pass (decided on 2026-11-21): `emergency` stays
    /// `true` there, and this says what the frame says.
    ///
    /// Always present from a service that decides what an emergency is, and
    /// that is what a client knows such a service by. **Absent from a
    /// service built before 2026-10-12**, whose `emergency` still means
    /// "the rule holds" ([`SystemStatus::with_the_emergency_decided`]).
    ///
    /// No change of [`PROTOCOL_VERSION`]: an older client passes over a
    /// field it does not know (ADR-0086) and reads `emergency`, which is
    /// right for it without its doing anything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emergency_controls: Option<u32>,
    /// The sources of the devices' emergency rules that hold this cycle - a
    /// graphics card's temperature, a drive's (ADR-0253; `emergency_devices`
    /// of `system.info`) -, and of those that stand through a gap in their
    /// reading shorter than the grace of a lost source after they held
    /// (decided on 2026-11-21), in the order the rules are armed, the cards
    /// first.
    ///
    /// Such a rule moves what the processor's moves, under the same reason,
    /// so `emergency` and `emergency_controls` above count it as they count
    /// the processor's; `emergency_state` stays the processor's rule's, and
    /// says `armed` while a card alone holds the outputs at full. One that
    /// holds with nothing to move is no emergency (ADR-0139) and is named
    /// here all the same. One that stands is named until it lets go.
    ///
    /// Absent while none holds or stands, and from a service before
    /// 2026-11-20.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub emergency_devices: Vec<String>,
    /// How long the service has been running, in seconds.
    pub uptime_s: u64,
    /// How many control cycles it has made.
    pub cycles: u64,
    /// The profile in force, by its identifier (F-042).
    ///
    /// Absent when no profile is active, which regulates nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_profile: Option<String>,
    /// Why the configuration cannot be written, as a language-neutral code
    /// (ADR-0062, NF-012).
    ///
    /// `unreadable`: the file is there and this build cannot read it, so it
    /// is left exactly as it is and the service runs on defaults. `too_new`:
    /// the file was written by a newer version in a format this build does
    /// not know - nothing is damaged, and [`SystemStatus::config_too_new`]
    /// says the formats and the way back (ADR-0231). The distinction matters
    /// at the window - a machine with no curves because nobody made any
    /// looks the same as one whose file is damaged, and only one of the two
    /// has something to do about it (ADR-0026). A client reads a code it
    /// does not know as `unreadable`.
    ///
    /// Absent while the configuration can be written, which is the ordinary
    /// case.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_sealed: Option<String>,
    /// With `config_sealed: too_new`: the format the file is in, the one
    /// this build knows, and the copy kept before the newer version moved
    /// the format on, where there is one (ADR-0231).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_too_new: Option<ConfigTooNew>,
    /// The sources whose bus another program holds, by prefix
    /// (`lpc/nct6798d`) - read this cycle as nothing, and taking none of
    /// their outputs over until it lets go (ADR-0083).
    ///
    /// Any process may hold the lock this bus is shared under, for as long
    /// as it likes, and HardwareCockpit never goes around it. What it can do
    /// is say so, rather than show a mainboard whose values stopped.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub busy: Vec<String>,
    /// The outputs that wait for their calibration on this machine before they
    /// are regulated (ADR-0173): their chip's family is unproven, and they have
    /// a speed sensor to check by. The board keeps them meanwhile.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unchecked: Vec<String>,
    /// The outputs that wait for somebody to agree to their takeover before
    /// they are regulated, because nothing can check them beforehand
    /// (ADR-0252): their chip's family is unproven and no proof run has
    /// passed on it on this machine, and the output is a pump or has neither
    /// a speed sensor of the chip's nor a paired one, so its calibration
    /// cannot check it. Every such output of the machine, whether the active
    /// profile gives it a curve or not (since 2026-11-21): none is calibrated,
    /// identified or run at full on request before the consent. The board
    /// keeps them meanwhile; `controls.consent` with the output as `control`
    /// agrees, and a proof run that passes on one of the chip's fan outputs
    /// lifts the wait for all of them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub uncheckable: Vec<String>,
    /// The outputs that wait for somebody to agree to the first takeover of
    /// their chip, behind an EC window, on this machine (ADR-0173). The board
    /// keeps them meanwhile; `controls.consent` agrees.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub awaiting_consent: Vec<String>,
    /// The outputs of USB devices that wait for their device's proof run on
    /// this machine before they are regulated (ADR-0182): written on the
    /// template's word, and proven on no machine. The device keeps them
    /// meanwhile; `proof.start` on one of its outputs is the way out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unproven: Vec<String>,
    /// The temperatures a curve follows that stand still: the same value for
    /// ten minutes while the processor's load swung by twenty points
    /// (ADR-0212). The curves go on following them; the window marks them
    /// with what was seen.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub frozen: Vec<String>,
    /// The outputs the service has given up on because their writes kept
    /// failing for longer than the watchdog's patience (ADR-0223): handed back
    /// to their firmware - or, where that is refused, at full - and not driven
    /// again until somebody takes them back with `controls.reclaim`. The frame
    /// carries the reason `undriveable` for each - and `undriveable_unreached`
    /// while nothing has reached it, its hand-back not confirmed and full speed
    /// not reached either -, and the alarm `control_undriveable` stands for
    /// each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub undriveable: Vec<String>,
    /// Whether every output was run at full on request, without a saved state,
    /// in a run whose state file could not be read (`controls.full`, ADR-0223):
    /// they stay at full until the machine restarts. Absent while that has not
    /// happened, which is every ordinary run.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub all_full: bool,
    /// The alarms the service holds, oldest first (ADR-0105).
    ///
    /// Every alarm that is active, and every one that has cleared while
    /// nobody acknowledged it. One that is acknowledged and cleared is gone.
    /// The service keeps this list, so every client sees the same one - a
    /// window opened after the alarm, and the command line as well.
    ///
    /// Absent while there is none, which is the ordinary case, and absent
    /// from an older service: a client reads both as an empty list
    /// (ADR-0086).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alarms: Vec<Alarm>,
    /// How much memory the service's own process holds, in bytes: its
    /// private working set, the figure the Windows Task Manager shows for a
    /// process (ADR-0137; `hwcockpit_platform::process_memory`).
    ///
    /// Reported by the service because nobody else can read it: it runs as
    /// LocalSystem, and Windows refuses a window without elevation the
    /// question about such a process. Here and not in `system.info`,
    /// because it changes: the status is what a window asks again and again.
    ///
    /// Absent where the service could not read it - a Windows from before
    /// the figure was reported - and from a service built before 2026-10-12,
    /// which does not know the field. A client reads both as "not reported"
    /// and shows no figure; never a nought, which would be one.
    ///
    /// No change of [`PROTOCOL_VERSION`]: an older client passes over a
    /// field it does not know (ADR-0086), and this build reads an older
    /// service's status as not reporting it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process_memory_bytes: Option<u64>,
}

impl SystemStatus {
    /// This status with the emergency as ADR-0139 means it, whichever
    /// service sent it.
    ///
    /// A service that says how many controls the rule holds
    /// (`emergency_controls`) has decided, and its status is returned as it
    /// came. One from before 2026-10-12 says `emergency` and raises its
    /// alarm whenever the rule holds, so this build decides for it from the
    /// one thing such a service says about what the rule could move -
    /// `regulating`, whether its plan assigns any control:
    ///
    /// - `emergency` stays `true` only where it regulates;
    /// - where it regulates nothing, the alarms of the code `emergency`
    ///   leave the list - the active one, and one that cleared and was not
    ///   acknowledged, which on such a machine was raised for the same
    ///   reason and would otherwise stand red on the tray and in the
    ///   header's light for an emergency that was none.
    ///
    /// That is coarser than what a newer service decides: it reads the
    /// frame's row, where an output another program wrote to is not held by
    /// the rule although the plan still names it. And a real emergency that
    /// is over and unacknowledged is not shown while everything is handed to
    /// the BIOS; it is back on the list once an output is regulated again.
    /// Both are the price of reading a service that does not say.
    ///
    /// Called where a status is read off the wire - the window's bridge, which
    /// hands the same status to the tray and to the window, and the command
    /// line - so that nothing after it has to ask which service it was.
    #[must_use]
    pub fn with_the_emergency_decided(mut self) -> Self {
        if self.emergency_controls.is_some() {
            return self;
        }
        self.emergency = self.emergency && self.regulating;
        if !self.regulating {
            self.alarms.retain(|alarm| alarm.code != "emergency");
        }
        self
    }

    /// Whether the rule holds and moves nothing: the processor is at the
    /// rule's threshold, and that is all (ADR-0139, ADR-0143).
    ///
    /// Of a status this build has decided for
    /// ([`Self::with_the_emergency_decided`]); of an older service's own it
    /// is never true, because there `emergency` is `true` whenever the rule
    /// holds.
    #[must_use]
    pub fn holds_and_moves_nothing(&self) -> bool {
        self.emergency_state == "active" && !self.emergency
    }
}

/// One alarm the service holds (ADR-0105).
///
/// Codes and not texts, like everything else on the wire: the window
/// translates them (NF-012). Strings rather than closed enumerations, so that
/// an alarm or a state added later reaches an older client as something it
/// can show instead of as a message it cannot read (ADR-0086).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct Alarm {
    /// The alarm's number, for `alarms.acknowledge`.
    ///
    /// Given once and never again while the service runs. An alarm that
    /// clears unacknowledged and comes back before anybody acknowledged it
    /// keeps its number - it is the same alarm, active again.
    pub id: u64,
    /// What it is about: `emergency`, `pump_stopped`, `fan_stopped`,
    /// `emergency_source_lost`, `sensor_failed`, `foreign_writer` or `bus_held`
    /// (ADR-0220).
    pub code: String,
    /// How urgent it is: `high` or `medium`.
    pub priority: String,
    /// Where it stands: `active_unacknowledged`, `active_acknowledged` or
    /// `cleared_unacknowledged`.
    pub state: String,
    /// When it was raised, in milliseconds since the Unix epoch.
    pub since: u64,
    /// When it cleared, for one in `cleared_unacknowledged`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cleared: Option<u64>,
    /// The output it is about - or, for `emergency_source_lost`, the sensor
    /// the rule lost, and for `bus_held` the source whose bus is held, by its
    /// prefix (`lpc/nct6798d`). For `emergency`, the temperature of the
    /// graphics card or the drive whose own rule brought it about (ADR-0253),
    /// and absent where the processor's did: two rules that hold at once are
    /// two alarms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// The duty the output had when it was raised, in percent - for a fan or
    /// a pump that stopped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duty: Option<f32>,
    /// The duty from which the fan should turn, in percent: the calibrated
    /// start, or 40 where none was measured (ADR-0105).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<f32>,
    /// How long the condition had to hold before the alarm was raised, in
    /// seconds: 20 for a stopped fan, 10 for a failed sensor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held_s: Option<f32>,
    /// For `foreign_writer`: the hand-back after the other program's write
    /// did not go through, so the output is not with its firmware - the
    /// other program alone drives it, and HardwareCockpit writes nothing to it
    /// (ADR-0272). The frame says the same with the reason
    /// `foreign_unreturned`. Followed while the alarm stands, kept as it was
    /// once it has cleared. Absent otherwise, and from an older service.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unreturned: bool,
    /// For `control_undriveable`: nothing has reached the output given up
    /// on - its hand-back is not confirmed, an NVIDIA card's cooler whose
    /// card has not reported the policy it was found with, and it does not
    /// run at full either. The frame says the same with the reason
    /// `undriveable_unreached`. Followed while the alarm stands, kept as it
    /// was once it has cleared. Absent otherwise, and from an older service.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unreached: bool,
}

/// Parameters of `alarms.acknowledge` (ADR-0105).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct AlarmAcknowledge {
    /// The alarms to acknowledge, by their numbers.
    #[serde(default)]
    pub alarms: Vec<u64>,
    /// Every alarm that is not acknowledged yet, whatever `alarms` says.
    #[serde(default)]
    pub all: bool,
}

/// Answer to `alarms.acknowledge`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct AlarmsAcknowledged {
    /// The alarms this request acknowledged.
    ///
    /// A number that was already acknowledged, or that the service does not
    /// hold, is not in here and is not an error: two windows may acknowledge
    /// at once, and the second has got what it wanted.
    pub acknowledged: Vec<u64>,
}

/// A sensor as the interface should show it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct SensorInfo {
    /// Stable identifier.
    pub id: String,
    /// How far this reading is to be trusted, where that is not obvious
    /// (ADR-0043).
    ///
    /// Absent for everything a reader may take at face value: the processor,
    /// the drives, the network, and a mainboard chip whose map has been
    /// confirmed. Present where it has not - the same codes
    /// [`ChipInfo::trust`] uses - and then it belongs **at the number**, not
    /// in a footnote: the marking is the condition under which showing the
    /// number at all is defensible.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trust: Option<String>,
    /// What it measures, as the engine names it: `temperature`, `speed`,
    /// `voltage`, `load`, `clock`, `power`, `throughput` or `data`.
    ///
    /// A string rather than a closed set, so that a kind added later reaches
    /// an older interface as something it can show rather than as a parse
    /// failure that loses the whole message.
    pub kind: String,
    /// Suggested name.
    pub name: String,
    /// What the board's table says of it (ADR-0159): absent for a sensor no
    /// board table describes, and from a service that knows none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wiring: Option<SensorWiring>,
}

/// What a board's table says of a sensor of its chip (ADR-0159).
///
/// The name the table gives it stands in [`SensorInfo::name`]; this is what
/// the window shows beside it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct SensorWiring {
    /// The chip's own name for the input: `CPUVC`, `SYSTIN`, `Fan 2`.
    pub pin: String,
    /// The table leaves the input out as not connected on this board.
    #[serde(default)]
    pub unconnected: bool,
    /// The value is the pin's through a divider of the table's.
    #[serde(default)]
    pub divided: bool,
}

/// A configuration written by a newer version, as `system.status` says it
/// (ADR-0231).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ConfigTooNew {
    /// The format of the file, `schema_version`.
    pub found: u32,
    /// The newest format this build reads.
    pub known: u32,
    /// When the copy of the newest format this build reads was kept, in
    /// seconds since the Unix epoch: the `taken` of the copy
    /// `config.backups` lists with its `format`, which
    /// `config.restore_backup` puts back. Absent where none was kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept: Option<u64>,
    /// That copy's format.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept_format: Option<u32>,
}

/// A control as the interface should show it.
#[expect(
    clippy::struct_excessive_bools,
    reason = "facts of the hardware on the wire, each independent of the others, as \
              `ControlDescriptor` carries them"
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ControlInfo {
    /// Stable identifier.
    pub id: String,
    /// Suggested name.
    pub name: String,
    /// Smallest duty the hardware can apply, in percent.
    pub min_duty: f32,
    /// Whether it may stay at zero.
    pub supports_zero: bool,
    /// Whether standing still is a decision the user has to make (F-031).
    ///
    /// The interface offers the release where this is set, and follows the
    /// hardware where it is not.
    pub stopping_needs_release: bool,
    /// Whether this build may write to it (ADR-0014).
    pub writable: bool,
    /// Whether nothing regulates it once it is handed back - a USB device's
    /// output, which keeps the duty it was found at (ADR-0182) - so that it
    /// runs at full where the others go back to their firmware for want of the
    /// emergency rule's source (ADR-0223). Said by its backend
    /// (`ControlDescriptor::no_firmware_automatic`), and absent where false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_firmware_automatic: bool,
    /// How far what this output reports is to be trusted (ADR-0043).
    ///
    /// The same codes as [`SensorInfo::trust`], and absent for the same
    /// reason: only where there is something to say. A duty and a speed read
    /// through an unconfirmed register map are no more confirmed than a
    /// temperature read through it - the marking belongs on all three or it
    /// teaches that an unmarked number is a checked one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trust: Option<String>,
    /// The speed sensor the hardware says belongs to it, if it says (F-003).
    ///
    /// A candidate to be confirmed, not a pairing: the pairing is what the
    /// configuration stores (`paired_sensor`) - set by hand, or by a
    /// calibration that saw the fan turn at a sensor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tachometer: Option<String>,
    /// `unproven` where the output's chip is written on its family's published
    /// register map and proven on no machine (ADR-0173): the window marks it.
    /// Filled in by the service from its chips, as `trust` is. `unassigned`
    /// where its device cannot be told apart from another (ADR-0228),
    /// `unmeasured` at an NVIDIA cooler no proof run can prove, for want of a
    /// speed of its own to prove it by (ADR-0177, ADR-0188), and `firmware` at
    /// a Kraken X42 to X72 whose firmware is not the version the write is known
    /// for, or that named none (ADR-0288; the version it named is
    /// `UsbDevice::firmware`): none of the three is written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub writing: Option<String>,
}

/// Answer to `sensors.list` and to `sensors.subscribe`.
///
/// Also the layout: the order here is the order values arrive in every frame,
/// which is what keeps the identifiers out of the frames
/// (`docs/02-architecture/ipc.md`, section 5).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct Layout {
    /// Counter of this layout. A frame names the layout it belongs to, and a
    /// client that sees an unfamiliar number asks for the list again rather
    /// than reading the values against the wrong order.
    pub layout: u64,
    /// The sensors, in frame order.
    pub sensors: Vec<SensorInfo>,
    /// The controls, in frame order.
    pub controls: Vec<ControlInfo>,
}

/// Answer to `sensors.rescan` (ADR-0027): the layout in force when it was
/// asked.
///
/// The enumeration happens at the top of the next cycle, not while the
/// request waits. A client that wants to see the result waits for a layout
/// with a higher number - a frame naming one, or `sensors.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct RescanStarted {
    /// Counter of the layout before the rescan.
    pub layout: u64,
}

/// One cycle of readings (`sensors.frame`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct Frame {
    /// Cycle number, so a client can tell a gap from a repeat.
    pub seq: u64,
    /// Milliseconds since the Unix epoch.
    pub t: u64,
    /// Which [`Layout`] the values belong to.
    pub layout: u64,
    /// Sensor values in layout order. `null` means the reading is not valid.
    pub s: Vec<Option<f64>>,
    /// Per control of the layout, in its order: the duty being applied, in
    /// percent, and how it was decided (`ipc.md`, section 5).
    ///
    /// `null` where HardwareCockpit writes nothing and the control is with its
    /// board: nobody drives it (`hardware`), its curve has no reading and its
    /// error behaviour hands it back (`blind`, ADR-0025), or another program
    /// wrote to it (`foreign`, ADR-0065). HardwareCockpit does not know what the
    /// board makes of it, so there is no number - and none may be shown as
    /// nought.
    pub c: Vec<(Option<f32>, String)>,
    /// What is the matter with each value of `s` that is `null` (ADR-0117):
    /// stale, with its last value, or missing - in layout order, one entry
    /// per value that is not valid and none for a valid one.
    ///
    /// Sparse, beside `s` and not in it: a healthy machine's frame is exactly
    /// as long as before, and `s` means what it always meant, so a client
    /// that reads only `s` is told nothing it did not know. Absent while
    /// every value is valid, and absent from an older service; a client reads
    /// both as an empty list (ADR-0086).
    ///
    /// No change of [`PROTOCOL_VERSION`]: an older client passes over a
    /// field it does not know (ADR-0086), and an older service never sends
    /// it - neither side reads anything it read before differently
    /// (`ipc.md`, section 5).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub q: Vec<ValueQuality>,
    /// The temperature each output's curve is holding where that is not the
    /// one its sensor reads right now (ADR-0120): one entry per such output,
    /// in layout order. Since ADR-0124 also in the cycle in which the two are
    /// the same - an output on a curve with a hysteresis is listed for as
    /// long as it follows that curve, and one on a curve without a
    /// hysteresis, which holds nothing but its reading, never.
    ///
    /// A curve with hysteresis keeps the temperature it last acted on until
    /// a reading lies at least the hysteresis away from it; between the two
    /// the duty in `c` belongs to this temperature and not to the one in
    /// `s`. Only for an output that is following its curve (`c` says
    /// `curve`), and only for a curve with one temperature to hold - a
    /// combination keeps one per input and is not listed.
    ///
    /// Beside `c` and not in it, as `q` is beside `s`. Absent where no
    /// output follows a curve with a hysteresis, and absent from an older
    /// service; a client reads both as an empty list (ADR-0086). A service
    /// from before ADR-0124 leaves out an entry that equals the reading, and
    /// a frame from it cannot be told apart from one in which the curve
    /// holds nothing.
    ///
    /// No change of [`PROTOCOL_VERSION`], for the reason `q` gives: an older
    /// client passes over a field it does not know, an older service never
    /// sends it, and neither side reads anything it read before differently
    /// (`ipc.md`, section 5).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub h: Vec<HeldTemperature>,
}

impl Frame {
    /// What is the matter with the value at `index` of `s`, if anything.
    pub fn quality(&self, index: usize) -> Option<&ValueQuality> {
        self.q.iter().find(|entry| entry.index == index)
    }

    /// The temperature the curve of the output at `index` of `c` is holding,
    /// in degrees Celsius - where its curve has a hysteresis, also when it is
    /// the one its sensor reads (ADR-0124).
    pub fn held(&self, index: usize) -> Option<f32> {
        self.h
            .iter()
            .find(|entry| entry.index == index)
            .map(|entry| entry.celsius)
    }
}

/// The temperature an output's curve is holding, which may be another than
/// the one its sensor reads right now (ADR-0120, ADR-0124).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct HeldTemperature {
    /// The output's position in [`Frame::c`].
    pub index: usize,
    /// The temperature the curve last acted on, in degrees Celsius - the one
    /// the duty in [`Frame::c`] was read off.
    pub celsius: f32,
}

/// A value of a frame that is not valid, and why (ADR-0117).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ValueQuality {
    /// The value's position in [`Frame::s`].
    pub index: usize,
    /// Stale or missing.
    pub state: ValueState,
    /// The last value, in the unit of the sensor's kind - only for a stale
    /// one. It no longer counts: a curve on it is in its error behaviour
    /// (ADR-0025), which is why `s` holds `null` there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<f64>,
    /// When the sensor last had a valid value, as the time of that frame
    /// ([`Frame::t`], milliseconds since the Unix epoch).
    ///
    /// Remembered by the service for as long as it runs, across a new
    /// layout as well, because an identifier names the same sensor in every
    /// layout. Absent when the sensor has not been valid once since the
    /// service started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
}

/// Why a value of a frame is not valid (ADR-0117).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub enum ValueState {
    /// There is a value, and it is out of date: its source has not answered
    /// for a few passes, or its readings stopped being credible
    /// (`SensorStatus::Stale` in the engine).
    Stale,
    /// There is no value at all.
    Missing,
    /// A state a newer service knows and this build does not (ADR-0086):
    /// read as this rather than failing the whole frame.
    #[serde(other)]
    Unknown,
}

/// Parameters of `sensors.history`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct HistoryRequest {
    /// Which sensors to fetch, in the order the answer should carry them.
    pub ids: Vec<String>,
    /// Oldest moment wanted, in milliseconds since the Unix epoch.
    ///
    /// Absent means "as far back as the service has".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<u64>,
    /// Newest moment wanted. Absent means "up to now".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<u64>,
}

/// One sensor's readings over time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct HistorySeries {
    /// The sensor these values belong to.
    pub id: String,
    /// One value per timestamp of [`HistoryResult::t`].
    ///
    /// A reading that was not valid arrives as `null`: the service holds it as
    /// `NaN`, which JSON has no number for, and a gap in a chart is exactly
    /// what it should become. Leaving it out instead would shift every later
    /// value under the wrong moment.
    ///
    /// Reading is not the mirror image of writing here, which is why it needs
    /// saying: serde turns `NaN` into `null` on the way out by itself, and
    /// refuses `null` for an `f32` on the way back in. Without the reader
    /// below, a client of this crate could not parse what the service of this
    /// crate had just written.
    #[serde(deserialize_with = "nan_for_null")]
    #[cfg_attr(feature = "schema", schemars(with = "Vec<Option<f32>>"))]
    pub values: Vec<f32>,
    /// One minute per entry of [`HistoryResult::minutes`]: mean, lowest and
    /// highest of the valid readings of that minute, all three `null` for a
    /// minute without one (ADR-0056). Absent where the history keeps no
    /// minutes, and from a service before ADR-0056.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub coarse: Vec<Minute>,
}

/// One minute of a series: mean, lowest, highest (ADR-0056).
pub type Minute = (Option<f32>, Option<f32>, Option<f32>);

/// Reads a list of readings, turning `null` back into `NaN`.
fn nan_for_null<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<f32>, D::Error> {
    let values = Vec::<Option<f32>>::deserialize(deserializer)?;
    Ok(values
        .into_iter()
        .map(|value| value.unwrap_or(f32::NAN))
        .collect())
}

/// Answer to `sensors.history`.
///
/// The timestamps are shared by every series, because every sensor is read in
/// the same cycle. A chart pairs them by position and looks nothing up.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct HistoryResult {
    /// Milliseconds since the Unix epoch, oldest first.
    pub t: Vec<u64>,
    /// One series per identifier that was asked for, in that order.
    ///
    /// An identifier the service has never seen comes back with no values
    /// rather than being left out, so the answer can be read against the
    /// question position by position.
    pub series: Vec<HistorySeries>,
    /// Before the readings of `t`, the history a minute at a time
    /// (ADR-0056): the start of each minute in milliseconds, oldest first.
    /// The last may overlap the first readings of `t`; a chart draws the
    /// readings from where they begin. Absent where none is kept.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub minutes: Vec<u64>,
}

/// Answer to `config.get`: the configuration and which revision it is.
///
/// The revision is repeated beside the document although the document holds
/// one too. A client sends it back as `base_revision` when it writes, and
/// reading it from the envelope rather than from inside the configuration
/// keeps that one number in one place.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ConfigResult {
    /// The revision in force.
    pub revision: u64,
    /// The configuration itself.
    pub config: hwcockpit_config::Config,
    /// What was left out of `config` for this session, by path (ADR-0225): for
    /// a session without the right to operate, `security.operators` - the list
    /// answered empty whatever it holds - and `api_clients[<index>].account`
    /// for each program allowed under an account other than the session's own,
    /// its account answered empty. Absent when nothing was.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub withheld: Vec<String>,
    /// This machine's board, as its firmware names it and the service keeps it
    /// with the places of the devices (ADR-0228): written into a file exported
    /// from this configuration ([`ConfigResult::exportable`]), so that an
    /// import on another board asks first. Absent where the service knows no
    /// board.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub board: Option<hwcockpit_config::Board>,
}

impl ConfigResult {
    /// The configuration as a file exported from it holds it (ADR-0225):
    /// exactly what was read, but without the programs whose account was left
    /// out. An approval without its account is not one the check of the file
    /// takes (`api_clients[…].account: empty`), and a file with it would be
    /// refused whole on its way back in. The operators left out stay left out -
    /// an export by a reader lacks them, which is the price ADR-0225 names.
    #[must_use]
    pub fn exportable(self) -> hwcockpit_config::Config {
        let mut config = self.config;
        config
            .api_clients
            .retain(|client| !client.account.is_empty());
        // And the board it was exported on, which an import on another board is
        // asked about (ADR-0228).
        config.board = self.board;
        config
    }
}

/// Parameters of `config.put`: a whole configuration and what it was built on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ConfigPut {
    /// The revision the client started from.
    ///
    /// The service refuses the change if it has moved on since, rather than
    /// letting one window overwrite what another just saved (`conflict`).
    pub base_revision: u64,
    /// The configuration to store.
    pub config: hwcockpit_config::Config,
    /// Whether the caller has seen the warnings and means it (ADR-0039).
    ///
    /// A configuration that says something almost certainly unmeant - a
    /// curve that turns a fan down as the machine gets hotter - is not
    /// stored until this says so. Absent means no: a client that knows
    /// nothing of warnings gets the warnings instead of a silent save.
    #[serde(default, skip_serializing_if = "is_off")]
    pub accept_warnings: bool,
}

/// Whether a flag is off, for `skip_serializing_if`: what nobody set stays
/// out of the message, and a client that knows nothing of it sends nothing.
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if hands the field by reference"
)]
fn is_off(flag: &bool) -> bool {
    !*flag
}

/// Parameters of `config.import`: a document of this or an older version
/// (ADR-0023).
///
/// The document travels as plain JSON rather than as a configuration: one
/// written by an older build does not have the shape of this one's until the
/// service has migrated it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ConfigImport {
    /// The revision the client started from, as for `config.put`.
    pub base_revision: u64,
    /// The document, as it was read from the file.
    pub config: serde_json::Value,
    /// Whether the caller has seen the warnings and means it (ADR-0039),
    /// exactly as in `config.put`.
    #[serde(default, skip_serializing_if = "is_off")]
    pub accept_warnings: bool,
}

/// Answer to `config.import`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ConfigImported {
    /// The revision the configuration now has.
    pub revision: u64,
    /// What was kept from the configuration in force rather than taken from the
    /// document, by path - `general.log_level` for a session without the right
    /// to change it (ADR-0023). Absent when nothing was.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<String>,
}

/// Answer to `config.put`: the revision the configuration now has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ConfigStored {
    /// The new revision.
    pub revision: u64,
}

/// Parameters of `config.validate`: a configuration, and nothing else.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ConfigCheck {
    /// The configuration to look at.
    pub config: hwcockpit_config::Config,
}

/// Answer to `config.validate`.
///
/// An answer rather than an error: asking whether something is valid is not
/// itself a failure, and an interface that wants to grey out a button while
/// somebody types should not have to read error objects to do it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ConfigVerdict {
    /// Whether it could be stored as it stands.
    pub ok: bool,
    /// Everything wrong with it, empty when `ok`.
    pub issues: Vec<hwcockpit_config::Issue>,
}

/// The `config.changed` notification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ConfigChanged {
    /// The revision that is now in force.
    pub revision: u64,
    /// The account that changed it, if the service knows - and only to a
    /// session that may operate (ADR-0203).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
}

/// The `session.rights` notification: what this session may do from now on
/// (ADR-0208).
///
/// Sent when a stored change of who may operate (`security.operators`)
/// changes what the session was granted when it connected. The same rights
/// `session.hello` answered with, found again against the groups the
/// session's token showed then.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct SessionRights {
    /// The rights in force from now on.
    pub rights: Vec<Right>,
}

/// One saved copy of the configuration, as `config.backups` lists it
/// (ADR-0069).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct BackupInfo {
    /// When it was taken, in seconds since the Unix epoch. Also its
    /// identifier.
    ///
    /// No path: naming one copy and telling them apart is all a client needs,
    /// and a service that hands out its own file paths hands out more than it
    /// was asked for (`security-model.md`, 3.1).
    pub taken: u64,
    /// The revision it holds, absent where this copy is damaged too.
    ///
    /// A damaged copy is listed all the same. Somebody looking for an
    /// afternoon they lost is better served by "this one is unusable" than by
    /// a gap they cannot explain - but `config.restore_backup` refuses it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<u64>,
    /// How many curves it holds, so two copies can be told apart at a glance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub curves: Option<usize>,
    /// And how many profiles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profiles: Option<usize>,
    /// The format of the copy, where it is the one kept before a newer
    /// version moved the format on (ADR-0231): the way back for a version
    /// that cannot read the newer file. Absent for the copies every change
    /// keeps. Put back by naming it in [`RestoreBackup::format`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<u32>,
}

/// Answer to `config.backups` (ADR-0069).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct BackupList {
    /// The copies on disk, newest first.
    pub backups: Vec<BackupInfo>,
}

/// Parameters of `config.restore_backup` (ADR-0069).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct RestoreBackup {
    /// Which copy, by the `taken` of its [`BackupInfo`].
    pub taken: u64,
    /// The copy kept before a newer version moved the format on, by its
    /// format (ADR-0231): [`BackupInfo::format`]. Absent for the copies
    /// every change keeps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<u32>,
}

/// Answer to `config.restore_backup`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct BackupRestored {
    /// The revision the configuration has now.
    pub revision: u64,
    /// The name the file that was there was kept under, if there was one.
    ///
    /// It is set aside, not overwritten: it is the only record of what went
    /// wrong, and a way out that destroyed it would trade one loss for
    /// another. A name and not a path. It is what somebody needs to find the
    /// file again in the folder they already know, and nothing more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set_aside: Option<String>,
}

/// Parameters of `controls.reclaim` (ADR-0065).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ControlReclaim {
    /// The outputs to take back, by their identifiers.
    ///
    /// A list and not one identifier, because the situation comes in bunches:
    /// a process outside HardwareCockpit writes to every output it knows, not to
    /// one. The window then offers one button over six states rather than six
    /// buttons (ADR-0065).
    pub controls: Vec<String>,
}

/// Answer to `controls.reclaim`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ControlsReclaimed {
    /// The outputs that were in that state and are no longer.
    ///
    /// An output the request named that was never displaced is simply not in
    /// here. It is not an error: two windows may ask at once, and the second
    /// one asking about something already taken back has got what it wanted.
    pub reclaimed: Vec<String>,
}

/// Parameters of `profiles.activate` (F-042).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ProfileActivate {
    /// The profile to put in force, by its identifier.
    pub profile: String,
}

/// Answer to `profiles.activate`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ProfileActivated {
    /// The profile now in force.
    pub profile: String,
    /// The revision the configuration has with it.
    ///
    /// Unchanged if the profile was already in force: activating it again
    /// changes nothing, so nothing is written.
    pub revision: u64,
}

/// Parameters of `calibration.start` (F-004).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct CalibrationStart {
    /// The control to measure.
    pub control: String,
    /// The speed sensor to measure it by.
    ///
    /// Optional: without it the service takes the sensor the control is
    /// paired with in the configuration (F-003). With neither there is
    /// nothing to measure by, and the request is refused rather than guessed
    /// at - a fan measured by the wrong tachometer would be calibrated
    /// against somebody else's speed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tachometer: Option<String>,
}

/// Answer to `calibration.start`: what will be measured, by what.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct CalibrationStarted {
    /// The control that will be measured.
    pub control: String,
    /// The sensor it will be measured by.
    pub tachometer: String,
}

/// Answer to `calibration.cancel`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct CalibrationCancelled {
    /// Whether there was anything to cancel.
    pub cancelled: bool,
}

/// Where a calibration stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub enum CalibrationState {
    /// Under way: a duty is applied and the fan is being watched.
    #[default]
    Running,
    /// Finished, and the result is stored with the control.
    Done,
    /// Stopped without a result; the control went back where it came from.
    Aborted,
    /// Anything a newer service or client says that this build does not
    /// know (ADR-0086): read as this rather than failing the whole message.
    #[serde(other)]
    Unknown,
}

/// The `calibration.progress` notification (F-055).
///
/// One per cycle while it runs, so a window can draw the ramp as it happens,
/// and one at the end with the result or the reason it stopped. Sent to every
/// session, not only to the one that asked: a second window watching a fan
/// that suddenly ramps should be able to see why.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct CalibrationProgress {
    /// The control being measured.
    pub control: String,
    /// Where it stands.
    pub state: CalibrationState,
    /// The duty applied this cycle, while it runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duty: Option<f32>,
    /// The speed read this cycle, while it runs.
    ///
    /// Read before this cycle's duty was applied, so it is the fan's answer
    /// to the duty before: when the duty moves on, this is what the previous
    /// one settled at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rpm: Option<f32>,
    /// Why it stopped, as a language-neutral code, if it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// What was measured, once it is done - exactly as it is now stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<hwcockpit_config::Calibration>,
}

/// Parameters of `identify.start` (F-003, ADR-0016).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct IdentifyStart {
    /// The control whose fan is to be found.
    pub control: String,
}

/// Answer to `identify.start`: what will be done, and watched.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct IdentifyStarted {
    /// The control that will be driven.
    pub control: String,
    /// The first duty it is held at, in per cent.
    pub high: f32,
    /// The second duty it is held at, in per cent.
    pub low: f32,
    /// Every speed sensor that will be watched.
    pub watching: Vec<String>,
}

/// Answer to `identify.cancel`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct IdentifyCancelled {
    /// Whether there was anything to cancel.
    pub cancelled: bool,
}

/// Where an identification stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub enum IdentifyState {
    /// Under way: a duty is applied and the sensors are being watched.
    #[default]
    Running,
    /// Finished; `followers` says what was found. Nothing is stored.
    Done,
    /// Stopped without a result; the control went back where it came from.
    Aborted,
    /// Anything a newer service or client says that this build does not
    /// know (ADR-0086): read as this rather than failing the whole message.
    #[serde(other)]
    Unknown,
}

/// A speed sensor that followed the control between the two duties.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct Follower {
    /// The sensor.
    pub sensor: String,
    /// Its average speed at the high duty.
    pub rpm_high: f32,
    /// Its average speed at the low duty.
    pub rpm_low: f32,
}

/// The `identify.progress` notification.
///
/// One per cycle while it runs and one at the end, to every session - as with
/// `calibration.progress`, a window that sees a fan jump should be able to
/// see why.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct IdentifyProgress {
    /// The control being driven.
    pub control: String,
    /// Where it stands.
    pub state: IdentifyState,
    /// The duty applied this cycle, while it runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duty: Option<f32>,
    /// Why it stopped, as a language-neutral code, if it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// Once done: every sensor that followed, the clearest first. Empty when
    /// none did - no fan on the output, or one without a tachometer signal;
    /// more than one when a Y-cable joins several fans. What that means is
    /// for the client to say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub followers: Option<Vec<Follower>>,
}

/// Parameters of `controls.consent`: the first takeover of a chip behind an EC
/// window (ADR-0173), or - with `control` - the takeover of one output of a
/// chip that nothing can check beforehand (ADR-0252).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ConsentGive {
    /// The chip, by its prefix, e.g. `lpc/nct6687d`.
    pub chip: String,
    /// One output of that chip, e.g. `lpc/it8688e/control/2`, that waits
    /// for a consent of its own ([`SystemStatus::uncheckable`]). Absent for
    /// the consent to the chip. A service before ADR-0252 passes over the
    /// field and takes the request for one to the chip; a client sends it
    /// only for an output the status lists, which such a service never does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub control: Option<String>,
}

/// Answer to `controls.consent`: the chip, or its one output, agreed to.
/// What was agreed to is taken over once the service has listed its outputs
/// again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ConsentGiven {
    /// The chip, by its prefix.
    pub chip: String,
    /// The output, where the consent was to one (ADR-0252).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub control: Option<String>,
}

/// Parameters of `external.register`: a program names itself and the
/// sensors it would deliver (F-025, ADR-0214).
///
/// Sent once a connection, before `external.push`; the session is the
/// program's from then on. The identifiers follow the configuration's rule
/// (`hwcockpit_config::is_external_id`), the sensors' kinds are what a
/// program may deliver, and the limits are the configuration's
/// (`hwcockpit_config::MAX_EXTERNAL_SENSORS`, `MIN_VALIDITY_S` and
/// `MAX_VALIDITY_S`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ExternalRegister {
    /// The program's identifier, `wasser-bruecke`.
    pub id: String,
    /// The name to show, `Wasser-Brücke`.
    pub name: String,
    /// The sensors it would deliver, in the order to show them.
    pub sensors: Vec<hwcockpit_config::ExternalSensor>,
    /// How long a value counts after it came, in seconds. Absent:
    /// `hwcockpit_config::DEFAULT_VALIDITY_S`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validity_s: Option<u32>,
}

/// Answer to `external.register`: whether the program may deliver now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ExternalRegistered {
    /// `granted` where the account and the identifier are allowed with
    /// every sensor named, `pending` where somebody who may operate is
    /// asked first.
    pub state: ConsentState,
}

/// Where a program's request stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub enum ConsentState {
    /// Allowed: `external.push` is taken.
    Granted,
    /// Waiting for somebody who may operate; the program asks again on its
    /// next connection, or registers again later on this one.
    Pending,
    /// A state a newer service knows and this build does not (ADR-0086).
    #[serde(other)]
    Unknown,
}

/// Parameters of `external.push`: values of the sensors this session's
/// program registered, by the sensor's identifier within the program.
///
/// `null` says the program has no reading for that sensor now, which counts
/// at once rather than after the validity time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ExternalPush {
    /// The values, `{"wasser-ein": 31.5, "pumpe": 2400}`.
    pub values: std::collections::BTreeMap<String, Option<f64>>,
}

/// Answer to `external.push`: how many values were taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ExternalPushed {
    /// Every value of the request; a request with one refused value is
    /// refused whole.
    pub taken: u32,
}

/// One program waiting to be allowed, as `api.consents.list` lists it and
/// the notification `api.consent_requested` announces it (ADR-0214).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ConsentRequest {
    /// The program's identifier.
    pub id: String,
    /// The name it gave itself.
    pub name: String,
    /// The account it runs under, by its SID.
    pub account: String,
    /// The same account by name, `PC\name`, as the pipe found it.
    pub account_name: String,
    /// How long its values would count, in seconds.
    pub validity_s: u32,
    /// Every sensor it would deliver - for a program allowed already, the
    /// ones allowed and the new ones it asks for besides.
    pub sensors: Vec<hwcockpit_config::ExternalSensor>,
}

/// Answer to `api.consents.list`.
///
/// To a session without the right to operate, every account other than the
/// session's own is answered empty - `account` of a program allowed, `account`
/// and `account_name` of one waiting (ADR-0225). An empty account is that mark:
/// a stored one never is (`validate.rs`), and the pipe names every client it
/// admits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct Consents {
    /// The programs allowed, as the configuration holds them.
    pub granted: Vec<hwcockpit_config::ApiClient>,
    /// The programs waiting, in the order they asked.
    pub pending: Vec<ConsentRequest>,
}

/// Parameters of `api.consents.decide`.
///
/// A decision says what it answers (ADR-0270): `allow` answers a request
/// that waits, `revoke` takes an approval back. So an answer to a request
/// that has left meanwhile changes nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ConsentDecide {
    /// The program, by its identifier.
    pub id: String,
    /// `true` allows what it asks for; `false` refuses a request that waits
    /// and nothing else - an approval the program has stays. With no request
    /// waiting, `false` is answered `not_found` and changes nothing.
    pub allow: bool,
    /// Takes the program's approval back - its values are forgotten and its
    /// sensors leave the layout at once -, and refuses a request of it that
    /// still waits with it, in one call. Only with `allow: false`, else
    /// `invalid_params`. Absent: `false`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub revoke: bool,
}

/// Answer to `api.consents.decide`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ConsentDecided {
    /// The program, by its identifier.
    pub id: String,
    /// Whether it is allowed now.
    pub granted: bool,
    /// The configuration's revision after the change.
    pub revision: u64,
}

/// Parameters of `proof.start` (ADR-0173).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ProofStart {
    /// The output to prove the chip with.
    pub control: String,
    /// The speed sensor its fan is measured by. Absent: the one the output
    /// is paired with, else the one the hardware names for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tachometer: Option<String>,
}

/// Answer to `proof.start`: what will be done.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ProofStarted {
    /// The output that will be driven.
    pub control: String,
    /// The speed sensor it is measured by.
    pub tachometer: String,
    /// The duty it will be driven to, in per cent.
    pub duty: f32,
}

/// Answer to `proof.cancel`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ProofCancelled {
    /// Whether there was anything to cancel.
    pub cancelled: bool,
}

/// Where a proof run stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub enum ProofState {
    /// Under way; `part` says which part.
    #[default]
    Running,
    /// Passed; the measurements and the record are in the same message.
    Done,
    /// Stopped without passing; the output went back to its board.
    Aborted,
    /// Anything a newer service or client says that this build does not
    /// know (ADR-0086).
    #[serde(other)]
    Unknown,
}

/// The `proof.progress` notification (ADR-0173).
///
/// One per cycle while it runs and one at the end, to every session, as with
/// `calibration.progress`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct ProofProgress {
    /// The output being proved.
    pub control: String,
    /// Where it stands.
    pub state: ProofState,
    /// Which part runs, as a code: `before` (watched while the board has it),
    /// `driven`, `handing_back`, `returning` (watched once the board has it
    /// again). A string, so that a part added later reaches an older window
    /// as something it does not know.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    /// The duty applied this cycle, while the output is driven.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duty: Option<f32>,
    /// The speed read this cycle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rpm: Option<f32>,
    /// The speed while the board had it, averaged - once watched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_rpm: Option<f32>,
    /// How far it wobbled by itself meanwhile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wobble_rpm: Option<f32>,
    /// The speed at the driven duty, averaged - once measured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub driven_rpm: Option<f32>,
    /// The speed once the board had it again - when it passed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_rpm: Option<f32>,
    /// Why it stopped, as a language-neutral code, if it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// At the end, passed or not: the record as text, for the window to
    /// offer saving. The service keeps a copy beside its diagnostic reports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record: Option<String>,
    /// At the end: the record's file name in the service's folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record_file: Option<String>,
}

/// An error code as a client reads it (ADR-0086).
///
/// The wire carries the number, and the service writes it from
/// [`error_code`]; this is the other end. A code this build does not know -
/// one a newer service added - is [`ErrorCode::Unknown`] with its number,
/// which a client shows as an error it cannot name rather than failing on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub enum ErrorCode {
    /// [`error_code::PARSE_ERROR`].
    ParseError,
    /// [`error_code::INVALID_REQUEST`].
    InvalidRequest,
    /// [`error_code::METHOD_NOT_FOUND`].
    MethodNotFound,
    /// [`error_code::INVALID_PARAMS`].
    InvalidParams,
    /// [`error_code::INTERNAL_ERROR`].
    InternalError,
    /// [`error_code::UNAUTHORIZED`].
    Unauthorized,
    /// [`error_code::CONFLICT`].
    Conflict,
    /// [`error_code::VALIDATION_FAILED`].
    ValidationFailed,
    /// [`error_code::NOT_FOUND`].
    NotFound,
    /// [`error_code::UNSUPPORTED`].
    Unsupported,
    /// [`error_code::BUSY`].
    Busy,
    /// [`error_code::PROTOCOL_MISMATCH`].
    ProtocolMismatch,
    /// [`error_code::CONSENT_REQUIRED`].
    ConsentRequired,
    /// [`error_code::CONFIG_SEALED`].
    ConfigSealed,
    /// [`error_code::NAME_TAKEN`].
    NameTaken,
    /// [`error_code::TOO_OFTEN`].
    TooOften,
    /// [`error_code::LIMIT_REACHED`].
    LimitReached,
    /// A code this build does not know, with its number.
    Unknown(i32),
}

impl From<i32> for ErrorCode {
    fn from(code: i32) -> Self {
        use error_code as c;
        match code {
            c::PARSE_ERROR => Self::ParseError,
            c::INVALID_REQUEST => Self::InvalidRequest,
            c::METHOD_NOT_FOUND => Self::MethodNotFound,
            c::INVALID_PARAMS => Self::InvalidParams,
            c::INTERNAL_ERROR => Self::InternalError,
            c::UNAUTHORIZED => Self::Unauthorized,
            c::CONFLICT => Self::Conflict,
            c::VALIDATION_FAILED => Self::ValidationFailed,
            c::NOT_FOUND => Self::NotFound,
            c::UNSUPPORTED => Self::Unsupported,
            c::BUSY => Self::Busy,
            c::PROTOCOL_MISMATCH => Self::ProtocolMismatch,
            c::CONSENT_REQUIRED => Self::ConsentRequired,
            c::CONFIG_SEALED => Self::ConfigSealed,
            c::NAME_TAKEN => Self::NameTaken,
            c::TOO_OFTEN => Self::TooOften,
            c::LIMIT_REACHED => Self::LimitReached,
            other => Self::Unknown(other),
        }
    }
}

/// Error codes beyond the JSON-RPC standard ones.
pub mod error_code {
    /// The request was not valid JSON.
    pub const PARSE_ERROR: i32 = -32700;
    /// It was JSON, but not a JSON-RPC request.
    pub const INVALID_REQUEST: i32 = -32600;
    /// This build does not offer the method.
    pub const METHOD_NOT_FOUND: i32 = -32601;
    /// The parameters do not fit the method.
    pub const INVALID_PARAMS: i32 = -32602;
    /// Something failed inside the service.
    pub const INTERNAL_ERROR: i32 = -32603;
    /// The required permission is missing.
    pub const UNAUTHORIZED: i32 = -32001;
    /// The supplied revision is outdated.
    pub const CONFLICT: i32 = -32002;
    /// The configuration is invalid.
    pub const VALIDATION_FAILED: i32 = -32003;
    /// Unknown identifier.
    pub const NOT_FOUND: i32 = -32004;
    /// Not supported by the hardware.
    pub const UNSUPPORTED: i32 = -32005;
    /// Operation already running, e.g. a calibration.
    pub const BUSY: i32 = -32006;
    /// Protocol version mismatch.
    pub const PROTOCOL_MISMATCH: i32 = -32010;
    /// User consent is missing (F-025).
    pub const CONSENT_REQUIRED: i32 = -32011;
    /// The configuration file on disk cannot be read, so nothing is written
    /// over it (ADR-0062).
    ///
    /// Not a validation failure: what the client sent may be perfectly good.
    /// The refusal is about the file that is already there, and the way out is
    /// a person - repair it or put a backup in its place, then `config.reload`.
    pub const CONFIG_SEALED: i32 = -32012;
    /// Another account's program is allowed or waiting under the identifier
    /// a program asked for (ADR-0214): two would deliver into one
    /// `ext/<program>/`.
    pub const NAME_TAKEN: i32 = -32013;
    /// A second value for a sensor within a second (ADR-0214, limits);
    /// nothing of the request was taken, and the connection stays.
    pub const TOO_OFTEN: i32 = -32014;
    /// As many programs as may be are allowed, or waiting, already
    /// (ADR-0214, limits); `data.max` says how many, and `data.per_account`
    /// beside it where it is the share of one account that is taken - two
    /// programs waiting (ADR-0268).
    pub const LIMIT_REACHED: i32 = -32015;
}

/// What a client builds, built for it (ADR-0204).
///
/// Every type of the protocol is `#[non_exhaustive]` for a program outside
/// the workspace, which cannot build one by its fields. These are the ones a
/// client sends: the required fields as arguments, the optional ones absent,
/// to be set afterwards - the fields stay public.
impl ClientInfo {
    /// A client of this kind, by its name and version.
    pub fn new(kind: ClientKind, name: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            kind,
            name: name.into(),
            version: version.into(),
        }
    }
}

impl Hello {
    /// The greeting of this protocol version.
    pub fn new(client: ClientInfo) -> Self {
        Self {
            protocol: PROTOCOL_VERSION,
            client,
        }
    }
}

impl ProgramsAsked {
    /// At most `limit` programs.
    pub fn new(limit: u32) -> Self {
        Self { limit }
    }
}

impl HistoryRequest {
    /// The whole hour of these sensors.
    pub fn new(ids: Vec<String>) -> Self {
        Self {
            ids,
            from: None,
            to: None,
        }
    }
}

impl ConfigCheck {
    /// Checks this configuration.
    pub fn new(config: hwcockpit_config::Config) -> Self {
        Self { config }
    }
}

impl ConfigImport {
    /// Imports this document over the given revision; warnings refuse it.
    pub fn new(base_revision: u64, config: serde_json::Value) -> Self {
        Self {
            base_revision,
            config,
            accept_warnings: false,
        }
    }
}

impl ConfigPut {
    /// Stores this configuration over the given revision; warnings refuse it.
    pub fn new(base_revision: u64, config: hwcockpit_config::Config) -> Self {
        Self {
            base_revision,
            config,
            accept_warnings: false,
        }
    }
}

impl RestoreBackup {
    /// Puts the copy taken at this time in place.
    pub fn new(taken: u64) -> Self {
        Self {
            taken,
            format: None,
        }
    }

    /// Puts the copy of an older format in place (ADR-0231).
    pub fn of_format(taken: u64, format: u32) -> Self {
        Self {
            taken,
            format: Some(format),
        }
    }
}

impl ControlReclaim {
    /// Takes these outputs back.
    pub fn new(controls: Vec<String>) -> Self {
        Self { controls }
    }
}

impl ProfileActivate {
    /// Runs this profile.
    pub fn new(profile: impl Into<String>) -> Self {
        Self {
            profile: profile.into(),
        }
    }
}

impl CalibrationStart {
    /// Measures this output, the tachometer paired with it.
    pub fn new(control: impl Into<String>) -> Self {
        Self {
            control: control.into(),
            tachometer: None,
        }
    }
}

impl IdentifyStart {
    /// Identifies this output.
    pub fn new(control: impl Into<String>) -> Self {
        Self {
            control: control.into(),
        }
    }
}

impl ProofStart {
    /// Proves this output, the tachometer paired with it.
    pub fn new(control: impl Into<String>) -> Self {
        Self {
            control: control.into(),
            tachometer: None,
        }
    }
}

impl ConsentGive {
    /// Agrees to the first takeover of this chip.
    pub fn new(chip: impl Into<String>) -> Self {
        Self {
            chip: chip.into(),
            control: None,
        }
    }

    /// Agrees to the takeover of this one output of this chip, which
    /// nothing can check beforehand (ADR-0252).
    pub fn output(chip: impl Into<String>, control: impl Into<String>) -> Self {
        Self {
            chip: chip.into(),
            control: Some(control.into()),
        }
    }
}

impl AlarmAcknowledge {
    /// Acknowledges these alarms.
    pub fn these(alarms: Vec<u64>) -> Self {
        Self { alarms, all: false }
    }

    /// Acknowledges every alarm.
    pub fn all() -> Self {
        Self {
            alarms: Vec::new(),
            all: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ADR-0225: an export of what a reader was answered goes without the
    /// programs whose account was left out, and keeps the rest.
    #[test]
    fn an_export_leaves_out_the_programs_whose_account_was_withheld() {
        let mut config = hwcockpit_config::Config::default();
        for (id, account) in [("own", "S-1-5-21-1-2-3-1001"), ("other", "")] {
            config.api_clients.push(
                serde_json::from_value(serde_json::json!({
                    "id": id, "name": id, "account": account,
                    "sensors": [{ "id": "a", "name": "A", "kind": "flow" }]
                }))
                .expect("an approval"),
            );
        }
        let read = ConfigResult {
            revision: 3,
            config,
            withheld: vec![
                "security.operators".to_owned(),
                "api_clients[1].account".to_owned(),
            ],
            board: None,
        };
        let exported = read.exportable();
        let ids: Vec<&str> = exported
            .api_clients
            .iter()
            .map(|client| client.id.as_str())
            .collect();
        assert_eq!(ids, ["own"]);
        let issues = hwcockpit_config::check(&exported);
        assert!(
            issues
                .iter()
                .all(|issue| !issue.path.starts_with("api_clients")),
            "{issues:?}"
        );
    }

    /// ADR-0204: every public type of the protocol is `#[non_exhaustive]`
    /// for anybody outside the workspace. Read from the source, because the
    /// workspace builds with the feature that takes the marker off, and so
    /// no test here could see a type without it.
    #[test]
    fn every_public_type_is_non_exhaustive_outside_the_workspace() {
        let mark = "#[cfg_attr(not(feature = \"internal\"), non_exhaustive)]";
        for (file, source) in [
            ("protocol.rs", include_str!("protocol.rs")),
            ("rpc.rs", include_str!("rpc.rs")),
            ("client.rs", include_str!("client.rs")),
            ("codec.rs", include_str!("codec.rs")),
        ] {
            let lines: Vec<&str> = source.lines().collect();
            for (at, line) in lines.iter().enumerate() {
                let public = line.starts_with("pub struct ") || line.starts_with("pub enum ");
                if !public || line.starts_with("pub struct Client<") {
                    continue;
                }
                let marked = lines[..at]
                    .iter()
                    .rev()
                    .take_while(|above| above.starts_with("#[") || above.starts_with("///"))
                    .any(|above| above.trim() == mark);
                assert!(marked, "{file}: {line}");
            }
        }
    }

    #[test]
    fn hello_survives_serialisation() {
        let hello = Hello {
            protocol: PROTOCOL_VERSION,
            client: ClientInfo {
                kind: ClientKind::Cli,
                name: "hwcockpit".to_owned(),
                version: "0.1.0".to_owned(),
            },
        };
        let text = serde_json::to_string(&hello).unwrap();
        assert_eq!(serde_json::from_str::<Hello>(&text).unwrap(), hello);
    }

    /// A maker from the part number says so on the wire; one from the
    /// firmware leaves the flag out, and a message without it reads as the
    /// firmware's.
    #[test]
    fn a_maker_from_the_part_number_says_so_and_no_other_does() {
        let guessed = MemoryModule {
            maker: Some("Corsair".to_owned()),
            maker_from_part: true,
            part: Some("CMK16GX4M2B3200C16".to_owned()),
            ..MemoryModule::default()
        };
        let text = serde_json::to_string(&guessed).unwrap();
        assert_eq!(
            text,
            r#"{"maker":"Corsair","maker_from_part":true,"part":"CMK16GX4M2B3200C16"}"#
        );
        assert_eq!(
            serde_json::from_str::<MemoryModule>(&text).unwrap(),
            guessed
        );

        let named = MemoryModule {
            maker_from_part: false,
            ..guessed
        };
        let text = serde_json::to_string(&named).unwrap();
        assert!(!text.contains("maker_from_part"), "{text}");
        assert_eq!(serde_json::from_str::<MemoryModule>(&text).unwrap(), named);
    }

    /// A service from before the processor fields answers without them, and
    /// a client reads that as "not known" rather than failing.
    #[test]
    fn system_info_without_the_processor_fields_is_still_read() {
        let text = r#"{"service":"0.1.0","protocol":1,"driver":{"usable":true},
            "chips":[],"warnings":["emergency_unarmed"]}"#;
        let info: SystemInfo = serde_json::from_str(text).expect("parse");
        assert!(info.processor.is_none());
        assert!(info.emergency.is_none());
    }

    /// The fields as a window reads them: Intel with its throttle point, the
    /// rule watching the package.
    #[test]
    fn the_processor_and_the_rule_travel_as_documented() {
        let text = r#"{"service":"0.1.0","protocol":1,"driver":{"usable":true},
            "chips":[],"warnings":[],
            "processor":{"vendor":"intel","brand":"Intel(R) Core(TM) Ultra 7 155H",
              "family":6,"model":170,"sensor":"cpu/0/temp/package","reading":"package",
              "tj_max_celsius":110.0,"tcc_offset_kelvin":18.0,"throttle_celsius":92.0,
              "module":{"name":"IntelMSR","release":"0.2.11"}},
            "emergency":{"sources":["cpu/0/temp/package"],"enter_celsius":92.0,
              "exit_celsius":82.0,"hold_s":3.0,"basis":"throttle"}}"#;
        let info: SystemInfo = serde_json::from_str(text).expect("parse");
        let processor = info.processor.expect("processor");
        assert_eq!(processor.throttle_celsius, Some(92.0));
        assert_eq!(processor.module.file, None, "the embedded blob");
        let emergency = info.emergency.expect("emergency");
        assert!((emergency.hold_s - 3.0).abs() < f32::EPSILON);
        assert_eq!(emergency.basis, "throttle");
    }

    /// A processor with cores, and one without, on the wire.
    ///
    /// The order is the whole reason they are carried as a list. A reader
    /// left to find them by the shape of an identifier would sort
    /// `core-10` in front of `core-2`, and core ten's temperature would
    /// then be drawn where core two's belongs. Twelve of them, because the
    /// bug only appears from ten.
    #[test]
    fn the_cores_keep_the_order_they_were_given() {
        let given: Vec<String> = (0..12)
            .map(|index| format!("cpu/0/temp/core-{index}"))
            .collect();

        let text = serde_json::to_string(&a_processor(given.clone())).expect("serialise");
        let read: ProcessorInfo = serde_json::from_str(&text).expect("parse");

        assert_eq!(read.cores, given);
        assert_eq!(read.cores[2], "cpu/0/temp/core-2");
        assert_eq!(read.cores[10], "cpu/0/temp/core-10");
    }

    /// A processor whose cores this build does not read carries an empty list.
    ///
    /// It carried no field at all until 2026-09-26, on the reasoning that
    /// absent is not the same as empty. That reasoning holds for a *reading*,
    /// where a missing value and a nought are different facts (ADR-0026). It
    /// does not hold for a list of identifiers: a processor with no cores read
    /// has none, and there is no third state to tell apart.
    ///
    /// What the missing field did cost is real. A reader whose type said "a
    /// list of identifiers" held no list at all. The interface went through
    /// `chiplets` to work out what to keep an hour of, every Intel machine
    /// has none, and the failure was reported as "no connection" while the
    /// service was answering perfectly. Four bytes on the wire against a type
    /// that tells the truth.
    #[test]
    fn a_processor_without_cores_still_carries_the_field() {
        let written = serde_json::to_value(a_processor(Vec::new())).expect("serialise");
        assert_eq!(
            written.get("cores"),
            Some(&serde_json::json!([])),
            "{written}"
        );
        assert!(written.get("sensor").is_some(), "the rest is still there");
    }

    /// All six of the processor's lists of sensors travel, empty or not.
    /// The turbo steps are no list of sensors and are left out when empty;
    /// their type says so (`the_power_facts_are_read_by_old_and_new_alike`).
    ///
    /// Named one by one rather than by a loop, so that a seventh list added
    /// with `skip_serializing_if` on it is a test somebody has to come and
    /// change rather than one that quietly keeps passing.
    #[test]
    fn every_list_of_the_processor_travels_even_when_empty() {
        let written = serde_json::to_value(a_processor(Vec::new())).expect("serialise");
        for list in ["cores", "chiplets", "voltages", "clocks", "loads", "powers"] {
            assert_eq!(
                written.get(list),
                Some(&serde_json::json!([])),
                "{list} is missing from {written}"
            );
        }
    }

    fn a_processor(cores: Vec<String>) -> ProcessorInfo {
        ProcessorInfo {
            vendor: "intel".to_owned(),
            brand: "Intel(R) Core(TM) Ultra 7 155H".to_owned(),
            family: 6,
            model: 0xAA,
            sensor: "cpu/0/temp/package".to_owned(),
            reading: "package".to_owned(),
            tj_max_celsius: Some(110.0),
            tcc_offset_kelvin: Some(18.0),
            throttle_celsius: Some(92.0),
            module: ModuleInfo {
                name: "IntelMSR".to_owned(),
                release: "0.2.11".to_owned(),
                file: None,
                sha256: None,
            },
            power: Some("cpu/0/power/package".to_owned()),
            cores,
            chiplets: Vec::new(),
            voltages: Vec::new(),
            clocks: Vec::new(),
            loads: Vec::new(),
            core_classes: Vec::new(),
            power_limits: None,
            power_info: None,
            turbo_mhz: Vec::new(),
            limited_package: None,
            limited_cores: None,
            limited_memory: None,
            powers: Vec::new(),
            voltages_requested: false,
            regulator_core: None,
            regulator_soc: None,
            smu: None,
            telemetry: None,
            npu: None,
            particulars: None,
        }
    }

    /// The power limits, the design power, the turbo steps and the
    /// limited-time sensors travel and come back as they went; a service
    /// from before 2026-10-20 sends none of them and is read as one that
    /// has none, and a reader from before then ignores them.
    #[test]
    fn the_power_facts_are_read_by_old_and_new_alike() {
        let mut processor = a_processor(Vec::new());
        processor.power_limits = Some(PowerLimits {
            pl1: Some(PowerLimit {
                watts: 28.0,
                window_s: 28.0,
                enabled: true,
                clamped: true,
            }),
            pl2: Some(PowerLimit {
                watts: 64.0,
                window_s: 0.002_441_406_2,
                enabled: true,
                clamped: false,
            }),
            locked: true,
        });
        processor.power_info = Some(PowerInfo {
            design_watts: Some(28.0),
            minimum_watts: None,
            maximum_watts: None,
            maximum_window_s: None,
        });
        processor.turbo_mhz = vec![4800.0, 4800.0, 4500.0];
        processor.limited_package = Some("cpu/0/limited/package".to_owned());

        let text = serde_json::to_string(&processor).expect("serialise");
        let read: ProcessorInfo = serde_json::from_str(&text).expect("parse");
        assert_eq!(read, processor);
        assert!(!text.contains("minimum_watts"), "{text}");
        assert!(!text.contains("limited_cores"), "{text}");
        let none = serde_json::to_value(a_processor(Vec::new())).expect("serialise");
        assert_eq!(none.get("turbo_mhz"), None, "no steps, no field");

        let older = serde_json::to_value(a_processor(Vec::new())).expect("serialise");
        let mut older = older.as_object().expect("an object").clone();
        older.remove("turbo_mhz");
        let read: ProcessorInfo =
            serde_json::from_value(serde_json::Value::Object(older)).expect("parse");
        assert_eq!(read.power_limits, None);
        assert_eq!(read.power_info, None);
        assert_eq!(read.turbo_mhz, [] as [f32; 0]);
        assert_eq!(read.limited_package, None);
    }

    /// ADR-0183: the cores' power, whether the voltages are requests and the
    /// regulator's two sensors travel; a service from before 2026-10-20
    /// sends none of them and is read as one that reads none, with its
    /// voltages taken as reported.
    #[test]
    fn the_amd_cores_are_read_by_old_and_new_alike() {
        let mut processor = a_processor(Vec::new());
        processor.vendor = "amd".to_owned();
        processor.voltages = vec!["cpu/0/volt/core-0".to_owned()];
        processor.powers = vec!["cpu/0/power/core-0".to_owned()];
        processor.voltages_requested = true;
        processor.regulator_core = Some("cpu/0/volt/svi2-core".to_owned());

        let text = serde_json::to_string(&processor).expect("serialise");
        let read: ProcessorInfo = serde_json::from_str(&text).expect("parse");
        assert_eq!(read, processor);
        assert!(!text.contains("regulator_soc"), "{text}");

        let older = serde_json::to_value(a_processor(Vec::new())).expect("serialise");
        let mut older = older.as_object().expect("an object").clone();
        for field in ["powers", "voltages_requested"] {
            older.remove(field);
        }
        let read: ProcessorInfo =
            serde_json::from_value(serde_json::Value::Object(older)).expect("parse");
        assert_eq!(read.powers, [] as [String; 0]);
        assert!(!read.voltages_requested);
        assert_eq!((read.regulator_core, read.regulator_soc), (None, None));
    }

    /// Cores and chiplets travel in fields of their own (ADR-0045).
    ///
    /// No processor carries both today - Intel reports cores, AMD reports
    /// chiplets - but the two must not be able to run into one another. A
    /// chiplet holds up to eight cores, so a reader that found chiplets in
    /// `cores` would announce two where the machine has sixteen.
    #[test]
    fn cores_and_chiplets_do_not_run_into_one_another() {
        let mut processor = a_processor(vec!["cpu/0/temp/core-0".to_owned()]);
        processor.chiplets = vec!["cpu/0/temp/ccd-0".to_owned(), "cpu/0/temp/ccd-1".to_owned()];

        let text = serde_json::to_string(&processor).expect("serialise");
        let read: ProcessorInfo = serde_json::from_str(&text).expect("parse");

        assert_eq!(read.cores, ["cpu/0/temp/core-0"]);
        assert_eq!(read.chiplets.len(), 2, "{text}");
        assert!(
            read.cores.iter().all(|id| !id.contains("ccd")),
            "a chiplet never arrives as a core"
        );
    }

    /// A processor with no chiplets carries an empty list, not nothing.
    ///
    /// This is the one that bit: on Intel there are never any, so the field
    /// was never sent, so the interface never had a list where its own type
    /// promised one.
    #[test]
    fn a_processor_without_chiplets_still_carries_the_field() {
        let written = serde_json::to_value(a_processor(Vec::new())).expect("serialise");
        assert_eq!(
            written.get("chiplets"),
            Some(&serde_json::json!([])),
            "{written}"
        );
    }

    #[test]
    fn a_null_is_read_back_as_the_gap_it_was() {
        // The direction that is not automatic: serde writes NaN as null by
        // itself and refuses to read it back. Without that asymmetry handled,
        // a client could not parse what this very service writes.
        let text = r#"{"t":[1,2,3],"series":[{"id":"x","values":[40.0,null,42.0]}]}"#;
        let read: HistoryResult = serde_json::from_str(text).expect("parse");

        let values = &read.series[0].values;
        assert_eq!(values.len(), 3, "the gap keeps its place");
        assert!(values[1].is_nan());
        assert!((values[2] - 42.0).abs() < f32::EPSILON);
    }

    #[test]
    fn a_reading_that_was_not_valid_travels_as_null() {
        // The service holds it as NaN, and JSON has no number for that. What
        // matters is that the position survives: a chart reads the values
        // against the timestamps by position, so a value that was dropped
        // would move every later one under the wrong moment.
        let answer = HistoryResult {
            t: vec![1000, 2000, 3000],
            series: vec![HistorySeries {
                id: "lpc/x/temp/0".to_owned(),
                values: vec![40.0, f32::NAN, 42.0],
                coarse: Vec::new(),
            }],
            minutes: Vec::new(),
        };

        let written = serde_json::to_value(&answer).expect("serialise");
        let values = written["series"][0]["values"]
            .as_array()
            .expect("an array of values");
        assert_eq!(values.len(), 3, "the gap keeps its place");
        assert!(values[1].is_null(), "{written}");
        assert_eq!(values[2], 42.0);
    }

    #[test]
    fn rights_are_lowercase_on_the_wire() {
        let text = serde_json::to_string(&vec![Right::Read, Right::Operate]).unwrap();
        assert_eq!(text, r#"["read","operate"]"#);
    }

    /// What an hour of history weighs on the wire.
    ///
    /// It was once put at "several MB" and marked an assumption, which is why it is
    /// measured here rather than argued about. The interface fetches up to 128
    /// series in batches and hands the window one answer
    /// (`hwcockpit-ui-core/src/bridge.rs`, `HISTORY_IDS`, `fetch_history`), so this
    /// is what the window takes in in one go when it opens.
    ///
    /// The assumption was right, and the number is worth keeping in sight: at
    /// the default hour and one cycle a second it is over two megabytes, and
    /// raising `history_minutes` raises it in step until the budget in
    /// `hwcockpitd`'s `history.rs` stops it.
    ///
    /// Aiming the answer at the window that asked rather than at every listener
    /// matters the day there are two windows - but it would not make it
    /// smaller, and the size is where the cost is. What is left is a question
    /// about what a window needs at the moment it opens, and that is not a
    /// transport decision.
    #[test]
    fn an_hour_of_history_is_over_two_megabytes() {
        const SERIES: usize = 128;
        const SAMPLES: usize = 3600;
        const A_MEGABYTE: usize = 1024 * 1024;

        let history = HistoryResult {
            t: (0..SAMPLES)
                .map(|i| 1_759_000_000_000 + i as u64 * 1000)
                .collect(),
            series: (0..SERIES)
                .map(|n| HistorySeries {
                    id: format!("lpc/nct6798d/temperature/{n}"),
                    values: (0..SAMPLES)
                        .map(|i| 30.0 + f32::from(u16::try_from(i % 200).unwrap_or(0)) / 10.0)
                        .collect(),
                    coarse: Vec::new(),
                })
                .collect(),
            minutes: Vec::new(),
        };

        let bytes = serde_json::to_string(&history).expect("a history").len();

        assert!(
            (2 * A_MEGABYTE..3 * A_MEGABYTE).contains(&bytes),
            "an hour of 128 series is {bytes} bytes; if that has moved, the note above and `ipc.md` have to move with it"
        );
    }

    /// A client of this build reads what a newer service says: a field it does
    /// not know is passed over, a variant it does not know reads as `Unknown`,
    /// and an error code it does not know keeps its number (ADR-0086). Before,
    /// an unknown variant failed the whole message.
    #[test]
    fn a_newer_service_is_read_rather_than_refused() {
        let status: SystemStatus = serde_json::from_str(
            r#"{"regulating": true, "emergency": false, "emergency_state": "armed",
                "uptime_s": 5, "cycles": 5, "from_a_later_version": {"x": 1}}"#,
        )
        .expect("an unknown field is passed over");
        assert!(status.regulating);

        let hello: HelloResult = serde_json::from_str(
            r#"{"protocol": 1, "server": "9.9", "user": "Bediener",
                "rights": ["read", "audit"]}"#,
        )
        .expect("an unknown right is read");
        assert_eq!(hello.rights, vec![Right::Read, Right::Unknown]);

        let calibration: CalibrationProgress =
            serde_json::from_str(r#"{"control": "lpc/x/control/0", "state": "paused"}"#)
                .expect("an unknown calibration state is read");
        assert_eq!(calibration.state, CalibrationState::Unknown);

        let identification: IdentifyProgress =
            serde_json::from_str(r#"{"control": "lpc/x/control/0", "state": "paused"}"#)
                .expect("an unknown identification state is read");
        assert_eq!(identification.state, IdentifyState::Unknown);

        let client: ClientInfo =
            serde_json::from_str(r#"{"kind": "plugin", "name": "a plugin", "version": "1.0"}"#)
                .expect("an unknown kind of client is read");
        assert_eq!(client.kind, ClientKind::Unknown);
    }

    /// The alarm list of ADR-0105 is a field an older client never sees
    /// while there is no alarm, and one it passes over while there is; a
    /// client of this build reads an older service's status as having none.
    #[test]
    fn the_alarm_list_leaves_an_older_client_reading_as_before() {
        let older: SystemStatus = serde_json::from_str(
            r#"{"regulating": true, "emergency": false, "emergency_state": "armed",
                "uptime_s": 5, "cycles": 5}"#,
        )
        .expect("a status without the field");
        assert_eq!(older.alarms, [] as [Alarm; 0]);

        let written = serde_json::to_value(&older).expect("written");
        assert!(written.get("alarms").is_none(), "absent while empty");

        let newer: SystemStatus = serde_json::from_str(
            r#"{"regulating": true, "emergency": false, "emergency_state": "armed",
                "uptime_s": 5, "cycles": 5, "alarms": [{"id": 3, "code": "fan_stopped",
                "priority": "medium", "state": "active_unacknowledged", "since": 1000,
                "source": "lpc/x/control/1", "duty": 60.0, "start": 40.0, "held_s": 20.0,
                "from_a_later_version": true}]}"#,
        )
        .expect("an alarm with a field this build does not know");
        assert_eq!(newer.alarms[0].id, 3);
        assert_eq!(newer.alarms[0].cleared, None);

        let asked: AlarmAcknowledge =
            serde_json::from_str(r#"{"all": true}"#).expect("all, and no list");
        assert!(asked.all && asked.alarms.is_empty());
    }

    /// The memory the service holds (ADR-0137) is a field neither side has
    /// to know: a service from before it sends none and is read as not
    /// reporting it, a service that could not read it writes none, and a
    /// client from before it passes the field over.
    #[test]
    fn the_memory_the_service_holds_is_read_by_old_and_new_alike() {
        const BEFORE: &str = r#"{"regulating": true, "emergency": false,
            "emergency_state": "armed", "uptime_s": 5, "cycles": 5}"#;

        /// The status as it was declared before 2026-10-12, field for
        /// field: what a client from before this field reads with. It knows
        /// nothing of the new one and is not told to refuse what it does not
        /// know.
        #[derive(Deserialize)]
        struct StatusBefore {
            regulating: bool,
            #[serde(default)]
            holding: Option<String>,
            emergency: bool,
            #[serde(default)]
            emergency_state: String,
            uptime_s: u64,
            cycles: u64,
            #[serde(default)]
            active_profile: Option<String>,
            #[serde(default)]
            config_sealed: Option<String>,
            #[serde(default)]
            busy: Vec<String>,
            #[serde(default)]
            alarms: Vec<Alarm>,
        }

        // A new client reads an old service.
        let older: SystemStatus = serde_json::from_str(BEFORE).expect("a status without the field");
        assert_eq!(older.process_memory_bytes, None);
        // And writes nothing where there is nothing: not a null, not a nought.
        let written = serde_json::to_value(&older).expect("written");
        assert!(
            written.get("process_memory_bytes").is_none(),
            "absent while not read: {written}"
        );

        // A new service's status goes over the wire and comes back whole.
        let newer = SystemStatus {
            process_memory_bytes: Some(12_083_200),
            ..older.clone()
        };
        let wire = serde_json::to_string(&newer).expect("written");
        assert!(
            wire.contains(r#""process_memory_bytes":12083200"#),
            "{wire}"
        );
        let read: SystemStatus = serde_json::from_str(&wire).expect("read back");
        assert_eq!(read, newer);

        // An old client reads a new service.
        let old: StatusBefore = serde_json::from_str(&wire).expect("an older client reads it");
        assert!(old.regulating && !old.emergency);
        assert_eq!(old.emergency_state, "armed");
        assert_eq!((old.uptime_s, old.cycles), (5, 5));
        assert_eq!(
            (old.holding, old.active_profile, old.config_sealed),
            (None, None, None)
        );
        assert!(old.busy.is_empty() && old.alarms.is_empty());
    }

    /// What a client from before ADR-0139 reads a status with, as far as the
    /// emergency goes: the flag, the rule's state, the alarms - and nothing
    /// of `emergency_controls`, which it passes over.
    #[derive(Deserialize)]
    struct EmergencyBefore {
        regulating: bool,
        emergency: bool,
        #[serde(default)]
        emergency_state: String,
        #[serde(default)]
        alarms: Vec<Alarm>,
    }

    fn an_emergency_alarm(state: &str) -> Alarm {
        Alarm {
            id: 1,
            code: "emergency".to_owned(),
            priority: "high".to_owned(),
            state: state.to_owned(),
            since: 1_000,
            cleared: state.starts_with("cleared_").then_some(2_000),
            source: None,
            duty: None,
            start: None,
            held_s: None,
            unreturned: false,
            unreached: false,
        }
    }

    /// A status as a service of this build writes it, in the three states
    /// the rule and its controls can be in together.
    fn decided(state: &str, controls: u32) -> SystemStatus {
        SystemStatus {
            regulating: controls > 0,
            holding: (controls == 0).then(|| "nothing_assigned".to_owned()),
            emergency: controls > 0,
            emergency_state: state.to_owned(),
            emergency_controls: Some(controls),
            emergency_devices: vec![],
            uptime_s: 5,
            cycles: 5,
            active_profile: None,
            config_sealed: None,
            config_too_new: None,
            busy: vec![],
            unchecked: Vec::new(),
            uncheckable: Vec::new(),
            awaiting_consent: Vec::new(),
            unproven: Vec::new(),
            frozen: Vec::new(),
            undriveable: Vec::new(),
            all_full: false,
            alarms: if controls > 0 {
                vec![an_emergency_alarm("active_unacknowledged")]
            } else {
                vec![]
            },
            process_memory_bytes: None,
        }
    }

    /// ADR-0139, a new service and an old client: the old one reads
    /// `emergency` and the alarm list, and both are right for it as they
    /// come - no emergency where the rule moves nothing, the emergency where
    /// it moves something. The rule's own state reaches it unchanged.
    #[test]
    fn an_older_client_reads_no_emergency_where_the_rule_moves_nothing() {
        let quiet = serde_json::to_string(&decided("active", 0)).expect("written");
        assert!(quiet.contains(r#""emergency_controls":0"#), "{quiet}");
        let old: EmergencyBefore = serde_json::from_str(&quiet).expect("an older client reads it");
        assert!(!old.emergency, "no emergency that is none");
        assert_eq!(old.alarms, [] as [Alarm; 0]);
        assert_eq!(old.emergency_state, "active", "the rule's state as before");
        assert!(!old.regulating);

        let loud = serde_json::to_string(&decided("active", 3)).expect("written");
        assert!(loud.contains(r#""emergency_controls":3"#), "{loud}");
        let old: EmergencyBefore = serde_json::from_str(&loud).expect("an older client reads it");
        assert!(old.emergency, "and none hidden");
        assert_eq!(old.alarms[0].code, "emergency");
        assert_eq!(old.emergency_state, "active");
    }

    /// A status a service of this build decided comes back as it went,
    /// whatever `regulating` says beside it: the service counted the frame's
    /// row, and nothing is decided a second time.
    #[test]
    fn what_a_service_of_this_build_decided_is_not_decided_again() {
        for status in [
            decided("armed", 0),
            decided("active", 0),
            decided("active", 3),
        ] {
            let wire = serde_json::to_string(&status).expect("written");
            let read: SystemStatus = serde_json::from_str(&wire).expect("read back");
            assert_eq!(read.clone().with_the_emergency_decided(), status);
            assert_eq!(read, status);
        }
        assert!(decided("active", 0).holds_and_moves_nothing());
        assert!(!decided("active", 3).holds_and_moves_nothing());
        assert!(!decided("armed", 0).holds_and_moves_nothing());

        // Every planned output is with another program: the plan still names
        // them, the rule holds none of them, and the service has said so.
        let displaced = SystemStatus {
            regulating: true,
            holding: None,
            ..decided("active", 0)
        };
        let read = displaced.clone().with_the_emergency_decided();
        assert_eq!(read, displaced);
        assert!(read.holds_and_moves_nothing());
    }

    /// ADR-0139, an old service and a new client. A service from before
    /// 2026-10-12 says `emergency` and raises its alarm whenever the rule
    /// holds, and says nothing of what it moves; this build reads it by
    /// `regulating`.
    #[test]
    fn an_older_service_is_read_by_whether_it_regulates() {
        const ACTIVE: &str = r#"{"id": 1, "code": "emergency", "priority": "high",
            "state": "active_unacknowledged", "since": 1000}"#;
        const OVER: &str = r#"{"id": 1, "code": "emergency", "priority": "high",
            "state": "cleared_unacknowledged", "since": 1000, "cleared": 2000}"#;
        const PUMP: &str = r#"{"id": 2, "code": "pump_stopped", "priority": "high",
            "state": "active_unacknowledged", "since": 1500, "source": "lpc/x/control/1"}"#;

        let older = |regulating: bool, alarms: &str| -> SystemStatus {
            let wire = format!(
                r#"{{"regulating": {regulating}, "emergency": true,
                    "emergency_state": "active", "uptime_s": 5, "cycles": 5,
                    "alarms": [{alarms}]}}"#
            );
            serde_json::from_str::<SystemStatus>(&wire)
                .expect("an older service's status")
                .with_the_emergency_decided()
        };

        // Nothing regulated: no emergency, no alarm for it - the one that
        // holds and the one that is over alike - and the quiet state instead.
        let quiet = older(false, &format!("{ACTIVE}, {PUMP}"));
        assert_eq!(quiet.emergency_controls, None, "it did not say");
        assert!(!quiet.emergency);
        assert!(quiet.holds_and_moves_nothing());
        assert_eq!(
            quiet
                .alarms
                .iter()
                .map(|alarm| alarm.code.as_str())
                .collect::<Vec<_>>(),
            ["pump_stopped"],
            "every other alarm stays"
        );
        assert_eq!(older(false, OVER).alarms, [] as [Alarm; 0]);

        // Something regulated: the emergency as it was, with its alarm.
        let loud = older(true, ACTIVE);
        assert!(loud.emergency);
        assert!(!loud.holds_and_moves_nothing());
        assert_eq!(loud.alarms.len(), 1);
        assert_eq!(older(true, OVER).alarms.len(), 1);

        // The rule not holding is read as it came.
        let armed: SystemStatus = serde_json::from_str(
            r#"{"regulating": false, "emergency": false, "emergency_state": "armed",
                "uptime_s": 5, "cycles": 5}"#,
        )
        .expect("an older service's status");
        assert_eq!(armed.clone().with_the_emergency_decided(), armed);
    }

    /// A healthy machine's frame carries no `q` at all, so it is exactly as
    /// long as before ADR-0117; a frame of an older service, which never
    /// sends one, is read as having nothing the matter.
    #[test]
    fn a_frame_without_quality_is_read_and_written_as_before() {
        let older: Frame = serde_json::from_str(
            r#"{"seq": 7, "t": 1000, "layout": 2, "s": [45.25, null], "c": [[62.0, "curve"]]}"#,
        )
        .expect("a frame without the field");
        assert_eq!(older.q, [] as [ValueQuality; 0]);
        assert_eq!(older.quality(1), None);

        let written = serde_json::to_value(&older).expect("written");
        assert!(written.get("q").is_none(), "absent while empty: {written}");
    }

    /// The two states travel as ADR-0117 and `ipc.md` describe them, and a
    /// state a newer service adds is read rather than refused (ADR-0086).
    #[test]
    fn values_that_are_not_valid_say_why() {
        let frame = Frame {
            seq: 8,
            t: 2000,
            layout: 2,
            s: vec![Some(45.25), None, None],
            c: Vec::new(),
            q: vec![
                ValueQuality {
                    index: 1,
                    state: ValueState::Stale,
                    last: Some(47.5),
                    since: Some(1000),
                },
                ValueQuality {
                    index: 2,
                    state: ValueState::Missing,
                    last: None,
                    since: None,
                },
            ],
            h: Vec::new(),
        };

        let written = serde_json::to_value(&frame).expect("written");
        assert_eq!(
            written["q"],
            serde_json::json!([
                {"index": 1, "state": "stale", "last": 47.5, "since": 1000},
                {"index": 2, "state": "missing"}
            ])
        );
        assert_eq!(written["s"], serde_json::json!([45.25, null, null]));
        let read: Frame = serde_json::from_value(written).expect("read back");
        assert_eq!(read, frame);
        assert_eq!(
            read.quality(1).map(|entry| entry.state),
            Some(ValueState::Stale)
        );
        assert_eq!(read.quality(0), None, "a valid value has no entry");

        let later: Frame = serde_json::from_str(
            r#"{"seq": 9, "t": 3000, "layout": 2, "s": [null], "c": [],
                "q": [{"index": 0, "state": "calibrating", "reason": "x"}]}"#,
        )
        .expect("an unknown state is read");
        assert_eq!(later.q[0].state, ValueState::Unknown);
    }

    /// A frame in which no curve holds a temperature apart from its reading
    /// carries no `h` at all, so it is exactly as long as before ADR-0120; a
    /// frame of an older service, which never sends one, is read as holding
    /// nothing.
    #[test]
    fn a_frame_without_held_temperatures_is_read_and_written_as_before() {
        let older: Frame = serde_json::from_str(
            r#"{"seq": 7, "t": 1000, "layout": 2, "s": [45.25, null], "c": [[62.0, "curve"]]}"#,
        )
        .expect("a frame without the field");
        assert_eq!(older.h, [] as [HeldTemperature; 0]);
        assert_eq!(older.held(0), None);

        let written = serde_json::to_value(&older).expect("written");
        assert!(written.get("h").is_none(), "absent while empty: {written}");
    }

    /// The held temperature travels as ADR-0120 and `ipc.md` describe it, and
    /// an entry with a field a newer service adds is read rather than refused
    /// (ADR-0086).
    #[test]
    fn a_held_temperature_names_its_output_and_the_degrees() {
        let frame = Frame {
            seq: 8,
            t: 2000,
            layout: 2,
            s: vec![Some(53.5)],
            c: vec![
                (Some(40.0), "curve".to_owned()),
                (None, "hardware".to_owned()),
            ],
            q: Vec::new(),
            h: vec![HeldTemperature {
                index: 0,
                celsius: 52.0,
            }],
        };

        let written = serde_json::to_value(&frame).expect("written");
        assert_eq!(
            written["h"],
            serde_json::json!([{"index": 0, "celsius": 52.0}])
        );
        assert_eq!(
            written["c"],
            serde_json::json!([[40.0, "curve"], [null, "hardware"]]),
            "c is as it was"
        );
        let read: Frame = serde_json::from_value(written).expect("read back");
        assert_eq!(read, frame);
        assert_eq!(read.held(0), Some(52.0));
        assert_eq!(
            read.held(1),
            None,
            "an output that holds nothing has no entry"
        );

        let later: Frame = serde_json::from_str(
            r#"{"seq": 9, "t": 3000, "layout": 2, "s": [53.5], "c": [[40.0, "curve"]],
                "h": [{"index": 0, "celsius": 52.0, "since": 1000}]}"#,
        )
        .expect("an entry with an unknown field is read");
        assert_eq!(later.held(0), Some(52.0));
    }

    /// ADR-0214: a program registers with its identifier, its name, its
    /// sensors and its time, and the time may be left out.
    #[test]
    fn a_program_registers_as_ipc_md_shows() {
        let register: ExternalRegister = serde_json::from_value(serde_json::json!({
            "id": "wasser-bruecke", "name": "Wasser-Brücke",
            "sensors": [
                { "id": "wasser-ein", "name": "Wasser ein", "kind": "temperature" },
                { "id": "durchfluss", "name": "Durchfluss", "kind": "flow" }
            ]
        }))
        .expect("a registration");

        assert_eq!(register.id, "wasser-bruecke");
        assert_eq!(register.validity_s, None);
        assert_eq!(
            register.sensors[1].kind,
            hwcockpit_config::ExternalKind::Flow
        );
        // Written back without the time it did not name.
        let written = serde_json::to_value(&register).expect("written");
        assert!(written.get("validity_s").is_none(), "{written}");

        // A kind a program may not deliver is not a registration.
        assert!(
            serde_json::from_value::<ExternalRegister>(serde_json::json!({
                "id": "w", "name": "W",
                "sensors": [{ "id": "v", "name": "V", "kind": "voltage" }]
            }))
            .is_err()
        );
    }

    /// The answer to a registration reads a state a newer service gives as
    /// unknown rather than failing (ADR-0086).
    #[test]
    fn a_registration_is_granted_or_pending_or_unknown() {
        for (text, state) in [
            ("granted", ConsentState::Granted),
            ("pending", ConsentState::Pending),
            ("withdrawn", ConsentState::Unknown),
        ] {
            let answer: ExternalRegistered =
                serde_json::from_value(serde_json::json!({ "state": text })).expect("an answer");
            assert_eq!(answer.state, state, "{text}");
        }
        assert_eq!(
            serde_json::to_value(ExternalRegistered {
                state: ConsentState::Pending
            })
            .expect("written"),
            serde_json::json!({ "state": "pending" })
        );
    }

    /// A push is values by the sensor's identifier, and `null` for one the
    /// program has no reading for now.
    #[test]
    fn a_push_carries_values_and_nothing_for_a_sensor_without_one() {
        let push: ExternalPush = serde_json::from_value(serde_json::json!({
            "values": { "wasser-ein": 31.5, "pumpe": 2400, "durchfluss": null }
        }))
        .expect("a push");

        assert_eq!(push.values["wasser-ein"], Some(31.5));
        assert_eq!(push.values["pumpe"], Some(2400.0));
        assert_eq!(push.values["durchfluss"], None);
        assert!(serde_json::from_value::<ExternalPush>(serde_json::json!({})).is_err());
    }

    /// `controls.consent` to a chip is written as it was before ADR-0252,
    /// without `control`; to one output with it (ADR-0252); and an answer
    /// of a service before ADR-0252 reads with none.
    #[test]
    fn a_consent_to_a_chip_or_to_one_output_reads_and_writes_as_ipc_md_shows() {
        assert_eq!(
            serde_json::to_value(ConsentGive::new("lpc/nct6687d")).expect("json"),
            serde_json::json!({ "chip": "lpc/nct6687d" })
        );
        assert_eq!(
            serde_json::to_value(ConsentGive::output("lpc/it8688e", "lpc/it8688e/control/2"))
                .expect("json"),
            serde_json::json!({ "chip": "lpc/it8688e", "control": "lpc/it8688e/control/2" })
        );
        let older: ConsentGiven =
            serde_json::from_value(serde_json::json!({ "chip": "lpc/nct6687d" })).expect("given");
        assert_eq!(older.control, None);
        let status: SystemStatus = serde_json::from_value(serde_json::json!({
            "regulating": true, "emergency": false, "emergency_state": "armed",
            "uptime_s": 1, "cycles": 1, "uncheckable": ["lpc/it8688e/control/2"]
        }))
        .expect("a status");
        assert_eq!(status.uncheckable, ["lpc/it8688e/control/2"]);
    }

    /// What the window reads and sends about programs: the list, the
    /// decision and its answer.
    #[test]
    fn the_consents_read_and_write_as_ipc_md_shows() {
        let consents: Consents = serde_json::from_value(serde_json::json!({
            "granted": [{
                "id": "wasser-bruecke", "name": "Wasser-Brücke",
                "account": "S-1-5-21-1-2-3-1001", "validity_s": 30,
                "sensors": [{ "id": "wasser-ein", "name": "Wasser ein", "kind": "temperature" }]
            }],
            "pending": [{
                "id": "pumpe", "name": "Pumpe", "account": "S-1-5-21-1-2-3-1002",
                "account_name": "PC\\Bediener", "validity_s": 10,
                "sensors": [{ "id": "drehzahl", "name": "Drehzahl", "kind": "speed" }]
            }]
        }))
        .expect("the consents");
        assert_eq!(consents.granted[0].id, "wasser-bruecke");
        assert_eq!(consents.pending[0].account_name, "PC\\Bediener");
        assert_eq!(
            consents.pending[0].sensors[0].kind,
            hwcockpit_config::ExternalKind::Speed
        );

        assert_eq!(
            serde_json::to_value(ConsentDecide {
                id: "pumpe".to_owned(),
                allow: false,
                revoke: false,
            })
            .expect("written"),
            serde_json::json!({ "id": "pumpe", "allow": false })
        );
        // ADR-0270: a take-back says so; absent, it is none.
        assert_eq!(
            serde_json::to_value(ConsentDecide {
                id: "pumpe".to_owned(),
                allow: false,
                revoke: true,
            })
            .expect("written"),
            serde_json::json!({ "id": "pumpe", "allow": false, "revoke": true })
        );
        let read: ConsentDecide =
            serde_json::from_value(serde_json::json!({ "id": "pumpe", "allow": false }))
                .expect("a decision");
        assert!(!read.revoke);
        let decided: ConsentDecided = serde_json::from_value(serde_json::json!({
            "id": "pumpe", "granted": false, "revision": 18
        }))
        .expect("an answer");
        assert_eq!(decided.revision, 18);
    }

    /// Every code this build knows is named, and one it does not keeps its
    /// number to be shown (ADR-0086).
    #[test]
    fn an_error_code_is_named_or_kept() {
        use error_code as c;
        for (code, kind) in [
            (c::PARSE_ERROR, ErrorCode::ParseError),
            (c::INVALID_REQUEST, ErrorCode::InvalidRequest),
            (c::METHOD_NOT_FOUND, ErrorCode::MethodNotFound),
            (c::INVALID_PARAMS, ErrorCode::InvalidParams),
            (c::INTERNAL_ERROR, ErrorCode::InternalError),
            (c::UNAUTHORIZED, ErrorCode::Unauthorized),
            (c::CONFLICT, ErrorCode::Conflict),
            (c::VALIDATION_FAILED, ErrorCode::ValidationFailed),
            (c::NOT_FOUND, ErrorCode::NotFound),
            (c::UNSUPPORTED, ErrorCode::Unsupported),
            (c::BUSY, ErrorCode::Busy),
            (c::PROTOCOL_MISMATCH, ErrorCode::ProtocolMismatch),
            (c::CONSENT_REQUIRED, ErrorCode::ConsentRequired),
            (c::CONFIG_SEALED, ErrorCode::ConfigSealed),
            (c::NAME_TAKEN, ErrorCode::NameTaken),
            (c::TOO_OFTEN, ErrorCode::TooOften),
            (c::LIMIT_REACHED, ErrorCode::LimitReached),
        ] {
            assert_eq!(ErrorCode::from(code), kind);
        }
        let later: crate::RpcError =
            serde_json::from_str(r#"{"code": -32099, "message": "something_new"}"#)
                .expect("an unknown code is read");
        assert_eq!(later.kind(), ErrorCode::Unknown(-32099));
    }
}
