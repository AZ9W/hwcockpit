// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
// Copyright (C) LibreHardwareMonitor and Contributors.
//
// Source:  LibreHardwareMonitor, commit dc51e75bd97b15ce17ded0885e67bad47be0765b
//          LibreHardwareMonitorLib/Hardware/D3DDisplayDevice.cs
//            - GetDeviceIdentifiers(), lines 19-36: the device interfaces of
//              one class that are present, size first and list second
// The interface itself is Microsoft's (`cfgmgr32.h`), called through the
// `windows` crate.
//
//! The device interfaces Windows' Plug and Play manager lists as present.
//!
//! One question for every class that has one: the display adapters
//! (`gpu::d3dkmt::adapters`) and the disks (`storage::present`). Asking it
//! opens no device - the manager answers from what it keeps - so it is what
//! a source may ask every few seconds to notice a device that came or went.

use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW,
    CM_Get_Device_Interface_ListW, CR_BUFFER_SMALL, CR_SUCCESS,
};
use windows::core::{GUID, PCWSTR};

use crate::HwError;

/// The path of every interface of `class` that is present now.
///
/// The size and the list are two calls, and a device that arrives between
/// them makes the list longer than the size said: `CR_BUFFER_SMALL`. That is
/// asked again a few times, with the new size, rather than reported
/// as a failure. LibreHardwareMonitor asks once (`D3DDisplayDevice.cs:21-29`).
///
/// # Errors
///
/// Where the Plug and Play manager does not answer.
pub(crate) fn present(class: &GUID) -> Result<Vec<String>, HwError> {
    /// How often a list that grew in between is asked for again.
    const ATTEMPTS: usize = 3;

    let mut buffer = Vec::new();
    for attempt in 1..=ATTEMPTS {
        let mut size: u32 = 0;
        // SAFETY: `size` is a valid, writable u32; the class GUID is borrowed
        // for the call, and no device instance narrows the list.
        let result = unsafe {
            CM_Get_Device_Interface_List_SizeW(
                &raw mut size,
                class,
                PCWSTR::null(),
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
            )
        };
        if result != CR_SUCCESS {
            return Err(HwError::Access(format!(
                "CM_Get_Device_Interface_List_Size: {}",
                result.0
            )));
        }

        buffer = vec![0u16; size as usize];
        // SAFETY: `buffer` holds exactly the number of characters the size
        // call asked for, and the call writes no further than the slice it is
        // given.
        let result = unsafe {
            CM_Get_Device_Interface_ListW(
                class,
                PCWSTR::null(),
                &mut buffer,
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
            )
        };
        if result == CR_SUCCESS {
            break;
        }
        if result != CR_BUFFER_SMALL || attempt == ATTEMPTS {
            return Err(HwError::Access(format!(
                "CM_Get_Device_Interface_List: {}",
                result.0
            )));
        }
    }
    Ok(paths(&buffer))
}

/// A list of strings, each ended by a null, the whole ended by another.
fn paths(buffer: &[u16]) -> Vec<String> {
    buffer
        .split(|&c| c == 0)
        .filter(|part| !part.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two paths, each ended by a null and the whole by another; an empty
    /// list is the last null alone.
    #[test]
    fn the_list_is_split_at_its_nulls() {
        let wide = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
        let mut buffer = wide("A");
        buffer.push(0);
        buffer.extend(wide("B"));
        buffer.extend([0, 0]);
        assert_eq!(paths(&buffer), ["A", "B"]);
        assert_eq!(paths(&[0]), [] as [String; 0]);
    }
}
