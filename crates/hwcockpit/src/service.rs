// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `hwcockpit service stop|start|restart|start-type` - the service, through
//! Windows' own service control (F-043, ADR-0027; the last two since
//! ADR-0129).
//!
//! Not through the protocol: stopping a service is Windows' business, and the
//! service hands every fan back on its way out (F-006). Both take
//! administrator rights. Without them this says so and how to get them, and
//! does not elevate itself: a command line that opens a UAC prompt
//! unasked stops a script in its tracks.

use std::time::Duration;

use hwcockpit_ipc::exit_code::SERVICE_HELD;
use hwcockpit_platform::scm::{self, Controlled, StartType};

use crate::words::speech;
use crate::{FAILED, OK};

/// The name the service is installed under - the one the installation
/// registers, not a second spelling of it.
const SERVICE: &str = hwcockpit_platform::registration::SERVICE_NAME;

/// How long a stop or a start is waited for.
///
/// The service asks for five seconds to hand the fans back; a start
/// enumerates the hardware. Thirty is generous for both, and a script that
/// waited longer would be waiting for something that is not coming.
const WITHIN: Duration = Duration::from_secs(30);

/// What was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asked {
    /// Stop the service.
    Stop,
    /// Start it.
    Start,
    /// Stop it and start it again (ADR-0129).
    Restart,
    /// Set how it starts (ADR-0129).
    StartType(StartType),
}

/// Reads `service stop|start|restart` and `service start-type <how>`.
pub(crate) fn parse(arguments: &[String]) -> Result<Asked, String> {
    match arguments {
        [verb] => match verb.as_str() {
            "stop" => Ok(Asked::Stop),
            "start" => Ok(Asked::Start),
            "restart" => Ok(Asked::Restart),
            "start-type" => Err(speech().which_start_type().to_owned()),
            other => {
                Err(speech().unknown_subcommand(other, &["stop", "start", "restart", "start-type"]))
            }
        },
        // The English words since 2026-10-21; the German ones the window
        // called this with until that day are still read, and no longer
        // shown.
        [verb, how] if verb == "start-type" => match how.as_str() {
            "automatic" | "automatisch" => Ok(Asked::StartType(StartType::Automatic)),
            "manual" | "manuell" => Ok(Asked::StartType(StartType::Manual)),
            "disabled" | "deaktiviert" => Ok(Asked::StartType(StartType::Disabled)),
            other => Err(speech().unknown_start_type(other, &["automatic", "manual", "disabled"])),
        },
        [] => Err(speech().what_of_service().to_owned()),
        [_, extra, ..] => Err(speech().extra_argument(extra)),
    }
}

/// Asks Windows, and says how it went. Returns the exit code.
pub(crate) fn run(asked: Asked) -> i32 {
    let (verb, answer) = match asked {
        Asked::Stop => ("stop", scm::stop(SERVICE, WITHIN)),
        Asked::Start => ("start", scm::start(SERVICE, WITHIN)),
        // A stop and a start, each said as it would be alone. A stop that
        // did not work ends it there: starting a service that is still on
        // its way out is asking Windows for something it will refuse.
        Asked::Restart => {
            let stopped = run(Asked::Stop);
            return if stopped == OK {
                run(Asked::Start)
            } else {
                stopped
            };
        }
        Asked::StartType(how) => return set_start_type(how),
    };
    let words = speech();
    let controlled = match answer {
        Ok(controlled) => controlled,
        Err(problem) => {
            eprintln!("{}", words.scm_failed(&problem));
            return FAILED;
        }
    };

    match (asked, controlled) {
        (Asked::Stop, Controlled::Done) => {
            say!("{}", words.service_stopped());
            OK
        }
        (Asked::Stop, Controlled::Already) => {
            say!("{}", words.service_not_running());
            OK
        }
        (Asked::Start, Controlled::Done) => {
            say!("{}", words.service_running());
            OK
        }
        (Asked::Start, Controlled::Already) => {
            say!("{}", words.service_already_running());
            OK
        }
        // `run` handed these two on before it asked Windows anything, so
        // nothing of theirs arrives here; the arm is for the compiler.
        (Asked::Restart | Asked::StartType(_), Controlled::Done | Controlled::Already) => OK,
        (_, Controlled::NotInstalled) => {
            eprintln!("{}", words.service_not_installed(SERVICE));
            FAILED
        }
        (_, Controlled::Denied) => {
            eprintln!("{}", words.needs_administrator());
            eprintln!(
                "{}",
                words.as_administrator(&format!("hwcockpit service {verb}"))
            );
            FAILED
        }
        (_, Controlled::Disabled) => {
            eprintln!("{}", words.service_disabled());
            FAILED
        }
        (_, Controlled::Ended(code)) => {
            eprintln!("{}", ended_said(code, words));
            ended_code(code)
        }
        (_, Controlled::StillPending) => {
            // The other two never get here: `run` hands them on above.
            let stopping = matches!(asked, Asked::Stop);
            eprintln!(
                "{}",
                words.service_pending(WITHIN.as_secs(), stopping, SERVICE)
            );
            FAILED
        }
    }
}

/// What is said of a service that started and ended again with `code`.
///
/// Another run of the service holding the hardware has a sentence of its own
/// (ADR-0248; `hwcockpit_ipc::service_exit::ALREADY_RUNNING`): what helps is
/// to end that run, and the run that ended wrote no log to look in - where
/// it is said is the Windows event log. Every other code points at the log.
fn ended_said(code: u32, words: &dyn crate::words::Words) -> String {
    if held(code) {
        words.service_held_by_another_run().to_owned()
    } else {
        words.service_ended(code)
    }
}

/// The exit code for a service that started and ended again with `code`:
/// [`SERVICE_HELD`] where another run of the service holds the hardware, so
/// that the window, which runs this elevated and has nothing but the code,
/// can say so in a sentence of its own (decided on 2026-11-15); [`FAILED`]
/// for every other code.
fn ended_code(code: u32) -> i32 {
    if held(code) { SERVICE_HELD } else { FAILED }
}

/// Whether the service ended with the code of a run turned away by another
/// one (`hwcockpit_ipc::service_exit::ALREADY_RUNNING`, ADR-0248).
fn held(code: u32) -> bool {
    i64::from(code) == i64::from(hwcockpit_ipc::service_exit::ALREADY_RUNNING)
}

/// Sets how the service starts, and says what that means.
///
/// "Deaktiviert" is the one setting from which neither this command's
/// `start` nor the window's button brings the service back, so the sentence
/// after it says how to undo it.
///
/// The receipt is the window's, with Windows' own word for the type in it,
/// and what "Automatisch" and "Deaktiviert" mean is said as the window's
/// hint says it (`start_type_changed`, `start_type_means` in `words/de.rs`).
/// `word` is the one the command is called with, for the line that says how
/// to repeat it.
fn set_start_type(how: StartType) -> i32 {
    let word = match how {
        StartType::Automatic => "automatic",
        StartType::Manual => "manual",
        StartType::Disabled => "disabled",
        // `parse` offers no word for it.
        StartType::Other => return FAILED,
    };
    let words = speech();
    match scm::set_start_type(SERVICE, how) {
        Ok(Controlled::Done) => {
            say!(
                "{} {}",
                words.start_type_changed(words.start_type_name(how)),
                words.start_type_means(how)
            );
            OK
        }
        Ok(Controlled::NotInstalled) => {
            eprintln!("{}", words.service_not_installed(SERVICE));
            FAILED
        }
        Ok(Controlled::Denied) => {
            eprintln!("{}", words.needs_administrator());
            eprintln!(
                "{}",
                words.as_administrator(&format!("hwcockpit service start-type {word}"))
            );
            FAILED
        }
        Ok(other) => {
            eprintln!("{}", words.start_type_not_set(&format!("{other:?}")));
            FAILED
        }
        Err(problem) => {
            eprintln!("{}", words.scm_failed(&problem));
            FAILED
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(words: &[&str]) -> Vec<String> {
        words.iter().map(|&word| word.to_owned()).collect()
    }

    /// ADR-0248: a service that ended because another run holds the
    /// hardware is said in a sentence of its own, in both languages - not by
    /// its number with a pointer to a log it never wrote - and ends the
    /// command with [`SERVICE_HELD`]; any other code is said by its number
    /// and ends it with [`FAILED`], as before.
    #[test]
    fn a_service_turned_away_by_another_run_is_said_so() {
        use crate::words::{English, German, Words};

        let held = u32::try_from(hwcockpit_ipc::service_exit::ALREADY_RUNNING).expect("a code");
        assert_eq!(held, 13);
        for words in [&German as &dyn Words, &English] {
            let said = ended_said(held, words);
            assert_eq!(said, words.service_held_by_another_run());
            assert!(said.contains("--console"), "{said}");
            assert!(
                said.contains("HardwareCockpit") && said.contains("32"),
                "{said}"
            );
            assert_eq!(ended_said(9, words), words.service_ended(9));
        }
        // And ended with a code of its own, which the window says in words
        // of its own (decided on 2026-11-15); any other code is a failure.
        assert_eq!(ended_code(held), SERVICE_HELD);
        assert_eq!(SERVICE_HELD, 6);
        assert_eq!(ended_code(9), FAILED);
        assert_eq!(ended_code(0), FAILED);
        assert!(
            German
                .service_held_by_another_run()
                .contains("Windows-Ereignisprotokoll")
        );
        assert!(
            English
                .service_held_by_another_run()
                .contains("Windows event log")
        );
    }

    #[test]
    fn the_verbs_are_read() {
        assert_eq!(parse(&arguments(&["stop"])), Ok(Asked::Stop));
        assert_eq!(parse(&arguments(&["start"])), Ok(Asked::Start));
        assert_eq!(parse(&arguments(&["restart"])), Ok(Asked::Restart));
    }

    /// The English words, and the German ones still read beside them.
    #[test]
    fn the_start_types_are_read_by_their_english_and_german_words() {
        for (word, how) in [
            ("automatic", StartType::Automatic),
            ("manual", StartType::Manual),
            ("disabled", StartType::Disabled),
            ("automatisch", StartType::Automatic),
            ("manuell", StartType::Manual),
            ("deaktiviert", StartType::Disabled),
        ] {
            assert_eq!(
                parse(&arguments(&["start-type", word])),
                Ok(Asked::StartType(how))
            );
        }
    }

    #[test]
    fn anything_else_is_refused() {
        assert!(parse(&[]).is_err());
        assert!(parse(&arguments(&["pause"])).is_err());
        assert!(parse(&arguments(&["stop", "now"])).is_err());
        // A start type has to be named, and by a word this knows: the way
        // drivers start is not a setting anybody is offered.
        assert!(parse(&arguments(&["start-type"])).is_err());
        assert!(parse(&arguments(&["start-type", "boot"])).is_err());
        assert!(parse(&arguments(&["start-type", "manual", "now"])).is_err());
    }
}
