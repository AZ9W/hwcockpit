// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The interface's own log (ADR-0017).
//!
//! # Why the interface keeps one at all
//!
//! In the window a failure can be shown. In the tray it cannot: a profile
//! switch the service refused, an autostart entry the registry would not
//! take, a window that could not be built - there is nobody to tell. A line
//! in a file is then the only trace, for the person wondering why a click did
//! nothing and for whoever helps them.
//!
//! # Where, and for how long
//!
//! One file a day in `%LOCALAPPDATA%\HardwareCockpit\logs\`, named
//! `ui.<date>.log`, the oldest removed once there are seven, at `warn`
//! unless `HWCOCKPIT_LOG` says otherwise - the rules the command line's log
//! keeps as well, and so kept beside it (`hwcockpit_platform::userlog`). A
//! window against the made-up service writes to a folder of its own instead
//! (`own_folder` in `mock.rs`), and so does what the last run left
//! (`last_run.rs`), which lies beside the log.
//!
//! Debug builds also write to stderr, because a developer starting the window
//! from a terminal is looking there. Release builds have no console
//! (`windows_subsystem = "windows"`), and write to the file only.

use std::path::PathBuf;

use hwcockpit_platform::userlog;

use crate::last_run::{self, Mishap};

/// Installs the log for the whole process: in `folder` where one is given -
/// the made-up service's own -, else in this user's.
///
/// Returns the directory it writes to, or why it writes to no file - in
/// which case a debug build still writes to stderr, and the reason is the
/// first thing it says there.
pub(crate) fn install(folder: Option<PathBuf>) -> Result<PathBuf, String> {
    match folder {
        Some(folder) => userlog::install_in(folder, userlog::WINDOW, cfg!(debug_assertions)),
        None => userlog::install(userlog::WINDOW, cfg!(debug_assertions)),
    }
}

/// Has every panic of the process written to the log, then handed to the
/// hook that was there before - and with `folder`, the
/// log's, recorded there for the next start to say (`last_run`, decided on
/// 2026-11-11).
///
/// A release build has no console (`windows_subsystem = "windows"`), and
/// the standard hook writes to stderr - so a panic on the window's thread
/// ended the program without a trace, and one on the bridge's thread left a
/// window that no longer heard from the service and a log that said nothing
/// of why. Now the message, the place and a backtrace are a line in the
/// file, at `error`, which the default level writes and the day's size
/// limit lets through; written as it happens, before the process ends.
///
/// Called right after [`install`], so a panic at any point after the log
/// exists is said; a panic before it has nowhere to be said. Assembled in
/// the hook itself, as the service's is (`crates/hwcockpitd/src/panic.rs`),
/// so that nothing in this path can panic a second time
/// (`userlog::panic_parts`): the record is a file written or not, its
/// failure passed over.
pub(crate) fn report_panics(folder: Option<PathBuf>) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let (what, at) = userlog::panic_parts(info);
        tracing::error!(
            thread = std::thread::current().name().unwrap_or("unnamed"),
            at = %at,
            backtrace = %std::backtrace::Backtrace::force_capture(),
            "the interface panicked: {what}"
        );
        if let Some(folder) = &folder {
            last_run::record(folder, Mishap::Panicked);
        }
        // Kept, because it is what shows a panic in a debug build started
        // from a terminal.
        previous(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::{EnvFilter, fmt};

    /// What a test's log is written to.
    #[derive(Clone, Default)]
    struct Kept(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for Kept {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// A panic on a thread of the window's is a line in its log, at the
    /// default level: the message, the thread, the place and a backtrace -
    /// and a record in the log's folder, which the next start says
    /// (decided on 2026-11-11). Proves the wiring through a real panic, the
    /// hook put back afterwards.
    #[test]
    fn a_panic_is_written_to_the_log_and_recorded_for_the_next_start() {
        let kept = Kept::default();
        let writer = kept.clone();
        let subscriber = tracing_subscriber::registry()
            .with(EnvFilter::new(userlog::DEFAULT_LEVEL))
            .with(
                fmt::layer()
                    .with_writer(move || writer.clone())
                    .with_ansi(false),
            );
        let folder = last_run::tests::Scratch::new();

        let before = std::panic::take_hook();
        // Quiet behind it: the standard hook would print the panic among
        // the test's output.
        std::panic::set_hook(Box::new(|_| {}));
        report_panics(Some(folder.0.clone()));
        let caught = std::thread::Builder::new()
            .name("hwcockpit-ui-bridge".to_owned())
            .spawn(move || {
                tracing::subscriber::with_default(subscriber, || {
                    std::panic::catch_unwind(|| panic!("the bridge fell over")).is_err()
                })
            })
            .expect("a thread")
            .join()
            .expect("the panic was caught on its thread");
        std::panic::set_hook(before);
        assert!(caught);

        let text = String::from_utf8(
            kept.0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone(),
        )
        .expect("text");
        assert!(text.contains("ERROR"), "{text}");
        assert!(
            text.contains("the interface panicked: the bridge fell over"),
            "{text}"
        );
        assert!(text.contains("thread=\"hwcockpit-ui-bridge\""), "{text}");
        assert!(text.contains("logging.rs"), "the place: {text}");
        assert!(text.contains("backtrace="), "{text}");
        assert_eq!(last_run::left(&folder.0), vec![Mishap::Panicked]);
    }
}
