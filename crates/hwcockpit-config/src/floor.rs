// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What takes a floor away from an output, and the one-field changes of it the
//! command line makes (ADR-0225, ADR-0251, ADR-0263).
//!
//! **The judgement** ([`FloorTaken`]): the four per-output changes only
//! `manage` may make - the role "pump" taken off, `pump_ruled_out` said,
//! standing still allowed where it was not, and the floor itself lowered on
//! an output held in both documents ([`crate::held_floor`]). Judged from the
//! files alone, as one copy read by three: the service, which refuses such a
//! change without `manage` (`ManageOnly` in
//! `crates/hwcockpitd/src/ipc/handlers/config.rs`); the window, which hands it
//! to the command line elevated rather than keep it in a draft (ADR-0263);
//! and the window's made-up service, which refuses it as the service does.
//!
//! **The changes** ([`FloorChange`]): the closed set of `hwcockpit-cli floor
//! <output> <change>` (ADR-0263), each one field of one output's entry. The
//! command line reads them (`crates/hwcockpit/src/floor.rs`) and the window
//! writes them ([`FloorChange::words`]); what each does to an entry is said
//! once, here ([`FloorChange::applied`]).

use crate::{ControlConfig, FanRole, held_floor};

/// One of the per-output changes only `manage` may make (ADR-0225; ADR-0251),
/// in the order the service keeps them on an import.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloorTaken {
    /// `role`, where it was "pump" and is no longer.
    PumpRole,
    /// `pump_ruled_out`, where it is said and was not.
    PumpRuledOut,
    /// `zero_rpm_allowed`, where an output may stand still and could not
    /// before ([`standing_rank`]).
    Standing,
    /// `params` - the minimum and the stop threshold - where they lower the
    /// duty a pump or a fan that may not stand still is held at, and the
    /// output is held in both entries. One no longer held at all is the
    /// other three's to name.
    Floor,
}

impl FloorTaken {
    /// The four, in the order the service judges them.
    pub const ALL: [Self; 4] = [
        Self::PumpRole,
        Self::PumpRuledOut,
        Self::Standing,
        Self::Floor,
    ];

    /// Whether the entry `after` makes this change against `before`; an
    /// absent entry is one with nothing in it.
    #[must_use]
    pub fn by(self, before: Option<&ControlConfig>, after: Option<&ControlConfig>) -> bool {
        match self {
            Self::PumpRole => pump(before) && !pump(after),
            Self::PumpRuledOut => !ruled_out(before) && ruled_out(after),
            Self::Standing => standing_rank(after) > standing_rank(before),
            // Lower, not different: a floor that stays where it is - a minimum
            // lowered under a stop threshold that still holds - is no change of
            // it (ADR-0251).
            Self::Floor => matches!(
                (held_floor(before), held_floor(after)),
                (Some(was), Some(is)) if is < was
            ),
        }
    }
}

/// Whether the entry `after` takes away any floor `before` holds: one of
/// [`FloorTaken`].
#[must_use]
pub fn takes_a_floor_away(before: Option<&ControlConfig>, after: Option<&ControlConfig>) -> bool {
    FloorTaken::ALL
        .into_iter()
        .any(|taken| taken.by(before, after))
}

/// How far an output's entry lets it stand still, as a rank to compare
/// (ADR-0225): forbidden, or a processor fan nobody allowed, is nought;
/// undecided is one - "may" on a mainboard header; allowed is two.
///
/// Read from the file alone, without the hardware: undecided on a card is
/// "may not" as well, so a change from forbidden to undecided is counted as
/// allowing even where the card would still wait for its release. That errs
/// towards asking for `manage`, never away from it.
#[must_use]
pub fn standing_rank(entry: Option<&ControlConfig>) -> u8 {
    match entry.and_then(|entry| entry.zero_rpm_allowed) {
        Some(true) => 2,
        Some(false) => 0,
        None if entry.and_then(|entry| entry.role) == Some(FanRole::Cpu) => 0,
        None => 1,
    }
}

/// Whether an output's entry gives it the role "pump" (ADR-0019).
fn pump(entry: Option<&ControlConfig>) -> bool {
    entry
        .and_then(|entry| entry.role)
        .is_some_and(FanRole::is_pump)
}

/// Whether an output's entry says that no pump hangs on it (ADR-0066).
fn ruled_out(entry: Option<&ControlConfig>) -> bool {
    entry.and_then(|entry| entry.pump_ruled_out) == Some(true)
}

/// One change of `hwcockpit-cli floor <output> <change>` (ADR-0263): one field
/// of one output's entry, the rest of it as it stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FloorChange {
    /// `pump off`: the role "pump" taken off, the output left without a
    /// role. Another role is left as it stands: this takes off the pump's
    /// and nothing else.
    PumpOff,
    /// `no-pump`: that no pump hangs on the header (`pump_ruled_out`,
    /// ADR-0066).
    NoPump,
    /// `may-stand`: the output allowed to stand still (`zero_rpm_allowed`,
    /// F-031).
    MayStand,
    /// `minimum <percent>`: the duty it never goes below while running
    /// (`params.minimum`).
    Minimum(f32),
    /// `stop <percent|none>`: the duty below which it is stopped
    /// (`params.stop`), none to take it out.
    Stop(Option<f32>),
}

impl FloorChange {
    /// The words the command line takes for it after the output, as the
    /// window passes them (`hwcockpit-cli floor <output> <words>`). A
    /// percentage is written as Rust writes the number, which reads back as
    /// the same number.
    #[must_use]
    pub fn words(self) -> Vec<String> {
        match self {
            Self::PumpOff => vec!["pump".to_owned(), "off".to_owned()],
            Self::NoPump => vec!["no-pump".to_owned()],
            Self::MayStand => vec!["may-stand".to_owned()],
            Self::Minimum(percent) => vec!["minimum".to_owned(), percent.to_string()],
            Self::Stop(Some(percent)) => vec!["stop".to_owned(), percent.to_string()],
            Self::Stop(None) => vec!["stop".to_owned(), "none".to_owned()],
        }
    }

    /// `entry` with this change made: its one field, and nothing else.
    #[must_use]
    pub fn applied(self, entry: &ControlConfig) -> ControlConfig {
        let mut next = entry.clone();
        match self {
            Self::PumpOff => {
                if next.role == Some(FanRole::Pump) {
                    next.role = None;
                }
            }
            Self::NoPump => next.pump_ruled_out = Some(true),
            Self::MayStand => next.zero_rpm_allowed = Some(true),
            Self::Minimum(percent) => next.params.minimum = percent,
            Self::Stop(stop) => next.params.stop = stop,
        }
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Calibration, ControlParams, OnError};

    /// An entry with every field set, so that a change of one shows.
    fn full() -> ControlConfig {
        ControlConfig {
            name: Some("CPU-Kühler".to_owned()),
            paired_sensor: Some("lpc/nct6798d/fan/1".to_owned()),
            role: Some(FanRole::Pump),
            params: ControlParams {
                offset: 5.0,
                minimum: 60.0,
                step_up: Some(10.0),
                step_down: Some(5.0),
                start: Some(45.0),
                stop: Some(30.0),
                hold_s: Some(4.0),
            },
            calibration: Some(Calibration {
                start: 45.0,
                stop: 30.0,
                rpm_min: 600,
                rpm_max: 2000,
                table: vec![(30.0, 600), (100.0, 2000)],
            }),
            zero_rpm_allowed: Some(false),
            on_error: Some(OnError::Fixed(80.0)),
            pump_ruled_out: Some(false),
        }
    }

    /// ADR-0263: each change sets its one field and leaves every other as it
    /// stood.
    #[test]
    fn each_change_touches_only_its_own_field() {
        let entry = full();
        assert_eq!(
            FloorChange::PumpOff.applied(&entry),
            ControlConfig {
                role: None,
                ..full()
            }
        );
        assert_eq!(
            FloorChange::NoPump.applied(&entry),
            ControlConfig {
                pump_ruled_out: Some(true),
                ..full()
            }
        );
        assert_eq!(
            FloorChange::MayStand.applied(&entry),
            ControlConfig {
                zero_rpm_allowed: Some(true),
                ..full()
            }
        );
        let mut lowered = full();
        lowered.params.minimum = 20.0;
        assert_eq!(FloorChange::Minimum(20.0).applied(&entry), lowered);
        let mut stopped = full();
        stopped.params.stop = Some(25.0);
        assert_eq!(FloorChange::Stop(Some(25.0)).applied(&entry), stopped);
        stopped.params.stop = None;
        assert_eq!(FloorChange::Stop(None).applied(&entry), stopped);
    }

    /// "pump off" takes off the pump's role and no other.
    #[test]
    fn pump_off_leaves_another_role_alone() {
        for role in [Some(FanRole::Cpu), Some(FanRole::Case), None] {
            let entry = ControlConfig {
                role,
                ..ControlConfig::default()
            };
            assert_eq!(FloorChange::PumpOff.applied(&entry), entry);
        }
    }

    /// The words the window passes, as the command line reads them.
    #[test]
    fn each_change_is_written_in_the_command_line_s_words() {
        assert_eq!(FloorChange::PumpOff.words(), ["pump", "off"]);
        assert_eq!(FloorChange::NoPump.words(), ["no-pump"]);
        assert_eq!(FloorChange::MayStand.words(), ["may-stand"]);
        assert_eq!(FloorChange::Minimum(20.0).words(), ["minimum", "20"]);
        assert_eq!(FloorChange::Minimum(12.5).words(), ["minimum", "12.5"]);
        assert_eq!(FloorChange::Stop(Some(25.0)).words(), ["stop", "25"]);
        assert_eq!(FloorChange::Stop(None).words(), ["stop", "none"]);
    }

    /// The four that take a floor away, each judged on its own, and the
    /// opposite direction - which raises a floor - none of them (ADR-0225;
    /// ADR-0251).
    #[test]
    fn what_takes_a_floor_away_is_judged_per_field() {
        let none = ControlConfig::default();
        let pump = ControlConfig {
            role: Some(FanRole::Pump),
            ..ControlConfig::default()
        };
        assert!(FloorTaken::PumpRole.by(Some(&pump), Some(&none)));
        assert!(FloorTaken::PumpRole.by(Some(&pump), None));
        assert!(!FloorTaken::PumpRole.by(Some(&none), Some(&pump)));

        let ruled = FloorChange::NoPump.applied(&none);
        assert!(FloorTaken::PumpRuledOut.by(None, Some(&ruled)));
        assert!(!FloorTaken::PumpRuledOut.by(Some(&ruled), None));

        // Forbidden, then undecided, then allowed: each a step up; and a
        // processor fan nobody decided about counts as not allowed, so that
        // taking its role off allows it.
        let forbidden = ControlConfig {
            zero_rpm_allowed: Some(false),
            ..ControlConfig::default()
        };
        let allowed = FloorChange::MayStand.applied(&none);
        let processor = ControlConfig {
            role: Some(FanRole::Cpu),
            ..ControlConfig::default()
        };
        assert!(FloorTaken::Standing.by(Some(&forbidden), Some(&none)));
        assert!(FloorTaken::Standing.by(Some(&none), Some(&allowed)));
        assert!(FloorTaken::Standing.by(Some(&processor), Some(&none)));
        assert!(!FloorTaken::Standing.by(Some(&allowed), Some(&forbidden)));
        assert!(!FloorTaken::Standing.by(Some(&none), Some(&processor)));

        // A fan that may not stand still is held at its stop threshold or
        // its minimum, whichever is higher.
        let held = ControlConfig {
            zero_rpm_allowed: Some(false),
            params: ControlParams {
                minimum: 20.0,
                stop: Some(35.0),
                ..ControlParams::default()
            },
            ..ControlConfig::default()
        };
        assert!(FloorTaken::Floor.by(
            Some(&held),
            Some(&FloorChange::Stop(Some(25.0)).applied(&held))
        ));
        assert!(!FloorTaken::Floor.by(
            Some(&held),
            Some(&FloorChange::Minimum(10.0).applied(&held))
        ));
        assert!(!FloorTaken::Floor.by(
            Some(&held),
            Some(&FloorChange::Minimum(50.0).applied(&held))
        ));
        assert!(takes_a_floor_away(
            Some(&held),
            Some(&FloorChange::Stop(None).applied(&held))
        ));
        assert!(!takes_a_floor_away(Some(&held), Some(&held)));
    }
}
