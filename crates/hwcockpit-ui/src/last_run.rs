// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the last run of the window left to be said at this start (decided
//! on 2026-11-11).
//!
//! A panic of the window, or a run in which no renderer could draw it, ends
//! in a line of the log (`logging.rs`, `painter_for` in `app.rs`) - which
//! nobody reads unless they already know something went wrong. So each is
//! also recorded, and the next start says it once in a notification, as the
//! hint on the first close is said (`hint_once` in `app.rs`), with where to
//! look.
//!
//! # A file beside the log, not `ui.json`
//!
//! One empty-ish file per mishap in the log's folder,
//! `%LOCALAPPDATA%\HardwareCockpit\logs\`: `ui.panicked` and `ui.undrawn` - for a
//! window against the made-up service in its own folder's (`own_folder` in
//! `mock.rs`), so that a run with `--mock` neither says nor clears what the
//! installed window's last run left.
//!
//! A run in which no renderer could draw the window says so at once as
//! well, as every later press on the tray says it (`undrawn` and
//! `undrawable` in `app.rs`); the next start says it once more, of the run
//! before.
//!
//! - **Written from a panic hook.** `ui.json` is written by the keeper's
//!   thread, a whole file at a time after reading it (`preferences::update`);
//!   a hook that did the same could race it, or find it half written. A file
//!   of its own is created or not, and nothing else touches it.
//! - **This machine's.** `ui.json` lies in the roaming profile; a panic or a
//!   graphics driver that draws nothing belongs to the machine it happened
//!   on, like the log that says more of it.
//! - **Beside what it points at.** The notification sends whoever reads it
//!   to the log, and the files lie there. Neither ends in `.log`, so the
//!   log's week of files (`userlog::KEEP_FILES`) leaves them alone.
//!
//! Removed once said; kept where the notification could not be handed over
//! at all, so the start after tries again.

use std::path::Path;

use crate::notify::Notifier;
use crate::words::Host;

/// Something the last run recorded for this start to say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mishap {
    /// The window panicked (`logging::report_panics`).
    Panicked,
    /// No renderer drew the window, not even the processor's (`painter_for`
    /// in `app.rs`).
    Undrawn,
}

impl Mishap {
    /// Every mishap, in the order they are said.
    pub(crate) const ALL: [Self; 2] = [Self::Panicked, Self::Undrawn];

    /// The file that records it in the log's folder.
    fn file_name(self) -> &'static str {
        match self {
            Self::Panicked => "ui.panicked",
            Self::Undrawn => "ui.undrawn",
        }
    }

    /// What the file says to whoever opens it.
    fn note(self) -> &'static str {
        match self {
            Self::Panicked => {
                "The window of HardwareCockpit panicked; its log beside this file says where. Removed once the next start has said so.\n"
            }
            Self::Undrawn => {
                "No renderer could draw the window of HardwareCockpit; its log beside this file says why. Removed once the next start has said so.\n"
            }
        }
    }

    /// The notification's title and body.
    fn words(self, host: &Host) -> (&'static str, &'static str) {
        match self {
            Self::Panicked => (host.panicked_title, host.panicked_body),
            Self::Undrawn => (host.undrawn_title, host.undrawn_body),
        }
    }
}

/// Records `mishap` in `folder` for the next start. A failure is passed
/// over: this runs in a panic hook, and the log has said it already.
pub(crate) fn record(folder: &Path, mishap: Mishap) {
    let _ = std::fs::create_dir_all(folder);
    let _ = std::fs::write(folder.join(mishap.file_name()), mishap.note());
}

/// What the last run recorded in `folder`, in the order it is said.
pub(crate) fn left(folder: &Path) -> Vec<Mishap> {
    Mishap::ALL
        .into_iter()
        .filter(|mishap| folder.join(mishap.file_name()).is_file())
        .collect()
}

/// Says each of `left` in a notification, and removes the record of each
/// that was handed over; returns those.
///
/// A hint and not a notification of the two switches' occasions (ADR-0106),
/// like the hint on the first close: nothing to press, and said once.
pub(crate) fn say(
    folder: &Path,
    left: &[Mishap],
    host: &Host,
    notifier: &dyn Notifier,
) -> Vec<Mishap> {
    let mut said = Vec::new();
    for &mishap in left {
        let (title, body) = mishap.words(host);
        match notifier.hint(title, body) {
            Ok(()) => {
                tracing::info!(?mishap, "told what the last run left");
                let _ = std::fs::remove_file(folder.join(mishap.file_name()));
                said.push(mishap);
            }
            Err(problem) => {
                tracing::warn!(?mishap, %problem, "what the last run left could not be told");
            }
        }
    }
    said
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::{Mutex, PoisonError};
    use std::time::{SystemTime, UNIX_EPOCH};

    /// A directory of its own under the system's temporary one, removed
    /// again when the test is done.
    pub(crate) struct Scratch(pub(crate) PathBuf);

    impl Scratch {
        pub(crate) fn new() -> Self {
            let unique = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |since| since.as_nanos());
            Self(std::env::temp_dir().join(format!(
                "hwcockpit-ui-last-run-{}-{unique}",
                std::process::id()
            )))
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A notifier that keeps the titles it was handed, or refuses them.
    #[derive(Debug, Default)]
    struct Hints {
        handed: Mutex<Vec<String>>,
        refuse: bool,
    }

    impl Notifier for Hints {
        fn hint(&self, title: &str, _body: &str) -> Result<(), String> {
            if self.refuse {
                return Err("no notifications here".to_owned());
            }
            self.handed
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(title.to_owned());
            Ok(())
        }
    }

    /// Nothing recorded, nothing said.
    #[test]
    fn a_clean_last_run_leaves_nothing() {
        let folder = Scratch::new();
        assert_eq!(left(&folder.0), []);
        record(&folder.0, Mishap::Undrawn);
        assert_eq!(left(&folder.0), vec![Mishap::Undrawn]);
    }

    /// Both recorded: both said, in their order, in the language spoken,
    /// and gone afterwards, so the start after says nothing.
    #[test]
    fn what_the_last_run_left_is_said_once_at_the_next_start() {
        let folder = Scratch::new();
        record(&folder.0, Mishap::Undrawn);
        record(&folder.0, Mishap::Panicked);
        let left = left(&folder.0);
        assert_eq!(left, vec![Mishap::Panicked, Mishap::Undrawn]);

        let hints = Hints::default();
        let host = crate::words::current().host();
        assert_eq!(say(&folder.0, &left, host, &hints), left);
        assert_eq!(
            *hints.handed.lock().unwrap_or_else(PoisonError::into_inner),
            vec![host.panicked_title, host.undrawn_title]
        );
        assert_eq!(super::left(&folder.0), []);
    }

    /// A notification Windows would not take keeps its record, so the next
    /// start tries again.
    #[test]
    fn what_could_not_be_said_is_kept_for_the_start_after() {
        let folder = Scratch::new();
        record(&folder.0, Mishap::Panicked);
        let refusing = Hints {
            refuse: true,
            ..Hints::default()
        };
        let host = crate::words::current().host();
        assert_eq!(say(&folder.0, &[Mishap::Panicked], host, &refusing), []);
        assert_eq!(left(&folder.0), vec![Mishap::Panicked]);
    }

    /// The records are no log files: the week of files the log keeps
    /// (`.log` behind the date) does not count or remove them.
    #[test]
    fn the_records_are_not_taken_for_log_files() {
        for mishap in Mishap::ALL {
            assert!(mishap.file_name().starts_with("ui."));
            assert!(
                !Path::new(mishap.file_name())
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("log")),
                "{mishap:?}"
            );
        }
    }
}
