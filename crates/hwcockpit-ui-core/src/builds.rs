// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which of two builds is older, from what each says of itself (ADR-0128).
//!
//! A build names the commit it was made from and that commit's day
//! (`build/identity.rs`). Two builds of the same clean commit are one build;
//! two of different commits are ordered by their days - and three things
//! keep that from being said: a build that names nothing, one made without
//! a checkout (`unbekannt`), and one made from a tree with changes nobody
//! committed (`-dirty`), whose commit does not name its code. Plain
//! arithmetic, no word of any language: the pages say what this finds.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
/// A build by its commit and that commit's day, as `system.info` and the
/// command line name them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Named<'a> {
    pub commit: &'a str,
    pub committed: &'a str,
}

/// Why two builds cannot be ordered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// One of the two names no build.
    Absent,
    /// One of the two was made without a checkout.
    Unnamed,
    /// One of the two was made from an edited tree.
    Dirty,
    /// Two different commits of one day.
    SameDay,
    /// One of the two lacks the day of its commit.
    Undated,
}

/// How one build stands against another (`Compared`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compared {
    Same,
    Older,
    Newer,
    Unknown(Why),
}

/// The word the build script writes where it can name nothing
/// (`NO_CHECKOUT`, `UNKNOWN` in `build/identity.rs`).
pub const NO_CHECKOUT: &str = "unbekannt";

/// What `git describe --dirty` puts after a commit of an edited tree.
const DIRTY: &str = "-dirty";

/// Whether a commit names nothing: made without a checkout, or empty.
pub fn unnamed(commit: &str) -> bool {
    commit.is_empty() || commit == NO_CHECKOUT
}

/// Whether a commit is that of an edited tree.
pub fn dirty(commit: &str) -> bool {
    commit.ends_with(DIRTY)
}

/// The year, month and day of a commit's day in the form git writes it,
/// `2026-10-11`, where it is one; nothing for anything else (`DAY`).
fn parts(committed: &str) -> Option<(u16, u16, u16)> {
    let bytes = committed.as_bytes();
    let shaped = bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(at, byte)| at == 4 || at == 7 || byte.is_ascii_digit());
    if !shaped {
        return None;
    }
    let year = committed.get(0..4)?.parse().ok()?;
    let month = committed.get(5..7)?.parse().ok()?;
    let day = committed.get(8..10)?.parse().ok()?;
    Some((year, month, day))
}

/// Whether a commit's day is written as git writes one (`dated`).
pub fn dated(committed: &str) -> bool {
    parts(committed).is_some()
}

/// How `theirs` stands against `mine` (`compare`): the reasons nothing can
/// be said asked in the order of what is known least.
pub fn compare(theirs: Option<Named<'_>>, mine: Option<Named<'_>>) -> Compared {
    let (Some(theirs), Some(mine)) = (theirs, mine) else {
        return Compared::Unknown(Why::Absent);
    };
    if unnamed(theirs.commit) || unnamed(mine.commit) {
        return Compared::Unknown(Why::Unnamed);
    }
    if dirty(theirs.commit) || dirty(mine.commit) {
        return Compared::Unknown(Why::Dirty);
    }
    if theirs.commit == mine.commit {
        return Compared::Same;
    }
    if !dated(theirs.committed) || !dated(mine.committed) {
        return Compared::Unknown(Why::Undated);
    }
    if theirs.committed == mine.committed {
        return Compared::Unknown(Why::SameDay);
    }
    // The form is fixed, so the text orders as the dates do.
    if theirs.committed < mine.committed {
        Compared::Older
    } else {
        Compared::Newer
    }
}

/// A commit's day as a day of the calendar: its year, month and
/// day, and nothing where it is none or the calendar has no such day.
pub fn day_of(committed: &str) -> Option<(u16, u16, u16)> {
    let (year, month, day) = parts(committed)?;
    let leap = (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    (1..=days).contains(&day).then_some((year, month, day))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[expect(
        clippy::unnecessary_wraps,
        reason = "a build as `compare` takes it, named or not"
    )]
    fn build<'a>(commit: &'a str, committed: &'a str) -> Option<Named<'a>> {
        Some(Named { commit, committed })
    }

    const OCTOBER: Option<Named<'static>> = Some(Named {
        commit: "abc1234",
        committed: "2026-10-11",
    });
    const SEPTEMBER: Option<Named<'static>> = Some(Named {
        commit: "3a1c9e2",
        committed: "2026-09-26",
    });

    #[test]
    fn equal_clean_commits_are_the_same_build_whatever_the_days_say() {
        assert_eq!(compare(OCTOBER, OCTOBER), Compared::Same);
        assert_eq!(
            compare(OCTOBER, build("abc1234", "unbekannt")),
            Compared::Same
        );
    }

    #[test]
    fn older_and_newer_are_told_by_the_day_where_the_commits_differ() {
        assert_eq!(compare(SEPTEMBER, OCTOBER), Compared::Older);
        assert_eq!(compare(OCTOBER, SEPTEMBER), Compared::Newer);
        assert_eq!(
            compare(
                build("aaaaaaa", "2027-01-02"),
                build("bbbbbbb", "2026-12-30")
            ),
            Compared::Newer
        );
        assert_eq!(
            compare(build("0a1b2c3", "2026-10-11"), OCTOBER),
            Compared::Unknown(Why::SameDay)
        );
        for day in ["unbekannt", "", "11.10.2026", "2026-10"] {
            assert_eq!(
                compare(build("0a1b2c3", day), OCTOBER),
                Compared::Unknown(Why::Undated),
                "{day}"
            );
            assert_eq!(
                compare(OCTOBER, build("0a1b2c3", day)),
                Compared::Unknown(Why::Undated),
                "{day}"
            );
        }
    }

    #[test]
    fn nothing_is_said_of_a_build_nobody_named_or_could_name() {
        assert_eq!(compare(None, OCTOBER), Compared::Unknown(Why::Absent));
        assert_eq!(compare(OCTOBER, None), Compared::Unknown(Why::Absent));
        assert_eq!(compare(None, None), Compared::Unknown(Why::Absent));
        let nowhere = build("unbekannt", "unbekannt");
        assert_eq!(compare(nowhere, OCTOBER), Compared::Unknown(Why::Unnamed));
        assert_eq!(compare(OCTOBER, nowhere), Compared::Unknown(Why::Unnamed));
        assert_eq!(compare(nowhere, nowhere), Compared::Unknown(Why::Unnamed));
        let edited = build("abc1234-dirty", "2026-10-11");
        assert_eq!(compare(edited, edited), Compared::Unknown(Why::Dirty));
        assert_eq!(compare(edited, OCTOBER), Compared::Unknown(Why::Dirty));
        assert_eq!(compare(SEPTEMBER, edited), Compared::Unknown(Why::Dirty));
        // Absent before unnamed, and unnamed before dirty.
        assert_eq!(compare(None, nowhere), Compared::Unknown(Why::Absent));
        assert_eq!(compare(nowhere, edited), Compared::Unknown(Why::Unnamed));
    }

    #[test]
    fn a_commit_and_a_day_are_read_as_git_writes_them() {
        assert!(unnamed("unbekannt"));
        assert!(unnamed(""));
        assert!(!unnamed("abc1234"));
        assert!(dirty("abc1234-dirty"));
        assert!(!dirty("abc1234"));
        assert!(!dirty("v0.1.0-3-gabc1234"));
        assert!(dated("2026-10-11"));
        assert!(!dated("unbekannt"));
        assert!(!dated("2026-10-11T08:00:00+02:00"));
        assert_eq!(day_of("2026-10-11"), Some((2026, 10, 11)));
        assert_eq!(day_of("unbekannt"), None);
        assert_eq!(day_of(""), None);
        // The calendar has no such day; it must not become the second of
        // March.
        assert_eq!(day_of("2026-02-30"), None);
        assert_eq!(day_of("2028-02-29"), Some((2028, 2, 29)));
    }
}
