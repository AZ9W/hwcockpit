// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `hwcockpit floor <output> <change>` - one field of one output that holds
//! its floor (ADR-0263).
//!
//! The changes are a closed set: `pump off`, `no-pump`, `may-stand`, `minimum
//! <percent>` and `stop <percent|none>`, each one field of one output's entry
//! (`hwcockpit_config::FloorChange`). The command reads the configuration,
//! makes that one change and stores it against the revision it read; it does
//! not try again where somebody stored in between, since what it changed was
//! judged against what it read.
//!
//! What takes a floor away - the role "Pumpe" off, no pump said, standing still
//! allowed, the minimum or the stop threshold lowered on an output that is held
//! (ADR-0225, ADR-0251) - takes the right to manage, and the service judges it;
//! the rest of the set stays with operate. This command is what the window runs
//! elevated, one prompt per change, instead of keeping such a change in its
//! draft or starting itself anew elevated (ADR-0263). Its outcomes are
//! therefore exit codes of their own as well as words
//! (`hwcockpit_ipc::exit_code`): refused for the right, changed meanwhile, an
//! output the service does not have, a value it does not take - an elevated
//! process started from a window has no console anybody reads.

use hwcockpit_config::{ControlConfig, FloorChange};
use hwcockpit_ipc::exit_code::{CONFLICT, INVALID, UNAUTHORIZED, UNKNOWN_OUTPUT};
use hwcockpit_ipc::{Client, ClientError, ConfigResult, ConfigStored, Layout, Transport};
use serde_json::json;

use crate::connection::{ANSWER_WITHIN, Problem};
use crate::words::{Deed, speech};

/// The first words of each change, as the usage and a refusal name them.
const CHANGES: [&str; 5] = ["pump", "no-pump", "may-stand", "minimum", "stop"];

/// What `floor` was asked for: which output, and the one change.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Asked {
    pub(crate) control: String,
    pub(crate) change: FloorChange,
}

/// Reads `floor <output> <change>`. The error is the sentence to show.
pub(crate) fn parse(arguments: &[String]) -> Result<Asked, String> {
    match arguments {
        [] => Err(speech().which_output()),
        [flag, ..] if flag.starts_with('-') => Err(speech().unknown_option(flag)),
        [_] => Err(speech().which_floor_change()),
        [control, change @ ..] => Ok(Asked {
            control: control.clone(),
            change: change_of(change)?,
        }),
    }
}

/// Reads the change: one of the closed set and nothing else, its words in
/// any case.
fn change_of(words: &[String]) -> Result<FloorChange, String> {
    let lower: Vec<String> = words.iter().map(|word| word.to_lowercase()).collect();
    let lower: Vec<&str> = lower.iter().map(String::as_str).collect();
    let extra = |at: usize| words.get(at).map(String::as_str).unwrap_or_default();
    match lower.as_slice() {
        ["pump", "off"] => Ok(FloorChange::PumpOff),
        // A change without its word or value, or none at all.
        ["pump" | "minimum" | "stop"] | [] => Err(speech().which_floor_change()),
        ["pump", _] => Err(speech().unknown_value(extra(1), &["off"])),
        ["no-pump"] => Ok(FloorChange::NoPump),
        ["may-stand"] => Ok(FloorChange::MayStand),
        ["minimum", _] => percent(extra(1)).map(FloorChange::Minimum),
        ["stop", "none"] => Ok(FloorChange::Stop(None)),
        ["stop", _] => percent(extra(1)).map(|stop| FloorChange::Stop(Some(stop))),
        ["pump" | "minimum" | "stop", _, _, ..] => Err(speech().extra_argument(extra(2))),
        ["no-pump" | "may-stand", _, ..] => Err(speech().extra_argument(extra(1))),
        [_, ..] => Err(speech().unknown_subcommand(extra(0), &CHANGES)),
    }
}

/// A duty in per cent, from nought to a hundred, written with a point.
fn percent(value: &str) -> Result<f32, String> {
    value
        .parse::<f32>()
        .ok()
        .filter(|percent| percent.is_finite() && (0.0..=100.0).contains(percent))
        .ok_or_else(|| speech().not_a_percent(value))
}

/// The configuration with the one change of `asked` made, against the entry
/// it holds now; `None` where it holds that already.
fn changed(config: &hwcockpit_config::Config, asked: &Asked) -> Option<hwcockpit_config::Config> {
    let entry = config
        .controls
        .get(&asked.control)
        .cloned()
        .unwrap_or_default();
    let next: ControlConfig = asked.change.applied(&entry);
    if next == entry {
        return None;
    }
    let mut config = config.clone();
    config.controls.insert(asked.control.clone(), next);
    Some(config)
}

/// Makes the change, or says why not with its own exit code.
pub(crate) fn run<T: Transport>(client: &mut Client<T>, asked: &Asked) -> Result<(), Problem> {
    let words = speech();
    let layout: Layout = client.call("sensors.list", json!({}), ANSWER_WITHIN)?;
    if !layout
        .controls
        .iter()
        .any(|control| control.id == asked.control)
    {
        eprintln!("{}", words.unknown_output(&asked.control));
        return Err(Problem::Ending(UNKNOWN_OUTPUT));
    }
    let stored: ConfigResult = client.call("config.get", json!({}), ANSWER_WITHIN)?;
    let Some(config) = changed(&stored.config, asked) else {
        say!("{}", words.floor_already(&asked.control, asked.change));
        return Ok(());
    };
    let answer: Result<ConfigStored, ClientError> = client.call(
        "config.put",
        json!({ "base_revision": stored.revision, "config": config }),
        ANSWER_WITHIN,
    );
    match answer {
        Ok(_) => {
            say!("{}", words.floor_changed(&asked.control, asked.change));
            Ok(())
        }
        Err(ClientError::Refused(error)) => match ending_of(&error.message) {
            Some(code) => {
                let manage = error
                    .data
                    .as_ref()
                    .is_some_and(|data| data["required"] == "manage");
                match code {
                    UNAUTHORIZED if manage => {
                        eprintln!("{}", words.needs_right(Deed::Floor));
                        eprintln!("{}", words.then_as_administrator(None));
                    }
                    // A session that may not even operate: refused as every
                    // change of it is.
                    UNAUTHORIZED => {
                        eprintln!("{}", words.refused_by_service(&words.refusal(&error)));
                    }
                    CONFLICT => eprintln!("{}", words.floor_conflict()),
                    UNKNOWN_OUTPUT => eprintln!("{}", words.unknown_output(&asked.control)),
                    _ => eprintln!("{}", words.floor_invalid(&words.refusal(&error))),
                }
                Err(Problem::Ending(code))
            }
            None => Err(ClientError::Refused(error).into()),
        },
        Err(other) => Err(other.into()),
    }
}

/// The exit code a refusal of the store ends with, where it has one of its own
/// (ADR-0263); nothing for the rest, which ends as every refusal does.
fn ending_of(message: &str) -> Option<i32> {
    match message {
        "unauthorized" => Some(UNAUTHORIZED),
        "conflict" => Some(CONFLICT),
        "not_found" => Some(UNKNOWN_OUTPUT),
        "validation_failed" | "needs_confirmation" | "invalid_params" => Some(INVALID),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hwcockpit_config::{Config, FanRole};

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_owned).collect()
    }

    const OUTPUT: &str = "lpc/nct6798d/control/1";

    fn asked(change: FloorChange) -> Asked {
        Asked {
            control: OUTPUT.to_owned(),
            change,
        }
    }

    /// ADR-0263: each change of the closed set is read, in any case.
    #[test]
    fn each_change_of_the_closed_set_is_read() {
        let read = |change: &str| parse(&words(&format!("{OUTPUT} {change}")));
        assert_eq!(read("pump off"), Ok(asked(FloorChange::PumpOff)));
        assert_eq!(read("Pump OFF"), Ok(asked(FloorChange::PumpOff)));
        assert_eq!(read("no-pump"), Ok(asked(FloorChange::NoPump)));
        assert_eq!(read("may-stand"), Ok(asked(FloorChange::MayStand)));
        assert_eq!(read("minimum 20"), Ok(asked(FloorChange::Minimum(20.0))));
        assert_eq!(read("minimum 12.5"), Ok(asked(FloorChange::Minimum(12.5))));
        assert_eq!(read("minimum 0"), Ok(asked(FloorChange::Minimum(0.0))));
        assert_eq!(read("stop 100"), Ok(asked(FloorChange::Stop(Some(100.0)))));
        assert_eq!(read("stop none"), Ok(asked(FloorChange::Stop(None))));
    }

    /// What the window writes is what this reads (`FloorChange::words`).
    #[test]
    fn the_window_s_words_are_read_as_the_change_they_name() {
        for change in [
            FloorChange::PumpOff,
            FloorChange::NoPump,
            FloorChange::MayStand,
            FloorChange::Minimum(33.3),
            FloorChange::Stop(Some(17.0)),
            FloorChange::Stop(None),
        ] {
            let mut arguments = vec![OUTPUT.to_owned()];
            arguments.extend(change.words());
            assert_eq!(parse(&arguments), Ok(asked(change)));
        }
    }

    /// Anything outside the set is refused, with the sentence that names
    /// what was not understood - nothing is stored on a guess.
    #[test]
    fn anything_outside_the_closed_set_is_refused() {
        let refused = |line: &str| parse(&words(line)).expect_err(line);
        assert_eq!(refused(""), speech().which_output());
        assert_eq!(refused("--all"), speech().unknown_option("--all"));
        assert_eq!(refused(OUTPUT), speech().which_floor_change());
        assert_eq!(
            refused(&format!("{OUTPUT} pump")),
            speech().which_floor_change()
        );
        assert_eq!(
            refused(&format!("{OUTPUT} pump on")),
            speech().unknown_value("on", &["off"])
        );
        assert_eq!(
            refused(&format!("{OUTPUT} role case")),
            speech().unknown_subcommand("role", &CHANGES)
        );
        assert_eq!(
            refused(&format!("{OUTPUT} minimum")),
            speech().which_floor_change()
        );
        for value in ["101", "-1", "NaN", "inf", "zwanzig", "20%", "12,5"] {
            assert_eq!(
                refused(&format!("{OUTPUT} minimum {value}")),
                speech().not_a_percent(value),
                "{value}"
            );
            assert_eq!(
                refused(&format!("{OUTPUT} stop {value}")),
                speech().not_a_percent(value),
                "{value}"
            );
        }
        assert_eq!(
            refused(&format!("{OUTPUT} may-stand now")),
            speech().extra_argument("now")
        );
        assert_eq!(
            refused(&format!("{OUTPUT} no-pump here")),
            speech().extra_argument("here")
        );
        assert_eq!(
            refused(&format!("{OUTPUT} minimum 20 30")),
            speech().extra_argument("30")
        );
        assert_eq!(
            refused(&format!("{OUTPUT} pump off now")),
            speech().extra_argument("now")
        );
    }

    /// Each change touches its own field of its own output, and nothing
    /// else of the configuration; a change the entry holds already is none.
    #[test]
    fn each_change_touches_only_its_own_field_of_its_own_output() {
        let mut config = Config::default();
        let other = "lpc/nct6798d/control/2";
        for id in [OUTPUT, other] {
            let entry = config.controls.entry(id.to_owned()).or_default();
            entry.role = Some(FanRole::Pump);
            entry.zero_rpm_allowed = Some(false);
            entry.pump_ruled_out = Some(false);
            entry.params.minimum = 60.0;
            entry.params.start = Some(45.0);
            entry.params.stop = Some(30.0);
            entry.name = Some("Pumpe".to_owned());
        }
        for change in [
            FloorChange::PumpOff,
            FloorChange::NoPump,
            FloorChange::MayStand,
            FloorChange::Minimum(20.0),
            FloorChange::Stop(Some(25.0)),
            FloorChange::Stop(None),
        ] {
            let asked = Asked {
                control: OUTPUT.to_owned(),
                change,
            };
            let next = changed(&config, &asked).expect("a change");
            let mut expected = config.clone();
            expected
                .controls
                .insert(OUTPUT.to_owned(), change.applied(&config.controls[OUTPUT]));
            assert_eq!(next, expected, "{change:?}");
            assert_eq!(next.controls[other], config.controls[other], "{change:?}");
            // Made once more, it is no change.
            assert_eq!(changed(&next, &asked), None, "{change:?}");
        }
        // An output the file says nothing of gets an entry with that one
        // field.
        let asked = Asked {
            control: "lpc/nct6798d/control/3".to_owned(),
            change: FloorChange::MayStand,
        };
        let next = changed(&config, &asked).expect("a change");
        assert_eq!(
            next.controls["lpc/nct6798d/control/3"],
            ControlConfig {
                zero_rpm_allowed: Some(true),
                ..ControlConfig::default()
            }
        );
    }

    /// The refusals with an exit code of their own, each its own; every other
    /// refusal ends as every refusal does (ADR-0263).
    #[test]
    fn each_refusal_ends_with_its_own_code() {
        assert_eq!(ending_of("unauthorized"), Some(UNAUTHORIZED));
        assert_eq!(ending_of("conflict"), Some(CONFLICT));
        assert_eq!(ending_of("not_found"), Some(UNKNOWN_OUTPUT));
        assert_eq!(ending_of("validation_failed"), Some(INVALID));
        assert_eq!(ending_of("needs_confirmation"), Some(INVALID));
        assert_eq!(ending_of("invalid_params"), Some(INVALID));
        assert_eq!(ending_of("config_sealed"), None);
        assert_eq!(ending_of("busy"), None);
    }
}
