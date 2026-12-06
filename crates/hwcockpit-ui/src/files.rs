// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The configuration as a file (F-041, ADR-0023).
//!
//! The window reads and writes the file, in the person's own account, and the
//! service stores what it is sent (ADR-0008). The window never names a path:
//! the system's dialog asks, and only the file picked there is touched. What
//! the window gets back is the document and what it holds, or why it cannot
//! be imported - the same codes the service would answer with, so the window
//! says both the same way.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use hwcockpit_config::{Config, ConfigError, Issue, IssueCode};
use serde::Serialize;
use serde_json::{Value, json};

use crate::bridge::{Failure, FailureCode};

// The titles of the dialogs and the names of their filters are in the
// language's table (`words::Host`: `export_title`, `import_title`,
// `config_filter`, `report_title`, `report_filter`). The extensions are not
// words and stay here.

/// The extension of a configuration file.
pub(crate) const FILTER_EXTENSIONS: &[&str] = &["json"];

/// The extension of a report.
pub(crate) const REPORT_EXTENSIONS: &[&str] = &["txt"];

/// The name a proof run's record is offered under: the one the service kept
/// it under (`proof-<chip>-<date>.txt`), held to letters, digits and dashes
/// so that nothing in it can lead the dialog elsewhere.
pub(crate) fn record_name(name: &str) -> String {
    let stem = name.strip_suffix(".txt").unwrap_or(name);
    let stem: String = stem
        .chars()
        .map(|letter| {
            if letter.is_ascii_alphanumeric() || letter == '-' {
                letter
            } else {
                '-'
            }
        })
        .collect();
    let stem = stem.trim_matches('-');
    if stem.is_empty() {
        "hwcockpit-proof.txt".to_owned()
    } else {
        format!("{stem}.txt")
    }
}

/// The name a report is offered under: the report's own token and the date,
/// so two reports do not land on top of each other in somebody's downloads.
///
/// The token and not the machine's name: a file called
/// `hwcockpit-report-OFFICE-PC.txt` says whose it is before anybody opens it,
/// and reports are written to be sent.
pub(crate) fn report_name(report: &str, date: Option<(u16, u16, u16)>) -> String {
    let machine: String = report
        .chars()
        .map(|letter| {
            if letter.is_ascii_alphanumeric() || letter == '-' {
                letter
            } else {
                '-'
            }
        })
        .collect();
    let machine = machine.trim_matches('-');
    let stem = if machine.is_empty() {
        "unknown"
    } else {
        machine
    };
    match date {
        Some((year, month, day)) => {
            format!("hwcockpit-report-{stem}-{year:04}-{month:02}-{day:02}.txt")
        }
        None => format!("hwcockpit-report-{stem}.txt"),
    }
}

/// Largest file that is read.
///
/// A message to the service may be four mebibytes (`ipc.md`, section 2), and
/// the document travels inside one. Three leaves room for the rest - and is
/// hundreds of times what a machine with every fan on its own curve needs.
pub(crate) const LARGEST_FILE: u64 = 3 * 1024 * 1024;

/// A file picked for importing, read and understood.
#[derive(Debug, Serialize)]
pub(crate) struct Opened {
    /// Its name, without the folder it is in: what the window shows.
    pub(crate) file: String,
    /// The document as it was read. This is what the service is sent; it
    /// migrates it itself.
    pub(crate) document: Value,
    /// The same, migrated and checked here as the service will, for the
    /// summary the window shows before anything is replaced.
    pub(crate) config: Config,
}

/// The name an export is offered under, dated so that one backup does not
/// replace the last: `hwcockpit-konfiguration-2026-09-22.json`. `stem` is the
/// front of it in the language the program speaks (`words::Host`,
/// `export_stem`).
pub(crate) fn export_name(stem: &str, date: Option<(u16, u16, u16)>) -> String {
    match date {
        Some((year, month, day)) => {
            format!("{stem}-{year:04}-{month:02}-{day:02}.json")
        }
        None => format!("{stem}.json"),
    }
}

/// How many exports of one run are remembered for showing in their folder.
///
/// More than the last one, because a receipt that offers something stays
/// until it is closed (`timed`): two exports leave two receipts standing, and
/// the older one's button would otherwise be refused for a file this window
/// wrote a minute ago. A handful and not all of them, so that nothing here
/// grows with the hours the program runs.
pub(crate) const EXPORTS_KEPT: usize = 8;

/// One exported file: where it is, and the words the window was told it in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Export {
    /// What `config_export` answered - the path as it is displayed.
    shown: String,
    /// The path the file was written to, as the dialog handed it over.
    path: PathBuf,
}

impl Export {
    /// An export, by the path it went to and the answer that named it.
    pub(crate) fn new(shown: impl Into<String>, path: impl Into<PathBuf>) -> Self {
        Self {
            shown: shown.into(),
            path: path.into(),
        }
    }
}

/// The files exported in this run of the program, oldest first.
///
/// The one list `folder_reveal` may show a file from. It lives in the process
/// and nowhere else: a path is on it because this window wrote a file there
/// after the person picked the place in the system's own dialog, and for no
/// other reason. Gone with the program, on purpose - what was exported
/// yesterday has no receipt standing in the window today.
#[derive(Debug, Default)]
pub(crate) struct Exports(Mutex<Vec<Export>>);

impl Exports {
    /// Remembers an export that was written.
    pub(crate) fn note(&self, export: Export) {
        let mut list = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        noted(&mut list, export);
    }

    /// The file behind a path the window names, where this window exported it.
    pub(crate) fn find(&self, asked: &str) -> Option<PathBuf> {
        let list = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        revealable(asked, &list).map(Path::to_path_buf)
    }
}

/// Adds an export to the list, and lets the oldest go beyond
/// [`EXPORTS_KEPT`]. The same place written a second time is one entry, and
/// the newest.
fn noted(list: &mut Vec<Export>, export: Export) {
    list.retain(|known| known.shown != export.shown);
    list.push(export);
    if list.len() > EXPORTS_KEPT {
        let surplus = list.len() - EXPORTS_KEPT;
        list.drain(..surplus);
    }
}

/// The file to show for a path the window asks for: the one this window
/// exported under exactly those words, or none.
///
/// The whole check, and deliberately a dull one. The window's string is
/// compared and never used: what is shown is the path the dialog handed
/// this host, found by the answer the host itself gave. Compared letter for
/// letter - no folding of case, no resolving of `..`, no reading of the file
/// system - so nothing the window can spell reaches a place the list does not
/// hold, and a path that merely *names the same file* another way is refused
/// like any other this window never said.
pub(crate) fn revealable<'a>(asked: &str, exports: &'a [Export]) -> Option<&'a Path> {
    exports
        .iter()
        .rev()
        .find(|export| export.shown == asked)
        .map(|export| export.path.as_path())
}

/// Reads a file to import, and says why it cannot be where it cannot.
///
/// Checked here as far as a file alone can be - the shape, the version, the
/// contents - so the window can say what is wrong before anybody confirms
/// anything. What this machine has to say about it (ADR-0022) the service
/// adds when it is sent.
pub(crate) fn read(path: &Path) -> Result<(Value, Config), Failure> {
    let size = std::fs::metadata(path)
        .map_err(|error| Failure::logged(FailureCode::ReadFailed, &error))?
        .len();
    if size > LARGEST_FILE {
        return Err(failure(
            FailureCode::FileTooLarge,
            json!({ "size": size, "largest": LARGEST_FILE }),
        ));
    }
    // Read no further than the limit, whatever the file grew to since its size
    // was asked.
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(
            std::fs::File::open(path)
                .map_err(|error| Failure::logged(FailureCode::ReadFailed, &error))?,
            LARGEST_FILE.saturating_add(1),
        ),
        &mut bytes,
    )
    .map_err(|error| Failure::logged(FailureCode::ReadFailed, &error))?;
    if bytes.len() as u64 > LARGEST_FILE {
        return Err(failure(
            FailureCode::FileTooLarge,
            json!({ "size": bytes.len(), "largest": LARGEST_FILE }),
        ));
    }
    let Ok(text) = String::from_utf8(bytes) else {
        return Err(Failure::of(FailureCode::NotJson));
    };
    // A byte order mark is what an editor on Windows likes to put in front, and
    // it is not part of the JSON. Where the parser stopped, as numbers as well
    // as in its sentence: the window says it in German and keeps the sentence
    // for the details.
    let document: Value =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|error| {
            failure(
                FailureCode::NotJson,
                json!({
                    "message": error.to_string(),
                    "line": error.line(),
                    "column": error.column(),
                }),
            )
        })?;

    match hwcockpit_config::from_value(document.clone()) {
        Ok(config) => Ok((document, config)),
        Err(ConfigError::TooNew { found, supported }) => Err(failure(
            FailureCode::UnsupportedVersion,
            json!({ "found": found, "supported": supported }),
        )),
        Err(ConfigError::Invalid(issues)) => Err(failure(
            FailureCode::ValidationFailed,
            json!({ "issues": issues }),
        )),
        // No path to point at: the parser says where, in words - and the
        // code says what kind of finding it is, as the service's does.
        Err(ConfigError::Malformed(error)) => Err(failure(
            FailureCode::ValidationFailed,
            json!({ "issues": [Issue::deny("", IssueCode::Malformed, error.to_string())] }),
        )),
    }
}

fn failure(code: FailureCode, data: Value) -> Failure {
    Failure::with(code, data)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file in a directory of its own, removed with it.
    struct Scratch(PathBuf);

    impl Scratch {
        fn with(name: &str, contents: &[u8]) -> (Self, PathBuf) {
            let directory = std::env::temp_dir()
                .join(format!("hwcockpit-ui-files-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&directory).expect("a directory");
            let file = directory.join(name);
            std::fs::write(&file, contents).expect("a file");
            (Self(directory), file)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn code_of(path: &Path) -> FailureCode {
        read(path).expect_err("refused").code
    }

    /// A record's name is the service's, and nothing that is not a plain
    /// file name gets through.
    #[test]
    fn a_record_is_offered_under_the_name_it_was_kept_under() {
        assert_eq!(
            record_name("proof-it8688e-2026-10-18-14-03.txt"),
            "proof-it8688e-2026-10-18-14-03.txt"
        );
        assert_eq!(record_name("..\\..\\x.txt"), "x.txt");
        assert_eq!(record_name(""), "hwcockpit-proof.txt");
    }

    #[test]
    fn an_export_is_offered_under_the_date() {
        let stem = crate::words::Speech::default().host().export_stem;
        assert_eq!(
            export_name(stem, Some((2026, 9, 2))),
            "hwcockpit-konfiguration-2026-09-02.json"
        );
        assert_eq!(export_name(stem, None), "hwcockpit-konfiguration.json");
    }

    /// Only a file this window exported is shown, and only under the very words
    /// the export was answered with.
    #[test]
    fn only_an_exported_file_is_shown_in_its_folder() {
        let exports = [
            Export::new(
                r"C:\Users\demo\Documents\hwcockpit-konfiguration-2026-10-10.json",
                r"C:\Users\demo\Documents\hwcockpit-konfiguration-2026-10-10.json",
            ),
            Export::new(r"D:\Sicherung\lüfter.json", r"D:\Sicherung\lüfter.json"),
        ];
        assert_eq!(
            revealable(r"D:\Sicherung\lüfter.json", &exports),
            Some(Path::new(r"D:\Sicherung\lüfter.json"))
        );
        assert_eq!(
            revealable(
                r"C:\Users\demo\Documents\hwcockpit-konfiguration-2026-10-10.json",
                &exports
            ),
            Some(Path::new(
                r"C:\Users\demo\Documents\hwcockpit-konfiguration-2026-10-10.json"
            )),
            "an older export of this run still has its receipt standing"
        );

        // Whatever else the window might spell: another file, the folder
        // itself, the same file by another spelling, a path that climbs out
        // of the folder, a program, an address, nothing at all.
        for asked in [
            r"C:\Windows\System32\cmd.exe",
            r"D:\Sicherung",
            r"D:\Sicherung\",
            r"d:\sicherung\lüfter.json",
            r"D:/Sicherung/lüfter.json",
            r"D:\Sicherung\..\Sicherung\lüfter.json",
            r"D:\Sicherung\lüfter.json ",
            r"\\?\D:\Sicherung\lüfter.json",
            r"\\server\share\lüfter.json",
            "https://example.org/",
            "",
        ] {
            assert_eq!(revealable(asked, &exports), None, "{asked:?}");
        }

        // Before anything was exported there is nothing to show.
        assert_eq!(revealable(r"D:\Sicherung\lüfter.json", &[]), None);
    }

    /// What is shown is the path the dialog handed over, found by the words
    /// the window was told - not the window's string turned into a path.
    #[test]
    fn the_file_shown_is_the_one_written_not_the_one_named() {
        let exports = [Export::new("as it was displayed", r"E:\wirklich\hier.json")];
        assert_eq!(
            revealable("as it was displayed", &exports),
            Some(Path::new(r"E:\wirklich\hier.json"))
        );
        assert_eq!(revealable(r"E:\wirklich\hier.json", &exports), None);
    }

    /// The list holds the exports of this run up to a handful, the newest
    /// last, and a place written twice once.
    #[test]
    fn the_exports_of_a_run_are_kept_up_to_a_handful() {
        let mut list = Vec::new();
        for number in 0..EXPORTS_KEPT + 3 {
            let name = format!(r"C:\export\{number}.json");
            noted(&mut list, Export::new(name.clone(), name));
        }
        assert_eq!(list.len(), EXPORTS_KEPT);
        assert_eq!(
            revealable(r"C:\export\0.json", &list),
            None,
            "the oldest went"
        );
        let newest = format!(r"C:\export\{}.json", EXPORTS_KEPT + 2);
        assert!(revealable(&newest, &list).is_some());

        // Exported over the same file again: one entry, and it moved to the
        // end rather than pushing another one out.
        let again = format!(r"C:\export\{EXPORTS_KEPT}.json");
        noted(&mut list, Export::new(again.clone(), again.clone()));
        assert_eq!(list.len(), EXPORTS_KEPT);
        assert_eq!(
            list.last().map(|export| export.shown.as_str()),
            Some(&*again)
        );
        assert!(revealable(r"C:\export\3.json", &list).is_some());
    }

    /// The state the commands share answers as the list does.
    #[test]
    fn the_list_of_exports_finds_what_it_was_told() {
        let exports = Exports::default();
        assert_eq!(exports.find(r"C:\a.json"), None);
        exports.note(Export::new(r"C:\a.json", r"C:\a.json"));
        assert_eq!(
            exports.find(r"C:\a.json"),
            Some(PathBuf::from(r"C:\a.json"))
        );
        assert_eq!(exports.find(r"C:\b.json"), None);
    }

    /// What the service writes is what is read back, a byte order mark in
    /// front or not.
    #[test]
    fn an_exported_file_is_read_back() {
        let written = hwcockpit_config::to_json(&Config::default()).expect("json");
        let mut marked = "\u{feff}".as_bytes().to_vec();
        marked.extend_from_slice(written.as_bytes());
        for (name, contents) in [
            ("plain.json", written.as_bytes().to_vec()),
            ("marked.json", marked),
        ] {
            let (_scratch, file) = Scratch::with(name, &contents);
            let (document, config) = read(&file).expect("readable");
            assert_eq!(config, Config::default());
            assert_eq!(
                document["schema_version"],
                hwcockpit_config::CURRENT_SCHEMA_VERSION
            );
        }
    }

    #[test]
    fn what_cannot_be_imported_says_why() {
        let (_a, broken) = Scratch::with("broken.json", b"{\"schema_version\": 1,");
        let unparsed = read(&broken).expect_err("refused");
        assert_eq!(unparsed.code, FailureCode::NotJson);
        // Where, as numbers the window can put in a German sentence.
        let said = unparsed.data.expect("data");
        assert_eq!(said["line"], 1);
        assert!(
            said["column"].as_u64().is_some_and(|column| column > 0),
            "{said}"
        );
        assert!(said["message"].is_string(), "{said}");

        let (_b, newer) = Scratch::with(
            "newer.json",
            br#"{"schema_version": 9, "revision": 1, "general": {"cycle_ms": 1000, "history_minutes": 60}}"#,
        );
        assert_eq!(code_of(&newer), FailureCode::UnsupportedVersion);

        let (_c, strange) = Scratch::with(
            "strange.json",
            br#"{"schema_version": 1, "revision": 1, "general": {"cycle_ms": 1000, "history_minutes": 60}, "colour": "blue"}"#,
        );
        let misshapen = read(&strange).expect_err("refused");
        assert_eq!(misshapen.code, FailureCode::ValidationFailed);
        assert_eq!(
            misshapen.data.expect("data")["issues"][0]["code"],
            "malformed"
        );

        let (_d, invalid) = Scratch::with(
            "invalid.json",
            br#"{"schema_version": 1, "revision": 1, "general": {"cycle_ms": 5, "history_minutes": 60}}"#,
        );
        let refused = read(&invalid).expect_err("refused");
        assert_eq!(refused.code, FailureCode::ValidationFailed);
        let issue = &refused.data.expect("data")["issues"][0];
        assert_eq!(issue["path"], "general.cycle_ms");
        assert_eq!(issue["code"], "out_of_range");
        assert_eq!(issue["params"]["found"], 5.0);

        let (_e, text) = Scratch::with("latin1.json", &[0x7b, 0xe4, 0x7d]);
        assert_eq!(code_of(&text), FailureCode::NotJson);
    }
}
