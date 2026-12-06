// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The drives of the machine (F-034, ADR-0033).
//!
//! HardwareCockpit reads three things from a drive: how warm it is, how much of its
//! life is used up, and the counters behind those two. Everything comes
//! through `DeviceIoControl` on a handle to `\\.\PhysicalDriveN`, so there
//! is no kernel driver and no vendor library in the way - which is what
//! F-046 asks for.
//!
//! **Nothing here writes.** No threshold is set, no feature changed, no
//! firmware touched; a drive is the one part of a machine where a wrong
//! write costs more than a fan (ADR-0033).
//!
//! # Two roads, one shape
//!
//! - **NVMe** answers log page 02h, the health page, through a documented
//!   query (`nvme`). Every NVMe controller has to.
//! - **SATA** drives mostly do not answer that query. Their road is the ATA
//!   pass-through with the SMART attributes, which is a file of its own and
//!   comes with the reference machine (ADR-0033).
//!
//! Both end in the same [`Health`]: what the engine reads as sensors, and
//! the table the interface shows.
//!
//! # A handle per reading
//!
//! Each reading opens its own handle rather than keeping one. A drive can be
//! pulled out of a machine while HardwareCockpit runs, and a handle held open keeps
//! the device alive for Windows long after the drive is gone.

#[cfg(windows)]
mod ata;
mod device;
pub mod judge;
#[cfg(windows)]
mod nvme;
pub mod profile;
#[cfg(windows)]
mod volumes;

use std::fmt;

/// How many drive numbers are looked at.
///
/// Windows numbers physical drives from nought and leaves gaps where drives
/// were removed, so the scan does not stop at the first miss. Sixty-four is
/// far past what a machine with fans in it has.
#[cfg(windows)]
const DRIVES: u32 = 64;

/// How a drive is attached, which decides how its health is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bus {
    /// NVMe, read through the documented log page query.
    Nvme,
    /// ATA, SATA or ATAPI - the pass-through road.
    Ata,
    /// Behind a USB bridge. What such a bridge passes through differs by
    /// chip; most pass nothing.
    Usb,
    /// Anything else: RAID volumes, storage spaces, SD cards, virtual
    /// drives. Listed, not read.
    Other,
}

/// One drive of the machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drive {
    /// The number Windows gave it - the `N` of `\\.\PhysicalDriveN`, and the
    /// device part of every sensor identifier of this drive.
    pub number: u32,
    /// Vendor and product as the drive names itself.
    pub model: String,
    /// The serial number. This is what a drive is recognised by when the
    /// numbers shift (ADR-0033); it may be empty.
    pub serial: String,
    /// How it is attached.
    pub bus: Bus,
    /// How large it is, in bytes, as far as Windows says.
    pub bytes: Option<u64>,
    /// The firmware revision, as the drive reports it. May be empty.
    pub firmware: String,
    /// Whether the medium can be taken out - a card reader, not a disk.
    pub removable: bool,
    /// How the drive is divided, with the letters that sit on it (ADR-0042).
    ///
    /// Empty where the handle had no read access, which is what a HardwareCockpit
    /// without rights gets. The table is read once when the drive is found:
    /// it is not a measurement and belongs in no history. What sits on it -
    /// the letters and how full they are - is put on again whenever
    /// somebody asks ([`Drive::remount`], ADR-0149).
    pub partitions: Vec<Partition>,
    /// The style of that table, read with it: MBR, GPT, or none at all.
    /// Nothing where the table could not be read, as [`Drive::partitions`] is
    /// then empty.
    pub style: Option<Style>,
    /// Whether it spins - has a seek penalty - as Windows says, without a
    /// command to the drive (ADR-0166). Nothing where Windows does not say.
    pub spins: Option<bool>,
    /// Whether a medium is in it, for a drive whose medium can be taken out
    /// ([`Drive::removable`]): `Some(false)` is a card reader with no card
    /// in it, which has nothing to read and stays listed so that a card put
    /// in later finds its place. Nothing for every other drive, which is not
    /// asked, and where the answer says neither (`medium`).
    ///
    /// Asked whenever the drive is looked at, with the question the service
    /// puts to such a drive between two looks ([`medium_now`]), so that a
    /// card put in or taken out shows as a different answer.
    pub medium: Option<bool>,
}

/// Whether a drive may be read now without waking it (ADR-0166).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Awake {
    /// Not a hard disk, or a hard disk Windows says is running.
    Running,
    /// A hard disk Windows says is spun down.
    Asleep,
    /// A hard disk whose power state Windows cannot name. Not read either:
    /// a wrong answer has to err towards "not read" and not "woken"
    /// (ADR-0166, which keeps ADR-0055's defaults).
    Unknown,
}

/// One drive letter as Windows has it at one moment: where it sits, and how
/// full it is ([`mounted`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mounted {
    /// The letter, upper case.
    pub letter: char,
    /// Which physical drive it begins on.
    pub drive: u32,
    /// Where on that drive, which is what pairs it with a partition.
    pub offset: u64,
    /// Free bytes, where the file system answered.
    pub free: Option<u64>,
    /// Total bytes of the volume as the file system counts them.
    pub total: Option<u64>,
}

/// The style of a drive's partition table (ADR-0042).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// A master boot record: four entries, and logical partitions inside an
    /// extended one.
    Mbr,
    /// A GUID partition table.
    Gpt,
    /// No table at all - a disk nobody has initialised.
    Raw,
}

/// What a partition is for, by the type its table gives it.
///
/// Only the types Windows sets up and a reader meets on a Windows machine are
/// told apart; everything else - another system's partitions among them - is
/// [`Kind::Other`], and not guessed at. The letter on a partition says more
/// about its use than its type does, and the type says nothing of the file
/// system on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    /// Data: a basic data partition on GPT, a FAT or IFS type on MBR - NTFS,
    /// exFAT and FAT are all written as one of those.
    Data,
    /// The EFI system partition the firmware starts Windows from.
    Efi,
    /// The partition Microsoft reserves on a GPT disk, which holds no file
    /// system.
    Reserved,
    /// Windows' recovery partition.
    Recovery,
    /// Part of a dynamic disk (logical disk manager).
    Dynamic,
    /// The frame an MBR disk keeps its logical partitions in.
    Extended,
    /// A type HardwareCockpit does not name.
    #[default]
    Other,
}

/// One partition of a drive, and what is mounted on it.
///
/// The letter is an **answer, not an assurance** (ADR-0042): a volume can
/// span several drives, sit in a folder instead of a letter, or have none at
/// all. A partition without a letter may still be perfectly in use.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Partition {
    /// Its number in the drive's own table.
    pub number: u32,
    /// Where it begins on the drive, in bytes.
    pub offset: u64,
    /// How long it is, in bytes.
    pub bytes: u64,
    /// What it is for, by its type in the table.
    pub kind: Kind,
    /// The drive letter mounted here, where there is one.
    pub letter: Option<char>,
    /// Bytes still free on it, as the file system counts them.
    pub free: Option<u64>,
    /// What the file system calls its own size - a little under
    /// [`Partition::bytes`], because it keeps some for itself.
    pub usable: Option<u64>,
}

impl Drive {
    /// Whether this is a hard disk for ADR-0166: one Windows says spins, and
    /// one about which it says nothing (ADR-0055, kept). Only a drive Windows
    /// says does not spin is spared the question whether it sleeps.
    #[must_use]
    pub fn hard_disk(&self) -> bool {
        self.spins != Some(false)
    }

    /// Puts the letters as they stand now on this drive's partitions, with
    /// how full each is (ADR-0149).
    ///
    /// The partition table stays the one read when the drive was found; what
    /// changes is what is mounted on it and how much of that is free. A
    /// partition no letter of `mounted` sits on loses the letter it had: a
    /// letter can be taken away while the service runs.
    ///
    /// The free space is still no sensor and has no history (ADR-0042). It is
    /// a figure on a card, and a figure read once when the service started
    /// is wrong an hour later - which is all this is for.
    ///
    /// LibreHardwareMonitor reads the same pair with every update and makes a
    /// load sensor "Used Space" of it, the free bytes of the drive's
    /// partitions against the size of the drive
    /// (`Hardware/Storage/StorageDevice.cs`, lines 454-474).
    pub fn remount(&mut self, mounted: &[Mounted]) {
        pair(self.number, &mut self.partitions, mounted);
    }

    /// A short digest of the serial number, for everything that is kept or
    /// sent on.
    ///
    /// The serial number itself belongs on the machine's own screen, where
    /// somebody looks up a warranty with it. What is written down instead - in
    /// the configuration that anchors a drive (ADR-0033), in a report sent to a
    /// developer, in a fixture - is this digest: it tells two drives apart and
    /// names neither (`data-model.md`).
    ///
    /// A drive without a serial number has no fingerprint either: there is
    /// nothing to recognise it by.
    pub fn fingerprint(&self) -> Option<String> {
        if self.serial.is_empty() {
            return None;
        }
        Some(crate::fingerprint::of(self.serial.as_bytes()))
    }
}

/// What a value means, so that the interface can write it down properly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quantity {
    /// A bit field, shown as such.
    Flags,
    /// Whole Kelvin, as NVMe keeps its temperatures.
    Kelvin,
    /// Percent.
    Percent,
    /// A plain count of things.
    Count,
    /// Hours.
    Hours,
    /// Minutes.
    Minutes,
    /// Seconds.
    Seconds,
    /// Bytes.
    Bytes,
}

/// One row of the table a drive shows about itself.
///
/// The table holds what the drive said, not what HardwareCockpit made of it: the
/// readings above are derived from these rows, and a reader who wants the number
/// the firmware reported finds it here (ADR-0033).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attribute {
    /// A language-neutral code the interface translates, such as
    /// `power-on-hours`. Empty means an attribute nobody has named.
    pub key: String,
    /// The attribute number, where there is one. NVMe has named fields, ATA
    /// numbered ones.
    pub number: Option<u8>,
    /// What the raw value means.
    pub quantity: Quantity,
    /// The value as the drive keeps it.
    pub raw: u64,
    /// The normalised value, where the drive keeps one (ATA).
    pub current: Option<u8>,
    /// The worst it has been.
    pub worst: Option<u8>,
    /// Below which the drive calls the attribute failed.
    pub threshold: Option<u8>,
}

/// What a drive says about its health.
///
/// How a drive stands, in the three words the window has for it (`Verdict`
/// in `crates/hwcockpit-ui-core/src/drives.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Nothing the matter.
    Healthy,
    /// Worth keeping an eye on.
    Watch,
    /// In trouble.
    Serious,
}

impl Verdict {
    /// The code the protocol carries, the window's own.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::Healthy => "healthy",
            Self::Watch => "watch",
            Self::Serious => "serious",
        }
    }
}

/// Every field is missing rather than nought where the drive keeps no such
/// number: a drive without a life counter is not a drive at the end of its
/// life (ADR-0026).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Health {
    /// The temperature of the drive as a whole, in degrees Celsius.
    pub temperature: Option<f64>,
    /// Above this the drive warns.
    pub warning: Option<f64>,
    /// Above this it calls itself critical.
    pub critical: Option<f64>,
    /// Further sensors, where a drive has more than one: each with its
    /// number, one to eight, as the drive numbers them - a drive that keeps
    /// sensors one and three keeps no second.
    pub others: Vec<(u8, f64)>,
    /// How much of the rated life is left, in percent.
    pub life_left: Option<f64>,
    /// How much of the spare area is left, in percent.
    pub spare: Option<f64>,
    /// How much has been read from it since it was made.
    pub read_bytes: Option<u64>,
    /// How much has been written to it.
    pub written_bytes: Option<u64>,
    /// How long it has been powered on.
    pub power_on_hours: Option<u64>,
    /// How often it has been switched on.
    pub power_cycles: Option<u64>,
    /// Errors the drive could not put right.
    pub errors: Option<u64>,
    /// Everything the drive said, row by row.
    pub attributes: Vec<Attribute>,
    /// Which maker's profile named the rows and gave the readings it gave
    /// (ADR-0162); nothing where no profile with meanings applies - an NVMe
    /// drive, whose fields are named by its standard, and every SATA drive
    /// whose maker's table is not ported yet.
    pub derived: Option<Derived>,
    /// How a hard disk stands by its attributes, and which one says so
    /// (ADR-0166, `judge`). Nothing for every other drive, which the window
    /// judges from its life, spare and errors.
    pub judged: Option<judge::Judged>,
}

/// What a maker's profile made of a drive's attributes, and from which
/// attribute each reading comes (ADR-0162: every figure carries its source).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Derived {
    /// The profile's code: `samsung` ([`profile::Profile::code`]).
    pub profile: &'static str,
    /// The attribute the life left was read from.
    pub life: Option<u8>,
    /// The attribute the amount written was read from.
    pub written: Option<u8>,
    /// The attribute the amount read was read from.
    pub read: Option<u8>,
}

/// The drives of this machine.
///
/// A number that answers nothing is skipped; a number that answers but says
/// nothing about itself is still a drive, with the little that is known.
#[cfg(windows)]
pub fn list() -> Vec<Drive> {
    (0..DRIVES).filter_map(look_at).collect()
}

/// The disks Windows has now, by the path of each one's device interface -
/// without opening any of them.
///
/// What notices a drive that came or went between two looks: the Plug and
/// Play manager lists the interfaces of the disk class that are present,
/// `GUID_DEVINTERFACE_DISK`, from what it keeps, and no drive is asked
/// anything. The template asks for the same class with `DIGCF_PRESENT`
/// (DiskInfoToolkit, `Pnp/PnpDiskEnumerator.cs`, lines 26 and 59-60) and
/// looks at its drives again when an interface of it arrives or goes
/// (`Monitoring/WindowsStorageDeviceChangeMonitor.cs`, lines 165-173 and 194).
///
/// # Errors
///
/// Where the Plug and Play manager does not answer.
#[cfg(windows)]
pub fn present() -> Result<Vec<String>, crate::HwError> {
    crate::pnp::present(&windows::Win32::System::Ioctl::GUID_DEVINTERFACE_DISK)
}

/// One drive as a look found it ([`list_sparing`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// The drive.
    pub drive: Drive,
    /// Whether it is the one the caller knew, handed back as it was and not
    /// looked at again: a hard disk that sleeps (ADR-0166).
    pub spared: bool,
}

/// The drives of this machine, sparing the sleeping hard disks among `known`.
///
/// What [`list`] does, with one difference: a drive of `known` that is a hard
/// disk, still the one at its number, and not running by Windows' word is
/// handed back as it was rather than looked at again. A look opens every
/// drive for reading, and a handle opened for reading can already spin a
/// sleeping disk up (DiskInfoToolkit, `Utilities/StoragePowerStateHelper.cs`,
/// the comment on its access-0 handle). Whether it is still the one at its
/// number, and whether it runs, is asked on a handle opened for queries
/// alone - the drive's own descriptor, which the storage stack answers on
/// such a handle, and its power state, as [`awake`] asks it.
///
/// A look after a drive came or went looks at the drives that stayed as
/// well; this is what keeps such a look from waking one of them.
#[cfg(windows)]
pub fn list_sparing(known: &[Drive]) -> Vec<Listed> {
    (0..DRIVES)
        .filter_map(|number| {
            if let Some(drive) = known
                .iter()
                .find(|drive| drive.number == number)
                .filter(|drive| asleep_here(drive))
            {
                return Some(Listed {
                    drive: drive.clone(),
                    spared: true,
                });
            }
            look_at(number).map(|drive| Listed {
                drive,
                spared: false,
            })
        })
        .collect()
}

/// Whether a drive known from the last look is to be spared now: asked on a
/// handle opened for queries alone.
#[cfg(windows)]
fn asleep_here(known: &Drive) -> bool {
    if !known.hard_disk() {
        return false;
    }
    let Ok(device) = device::Device::open_for_queries(known.number) else {
        return false;
    };
    let same = device
        .describe()
        .is_some_and(|now| now.model == known.model && now.serial == known.serial);
    spared(known.hard_disk(), device.powered_on(), same)
}

/// Whether a known drive is spared a look: a hard disk, still the one at its
/// number, and not running by Windows' word. Where Windows cannot name its
/// power state it is spared as well - a wrong answer errs towards "not
/// read", not "woken" (ADR-0166, keeping ADR-0055's defaults).
#[cfg_attr(
    not(windows),
    expect(dead_code, reason = "the look that asks it is Windows'")
)]
fn spared(hard_disk: bool, powered_on: Option<bool>, same: bool) -> bool {
    hard_disk && same && powered_on != Some(true)
}

/// One drive, or nothing where that number has none.
#[cfg(windows)]
fn look_at(number: u32) -> Option<Drive> {
    let device = device::Device::open(number).ok()?;
    let description = device.describe()?;
    let mut drive = Drive {
        number,
        model: description.model,
        serial: description.serial,
        bus: description.bus,
        bytes: device.length(),
        firmware: description.firmware,
        removable: description.removable,
        partitions: Vec::new(),
        style: None,
        spins: device.spins(),
        medium: None,
    };
    if let Some((style, partitions)) = partitions_of(number, &device) {
        drive.style = Some(style);
        drive.partitions = partitions;
    }
    // Not on the handle open here but as the service asks between two looks,
    // on a handle of its own opened for queries: the answer kept is then the
    // one the next question is compared with, and a handle with other rights
    // cannot make the two differ while the medium stays (`medium_now`). Only
    // where the medium can be taken out - a fixed disk has its medium.
    drive.medium = medium_now(&drive);
    Some(drive)
}

/// Whether a medium is in the drive now, for a drive whose medium can be
/// taken out ([`Drive::removable`]); nothing for every other drive, which is
/// not asked, and where the answer says neither (`medium`).
///
/// What the service asks of such a drive between two looks: a card put into
/// a reader, or taken out, leaves the disk's device interface as it was, so
/// the set of disks ([`present`]) does not show it. The template asks the
/// same of the drives it watches in a loop of its own, every second by
/// default, and looks at its drives again where an answer differs from the
/// one before (DiskInfoToolkit, `Storage.cs`, `MediaWatchLoop()`, lines
/// 980-1002, `CheckForRemovableMediaStateChangesCore()`, lines 1012-1043,
/// the delay on line 102).
///
/// Asked on a handle opened for queries alone
/// (`device::Device::open_for_queries`): the question needs no access on the
/// handle (`device::Device::check_verify`), and such a handle cannot spin a
/// sleeping disk up. A drive that counts as a
/// hard disk is asked only where Windows says it runs - on that handle, as
/// [`awake`] asks it -, and a hard disk not running by Windows' word, or
/// whose power state Windows cannot name, is spared the question as it is
/// spared a look (ADR-0166, `spared`). A card reader names no seek penalty
/// and so counts as a hard disk; Windows names its power state as on.
#[cfg(windows)]
#[must_use]
pub fn medium_now(drive: &Drive) -> Option<bool> {
    if !drive.removable {
        return None;
    }
    let device = device::Device::open_for_queries(drive.number).ok()?;
    if spared(drive.hard_disk(), device.powered_on(), true) {
        return None;
    }
    medium(device.check_verify())
}

/// Whether a medium is in a drive whose medium can be taken out, by what
/// `IOCTL_STORAGE_CHECK_VERIFY2` answered: the Win32 error code where it
/// failed (`device::Device::check_verify`).
///
/// The template asks the same question of the same drives - a drive whose
/// descriptor says its medium can be taken out is one it watches
/// (DiskInfoToolkit, `Monitoring/StorageMediaPresenceMonitor.cs`,
/// `IsMediaWatchCandidate()`, lines 149-152) - and takes a drive that
/// answers as one with a medium (`GetMediaPresentState()`, lines 200-205).
/// It takes every other answer, after its further questions, as no medium
/// (line 245) and leaves such a drive out of its list (lines 73-109).
/// HardwareCockpit is narrower on both: only the two codes that say "no medium"
/// mean no medium - `ERROR_NOT_READY`, which an empty card reader of the
/// notebook answers, and `ERROR_NO_MEDIA_IN_DRIVE` -, any other refusal
/// says nothing, and the drive stays listed either way.
#[cfg_attr(
    not(windows),
    expect(dead_code, reason = "the look that asks it is Windows'")
)]
fn medium(answer: Result<(), u32>) -> Option<bool> {
    /// `ERROR_NOT_READY`: "The device is not ready."
    const NOT_READY: u32 = 21;
    /// `ERROR_NO_MEDIA_IN_DRIVE`: "No media in drive."
    const NO_MEDIA: u32 = 1112;
    // Microsoft's numbers or it does not compile, where the crate is there.
    #[cfg(windows)]
    const _: () = assert!(
        windows::Win32::Foundation::ERROR_NOT_READY.0 == NOT_READY
            && windows::Win32::Foundation::ERROR_NO_MEDIA_IN_DRIVE.0 == NO_MEDIA
    );
    match answer {
        Ok(()) => Some(true),
        Err(NOT_READY | NO_MEDIA) => Some(false),
        Err(_) => None,
    }
}

/// Whether the drive may be read now without waking it (ADR-0166).
///
/// A drive that does not spin always may. For a hard disk Windows is asked,
/// on a handle opened for queries alone - never for reading, which can spin
/// a sleeping disk up by itself (`device::Device::open_for_queries`).
#[cfg(windows)]
#[must_use]
pub fn awake(drive: &Drive) -> Awake {
    if !drive.hard_disk() {
        return Awake::Running;
    }
    match device::Device::open_for_queries(drive.number)
        .ok()
        .and_then(|device| device.powered_on())
    {
        Some(true) => Awake::Running,
        Some(false) => Awake::Asleep,
        None => Awake::Unknown,
    }
}

/// The style of one drive's table and its partitions, each with the letter
/// that sits on it; nothing where the table could not be read.
///
/// Windows answers this backwards - a volume knows its drive, a drive does
/// not know its volumes - so the two are read separately and paired by where
/// they begin. A partition nothing is mounted on keeps its place in the list
/// without a letter.
#[cfg(windows)]
fn partitions_of(number: u32, device: &device::Device) -> Option<(Style, Vec<Partition>)> {
    let layout = device.partitions()?;
    let mut partitions: Vec<Partition> = layout
        .partitions
        .into_iter()
        .map(|partition| Partition {
            number: partition.number,
            offset: partition.offset,
            bytes: partition.bytes,
            kind: partition.kind,
            ..Partition::default()
        })
        .collect();
    pair(number, &mut partitions, &mounted(&[]));
    Some((layout.style, partitions))
}

/// Every drive letter of the machine as it stands now, with how full it is.
///
/// Letters that answer nothing are left out rather than guessed at
/// (`volumes::all`). One call serves every drive: a letter knows its drive,
/// a drive does not know its letters.
///
/// `sparing` names the drives whose letters are not asked how full they are:
/// hard disks that sleep (ADR-0166). Where a letter lives is asked of the
/// volume manager on a handle opened for nothing; how full it is, of its
/// file system - which a sleeping disk is spared, as the template spares it
/// the partition read (`DiskInfoToolkit/Storage.cs`, the loop over
/// `PopulatePartitions`, skipping a disk whose `IsDevicePowerOn` is false).
/// Such a letter comes back without `free` and `total`.
#[cfg(windows)]
#[must_use]
pub fn mounted(sparing: &[u32]) -> Vec<Mounted> {
    volumes::all(sparing)
        .into_iter()
        .map(|volume| Mounted {
            letter: volume.letter,
            drive: volume.drive,
            offset: volume.offset,
            free: volume.free,
            total: volume.total,
        })
        .collect()
}

/// Drives are a Windows matter (ADR-0002).
#[cfg(not(windows))]
#[must_use]
pub fn mounted(sparing: &[u32]) -> Vec<Mounted> {
    let _ = sparing;
    Vec::new()
}

/// Pairs the partitions of drive `number` with the letters that begin where
/// they begin. A partition nothing is mounted on keeps its place in the list
/// without a letter.
fn pair(number: u32, partitions: &mut [Partition], mounted: &[Mounted]) {
    for partition in partitions {
        let on_it = mounted
            .iter()
            .find(|volume| volume.drive == number && volume.offset == partition.offset);
        partition.letter = on_it.map(|volume| volume.letter);
        partition.free = on_it.and_then(|volume| volume.free);
        partition.usable = on_it.and_then(|volume| volume.total);
    }
}

/// Why a drive said nothing about its health.
///
/// A code rather than a sentence: the service logs it and the interface
/// writes it in the reader's language (`ipc.md`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unreadable {
    /// Reading a health page wants a handle for reading and writing, and
    /// that wants the rights the service runs with. The drive is still
    /// listed, and its temperature may still be read (F-046).
    NeedsService,
    /// The drive answered the query and said nothing - a bus HardwareCockpit does
    /// not read yet, or a bridge that passes nothing through.
    Silent,
    /// It is not there any more.
    Gone(String),
}

impl fmt::Display for Unreadable {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NeedsService => formatter.write_str("needs_service"),
            Self::Silent => formatter.write_str("drive_silent"),
            Self::Gone(why) => write!(formatter, "gone: {why}"),
        }
    }
}

/// The sensors beside the composite, each under its number: one to eight,
/// the numbers an NVMe drive gives them. An index outside that is not one of
/// them and is left out.
#[cfg_attr(
    not(windows),
    expect(dead_code, reason = "the queries that number them are Windows'")
)]
fn numbered(values: impl Iterator<Item = (u16, f64)>) -> Vec<(u8, f64)> {
    values
        .filter_map(|(index, celsius)| {
            let number = u8::try_from(index).ok()?;
            (1..=8).contains(&number).then_some((number, celsius))
        })
        .collect()
}

/// What a drive says about its health, read in full.
///
/// This is the slow reading: a log page, or later the SMART attributes. The
/// service asks for it every minute, not every cycle (ADR-0033).
///
/// # Errors
///
/// [`Unreadable::Gone`] when the drive cannot be opened. When it gives no
/// health attributes: [`Unreadable::Silent`] where the handle was opened for
/// reading and writing, [`Unreadable::NeedsService`] where it was opened only
/// for queries.
#[cfg(windows)]
pub fn health(drive: &Drive) -> Result<Health, Unreadable> {
    let device =
        device::Device::open(drive.number).map_err(|error| Unreadable::Gone(error.to_string()))?;

    let mut health = match drive.bus {
        Bus::Nvme => device
            .nvme_log_page(nvme::HEALTH_PAGE, u32::MAX)
            .or_else(|| device.nvme_log_page(nvme::HEALTH_PAGE, 1))
            .and_then(|page| nvme::health(&page))
            .unwrap_or_default(),
        // A SATA drive keeps its numbers as SMART attributes instead
        // (ADR-0033). USB enclosures mostly pass nothing through, and ask
        // anyway costs one refused call. The thresholds come in a sector of
        // their own, asked for only where the attributes answered.
        Bus::Ata | Bus::Usb | Bus::Other => device
            .ata_smart(ata::READ_ATTRIBUTES, ata::ANSWER)
            .as_deref()
            .and_then(ata::rows)
            .map(
                |rows| match device.ata_smart(ata::READ_THRESHOLDS, ata::ANSWER) {
                    Some(sector) => ata::with_thresholds(rows, &sector),
                    None => rows,
                },
            )
            .map(|rows| ata::health(&rows, &drive.model, &drive.firmware, drive.hard_disk()))
            .unwrap_or_default(),
    };

    if let Some(temperatures) = device.temperatures() {
        health.warning = temperatures.warning;
        health.critical = temperatures.critical;
        // The storage stack is the better source where it answers: it says
        // degrees, and it says them for drives that keep no health page.
        let mut values = temperatures.values.into_iter();
        if let Some((_, first)) = values.next() {
            health.temperature = Some(first);
            health.others = numbered(values);
        }
    }

    if health.attributes.is_empty() {
        return Err(if device.reads_protocol() {
            Unreadable::Silent
        } else {
            Unreadable::NeedsService
        });
    }
    Ok(health)
}

/// How warm a drive is, without reading anything else.
///
/// This is the quick reading, the one a curve may follow, and the service
/// asks for it every cycle. It is the storage stack's own answer and
/// nothing more: a drive that keeps its temperature in its health page
/// alone stays silent here, and the slow reading brings it (ADR-0033).
#[cfg(windows)]
pub fn temperature(drive: &Drive) -> Option<f64> {
    temperatures(drive).map(|(composite, _)| composite)
}

/// The same, with the sensors beside the composite under their numbers -
/// one query, which answers for all of them at once.
#[cfg(windows)]
pub fn temperatures(drive: &Drive) -> Option<(f64, Vec<(u8, f64)>)> {
    let device = device::Device::open(drive.number).ok()?;
    let mut values = device.temperatures()?.values.into_iter();
    let (_, composite) = values.next()?;
    Some((composite, numbered(values)))
}

/// How long `DISK_PERFORMANCE` is on x64, and so the answer asked for.
pub(crate) const COUNTERS_LENGTH: usize = 88;

/// What a drive has done since it appeared, as Windows counts it
/// (`IOCTL_DISK_PERFORMANCE`, ADR-0216).
///
/// Counters, not readings: a share or a rate is the difference of two of
/// them, which the service takes. All four are Microsoft's
/// `DISK_PERFORMANCE`, read at the offsets `device.rs` ties to the `windows`
/// crate's definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Counters {
    /// Bytes read (`BytesRead`).
    pub read: i64,
    /// Bytes written (`BytesWritten`).
    pub written: i64,
    /// Time the drive was idle, in 100 nanosecond units (`IdleTime`).
    pub idle: i64,
    /// When the answer was given, in 100 nanosecond units of the system
    /// time (`QueryTime`) - the clock the two before are measured against.
    pub at: i64,
}

impl Counters {
    /// The counters in an answer of `IOCTL_DISK_PERFORMANCE`; nothing where
    /// the answer is shorter than the structure.
    #[must_use]
    pub fn of(answer: &[u8]) -> Option<Self> {
        let word = |at: usize| -> Option<i64> {
            let bytes: [u8; 8] = answer.get(at..at + 8)?.try_into().ok()?;
            Some(i64::from_le_bytes(bytes))
        };
        if answer.len() < COUNTERS_LENGTH {
            return None;
        }
        Some(Self {
            read: word(0)?,
            written: word(8)?,
            idle: word(32)?,
            at: word(56)?,
        })
    }
}

/// The drive's counters, asked on a handle opened for queries alone - the
/// kind that cannot spin a sleeping disk up (ADR-0216, ADR-0166). Nothing
/// where the drive cannot be opened or the question is not answered.
///
/// Whether a hard disk may be asked at all is the caller's to decide, by
/// [`awake`], as for every other reading.
#[cfg(windows)]
#[must_use]
pub fn counters(drive: &Drive) -> Option<Counters> {
    let device = device::Device::open_for_queries(drive.number).ok()?;
    Counters::of(&device.performance()?)
}

/// Drives are a Windows matter (ADR-0002).
#[cfg(not(windows))]
#[must_use]
pub fn counters(drive: &Drive) -> Option<Counters> {
    let _ = drive;
    None
}

/// Drives are a Windows matter (ADR-0002).
#[cfg(not(windows))]
pub fn list() -> Vec<Drive> {
    Vec::new()
}

/// Drives are a Windows matter (ADR-0002).
///
/// # Errors
///
/// Never here.
#[cfg(not(windows))]
pub fn present() -> Result<Vec<String>, crate::HwError> {
    Ok(Vec::new())
}

/// Drives are a Windows matter (ADR-0002).
#[cfg(not(windows))]
pub fn list_sparing(known: &[Drive]) -> Vec<Listed> {
    let _ = known;
    Vec::new()
}

/// Drives are a Windows matter (ADR-0002).
#[cfg(not(windows))]
pub fn health(drive: &Drive) -> Result<Health, Unreadable> {
    let _ = drive;
    Err(Unreadable::Silent)
}

/// Drives are a Windows matter (ADR-0002).
#[cfg(not(windows))]
pub fn temperature(drive: &Drive) -> Option<f64> {
    let _ = drive;
    None
}

/// Drives are a Windows matter (ADR-0002).
#[cfg(not(windows))]
pub fn temperatures(drive: &Drive) -> Option<(f64, Vec<(u8, f64)>)> {
    let _ = drive;
    None
}

/// Drives are a Windows matter (ADR-0002).
#[cfg(not(windows))]
#[must_use]
pub fn medium_now(drive: &Drive) -> Option<bool> {
    let _ = drive;
    None
}

/// Drives are a Windows matter (ADR-0002).
#[cfg(not(windows))]
#[must_use]
pub fn awake(drive: &Drive) -> Awake {
    let _ = drive;
    Awake::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sensors keep the numbers the drive gives them, and an index that
    /// is no sensor's is left out.
    #[test]
    fn the_sensors_beside_the_composite_keep_their_numbers() {
        let numbered = numbered([(1, 39.0), (3, 55.0), (9, 70.0), (300, 20.0)].into_iter());
        assert_eq!(numbered, vec![(1, 39.0), (3, 55.0)]);
    }

    /// ADR-0166 in a look after a drive came or went: a known hard disk that
    /// is still at its number is spared unless Windows says it runs - also
    /// where Windows cannot say. A drive that does not spin, or another drive
    /// at that number, is looked at.
    #[test]
    fn a_sleeping_hard_disk_is_spared_the_look_and_nothing_else_is() {
        assert!(spared(true, Some(false), true), "asleep");
        assert!(spared(true, None, true), "Windows cannot say");
        assert!(!spared(true, Some(true), true), "it runs");
        assert!(!spared(false, Some(false), true), "no hard disk");
        assert!(!spared(true, Some(false), false), "another drive now");
    }

    /// An answer of `IOCTL_DISK_PERFORMANCE`, laid out as `DISK_PERFORMANCE`
    /// with the values the notebook's NVMe drive answered on 2026-10-27
    /// (`docs/03-hardware/storage-memory-network.md`, section "Rights").
    fn the_notebooks_answer() -> Vec<u8> {
        let mut answer = vec![0_u8; COUNTERS_LENGTH];
        let mut put = |at: usize, bytes: &[u8]| answer[at..at + bytes.len()].copy_from_slice(bytes);
        put(0, &423_742_563_328_i64.to_le_bytes()); // BytesRead
        put(8, &50_770_281_984_i64.to_le_bytes()); // BytesWritten
        put(16, &26_742_681_960_i64.to_le_bytes()); // ReadTime
        put(24, &5_014_376_835_i64.to_le_bytes()); // WriteTime
        put(32, &169_588_380_787_i64.to_le_bytes()); // IdleTime
        put(40, &5_574_652_u32.to_le_bytes()); // ReadCount
        put(44, &575_867_u32.to_le_bytes()); // WriteCount
        put(56, &134_375_713_234_042_455_i64.to_le_bytes()); // QueryTime
        for (index, unit) in "Partmgr".encode_utf16().enumerate() {
            put(68 + index * 2, &unit.to_le_bytes()); // StorageManagerName
        }
        answer
    }

    /// The four counters ADR-0216 needs are read where Microsoft puts them,
    /// and the counts and times between them are not taken for them.
    #[test]
    fn the_counters_are_read_where_disk_performance_keeps_them() {
        let counters = Counters::of(&the_notebooks_answer()).expect("a full answer");
        assert_eq!(
            counters,
            Counters {
                read: 423_742_563_328,
                written: 50_770_281_984,
                idle: 169_588_380_787,
                at: 134_375_713_234_042_455,
            }
        );
    }

    /// An answer shorter than the structure - a driver that wrote less - is
    /// no answer, rather than counters read past its end.
    #[test]
    fn a_short_answer_has_no_counters() {
        let answer = the_notebooks_answer();
        assert_eq!(Counters::of(&answer[..COUNTERS_LENGTH - 1]), None);
        assert_eq!(Counters::of(&[]), None);
    }

    /// A card reader with no card says so with one of two codes; a drive
    /// that answers has its medium, and any other refusal - a driver that
    /// does not know the question, a handle without the rights - says
    /// nothing either way.
    #[test]
    fn only_the_codes_that_say_no_medium_mean_no_medium() {
        assert_eq!(medium(Ok(())), Some(true), "it answered");
        assert_eq!(medium(Err(21)), Some(false), "ERROR_NOT_READY");
        assert_eq!(medium(Err(1112)), Some(false), "ERROR_NO_MEDIA_IN_DRIVE");
        assert_eq!(medium(Err(1)), None, "ERROR_INVALID_FUNCTION");
        assert_eq!(medium(Err(5)), None, "ERROR_ACCESS_DENIED");
        assert_eq!(medium(Err(u32::MAX)), None, "no Win32 error at all");
    }

    /// ADR-0149: the letters are put on a drive's partitions again as they
    /// stand - a fuller one, a new one, one that was taken away - and a
    /// letter of another drive at the same offset is not this drive's.
    #[test]
    fn remounting_puts_the_letters_of_now_on_the_partitions() {
        let partition = |number: u32, offset: u64, bytes: u64| Partition {
            number,
            offset,
            bytes,
            ..Partition::default()
        };
        let on = |letter: char, drive: u32, offset: u64, free: u64, total: u64| Mounted {
            letter,
            drive,
            offset,
            free: Some(free),
            total: Some(total),
        };
        let mut drive = Drive {
            number: 1,
            model: String::new(),
            serial: String::new(),
            bus: Bus::Nvme,
            bytes: Some(1_000),
            firmware: String::new(),
            removable: false,
            partitions: vec![
                partition(1, 10, 100),
                partition(2, 110, 400),
                partition(3, 510, 490),
            ],
            style: None,
            spins: Some(false),
            medium: None,
        };

        drive.remount(&[on('C', 1, 110, 300, 390), on('D', 1, 510, 480, 485)]);
        let letters: Vec<_> = drive.partitions.iter().map(|part| part.letter).collect();
        assert_eq!(letters, [None, Some('C'), Some('D')]);
        assert_eq!(drive.partitions[1].free, Some(300));
        assert_eq!(drive.partitions[1].usable, Some(390));

        // A minute later: C: is fuller, D: is gone, and the letter E: sits
        // at the same offset on another drive.
        drive.remount(&[on('C', 1, 110, 120, 390), on('E', 0, 510, 9, 9)]);
        assert_eq!(drive.partitions[1].free, Some(120));
        assert_eq!(drive.partitions[2].letter, None, "taken away");
        assert_eq!(drive.partitions[2].free, None);
        assert_eq!(drive.partitions[2].usable, None);
        assert_eq!(drive.partitions[2].bytes, 490, "the table is as it was");
    }

    #[test]
    fn a_drive_is_recognised_by_a_digest_rather_than_by_its_serial_number() {
        let drive = Drive {
            number: 0,
            model: "WD PC SN560".to_owned(),
            serial: "5A3C_9E17_D402_0001".to_owned(),
            bus: Bus::Nvme,
            bytes: None,
            firmware: String::new(),
            removable: false,
            partitions: Vec::new(),
            style: None,
            spins: Some(false),
            medium: None,
        };

        let fingerprint = drive.fingerprint().expect("a drive with a serial number");
        assert_eq!(fingerprint.len(), crate::fingerprint::FINGERPRINT);
        assert!(
            fingerprint.chars().all(|c| c.is_ascii_hexdigit()),
            "{fingerprint}"
        );
        assert!(
            !fingerprint.contains("5A3C") && !fingerprint.contains("5a3c"),
            "the serial number is not in it: {fingerprint}"
        );

        let same = Drive {
            serial: "5A3C_9E17_D402_0001".to_owned(),
            ..drive.clone()
        };
        assert_eq!(same.fingerprint(), drive.fingerprint(), "and it is stable");

        let other = Drive {
            serial: "5A3C_9E17_D402_0002".to_owned(),
            ..drive.clone()
        };
        assert_ne!(other.fingerprint(), drive.fingerprint());

        let nameless = Drive {
            serial: String::new(),
            ..drive
        };
        assert_eq!(nameless.fingerprint(), None);
    }

    #[test]
    #[cfg(windows)]
    fn the_machine_names_its_drives() {
        // Reads the running machine: no driver, nothing written, and it
        // works without rights - the descriptor answers on a handle opened
        // for nothing at all.
        let drives = list();

        assert!(!drives.is_empty(), "a machine runs from something");
        for drive in &drives {
            assert!(!drive.model.is_empty(), "{drive:?}");
            assert!(drive.bytes.is_none_or(|bytes| bytes > 0), "{drive:?}");
        }
    }

    #[test]
    #[cfg(windows)]
    fn a_drive_that_does_not_spin_counts_without_rights() {
        // Reads the running machine on a handle opened for queries alone: no
        // driver, nothing written, no rights needed (measured on 2026-10-27).
        // A machine running from a hard disk alone says nothing here - it is
        // not woken for a test.
        let Some(drive) = list().into_iter().find(|drive| drive.spins == Some(false)) else {
            return;
        };
        let first = counters(&drive).expect("the partition manager answers");
        let second = counters(&drive).expect("and answers again");
        assert!(second.at >= first.at, "{first:?} {second:?}");
        assert!(second.read >= first.read && second.written >= first.written);
        assert!(second.idle >= first.idle);
    }

    #[test]
    #[cfg(windows)]
    fn what_a_drive_says_about_itself_is_plausible_or_absent() {
        // The health needs the rights the service has. Without them this
        // says so and stops - it does not fail the run.
        let Some(drive) = list().into_iter().find(|drive| drive.bus == Bus::Nvme) else {
            return;
        };
        let Ok(health) = health(&drive) else {
            return;
        };

        if let Some(temperature) = health.temperature {
            assert!((0.0..=120.0).contains(&temperature), "{temperature}");
        }
        if let Some(life) = health.life_left {
            assert!((0.0..=100.0).contains(&life), "{life}");
        }
        // The health page needs the rights the service has; the
        // temperature does not. Whichever answered, something is there.
        assert!(
            health.temperature.is_some() || !health.attributes.is_empty(),
            "{health:?}"
        );
    }
}
