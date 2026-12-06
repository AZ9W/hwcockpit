// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `hwcockpit config` - the configuration, and the configuration as a file
//! (F-041, F-043, ADR-0023).
//!
//! Without an argument it prints what is stored. `export` writes it to a file
//! in the form the service writes its own, `import` stores a file in its
//! place - the whole configuration (ADR-0023) - and `check` says whether
//! a file would be accepted without storing it. `reload` has the service read
//! its own file again, after an administrator edited it by hand (ADR-0027).
//! `backups` lists the copies the service keeps of its file (ADR-0069), as
//! the window's dialog "Gespeicherte Stände" asks for them; putting one
//! back is the window's.
//!
//! Nothing here asks before it acts: the command line is for scripts, and a
//! question nobody is there to answer would hang one. `import` says what it
//! is about to replace instead, and the service keeps backups of what was
//! there (ADR-0008).

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use std::path::{Path, PathBuf};

use hwcockpit_config::ConfigError;
use hwcockpit_ipc::{BackupList, ConfigImported, ConfigResult, ConfigStored, ConfigVerdict, Right};
use hwcockpit_ipc::{Client, ClientError, HelloResult, RpcError, Transport};
use serde_json::{Value, json};

use crate::connection::{ANSWER_WITHIN, Problem};
use crate::words::{Deed, speech};

/// How often an import is tried again when somebody else stored a change in
/// between, as for the log level.
const ATTEMPTS: usize = 3;

/// Largest file this reads.
///
/// A message may be four mebibytes (`ipc.md`, section 2), and a document is
/// sent inside one. Three leaves room for the rest of the request - and is
/// hundreds of times what a machine with every fan on its own curve needs.
const LARGEST_FILE: u64 = 3 * 1024 * 1024;

/// What was asked for.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    /// Print the configuration as it is stored.
    Show,
    /// Write it to a file.
    Export(PathBuf),
    /// Store a file in its place - with its warnings, when they were seen
    /// (`--accept-warnings`, ADR-0039).
    Import(PathBuf, bool),
    /// Say whether a file would be accepted.
    Check(PathBuf),
    /// Have the service read its own file again.
    Reload,
    /// List the copies the service keeps of its file (ADR-0069).
    Backups,
}

/// The switch that stores a file the service only warns about (ADR-0039).
const ACCEPT_WARNINGS: &str = "--accept-warnings";

/// The second words `config` takes, as a refusal names them.
const VERBS: [&str; 5] = ["export", "import", "check", "reload", "backups"];

/// Reads `config [export|import|check <file> | reload]`, and
/// `import <file> --accept-warnings`.
pub(crate) fn parse(arguments: &[String]) -> Result<Asked, String> {
    if let [verb, rest @ ..] = arguments
        && verb == "import"
        && rest.iter().any(|argument| argument == ACCEPT_WARNINGS)
    {
        let others: Vec<String> = rest
            .iter()
            .filter(|argument| *argument != ACCEPT_WARNINGS)
            .cloned()
            .collect();
        return match others.as_slice() {
            [file] => Ok(Asked::Import(PathBuf::from(file), true)),
            [] => Err(speech().file_name_missing("hwcockpit config import")),
            [_, extra, ..] => Err(speech().extra_argument(extra)),
        };
    }
    match arguments {
        [] => Ok(Asked::Show),
        [verb] if verb == "reload" => Ok(Asked::Reload),
        [verb, extra] if verb == "reload" => Err(speech().reload_takes_nothing(extra)),
        [verb] if verb == "backups" => Ok(Asked::Backups),
        [verb, extra, ..] if verb == "backups" => Err(speech().extra_argument(extra)),
        [verb, file] => {
            let file = PathBuf::from(file);
            match verb.as_str() {
                "export" => Ok(Asked::Export(file)),
                "import" => Ok(Asked::Import(file, false)),
                // `prüfen` is the German word it took until 2026-10-21,
                // still read and no longer shown.
                "check" | "prüfen" => Ok(Asked::Check(file)),
                other => Err(speech().unknown_subcommand(other, &VERBS)),
            }
        }
        [verb] if matches!(verb.as_str(), "export" | "import" | "check" | "prüfen") => {
            Err(speech().file_name_missing(&format!("hwcockpit config {verb}")))
        }
        [verb] => Err(speech().unknown_subcommand(verb, &VERBS)),
        [_, _, extra, ..] => Err(speech().extra_argument(extra)),
    }
}

/// Carries out what was asked for.
pub(crate) fn run<T: Transport>(
    client: &mut Client<T>,
    greeting: &HelloResult,
    asked: &Asked,
) -> Result<(), Problem> {
    match asked {
        Asked::Show => show(client),
        Asked::Export(file) => export(client, file),
        Asked::Import(file, accept_warnings) => import(client, greeting, file, *accept_warnings),
        Asked::Check(file) => check(client, file),
        Asked::Reload => reload(client, greeting),
        Asked::Backups => backups(client, greeting),
    }
}

/// Lists the copies the service keeps of its file, newest first
/// (`config.backups`, ADR-0069).
///
/// Asked only with the right to manage, which the service asks for them:
/// as for `reload`, this says so in better words before the service
/// refuses.
fn backups<T: Transport>(client: &mut Client<T>, greeting: &HelloResult) -> Result<(), Problem> {
    if !greeting.rights.contains(&Right::Manage) {
        let words = speech();
        eprintln!("{}", words.needs_right(Deed::Backups));
        eprintln!(
            "{}",
            words.then_as_administrator(Some("hwcockpit config backups"))
        );
        return Err(Problem::Failed);
    }
    let list: BackupList = client.ask::<hwcockpit_ipc::methods::ConfigBackups>(
        &hwcockpit_ipc::methods::Nothing {},
        ANSWER_WITHIN,
    )?;
    for line in backup_lines(&list) {
        say!("{line}");
    }
    Ok(())
}

/// What [`backups`] prints: a heading and a line a copy - when it was
/// taken, its revision and what it holds, in the window's words
/// (`backup_holds`, `backup_damaged`, `backup_format`) - or the window's
/// sentence where there is none (`backups_none`).
fn backup_lines(list: &BackupList) -> Vec<String> {
    let words = speech();
    if list.backups.is_empty() {
        return vec![words.backups_none().to_owned()];
    }
    let mut lines = vec![words.backups_heading().to_owned()];
    for copy in &list.backups {
        let mut said = vec![words.moment(copy.taken)];
        match copy.revision {
            Some(revision) => said.push(words.revision(revision)),
            None => said.push(words.backup_damaged().to_owned()),
        }
        if let (Some(curves), Some(profiles)) = (copy.curves, copy.profiles) {
            said.push(words.backup_holds(curves, profiles));
        }
        if let Some(format) = copy.format {
            said.push(words.backup_format(format));
        }
        lines.push(format!("  {}", said.join("  ")));
    }
    lines
}

/// Prints the configuration as it came, so the output can be piped into a
/// file or a tool. Prose belongs in the other commands.
fn show<T: Transport>(client: &mut Client<T>) -> Result<(), Problem> {
    let answer: Value = client.call("config.get", json!({}), ANSWER_WITHIN)?;
    say!(
        "{}",
        serde_json::to_string_pretty(&answer).unwrap_or_else(|_| answer.to_string())
    );
    Ok(())
}

/// Writes the configuration to a file, as the service writes its own.
fn export<T: Transport>(client: &mut Client<T>, file: &Path) -> Result<(), Problem> {
    let stored: ConfigResult = client.call("config.get", json!({}), ANSWER_WITHIN)?;
    let revision = stored.revision;
    // A session that may only read is answered without the accounts
    // (ADR-0225); its export goes without them.
    let withheld = !stored.withheld.is_empty();
    let config = stored.exportable();
    let words = speech();
    let Ok(text) = hwcockpit_config::to_json(&config) else {
        eprintln!("{}", words.not_json_writable());
        return Err(Problem::Failed);
    };
    if let Err(error) = crate::files::write_whole(file, text) {
        eprintln!("{}", words.not_written(file, &error));
        return Err(Problem::Failed);
    }
    // The window's receipt, then what only this program says of an export:
    // which revision it is and what the file holds. One sentence of its own
    // until 2026-10-12, "Konfiguration (Revision …) nach … geschrieben: …".
    say!("{}", words.exported(file));
    say!(
        "{}",
        words.export_revision(revision, &words.contents(&config))
    );
    if withheld {
        say!("{}", words.exported_without_accounts());
    }
    Ok(())
}

/// Stores a file in place of the configuration (ADR-0023).
///
/// A file the service only warns about - a curve that turns a fan down as the
/// machine gets hotter - is stored only with `accept_warnings`: the command
/// line asks nobody (see the module), so the switch is the answer given in
/// advance (ADR-0039). Without it the warnings are listed, and the switch
/// named.
fn import<T: Transport>(
    client: &mut Client<T>,
    greeting: &HelloResult,
    file: &Path,
    accept_warnings: bool,
) -> Result<(), Problem> {
    let document = read(file)?;
    let words = speech();
    // What is about to be replaced, said before it is. Worked out here from
    // the file as the service will read it; a file this build cannot read is
    // left to the service to refuse, with its reasons.
    if let Ok(config) = hwcockpit_config::from_value(document.clone()) {
        say!("{}", words.importing(file, &words.contents(&config)));
    }

    for _ in 0..ATTEMPTS {
        let stored: ConfigResult = client.call("config.get", json!({}), ANSWER_WITHIN)?;
        let mut change = json!({ "base_revision": stored.revision, "config": document });
        if accept_warnings {
            change["accept_warnings"] = json!(true);
        }
        let answer: Result<ConfigImported, ClientError> =
            client.call("config.import", change, ANSWER_WITHIN);
        match answer {
            Ok(imported) => {
                // The window's receipt, which also says what the service
                // kept from before (`words::imported`), then the revision,
                // which only this program names.
                say!("{}", words.imported(&imported.kept));
                say!("{}", words.now_revision(imported.revision));
                // And what the kept level is and what this session may do -
                // the two things the window's sentence leaves out.
                if imported.kept.iter().any(|path| path == "general.log_level") {
                    say!(
                        "{}",
                        words.log_level_kept(
                            stored.config.general.log_level.unwrap_or_default(),
                            &greeting.rights
                        )
                    );
                }
                return Ok(());
            }
            // Somebody stored a change in between. The file replaces theirs
            // as it would have replaced the one before: try again from it.
            Err(ClientError::Refused(error)) if error.message == "conflict" => {}
            Err(ClientError::Refused(error)) => {
                refused(&words.not_imported(file), &error);
                return Err(Problem::Failed);
            }
            Err(other) => return Err(other.into()),
        }
    }
    eprintln!("{}", words.changed_elsewhere());
    Err(Problem::Failed)
}

/// Has the service read its own file again (ADR-0027).
///
/// Asked only with the right to manage: the file decides what every fan
/// does, and the service refuses anyone else anyway - this only says so in
/// better words.
fn reload<T: Transport>(client: &mut Client<T>, greeting: &HelloResult) -> Result<(), Problem> {
    let words = speech();
    if !greeting.rights.contains(&Right::Manage) {
        eprintln!("{}", words.needs_right(Deed::Reload));
        eprintln!(
            "{}",
            words.then_as_administrator(Some("hwcockpit config reload"))
        );
        return Err(Problem::Failed);
    }

    let answer: Result<ConfigStored, ClientError> =
        client.call("config.reload", json!({}), ANSWER_WITHIN);
    match answer {
        Ok(stored) => {
            say!("{}", words.reloaded(stored.revision));
            Ok(())
        }
        Err(ClientError::Refused(error)) if error.message == "not_found" => {
            eprintln!("{}", words.nothing_to_reload());
            Err(Problem::Failed)
        }
        Err(ClientError::Refused(error)) => {
            refused(words.reload_refused(), &error);
            eprintln!("{}", words.previous_config_holds());
            Err(Problem::Failed)
        }
        Err(other) => Err(other.into()),
    }
}

/// Says whether a file would be accepted, and stores nothing.
///
/// Read and migrated here as the service would, then asked about: the
/// service knows what this machine's sensors measure, and a file that is
/// fine on paper may still be refused for that (ADR-0022).
fn check<T: Transport>(client: &mut Client<T>, file: &Path) -> Result<(), Problem> {
    let document = read(file)?;
    let words = speech();
    let config = match hwcockpit_config::from_value(document) {
        Ok(config) => config,
        Err(ConfigError::TooNew { found, supported }) => {
            eprintln!("{}", words.too_new(Some((found, supported))));
            return Err(Problem::Failed);
        }
        Err(ConfigError::Invalid(issues)) => {
            eprintln!("{}", words.would_be_invalid(file));
            for issue in &issues {
                eprintln!("  {issue}");
            }
            return Err(Problem::Failed);
        }
        Err(ConfigError::Malformed(error)) => {
            eprintln!("{}", words.not_a_config(file, &error));
            return Err(Problem::Failed);
        }
    };

    let verdict: ConfigVerdict = client.call(
        "config.validate",
        json!({ "config": config }),
        ANSWER_WITHIN,
    )?;
    if !verdict.ok {
        eprintln!("{}", words.invalid_here(file));
        for issue in &verdict.issues {
            eprintln!("  {issue}");
        }
        return Err(Problem::Failed);
    }
    say!("{}", words.valid(file, &words.contents(&config)));
    Ok(())
}

/// Reads a file as JSON, and says why not where it cannot.
fn read(file: &Path) -> Result<Value, Problem> {
    let words = speech();
    let size = match std::fs::metadata(file) {
        Ok(metadata) => metadata.len(),
        Err(error) => {
            eprintln!("{}", words.not_opened(file, &error));
            return Err(Problem::Failed);
        }
    };
    if size > LARGEST_FILE {
        eprintln!("{}", words.too_large(file, size, LARGEST_FILE));
        return Err(Problem::Failed);
    }
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(error) => {
            eprintln!("{}", words.not_read(file, &error));
            return Err(Problem::Failed);
        }
    };
    // A byte order mark is what an editor on Windows likes to put in front,
    // and it is not part of the JSON.
    serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|error| {
        eprintln!("{}", words.not_json(file, &error));
        Problem::Failed
    })
}

/// Says why the service would not take a file, under `heading` where it
/// lists what is wrong.
fn refused(heading: &str, error: &RpcError) {
    match error.message.as_str() {
        "validation_failed" | "needs_confirmation" => {
            eprintln!("{heading}");
            let issues = error
                .data
                .as_ref()
                .and_then(|data| data.get("issues"))
                .and_then(Value::as_array);
            for issue in issues.into_iter().flatten() {
                let path = issue["path"].as_str().unwrap_or_default();
                let message = issue["message"].as_str().unwrap_or_default();
                if path.is_empty() {
                    eprintln!("  {message}");
                } else {
                    eprintln!("  {path}: {message}");
                }
            }
            if error.message == "needs_confirmation" {
                eprintln!("{}", speech().only_warnings(ACCEPT_WARNINGS));
            }
        }
        "unsupported_version" => {
            let number = |key: &str| {
                error
                    .data
                    .as_ref()
                    .and_then(|data| data.get(key))
                    .and_then(Value::as_u64)
                    .and_then(|value| u32::try_from(value).ok())
            };
            // Both versions or neither, as the window reads the same
            // refusal: a sentence with one number and a nought beside it
            // would name a version nobody wrote.
            eprintln!(
                "{}",
                speech().too_new(number("found").zip(number("supported")))
            );
        }
        _ => {
            let words = speech();
            eprintln!("{}", words.refused_by_service(&words.refusal(error)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(words: &[&str]) -> Vec<String> {
        words.iter().map(|&word| word.to_owned()).collect()
    }

    #[test]
    fn the_verbs_are_read() {
        assert_eq!(parse(&[]), Ok(Asked::Show));
        assert_eq!(
            parse(&arguments(&["export", "a.json"])),
            Ok(Asked::Export(PathBuf::from("a.json")))
        );
        assert_eq!(
            parse(&arguments(&["import", "a.json"])),
            Ok(Asked::Import(PathBuf::from("a.json"), false))
        );
        assert_eq!(
            parse(&arguments(&["check", "a.json"])),
            Ok(Asked::Check(PathBuf::from("a.json")))
        );
        // The German word, still read and no longer shown (2026-10-21).
        assert_eq!(
            parse(&arguments(&["prüfen", "a.json"])),
            Ok(Asked::Check(PathBuf::from("a.json")))
        );
        assert_eq!(parse(&arguments(&["reload"])), Ok(Asked::Reload));
        assert_eq!(parse(&arguments(&["backups"])), Ok(Asked::Backups));
        assert!(parse(&arguments(&["backups", "a.json"])).is_err());
    }

    /// ADR-0069: each copy with when it was taken, its revision and what it
    /// holds - a damaged one said as such, the one kept before a newer
    /// version moved the format on with its format - and the window's
    /// sentence where there is none.
    #[test]
    fn the_copies_are_listed_newest_first_in_the_window_s_words() {
        let list: BackupList = serde_json::from_value(json!({ "backups": [
            { "taken": 1_800_000_600, "revision": 14, "curves": 3, "profiles": 1, "format": 1 },
            { "taken": 1_800_000_000, "revision": 13, "curves": 1, "profiles": 2 },
            { "taken": 1_799_999_000 },
        ] }))
        .expect("a list");
        let lines = backup_lines(&list);
        assert_eq!(lines.len(), 4);
        assert!(lines[0].contains("der neueste zuerst"), "{}", lines[0]);
        assert_eq!(
            lines[1],
            format!(
                "  {}  Revision 14  3 Kurven, 1 Profil  vor der Umstellung · Format 1",
                speech().moment(1_800_000_600)
            )
        );
        assert_eq!(
            lines[2],
            format!(
                "  {}  Revision 13  1 Kurve, 2 Profile",
                speech().moment(1_800_000_000)
            )
        );
        assert_eq!(
            lines[3],
            format!(
                "  {}  beschädigt – nicht wiederherstellbar",
                speech().moment(1_799_999_000)
            )
        );
        let none = backup_lines(&BackupList { backups: vec![] });
        assert_eq!(none.len(), 1);
        assert!(none[0].starts_with("Es gibt keine gespeicherten Stände."));
    }

    /// The warnings of ADR-0039 can be accepted from here too, the switch
    /// before or after the file.
    #[test]
    fn an_import_may_accept_its_warnings() {
        let accepted = Ok(Asked::Import(PathBuf::from("a.json"), true));
        assert_eq!(
            parse(&arguments(&["import", "a.json", "--accept-warnings"])),
            accepted
        );
        assert_eq!(
            parse(&arguments(&["import", "--accept-warnings", "a.json"])),
            accepted
        );
        assert!(parse(&arguments(&["import", "--accept-warnings"])).is_err());
        assert!(parse(&arguments(&["export", "a.json", "--accept-warnings"])).is_err());
    }

    #[test]
    fn a_verb_without_its_file_says_so() {
        let said = parse(&arguments(&["import"])).expect_err("the file is missing");
        assert!(said.contains("Dateiname fehlt"), "{said}");
        assert!(parse(&arguments(&["open", "a.json"])).is_err());
        assert!(parse(&arguments(&["export", "a.json", "b.json"])).is_err());
        assert!(
            parse(&arguments(&["reload", "a.json"])).is_err(),
            "reload reads the service's own file, not one named here"
        );
    }
}
