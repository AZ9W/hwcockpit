// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The list behind the sensor picker. The
//! temperatures grouped by the device they belong to, narrowed by what was
//! typed, and the one rule that marks a reading as implausible.

use hwcockpit_ipc::SensorInfo;

use crate::devices::DeviceName;
use crate::shell::palette::{fold, parse};

/// At or above this, a temperature on a mainboard chip's input is taken for
/// an input with nothing connected to it (`IMPLAUSIBLE_CELSIUS`): the
/// unconnected inputs of the test machine's board read 104 to 112 °C at
/// idle while the connected ones read 42 to 46.5 °C
/// (`docs/04-design/curve-editor.md`, section 10).
pub(crate) const IMPLAUSIBLE_CELSIUS: f64 = 100.0;

/// Whether a reading cannot be a real temperature on that input
/// (`implausible`): only a mainboard chip's input, and not the ones the
/// chip fills with the processor's own temperature - PECI and SB-TSI. A
/// mark, never a refusal.
pub(crate) fn implausible(sensor: &SensorInfo, celsius: Option<f64>) -> bool {
    let name = sensor.name.to_lowercase();
    celsius.is_some_and(|celsius| celsius >= IMPLAUSIBLE_CELSIUS)
        && sensor.id.starts_with("lpc/")
        && !name.contains("peci")
        && !name.contains("tsi")
}

/// One group of the list: a device, or the custom sensors (`PickGroup`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PickGroup {
    pub(crate) key: String,
    /// The heading: the device's name, or the custom sensors' word.
    pub(crate) title: String,
    /// The device's prefix, where its title is only a class word.
    pub(crate) detail: Option<String>,
    /// Whether these are the custom sensors (ADR-0022).
    pub(crate) custom: bool,
    pub(crate) sensors: Vec<SensorInfo>,
}

/// The sensors, grouped: one group per device in the order the
/// layout first names it, then the custom sensors under `custom_title`.
pub(crate) fn groups_of(
    sensors: &[SensorInfo],
    device: &dyn Fn(&str) -> DeviceName,
    custom_title: &str,
) -> Vec<PickGroup> {
    let mut groups: Vec<PickGroup> = Vec::new();
    let mut custom = Vec::new();
    for sensor in sensors {
        if hwcockpit_config::is_custom(&sensor.id) {
            custom.push(sensor.clone());
            continue;
        }
        let named = device(&sensor.id);
        if let Some(group) = groups.iter_mut().find(|each| each.key == named.prefix) {
            group.sensors.push(sensor.clone());
        } else {
            groups.push(PickGroup {
                key: named.prefix,
                title: named.title,
                detail: named.detail,
                custom: false,
                sensors: vec![sensor.clone()],
            });
        }
    }
    if !custom.is_empty() {
        groups.push(PickGroup {
            key: "custom".to_owned(),
            title: custom_title.to_owned(),
            detail: None,
            custom: true,
            sensors: custom,
        });
    }
    groups
}

/// The groups holding only the sensors that answer what was typed
/// (`narrowed`): the palette's search, every word found, folded, in any
/// order, in the sensor's name, its identifier or its device's name; a
/// group left with nothing goes.
pub(crate) fn narrowed(groups: &[PickGroup], query: &str) -> Vec<PickGroup> {
    let terms = parse(query).terms;
    if terms.is_empty() {
        return groups.to_vec();
    }
    groups
        .iter()
        .map(|group| {
            let around = format!("{} {}", group.title, group.detail.as_deref().unwrap_or(""));
            PickGroup {
                sensors: group
                    .sensors
                    .iter()
                    .filter(|sensor| {
                        let haystack = fold(&format!("{} {} {around}", sensor.name, sensor.id));
                        terms.iter().all(|term| haystack.contains(term.as_str()))
                    })
                    .cloned()
                    .collect(),
                ..group.clone()
            }
        })
        .filter(|group| !group.sensors.is_empty())
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::devices::{KnownNames, Naming};
    use crate::words::Speech;
    use crate::words::locale::Locale;

    pub(crate) fn a_sensor(id: &str, name: &str) -> SensorInfo {
        SensorInfo {
            id: id.to_owned(),
            trust: None,
            kind: "temperature".to_owned(),
            name: name.to_owned(),
            wiring: None,
        }
    }

    /// The implausible reading: the three unconnected
    /// inputs of the measured board, not the connected ones, from the
    /// threshold on, never a processor, nothing without a reading.
    #[test]
    fn an_implausible_reading_is_marked_on_a_board_input_alone() {
        for (name, celsius) in [("SYSTIN", 112.0), ("AUXTIN1", 108.0), ("AUXTIN2", 104.0)] {
            let sensor = a_sensor(&format!("lpc/nct6779d/temp/{name}"), name);
            assert!(implausible(&sensor, Some(celsius)), "{name}");
        }
        for (name, celsius) in [("CPUTIN", 46.5), ("AUXTIN0", 44.0), ("AUXTIN3", 7.0)] {
            let sensor = a_sensor(&format!("lpc/nct6779d/temp/{name}"), name);
            assert!(!implausible(&sensor, Some(celsius)), "{name}");
        }
        let board = a_sensor("lpc/nct6779d/temp/1", "SYSTIN");
        assert!(implausible(&board, Some(IMPLAUSIBLE_CELSIUS)));
        assert!(!implausible(&board, Some(IMPLAUSIBLE_CELSIUS - 0.5)));
        assert!(!implausible(
            &a_sensor("lpc/nct6779d/temp/0", "PECI_0"),
            Some(101.0)
        ));
        assert!(!implausible(
            &a_sensor("cpu/0/temp/package", "CPU Package"),
            Some(101.0)
        ));
        assert!(!implausible(
            &a_sensor("storage/0/temp/composite", "Composite"),
            Some(101.0)
        ));
        assert!(!implausible(&board, None));
    }

    pub(crate) fn info() -> hwcockpit_ipc::SystemInfo {
        serde_json::from_value(serde_json::json!({
            "service": "0.1.0", "protocol": 1, "driver": { "usable": true }, "warnings": [],
            "chips": [{ "prefix": "lpc/nct6779d", "model": "Nuvoton NCT6779D",
                        "writable": true, "trust": "read-verified" }],
            "processor": {
                "vendor": "intel", "brand": "Intel Core i7-3770K", "family": 6, "model": 58,
                "sensor": "cpu/0/temp/package", "reading": "package",
                "module": { "name": "IntelMSR", "release": "PawnIO.Modules 0.2.3" }
            }
        }))
        .expect("a description")
    }

    /// The groups and the search.
    #[test]
    fn the_sensors_are_grouped_by_device_and_found_as_the_palette_finds() {
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let info = info();
        let naming = Naming::new(Some(&info), KnownNames::default(), &*speech);
        let device = |id: &str| naming.of(id);
        let sensors = [
            a_sensor("lpc/nct6779d/temp/1", "SYSTIN"),
            a_sensor("cpu/0/temp/package", "CPU Package"),
            a_sensor("custom/avg", "Gemittelt"),
            a_sensor("lpc/nct6779d/temp/2", "CPUTIN"),
        ];
        let groups = groups_of(&sensors, &device, "Eigene Sensoren");
        let shape: Vec<(&str, Vec<&str>)> = groups
            .iter()
            .map(|group| {
                (
                    group.title.as_str(),
                    group.sensors.iter().map(|each| each.id.as_str()).collect(),
                )
            })
            .collect();
        assert_eq!(
            shape,
            [
                (
                    "Nuvoton NCT6779D",
                    vec!["lpc/nct6779d/temp/1", "lpc/nct6779d/temp/2"]
                ),
                ("Intel Core i7-3770K", vec!["cpu/0/temp/package"]),
                ("Eigene Sensoren", vec!["custom/avg"]),
            ]
        );
        let found: Vec<String> = narrowed(&groups, "nuvoton cputin")
            .iter()
            .flat_map(|group| group.sensors.iter().map(|each| each.id.clone()))
            .collect();
        assert_eq!(found, ["lpc/nct6779d/temp/2"]);
        let folded: Vec<String> = narrowed(&groups, "GEMITTELT")
            .iter()
            .map(|group| group.title.clone())
            .collect();
        assert_eq!(folded, ["Eigene Sensoren"]);
        let package: Vec<String> = narrowed(&groups, "package")
            .iter()
            .map(|group| group.title.clone())
            .collect();
        assert_eq!(package, ["Intel Core i7-3770K"]);
        assert_eq!(narrowed(&groups, "   "), groups);
    }
}
