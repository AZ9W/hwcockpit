// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the emergency rules watch on this machine, and what they do not
//! (NF-014, ADR-0253): the card of the info page (`pages/info/watched.rs`)
//! and the panel of the setup's first step (`pages/setup_wizard/hardware.rs`)
//! say the same, from [`parts`].
//!
//! Read off what the service knows, and nothing guessed: the processor's
//! rule (`emergency` of `system.info`), the graphics it reads (`graphics`),
//! the graphics cards' and the drives' own rules (`emergency_devices`), and
//! the layout, which holds a temperature only where it is read. So:
//!
//! - **watched** is the processor with its rule's entry, the graphics in the
//!   processor through that rule, and every card and drive whose own rule
//!   has a temperature in the layout, with that rule's entry;
//! - **not watched** is the processor without a rule - nothing is taken
//!   over then (ADR-0020) -, a card or a drive whose temperature is not
//!   read, and, in one sentence under the list (`watched_foot`), everything
//!   the service names no rule for: the voltage regulators, the chipset, the
//!   memory, the case. A temperature of the board or of a memory module is
//!   read, and no rule watches it: a curve on it protects only as far as the
//!   curve goes;
//! - **not listed at all** is a drive whose medium can be taken out - a card
//!   reader, a USB stick -: the service gives it no rule (`for_drive` in
//!   `crates/hwcockpitd/src/emergency.rs`, decided on 2026-11-21), and a drive
//!   is listed by its rule.
//!
//! Nothing before the service has described the machine.

use hwcockpit_ipc::{SensorInfo, SystemInfo};

use crate::words::Words;
use crate::words::locale::Places;

/// How one part of the machine stands to the emergency rules.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Guard {
    /// A rule watches it from this temperature, in degrees Celsius: the
    /// processor's, or the part's own.
    Rule(f32),
    /// The graphics in a processor: the processor's rule stands for them.
    WithProcessor,
    /// It has a rule, and its temperature is not read: the rule watches
    /// nothing until it is.
    NoReading,
    /// The processor without a rule.
    NoRule,
}

impl Guard {
    /// Whether a rule watches it.
    pub(crate) fn watched(self) -> bool {
        matches!(self, Self::Rule(_) | Self::WithProcessor)
    }
}

/// One part of the machine, as the list names it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Part {
    /// What it is called: the processor as it names itself, a card as the
    /// device manager names it, a drive as it names itself.
    pub(crate) name: String,
    /// How it stands.
    pub(crate) guard: Guard,
}

/// The parts of this machine and how each stands to the emergency rules:
/// the processor first, then the graphics in their order, then the drives.
/// `processor` names the processor where it says no name of its own.
pub(crate) fn parts(
    info: Option<&SystemInfo>,
    sensors: &[SensorInfo],
    processor: &str,
) -> Vec<Part> {
    let Some(info) = info else {
        return Vec::new();
    };
    let read = |source: &str| sensors.iter().any(|sensor| sensor.id == source);
    let armed = info.emergency.as_ref();
    let mut parts = vec![Part {
        name: info
            .processor
            .as_ref()
            .map(|processor| processor.brand.trim())
            .filter(|brand| !brand.is_empty())
            .unwrap_or(processor)
            .to_owned(),
        guard: armed.map_or(Guard::NoRule, |rule| Guard::Rule(rule.enter_celsius)),
    }];
    for graphics in &info.graphics {
        let guard =
            if graphics.integrated {
                if armed.is_some() {
                    Guard::WithProcessor
                } else {
                    Guard::NoRule
                }
            } else {
                match info.emergency_devices.iter().find(|rule| {
                    graphics.sensors.temperature.as_deref() == Some(rule.source.as_str())
                }) {
                    Some(rule) if read(&rule.source) => Guard::Rule(rule.enter_celsius),
                    _ => Guard::NoReading,
                }
            };
        parts.push(Part {
            name: graphics.name.clone(),
            guard,
        });
    }
    for rule in info
        .emergency_devices
        .iter()
        .filter(|rule| rule.device != "graphics")
    {
        parts.push(Part {
            name: if rule.name.trim().is_empty() {
                rule.source.clone()
            } else {
                rule.name.clone()
            },
            guard: if read(&rule.source) {
                Guard::Rule(rule.enter_celsius)
            } else {
                Guard::NoReading
            },
        });
    }
    parts
}

/// What the list says beside a part.
pub(crate) fn said(guard: Guard, words: &dyn Words) -> String {
    match guard {
        Guard::Rule(entry) => words.watched_entry(
            &words
                .locale()
                .temperature(f64::from(entry), Places::default()),
        ),
        Guard::WithProcessor => words.watched_with_processor().to_owned(),
        Guard::NoReading => words.watched_no_reading().to_owned(),
        Guard::NoRule => words.watched_no_rule().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn sensor(id: &str) -> SensorInfo {
        SensorInfo {
            wiring: None,
            id: id.to_owned(),
            trust: None,
            kind: "temperature".to_owned(),
            name: id.to_owned(),
        }
    }

    /// A machine with a processor's rule, the graphics in the processor, a
    /// card and two drives - the second asleep, its temperature not read.
    fn info(armed: bool) -> SystemInfo {
        let mut info = json!({
            "service": "0.1.0", "protocol": hwcockpit_ipc::PROTOCOL_VERSION,
            "driver": { "usable": true }, "chips": [], "warnings": [],
            "processor": { "vendor": "intel", "brand": "Intel Core i7-3770K",
                "family": 6, "model": 58, "sensor": "cpu/0/temp/package",
                "reading": "package",
                "module": { "name": "IntelMSR", "release": "PawnIO.Modules 0.2.3" } },
            "graphics": [
                { "vendor": "intel", "name": "Intel HD Graphics 4000", "integrated": true,
                  "prefix": "gpu/intel/0", "sensors": { "engines": [] } },
                { "vendor": "nvidia", "name": "NVIDIA GeForce GTX 1650", "integrated": false,
                  "prefix": "gpu/nvidia/0",
                  "sensors": { "engines": [], "temperature": "gpu/nvidia/0/temp/core" } }
            ],
            "emergency_devices": [
                { "source": "gpu/nvidia/0/temp/core", "device": "graphics",
                  "name": "NVIDIA GeForce GTX 1650", "enter_celsius": 83.0,
                  "exit_celsius": 73.0, "hold_s": 10.0, "basis": "throttle" },
                { "source": "storage/0/temp/composite", "device": "solid_state",
                  "name": "Samsung SSD 970", "enter_celsius": 80.0,
                  "exit_celsius": 70.0, "hold_s": 10.0, "basis": "warning" },
                { "source": "storage/1/temp/composite", "device": "hard_disk",
                  "name": "WDC WD40EFRX", "enter_celsius": 55.0,
                  "exit_celsius": 45.0, "hold_s": 10.0, "basis": "assumed" }
            ]
        });
        if armed {
            info["emergency"] = json!({ "sources": ["cpu/0/temp/package"],
                "enter_celsius": 95.0, "exit_celsius": 85.0, "hold_s": 10.0,
                "basis": "throttle" });
        }
        serde_json::from_value(info).expect("an info")
    }

    fn layout() -> Vec<SensorInfo> {
        vec![
            sensor("cpu/0/temp/package"),
            sensor("gpu/nvidia/0/temp/core"),
            sensor("storage/0/temp/composite"),
        ]
    }

    /// NF-014: the processor with its entry, the graphics in it through its
    /// rule, the card and the drive that are read with their own entries,
    /// and the drive whose temperature is not read as not watched.
    #[test]
    fn says_what_is_watched_and_what_is_not() {
        let found = parts(Some(&info(true)), &layout(), "Prozessor");
        let guards: Vec<(&str, Guard)> = found
            .iter()
            .map(|part| (part.name.as_str(), part.guard))
            .collect();
        assert_eq!(
            guards,
            [
                ("Intel Core i7-3770K", Guard::Rule(95.0)),
                ("Intel HD Graphics 4000", Guard::WithProcessor),
                ("NVIDIA GeForce GTX 1650", Guard::Rule(83.0)),
                ("Samsung SSD 970", Guard::Rule(80.0)),
                ("WDC WD40EFRX", Guard::NoReading),
            ]
        );
        assert!(!Guard::NoReading.watched());
        assert!(Guard::WithProcessor.watched());
    }

    /// Without the processor's rule nothing is watched by it, the graphics in
    /// it included - and nothing is said before the machine is described.
    #[test]
    fn without_the_processor_s_rule_it_says_so() {
        let found = parts(Some(&info(false)), &layout(), "Prozessor");
        assert_eq!(found[0].guard, Guard::NoRule);
        assert_eq!(found[1].guard, Guard::NoRule);
        assert_eq!(parts(None, &layout(), "Prozessor"), Vec::new());
    }

    /// The words beside a part, in both languages.
    #[test]
    fn says_it_in_both_languages() {
        let de = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let en = Speech::new(Locale::restore(Some("en"), None, "en-GB"));
        assert_eq!(said(Guard::Rule(83.0), &*de), "Notfallregel ab 83 °C");
        assert_eq!(said(Guard::Rule(83.0), &*en), "emergency rule from 83 °C");
        assert_eq!(
            said(Guard::NoReading, &*de),
            "ohne Messwert – keine Notfallregel überwacht es"
        );
        assert_eq!(
            said(Guard::NoReading, &*en),
            "no reading – no emergency rule watches it"
        );
        assert_eq!(
            said(Guard::WithProcessor, &*de),
            "über die Notfallregel des Prozessors"
        );
        assert!(de.watched_foot().contains("Spannungswandler"));
        assert!(en.watched_foot().contains("voltage regulators"));
    }
}
