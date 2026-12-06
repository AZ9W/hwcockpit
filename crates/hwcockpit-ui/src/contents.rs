// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a configuration holds, counted the way a person weighs replacing
//! one.
//!
//! Two questions read it: the import's summary, before a file takes the place
//! of everything (`dialogs/import.rs`, F-041), and the question after a saved
//! copy was put back (`dialogs/backups.rs`). Both are about the same thing -
//! the whole configuration is about to be, or has just been, something else -
//! so both count it the same way, and a number in one means what it means in
//! the other.

use hwcockpit_config::{Config, LogLevel};

/// A control the configuration names that this machine does not report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Absent {
    pub(crate) id: String,
    /// Its name, where the configuration gives it one that is not blank.
    pub(crate) name: Option<String>,
}

/// What a configuration holds, as the summary lists it (`Contents`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Contents {
    /// Every profile, by name, in the order the configuration has them.
    pub(crate) profiles: Vec<String>,
    /// The profile it puts in force, if it names one it has.
    pub(crate) active: Option<String>,
    pub(crate) curves: usize,
    /// Custom sensors (ADR-0022).
    pub(crate) custom: usize,
    /// Controls it says something about in `controls`.
    pub(crate) configured: usize,
    /// Of those, the ones with a calibration.
    pub(crate) calibrated: usize,
    /// Controls it names that this machine does not report - none while the
    /// machine has not reported its controls yet: a list of everything would
    /// claim more than is known.
    pub(crate) absent: Option<Vec<Absent>>,
    /// The level of the log it asks for; the default where it names none.
    pub(crate) log_level: LogLevel,
}

/// The counts the questions say, off the summary's reading of a document.
///
/// Numbers rather than the list of names: the question weighs a copy against
/// what was there, and "2 Profile (vorher 3)" says that where two lists of
/// names would have to be compared by whoever reads them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Counted {
    pub(crate) profiles: usize,
    pub(crate) curves: usize,
    pub(crate) custom: usize,
    pub(crate) configured: usize,
    pub(crate) active: Option<String>,
}

impl Contents {
    /// The counts of it (`counted`).
    pub(crate) fn counted(&self) -> Counted {
        Counted {
            profiles: self.profiles.len(),
            curves: self.curves,
            custom: self.custom,
            configured: self.configured,
            active: self.active.clone(),
        }
    }
}

/// What a configuration holds.
///
/// `present` are the controls this machine reports. A control counts as
/// named when something is stored about it or a profile assigns it - either
/// way it is something the configuration expects to drive.
pub(crate) fn contents_of(config: &Config, present: Option<&[String]>) -> Contents {
    // Each once, in the order the configuration names them first.
    let mut named: Vec<&String> = Vec::new();
    for id in config.controls.keys().chain(
        config
            .profiles
            .iter()
            .flat_map(|profile| profile.assignments.keys()),
    ) {
        if !named.contains(&id) {
            named.push(id);
        }
    }
    Contents {
        profiles: config
            .profiles
            .iter()
            .map(|profile| profile.name.clone())
            .collect(),
        active: config
            .profiles
            .iter()
            .find(|profile| Some(&profile.id) == config.active_profile.as_ref())
            .map(|profile| profile.name.clone()),
        curves: config.curves.len(),
        custom: config.sensors.custom.len(),
        configured: config.controls.len(),
        calibrated: config
            .controls
            .values()
            .filter(|control| control.calibration.is_some())
            .count(),
        absent: present.map(|present| {
            named
                .iter()
                .filter(|id| !present.contains(id))
                .map(|id| Absent {
                    id: (*id).clone(),
                    // A blank name is no name, as everywhere else.
                    name: config
                        .controls
                        .get(*id)
                        .and_then(|control| control.name.as_deref())
                        .map(str::trim)
                        .filter(|name| !name.is_empty())
                        .map(str::to_owned),
                })
                .collect()
        }),
        log_level: config.general.log_level.unwrap_or_default(),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    //! "what the dialog says a file holds".

    use serde_json::{Value, json};

    use super::*;

    /// A configuration as the fixtures build one (`a_config`), with `parts`
    /// laid over it.
    pub(crate) fn a_config(parts: Value) -> Config {
        let mut config = json!({
            "schema_version": 1,
            "revision": 1,
            "general": { "cycle_ms": 1000, "history_minutes": 60 },
            "curves": [],
            "controls": {},
            "profiles": [],
        });
        if let (Some(base), Value::Object(over)) = (config.as_object_mut(), parts) {
            base.extend(over);
        }
        serde_json::from_value(config).expect("a configuration")
    }

    /// A profile.
    pub(crate) fn a_profile(id: &str, assignments: Value, name: &str) -> Value {
        let mut profile = json!({ "id": id, "name": name });
        profile["assignments"] = assignments;
        profile
    }

    fn calibration() -> Value {
        json!({
            "start": 30, "stop": 20, "rpm_min": 500, "rpm_max": 1500,
            "table": [[20, 500], [60, 1000], [100, 1500]],
        })
    }

    fn present(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    #[test]
    fn it_counts_what_is_in_it() {
        let config = a_config(json!({
            "profiles": [a_profile("p1", json!({}), "Leise"), a_profile("p2", json!({}), "Laut")],
            "active_profile": "p2",
            "curves": [{ "profile": "p1", "type": "flat", "id": "c1", "name": "Fest", "percent": 40 }],
            "sensors": {
                "custom": [{
                    "type": "offset", "id": "custom/a", "name": "A", "sensor": "temp/0",
                    "offset": { "kind": "absolute", "celsius": 2 },
                }],
            },
            "controls": {
                "pwm/0": { "calibration": calibration() },
                "pwm/1": { "name": "Hinten" },
            },
        }));
        let contents = contents_of(&config, Some(&present(&["pwm/0", "pwm/1"])));
        assert_eq!(contents.profiles, ["Leise", "Laut"]);
        assert_eq!(contents.active.as_deref(), Some("Laut"));
        assert_eq!(contents.curves, 1);
        assert_eq!(contents.custom, 1);
        assert_eq!(contents.configured, 2);
        assert_eq!(contents.calibrated, 1);
        assert_eq!(contents.absent, Some(Vec::new()));
    }

    /// The one thing in the summary that is about this machine rather than
    /// about the file, and the one somebody has to see before they replace
    /// everything they have.
    #[test]
    fn it_names_the_fans_the_file_expects_and_this_machine_has_not_got() {
        let config = a_config(json!({
            "controls": { "pwm/0": { "name": "  Vorne  " }, "pwm/9": {} },
            "profiles": [a_profile("p1", json!({ "pwm/8": { "mode": "auto" } }), "Standard")],
        }));
        let contents = contents_of(&config, Some(&present(&["pwm/0"])));
        assert_eq!(
            contents.absent,
            Some(vec![
                Absent {
                    id: "pwm/9".to_owned(),
                    name: None
                },
                Absent {
                    id: "pwm/8".to_owned(),
                    name: None
                },
            ])
        );
    }

    #[test]
    fn a_fan_a_profile_assigns_counts_as_one_the_file_expects_to_drive() {
        let config = a_config(json!({
            "controls": { "pwm/0": { "name": "Vorne" } },
            "profiles": [a_profile("p1", json!({ "pwm/0": { "mode": "auto" } }), "Standard")],
        }));
        // Each once, in the order the file names them first.
        assert_eq!(
            contents_of(&config, Some(&[])).absent,
            Some(vec![Absent {
                id: "pwm/0".to_owned(),
                name: Some("Vorne".to_owned())
            }])
        );
    }

    #[test]
    fn it_says_nothing_about_absent_fans_when_the_machine_is_not_known() {
        assert_eq!(contents_of(&a_config(json!({})), None).absent, None);
    }

    #[test]
    fn it_names_the_level_of_the_log_a_file_without_one_would_have() {
        assert_eq!(
            contents_of(&a_config(json!({})), Some(&[])).log_level,
            LogLevel::Warn
        );
        let debug = a_config(json!({
            "general": { "cycle_ms": 1000, "history_minutes": 60, "log_level": "debug" },
        }));
        assert_eq!(contents_of(&debug, Some(&[])).log_level, LogLevel::Debug);
    }
}
