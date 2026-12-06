// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Access to USB HID devices (ADR-0015).
//!
//! The second transport of this crate, and nothing like the first. Where the
//! Super I/O path needs a kernel driver, a system wide bus lock and
//! administrator rights, an HID device is a file: any user may open it, and the
//! device pushes its state on its own.
//!
//! # No `unsafe` here
//!
//! `hwcockpit-hw` is one of the two crates allowed to use `unsafe` (ADR-0012),
//! but this module does not. The `hidapi` crate with its `windows-native`
//! feature talks to Windows directly from Rust, so device enumeration - a large
//! amount of dull `SetupAPI` code - does not have to be written or audited
//! here.
//!
//! # What this module does not decide
//!
//! Which devices are interesting. It reports what is attached; the decoders
//! ([`crate::controller`]) say what they can read.
//!
//! # Asking, and writing three families
//!
//! Most devices push their readings; some answer only when asked (ADR-0182).
//! A question is a [`Query`], and a `Query` is made in this crate's
//! controller modules alone: each one is a request whose answer is a reading,
//! with the template's lines that show it sets nothing beside it - which is
//! how ADR-0087 counts reading.
//!
//! A write that changes what a device does is a [`Command`], a type of its own
//! so that no question can be sent as one or the other way round. It is made in
//! three controller modules alone - the Arctic controller's duties, the MSI
//! coolers' fan configuration, the Kraken X42 to X72's duty - for exactly the
//! bytes the template shows for them (ADR-0182), and sent only by a writer that
//! saved what the device held first (`crate::controller::writing`, AGENTS.md,
//! rule 1).

use crate::HwError;

/// A device attached to the machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    /// USB vendor identifier.
    pub vendor_id: u16,
    /// USB product identifier.
    pub product_id: u16,
    /// Product name as the device reports it, when it reports one.
    pub product: Option<String>,
    /// Serial number as the device reports it.
    ///
    /// Kept because it is the only way to tell two identical controllers
    /// apart, and therefore the only stable basis for an identifier.
    pub serial: Option<String>,
    /// Operating system path, used to reopen exactly this device.
    pub path: String,
    /// Which interface of the physical device this is.
    pub interface: i32,
    /// HID usage page this interface declares.
    ///
    /// The discriminator that matters: one physical controller can present a
    /// keyboard interface, a system control interface and a vendor defined one,
    /// and only the last carries sensor data.
    pub usage_page: u16,
    /// HID usage this interface declares, within its page.
    pub usage: u16,
}

impl DeviceInfo {
    /// A description fit for a log line or a report.
    pub fn describe(&self) -> String {
        let name = self.product.as_deref().unwrap_or("unnamed device");
        format!("{name} ({:04X}:{:04X})", self.vendor_id, self.product_id)
    }

    /// Whether this interface declares a vendor defined usage page.
    ///
    /// Everything below `0xFF00` is a standard page - keyboards, mice, system
    /// controls. A controller's own data lives on a vendor page, so this is
    /// the first thing to try when a device presents several interfaces.
    pub fn is_vendor_defined(&self) -> bool {
        self.usage_page >= 0xFF00
    }
}

/// The set of HID devices on this machine.
pub struct Bus {
    api: hidapi::HidApi,
}

impl std::fmt::Debug for Bus {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Bus").finish_non_exhaustive()
    }
}

impl Bus {
    /// Opens access to the HID devices.
    ///
    /// # Errors
    ///
    /// [`HwError::Access`] when the HID library cannot be initialised.
    pub fn open() -> Result<Self, HwError> {
        let api = hidapi::HidApi::new()
            .map_err(|error| HwError::Access(format!("HID unavailable: {error}")))?;
        Ok(Self { api })
    }

    /// Lists the attached devices again (ADR-0182: devices come and go).
    ///
    /// What [`Self::devices_of`] answers is the list as it stood when the bus
    /// was opened or last refreshed; a controller plugged in afterwards is
    /// in it only after this.
    ///
    /// # Errors
    ///
    /// [`HwError::Access`] when the devices cannot be listed again.
    pub fn refresh(&mut self) -> Result<(), HwError> {
        self.api
            .refresh_devices()
            .map_err(|error| HwError::Access(format!("listing HID devices failed: {error}")))
    }

    /// Lists every interface of every device of one vendor.
    ///
    /// Filtering by vendor rather than listing everything is deliberate: a
    /// machine has keyboards, mice and dongles, and none of them are any of this
    /// module's business.
    ///
    /// Interfaces are **not** merged. One physical controller can present
    /// several, and they are not interchangeable - an Aquaero offers a keyboard
    /// interface, a system control interface and one that actually carries
    /// sensor data. Merging them and keeping whichever came first is how this
    /// module opened the wrong one and waited for a report that was never going
    /// to arrive.
    pub fn devices_of(&self, vendor_id: u16) -> Vec<DeviceInfo> {
        self.api
            .device_list()
            .filter(|device| device.vendor_id() == vendor_id)
            .map(|device| DeviceInfo {
                vendor_id: device.vendor_id(),
                product_id: device.product_id(),
                product: device.product_string().map(str::to_owned),
                serial: device.serial_number().map(str::to_owned),
                path: device.path().to_string_lossy().into_owned(),
                interface: device.interface_number(),
                usage_page: device.usage_page(),
                usage: device.usage(),
            })
            .collect()
    }

    /// Opens one device for reading.
    ///
    /// Fails when another program holds it exclusively - the vendor's own software does this.
    /// That is a normal outcome, not a defect: the device is present and named,
    /// and HardwareCockpit leaves it alone (ADR-0015).
    ///
    /// # Errors
    ///
    /// [`HwError::Access`] when the device path holds a null byte;
    /// [`HwError::Busy`] when the device cannot be opened, which is how a
    /// device held exclusively by another program shows.
    pub fn open_device(&self, device: &DeviceInfo) -> Result<Device, HwError> {
        #[expect(
            clippy::map_err_ignore,
            reason = "a null byte inside the string is all `NulError` says, and the message says it"
        )]
        let path = std::ffi::CString::new(device.path.clone())
            .map_err(|_| HwError::Access("device path contains a null byte".to_owned()))?;
        let handle = self.api.open_path(&path).map_err(|error| {
            HwError::Busy(format!(
                "cannot open {}: {error} - another program may be holding it",
                device.describe()
            ))
        })?;
        Ok(Device { handle })
    }
}

/// One opened HID device.
pub struct Device {
    handle: hidapi::HidDevice,
}

impl std::fmt::Debug for Device {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Device").finish_non_exhaustive()
    }
}

impl Device {
    /// Waits for the device's next report.
    ///
    /// Returns the number of bytes written into `buffer`. A timeout yields
    /// `Ok(0)`: a device that has nothing to say is not an error, and the
    /// caller decides how long that may go on.
    ///
    /// # Errors
    ///
    /// [`HwError::Access`] when reading from the device fails - not when it
    /// merely sends nothing in time.
    pub fn read_report(
        &self,
        buffer: &mut [u8],
        timeout: std::time::Duration,
    ) -> Result<usize, HwError> {
        let millis = i32::try_from(timeout.as_millis()).unwrap_or(i32::MAX);
        self.handle
            .read_timeout(buffer, millis)
            .map_err(|error| HwError::Access(format!("reading a report failed: {error}")))
    }

    /// Sends a question as an output report.
    ///
    /// The first byte is the report id, as the device's protocol counts it;
    /// the transport pads the report to the length the device declares.
    ///
    /// # Errors
    ///
    /// [`HwError::Access`] when the report cannot be written to the device.
    pub fn ask(&self, query: &Query) -> Result<(), HwError> {
        self.handle
            .write(query.bytes())
            .map(|_| ())
            .map_err(|error| HwError::Access(format!("sending a query failed: {error}")))
    }

    /// Sends a command as an output report: a write that changes what the
    /// device does (`crate::controller::writing`).
    ///
    /// # Errors
    ///
    /// [`HwError::Access`] when the report cannot be written to the device.
    pub fn send(&self, command: &Command) -> Result<(), HwError> {
        self.handle
            .write(command.bytes())
            .map(|_| ())
            .map_err(|error| HwError::Access(format!("sending a command failed: {error}")))
    }

    /// Sends a question as a feature report, for a device that is asked
    /// that way.
    ///
    /// # Errors
    ///
    /// [`HwError::Access`] when the feature report cannot be sent to the
    /// device.
    pub fn ask_by_feature(&self, query: &Query) -> Result<(), HwError> {
        self.handle
            .send_feature_report(query.bytes())
            .map_err(|error| HwError::Access(format!("sending a query failed: {error}")))
    }

    /// Reads a feature report: `buffer[0]` names the report on the way in,
    /// and the report follows it on the way out.
    ///
    /// Reading a feature report is a read by the HID specification's word -
    /// the device hands over what it holds - so it needs no [`Query`].
    ///
    /// # Errors
    ///
    /// [`HwError::Access`] when the feature report cannot be read from the
    /// device.
    pub fn feature(&self, buffer: &mut [u8]) -> Result<usize, HwError> {
        self.handle
            .get_feature_report(buffer)
            .map_err(|error| HwError::Access(format!("reading a feature report failed: {error}")))
    }
}

/// A question to a device: a report whose answer is a reading, and that sets
/// nothing (ADR-0087, ADR-0182).
///
/// Made only inside this crate, by the controller module of the device it is
/// for, where the template's lines showing that it sets nothing stand beside
/// it. The service can send one; it cannot make one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    bytes: Vec<u8>,
}

impl Query {
    /// A question of these bytes, report id first.
    pub(crate) fn new(bytes: Vec<u8>) -> Self {
        Self { bytes }
    }

    /// The bytes as they go to the device, report id first.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// A write to a device: a report that changes what it does (ADR-0182).
///
/// Made only inside this crate, by the controller module of the family it is
/// for - the Arctic controller, the MSI coolers, the Kraken X42 to X72 - for
/// the bytes the template shows for a duty, and nothing else. The service can
/// send one; it cannot make one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    bytes: Vec<u8>,
}

impl Command {
    /// A command of these bytes, report id first.
    pub(crate) fn new(bytes: Vec<u8>) -> Self {
        Self { bytes }
    }

    /// The bytes as they go to the device, report id first.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_describes_itself_even_without_a_name() {
        let named = DeviceInfo {
            vendor_id: 0x0C70,
            product_id: 0xF001,
            product: Some("Aquaero".to_owned()),
            serial: None,
            path: String::new(),
            interface: 0,
            usage_page: 0xFF00,
            usage: 0x01,
        };
        assert_eq!(named.describe(), "Aquaero (0C70:F001)");

        let unnamed = DeviceInfo {
            product: None,
            ..named
        };
        assert_eq!(unnamed.describe(), "unnamed device (0C70:F001)");
    }

    #[test]
    fn a_vendor_page_is_told_apart_from_a_standard_one() {
        // The keyboard and system control interfaces of a controller sit on
        // standard pages; only its own data does not.
        let base = DeviceInfo {
            vendor_id: 0x0C70,
            product_id: 0xF001,
            product: None,
            serial: None,
            path: String::new(),
            interface: 0,
            usage_page: 0x0001,
            usage: 0x0080,
        };
        assert!(!base.is_vendor_defined(), "system control");
        assert!(
            DeviceInfo {
                usage_page: 0xFF00,
                ..base
            }
            .is_vendor_defined(),
            "vendor page"
        );
    }

    #[test]
    #[cfg(windows)]
    fn listing_devices_does_not_fail_on_a_machine_without_any() {
        // Opening the HID bus touches no device and needs no elevation, so
        // this is safe to run anywhere - including in CI.
        let Ok(bus) = Bus::open() else {
            // A build machine without HID support is not a test failure.
            return;
        };
        // Whatever is attached, asking about a vendor must not panic.
        let _ = bus.devices_of(crate::controller::aquacomputer::VENDOR_ID);
    }
}
