// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the log is drawn from (ADR-0094): the service's lines as rows, the
//! colour a level is said in, and the line pressed in the strip on its way
//! to the log page.
//!
//! The service is asked for its newest lines at a level and gives back at
//! most five hundred of them (`log.tail`, ADR-0034); everything else done
//! with that list happens here, on the lines already in hand. Nothing here
//! asks: the feed holds the answer (`feed.rs`) and the list calls these
//! with it.
//!
//! What only the log page uses - the targets to filter by, a line's fields
//! taken apart ([`fields_of`]), the list as text for the clipboard
//! ([`copied`]), a line found again in another answer ([`place_of`]) -
//! stands here as well.

pub(crate) mod feed;

use std::cmp::Ordering;

use hwcockpit_ipc::LogEntry;

use crate::words::Words;

/// Where the service writes its log unless it said otherwise: for saying
/// where to look while the service cannot be asked - what it reports in
/// `system.info` (`logging.directory`) is the authority. Left unexpanded:
/// that is what Explorer and the shell accept from the clipboard.
pub(crate) const DEFAULT_LOG_FOLDER: &str = r"%ProgramData%\HardwareCockpit\logs";

/// The levels a list can ask for, from the fewest lines to the most: "this
/// and everything worse", as the service reads one. A service turned up to
/// `trace` holds lines no choice here asks for, and no fifth button is
/// invented for them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Level {
    Error,
    Warn,
    /// What a list asks for to begin with: somebody who opened the log wants
    /// to see what the service has been doing, and those lines are `info`.
    #[default]
    Info,
    Debug,
}

impl Level {
    /// Every level, in the order the choice offers them.
    pub(crate) const ALL: [Self; 4] = [Self::Error, Self::Warn, Self::Info, Self::Debug];

    /// The service's word for it.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
        }
    }
}

/// The colour a level is said in; nothing below a warning has one
/// (`tone`). A state and never a series (`page-layout.md`, 4), and the word
/// beside it says the same, so nothing is lost where the colour is not seen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Bad,
    Warn,
}

/// The tone of a level, as the service writes it.
pub(crate) fn tone(level: &str) -> Option<Tone> {
    match level {
        "error" => Some(Tone::Bad),
        "warn" => Some(Tone::Warn),
        _ => None,
    }
}

/// One line, as the list draws it (`Row`).
///
/// The raw `level` travels beside the word for it: the word is what a
/// reader sees, the level what the row is coloured by. A level this build
/// has no word for keeps its own name rather than becoming a guess.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Row {
    /// Where the line stands in the answer, the only thing that tells two
    /// lines of one millisecond apart.
    pub(crate) at: usize,
    /// When it was said, to the millisecond (`tick`).
    pub(crate) time: String,
    /// The moment itself, for the line's own detail on the page.
    pub(crate) moment: u64,
    /// `error`, `warn`, `info`, `debug`, `trace` - or whatever came.
    pub(crate) level: String,
    /// That level in words.
    pub(crate) word: String,
    /// Which part of the service said it.
    pub(crate) target: String,
    /// What it said, in the English it was written in.
    pub(crate) message: String,
    /// The rest of the line, as the service formatted it.
    pub(crate) fields: String,
    /// The occasion, where the line has one (ADR-0030).
    pub(crate) code: Option<String>,
}

/// What a list draws after a search and a filter (`Sifted`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Sifted {
    /// The lines listed, newest last, as the service sent them.
    pub(crate) rows: Vec<Row>,
    /// Every part of the service that said something, for the page's
    /// filter: of the whole answer and not of what the search left, so that
    /// the list does not shrink while somebody types in it.
    pub(crate) targets: Vec<String>,
    /// How many lines were in hand before any of this.
    pub(crate) held: usize,
}

/// The lines that are listed, and the targets there are to choose from
/// (`sift`).
///
/// `needle` is matched without regard to case against the message, the
/// fields and the target together; empty means everything. `target` is
/// exact, and empty means every target. The strip asks with both empty: it
/// is what turns the service's lines into rows, and a second way of doing
/// that would be the second view ADR-0094 refused.
pub(crate) fn sift(entries: &[LogEntry], needle: &str, target: &str, words: &dyn Words) -> Sifted {
    let mut targets: Vec<String> = entries.iter().map(|entry| entry.target.clone()).collect();
    targets.sort_by(|one, other| collate(one, other));
    targets.dedup();
    let looked = needle.trim().to_lowercase();
    let rows = entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| target.is_empty() || entry.target == target)
        .filter(|(_, entry)| {
            looked.is_empty()
                || format!("{} {} {}", entry.message, entry.fields, entry.target)
                    .to_lowercase()
                    .contains(&looked)
        })
        .map(|(at, entry)| Row {
            at,
            time: words.tick(entry.at),
            moment: entry.at,
            level: entry.level.clone(),
            word: words.level_name(&entry.level),
            target: entry.target.clone(),
            message: entry.message.clone(),
            fields: entry.fields.clone(),
            code: entry.code.clone(),
        })
        .collect();
    Sifted {
        rows,
        targets,
        held: entries.len(),
    }
}

/// Where a letter of a target sorts at the collator's first strength
/// (of the window's language): spaces and punctuation
/// before figures, figures before letters, letters without case. The
/// punctuation in the order the common collation table gives it, of which a
/// target writes the low line and the colon.
fn rank(letter: char) -> (u8, u32) {
    const PUNCTUATION: &str = " _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
    if let Some(at) = PUNCTUATION.chars().position(|known| known == letter) {
        #[expect(clippy::cast_possible_truncation, reason = "a short table")]
        return (0, at as u32);
    }
    if letter.is_ascii_digit() {
        return (1, u32::from(letter));
    }
    if letter.is_alphabetic() {
        let folded = letter.to_lowercase().next().unwrap_or(letter);
        return (2, u32::from(folded));
    }
    (0, 0x100 + u32::from(letter))
}

/// Two targets in the order the filter's list gives them: letter by letter
/// at the first strength, the shorter first where one begins the other, and
/// the letters themselves where nothing else told them apart.
fn collate(one: &str, other: &str) -> Ordering {
    one.chars()
        .map(rank)
        .cmp(other.chars().map(rank))
        .then_with(|| one.cmp(other))
}

/// One field of a line, taken apart for the column beside the list
/// (`Field`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Field {
    pub(crate) name: String,
    /// Empty where the field carried no `=`, which the service does write.
    pub(crate) value: String,
}

/// A line's fields as pairs: the service writes them as
/// `revision=21 drives=1`, one string to a list and four facts to a person.
/// Split on the first `=` and no other - a value may hold one, a path
/// certainly does; a piece without one keeps its whole self as the name.
pub(crate) fn fields_of(fields: &str) -> Vec<Field> {
    pieces(fields)
        .into_iter()
        .map(|piece| match piece.split_once('=') {
            Some((name, value)) => Field {
                name: name.to_owned(),
                value: value.to_owned(),
            },
            None => Field {
                name: piece.to_owned(),
                value: String::new(),
            },
        })
        .collect()
}

/// The pieces of a line's fields, parted at a blank outside quotes. The service
/// writes every text quoted, as Rust writes a string - its quotes and
/// backslashes escaped -, and such a value is one piece with its blanks: a name
/// somebody chose, `x sensors=999`, cannot pose as a field of its own.
fn pieces(fields: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    let (mut start, mut quoted, mut escaped) = (0, false, false);
    for (index, character) in fields.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match character {
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            ' ' if !quoted => {
                if let Some(piece) = fields.get(start..index).filter(|piece| !piece.is_empty()) {
                    pieces.push(piece);
                }
                start = index + 1;
            }
            _ => {}
        }
    }
    if let Some(piece) = fields.get(start..).filter(|piece| !piece.is_empty()) {
        pieces.push(piece);
    }
    pieces
}

/// The listed lines as text, for a bug report (`copied`): tab-separated in
/// the order they stand, which is the order they happened, an empty part
/// left out rather than a gap left for it. What was on screen and not the
/// whole buffer: somebody who narrowed the list to four lines means those
/// four.
pub(crate) fn copied<'a>(rows: impl IntoIterator<Item = &'a Row>) -> String {
    rows.into_iter()
        .map(|row| {
            [
                row.time.as_str(),
                row.level.as_str(),
                row.target.as_str(),
                row.message.as_str(),
                row.fields.as_str(),
            ]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("\t")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Where a line stands in an answer, or nothing where the answer does not
/// hold it: for a line picked in another answer than this one -
/// the strip hands the page the line somebody pressed, and the page has
/// asked for itself. Found by everything it says, since nothing else names
/// it; the last such line, because the newer end is where the strip was
/// being read.
pub(crate) fn place_of(entries: &[LogEntry], line: &LogEntry) -> Option<usize> {
    entries.iter().rposition(|entry| entry == line)
}

/// A line to show on the log page, and the level it was listed at.
///
/// A line pressed in the strip opens the page with that line picked, and
/// the page is not there when the line is pressed: the strip is never drawn
/// on it (`strip.rs`, `offered`). So the wish is kept until a page takes
/// it, and not written into the address - a line has no name, and the
/// buffer ends with the service's restart, where an address comes back with
/// the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LineWish {
    /// The line as the service sent it, which is all that finds it again.
    pub(crate) line: LogEntry,
    /// The lowest level the strip was asking for: the page asks for itself,
    /// and a line listed at `debug` is in no answer to an ask at `info`.
    pub(crate) level: Level,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    /// A line of the service with the parts the list reads, said `at`
    /// milliseconds after the epoch.
    fn a_line(at: u64, level: &str, target: &str, message: &str, fields: &str) -> LogEntry {
        LogEntry {
            at,
            level: level.to_owned(),
            target: target.to_owned(),
            message: message.to_owned(),
            code: None,
            fields: fields.to_owned(),
        }
    }

    fn buffer() -> Vec<LogEntry> {
        vec![
            a_line(1, "info", "hwcockpitd", "service starting", "version=0.1.0"),
            a_line(
                2,
                "warn",
                "hwcockpitd::ipc",
                "still cannot accept - waiting",
                "wait_ms=200",
            ),
            LogEntry {
                code: Some("ipc_unreachable".to_owned()),
                ..a_line(
                    3,
                    "error",
                    "hwcockpitd::ipc",
                    "the IPC server cannot accept connections",
                    "code=ipc_unreachable",
                )
            },
            a_line(
                4,
                "info",
                "hwcockpitd::engine",
                "control loop stopped",
                "cycles=23",
            ),
        ]
    }

    fn german() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    fn rows(needle: &str, target: &str) -> Vec<Row> {
        sift(&buffer(), needle, target, &*german()).rows
    }

    /// A quoted value with blanks - a name a program chose for itself
    /// - is one field, escaped quotes and all, and poses as no other.
    #[test]
    fn a_quoted_value_with_blanks_is_one_field() {
        let field = |name: &str, value: &str| Field {
            name: name.to_owned(),
            value: value.to_owned(),
        };
        assert_eq!(
            fields_of(r#"name="x sensors=999" sensors=1"#),
            [field("name", r#""x sensors=999""#), field("sensors", "1")]
        );
        assert_eq!(
            fields_of(r#"name="a \" b=2"  c=3 flag"#),
            [
                field("name", r#""a \" b=2""#),
                field("c", "3"),
                field("flag", "")
            ]
        );
    }

    #[test]
    fn every_line_is_listed_where_nothing_was_asked_for() {
        let sifted = sift(&buffer(), "", "", &*german());
        assert_eq!(sifted.rows.len(), 4);
        assert_eq!(sifted.held, 4);
    }

    #[test]
    fn the_word_matches_the_message_the_fields_and_the_target_alike() {
        assert_eq!(rows("ipc", "").len(), 2);
        assert_eq!(
            rows("cycles", "")
                .iter()
                .map(|row| row.message.as_str())
                .collect::<Vec<_>>(),
            vec!["control loop stopped"]
        );
        assert_eq!(rows("0.1.0", "").len(), 1);
        // Case does not matter, and spaces round the word are not the word.
        assert_eq!(rows("IPC Server", "").len(), 1);
        assert_eq!(rows("  waiting  ", "").len(), 1);
    }

    #[test]
    fn the_target_is_matched_exactly_and_with_the_word() {
        assert_eq!(rows("", "hwcockpitd").len(), 1);
        assert_eq!(rows("", "hwcockpitd::ipc").len(), 2);
        assert_eq!(rows("waiting", "hwcockpitd::ipc").len(), 1);
        assert_eq!(rows("waiting", "hwcockpitd::engine").len(), 0);
        // How many were in hand, whatever is listed.
        assert_eq!(sift(&buffer(), "ipc", "", &*german()).held, 4);
    }

    #[test]
    fn each_line_keeps_its_place_its_code_and_a_level_without_a_word() {
        assert_eq!(
            rows("ipc", "").iter().map(|row| row.at).collect::<Vec<_>>(),
            vec![1, 2]
        );
        let all = rows("", "");
        assert_eq!(all[2].code.as_deref(), Some("ipc_unreachable"));
        assert_eq!(all[0].code, None);
        assert_eq!(all[1].word, "Warnung");
        let odd = [a_line(1, "notice", "hwcockpitd", "something", "")];
        assert_eq!(sift(&odd, "", "", &*german()).rows[0].word, "notice");
    }

    #[test]
    fn the_targets_are_of_the_whole_answer_not_of_what_the_search_left() {
        let sifted = sift(&buffer(), "engine", "", &*german());
        assert_eq!(sifted.rows.len(), 1);
        assert_eq!(
            sifted.targets,
            ["hwcockpitd", "hwcockpitd::engine", "hwcockpitd::ipc"]
        );
        // As the collator puts them: case counts for nothing, and the low
        // line before the colon before a letter.
        let mixed = [
            a_line(1, "info", "hwcockpitd::Zeta", "", ""),
            a_line(2, "info", "hwcockpitd_hw", "", ""),
            a_line(3, "info", "hwcockpitd::alpha", "", ""),
            a_line(4, "info", "hwcockpitd", "", ""),
        ];
        assert_eq!(
            sift(&mixed, "", "", &*german()).targets,
            [
                "hwcockpitd",
                "hwcockpitd_hw",
                "hwcockpitd::alpha",
                "hwcockpitd::Zeta"
            ]
        );
    }

    fn field(name: &str, value: &str) -> Field {
        Field {
            name: name.to_owned(),
            value: value.to_owned(),
        }
    }

    #[test]
    fn a_line_s_fields_are_split_on_the_first_sign_and_no_other() {
        assert_eq!(
            fields_of(r"pipe=\\.\pipe\hwcockpit"),
            [field("pipe", r"\\.\pipe\hwcockpit")]
        );
        assert_eq!(fields_of("where=a=b"), [field("where", "a=b")]);
        assert_eq!(
            fields_of("problem=CreateNamedPipe failed: os error 5"),
            [
                field("problem", "CreateNamedPipe"),
                field("failed:", ""),
                field("os", ""),
                field("error", ""),
                field("5", ""),
            ]
        );
        // Nothing to show where the line carried none, and a piece without
        // a sign kept whole.
        assert_eq!(fields_of(""), []);
        assert_eq!(fields_of("   "), []);
        assert_eq!(fields_of("released"), [field("released", "")]);
    }

    #[test]
    fn what_goes_to_the_clipboard_is_what_is_listed_in_its_order() {
        let narrowed = sift(&buffer(), "control loop", "", &*german()).rows;
        let said = copied(&narrowed);
        assert_eq!(said.split('\n').count(), 1);
        assert!(said.contains("control loop stopped"));
        assert!(said.contains("cycles=23"));
        // An empty part is left out rather than a gap left for it.
        let bare = sift(
            &[a_line(1, "info", "hwcockpitd", "stopped", "")],
            "",
            "",
            &*german(),
        )
        .rows;
        assert_eq!(copied(&bare).split('\t').count(), 4);
        let all = sift(&buffer(), "", "", &*german()).rows;
        let said = copied(&all);
        let lines: Vec<&str> = said.split('\n').collect();
        assert!(lines[0].contains("service starting"));
        assert!(lines[3].contains("control loop stopped"));
    }

    /// A line found again in another answer (ADR-0126): the strip hands the
    /// page the line that was pressed, and the page has asked for itself.
    #[test]
    fn a_line_is_found_again_where_it_stands_now() {
        let pressed = buffer()[2].clone();
        let mut answer = vec![
            a_line(0, "debug", "hwcockpitd", "cycle", ""),
            a_line(0, "debug", "hwcockpitd", "cycle", ""),
        ];
        answer.extend(buffer());
        answer.push(a_line(5, "info", "hwcockpitd", "said afterwards", ""));
        assert_eq!(place_of(&answer, &pressed), Some(4));
        // The buffer has moved on, or the service was restarted.
        let gone = a_line(9, "warn", "hwcockpitd::nvidia", "NVAPI answered slowly", "");
        assert_eq!(place_of(&buffer(), &gone), None);
        assert_eq!(place_of(&[], &gone), None);
        // Everything a line says is what it is found by.
        let differing = [
            LogEntry {
                at: 3001,
                ..pressed.clone()
            },
            LogEntry {
                level: "warn".to_owned(),
                ..pressed.clone()
            },
            LogEntry {
                target: "hwcockpitd".to_owned(),
                ..pressed.clone()
            },
            LogEntry {
                message: "the IPC server accepts connections again".to_owned(),
                ..pressed.clone()
            },
            LogEntry {
                fields: "code=other".to_owned(),
                ..pressed.clone()
            },
            LogEntry {
                code: Some("ipc_back".to_owned()),
                ..pressed.clone()
            },
        ];
        for other in differing {
            assert_eq!(place_of(&buffer(), &other), None, "{other:?}");
        }
        // The later of two lines that say the same at the same moment.
        let twice = a_line(7, "debug", "hwcockpitd::control", "write", "duty=40");
        let mut answer = buffer();
        answer.extend([
            twice.clone(),
            twice.clone(),
            a_line(8, "info", "hwcockpitd", "after", ""),
        ]);
        assert_eq!(place_of(&answer, &twice), Some(5));
    }

    #[test]
    fn only_an_error_and_a_warning_have_a_colour() {
        assert_eq!(tone("error"), Some(Tone::Bad));
        assert_eq!(tone("warn"), Some(Tone::Warn));
        for level in [
            "info",
            "debug",
            "trace",
            "a level this build has never heard of",
        ] {
            assert_eq!(tone(level), None, "{level}");
        }
    }

    #[test]
    fn the_levels_are_offered_from_the_fewest_lines_to_the_most() {
        assert_eq!(
            Level::ALL.map(Level::word),
            ["error", "warn", "info", "debug"]
        );
        assert_eq!(Level::default(), Level::Info);
    }
}
