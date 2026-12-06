// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The diagnostic bundle (ADR-0017): what a bug report needs, in one file
//! the person reads before handing it to anybody.
//!
//! # One text file
//!
//! Not an archive: a file anybody can open and read before sending, and no
//! dependency for packing it. Decided on 2026-10-18. Sections one after the
//! other, each under a line of its own:
//!
//! - the hardware report (`diagnostics.report`), which names no machine
//!   already;
//! - the system state (`system.info`, `system.status`) and the configuration
//!   (`config.get`), as the service answers them;
//! - the last two days of the service's log
//!   (`%ProgramData%\HardwareCockpit\logs\hwcockpitd.<date>.log`), of the window's
//!   (`%LOCALAPPDATA%\HardwareCockpit\logs\ui.<date>.log`) and of the command
//!   line's beside it (`cli.<date>.log`), the last megabyte of each.
//!
//! What the service cannot answer - it is not running, which is the most
//! frequent reason for a report - is said in its section, and the logs come
//! all the same.
//!
//! # Cleaned
//!
//! The logs name accounts and paths (ADR-0017, "Negative / cost"). Before
//! anything is shown, this session's account, its domain, the computer's
//! name and the user's profile folder are replaced, and every `user="…"` of
//! the service's log - which may name other accounts - becomes
//! `user="<account>"`. A SID that carries the identifier of a machine or a
//! domain - an account's or a group's, in the configuration's operators and
//! programs or in a log - keeps only its last number
//! (`S-1-5-21-<domain-id>-1001`), and any other one longer than the
//! well-known ones becomes `<sid>`; `S-1-5-18`, `S-1-5-32-544` and their
//! like stay readable (`sids_hidden`). Nothing is sent anywhere: the window
//! shows the file and saves it where the person says.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use std::path::{Path, PathBuf};

/// How much of one log file is kept: its end.
const LOG_TAIL: usize = 1024 * 1024;

/// How many days of each log.
const LOG_DAYS: usize = 2;

/// The names a bundle must not carry.
#[derive(Debug, Clone, Default)]
pub(crate) struct Names {
    pub(crate) account: Option<String>,
    pub(crate) domain: Option<String>,
    pub(crate) computer: Option<String>,
    pub(crate) profile: Option<String>,
}

impl Names {
    /// This session's, as Windows gives them.
    pub(crate) fn of_this_session() -> Self {
        let var = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
        Self {
            account: var("USERNAME"),
            domain: var("USERDOMAIN"),
            computer: var("COMPUTERNAME"),
            profile: var("USERPROFILE"),
        }
    }
}

/// `text` without the names: the profile folder first, then a domain and
/// account together, then each alone where it stands as a word, then every
/// `user="…"`.
pub(crate) fn cleaned(text: &str, names: &Names) -> String {
    let mut text = text.to_owned();
    if let Some(profile) = names.profile.as_deref() {
        text = replaced_ignoring_case(&text, profile, "%USERPROFILE%");
    }
    if let (Some(domain), Some(account)) = (names.domain.as_deref(), names.account.as_deref()) {
        text = replaced_ignoring_case(&text, &format!("{domain}\\{account}"), "<account>");
    }
    // The longest first: an account inside the computer's name ("ADA-DESK")
    // would otherwise leave half of it.
    let mut words = [
        (names.account.as_deref(), "<account>"),
        (names.computer.as_deref(), "<computer>"),
        (names.domain.as_deref(), "<domain>"),
    ];
    words.sort_by_key(|(name, _)| std::cmp::Reverse(name.map_or(0, str::len)));
    for (name, by) in words {
        // A name of one letter is a word in every other line.
        if let Some(name) = name.filter(|name| name.chars().count() >= 2) {
            text = replaced_as_word(&text, name, by);
        }
    }
    sids_hidden(&accounts_quoted(&text))
}

/// Every SID that names a machine, a domain, a tenant or a session, hidden;
/// the well-known ones stay.
///
/// The configuration lists the operators and the programs' accounts by SID,
/// and an account's SID carries the identifier of its machine or domain
/// (`S-1-5-21-<three numbers>-<account>`). A SID of at most two numbers after
/// its authority is one Windows gives every machine alike - SYSTEM
/// `S-1-5-18`, the administrators `S-1-5-32-544`, everyone `S-1-1-0` - and
/// says to whoever helps which group was meant, so it stays. Of a longer one
/// under `S-1-5-21` the last number stays too: it says which account of the
/// machine it was (`500` the built-in administrator, `1001` the first one
/// made) and nothing about the machine. Every other longer one - an account
/// of a tenant, a logon session, a service - becomes `<sid>`.
fn sids_hidden(text: &str) -> String {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '-');
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    let mut from = 0;
    while let Some(found) = text
        .get(from..)
        .and_then(|rest| rest.find(['S', 's']).map(|offset| from + offset))
    {
        from = found + 1;
        let before = text.get(..found).and_then(|head| head.chars().next_back());
        if word(before) {
            continue;
        }
        let Some((numbers, length)) = sid_at(text.get(found..).unwrap_or_default()) else {
            continue;
        };
        let after = text
            .get(found + length..)
            .and_then(|tail| tail.chars().next());
        if word(after) {
            continue;
        }
        // The authority, then what comes after it.
        let below = &numbers[1..];
        if below.len() <= 2 {
            continue;
        }
        out.push_str(text.get(at..found).unwrap_or_default());
        if numbers[0] == "5" && below[0] == "21" && below.len() >= 5 {
            out.push_str("S-1-5-21-<domain-id>-");
            out.push_str(below[below.len() - 1]);
        } else if numbers[0] == "5" && below[0] == "21" {
            out.push_str("S-1-5-21-<domain-id>");
        } else {
            out.push_str("<sid>");
        }
        at = found + length;
        from = at;
    }
    out.push_str(text.get(at..).unwrap_or_default());
    out
}

/// The numbers of a SID at the start of `text` - its authority and those
/// after it - and how long it is there; `None` where no SID begins.
fn sid_at(text: &str) -> Option<(Vec<&str>, usize)> {
    let rest = text
        .strip_prefix("S-1-")
        .or_else(|| text.strip_prefix("s-1-"))?;
    let mut numbers = Vec::new();
    let mut length = 4;
    let mut tail = rest;
    loop {
        let digits = tail.bytes().take_while(u8::is_ascii_digit).count();
        let Some((number, after)) = tail.split_at_checked(digits).filter(|_| digits > 0) else {
            break;
        };
        numbers.push(number);
        length += digits;
        tail = after;
        // A dash belongs to the SID only where a number follows it.
        match tail.strip_prefix('-') {
            Some(next) if next.bytes().next().is_some_and(|b| b.is_ascii_digit()) => {
                length += 1;
                tail = next;
            }
            _ => break,
        }
    }
    (!numbers.is_empty()).then_some((numbers, length))
}

/// Every occurrence of `what`, whatever its case, replaced.
fn replaced_ignoring_case(text: &str, what: &str, by: &str) -> String {
    replaced_where(text, what, by, |_, _| true)
}

/// Every occurrence of `what`, whatever its case, that stands as a word: not
/// part of a longer name.
fn replaced_as_word(text: &str, what: &str, by: &str) -> String {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    replaced_where(text, what, by, |before, after| {
        !word(before) && !word(after)
    })
}

/// Every occurrence of `what`, whatever its case, replaced where `fits` says
/// so of the characters around it.
///
/// Compared in lower case. Where lowering changes a text's length - outside
/// ASCII it can - the positions would not match the text, and only the exact
/// spelling is replaced, which is still correct, only less.
fn replaced_where(
    text: &str,
    what: &str,
    by: &str,
    fits: impl Fn(Option<char>, Option<char>) -> bool,
) -> String {
    let lower = text.to_lowercase();
    let wanted = what.to_lowercase();
    if wanted.is_empty() {
        return text.to_owned();
    }
    if lower.len() != text.len() || wanted.len() != what.len() {
        return text.replace(what, by);
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (start, _) in lower.match_indices(&wanted) {
        let end = start + wanted.len();
        if start < at {
            continue;
        }
        let (Some(head), Some(before), Some(after)) =
            (text.get(at..start), text.get(..start), text.get(end..))
        else {
            continue;
        };
        if !fits(before.chars().next_back(), after.chars().next()) {
            continue;
        }
        out.push_str(head);
        out.push_str(by);
        at = end;
    }
    out.push_str(text.get(at..).unwrap_or_default());
    out
}

/// Every `user="…"` as `user="<account>"`: the service's log names the
/// account of every connection, not only this session's.
fn accounts_quoted(text: &str) -> String {
    const OPEN: &str = "user=\"";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((head, tail)) = rest.split_once(OPEN) {
        out.push_str(head);
        out.push_str(OPEN);
        let Some((_, after)) = tail.split_once('"') else {
            rest = tail;
            break;
        };
        out.push_str("<account>\"");
        rest = after;
    }
    out.push_str(rest);
    out
}

/// The end of a file, at most [`LOG_TAIL`] bytes, from the start of a line.
fn tail_of(path: &Path) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};

    // The end only: a log of a few hundred megabytes at the level `debug` was
    // read whole to keep its last mebibyte.
    let mut file = std::fs::File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    let from = length.saturating_sub(u64::try_from(LOG_TAIL).ok()?);
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut bytes = Vec::new();
    file.take(u64::try_from(LOG_TAIL).ok()?)
        .read_to_end(&mut bytes)
        .ok()?;
    let tail = bytes.as_slice();
    // Cut into the middle of a line unless it starts at the file's start.
    let tail = if from > 0 {
        tail.iter()
            .position(|&byte| byte == b'\n')
            .map_or(tail, |line| &tail[line + 1..])
    } else {
        tail
    };
    Some(String::from_utf8_lossy(tail).into_owned())
}

/// The last [`LOG_DAYS`] files of a log in a folder, newest last: their
/// names start with `prefix.` and carry the date, so the names sort.
pub(crate) fn recent_logs(folder: &Path, prefix: &str) -> Vec<(String, String)> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut names: Vec<(String, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = entry.path();
            let log = path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("log"));
            (name.starts_with(&format!("{prefix}.")) && log).then_some((name, path))
        })
        .collect();
    names.sort();
    let skip = names.len().saturating_sub(LOG_DAYS);
    names
        .into_iter()
        .skip(skip)
        .filter_map(|(name, path)| tail_of(&path).map(|text| (name, text)))
        .collect()
}

/// The bundle's first four sections as the service answers them, put to it
/// through `ask` - the hardware report, `System`, `State` and
/// `Configuration` - and the report's token, where it gave one. What it
/// does not answer is said in its section as `not available: <code>`.
pub(crate) fn service_sections(
    ask: impl Fn(&'static str) -> crate::requests::Answer,
) -> (Vec<(String, String)>, Option<String>) {
    let unanswered = |failure: &crate::bridge::Failure| format!("not available: {}", failure.code);
    let report = ask("diagnostics.report");
    let token = report
        .as_ref()
        .ok()
        .and_then(|report| report["report"].as_str())
        .map(str::to_owned);
    let mut sections = vec![(
        "Hardware report".to_owned(),
        match report {
            Ok(report) => report["text"].as_str().unwrap_or_default().to_owned(),
            Err(failure) => unanswered(&failure),
        },
    )];
    for (title, method) in [
        ("System", "system.info"),
        ("State", "system.status"),
        ("Configuration", "config.get"),
    ] {
        let said = match ask(method) {
            Ok(value) => serde_json::to_string_pretty(&value).unwrap_or_default(),
            Err(failure) => unanswered(&failure),
        };
        sections.push((title.to_owned(), said));
    }
    (sections, token)
}

/// The sections of the logs from their folders: the service's, the
/// window's and the command line's - which writes beside the window's
/// (`hwcockpit_platform::userlog`) -, two days each, or `no file` where a log
/// has none.
pub(crate) fn log_sections(service: Option<&Path>, window: Option<&Path>) -> Vec<(String, String)> {
    let mut sections = Vec::new();
    for (folder, prefix, what) in [
        (service, "hwcockpitd", "Service log"),
        (window, hwcockpit_platform::userlog::WINDOW, "Window log"),
        (
            window,
            hwcockpit_platform::userlog::COMMAND_LINE,
            "Command-line log",
        ),
    ] {
        let logs = folder.map_or_else(Vec::new, |folder| recent_logs(folder, prefix));
        if logs.is_empty() {
            sections.push((what.to_owned(), "no file".to_owned()));
        }
        for (name, text) in logs {
            sections.push((format!("{what} {name}"), text));
        }
    }
    sections
}

/// The name the bundle is offered under: after the report's token where
/// the service gave one, and with the day (`report_name` in `files.rs`).
pub(crate) fn file_name(token: Option<&str>, date: Option<(u16, u16, u16)>) -> String {
    let stem = token.map_or_else(
        || "hwcockpit-bundle".to_owned(),
        |token| format!("bundle-{token}"),
    );
    crate::files::report_name(&stem, date)
}

/// The sections as one text.
pub(crate) fn assembled(sections: &[(String, String)]) -> String {
    let mut out = String::from("HardwareCockpit diagnostic bundle\n==========================\n");
    for (title, body) in sections {
        out.push_str("\n\n===== ");
        out.push_str(title);
        out.push_str(" =====\n\n");
        out.push_str(body.trim_end());
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> Names {
        Names {
            account: Some("ada".to_owned()),
            domain: Some("WORKGROUP".to_owned()),
            computer: Some("ADA-DESK".to_owned()),
            profile: Some(r"C:\Users\ada".to_owned()),
        }
    }

    #[test]
    fn the_names_of_this_session_are_replaced() {
        let text = r#"2026-10-18 WARN connection{session=3 user="WORKGROUP\ada"}: hello
saved to C:\Users\Ada\Documents\x.json on ADA-DESK by ada
the word adaptation stays, and so does readable"#;
        let clean = cleaned(text, &names());
        assert!(clean.contains(r#"user="<account>""#), "{clean}");
        assert!(clean.contains(r"%USERPROFILE%\Documents\x.json"), "{clean}");
        assert!(clean.contains("on <computer> by <account>"), "{clean}");
        assert!(
            clean.contains("adaptation") && clean.contains("readable"),
            "{clean}"
        );
        assert!(!clean.to_lowercase().contains("ada-desk"));
    }

    /// Another account in the service's log is no account of this session,
    /// and is replaced all the same.
    #[test]
    fn every_account_of_the_service_s_log_is_replaced() {
        let clean = cleaned(r#"user="OTHER\bob" asked"#, &Names::default());
        assert_eq!(clean, r#"user="<account>" asked"#);
    }

    /// A SID that carries a machine's or a domain's identifier keeps only
    /// the account's number; the well-known ones stay as they are.
    #[test]
    fn the_sids_of_accounts_are_hidden_and_the_well_known_ones_stay() {
        let text = r#"{
  "operators": ["S-1-5-21-1111111111-2222222222-3333333333-1001", "s-1-5-21-1-2-3-500", "S-1-5-32-545"],
  "account": "S-1-12-1-4444444444-555555555-666666666-777777777",
  "domain": "S-1-5-21-1111111111-2222222222-3333333333"
}
connected as S-1-5-18, admitted by S-1-5-32-544 and S-1-1-0; session S-1-5-5-0-41725."#;
        let clean = cleaned(text, &Names::default());
        assert!(
            clean.contains(
                r#"["S-1-5-21-<domain-id>-1001", "S-1-5-21-<domain-id>-500", "S-1-5-32-545"]"#
            ),
            "{clean}"
        );
        assert!(clean.contains(r#""account": "<sid>""#), "{clean}");
        assert!(
            clean.contains(r#""domain": "S-1-5-21-<domain-id>""#),
            "{clean}"
        );
        assert!(
            clean.contains(
                "connected as S-1-5-18, admitted by S-1-5-32-544 and S-1-1-0; session <sid>."
            ),
            "{clean}"
        );
        for gone in ["1111111111", "4444444444", "41725"] {
            assert!(!clean.contains(gone), "{gone}: {clean}");
        }
    }

    /// What only looks like the start of a SID, or is part of a longer
    /// word, is left as it stands.
    #[test]
    fn what_is_no_sid_is_left_alone() {
        for text in [
            "S-1-",
            "S-1-x",
            "Sensors-1-2-3-4-5",
            "XS-1-5-21-1-2-3-1001",
            "S-1-5-21-1-2-3-1001abc",
            "Status: S-1-5-80",
        ] {
            assert_eq!(cleaned(text, &Names::default()), text);
        }
    }

    #[test]
    fn the_two_newest_log_files_are_taken_from_their_end() {
        let folder = std::env::temp_dir().join(format!("hwcockpit-bundle-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("folder");
        for day in ["2026-10-16", "2026-10-17", "2026-10-18"] {
            std::fs::write(
                folder.join(format!("ui.{day}.log")),
                format!("line of {day}\n"),
            )
            .expect("written");
        }
        std::fs::write(folder.join("other.2026-10-18.log"), "not ours").expect("written");
        let logs = recent_logs(&folder, "ui");
        let _ = std::fs::remove_dir_all(&folder);
        let named: Vec<&str> = logs.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(named, vec!["ui.2026-10-17.log", "ui.2026-10-18.log"]);
        assert_eq!(logs[1].1, "line of 2026-10-18\n");
    }

    #[test]
    fn the_sections_stand_under_their_titles() {
        let text = assembled(&[
            ("Hardware report".to_owned(), "chips: 1\n".to_owned()),
            ("Configuration".to_owned(), "{}".to_owned()),
        ]);
        assert!(text.starts_with("HardwareCockpit diagnostic bundle"));
        assert!(text.contains("===== Hardware report =====\n\nchips: 1\n"));
        assert!(text.contains("===== Configuration =====\n\n{}\n"));
    }

    /// What the service did not answer is said in its section; the token
    /// names the file where the report came.
    #[test]
    fn the_service_s_sections_say_what_it_did_not_answer() {
        use crate::bridge::{Failure, FailureCode};
        let (sections, token) = service_sections(|method| match method {
            "diagnostics.report" => Ok(serde_json::json!({ "text": "chips: 1", "report": "k7q2" })),
            "system.info" => Ok(serde_json::json!({ "service": "0.1.0" })),
            _ => Err(Failure::of(FailureCode::Unreachable)),
        });
        let titles: Vec<&str> = sections.iter().map(|(title, _)| title.as_str()).collect();
        assert_eq!(
            titles,
            ["Hardware report", "System", "State", "Configuration"]
        );
        assert_eq!(sections[0].1, "chips: 1");
        assert_eq!(sections[1].1, "{\n  \"service\": \"0.1.0\"\n}");
        assert_eq!(sections[2].1, "not available: unreachable");
        assert_eq!(token.as_deref(), Some("k7q2"));
        assert_eq!(
            file_name(token.as_deref(), Some((2026, 11, 2))),
            "hwcockpit-report-bundle-k7q2-2026-11-02.txt"
        );
        assert_eq!(
            file_name(None, None),
            "hwcockpit-report-hwcockpit-bundle.txt"
        );
    }

    #[test]
    fn a_log_without_a_file_says_so() {
        let sections = log_sections(None, None);
        assert_eq!(
            sections,
            [
                ("Service log".to_owned(), "no file".to_owned()),
                ("Window log".to_owned(), "no file".to_owned()),
                ("Command-line log".to_owned(), "no file".to_owned()),
            ]
        );
    }

    /// Decided on 2026-11-12: the command line's log, beside the window's,
    /// goes into the bundle under a title of its own, and is cleaned of this
    /// session's names as the other logs are.
    #[test]
    fn the_command_line_s_log_is_collected_and_cleaned() {
        let folder =
            std::env::temp_dir().join(format!("hwcockpit-bundle-cli-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("folder");
        std::fs::write(folder.join("ui.2026-11-12.log"), "the window\n").expect("written");
        std::fs::write(
            folder.join("cli.2026-11-12.log"),
            "WARN the command did not succeed command=\"config\" at C:\\Users\\ada\\x.json\n",
        )
        .expect("written");
        let sections = log_sections(None, Some(&folder));
        let _ = std::fs::remove_dir_all(&folder);
        let titles: Vec<&str> = sections.iter().map(|(title, _)| title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Service log",
                "Window log ui.2026-11-12.log",
                "Command-line log cli.2026-11-12.log",
            ]
        );
        let text = cleaned(&assembled(&sections), &names());
        assert!(
            text.contains(r"===== Command-line log cli.2026-11-12.log ====="),
            "{text}"
        );
        assert!(text.contains(r"at %USERPROFILE%\x.json"), "{text}");
        assert!(!text.contains("ada"), "{text}");
    }
}
