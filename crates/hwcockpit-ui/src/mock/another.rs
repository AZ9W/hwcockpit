// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The window on a machine the made-up service does not have
//! (`--mock-machine=`, [`MachineWord`]).
//!
//! The made-up machine is one machine - a board chip that was recognised,
//! one graphics adapter, three profiles. Some decisions are about what a
//! page does on another one: this changes the made-up service's answers on
//! their way into the window, in the fields named and nowhere else, and
//! everything else stays the mock's own machine, readings included. The
//! machines:
//!
//! - `unmatched` (`gpu/nvidia/0` unmatched): the card read for its
//!   temperature and its fan alone, as the service describes one it could not
//!   match to its Windows adapter and whose NVAPI answers for nothing beyond
//!   those two (ADR-0161, 5.1). Its description loses its PCI identifier and
//!   every sensor but those two; so does the layout, and a frame being a row
//!   of numbers in the layout's order (`docs/02-architecture/ipc.md`, section
//!   5), the frames lose the same places - their readings and what is said of
//!   those not valid -, and the hour on record the sensors' series. Its
//!   coolers are outputs, not sensors, and stay.
//! - `two-adapters` and `three-adapters`: the description's first adapter
//!   repeated under the prefix `<prefix>-again-<n>` - the same sensors, so
//!   the same readings on every card.
//! - `boardless`: detection found no board chip
//!   (`warnings: ["no_mainboard_chip"]`), the status holds one alarm of a
//!   failed sensor, unacknowledged, and does not regulate, holding with
//!   `no_control`; and `config.get` keeps the first profile alone.
//!
//! A machine changed so is no whole machine: the board's sensors stay under
//! `boardless`, and a page that asks a second adapter's own page for
//! anything is not covered.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use serde_json::{Value, json};

use super::address::MachineWord;

/// Where the card's identifiers begin.
const CARD: &str = "gpu/nvidia/0";

/// What is different about the machine; a field left out is the mock's
/// own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Machine {
    /// What detection found missing, as the service's codes (`warnings`).
    warnings: Option<&'static [&'static str]>,
    /// The alarms the service holds in place of the scenario's, by code and
    /// state (`alarms`).
    alarms: Option<&'static [(&'static str, &'static str)]>,
    /// Why the loop is not regulating; it then is not (`holding`).
    holding: Option<&'static str>,
    /// How many of the stored profiles are kept, from the first
    /// (`profiles`).
    profiles: Option<usize>,
    /// How many graphics adapters the machine has: the mock's one, repeated
    /// (`adapters`).
    adapters: Option<usize>,
    /// The cards, by their prefix, read for their temperature and the speed
    /// of their fan alone (`unmatched`).
    unmatched: &'static [&'static str],
}

impl Machine {
    /// The machine a word stands for (`--mock-machine=`).
    fn of(word: MachineWord) -> Self {
        match word {
            MachineWord::Own => Self::default(),
            MachineWord::Unmatched => Self {
                unmatched: &[CARD],
                ..Self::default()
            },
            MachineWord::TwoAdapters => Self {
                adapters: Some(2),
                ..Self::default()
            },
            MachineWord::ThreeAdapters => Self {
                adapters: Some(3),
                ..Self::default()
            },
            // No board chip, a failed sensor's alarm, one profile.
            MachineWord::Boardless => Self {
                warnings: Some(&["no_mainboard_chip"]),
                alarms: Some(&[("sensor_failed", "active_unacknowledged")]),
                holding: Some("no_control"),
                profiles: Some(1),
                ..Self::default()
            },
        }
    }

    /// Whether a sensor is one of those an unmatched card does not have:
    /// under its prefix, and neither its core's temperature nor its fan's
    /// speed - the identifiers the service gives those two (`gone`).
    fn gone(&self, id: &str) -> bool {
        self.unmatched.iter().any(|prefix| {
            id.strip_prefix(prefix)
                .is_some_and(|rest| rest.starts_with('/'))
                && id != format!("{prefix}/temp/core")
                && id != format!("{prefix}/fan/0")
        })
    }
}

/// `system.info` as the other machine describes itself: an unmatched card's
/// description without its PCI identifier and with its temperature and its
/// fan's speed alone, the warnings in place of the machine's, and the first
/// adapter repeated.
pub(crate) fn described(info: &mut Value, word: MachineWord) {
    let machine = Machine::of(word);
    if !machine.unmatched.is_empty()
        && let Some(graphics) = info["graphics"].as_array_mut()
    {
        for adapter in graphics {
            let unmatched = adapter["prefix"]
                .as_str()
                .is_some_and(|prefix| machine.unmatched.contains(&prefix));
            let Some(card) = adapter.as_object_mut().filter(|_| unmatched) else {
                continue;
            };
            card.remove("pci");
            let sensors = card.get("sensors").cloned().unwrap_or(Value::Null);
            let mut kept = json!({ "engines": [] });
            for key in ["temperature", "fan_speed"] {
                if let Some(id) = sensors.get(key) {
                    kept[key] = id.clone();
                }
            }
            card.insert("sensors".to_owned(), kept);
        }
    }
    if let Some(warnings) = machine.warnings {
        info["warnings"] = json!(warnings);
    }
    if let Some(adapters) = machine.adapters
        && let Some(first) = info["graphics"]
            .as_array()
            .and_then(|graphics| graphics.first())
            .cloned()
    {
        let prefix = first["prefix"].as_str().unwrap_or_default().to_owned();
        info["graphics"] = (0..adapters)
            .map(|index| {
                let mut adapter = first.clone();
                if index > 0 {
                    adapter["prefix"] = json!(format!("{prefix}-again-{index}"));
                }
                adapter
            })
            .collect();
    }
}

/// `system.status` as the other machine has it at `now_ms` (`status`): its
/// alarms in place of the scenario's, numbered in their order, of medium
/// priority and a minute old; and not regulating where it holds.
pub(crate) fn status(status: &mut Value, word: MachineWord, now_ms: u64) {
    let machine = Machine::of(word);
    if let Some(alarms) = machine.alarms {
        let since = now_ms.saturating_sub(60_000);
        status["alarms"] = alarms
            .iter()
            .enumerate()
            .map(|(index, (code, state))| {
                json!({
                    "id": index + 1,
                    "priority": "medium",
                    "since": since,
                    "code": code,
                    "state": state,
                })
            })
            .collect();
    }
    if let Some(holding) = machine.holding {
        status["regulating"] = json!(false);
        status["holding"] = json!(holding);
    }
}

/// The places of a layout that are kept, its sensors listed by identifier
/// in its order: every place but an unmatched card's sensors it does not
/// have. `None` where every place is kept.
fn kept(ids: &[String], machine: Machine) -> Option<Vec<usize>> {
    if machine.unmatched.is_empty() {
        return None;
    }
    Some(
        ids.iter()
            .enumerate()
            .filter(|(_, id)| !machine.gone(id))
            .map(|(at, _)| at)
            .collect(),
    )
}

/// `sensors.list` and `sensors.subscribe` without the sensors an unmatched
/// card does not have.
pub(crate) fn laid_out(layout: &mut Value, word: MachineWord) {
    let machine = Machine::of(word);
    if machine.unmatched.is_empty() {
        return;
    }
    if let Some(sensors) = layout["sensors"].as_array_mut() {
        sensors.retain(|sensor| !sensor["id"].as_str().is_some_and(|id| machine.gone(id)));
    }
}

/// A frame of such a layout, with the places it lost (`framed`): its
/// readings, and what is the matter with those that are not valid, which
/// name their place. `ids` are the identifiers of the made-up service's own
/// layout, in its order.
pub(crate) fn framed(frame: &mut Value, ids: &[String], word: MachineWord) {
    let Some(places) = kept(ids, Machine::of(word)) else {
        return;
    };
    if let Some(readings) = frame["s"].as_array() {
        let readings: Vec<Value> = places
            .iter()
            .map(|at| readings.get(*at).cloned().unwrap_or(Value::Null))
            .collect();
        frame["s"] = Value::Array(readings);
    }
    if let Some(qualities) = frame.get_mut("q").and_then(Value::as_array_mut) {
        let moved: Vec<Value> = qualities
            .iter()
            .filter_map(|quality| {
                let index = usize::try_from(quality["index"].as_u64()?).ok()?;
                let at = places.iter().position(|place| *place == index)?;
                let mut quality = quality.clone();
                quality["index"] = json!(at);
                Some(quality)
            })
            .collect();
        *qualities = moved;
    }
}

/// The hour on record without the series of sensors that are gone
/// (`recorded`).
pub(crate) fn recorded(history: &mut Value, word: MachineWord) {
    let machine = Machine::of(word);
    if machine.unmatched.is_empty() {
        return;
    }
    if let Some(series) = history["series"].as_array_mut() {
        series.retain(|one| !one["id"].as_str().is_some_and(|id| machine.gone(id)));
    }
}

/// `config.get` with as many of the stored profiles as the machine keeps,
/// from the first.
pub(crate) fn configured(answer: &mut Value, word: MachineWord) {
    let Some(kept) = Machine::of(word).profiles else {
        return;
    };
    if let Some(profiles) = answer["config"]["profiles"].as_array_mut() {
        profiles.truncate(kept);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    #[test]
    fn an_unmatched_card_keeps_its_temperature_and_its_fan_alone() {
        let machine = Machine::of(MachineWord::Unmatched);
        assert!(machine.gone("gpu/nvidia/0/load/total"));
        assert!(machine.gone("gpu/nvidia/0/clock/core"));
        assert!(!machine.gone("gpu/nvidia/0/temp/core"));
        assert!(!machine.gone("gpu/nvidia/0/fan/0"));
        // Not another card whose prefix begins the same.
        assert!(!machine.gone("gpu/nvidia/01/load/total"));
        assert!(!machine.gone("cpu/0/temp/package"));
        assert!(!Machine::of(MachineWord::Own).gone("gpu/nvidia/0/load/total"));

        let mut info = json!({ "graphics": [{
            "prefix": "gpu/nvidia/0", "pci": "10DE:21C4", "name": "card",
            "sensors": {
                "total": "gpu/nvidia/0/load/total",
                "engines": ["gpu/nvidia/0/load/3d"],
                "temperature": "gpu/nvidia/0/temp/core",
                "fan_speed": "gpu/nvidia/0/fan/0",
            },
        }]});
        described(&mut info, MachineWord::Unmatched);
        assert_eq!(
            info["graphics"][0],
            json!({
                "prefix": "gpu/nvidia/0", "name": "card",
                "sensors": {
                    "engines": [],
                    "temperature": "gpu/nvidia/0/temp/core",
                    "fan_speed": "gpu/nvidia/0/fan/0",
                },
            })
        );

        // The frame loses the same places as the layout, and the qualities
        // their entries, renumbered.
        let layout_ids = ids(&[
            "cpu/0/temp/package",
            "gpu/nvidia/0/temp/core",
            "gpu/nvidia/0/load/total",
            "gpu/nvidia/0/fan/0",
            "storage/1/temp/composite",
        ]);
        let mut layout = json!({ "sensors": layout_ids
            .iter()
            .map(|id| json!({ "id": id }))
            .collect::<Vec<_>>() });
        laid_out(&mut layout, MachineWord::Unmatched);
        assert_eq!(layout["sensors"].as_array().map(Vec::len), Some(4));
        let mut frame = json!({
            "s": [50, 40, 12, 900, null],
            "q": [{ "index": 2, "state": "missing" }, { "index": 4, "state": "missing" }],
        });
        framed(&mut frame, &layout_ids, MachineWord::Unmatched);
        assert_eq!(frame["s"], json!([50, 40, 900, null]));
        assert_eq!(frame["q"], json!([{ "index": 3, "state": "missing" }]));
        let mut history = json!({ "series": [
            { "id": "gpu/nvidia/0/load/total" }, { "id": "gpu/nvidia/0/temp/core" },
        ]});
        recorded(&mut history, MachineWord::Unmatched);
        assert_eq!(
            history,
            json!({ "series": [{ "id": "gpu/nvidia/0/temp/core" }] })
        );
    }

    #[test]
    fn more_adapters_are_the_first_again_under_other_prefixes() {
        let first = json!({ "prefix": "gpu/nvidia/0", "name": "card" });
        for (word, prefixes) in [
            (MachineWord::Own, vec!["gpu/nvidia/0"]),
            (
                MachineWord::TwoAdapters,
                vec!["gpu/nvidia/0", "gpu/nvidia/0-again-1"],
            ),
            (
                MachineWord::ThreeAdapters,
                vec![
                    "gpu/nvidia/0",
                    "gpu/nvidia/0-again-1",
                    "gpu/nvidia/0-again-2",
                ],
            ),
        ] {
            let mut info = json!({ "graphics": [first.clone()] });
            described(&mut info, word);
            let found: Vec<&str> = info["graphics"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|adapter| adapter["prefix"].as_str())
                .collect();
            assert_eq!(found, prefixes);
            assert!(
                info["graphics"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .all(|adapter| adapter["name"] == "card")
            );
        }
    }

    #[test]
    fn a_boardless_machine_says_so_holds_an_alarm_and_keeps_one_profile() {
        let mut info = json!({ "warnings": [], "graphics": [] });
        described(&mut info, MachineWord::Boardless);
        assert_eq!(info["warnings"], json!(["no_mainboard_chip"]));

        let mut said = json!({ "regulating": true, "alarms": [{ "id": 7 }] });
        status(&mut said, MachineWord::Boardless, 1_000_000);
        assert_eq!(
            said,
            json!({
                "regulating": false,
                "holding": "no_control",
                "alarms": [{
                    "id": 1, "priority": "medium", "since": 940_000,
                    "code": "sensor_failed", "state": "active_unacknowledged",
                }],
            })
        );

        let mut answer = json!({ "revision": 3, "config": { "profiles": [1, 2, 3] } });
        configured(&mut answer, MachineWord::Boardless);
        assert_eq!(answer["config"]["profiles"], json!([1]));
        // The own machine is left as it is.
        let mut own = json!({ "regulating": true });
        status(&mut own, MachineWord::Own, 1_000_000);
        assert_eq!(own, json!({ "regulating": true }));
    }
}
