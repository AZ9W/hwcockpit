// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `hwcockpit event-log` - whether the service writes to the Windows
//! application log (ADR-0030, ADR-0031).
//!
//! Without an argument it says how it stands; with one it changes it. Off is
//! the default: on a private machine the application log belongs to other
//! people. Where a machine is watched by somebody whose tools read that log,
//! they switch it on.
//!
//! Changing it takes the right to manage, as the log level does (ADR-0006),
//! and the interface runs exactly this command elevated when somebody
//! changes it there.

use hwcockpit_config::Config;
use hwcockpit_ipc::{Client, ClientError, HelloResult, Transport};
use hwcockpit_ipc::{ConfigResult, ConfigStored, Right};
use serde_json::json;

use crate::connection::{ANSWER_WITHIN, Problem};
use crate::words::{Deed, Switch, speech};

/// How often a change is tried again when somebody else stored one in
/// between, as for the log level.
const ATTEMPTS: usize = 3;

/// Reads `event-log [on|off]`.
///
/// `None` asks how it stands. In any case. English since 2026-10-21, as
/// every word the command line takes; the German words it took until then -
/// `ein`, `an`, `aus` - are still read, and no longer shown.
pub(crate) fn parse(arguments: &[String]) -> Result<Option<bool>, String> {
    match arguments {
        [] => Ok(None),
        [wanted] => match wanted.to_lowercase().as_str() {
            "on" | "ein" | "an" => Ok(Some(true)),
            "off" | "aus" => Ok(Some(false)),
            other => Err(speech().unknown_value(other, &["on", "off"])),
        },
        [_, extra, ..] => Err(speech().extra_argument(extra)),
    }
}

/// Shows the setting, or changes it.
pub(crate) fn run<T: Transport>(
    client: &mut Client<T>,
    greeting: &HelloResult,
    wanted: Option<bool>,
) -> Result<(), Problem> {
    let Some(wanted) = wanted else {
        let stored: ConfigResult = client.call("config.get", json!({}), ANSWER_WITHIN)?;
        show(&stored.config);
        return Ok(());
    };

    if !greeting.rights.contains(&Right::Manage) {
        refused();
        return Err(Problem::Failed);
    }
    for _ in 0..ATTEMPTS {
        let stored: ConfigResult = client.call("config.get", json!({}), ANSWER_WITHIN)?;
        if stored.config.general.event_log == wanted {
            say!("{}", speech().already(Switch::EventLog, wanted));
            return Ok(());
        }
        let mut config = stored.config;
        config.general.event_log = wanted;
        let answer: Result<ConfigStored, ClientError> = client.call(
            "config.put",
            json!({ "base_revision": stored.revision, "config": config }),
            ANSWER_WITHIN,
        );
        match answer {
            Ok(_) => {
                // The window's receipt for either way; where the entries are
                // found is this program's to add.
                say!("{}", speech().event_log_changed(wanted));
                if wanted {
                    say!("{}", speech().event_log_where());
                }
                return Ok(());
            }
            // Somebody stored a change in between. Start again from theirs.
            Err(ClientError::Refused(error)) if error.message == "conflict" => {}
            Err(ClientError::Refused(error))
                if error.message == "unauthorized"
                    && error
                        .data
                        .as_ref()
                        .is_some_and(|data| data["required"] == "manage") =>
            {
                refused();
                return Err(Problem::Failed);
            }
            Err(other) => return Err(other.into()),
        }
    }
    eprintln!("{}", speech().changed_elsewhere());
    Err(Problem::Failed)
}

/// How the setting stands, in a word.
/// Prints how it stands, and what goes there.
fn show(config: &Config) {
    let words = speech();
    let on = config.general.event_log;
    say!("{}", words.switch_line(Switch::EventLog, on, !on));
    say!("{}", words.event_log_what());
    say!("{}", words.event_log_rest());
    say!("{}", words.event_log_always());
}

/// Says why a change was not made, and how it would be.
fn refused() {
    eprintln!("{}", speech().needs_right(Deed::Switch(Switch::EventLog)));
    eprintln!("{}", speech().then_as_administrator(None));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(words: &[&str]) -> Vec<String> {
        words.iter().map(|&word| word.to_owned()).collect()
    }

    #[test]
    fn both_languages_and_any_case_are_read() {
        assert_eq!(parse(&[]), Ok(None));
        for word in ["ein", "An", "ON"] {
            assert_eq!(parse(&arguments(&[word])), Ok(Some(true)), "{word}");
        }
        for word in ["aus", "Aus", "OFF"] {
            assert_eq!(parse(&arguments(&[word])), Ok(Some(false)), "{word}");
        }
    }

    #[test]
    fn anything_else_is_refused() {
        assert!(parse(&arguments(&["vielleicht"])).is_err());
        assert!(parse(&arguments(&["ein", "aus"])).is_err());
    }

    /// The refusal offers the English words only (2026-10-21).
    #[test]
    fn the_refusal_names_the_english_words() {
        let refused = parse(&arguments(&["vielleicht"])).expect_err("refused");
        assert!(refused.ends_with("Möglich sind on und off."), "{refused}");
    }
}
