// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `hwcockpit log-level` - how much the service writes to its log (ADR-0017).
//!
//! Without an argument it says what the level is and where the files are;
//! with one it changes it. Changing it takes the right to manage, which only
//! an elevated session has (ADR-0006) - this command is also what the
//! interface runs, elevated through UAC, when somebody changes the level on
//! its settings page. That is why the outcome is in the exit code as well as
//! in words: an elevated process started from a window has no console anybody
//! reads.

use hwcockpit_config::{Config, LogLevel};
use hwcockpit_ipc::{Client, ClientError, HelloResult, Transport};
use hwcockpit_ipc::{ConfigResult, ConfigStored, Right, SystemInfo};
use serde_json::json;

use crate::connection::{ANSWER_WITHIN, Problem};
use crate::words::{Deed, speech};

/// How often a change is tried again when somebody else stored one in
/// between. Each try starts from what is in force, so a second one almost
/// always does it; more than a few means something keeps writing, and saying
/// so beats trying for ever.
const ATTEMPTS: usize = 3;

/// Reads `log-level [<level>]`.
///
/// `None` asks what the level is. The levels are read in the words of the
/// data model, in any case, and - no longer shown since 2026-10-21, when
/// every word the command line takes became English - in the German the
/// interface shows.
pub(crate) fn parse(arguments: &[String]) -> Result<Option<LogLevel>, String> {
    match arguments {
        [] => Ok(None),
        [level] => match level.to_lowercase().as_str() {
            "error" | "fehler" => Ok(Some(LogLevel::Error)),
            "warn" | "warnung" => Ok(Some(LogLevel::Warn)),
            "info" => Ok(Some(LogLevel::Info)),
            "debug" | "ausführlich" => Ok(Some(LogLevel::Debug)),
            other => Err(speech().unknown_log_level(other, &["error", "warn", "info", "debug"])),
        },
        [_, extra, ..] => Err(speech().extra_argument(extra)),
    }
}

/// Shows the level, or changes it.
pub(crate) fn run<T: Transport>(
    client: &mut Client<T>,
    greeting: &HelloResult,
    wanted: Option<LogLevel>,
) -> Result<(), Problem> {
    let info: SystemInfo = client.call("system.info", json!({}), ANSWER_WITHIN)?;
    let Some(wanted) = wanted else {
        let stored: ConfigResult = client.call("config.get", json!({}), ANSWER_WITHIN)?;
        show(&stored.config, &info);
        return Ok(());
    };

    if !greeting.rights.contains(&Right::Manage) {
        refused();
        return Err(Problem::Failed);
    }
    for _ in 0..ATTEMPTS {
        let stored: ConfigResult = client.call("config.get", json!({}), ANSWER_WITHIN)?;
        if level_of(&stored.config) == wanted {
            say!("{}", speech().log_level_already(wanted));
            return Ok(());
        }
        let mut config = stored.config;
        config.general.log_level = Some(wanted);
        let answer: Result<ConfigStored, ClientError> = client.call(
            "config.put",
            json!({ "base_revision": stored.revision, "config": config }),
            ANSWER_WITHIN,
        );
        match answer {
            Ok(_) => {
                say!("{}", speech().log_level_changed(wanted));
                if info.logging.overridden {
                    say!("{}", speech().log_level_overridden());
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

/// The level a configuration asks for; absent is the default.
fn level_of(config: &Config) -> LogLevel {
    config.general.log_level.unwrap_or_default()
}

/// Prints the level and where it goes.
fn show(config: &Config, info: &SystemInfo) {
    let words = speech();
    let level = level_of(config);
    say!(
        "{}",
        words.log_level_line(level, level == LogLevel::default())
    );
    say!(
        "{}",
        words.log_files_line(info.logging.directory.as_deref())
    );
    if info.logging.overridden {
        say!("{}", words.log_level_overridden());
    }
}

/// Says why a change was not made, and how it would be.
fn refused() {
    eprintln!("{}", speech().needs_right(Deed::LogLevel));
    eprintln!("{}", speech().then_as_administrator(None));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn without_a_level_it_only_asks() {
        assert_eq!(parse(&[]), Ok(None));
    }

    /// The data model's words and the interface's, whichever comes to mind.
    #[test]
    fn levels_are_read_in_either_language_and_any_case() {
        assert_eq!(parse(&words("debug")), Ok(Some(LogLevel::Debug)));
        assert_eq!(parse(&words("Ausführlich")), Ok(Some(LogLevel::Debug)));
        assert_eq!(parse(&words("WARNUNG")), Ok(Some(LogLevel::Warn)));
        assert_eq!(parse(&words("fehler")), Ok(Some(LogLevel::Error)));
        assert_eq!(parse(&words("info")), Ok(Some(LogLevel::Info)));
    }

    /// The refusal offers the data model's words only (2026-10-21).
    #[test]
    fn the_refusal_names_the_english_words() {
        let refused = parse(&words("laut")).expect_err("refused");
        assert!(
            refused.ends_with("Möglich sind error, warn, info und debug."),
            "{refused}"
        );
    }

    #[test]
    fn anything_else_is_named_back() {
        assert!(
            parse(&words("laut"))
                .err()
                .is_some_and(|sentence| sentence.contains("laut"))
        );
        assert!(
            parse(&words("info debug"))
                .err()
                .is_some_and(|sentence| sentence.contains("debug"))
        );
    }
}
