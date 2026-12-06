// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The emergency rule's thresholds as somebody may set them (ADR-0142):
//! what the settings page's card reckons, apart from the card.
//!
//! Two descriptions of the same rule meet on that card. `system.info` says
//! what runs - an entry, an exit and a hold, with where they come from - and
//! what the machine gives beside it ([`EmergencyInfo`]). The configuration
//! says what was set, in the section `safety`: an entry, **how far below
//! it** the exit lies, and a hold ([`EmergencyThresholds`]) - a distance and
//! not a second temperature, so that an exit above the entry is nothing a
//! file can say. Everything here is the arithmetic between the two, and none
//! of it decides anything: which thresholds the rule runs with is the
//! service's alone (`in_force` in `crates/hwcockpitd/src/emergency.rs`).
//!
//! The window reckons in 64-bit floats, and the
//! configuration keeps 32-bit ones ([`Thresholds::stored`]).

use hwcockpit_config::{Config, EmergencyThresholds};
use hwcockpit_ipc::{EmergencyBounds, EmergencyInfo};

/// One of the three numbers the rule is made of, as the card names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Field {
    Enter,
    Exit,
    Hold,
}

impl Field {
    /// The three, in the order the card draws them and the rule works in.
    pub(super) const ALL: [Self; 3] = [Self::Enter, Self::Exit, Self::Hold];

    /// Its place in [`Field::ALL`].
    pub(super) fn index(self) -> usize {
        match self {
            Self::Enter => 0,
            Self::Exit => 1,
            Self::Hold => 2,
        }
    }
}

/// Where a finding of the service is, by the field it is about:
/// the configuration's own paths, and nothing for any other - such a finding
/// is about something else in the document, and no field may claim it.
pub(super) fn field_of(path: &str) -> Option<Field> {
    match path {
        "safety.emergency.enter_celsius" => Some(Field::Enter),
        "safety.emergency.exit_below_kelvin" => Some(Field::Exit),
        "safety.emergency.hold_s" => Some(Field::Hold),
        _ => None,
    }
}

/// The three numbers as the configuration holds them, in the window's
/// floats (`EmergencyThresholds`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Thresholds {
    pub(super) enter_celsius: f64,
    pub(super) exit_below_kelvin: f64,
    pub(super) hold_s: f64,
}

impl Thresholds {
    /// What a configuration holds.
    pub(super) fn of(stored: &EmergencyThresholds) -> Self {
        Self {
            enter_celsius: f64::from(stored.enter_celsius),
            exit_below_kelvin: f64::from(stored.exit_below_kelvin),
            hold_s: f64::from(stored.hold_s),
        }
    }

    /// As the configuration keeps them.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the configuration keeps 32-bit floats, as the service does"
    )]
    pub(super) fn stored(self) -> EmergencyThresholds {
        EmergencyThresholds {
            enter_celsius: self.enter_celsius as f32,
            exit_below_kelvin: self.exit_below_kelvin as f32,
            hold_s: self.hold_s as f32,
        }
    }
}

/// A rule as `system.info` describes one - in force or by itself - written
/// the way the configuration would hold it: the exit as a distance.
/// What the fields start from when somebody switches to
/// own values (ADR-0142).
pub(super) fn as_thresholds(enter_celsius: f32, exit_celsius: f32, hold_s: f32) -> Thresholds {
    Thresholds {
        enter_celsius: f64::from(enter_celsius),
        exit_below_kelvin: f64::from(enter_celsius) - f64::from(exit_celsius),
        hold_s: f64::from(hold_s),
    }
}

/// How far two of these numbers may be apart and still be the same one
/// (`SAME`): the service keeps 32-bit floats, and an entry typed as 208 °F
/// is 97.777… °C here and comes back as 97.77778. A hundredth of a degree is
/// well under anything a field shows and well over that noise.
const SAME: f64 = 0.01;

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() <= SAME
}

/// Whether two sets of thresholds are the same three numbers.
pub(super) fn same_thresholds(a: Option<&Thresholds>, b: Option<&Thresholds>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => {
            same(a.enter_celsius, b.enter_celsius)
                && same(a.exit_below_kelvin, b.exit_below_kelvin)
                && same(a.hold_s, b.hold_s)
        }
        (None, None) => true,
        _ => false,
    }
}

/// Whether an entry is one this machine can follow: within the bounds the
/// service names, both ends included. Asked of what is
/// **stored**, to tell why a stored section does not run - never of what
/// somebody typed, which the service judges when it is sent.
pub(super) fn entry_fits(set: &Thresholds, bounds: &EmergencyBounds) -> bool {
    set.enter_celsius >= f64::from(bounds.enter_min_celsius)
        && set.enter_celsius <= f64::from(bounds.enter_max_celsius)
}

/// Whether what `system.info` says runs is what the configuration says was
/// set - nothing set where the rule is left to the machine (`agrees`). With
/// nothing set the rule runs by itself, whatever its basis is called there;
/// with something set it runs on exactly those three numbers and says
/// `set`.
pub(super) fn agrees(rule: &EmergencyInfo, set: Option<&Thresholds>) -> bool {
    match set {
        None => rule.basis != "set",
        Some(set) => {
            rule.basis == "set"
                && same_thresholds(
                    Some(&as_thresholds(
                        rule.enter_celsius,
                        rule.exit_celsius,
                        rule.hold_s,
                    )),
                    Some(set),
                )
        }
    }
}

/// A configuration with the rule's thresholds set, or given back to the
/// machine. Giving back removes the entry, and the
/// section with it where nothing else is in it - the configuration does not
/// write a section in which nothing is set (`is_empty` of `Safety`). Everything
/// else in the document is handed on as it came.
pub(super) fn with_thresholds(config: &Config, set: Option<Thresholds>) -> Config {
    let mut next = config.clone();
    next.safety.emergency = set.map(Thresholds::stored);
    next
}

#[cfg(test)]
mod tests {
    //! The arithmetic between what runs and what was set.

    use super::*;

    fn bounds() -> EmergencyBounds {
        serde_json::from_value(serde_json::json!({
            "enter_min_celsius": 60, "enter_max_celsius": 110,
            "exit_below_min_kelvin": 5, "exit_below_max_kelvin": 30, "hold_max_s": 60,
        }))
        .expect("bounds")
    }

    fn rule(enter: f32, exit: f32, hold: f32, basis: &str) -> EmergencyInfo {
        serde_json::from_value(serde_json::json!({
            "sources": ["cpu/0/temp/package"], "enter_celsius": enter,
            "exit_celsius": exit, "hold_s": hold, "basis": basis,
        }))
        .expect("a rule")
    }

    fn at(enter: f64, below: f64, hold: f64) -> Thresholds {
        Thresholds {
            enter_celsius: enter,
            exit_below_kelvin: below,
            hold_s: hold,
        }
    }

    #[test]
    fn the_exit_is_written_as_a_distance_and_a_finding_named_by_its_field() {
        assert_eq!(as_thresholds(105.0, 95.0, 10.0), at(105.0, 10.0, 10.0));
        assert_eq!(
            field_of("safety.emergency.enter_celsius"),
            Some(Field::Enter)
        );
        assert_eq!(
            field_of("safety.emergency.exit_below_kelvin"),
            Some(Field::Exit)
        );
        assert_eq!(field_of("safety.emergency.hold_s"), Some(Field::Hold));
        assert_eq!(field_of("safety.emergency"), None);
        assert_eq!(field_of("curves[0].points"), None);
    }

    #[test]
    fn two_sets_are_the_same_across_the_service_s_32_bit_floats() {
        let typed = at((208.0 - 32.0) * (5.0 / 9.0), 10.0, 10.0);
        let back = at(97.777_78, 10.0, 10.0);
        assert!(same_thresholds(Some(&typed), Some(&back)));
        assert!(!same_thresholds(Some(&typed), Some(&at(97.7, 10.0, 10.0))));
        assert!(!same_thresholds(
            Some(&typed),
            Some(&at(97.777_78, 10.0, 11.0))
        ));
        assert!(same_thresholds(None, None));
        assert!(!same_thresholds(Some(&typed), None));
        // Through the configuration's f32 and back, still the same.
        let stored = Thresholds::of(&typed.stored());
        assert!(same_thresholds(Some(&typed), Some(&stored)));
    }

    #[test]
    fn an_entry_is_held_to_the_machine_s_bounds_both_ends_included() {
        let bounds = bounds();
        assert!(entry_fits(&at(60.0, 10.0, 10.0), &bounds));
        assert!(entry_fits(&at(110.0, 10.0, 10.0), &bounds));
        assert!(!entry_fits(&at(59.9, 10.0, 10.0), &bounds));
        assert!(!entry_fits(&at(120.0, 10.0, 10.0), &bounds));
    }

    #[test]
    fn what_runs_agrees_with_what_was_set_or_does_not() {
        let set = at(98.0, 12.0, 20.0);
        assert!(agrees(&rule(105.0, 95.0, 10.0, "near_limit"), None));
        assert!(agrees(&rule(105.0, 95.0, 10.0, "throttle"), None));
        assert!(agrees(&rule(105.0, 95.0, 10.0, "assumed"), None));
        assert!(agrees(&rule(98.0, 86.0, 20.0, "set"), Some(&set)));
        assert!(!agrees(&rule(105.0, 95.0, 10.0, "near_limit"), Some(&set)));
        assert!(!agrees(&rule(98.0, 86.0, 20.0, "set"), None));
        assert!(!agrees(&rule(95.0, 85.0, 10.0, "set"), Some(&set)));
    }

    #[test]
    fn the_thresholds_are_set_or_given_back_and_the_rest_handed_on() {
        let stored = Config {
            active_profile: Some("leise".to_owned()),
            ..Config::default()
        };
        let set = at(98.0, 12.0, 20.0);
        let next = with_thresholds(&stored, Some(set));
        assert_eq!(next.safety.emergency, Some(set.stored()));
        assert_eq!(next.active_profile, stored.active_profile);
        assert_eq!(stored.safety.emergency, None);
        // Replaces what was set before.
        let before = with_thresholds(&stored, Some(at(90.0, 5.0, 0.0)));
        assert_eq!(
            with_thresholds(&before, Some(set)).safety.emergency,
            Some(set.stored())
        );
        // Given back: no section is written.
        let back = with_thresholds(&next, None);
        let written = serde_json::to_value(&back).expect("written");
        assert!(written.get("safety").is_none(), "{written}");
        assert_eq!(with_thresholds(&stored, None), stored);
    }
}
