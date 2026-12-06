// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from DiskInfoToolkit, the storage layer
// LibreHardwareMonitor uses today, and therefore stays under the Mozilla
// Public License 2.0 (ADR-0003, ADR-0033).
// Copyright (c) 2026 Florian K.
// Copyright (C) LibreHardwareMonitor and Contributors.
// Partial Copyright (C) Michael Möller <mmoeller@openhardwaremonitor.org> and Contributors.
//
// Source:  DiskInfoToolkit, commit a6ea726b6118d4469d1228e19b5db0f3437864dc
//          DiskInfoToolkit/Probes/NvmeProbe.cs
//            - TryPopulateStandardNvmeData(), lines 51-133: the handle for a
//              protocol query, and the order in which the two property
//              identifiers are tried
//            - ExecuteNvmeStorageQuery(), lines 235-285: query and answer in
//              one buffer, and where the payload begins
//          DiskInfoToolkit, commit 87ffc498301c92ef61d2b8c3066928bf4cf51409
//          DiskInfoToolkit/Utilities/StoragePowerStateHelper.cs
//            - TryGetDevicePowerState(): a handle opened for queries only,
//              and GetDevicePowerState on it (ADR-0166)
//          DiskInfoToolkit/Monitoring/StorageMediaPresenceMonitor.cs
//            - GetMediaPresentState(), lines 164-246: whether a medium is in
//              the drive, asked with IOCTL_STORAGE_CHECK_VERIFY2 first
//              (lines 200-205)
//          DiskInfoToolkit/Partitions/StoragePartitionReader.cs
//            - TryReadPartitions(), lines 157-216: each entry's style, and
//              the type of an MBR entry or a GPT entry by the style
//            - ConvertPartitionStyle(), lines 284-295: MBR, GPT, and anything
//              else as a disk without a table
//            - the two GUIDs and the MBR type of a dynamic disk, lines 28-32
//          LibreHardwareMonitor 0.9.6 (Directory.Build.props, <Version>)
//          LibreHardwareMonitorLib/Hardware/Storage/StorageDevice.cs
//            - UpdatePerformanceSensors(), lines 397-448: the drive's
//              counters through IOCTL_DISK_PERFORMANCE (ADR-0216)
// The interface itself is Microsoft's (`winioctl.h`), called through the
// `windows` crate; the layout of the structures is from their pages on
// Microsoft Learn.
//
//! The way into a drive: a handle and `DeviceIoControl` (ADR-0033).
//!
//! Every value HardwareCockpit reads from a drive comes through this file, and
//! nothing here writes: no threshold is set, no feature changed, no firmware
//! touched. A drive is the one part of a machine where a wrong write costs
//! more than a fan.
//!
//! # Rights
//!
//! A protocol query wants a handle opened for reading and writing, which
//! means the service and nothing else. The device descriptor answers on a
//! handle opened for nothing at all, so HardwareCockpit can still name the drives
//! when it runs without rights - the drive is then listed, its health is
//! not.
//!
//! # Buffers
//!
//! The storage stack writes structures into the buffer it is given and
//! reads its own back out of it. The structures are read here field by
//! field at the offsets Microsoft documents, rather than as Rust structs:
//! the same buffer holds a query on the way in and a descriptor on the way
//! out, and the sizes that matter are checked against the `windows` crate's
//! definitions where this file is compiled.

use std::mem::offset_of;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WIN32_ERROR};
use windows::Win32::Storage::FileSystem::{
    BusTypeAta, BusTypeAtapi, BusTypeNvme, BusTypeSata, BusTypeUsb, CreateFileW,
    FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, OPEN_EXISTING, PARTITION_BASIC_DATA_GUID, PARTITION_LDM_DATA_GUID,
    PARTITION_LDM_METADATA_GUID, PARTITION_MSFT_RECOVERY_GUID, PARTITION_MSFT_RESERVED_GUID,
    PARTITION_SYSTEM_GUID, STORAGE_BUS_TYPE,
};

use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    DEVICE_SEEK_PENALTY_DESCRIPTOR, DISK_PERFORMANCE, DRIVE_LAYOUT_INFORMATION_EX,
    IOCTL_DISK_GET_DRIVE_LAYOUT_EX, IOCTL_DISK_GET_LENGTH_INFO, IOCTL_DISK_PERFORMANCE,
    IOCTL_STORAGE_CHECK_VERIFY2, IOCTL_STORAGE_QUERY_PROPERTY, PARTITION_EXTENDED,
    PARTITION_FAT_12, PARTITION_FAT_16, PARTITION_FAT32, PARTITION_FAT32_XINT13, PARTITION_HUGE,
    PARTITION_IFS, PARTITION_INFORMATION_EX, PARTITION_INFORMATION_GPT, PARTITION_INFORMATION_MBR,
    PARTITION_LDM, PARTITION_MSFT_RECOVERY, PARTITION_STYLE, PARTITION_STYLE_GPT,
    PARTITION_STYLE_MBR, PARTITION_XINT13, PARTITION_XINT13_EXTENDED, SENDCMDINPARAMS,
    SENDCMDOUTPARAMS, SMART_CMD, SMART_CYL_HI, SMART_CYL_LOW, SMART_RCV_DRIVE_DATA,
    STORAGE_DEVICE_DESCRIPTOR, STORAGE_PROTOCOL_SPECIFIC_DATA, STORAGE_TEMPERATURE_DATA_DESCRIPTOR,
    STORAGE_TEMPERATURE_INFO, STORAGE_TEMPERATURE_VALUE_NOT_REPORTED,
};
use windows::Win32::System::Power::GetDevicePowerState;
use windows::core::{BOOL, GUID, PCWSTR};

use super::{Bus, Kind, Style};
use crate::HwError;

/// `STORAGE_PROPERTY_ID::StorageDeviceProperty` - what the drive is.
const DEVICE_PROPERTY: i32 = 0;

/// `STORAGE_PROPERTY_ID::StorageAdapterProtocolSpecificProperty`.
const ADAPTER_PROTOCOL: i32 = 49;

/// `STORAGE_PROPERTY_ID::StorageDeviceProtocolSpecificProperty`.
const DEVICE_PROTOCOL: i32 = 50;

/// `STORAGE_PROPERTY_ID::StorageDeviceTemperatureProperty`.
const TEMPERATURE_PROPERTY: i32 = 52;

/// `STORAGE_PROPERTY_ID::StorageDeviceSeekPenaltyProperty` - whether the
/// drive spins (ADR-0166).
const SEEK_PENALTY_PROPERTY: i32 = 7;

/// `STORAGE_PROTOCOL_TYPE::ProtocolTypeNvme`.
const PROTOCOL_NVME: u32 = 3;

/// `STORAGE_PROTOCOL_NVME_DATA_TYPE::NVMeDataTypeLogPage`.
const NVME_LOG_PAGE: u32 = 2;

/// Where the additional parameters of `STORAGE_PROPERTY_QUERY` begin: after
/// the property identifier and the query type, four bytes each.
const QUERY_HEADER: usize = 8;

/// How long `STORAGE_PROTOCOL_SPECIFIC_DATA` is, and therefore the offset a
/// payload gets in the query.
const PROTOCOL_DATA: usize = size_of::<STORAGE_PROTOCOL_SPECIFIC_DATA>();

/// What a log page request has to ask for at the least, says Microsoft.
const LOG_PAGE_LEAST: usize = 512;

/// Room for the longest answer read here, a full NVMe log page.
const PAYLOAD: usize = 4096;

/// The same two lengths as the query carries them.
#[expect(
    clippy::cast_possible_truncation,
    reason = "both are constants of a few thousand at most, fixed by the assertions below"
)]
const PROTOCOL_DATA_LENGTH: u32 = PROTOCOL_DATA as u32;
/// How much payload the query asks for.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a constant of four thousand ninety-six"
)]
const PAYLOAD_LENGTH: u32 = PAYLOAD as u32;

// The offsets below are read out of the buffer by hand. These assertions tie
// them to the definitions in the `windows` crate: if a structure ever grows,
// the crate stops compiling rather than reading the wrong bytes.
const _: () = assert!(PROTOCOL_DATA == 40);
const _: () = assert!(size_of::<STORAGE_DEVICE_DESCRIPTOR>() == 40);
const _: () = assert!(size_of::<STORAGE_TEMPERATURE_DATA_DESCRIPTOR>() == 40);
const _: () = assert!(size_of::<STORAGE_TEMPERATURE_INFO>() == 16);
const _: () = assert!(size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>() == 12);
const _: () = assert!(offset_of!(DEVICE_SEEK_PENALTY_DESCRIPTOR, IncursSeekPenalty) == 8);
// And the value a drive fills in where it has nothing to say, which is
// i16::MIN seen as a signed temperature.
const _: () = assert!(STORAGE_TEMPERATURE_VALUE_NOT_REPORTED == 0x8000);
// `DISK_PERFORMANCE`, read by `super::Counters::of` at these offsets; the 88
// bytes are what the notebook's drives answered on 2026-10-27.
const _: () = assert!(size_of::<DISK_PERFORMANCE>() == super::COUNTERS_LENGTH);
const _: () = assert!(offset_of!(DISK_PERFORMANCE, BytesRead) == 0);
const _: () = assert!(offset_of!(DISK_PERFORMANCE, BytesWritten) == 8);
const _: () = assert!(offset_of!(DISK_PERFORMANCE, IdleTime) == 32);
const _: () = assert!(offset_of!(DISK_PERFORMANCE, QueryTime) == 56);

/// The cylinder low byte that marks a SMART command, `0x4F`.
///
/// One byte wide because that is what the register is; the crate keeps these
/// as words. Each assertion is what makes writing the value out safe - it is
/// Microsoft's or it does not compile.
const CYL_LOW: u8 = 0x4F;
const _: () = assert!(SMART_CYL_LOW == CYL_LOW as u32);

/// The cylinder high byte, `0xC2`. Together with [`CYL_LOW`] this is what
/// tells a drive the command is SMART and not a read of sector `0xC24F`.
const CYL_HIGH: u8 = 0xC2;
const _: () = assert!(SMART_CYL_HI == CYL_HIGH as u32);

/// The SMART command itself, `0xB0`.
const SMART_COMMAND: u8 = 0xB0;
const _: () = assert!(SMART_CMD == SMART_COMMAND as u32);

/// An open drive.
pub(super) struct Device {
    /// The handle, closed when this goes out of scope.
    handle: HANDLE,
    /// Whether it was opened for reading and writing, which is what the
    /// protocol queries want.
    protocol_capable: bool,
}

impl Device {
    /// Opens `\\.\PhysicalDriveN`.
    ///
    /// Tried for reading and writing first, because that is what a protocol
    /// query needs; a handle for nothing at all is the fallback, and it is
    /// what a HardwareCockpit without rights gets.
    pub(super) fn open(number: u32) -> Result<Self, HwError> {
        let path: Vec<u16> = format!("\\\\.\\PhysicalDrive{number}\0")
            .encode_utf16()
            .collect();

        let full = FILE_GENERIC_READ.0 | FILE_GENERIC_WRITE.0;
        for (access, protocol_capable) in [(full, true), (0, false)] {
            // SAFETY: `path` is a NUL-terminated wide string that outlives
            // the call, and no security attributes or template file are
            // passed.
            let opened = unsafe {
                CreateFileW(
                    PCWSTR(path.as_ptr()),
                    access,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    None,
                    OPEN_EXISTING,
                    FILE_ATTRIBUTE_NORMAL,
                    None,
                )
            };
            match opened {
                Ok(handle) => {
                    return Ok(Self {
                        handle,
                        protocol_capable,
                    });
                }
                Err(error) if access == 0 => {
                    return Err(HwError::Access(format!("PhysicalDrive{number}: {error}")));
                }
                Err(_) => {}
            }
        }
        // The loop returns on both arms of its second round.
        Err(HwError::Access(format!("PhysicalDrive{number}")))
    }

    /// Opens `\\.\PhysicalDriveN` for queries alone - no read, no write.
    ///
    /// What asks whether a hard disk sleeps (ADR-0166): a handle opened for
    /// reading can already spin a sleeping disk up, the template says
    /// (`StoragePowerStateHelper.cs`), and one opened for nothing cannot
    /// carry a command to the drive at all.
    pub(super) fn open_for_queries(number: u32) -> Result<Self, HwError> {
        let path: Vec<u16> = format!("\\\\.\\PhysicalDrive{number}\0")
            .encode_utf16()
            .collect();
        // SAFETY: `path` is a NUL-terminated wide string that outlives the
        // call, and no security attributes or template file are passed.
        let opened = unsafe {
            CreateFileW(
                PCWSTR(path.as_ptr()),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
        };
        opened
            .map(|handle| Self {
                handle,
                protocol_capable: false,
            })
            .map_err(|error| HwError::Access(format!("PhysicalDrive{number}: {error}")))
    }

    /// Whether the handle may carry a protocol query at all.
    pub(super) fn reads_protocol(&self) -> bool {
        self.protocol_capable
    }

    /// Whether the drive has a seek penalty - spins - as Windows says it,
    /// without a command to the drive. Nothing where Windows does not say.
    pub(super) fn spins(&self) -> Option<bool> {
        let mut buffer = Buffer::new(QUERY_HEADER + PAYLOAD);
        buffer.put_i32(0, SEEK_PENALTY_PROPERTY);
        buffer.put_u32(4, 0); // PropertyStandardQuery

        let returned = self.control(IOCTL_STORAGE_QUERY_PROPERTY, &mut buffer)?;
        if returned < size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>() {
            return None;
        }
        Some(
            buffer.byte(offset_of!(
                DEVICE_SEEK_PENALTY_DESCRIPTOR,
                IncursSeekPenalty
            )) != 0,
        )
    }

    /// Whether the drive is spun up, as Windows knows it; nothing where it
    /// cannot say. Asked on a handle from [`Self::open_for_queries`].
    pub(super) fn powered_on(&self) -> Option<bool> {
        let mut on = BOOL(0);
        // SAFETY: the handle is open for the life of `self`, and `on` is a
        // BOOL the call writes into and that outlives it.
        let answered = unsafe { GetDevicePowerState(self.handle, &raw mut on) };
        answered.as_bool().then(|| on.as_bool())
    }

    /// Whether the medium is in the drive, as the storage stack answers
    /// `IOCTL_STORAGE_CHECK_VERIFY2`: `Ok` where it is accessible, the Win32
    /// error code where it is not - `u32::MAX` for an error that is no Win32
    /// one ([`super::medium`] reads it).
    ///
    /// The variant of the question that wants no access on the handle, and
    /// the one the template asks first (`StorageMediaPresenceMonitor.cs`,
    /// lines 200-205, on a handle opened for reading attributes alone). It
    /// carries no buffer either way: the answer is whether the call
    /// succeeds, and nothing is written to the drive.
    pub(super) fn check_verify(&self) -> Result<(), u32> {
        let mut returned = 0_u32;
        // SAFETY: the handle is open for the life of `self`; the call has no
        // input or output buffer, and `returned` is a local that outlives it.
        let sent = unsafe {
            DeviceIoControl(
                self.handle,
                IOCTL_STORAGE_CHECK_VERIFY2,
                None,
                0,
                None,
                0,
                Some(&raw mut returned),
                None,
            )
        };
        sent.map_err(|error| WIN32_ERROR::from_error(&error).map_or(u32::MAX, |code| code.0))
    }

    /// The drive's counters since it appeared, as `IOCTL_DISK_PERFORMANCE`
    /// answers them: the bytes of the answer, nothing where there is none
    /// (ADR-0216).
    ///
    /// Answered by Windows' partition manager and not by the drive, on a
    /// handle opened for queries alone (measured on 2026-10-27; the template
    /// opens the drive for reading and writing for it,
    /// `StorageDevice.cs`, line 402). The call carries no question.
    pub(super) fn performance(&self) -> Option<Vec<u8>> {
        let mut answer = vec![0_u8; super::COUNTERS_LENGTH];
        let length = u32::try_from(answer.len()).ok()?;
        let mut returned = 0_u32;
        // SAFETY: the handle is open for the life of `self`; the call has no
        // input buffer, writes at most `length` bytes into `answer`, which
        // outlives it, and `returned` is a local that outlives it too.
        let sent = unsafe {
            DeviceIoControl(
                self.handle,
                IOCTL_DISK_PERFORMANCE,
                None,
                0,
                Some(answer.as_mut_ptr().cast()),
                length,
                Some(&raw mut returned),
                None,
            )
        };
        sent.ok()?;
        answer.truncate(returned as usize);
        Some(answer)
    }

    /// Sends one control code with the buffer as both question and answer.
    fn control(&self, code: u32, buffer: &mut Buffer) -> Option<usize> {
        let mut returned = 0_u32;
        let length = u32::try_from(buffer.len()).ok()?;
        // One pointer for both directions: a second borrow of the buffer
        // would make the first one stale (CV-N5).
        let bytes = buffer.as_mut_ptr().cast::<core::ffi::c_void>();
        // SAFETY: the buffer is `length` bytes long and stays borrowed for
        // the call; the storage stack reads the question from it and writes
        // its answer into the same bytes, which is how these codes are used.
        let sent = unsafe {
            DeviceIoControl(
                self.handle,
                code,
                Some(bytes.cast_const()),
                length,
                Some(bytes),
                length,
                Some(&raw mut returned),
                None,
            )
        };
        sent.ok().map(|()| returned as usize)
    }

    /// Asks a SATA drive for one SMART sector.
    ///
    /// The documented way in, and Microsoft's own: `SMART_RCV_DRIVE_DATA`
    /// with a [`SENDCMDINPARAMS`] whose registers spell out a SMART command.
    /// The two cylinder bytes are what tell a drive this is SMART and not a
    /// read of sector `0xC24F` - get them wrong and a drive reads data where
    /// it should report about itself.
    ///
    /// `None` where the drive will not answer: a bus that is not ATA, a
    /// handle without the rights, a firmware without SMART. None of those is
    /// an error - most machines have no such drive at all.
    pub(super) fn ata_smart(&self, feature: u8, answer: usize) -> Option<Vec<u8>> {
        // The offsets below are written out by hand, so the two structures must
        // have the packed layout they assume: a length and the eight IDEREGS
        // bytes from offset four, then the drive number, three reserved bytes,
        // four reserved words and one byte of buffer - 33; a length, the twelve
        // bytes of DRIVERSTATUS and one byte of buffer -
        // 17. A `windows` crate that changed either would be found here, at
        // build time. LibreHardwareMonitor in the version this follows reads
        // SMART through a library rather than this IOCTL.
        const _: () = assert!(size_of::<SENDCMDINPARAMS>() == 33);
        const _: () = assert!(size_of::<SENDCMDOUTPARAMS>() == 17);

        // The structure carries one byte of buffer in its declaration and the
        // rest beyond it, which is how this interface has always worked.
        let header = size_of::<SENDCMDINPARAMS>() - 1;
        let mut buffer = Buffer::new(header + answer);

        buffer.put_u32(0, u32::try_from(answer).ok()?);
        // IDEREGS, in its own order: feature, sector count, sector number,
        // cylinder low, cylinder high, drive/head, command.
        buffer.put_u8(4, feature);
        buffer.put_u8(5, 1);
        buffer.put_u8(6, 1);
        buffer.put_u8(7, CYL_LOW);
        buffer.put_u8(8, CYL_HIGH);
        buffer.put_u8(9, 0);
        buffer.put_u8(10, SMART_COMMAND);

        let returned = self.control(SMART_RCV_DRIVE_DATA, &mut buffer)?;

        // SENDCMDOUTPARAMS: a length, an eight byte status, then the sector.
        let at = size_of::<SENDCMDOUTPARAMS>() - 1;
        if returned < at + answer {
            return None;
        }
        Some(buffer.slice(at, answer))
    }

    /// The partitions this drive is divided into (ADR-0042).
    ///
    /// Read once, when the drive is enumerated: a partition table is not a
    /// measurement and belongs in no history. `None` where the handle has no
    /// read access, which is what a HardwareCockpit without rights gets - the card
    /// then shows what it has rather than failing (ADR-0026).
    ///
    /// The offsets of the fields come from the `windows` crate's own types
    /// through `offset_of!`, not from a layout written out here: a union of
    /// MBR and GPT fields sits between the header and the entries, and its
    /// size is exactly the kind of thing that is wrong the first time and
    /// silently plausible afterwards.
    pub(super) fn partitions(&self) -> Option<Layout> {
        let mut buffer = Buffer::new(LAYOUT_HEADER + MOST_PARTITIONS * LAYOUT_ENTRY);
        let returned = self.control(IOCTL_DISK_GET_DRIVE_LAYOUT_EX, &mut buffer)?;
        layout_of(&buffer, returned)
    }

    /// What the drive says it is: model, serial number and bus.
    pub(super) fn describe(&self) -> Option<Description> {
        let mut buffer = Buffer::new(QUERY_HEADER + PAYLOAD);
        buffer.put_i32(0, DEVICE_PROPERTY);
        buffer.put_u32(4, 0); // PropertyStandardQuery

        let returned = self.control(IOCTL_STORAGE_QUERY_PROPERTY, &mut buffer)?;
        if returned < size_of::<STORAGE_DEVICE_DESCRIPTOR>() {
            return None;
        }

        // STORAGE_DEVICE_DESCRIPTOR, field by field - its texts from what the
        // driver wrote, not from the whole buffer.
        let removable = buffer.byte(10) != 0;
        let vendor = buffer.text_at(buffer.u32_at(12), returned);
        let product = buffer.text_at(buffer.u32_at(16), returned);
        let firmware = buffer.text_at(buffer.u32_at(20), returned);
        let serial = buffer.text_at(buffer.u32_at(24), returned);
        let bus = bus_of(STORAGE_BUS_TYPE(buffer.i32_at(28)));

        let model = match (vendor.as_str(), product.as_str()) {
            ("", product) => product.to_owned(),
            (vendor, "") => vendor.to_owned(),
            (vendor, product) => format!("{vendor} {product}"),
        };

        Some(Description {
            model,
            firmware,
            serial,
            bus,
            removable,
        })
    }

    /// How large the drive is, in bytes.
    pub(super) fn length(&self) -> Option<u64> {
        let mut buffer = Buffer::new(8);
        let returned = self.control(IOCTL_DISK_GET_LENGTH_INFO, &mut buffer)?;
        (returned >= 8).then(|| buffer.u64_at(0))
    }

    /// What the storage stack says about the drive's temperature.
    ///
    /// Answered by drives whose driver supports it - which is most NVMe and
    /// few SATA. A drive that stays silent is not a drive without a
    /// temperature; for those the health page is the way (ADR-0033).
    pub(super) fn temperatures(&self) -> Option<Temperatures> {
        let mut buffer = Buffer::new(QUERY_HEADER + PAYLOAD);
        buffer.put_i32(0, TEMPERATURE_PROPERTY);
        buffer.put_u32(4, 0); // PropertyStandardQuery

        let returned = self.control(IOCTL_STORAGE_QUERY_PROPERTY, &mut buffer)?;
        if returned < size_of::<STORAGE_TEMPERATURE_DATA_DESCRIPTOR>() {
            return None;
        }

        // STORAGE_TEMPERATURE_DATA_DESCRIPTOR: the two thresholds of the
        // whole drive, then one STORAGE_TEMPERATURE_INFO per sensor.
        let critical = degrees(buffer.i16_at(8));
        let warning = degrees(buffer.i16_at(10));
        let count = usize::from(buffer.u16_at(12));

        let mut values = Vec::with_capacity(count);
        for index in 0..count {
            let at = 24 + index * size_of::<STORAGE_TEMPERATURE_INFO>();
            if at + size_of::<STORAGE_TEMPERATURE_INFO>() > returned {
                break;
            }
            // STORAGE_TEMPERATURE_INFO begins with its `Index`: "starts from
            // 0; index 0 may indicate a composite value" (Microsoft Learn).
            // Kept, so that a sensor is the drive's sensor by its number and
            // not by where it stands in the list.
            if let Some(value) = degrees(buffer.i16_at(at + 2)) {
                values.push((buffer.u16_at(at), value));
            }
        }

        Some(Temperatures {
            critical,
            warning,
            values,
        })
    }

    /// One NVMe log page.
    ///
    /// Which of the two property identifiers a driver answers is not worth
    /// guessing, so both are tried - Microsoft's own example uses the
    /// adapter one for Identify and the device one for log pages, and
    /// drivers differ.
    pub(super) fn nvme_log_page(&self, page: u32, namespace: u32) -> Option<Vec<u8>> {
        if !self.protocol_capable {
            return None;
        }
        for property in [DEVICE_PROTOCOL, ADAPTER_PROTOCOL] {
            if let Some(data) = self.protocol_data(property, NVME_LOG_PAGE, page, namespace) {
                return Some(data);
            }
        }
        None
    }

    /// The payload of one protocol query, or nothing if the drive answered
    /// with noughts alone - which is how a driver says "not applicable".
    fn protocol_data(
        &self,
        property: i32,
        data_type: u32,
        value: u32,
        sub_value: u32,
    ) -> Option<Vec<u8>> {
        let mut buffer = Buffer::new(QUERY_HEADER + PROTOCOL_DATA + PAYLOAD);
        buffer.put_i32(0, property);
        buffer.put_u32(4, 0); // PropertyStandardQuery

        // STORAGE_PROTOCOL_SPECIFIC_DATA, right behind the query header.
        buffer.put_u32(QUERY_HEADER, PROTOCOL_NVME);
        buffer.put_u32(QUERY_HEADER + 4, data_type);
        buffer.put_u32(QUERY_HEADER + 8, value);
        buffer.put_u32(QUERY_HEADER + 12, sub_value);
        buffer.put_u32(QUERY_HEADER + 16, PROTOCOL_DATA_LENGTH);
        buffer.put_u32(QUERY_HEADER + 20, PAYLOAD_LENGTH);

        let returned = self.control(IOCTL_STORAGE_QUERY_PROPERTY, &mut buffer)?;
        if returned < QUERY_HEADER + PROTOCOL_DATA {
            return None;
        }

        // The answer is a STORAGE_PROTOCOL_DATA_DESCRIPTOR, whose protocol
        // data begins at the same offset the query put it: its own offset is
        // counted from there.
        let offset = buffer.u32_at(QUERY_HEADER + 16) as usize;
        let length = buffer.u32_at(QUERY_HEADER + 20) as usize;
        if offset < PROTOCOL_DATA || length < LOG_PAGE_LEAST {
            return None;
        }
        let from = QUERY_HEADER + offset;
        // Within what the driver wrote: the rest of the buffer is the noughts
        // it was made with, and a length that reaches into them would hand on a
        // log page padded with them.
        if from + length > returned {
            return None;
        }
        let payload = buffer.bytes().get(from..from + length)?;

        payload
            .iter()
            .any(|byte| *byte != 0)
            .then(|| payload.to_vec())
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateFileW, is closed once, and is
        // not used afterwards.
        let _ = unsafe { CloseHandle(self.handle) };
    }
}

/// What the drive says it is.
pub(super) struct Description {
    /// Vendor and product as the drive names itself.
    pub(super) model: String,
    /// The firmware revision, as the drive reports it.
    ///
    /// Two fields along from the serial number in the same descriptor, and
    /// worth having for the same reason: two drives of one model differ by
    /// it, and a firmware is what a fault report is matched against.
    pub(super) firmware: String,
    /// The serial number, which is what a drive is recognised by over a rebuild
    /// (ADR-0033).
    pub(super) serial: String,
    /// How it is attached, which decides how its health is read.
    pub(super) bus: Bus,
    /// Whether the medium can be taken out.
    pub(super) removable: bool,
}

/// How a drive is divided: the style of its table and the partitions in it,
/// in the order the table keeps them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Layout {
    /// MBR, GPT, or no table at all.
    pub(super) style: Style,
    /// The partitions, without the slots the table keeps empty.
    pub(super) partitions: Vec<RawPartition>,
}

/// One partition, as the drive's own table keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct RawPartition {
    /// Its number in the table, which is what Windows names it by.
    pub(super) number: u32,
    /// Where it begins on the drive.
    pub(super) offset: u64,
    /// How long it is.
    pub(super) bytes: u64,
    /// What it is for, by the type its table gives it.
    pub(super) kind: Kind,
}

/// `DRIVE_LAYOUT_INFORMATION_EX` up to its first entry: the style, the count,
/// and the union of the MBR and the GPT fields of the whole drive.
const LAYOUT_HEADER: usize =
    size_of::<DRIVE_LAYOUT_INFORMATION_EX>() - size_of::<PARTITION_INFORMATION_EX>();

/// One `PARTITION_INFORMATION_EX`.
const LAYOUT_ENTRY: usize = size_of::<PARTITION_INFORMATION_EX>();

/// More partitions than any drive has; the call says how many there really
/// are.
const MOST_PARTITIONS: usize = 128;

/// The layout in `buffer`, of which the storage stack wrote `returned` bytes.
///
/// Every field is read at the offset the `windows` crate's own types give it
/// (`offset_of!`), the type of an entry at the offset of the union's MBR or
/// GPT half as the entry's own style says - the same reading as the template's
/// (`StoragePartitionReader.cs`, `TryReadPartitions()`, lines 186-210). What
/// the union holds besides the type is not read: the GPT entry's own GUID and
/// the MBR entry's identifier name this one partition on this one disk, as a
/// serial number names a drive, and nothing on a drive's card needs them; the
/// GPT entry's name and its attributes are not needed either.
fn layout_of(buffer: &Buffer, returned: usize) -> Option<Layout> {
    if returned < LAYOUT_HEADER {
        return None;
    }
    let style = style_of(PARTITION_STYLE(
        buffer.i32_at(offset_of!(DRIVE_LAYOUT_INFORMATION_EX, PartitionStyle)),
    ));
    let count =
        usize::try_from(buffer.u32_at(offset_of!(DRIVE_LAYOUT_INFORMATION_EX, PartitionCount)))
            .ok()?
            .min(MOST_PARTITIONS);
    let own_style = offset_of!(PARTITION_INFORMATION_EX, PartitionStyle);
    let offset = offset_of!(PARTITION_INFORMATION_EX, StartingOffset);
    let length = offset_of!(PARTITION_INFORMATION_EX, PartitionLength);
    let number = offset_of!(PARTITION_INFORMATION_EX, PartitionNumber);
    let union = offset_of!(PARTITION_INFORMATION_EX, Anonymous);
    let mbr_type = union + offset_of!(PARTITION_INFORMATION_MBR, PartitionType);
    let gpt_type = union + offset_of!(PARTITION_INFORMATION_GPT, PartitionType);

    let partitions = (0..count)
        .filter_map(|index| {
            let at = LAYOUT_HEADER + index * LAYOUT_ENTRY;
            if at + LAYOUT_ENTRY > returned {
                return None;
            }
            let bytes = buffer.u64_at(at + length);
            // A zero length entry is a slot the table keeps empty, not a
            // partition of no size.
            if bytes == 0 {
                return None;
            }
            let entry_style = PARTITION_STYLE(buffer.i32_at(at + own_style));
            let kind = if entry_style == PARTITION_STYLE_MBR {
                kind_of_mbr(buffer.byte(at + mbr_type))
            } else if entry_style == PARTITION_STYLE_GPT {
                kind_of_gpt(&buffer.guid_at(at + gpt_type))
            } else {
                Kind::Other
            };
            Some(RawPartition {
                number: buffer.u32_at(at + number),
                offset: buffer.u64_at(at + offset),
                bytes,
                kind,
            })
        })
        .collect();
    Some(Layout { style, partitions })
}

/// The style of a drive's table. Anything but MBR and GPT is a drive without
/// one, as the template takes it (`StoragePartitionReader.cs`,
/// `ConvertPartitionStyle()`, lines 284-295) - `PARTITION_STYLE_RAW`, which a
/// disk nobody has initialised reports.
///
/// Compared rather than matched, as [`bus_of`] is, for the same reason.
fn style_of(style: PARTITION_STYLE) -> Style {
    if style == PARTITION_STYLE_MBR {
        Style::Mbr
    } else if style == PARTITION_STYLE_GPT {
        Style::Gpt
    } else {
        Style::Raw
    }
}

/// What an MBR entry is for, by its type byte.
///
/// The types are Microsoft's (`winioctl.h`, through the `windows` crate):
/// the FAT types and `PARTITION_IFS` - which NTFS and exFAT are written as -
/// hold data, `PARTITION_EXTENDED` and its LBA form are the frame logical
/// partitions sit in, `PARTITION_LDM` is a dynamic disk, as the template
/// tells one (`StoragePartitionReader.cs`, line 28 and line 199), and
/// `PARTITION_MSFT_RECOVERY` is Windows' recovery partition. `0xEF` is the
/// EFI system partition on an MBR disk, for which the crate has no constant.
/// Every other type is something HardwareCockpit does not name.
fn kind_of_mbr(kind: u8) -> Kind {
    /// The EFI system partition's type on an MBR disk.
    const EFI: u32 = 0xEF;
    match u32::from(kind) {
        PARTITION_FAT_12
        | PARTITION_FAT_16
        | PARTITION_HUGE
        | PARTITION_IFS
        | PARTITION_FAT32
        | PARTITION_FAT32_XINT13
        | PARTITION_XINT13 => Kind::Data,
        PARTITION_EXTENDED | PARTITION_XINT13_EXTENDED => Kind::Extended,
        PARTITION_LDM => Kind::Dynamic,
        PARTITION_MSFT_RECOVERY => Kind::Recovery,
        EFI => Kind::Efi,
        _ => Kind::Other,
    }
}

/// What a GPT entry is for, by its type GUID - each one Microsoft's, through
/// the `windows` crate, and the two of a dynamic disk as the template tells
/// one (`StoragePartitionReader.cs`, lines 30-32 and 207-209). Every other
/// type is something HardwareCockpit does not name.
fn kind_of_gpt(kind: &GUID) -> Kind {
    if *kind == PARTITION_BASIC_DATA_GUID {
        Kind::Data
    } else if *kind == PARTITION_SYSTEM_GUID {
        Kind::Efi
    } else if *kind == PARTITION_MSFT_RESERVED_GUID {
        Kind::Reserved
    } else if *kind == PARTITION_MSFT_RECOVERY_GUID {
        Kind::Recovery
    } else if *kind == PARTITION_LDM_METADATA_GUID || *kind == PARTITION_LDM_DATA_GUID {
        Kind::Dynamic
    } else {
        Kind::Other
    }
}

/// What the storage stack says about temperatures.
pub(super) struct Temperatures {
    /// Above this the drive calls itself critical.
    pub(super) critical: Option<f64>,
    /// Above this it warns.
    pub(super) warning: Option<f64>,
    /// One value per sensor with its index, the first of which may be a
    /// composite.
    pub(super) values: Vec<(u16, f64)>,
}

/// A temperature the storage stack reports, in degrees Celsius.
///
/// `STORAGE_TEMPERATURE_VALUE_NOT_REPORTED` is what a drive fills in where
/// it has nothing to say.
fn degrees(value: i16) -> Option<f64> {
    // STORAGE_TEMPERATURE_VALUE_NOT_REPORTED is 0x8000, which as a signed
    // temperature is i16::MIN - see the assertion at the top of this file.
    (value != i16::MIN).then(|| f64::from(value))
}

/// Which of the buses HardwareCockpit tells apart.
///
/// Compared rather than matched: the `windows` crate writes its enumerations
/// as constants in the case of the C header, and a constant in that case
/// makes no pattern.
fn bus_of(bus: STORAGE_BUS_TYPE) -> Bus {
    if bus == BusTypeNvme {
        Bus::Nvme
    } else if bus == BusTypeAta || bus == BusTypeSata || bus == BusTypeAtapi {
        Bus::Ata
    } else if bus == BusTypeUsb {
        Bus::Usb
    } else {
        Bus::Other
    }
}

/// A buffer the storage stack may write structures into.
///
/// Windows fills these with structures whose fields are read as two-, four-
/// and eight-byte numbers. A vector of bytes would be allowed to begin at
/// any address; a vector of words begins where those numbers may be read.
struct Buffer {
    /// The room, in words for the alignment's sake.
    words: Vec<u64>,
    /// How many bytes of it were asked for.
    len: usize,
}

impl Buffer {
    /// Room for `len` bytes, all noughts.
    fn new(len: usize) -> Self {
        Self {
            words: vec![0; len.div_ceil(size_of::<u64>())],
            len,
        }
    }

    /// How many bytes it holds.
    fn len(&self) -> usize {
        self.len
    }

    /// The bytes, as the storage stack sees them.
    fn bytes(&self) -> &[u8] {
        // SAFETY: the words hold at least `self.len` initialised bytes, and
        // every bit pattern is a valid byte.
        unsafe { std::slice::from_raw_parts(self.words.as_ptr().cast::<u8>(), self.len) }
    }

    /// The same, to write into.
    fn bytes_mut(&mut self) -> &mut [u8] {
        // SAFETY: as above, and the borrow is exclusive.
        unsafe { std::slice::from_raw_parts_mut(self.words.as_mut_ptr().cast::<u8>(), self.len) }
    }

    /// Where it begins, for the call - read from and written into alike.
    fn as_mut_ptr(&mut self) -> *mut u64 {
        self.words.as_mut_ptr()
    }

    /// Puts one byte at `at`, or nothing past the end.
    fn put_u8(&mut self, at: usize, value: u8) {
        if let Some(room) = self.bytes_mut().get_mut(at) {
            *room = value;
        }
    }

    /// Copies `length` bytes from `at`, short where the buffer ends first.
    fn slice(&self, at: usize, length: usize) -> Vec<u8> {
        self.bytes()
            .get(at..at + length)
            .map(<[u8]>::to_vec)
            .unwrap_or_default()
    }

    /// Puts a four-byte number at `at`.
    fn put_u32(&mut self, at: usize, value: u32) {
        if let Some(room) = self.bytes_mut().get_mut(at..at + 4) {
            room.copy_from_slice(&value.to_le_bytes());
        }
    }

    /// The same for a signed one, which is what the enumerations are.
    fn put_i32(&mut self, at: usize, value: i32) {
        if let Some(room) = self.bytes_mut().get_mut(at..at + 4) {
            room.copy_from_slice(&value.to_le_bytes());
        }
    }

    /// One byte, or nought past the end.
    fn byte(&self, at: usize) -> u8 {
        self.bytes().get(at).copied().unwrap_or(0)
    }

    /// Two bytes, unsigned.
    fn u16_at(&self, at: usize) -> u16 {
        self.bytes()
            .get(at..at + 2)
            .and_then(|bytes| bytes.try_into().ok())
            .map_or(0, u16::from_le_bytes)
    }

    /// Two bytes, signed - what a temperature is.
    fn i16_at(&self, at: usize) -> i16 {
        self.bytes()
            .get(at..at + 2)
            .and_then(|bytes| bytes.try_into().ok())
            .map_or(0, i16::from_le_bytes)
    }

    /// Four bytes, unsigned.
    fn u32_at(&self, at: usize) -> u32 {
        self.bytes()
            .get(at..at + 4)
            .and_then(|bytes| bytes.try_into().ok())
            .map_or(0, u32::from_le_bytes)
    }

    /// Four bytes, signed.
    fn i32_at(&self, at: usize) -> i32 {
        self.bytes()
            .get(at..at + 4)
            .and_then(|bytes| bytes.try_into().ok())
            .map_or(0, i32::from_le_bytes)
    }

    /// Eight bytes, unsigned.
    fn u64_at(&self, at: usize) -> u64 {
        self.bytes()
            .get(at..at + 8)
            .and_then(|bytes| bytes.try_into().ok())
            .map_or(0, u64::from_le_bytes)
    }

    /// Sixteen bytes as a GUID, in the order Windows keeps one: a four-byte
    /// and two two-byte numbers, little-endian, then eight bytes as they are.
    /// All noughts past the end, which is the GUID of no type.
    fn guid_at(&self, at: usize) -> GUID {
        let tail: [u8; 8] = self.slice(at + 8, 8).try_into().unwrap_or_default();
        GUID::from_values(
            self.u32_at(at),
            self.u16_at(at + 4),
            self.u16_at(at + 6),
            tail,
        )
    }

    /// The text at an offset the descriptor points to: bytes up to the
    /// first nought, trimmed. An offset of nought means the drive left the
    /// field empty.
    ///
    /// No further than `written`, the length the driver reported: an offset
    /// into the part it never wrote reads the buffer's own noughts, or, for a
    /// buffer used before, what was in it then.
    fn text_at(&self, offset: u32, written: usize) -> String {
        let at = offset as usize;
        let end = written.min(self.len);
        if at == 0 || at >= end {
            return String::new();
        }
        let rest = self.bytes().get(at..end).unwrap_or_default();
        let text = rest.split(|byte| *byte == 0).next().unwrap_or_default();
        String::from_utf8_lossy(text).trim().to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_buffer_reads_back_what_was_written_into_it() {
        let mut buffer = Buffer::new(64);
        buffer.put_i32(0, DEVICE_PROTOCOL);
        buffer.put_u32(4, 0);
        buffer.put_u32(8, 0xDEAD_BEEF);

        assert_eq!(buffer.i32_at(0), DEVICE_PROTOCOL);
        assert_eq!(buffer.u32_at(4), 0);
        assert_eq!(buffer.u32_at(8), 0xDEAD_BEEF);
        assert_eq!(buffer.len(), 64);
    }

    #[test]
    fn a_buffer_stays_inside_itself() {
        let mut buffer = Buffer::new(16);
        buffer.put_u32(14, 7); // would run over the end
        assert_eq!(buffer.u32_at(14), 0, "nothing was written");
        assert_eq!(buffer.u64_at(64), 0, "and nothing read past the end");
        assert_eq!(buffer.byte(64), 0);
    }

    #[test]
    fn a_descriptor_text_ends_at_its_nought() {
        let mut buffer = Buffer::new(32);
        buffer.bytes_mut()[8..16].copy_from_slice(b"WD SSD\0\0");
        assert_eq!(buffer.text_at(8, 32), "WD SSD");
        assert_eq!(buffer.text_at(0, 32), "", "nought means the field is empty");
        assert_eq!(buffer.text_at(999, 32), "");
    }

    /// A text is read from what the driver wrote and not beyond.
    #[test]
    fn a_descriptor_text_ends_where_the_driver_stopped_writing() {
        let mut buffer = Buffer::new(32);
        buffer.bytes_mut()[8..16].copy_from_slice(b"WD SSD12");
        assert_eq!(
            buffer.text_at(8, 14),
            "WD SSD",
            "the last two were not written"
        );
        assert_eq!(
            buffer.text_at(20, 14),
            "",
            "an offset past what was written"
        );
    }

    #[test]
    fn a_temperature_that_is_not_reported_is_missing_rather_than_cold() {
        assert_eq!(degrees(41), Some(41.0));
        assert_eq!(degrees(-5), Some(-5.0), "a drive may be colder than nought");
        assert_eq!(degrees(i16::MIN), None);
    }

    /// Writes one `PARTITION_INFORMATION_EX` of `style` at entry `index`, with
    /// its type put where that style keeps it - the bytes Windows hands back,
    /// and not a struct the reading could share a mistake with.
    fn entry(
        buffer: &mut Buffer,
        index: usize,
        style: PARTITION_STYLE,
        raw: &RawPartition,
        kind: &[u8],
    ) {
        let at = LAYOUT_HEADER + index * LAYOUT_ENTRY;
        buffer.put_i32(at, style.0);
        buffer.bytes_mut()[at + 8..at + 16].copy_from_slice(&raw.offset.to_le_bytes());
        buffer.bytes_mut()[at + 16..at + 24].copy_from_slice(&raw.bytes.to_le_bytes());
        buffer.put_u32(at + 24, raw.number);
        let union = at + offset_of!(PARTITION_INFORMATION_EX, Anonymous);
        buffer.bytes_mut()[union..union + kind.len()].copy_from_slice(kind);
    }

    /// The bytes of a GUID as Windows keeps them.
    fn bytes_of(guid: GUID) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(16);
        bytes.extend_from_slice(&guid.data1.to_le_bytes());
        bytes.extend_from_slice(&guid.data2.to_le_bytes());
        bytes.extend_from_slice(&guid.data3.to_le_bytes());
        bytes.extend_from_slice(&guid.data4);
        bytes
    }

    /// The fields this file reads at offsets of its own are where Windows
    /// keeps them: the layout's style and count first, an entry's start,
    /// length and number after its style, and the union after the two flags.
    #[test]
    fn the_layout_is_read_where_windows_keeps_it() {
        assert_eq!(offset_of!(DRIVE_LAYOUT_INFORMATION_EX, PartitionStyle), 0);
        assert_eq!(offset_of!(DRIVE_LAYOUT_INFORMATION_EX, PartitionCount), 4);
        assert_eq!(offset_of!(PARTITION_INFORMATION_EX, StartingOffset), 8);
        assert_eq!(offset_of!(PARTITION_INFORMATION_EX, PartitionLength), 16);
        assert_eq!(offset_of!(PARTITION_INFORMATION_EX, PartitionNumber), 24);
        assert_eq!(offset_of!(PARTITION_INFORMATION_EX, Anonymous), 32);
        assert_eq!(LAYOUT_HEADER, 48);
        assert_eq!(LAYOUT_ENTRY, 144);
    }

    /// ADR-0042: a GPT disk as Windows sets one up - the EFI system
    /// partition, the reserved one, the data with the letter and the recovery
    /// partition -, with a slot the table keeps empty between them.
    #[test]
    fn a_gpt_layout_names_the_kind_of_each_partition() {
        let mut buffer = Buffer::new(LAYOUT_HEADER + 8 * LAYOUT_ENTRY);
        buffer.put_i32(0, PARTITION_STYLE_GPT.0);
        buffer.put_u32(4, 5);
        let part = |number, offset, bytes| RawPartition {
            number,
            offset,
            bytes,
            kind: Kind::Other,
        };
        let gpt = PARTITION_STYLE_GPT;
        entry(
            &mut buffer,
            0,
            gpt,
            &part(1, 1 << 20, 100 << 20),
            &bytes_of(PARTITION_SYSTEM_GUID),
        );
        entry(
            &mut buffer,
            1,
            gpt,
            &part(2, 101 << 20, 16 << 20),
            &bytes_of(PARTITION_MSFT_RESERVED_GUID),
        );
        entry(&mut buffer, 2, gpt, &part(0, 0, 0), &[]);
        entry(
            &mut buffer,
            3,
            gpt,
            &part(3, 117 << 20, 400 << 30),
            &bytes_of(PARTITION_BASIC_DATA_GUID),
        );
        entry(
            &mut buffer,
            4,
            gpt,
            &part(4, 401 << 30, 700 << 20),
            &bytes_of(PARTITION_MSFT_RECOVERY_GUID),
        );

        let layout = layout_of(&buffer, LAYOUT_HEADER + 5 * LAYOUT_ENTRY).expect("a layout");
        assert_eq!(layout.style, Style::Gpt);
        let kinds: Vec<_> = layout
            .partitions
            .iter()
            .map(|p| (p.number, p.kind))
            .collect();
        assert_eq!(
            kinds,
            [
                (1, Kind::Efi),
                (2, Kind::Reserved),
                (3, Kind::Data),
                (4, Kind::Recovery)
            ],
            "the empty slot is left out"
        );
        assert_eq!(layout.partitions[2].offset, 117 << 20);
        assert_eq!(layout.partitions[2].bytes, 400 << 30);
    }

    /// An MBR disk with an NTFS partition, an extended frame and a dynamic
    /// one; and an entry the storage stack did not write is not read.
    #[test]
    fn an_mbr_layout_names_the_kind_by_its_type_byte() {
        let mut buffer = Buffer::new(LAYOUT_HEADER + 4 * LAYOUT_ENTRY);
        buffer.put_i32(0, PARTITION_STYLE_MBR.0);
        buffer.put_u32(4, 4);
        let part = |number, offset| RawPartition {
            number,
            offset,
            bytes: 1 << 30,
            kind: Kind::Other,
        };
        let mbr = PARTITION_STYLE_MBR;
        entry(&mut buffer, 0, mbr, &part(1, 1 << 20), &[0x07]);
        entry(&mut buffer, 1, mbr, &part(0, 2 << 30), &[0x0F]);
        entry(&mut buffer, 2, mbr, &part(2, 4 << 30), &[0x42]);
        entry(&mut buffer, 3, mbr, &part(3, 6 << 30), &[0x83]);

        let layout = layout_of(&buffer, LAYOUT_HEADER + 3 * LAYOUT_ENTRY).expect("a layout");
        assert_eq!(layout.style, Style::Mbr);
        let kinds: Vec<_> = layout.partitions.iter().map(|p| p.kind).collect();
        assert_eq!(
            kinds,
            [Kind::Data, Kind::Extended, Kind::Dynamic],
            "the fourth was not written"
        );
        assert_eq!(
            layout_of(&buffer, LAYOUT_HEADER - 1),
            None,
            "a header cut short is no layout"
        );
    }

    #[test]
    fn the_types_that_are_told_apart() {
        assert_eq!(kind_of_mbr(0x0C), Kind::Data, "FAT32 with LBA");
        assert_eq!(kind_of_mbr(0x27), Kind::Recovery);
        assert_eq!(kind_of_mbr(0xEF), Kind::Efi);
        assert_eq!(kind_of_mbr(0x05), Kind::Extended);
        assert_eq!(kind_of_mbr(0x00), Kind::Other);
        assert_eq!(kind_of_gpt(&PARTITION_LDM_METADATA_GUID), Kind::Dynamic);
        assert_eq!(kind_of_gpt(&PARTITION_LDM_DATA_GUID), Kind::Dynamic);
        assert_eq!(kind_of_gpt(&GUID::zeroed()), Kind::Other);
        assert_eq!(style_of(PARTITION_STYLE(2)), Style::Raw);
        assert_eq!(style_of(PARTITION_STYLE(7)), Style::Raw);
    }

    #[test]
    fn the_buses_that_are_told_apart() {
        assert_eq!(bus_of(BusTypeNvme), Bus::Nvme);
        assert_eq!(bus_of(BusTypeSata), Bus::Ata);
        assert_eq!(bus_of(BusTypeAta), Bus::Ata);
        assert_eq!(bus_of(BusTypeUsb), Bus::Usb);
        assert_eq!(bus_of(STORAGE_BUS_TYPE(99)), Bus::Other);
    }
}
