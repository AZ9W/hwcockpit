// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the info page is drawn from (ADR-0095).
//!
//! Three small reckonings, each about saying something true rather than
//! something tidy:
//!
//! - **Which modules are in the driver**, gathered from the devices that name
//!   one ([`modules_of`]): the service sends a module per device, and the
//!   same module serves several of them.
//! - **How a module got there** ([`Provenance`]): an embedded blob is checked
//!   against a digest pinned in the build; a file that replaced one has no
//!   pinned digest, and the SHA-256 beside it is a record and not a verdict.
//! - **Whether the versions agree** ([`versions_of`]).
//!
//! And the rows of the card "Windows" (ADR-0210, [`windows_rows`]). Nothing
//! here asks anybody; `parts.rs` makes the rows of the list out of them.

use hwcockpit_ipc::{SystemInfo, WindowsInfo};

use crate::words::Words;

/// One row of the card "Windows": what it is, and what it says
/// (`WindowsRow`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WindowsRow {
    pub(crate) label: &'static str,
    pub(crate) value: String,
}

/// The rows of the card "Windows", as the service said them:
/// the name with its update and build, the firmware, the two settings a
/// kernel driver depends on and the blocklist, and how long Windows has run -
/// reckoned from when it started, `now` in seconds since 1970, and left out
/// where the service did not say when.
pub(crate) fn windows_rows(windows: &WindowsInfo, now: u64, words: &dyn Words) -> Vec<WindowsRow> {
    let update = windows
        .display_version
        .as_deref()
        .filter(|update| !update.is_empty())
        .map_or_else(String::new, |update| format!(" {update}"));
    let revision = windows
        .revision
        .map_or_else(String::new, |revision| format!(".{revision}"));
    let mut rows = vec![
        WindowsRow {
            label: words.info_windows_version(),
            value: format!(
                "{}{update}, Build {}{revision}",
                windows.name, windows.build
            ),
        },
        WindowsRow {
            label: words.info_windows_firmware(),
            value: words.windows_firmware(&windows.firmware).to_owned(),
        },
        WindowsRow {
            label: words.info_windows_secure_boot(),
            value: words.windows_switch(windows.secure_boot).to_owned(),
        },
        WindowsRow {
            label: words.info_windows_integrity(),
            value: words.windows_switch(windows.memory_integrity).to_owned(),
        },
        WindowsRow {
            label: words.info_windows_blocklist(),
            value: words.windows_switch(windows.driver_blocklist).to_owned(),
        },
    ];
    if let Some(booted) = windows.booted.filter(|booted| now >= *booted) {
        rows.push(WindowsRow {
            label: words.info_windows_up(),
            value: words.windows_up(now - booted),
        });
    }
    rows
}

/// The rows as text, for "Windows-Angaben kopieren": the card's name, then
/// one row to a line.
pub(crate) fn windows_report(rows: &[WindowsRow], words: &dyn Words) -> String {
    std::iter::once(words.info_windows().to_owned())
        .chain(
            rows.iter()
                .map(|row| format!("{}: {}", row.label, row.value)),
        )
        .collect::<Vec<_>>()
        .join("\n")
}

/// How a module came to be in the driver (`Provenance`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Provenance {
    Embedded,
    Replaced,
}

/// One PawnIO module, once, however many devices read through it (`Module`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Module {
    /// Its name in the release, which is what the list is keyed by.
    pub(crate) name: String,
    /// The PawnIO.Modules release the embedded blob comes from.
    pub(crate) release: String,
    pub(crate) provenance: Provenance,
    /// The file that replaced it, where one did.
    pub(crate) file: Option<String>,
    /// The digest of the bytes that were loaded, where there is one: only a
    /// replacement carries it, and then it records rather than verifies.
    pub(crate) sha256: Option<String>,
}

/// Every module the driver is running, once each: in the order
/// the devices name them - the processor first, then the adapters -, a
/// module named by two devices keeping the place of the first.
pub(crate) fn modules_of(info: Option<&SystemInfo>) -> Vec<Module> {
    let Some(info) = info else {
        return Vec::new();
    };
    let named = info
        .processor
        .iter()
        .map(|processor| &processor.module)
        .chain(
            info.graphics
                .iter()
                .filter_map(|adapter| adapter.power_module.as_ref()),
        );
    let mut modules: Vec<Module> = Vec::new();
    for module in named {
        if modules.iter().any(|seen| seen.name == module.name) {
            continue;
        }
        modules.push(Module {
            name: module.name.clone(),
            release: module.release.clone(),
            provenance: if module.file.is_some() {
                Provenance::Replaced
            } else {
                Provenance::Embedded
            },
            file: module.file.clone(),
            sha256: module.sha256.clone(),
        });
    }
    modules
}

/// What the page says about the three versions it knows (`Versions`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Versions {
    pub(crate) window: String,
    pub(crate) service: String,
    pub(crate) protocol: u32,
    /// Whether the window and the service are the same version: they need
    /// not be - the protocol is what has to match (ADR-0086) -, but a
    /// machine where they differ is one where somebody updated one half.
    pub(crate) matched: bool,
}

/// The three versions, and whether two of them are the same;
/// nothing before the service has answered.
pub(crate) fn versions_of(window: &str, info: Option<&SystemInfo>) -> Option<Versions> {
    let info = info?;
    Some(Versions {
        window: window.to_owned(),
        service: info.service.clone(),
        protocol: info.protocol,
        matched: window == info.service,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    //! What the info page is drawn from.

    use serde_json::{Value, json};

    use super::*;
    use crate::words::Speech;

    /// The English catalogue.
    pub(crate) fn english() -> Speech {
        Speech::new(crate::words::locale::Locale::restore(
            Some("en"),
            None,
            "de-DE",
        ))
    }

    /// What the service says about itself, with the parts a case names laid
    /// over it.
    pub(crate) fn info_with(parts: &Value) -> SystemInfo {
        let mut info = json!({
            "service": "0.1.0",
            "protocol": 1,
            "driver": { "usable": true },
            "chips": [],
            "warnings": [],
        });
        if let (Some(info), Some(parts)) = (info.as_object_mut(), parts.as_object()) {
            for (key, value) in parts {
                if value.is_null() {
                    info.remove(key);
                } else {
                    info.insert(key.clone(), value.clone());
                }
            }
        }
        // What a case leaves out of a device and the protocol asks for.
        if let Some(processor) = info.get_mut("processor") {
            fill(
                processor,
                &json!({
                    "vendor": "intel", "brand": "Made-up CPU", "family": 6, "model": 0,
                    "sensor": "cpu/0/temp/package", "reading": "package",
                }),
            );
        }
        if let Some(Value::Array(adapters)) = info.get_mut("graphics") {
            for adapter in adapters {
                fill(
                    adapter,
                    &json!({
                        "vendor": "intel", "name": "Made-up GPU", "integrated": true,
                        "prefix": "gpu/intel/0", "sensors": { "engines": [] },
                    }),
                );
            }
        }
        serde_json::from_value(info).expect("a description")
    }

    /// Puts into `target` what of `defaults` it does not hold.
    fn fill(target: &mut Value, defaults: &Value) {
        if let (Some(target), Some(defaults)) = (target.as_object_mut(), defaults.as_object()) {
            for (key, value) in defaults {
                target.entry(key.clone()).or_insert_with(|| value.clone());
            }
        }
    }

    /// A module as the service names one.
    fn module(name: &str) -> Value {
        json!({ "name": name, "release": "PawnIO.Modules 1.4.0" })
    }

    #[test]
    fn which_modules_the_driver_is_running() {
        assert_eq!(modules_of(None), []);
        // Three devices, one module: named once.
        let info = info_with(&json!({
            "processor": { "module": module("IntelMSR") },
            "graphics": [{ "power_module": module("IntelMSR") }, { "power_module": module("IntelMSR") }],
        }));
        let names: Vec<String> = modules_of(Some(&info))
            .into_iter()
            .map(|module| module.name)
            .collect();
        assert_eq!(names, ["IntelMSR"]);
        // In the order the devices name them.
        let info = info_with(&json!({
            "processor": { "module": module("IntelMSR") },
            "graphics": [{ "power_module": module("LpcIO") }],
        }));
        let names: Vec<String> = modules_of(Some(&info))
            .into_iter()
            .map(|module| module.name)
            .collect();
        assert_eq!(names, ["IntelMSR", "LpcIO"]);
    }

    #[test]
    fn an_embedded_blob_carries_no_digest_and_a_replacement_keeps_what_went_in() {
        let info = info_with(&json!({ "processor": { "module": module("IntelMSR") } }));
        let embedded = &modules_of(Some(&info))[0];
        assert_eq!(embedded.provenance, Provenance::Embedded);
        assert_eq!(
            (embedded.file.as_deref(), embedded.sha256.as_deref()),
            (None, None)
        );

        let info = info_with(&json!({ "processor": { "module": {
            "name": "IntelMSR", "release": "PawnIO.Modules 1.4.0",
            "file": r"C:\Tools\IntelMSR.bin", "sha256": "9f2c...",
        } } }));
        let replaced = &modules_of(Some(&info))[0];
        assert_eq!(replaced.provenance, Provenance::Replaced);
        assert_eq!(replaced.file.as_deref(), Some(r"C:\Tools\IntelMSR.bin"));
        assert_eq!(replaced.sha256.as_deref(), Some("9f2c..."));

        // A file names itself a replacement; the digest is extra.
        let info = info_with(&json!({ "processor": { "module": {
            "name": "IntelMSR", "release": "PawnIO.Modules 1.4.0", "file": r"C:\Tools\IntelMSR.bin",
        } } }));
        assert_eq!(modules_of(Some(&info))[0].provenance, Provenance::Replaced);
    }

    #[test]
    fn the_three_versions() {
        assert_eq!(versions_of("0.1.0", None), None);
        let info = info_with(&json!({}));
        let said = versions_of("0.1.0", Some(&info)).expect("versions");
        assert!(said.matched);
        assert_eq!(said.protocol, 1);
        assert!(!versions_of("0.2.0", Some(&info)).expect("versions").matched);
    }

    fn windows(parts: &Value) -> WindowsInfo {
        let mut windows = json!({
            "name": "Windows 11 Pro",
            "display_version": "24H2",
            "version": "10.0.26100",
            "build": 26100,
            "revision": 6899,
            "firmware": "uefi",
            "secure_boot": true,
            "memory_integrity": false,
            "booted": 1_000_000,
        });
        if let (Some(windows), Some(parts)) = (windows.as_object_mut(), parts.as_object()) {
            for (key, value) in parts {
                windows.insert(key.clone(), value.clone());
            }
        }
        serde_json::from_value(windows).expect("a Windows")
    }

    fn rows(rows: &[WindowsRow]) -> Vec<(&str, &str)> {
        rows.iter()
            .map(|row| (row.label, row.value.as_str()))
            .collect()
    }

    #[test]
    fn the_card_windows_names_the_version_the_firmware_the_switches_and_how_long() {
        let de = Speech::default();
        assert_eq!(
            rows(&windows_rows(
                &windows(&json!({})),
                1_000_000 + 3 * 86_400 + 4 * 3600,
                &*de
            )),
            [
                ("Version", "Windows 11 Pro 24H2, Build 26100.6899"),
                ("Firmware", "UEFI"),
                ("Secure Boot", "an"),
                ("Speicherintegrität", "aus"),
                ("Sperrliste anfälliger Treiber", "keine Angabe"),
                ("Läuft seit", "3 T 4 h"),
            ]
        );
        // What the service did not say is left out.
        let bare: WindowsInfo = serde_json::from_value(json!({
            "name": "Windows 11", "version": "10.0.22631", "build": 22631, "firmware": "unknown",
        }))
        .expect("a Windows");
        let said = windows_rows(&bare, 5, &*de);
        assert_eq!(said[0].value, "Windows 11, Build 22631");
        assert!(said.iter().all(|row| row.label != "Läuft seit"));
        assert_eq!(said[1].value, "unbekannt");
        // Copied as lines, under the card's name.
        assert_eq!(
            windows_report(
                &[WindowsRow {
                    label: "Firmware",
                    value: "UEFI".to_owned()
                }],
                &*de
            ),
            "Windows\nFirmware: UEFI"
        );
    }

    /// The Windows the service runs on, in
    /// English, a row to a line.
    #[test]
    fn the_card_windows_is_copied_in_english() {
        let en = english();
        let started = windows(&json!({ "driver_blocklist": null }));
        let now = 1_000_000 + 3 * 86_400 + 4 * 3600;
        assert_eq!(
            windows_report(&windows_rows(&started, now, &*en), &*en),
            [
                "Windows",
                "Version: Windows 11 Pro 24H2, Build 26100.6899",
                "Firmware: UEFI",
                "Secure Boot: on",
                "Memory integrity: off",
                "Vulnerable driver blocklist: not said",
                "Running for: 3 d 4 h",
            ]
            .join("\n")
        );
    }
}
