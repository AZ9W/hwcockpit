// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The USB devices as a source of sensors (ADR-0182, ADR-0015).
//!
//! Every device HardwareCockpit knows by vendor and product
//! (`hwcockpit_hw::controller::MODELS`): the ones it reads offer their
//! readings as sensors under `hid/<model>/<n>`, the ones it does not are
//! listed in `system.info` with the reason, for the sensors page's line and
//! the diagnostic report. Nothing is written here: this implements
//! `SensorSource` and not `Backend`, so "read only" is a fact of the type,
//! and the source runs on a sampler thread of its own (ADR-0060).
//!
//! The outputs of the three families ADR-0182 writes - the Arctic
//! controller, the MSI coolers, the Kraken X42 to X72 - are offered by a
//! backend of their own under the same prefix, on the writable side behind
//! the hardware lock ([`outputs::UsbOutputs`]), each device written by a
//! thread of its own (ADR-0236); this source says its controls are written
//! apart, so that the two may share `hid`.
//!
//! # Devices that come and go (ADR-0015's open point)
//!
//! Enumerated at the start, at a rescan and after a wake, as every source
//! is - and in between whenever the set of attached devices of the known
//! vendors changed: [`SensorSource::changed`] lists them again every
//! [`LOOK_EVERY`] and asks for an enumeration when one came or went. The sensors of a device that went
//! leave the layout with it; one that came is offered from the next pass.
//! `system.info` follows: the list is kept in [`Found`], shared with the
//! protocol, and a change makes the service say `system.changed`.
//!
//! # A device another program holds
//!
//! Some makers' software opens its device so that nobody else can. Such a
//! device is listed with `held` and not read (ADR-0015: "recognise, name, do
//! not touch"); the next enumeration tries again.
//!
//! # The self-check
//!
//! A device whose reports carry voltage, current and power per channel - the
//! Aquaero, the Octo, the Quadro - is checked against itself
//! (`hwcockpit_hw::controller::self_check`) until a channel draws enough
//! current to say something: `self-checked` where P = U · I holds,
//! `contradicted` where it does not (ADR-0043), `from-tables` until then.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, Instant};

use hwcockpit_engine::backend::{
    BackendError, Inventory, Readings, SensorDescriptor, SensorSource,
};
use hwcockpit_engine::model::{SensorId, SensorKind, SensorValue};
use hwcockpit_hw::HwError;
use hwcockpit_hw::controller::{self, Family, Link, Quantity, Reader};
use hwcockpit_hw::hid::DeviceInfo;
use hwcockpit_ipc::{SourceTrust, UsbDevice};
use tracing::{info, warn};

pub(crate) mod outputs;

/// Prefix of this source's identifiers.
const PREFIX: &str = "hid";

/// How often the attached devices are listed again between enumerations.
///
/// Listing walks every HID interface of the machine, a few milliseconds; a
/// device plugged in is seen within this.
pub(crate) const LOOK_EVERY: Duration = Duration::from_secs(5);

/// The code of a device HardwareCockpit has no reading for (ADR-0182).
pub(crate) const NOT_READ: &str = "not_read";

/// The code of a device another program holds (ADR-0015).
pub(crate) const HELD: &str = "held";

/// The devices found last, shared between the source, the writable side and
/// the protocol.
#[derive(Debug, Clone, Default)]
pub(crate) struct Found {
    inner: Arc<RwLock<Listed>>,
    /// The devices whose outputs are written, as the writable side found
    /// them: kept apart from what the source lists, since the two enumerate
    /// on their own threads and at their own times.
    written: Arc<RwLock<Vec<WrittenDevice>>>,
    /// Counts the changes since the start, so that a connection can tell its
    /// window that `system.info` says something new.
    changes: Arc<AtomicU64>,
}

#[derive(Debug, Clone, Default, PartialEq)]
struct Listed {
    devices: Vec<UsbDevice>,
    /// The level of each device read, by prefix (ADR-0043).
    trust: Vec<(String, &'static str)>,
}

/// A device whose outputs are written (ADR-0182), as the writable side found it
/// last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WrittenDevice {
    /// Its prefix, `hid/kraken-x/0`.
    pub(crate) prefix: String,
    /// What a proof of it is kept under (`Identity::word`).
    pub(crate) identity: String,
    /// Maker and model, `NZXT Kraken X`.
    pub(crate) title: String,
    /// The firmware version it answered with, `6.2.0`, where it is a device
    /// that is asked - the Kraken X42 to X72 - and it answered (ADR-0288).
    pub(crate) firmware: Option<String>,
    /// Whether its firmware keeps it from being written (ADR-0288): a Kraken
    /// X42 to X72 that answered another version than the one the template
    /// supports, or none.
    pub(crate) other_firmware: bool,
}

impl Found {
    /// The devices, as `system.info` lists them.
    pub(crate) fn devices(&self) -> Vec<UsbDevice> {
        self.read().devices.clone()
    }

    /// What the devices read declare of their readings (ADR-0047): each one's
    /// prefix with its level.
    pub(crate) fn sources(&self) -> Vec<SourceTrust> {
        self.read()
            .trust
            .iter()
            .map(|(prefix, trust)| SourceTrust {
                prefix: format!("{prefix}/"),
                trust: (*trust).to_owned(),
            })
            .collect()
    }

    /// How many times the list changed since the start.
    pub(crate) fn changes(&self) -> u64 {
        self.changes.load(Ordering::Acquire)
    }

    /// The devices whose outputs are written, as the writable side found
    /// them last.
    pub(crate) fn written(&self) -> Vec<WrittenDevice> {
        self.written
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The written device a control belongs to, by its prefix.
    pub(crate) fn written_of(&self, control: &str) -> Option<WrittenDevice> {
        self.written
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|device| {
                control
                    .strip_prefix(device.prefix.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
            })
            .cloned()
    }

    /// The firmware version a device answered with, by the prefix its
    /// sensors and outputs share (ADR-0288); `None` for a device that is not
    /// asked, or did not answer.
    pub(crate) fn firmware_of(&self, prefix: &str) -> Option<String> {
        self.written
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|device| device.prefix == prefix)
            .and_then(|device| device.firmware.clone())
    }

    /// Whether a control is the output of a written device whose proof run has
    /// not passed here (ADR-0182): it stays with its device, and nothing but
    /// the proof run writes to it.
    pub(crate) fn unproven(&self, control: &str, proven: &crate::proven::Proven) -> bool {
        self.written_of(control)
            .is_some_and(|device| !proven.holds_device(&device.identity))
    }

    /// Keeps what the writable side found.
    pub(crate) fn set_written(&self, written: Vec<WrittenDevice>) {
        let mut kept = self.written.write().unwrap_or_else(PoisonError::into_inner);
        if *kept != written {
            *kept = written;
            self.changes.fetch_add(1, Ordering::AcqRel);
        }
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, Listed> {
        self.inner.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn set(&self, listed: Listed) {
        let mut kept = self.inner.write().unwrap_or_else(PoisonError::into_inner);
        if *kept != listed {
            *kept = listed;
            self.changes.fetch_add(1, Ordering::AcqRel);
        }
    }

    fn trust(&self, prefix: &str, level: &'static str) {
        let mut kept = self.inner.write().unwrap_or_else(PoisonError::into_inner);
        if let Some(entry) = kept.trust.iter_mut().find(|(known, _)| known == prefix)
            && entry.1 != level
        {
            entry.1 = level;
            self.changes.fetch_add(1, Ordering::AcqRel);
        }
    }
}

/// The level a self-check's verdict gives (ADR-0043).
fn level(verdict: Option<bool>) -> &'static str {
    match verdict {
        Some(true) => "self-checked",
        Some(false) => "contradicted",
        None => "from-tables",
    }
}

/// The way to the devices: the machine's HID bus, or a made-up one in a
/// test.
pub(crate) trait Bus: Send {
    /// Every interface of every device of the vendors HardwareCockpit knows, as
    /// attached now.
    fn interfaces(&mut self) -> Result<Vec<DeviceInfo>, HwError>;
    /// Opens one for reading.
    fn open(&self, device: &DeviceInfo) -> Result<Box<dyn Link + Send>, HwError>;
}

/// The machine's HID bus, opened at the first look.
#[derive(Debug, Default)]
pub(crate) struct Machine {
    bus: Option<hwcockpit_hw::hid::Bus>,
}

impl Bus for Machine {
    fn interfaces(&mut self) -> Result<Vec<DeviceInfo>, HwError> {
        match self.bus.as_mut() {
            Some(bus) => bus.refresh()?,
            None => self.bus = Some(hwcockpit_hw::hid::Bus::open()?),
        }
        let Some(bus) = self.bus.as_ref() else {
            return Ok(Vec::new());
        };
        let mut vendors: Vec<u16> = controller::VENDORS.iter().map(|(id, _)| *id).collect();
        vendors.dedup();
        Ok(vendors
            .into_iter()
            .flat_map(|vendor| bus.devices_of(vendor))
            .collect())
    }

    fn open(&self, device: &DeviceInfo) -> Result<Box<dyn Link + Send>, HwError> {
        let bus = self
            .bus
            .as_ref()
            .ok_or_else(|| HwError::Access("HID unavailable".to_owned()))?;
        Ok(Box::new(bus.open_device(device)?))
    }
}

/// One device read.
struct Opened {
    prefix: String,
    reader: Reader<Box<dyn Link + Send>>,
    /// The identifier of each of the reader's sensors that is offered;
    /// `None` for one that gave nothing at the enumeration - a probe with
    /// nothing connected.
    ids: Vec<Option<SensorId>>,
    values: Vec<Option<f32>>,
    /// Whether the device checks itself, and what that said so far.
    checks: bool,
    verdict: Option<bool>,
    /// Whether the last read failed, to say a change once and not every
    /// second.
    failing: bool,
}

/// The USB devices HardwareCockpit knows, as one source.
pub(crate) struct UsbBackend {
    bus: Box<dyn Bus>,
    found: Found,
    opened: Vec<Opened>,
    /// The interfaces at the last enumeration, to notice one coming or
    /// going.
    seen: Vec<(u16, u16, String)>,
    looked: Instant,
}

impl std::fmt::Debug for UsbBackend {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("UsbBackend")
            .field("devices", &self.opened.len())
            .finish_non_exhaustive()
    }
}

/// What notices a change: vendor, product and path of every interface.
fn signature(interfaces: &[DeviceInfo]) -> Vec<(u16, u16, String)> {
    let mut signature: Vec<(u16, u16, String)> = interfaces
        .iter()
        .filter(|interface| controller::model(interface.vendor_id, interface.product_id).is_some())
        .map(|interface| {
            (
                interface.vendor_id,
                interface.product_id,
                interface.path.clone(),
            )
        })
        .collect();
    signature.sort();
    signature
}

/// The engine's kind for a quantity.
fn kind(quantity: Quantity) -> SensorKind {
    match quantity {
        Quantity::Temperature => SensorKind::Temperature,
        Quantity::Speed => SensorKind::Speed,
        Quantity::Duty => SensorKind::Load,
        Quantity::Flow => SensorKind::Flow,
        Quantity::Voltage => SensorKind::Voltage,
        Quantity::Current => SensorKind::Current,
        Quantity::Power => SensorKind::Power,
    }
}

impl UsbBackend {
    /// The source over the machine's HID bus, sharing `found` with the
    /// protocol.
    pub(crate) fn open(found: Found) -> Self {
        Self::over(Box::new(Machine::default()), found)
    }

    /// The source over any bus.
    pub(crate) fn over(bus: Box<dyn Bus>, found: Found) -> Self {
        Self {
            bus,
            found,
            opened: Vec::new(),
            seen: Vec::new(),
            looked: Instant::now(),
        }
    }

    /// Opens a device found and takes its first reading.
    fn open_one(&self, found: &controller::Found, family: Family) -> Result<Opened, HwError> {
        let prefix = found.prefix();
        let link = self.bus.open(&found.device)?;
        let mut reader = Reader::new(link, family);
        let mut values = vec![None; reader.sensors().len()];
        reader.read(&mut values)?;
        // What gave nothing at the first reading is left out - a probe with
        // nothing connected - unless nothing gave anything: a device that
        // has not answered yet keeps all its sensors, unavailable.
        let answered = values.iter().any(Option::is_some);
        let ids = reader
            .sensors()
            .iter()
            .zip(&values)
            .map(|(sensor, value)| {
                (value.is_some() || !answered)
                    .then(|| SensorId::new(format!("{prefix}/{}", sensor.key)).ok())
                    .flatten()
            })
            .collect();
        let checks = family.checks_itself();
        let verdict = checks
            .then(|| controller::self_check(reader.sensors(), &values))
            .flatten();
        Ok(Opened {
            prefix,
            reader,
            ids,
            values,
            checks,
            verdict,
            failing: false,
        })
    }
}

impl SensorSource for UsbBackend {
    fn id(&self) -> &str {
        PREFIX
    }

    fn enumerate(&mut self) -> Result<Inventory, BackendError> {
        self.opened.clear();
        self.looked = Instant::now();
        let interfaces = match self.bus.interfaces() {
            Ok(interfaces) => interfaces,
            Err(problem) => {
                warn!(%problem, "the USB devices cannot be listed");
                self.seen.clear();
                self.found.set(Listed::default());
                return Ok(Inventory::default());
            }
        };
        self.seen = signature(&interfaces);

        let mut listed = Listed::default();
        let mut opened = Vec::new();
        for found in controller::found(&interfaces) {
            let model = found.model;
            let mut device = UsbDevice {
                name: model.title(),
                prefix: None,
                absent: None,
                vendor_id: model.vendor_id,
                product_id: model.product_id,
                firmware: None,
            };
            let Some(family) = model.family else {
                info!(
                    device = %found.device.describe(),
                    "a USB device HardwareCockpit knows and does not read (ADR-0182)"
                );
                device.absent = Some(NOT_READ.to_owned());
                listed.devices.push(device);
                continue;
            };
            match self.open_one(&found, family) {
                Ok(one) => {
                    info!(
                        device = %found.device.describe(),
                        prefix = %one.prefix,
                        sensors = one.ids.iter().flatten().count(),
                        "a USB device is read"
                    );
                    device.prefix = Some(one.prefix.clone());
                    listed.trust.push((one.prefix.clone(), level(one.verdict)));
                    listed.devices.push(device);
                    opened.push(one);
                }
                Err(problem) => {
                    warn!(
                        device = %found.device.describe(),
                        %problem,
                        "a USB device cannot be opened - another program may hold it"
                    );
                    device.absent = Some(HELD.to_owned());
                    listed.devices.push(device);
                }
            }
        }
        self.opened = opened;
        self.found.set(listed);

        let sensors = self
            .opened
            .iter()
            .flat_map(|one| {
                one.reader
                    .sensors()
                    .iter()
                    .zip(&one.ids)
                    .filter_map(|(sensor, id)| {
                        Some(SensorDescriptor {
                            id: id.clone()?,
                            kind: kind(sensor.quantity),
                            name: sensor.name.to_owned(),
                            wiring: None,
                        })
                    })
            })
            .collect();
        Ok(Inventory {
            sensors,
            controls: Vec::new(),
        })
    }

    fn read(&mut self, out: &mut Readings) -> Result<(), BackendError> {
        for one in &mut self.opened {
            let outcome = one.reader.read(&mut one.values);
            match &outcome {
                Err(problem) if !one.failing => {
                    warn!(prefix = %one.prefix, %problem, "a USB device stopped answering");
                }
                Ok(()) if one.failing => info!(prefix = %one.prefix, "a USB device answers again"),
                _ => {}
            }
            one.failing = outcome.is_err();
            if outcome.is_err() {
                one.values.iter_mut().for_each(|value| *value = None);
            }
            for (id, value) in one.ids.iter().zip(&one.values) {
                let Some(id) = id else { continue };
                let reading = value
                    .filter(|number| number.is_finite())
                    .map_or_else(SensorValue::unavailable, |number| {
                        SensorValue::valid(f64::from(number))
                    });
                out.set(id.clone(), reading);
            }
            if one.checks && one.verdict.is_none() {
                one.verdict = controller::self_check(one.reader.sensors(), &one.values);
                if let Some(holds) = one.verdict {
                    if holds {
                        info!(prefix = %one.prefix, "P = U x I holds in every channel - the reading proves itself");
                    } else {
                        warn!(prefix = %one.prefix, "P = U x I does not hold - the map is wrong for this device (ADR-0043)");
                    }
                    self.found.trust(&one.prefix, level(one.verdict));
                }
            }
        }
        Ok(())
    }

    /// Yes: the outputs of the families that are written are offered by
    /// [`outputs::UsbOutputs`] on the writable side, under the same prefix.
    /// This source offers none.
    fn controls_written_apart(&self) -> bool {
        true
    }

    fn changed(&mut self) -> bool {
        if self.looked.elapsed() < LOOK_EVERY {
            return false;
        }
        self.looked = Instant::now();
        self.bus
            .interfaces()
            .is_ok_and(|interfaces| signature(&interfaces) != self.seen)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use hwcockpit_hw::hid::Query;

    /// A made-up Arctic controller: one report, every time it is asked.
    struct Arctic;

    impl Link for Arctic {
        fn receive(&self, buffer: &mut [u8], _timeout: Duration) -> Result<usize, HwError> {
            buffer[..32].fill(0);
            buffer[0] = 0x01;
            buffer[1] = 45;
            buffer[11..13].copy_from_slice(&1300u16.to_le_bytes());
            Ok(32)
        }

        fn ask(&self, _query: &Query) -> Result<(), HwError> {
            Ok(())
        }

        fn ask_by_feature(&self, _query: &Query) -> Result<(), HwError> {
            Ok(())
        }

        fn feature(&self, _buffer: &mut [u8]) -> Result<usize, HwError> {
            Ok(0)
        }
    }

    /// A made-up bus: what is attached, and whether it can be opened.
    #[derive(Clone, Default)]
    struct Made {
        attached: Arc<Mutex<Vec<DeviceInfo>>>,
        held: bool,
    }

    impl Bus for Made {
        fn interfaces(&mut self) -> Result<Vec<DeviceInfo>, HwError> {
            Ok(self.attached.lock().expect("lock").clone())
        }

        fn open(&self, _device: &DeviceInfo) -> Result<Box<dyn Link + Send>, HwError> {
            if self.held {
                Err(HwError::Access("held".to_owned()))
            } else {
                Ok(Box::new(Arctic))
            }
        }
    }

    fn device(vendor_id: u16, product_id: u16, serial: &str) -> DeviceInfo {
        DeviceInfo {
            vendor_id,
            product_id,
            product: None,
            serial: Some(serial.to_owned()),
            path: format!("{vendor_id:04X}:{product_id:04X}:{serial}"),
            interface: 0,
            usage_page: 0xFF00,
            usage: 1,
        }
    }

    fn arctic() -> DeviceInfo {
        device(0x3904, 0xF001, "A")
    }

    fn grid() -> DeviceInfo {
        device(0x1E71, 0x1711, "G")
    }

    #[test]
    fn a_device_read_offers_its_sensors_under_its_prefix() {
        let bus = Made::default();
        bus.attached.lock().expect("lock").push(arctic());
        let found = Found::default();
        let mut backend = UsbBackend::over(Box::new(bus), found.clone());
        let inventory = backend.enumerate().expect("enumerates");
        assert!(inventory.controls.is_empty(), "read only");
        let ids: Vec<&str> = inventory
            .sensors
            .iter()
            .map(|sensor| sensor.id.as_str())
            .collect();
        assert!(ids.contains(&"hid/arctic-fan-controller/0/fan/0"));
        assert!(ids.contains(&"hid/arctic-fan-controller/0/pwm/9"));
        assert_eq!(inventory.sensors[0].kind, SensorKind::Speed);
        assert_eq!(inventory.sensors[10].kind, SensorKind::Load, "the duty");

        let mut readings = Readings::new();
        backend.read(&mut readings).expect("reads");
        let speed = readings
            .get(&SensorId::new("hid/arctic-fan-controller/0/fan/0").expect("an id"))
            .and_then(SensorValue::as_valid);
        assert_eq!(speed, Some(1300.0));

        assert_eq!(
            found.devices(),
            vec![UsbDevice {
                name: "Arctic Fan Controller".to_owned(),
                prefix: Some("hid/arctic-fan-controller/0".to_owned()),
                absent: None,
                vendor_id: 0x3904,
                product_id: 0xF001,
                firmware: None,
            }]
        );
        assert_eq!(
            found.sources(),
            vec![SourceTrust {
                prefix: "hid/arctic-fan-controller/0/".to_owned(),
                trust: "from-tables".to_owned(),
            }]
        );
    }

    #[test]
    fn a_device_known_and_not_read_is_listed_with_its_reason() {
        // The GRID+ V3 is the template's and not read here.
        let bus = Made::default();
        bus.attached.lock().expect("lock").push(grid());
        let found = Found::default();
        let mut backend = UsbBackend::over(Box::new(bus), found.clone());
        let inventory = backend.enumerate().expect("enumerates");
        assert_eq!(inventory.sensors, [] as [SensorDescriptor; 0]);
        let devices = found.devices();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].name, "NZXT GRID+ V3");
        assert_eq!(devices[0].absent.as_deref(), Some(NOT_READ));
        assert_eq!(devices[0].prefix, None);
        assert!(found.sources().is_empty(), "nothing read, nothing declared");
    }

    #[test]
    fn a_device_another_program_holds_is_named_and_left_alone() {
        let bus = Made {
            held: true,
            ..Made::default()
        };
        bus.attached.lock().expect("lock").push(arctic());
        let found = Found::default();
        let mut backend = UsbBackend::over(Box::new(bus), found.clone());
        let inventory = backend.enumerate().expect("enumerates");
        assert_eq!(inventory.sensors, [] as [SensorDescriptor; 0]);
        assert_eq!(found.devices()[0].absent.as_deref(), Some(HELD));
    }

    #[test]
    fn a_device_that_comes_is_noticed_and_the_list_follows() {
        let bus = Made::default();
        let attached = Arc::clone(&bus.attached);
        let found = Found::default();
        let mut backend = UsbBackend::over(Box::new(bus), found.clone());
        assert_eq!(
            backend.enumerate().expect("enumerates").sensors,
            [] as [SensorDescriptor; 0]
        );
        let before = found.changes();

        // Not looked at again before its time.
        attached.lock().expect("lock").push(arctic());
        assert!(!backend.changed());

        // At its time it is.
        backend.looked = Instant::now()
            .checked_sub(LOOK_EVERY)
            .expect("the machine has been up a while");
        assert!(backend.changed(), "a device came");
        let inventory = backend.enumerate().expect("enumerates");
        assert_ne!(inventory.sensors, [] as [SensorDescriptor; 0]);
        assert!(found.changes() > before, "system.info has something new");

        // And it goes again.
        attached.lock().expect("lock").clear();
        backend.looked = Instant::now()
            .checked_sub(LOOK_EVERY)
            .expect("the machine has been up a while");
        assert!(backend.changed(), "a device went");
        assert_eq!(
            backend.enumerate().expect("enumerates").sensors,
            [] as [SensorDescriptor; 0]
        );
        assert_eq!(found.devices(), [] as [UsbDevice; 0]);
    }

    #[test]
    fn a_vendor_s_other_devices_change_nothing() {
        // A Corsair keyboard plugged in is no device of HardwareCockpit's.
        let bus = Made::default();
        let attached = Arc::clone(&bus.attached);
        let mut backend = UsbBackend::over(Box::new(bus), Found::default());
        backend.enumerate().expect("enumerates");
        attached
            .lock()
            .expect("lock")
            .push(device(0x1B1C, 0x1B2D, "K"));
        backend.looked = Instant::now()
            .checked_sub(LOOK_EVERY)
            .expect("the machine has been up a while");
        assert!(!backend.changed());
    }

    #[test]
    fn the_self_check_sets_the_level() {
        let found = Found::default();
        found.set(Listed {
            devices: Vec::new(),
            trust: vec![("hid/octo/0".to_owned(), "from-tables")],
        });
        let before = found.changes();
        found.trust("hid/octo/0", level(Some(true)));
        assert_eq!(found.sources()[0].trust, "self-checked");
        assert_eq!(found.changes(), before + 1);
        found.trust("hid/octo/0", level(Some(true)));
        assert_eq!(found.changes(), before + 1, "the same level is no change");
        assert_eq!(level(Some(false)), "contradicted");
    }
}
