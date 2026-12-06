// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which device a sensor belongs to, and what that device is called.
//!
//! The protocol names no device; the front of an identifier does. A chip,
//! a graphics adapter and a USB device the service names in `system.info`
//! by their prefix, which wins over the first two segments of an
//! identifier; the processor by its brand; a drive by its model and an
//! interface by its adapter, out of the window's inventory where it has
//! asked ([`known_names`]); everything else by the word for its class with
//! the prefix beside it, so that two drives without a model are not two
//! groups called "Datenträger".

use std::collections::BTreeMap;

use hwcockpit_ipc::{ChipInfo, ControlInfo, DriveInfo, NetworkInfo, SystemInfo, UsbDevice};

use crate::words::Words;

/// A device, as a heading names it (`DeviceName`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DeviceName {
    /// The front of its identifiers: `lpc/nct6779d`, `cpu/0`, `storage/1`.
    pub(crate) prefix: String,
    /// What it is called: the chip's model, the processor's brand, a word.
    pub(crate) title: String,
    /// The prefix again, where the title is only the word for its class.
    pub(crate) detail: Option<String>,
    /// The chip, where the device is one.
    pub(crate) chip: Option<ChipInfo>,
    /// Whether it is the made-up board the service shows without hardware.
    pub(crate) simulator: bool,
}

/// The names the window's inventory knows: the drives' models and the
/// interfaces' adapters, by prefix (`KnownNames`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct KnownNames {
    pub(crate) drives: BTreeMap<String, String>,
    pub(crate) interfaces: BTreeMap<String, String>,
}

/// The names of the drives and the interfaces the window last asked for
/// (`known_names`): a drive by its model, an interface by its adapter, else
/// by its name, else by its number.
pub(crate) fn known_names(
    drives: &[DriveInfo],
    interfaces: &[NetworkInfo],
    words: &dyn Words,
) -> KnownNames {
    KnownNames {
        drives: drives
            .iter()
            .map(|drive| {
                let model = drive.model.trim();
                let name = if model.is_empty() {
                    words.drive_title(drive.number)
                } else {
                    model.to_owned()
                };
                (drive.prefix.clone(), name)
            })
            .collect(),
        interfaces: interfaces
            .iter()
            .map(|found| {
                let adapter = found.adapter.trim();
                let name = found.name.trim();
                let named = if !adapter.is_empty() {
                    adapter.to_owned()
                } else if !name.is_empty() {
                    name.to_owned()
                } else {
                    words.interface_title(found.number)
                };
                (found.prefix.clone(), named)
            })
            .collect(),
    }
}

/// The sentence behind an output's writing mark (`writing_why`) - and for a
/// Kraken X whose firmware is not the one that is written, with the version
/// the cooler reported, where `system.info` lists the cooler (ADR-0288).
pub(crate) fn writing_reason(
    control: &ControlInfo,
    usb: &[UsbDevice],
    words: &dyn Words,
) -> String {
    let code = control.writing.as_deref();
    if code == Some("firmware") {
        let device = usb.iter().find(|device| {
            device.prefix.as_deref().is_some_and(|prefix| {
                control
                    .id
                    .strip_prefix(prefix)
                    .is_some_and(|rest| rest.starts_with('/'))
            })
        });
        if let Some(device) = device {
            return words.writing_why_firmware(device.firmware.as_deref());
        }
    }
    words.writing_why(code, Some(&control.id)).to_owned()
}

/// The prefixes `system.info` names: the chips', the adapters', the USB
/// devices'.
pub(crate) fn named_prefixes(info: Option<&SystemInfo>) -> Vec<String> {
    let Some(info) = info else {
        return Vec::new();
    };
    info.chips
        .iter()
        .map(|chip| chip.prefix.clone())
        .chain(info.graphics.iter().map(|adapter| adapter.prefix.clone()))
        .chain(info.usb.iter().filter_map(|device| device.prefix.clone()))
        .collect()
}

/// The device an identifier belongs to: a named prefix where one fits, a
/// USB device by its first three segments, and otherwise the first two.
pub(crate) fn device_of(id: &str, named: &[String]) -> String {
    let prefix = named
        .iter()
        .find(|candidate| id == candidate.as_str() || id.starts_with(&format!("{candidate}/")));
    if let Some(prefix) = prefix {
        return prefix.clone();
    }
    let segments = if id.starts_with("hid/") { 3 } else { 2 };
    id.split('/').take(segments).collect::<Vec<_>>().join("/")
}

/// The word for a device's class, where its prefix says one.
pub(crate) fn class_of(prefix: &str, words: &dyn Words) -> Option<&'static str> {
    let class = prefix.split('/').next().unwrap_or_default();
    match class {
        "cpu" => Some(words.processor()),
        "gpu" => Some(words.graphics()),
        // The page's word and not the kind `data`'s "Speicher" (decided on
        // 2026-10-24).
        "memory" => Some(words.main_memory()),
        "storage" => Some(words.drives()),
        "network" => Some(words.network()),
        "hid" => Some(words.usb_device()),
        "ec" => Some(words.embedded_controller()),
        "acpi" => Some(words.notebook_firmware()),
        "ext" => Some(words.external_program()),
        "battery" => Some(words.battery()),
        _ => None,
    }
}

/// What a device is called.
pub(crate) fn device_name(
    prefix: &str,
    info: Option<&SystemInfo>,
    known: &KnownNames,
    words: &dyn Words,
) -> DeviceName {
    let chip = info.and_then(|info| info.chips.iter().find(|chip| chip.prefix == prefix));
    let simulator = chip.is_none() && prefix.starts_with("mock/");
    let processor = info
        .and_then(|info| info.processor.as_ref())
        .map(|processor| device_of(&processor.sensor, &named_prefixes(info)));
    let given = if processor.as_deref() == Some(prefix) {
        info.and_then(|info| info.processor.as_ref())
            .map(|processor| processor.brand.clone())
    } else {
        info.and_then(|info| {
            info.graphics
                .iter()
                .find(|adapter| adapter.prefix == prefix)
                .map(|adapter| adapter.name.clone())
                .or_else(|| {
                    info.usb
                        .iter()
                        .find(|device| device.prefix.as_deref() == Some(prefix))
                        .map(|device| device.name.clone())
                })
        })
        .or_else(|| known.drives.get(prefix).cloned())
        .or_else(|| known.interfaces.get(prefix).cloned())
    };
    let name = chip.map(|chip| chip.model.clone()).or_else(|| {
        if simulator {
            Some(words.simulator().to_owned())
        } else {
            given
        }
    });
    let word = if name.is_none() {
        class_of(prefix, words)
    } else {
        None
    };
    DeviceName {
        prefix: prefix.to_owned(),
        title: name.unwrap_or_else(|| word.unwrap_or(prefix).to_owned()),
        detail: word.map(|_| prefix.to_owned()),
        chip: chip.cloned(),
        simulator,
    }
}

/// Names the device of any identifier the same way: the prefixes
/// `system.info` names are read once.
pub(crate) struct Naming<'a> {
    info: Option<&'a SystemInfo>,
    known: KnownNames,
    named: Vec<String>,
    words: &'a dyn Words,
}

impl<'a> Naming<'a> {
    /// The naming of this machine's devices.
    pub(crate) fn new(
        info: Option<&'a SystemInfo>,
        known: KnownNames,
        words: &'a dyn Words,
    ) -> Self {
        Self {
            info,
            known,
            named: named_prefixes(info),
            words,
        }
    }

    /// The device of an identifier, named.
    pub(crate) fn of(&self, id: &str) -> DeviceName {
        device_name(
            &device_of(id, &self.named),
            self.info,
            &self.known,
            self.words,
        )
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    fn info(extra: &serde_json::Value) -> SystemInfo {
        let mut base = json!({
            "service": "0.1.0",
            "protocol": 1,
            "driver": { "usable": true },
            "chips": [],
            "warnings": [],
        });
        if let (Some(base), Some(extra)) = (base.as_object_mut(), extra.as_object()) {
            base.extend(extra.clone());
        }
        serde_json::from_value(base).expect("a description")
    }

    #[test]
    fn a_named_prefix_wins_over_the_first_two_segments() {
        assert_eq!(
            device_of("lpc/nct6779d/temp/1", &["lpc/nct6779d".to_owned()]),
            "lpc/nct6779d"
        );
        assert_eq!(device_of("cpu/0/temp/package", &[]), "cpu/0");
    }

    #[test]
    fn a_class_is_named_where_its_prefix_says_one() {
        let speech = speech();
        assert_eq!(class_of("cpu/0", &*speech), Some("Prozessor"));
        assert_eq!(class_of("mock/board", &*speech), None);
    }

    /// ADR-0182: a USB device the service reads names its prefix and itself.
    #[test]
    fn a_usb_device_is_named_by_the_service_or_by_its_class() {
        let speech = speech();
        let info = info(&json!({
            "usb": [
                { "name": "NZXT Kraken X", "prefix": "hid/kraken-x/0", "vendor_id": 7793, "product_id": 5902 },
                { "name": "NZXT GRID+ V3", "absent": "not_read", "vendor_id": 7793, "product_id": 5905 },
            ],
        }));
        let named = Naming::new(Some(&info), KnownNames::default(), &*speech);
        let kraken = named.of("hid/kraken-x/0/temp/liquid");
        assert_eq!(kraken.prefix, "hid/kraken-x/0");
        assert_eq!(kraken.title, "NZXT Kraken X");
        assert_eq!(kraken.detail, None);
        let unknown = named.of("hid/octo/0/fan/0");
        assert_eq!(unknown.title, "USB-Gerät");
        assert_eq!(unknown.detail.as_deref(), Some("hid/octo/0"));
        assert_eq!(named.of("hid/octo/1/fan/0").prefix, "hid/octo/1");
        assert_eq!(class_of("hid/octo/0", &*speech), Some("USB-Gerät"));
    }

    /// Decided on 2026-10-24: the memory is "Arbeitsspeicher", the side
    /// bar's word for its page.
    #[test]
    fn the_memory_goes_by_the_word_of_its_page_with_its_prefix() {
        let speech = speech();
        let info = info(&json!({}));
        let named = Naming::new(Some(&info), KnownNames::default(), &*speech);
        assert_eq!(class_of("memory/0", &*speech), Some("Arbeitsspeicher"));
        let memory = named.of("memory/0/data/used");
        assert_eq!(
            (memory.title.as_str(), memory.detail.as_deref()),
            ("Arbeitsspeicher", Some("memory/0"))
        );
        let module = named.of("memory/dimm-0/temp/module");
        assert_eq!(
            (module.title.as_str(), module.detail.as_deref()),
            ("Arbeitsspeicher", Some("memory/dimm-0"))
        );
    }

    fn inventory() -> (Vec<DriveInfo>, Vec<NetworkInfo>) {
        let drive = |prefix: &str, model: &str, number: u32| -> DriveInfo {
            serde_json::from_value(json!({
                "prefix": prefix, "number": number, "model": model, "bus": "nvme",
                "removable": false,
            }))
            .expect("a drive")
        };
        let interface = |prefix: &str, adapter: &str, name: &str, number: u32| -> NetworkInfo {
            serde_json::from_value(json!({
                "prefix": prefix, "number": number, "name": name, "adapter": adapter,
                "medium": "ethernet", "connected": true,
            }))
            .expect("an interface")
        };
        (
            vec![
                drive("storage/0", "  Samsung SSD 830  ", 0),
                drive("storage/1", " ", 1),
            ],
            vec![
                interface("network/0", "Intel(R) Ethernet I219-V", "Ethernet", 0),
                interface("network/1", "", "WLAN", 1),
                interface("network/2", "", "", 2),
            ],
        )
    }

    /// Until 2026-10-24 a drive was "Datenträger storage/0".
    #[test]
    fn a_drive_goes_by_its_model_and_an_interface_by_its_adapter() {
        let speech = speech();
        let (drives, interfaces) = inventory();
        let known = known_names(&drives, &interfaces, &*speech);
        assert_eq!(
            known.drives.into_iter().collect::<Vec<_>>(),
            [
                ("storage/0".to_owned(), "Samsung SSD 830".to_owned()),
                ("storage/1".to_owned(), "Datenträger 1".to_owned()),
            ]
        );
        assert_eq!(
            known.interfaces.into_iter().collect::<Vec<_>>(),
            [
                (
                    "network/0".to_owned(),
                    "Intel(R) Ethernet I219-V".to_owned()
                ),
                ("network/1".to_owned(), "WLAN".to_owned()),
                ("network/2".to_owned(), "Netzwerkverbindung 2".to_owned()),
            ]
        );
    }

    #[test]
    fn the_known_devices_take_their_names_and_no_class_word() {
        let speech = speech();
        let (drives, interfaces) = inventory();
        let info = info(&json!({}));
        let named = Naming::new(
            Some(&info),
            known_names(&drives, &interfaces, &*speech),
            &*speech,
        );
        let drive = named.of("storage/0/temp/composite");
        assert_eq!(
            (drive.title.as_str(), drive.detail),
            ("Samsung SSD 830", None)
        );
        let interface = named.of("network/0/throughput/in");
        assert_eq!(
            (interface.title.as_str(), interface.detail),
            ("Intel(R) Ethernet I219-V", None)
        );
        // A drive the answer does not hold keeps the class word and its
        // prefix.
        let later = named.of("storage/5/temp/composite");
        assert_eq!(
            (later.title.as_str(), later.detail.as_deref()),
            ("Datenträger", Some("storage/5"))
        );
    }

    /// "is the word where nothing names it, and its readings' source"
    /// (ADR-0186).
    #[test]
    fn a_battery_is_the_word_where_nothing_names_it_and_its_readings_source() {
        let speech = speech();
        assert_eq!(speech.battery(), "Akku");
        assert_eq!(class_of("battery/0", &*speech), Some("Akku"));
        assert_eq!(
            speech.sensor_source("battery/0/level/charge"),
            "Akku über Windows"
        );
        let info = info(&json!({
            "batteries": [{
                "prefix": "battery/0", "relative": false, "state": "idle",
                "on_mains": true, "critical": false,
            }],
        }));
        let name = device_name("battery/0", Some(&info), &KnownNames::default(), &*speech);
        assert_eq!(name.title, "Akku");
    }

    /// "is the word as well where the firmware gives it a name, with its
    /// prefix beside it": the notebook's `BatteryDeviceName` is a part code
    /// (decided on 2026-10-22).
    #[test]
    fn a_battery_is_the_word_as_well_where_the_firmware_names_it_with_its_prefix_beside_it() {
        let speech = speech();
        let info = info(&json!({
            "batteries": [{
                "prefix": "battery/0", "name": "B123456", "relative": false,
                "state": "idle", "on_mains": true, "critical": false,
            }],
        }));
        let name = device_name("battery/0", Some(&info), &KnownNames::default(), &*speech);
        assert_eq!(
            (name.title.as_str(), name.detail.as_deref()),
            ("Akku", Some("battery/0"))
        );
    }
}
