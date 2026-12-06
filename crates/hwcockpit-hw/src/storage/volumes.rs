// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which drive letter sits on which partition, and how full it is (ADR-0042).
//!
//! The one thing that makes a drive card readable. `PhysicalDrive0` with a
//! serial number is an identifier; "the 2 TB SSD that carries C:" is a drive,
//! and a person reading a temperature wants the second.
//!
//! # How a letter finds its partition
//!
//! Windows answers this backwards: a volume knows which disk and which offset
//! it lives at, a disk does not know its volumes. So every letter is asked
//! where it is - `IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS` gives a disk number
//! and a starting offset - and the answer is matched against the partition
//! table read from the disk.
//!
//! # What this is not
//!
//! **An assurance.** A volume can span several disks, live in a folder
//! instead of a letter, or have no letter at all. Matching by offset is what
//! Windows itself offers and it is right for the ordinary case; a drive whose
//! partition shows no letter may still be perfectly in use.
//!
//! Free space is read once beside it, not sampled: ADR-0042 keeps it off the
//! sensor side entirely, so nothing can put a curve on a filling disk.

use std::mem::offset_of;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDiskFreeSpaceExW,
    GetLogicalDriveStringsW, IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{DISK_EXTENT, VOLUME_DISK_EXTENTS};
use windows::core::PCWSTR;

/// Room for the letters: four wide characters each, and a closing nought.
const LETTERS: usize = 26 * 4 + 1;

/// Extents one volume may report before this stops caring. A spanned volume
/// is named by its first extent either way.
const MOST_EXTENTS: usize = 8;

/// Where one drive letter lives and how much of it is left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Volume {
    /// The letter, upper case.
    pub(super) letter: char,
    /// Which physical drive it begins on.
    pub(super) drive: u32,
    /// Where on that drive, which is what pairs it with a partition.
    pub(super) offset: u64,
    /// Free bytes, where the file system answered.
    pub(super) free: Option<u64>,
    /// Total bytes of the volume as the file system counts them, which is a
    /// little less than the partition: the file system keeps its own.
    pub(super) total: Option<u64>,
}

/// Every drive letter this machine has, with where it sits.
///
/// Letters that answer nothing are left out rather than guessed at: a network
/// share, an empty card reader and a drive that was just unplugged all fail
/// the same way, and none of them belongs on a drive's card.
///
/// A letter on one of the drives in `sparing` is not asked how full it is
/// (`super::mounted`).
pub(super) fn all(sparing: &[u32]) -> Vec<Volume> {
    letters()
        .into_iter()
        .filter_map(|letter| one(letter, sparing))
        .collect()
}

/// The letters Windows currently has, as upper case characters.
fn letters() -> Vec<char> {
    let mut buffer = [0u16; LETTERS];
    // SAFETY: the buffer is `LETTERS` wide characters long and outlives the
    // call, which writes a run of NUL-terminated strings into it.
    let written = unsafe { GetLogicalDriveStringsW(Some(&mut buffer)) } as usize;
    if written == 0 || written > buffer.len() {
        return Vec::new();
    }

    buffer
        .get(..written)
        .unwrap_or_default()
        .split(|&unit| unit == 0)
        .filter_map(|word| {
            let first = *word.first()?;
            char::from_u32(u32::from(first))
                .map(|letter| letter.to_ascii_uppercase())
                .filter(char::is_ascii_alphabetic)
        })
        .collect()
}

/// Where one letter lives, and how full it is.
fn one(letter: char, sparing: &[u32]) -> Option<Volume> {
    let (drive, offset) = extent(letter)?;
    let (free, total) = if sparing.contains(&drive) {
        (None, None)
    } else {
        space(letter)
    };
    Some(Volume {
        letter,
        drive,
        offset,
        free,
        total,
    })
}

/// Asks a volume which disk it begins on and where.
fn extent(letter: char) -> Option<(u32, u64)> {
    // `\\.\C:` - the volume itself, without its backslash, which is how a
    // device is named rather than a directory.
    let path: Vec<u16> = format!("\\\\.\\{letter}:\0").encode_utf16().collect();

    // SAFETY: `path` is a NUL-terminated wide string that outlives the call.
    // No access at all is asked for: this control code needs none, and a
    // handle for reading would fail on a volume somebody else has open.
    let handle = unsafe {
        CreateFileW(
            PCWSTR(path.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    }
    .ok()?;
    let volume = Opened(handle);

    let header = size_of::<VOLUME_DISK_EXTENTS>() - size_of::<DISK_EXTENT>();
    let mut buffer = vec![0u8; header + MOST_EXTENTS * size_of::<DISK_EXTENT>()];
    let mut returned = 0_u32;
    // SAFETY: the buffer is as long as `len` says and stays borrowed for the
    // call, which only writes into it.
    let sent = unsafe {
        DeviceIoControl(
            volume.0,
            IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS,
            None,
            0,
            Some(buffer.as_mut_ptr().cast()),
            u32::try_from(buffer.len()).ok()?,
            Some(&raw mut returned),
            None,
        )
    };
    sent.ok()?;

    let at = header + offset_of!(DISK_EXTENT, DiskNumber);
    let starting = header + offset_of!(DISK_EXTENT, StartingOffset);
    if (returned as usize) < header + size_of::<DISK_EXTENT>() {
        return None;
    }
    Some((u32_at(&buffer, at)?, u64_at(&buffer, starting)?))
}

/// What the file system says is left, and how big it calls itself.
fn space(letter: char) -> (Option<u64>, Option<u64>) {
    // `C:\` - the root of the volume, which is what this one wants.
    let path: Vec<u16> = format!("{letter}:\\\0").encode_utf16().collect();
    let mut free = 0_u64;
    let mut total = 0_u64;

    // SAFETY: `path` is a NUL-terminated wide string that outlives the call,
    // and both numbers are plain out parameters.
    let answered = unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR(path.as_ptr()),
            None,
            Some(&raw mut total),
            Some(&raw mut free),
        )
    };
    if answered.is_ok() {
        (Some(free), Some(total))
    } else {
        // An empty card reader answers this way, and so does a drive that is
        // there but not ready. Missing rather than nought (ADR-0026).
        (None, None)
    }
}

/// A handle that closes itself.
struct Opened(HANDLE);

impl Drop for Opened {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateFileW and is closed once, here.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    bytes
        .get(at..at + 4)
        .and_then(|word| word.try_into().ok())
        .map(u32::from_le_bytes)
}

fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    bytes
        .get(at..at + 8)
        .and_then(|word| word.try_into().ok())
        .map(u64::from_le_bytes)
}
