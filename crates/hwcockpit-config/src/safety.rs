// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the person at the machine has set about its safeguards (ADR-0142).
//!
//! One thing so far: the thresholds of the emergency rule. The rule itself
//! is the service's and cannot be switched off (`security-model.md`, 2.3);
//! what can be set is where it enters, how far below that it leaves, and how
//! long the entry has to be held - within bounds, and with the right
//! "Manage" only (`ipc.md`, `config.put`).
//!
//! **For the machine, not for a profile.** A threshold is a property of the
//! machine and not of the mood somebody is in; a profile switched by a hotkey
//! must not move it (ADR-0142).

use serde::{Deserialize, Serialize};

#[cfg(feature = "schema")]
use schemars::JsonSchema;

/// The lowest entry anybody may set, in degrees Celsius.
///
/// A rule set too low is loud, not dangerous: every fan at full on a machine
/// that is merely warm. The floor keeps a slip of the hand from doing that;
/// the bound that carries weight is the upper one, and that is the machine's
/// (the service checks it against what the processor reports).
pub const EMERGENCY_ENTER_MIN: f32 = 60.0;

/// The least the exit may lie below the entry, in kelvin.
pub const EMERGENCY_EXIT_BELOW_MIN: f32 = 5.0;

/// The most the exit may lie below the entry, in kelvin.
pub const EMERGENCY_EXIT_BELOW_MAX: f32 = 30.0;

/// The longest hold anybody may set, in seconds.
pub const EMERGENCY_HOLD_MAX: f32 = 60.0;

/// The section `safety` of the configuration.
///
/// Optional, like `sensors`: a file from before there was one simply does not
/// have it, and one in which nothing is set does not write it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Safety {
    /// The emergency rule's thresholds, where somebody has set them.
    ///
    /// Absent means the rule decides by itself: from where the processor
    /// says it throttles and what it reports as its limit (ADR-0020,
    /// ADR-0142). That is the state of every machine nobody has touched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emergency: Option<EmergencyThresholds>,
}

impl Safety {
    /// Whether nothing is set, for `skip_serializing_if`.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.emergency.is_none()
    }
}

/// The emergency rule's thresholds as somebody set them (ADR-0142).
///
/// All three or none: a rule that took its entry from one place and its hold
/// from another would be described by nobody.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct EmergencyThresholds {
    /// At or above this, for `hold_s`, the rule takes hold.
    ///
    /// From [`EMERGENCY_ENTER_MIN`] up to the limit the machine gives - which
    /// a file cannot know, so the service checks it (`config.put`).
    pub enter_celsius: f32,
    /// How far below the entry every source must be before the rule lets go,
    /// in kelvin.
    ///
    /// A distance and not a second temperature: an exit at or above the
    /// entry is then not something a file can say.
    pub exit_below_kelvin: f32,
    /// How long the entry has to be held before the rule takes hold, in
    /// seconds (ADR-0076).
    pub hold_s: f32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Config, check, from_json, to_json};

    fn set(enter: f32, below: f32, hold: f32) -> Config {
        let mut config = Config::default();
        config.safety.emergency = Some(EmergencyThresholds {
            enter_celsius: enter,
            exit_below_kelvin: below,
            hold_s: hold,
        });
        config
    }

    /// A machine nobody has touched writes no section, and a file without
    /// one is such a machine.
    #[test]
    fn nothing_set_is_no_section_at_all() {
        let text = to_json(&Config::default()).expect("a document");
        assert!(!text.contains("safety"), "{text}");
        assert!(from_json(&text).expect("read back").safety.is_empty());
    }

    #[test]
    fn what_is_set_comes_back_as_it_was_written() {
        let config = set(88.0, 12.0, 20.0);
        let text = to_json(&config).expect("a document");
        assert_eq!(from_json(&text).expect("read back").safety, config.safety);
    }

    /// The two bounds a file can be held to. The entry is the machine's to
    /// check, and is not judged here at all - not even one far too high.
    #[test]
    fn the_distance_and_the_hold_have_bounds_and_the_entry_is_left_to_the_machine() {
        assert_eq!(
            check(&set(90.0, 5.0, 0.0)),
            [] as [crate::validate::Issue; 0]
        );
        assert_eq!(
            check(&set(90.0, 30.0, 60.0)),
            [] as [crate::validate::Issue; 0]
        );
        assert_eq!(
            check(&set(500.0, 10.0, 10.0)),
            [] as [crate::validate::Issue; 0]
        );

        let paths = |config: &Config| -> Vec<String> {
            check(config).into_iter().map(|issue| issue.path).collect()
        };
        assert_eq!(
            paths(&set(90.0, 4.9, 10.0)),
            ["safety.emergency.exit_below_kelvin"]
        );
        assert_eq!(
            paths(&set(90.0, 30.1, 10.0)),
            ["safety.emergency.exit_below_kelvin"]
        );
        assert_eq!(paths(&set(90.0, 10.0, -1.0)), ["safety.emergency.hold_s"]);
        assert_eq!(paths(&set(90.0, 10.0, 60.5)), ["safety.emergency.hold_s"]);
        assert!(
            check(&set(90.0, 4.0, 61.0))
                .iter()
                .all(crate::Issue::denies)
        );
    }

    /// A key nobody knows is a file somebody mistyped, here as everywhere.
    #[test]
    fn an_unknown_key_in_the_section_is_refused() {
        let text = to_json(&set(90.0, 10.0, 10.0))
            .expect("a document")
            .replace("\"hold_s\"", "\"hold\"");
        assert!(from_json(&text).is_err());
    }
}
