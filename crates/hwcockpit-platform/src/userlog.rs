// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The log of a program that runs as the person: the window's and the
//! command line's (ADR-0017; the command line's decided on 2026-11-11).
//!
//! # Where, and for how long
//!
//! One file a day per program in `%LOCALAPPDATA%\HardwareCockpit\logs\`, named
//! `<prefix>.<date>.log` - `ui` for the window, `cli` for the command line -
//! the oldest of each removed once there are seven. Per user and per
//! machine: the service's directory under `%ProgramData%` is read-only for
//! users, and a log belongs to this machine rather than to a roaming
//! profile. What is written is `warn` and worse unless `HWCOCKPIT_LOG` says
//! otherwise - the same variable, and the same syntax, as the service's.
//!
//! # Written as it happens
//!
//! Synchronously, not through a background writer. At `warn` this is a few
//! lines a day, and a background writer would lose the last lines before
//! an exit that runs no destructors, which are the ones most worth
//! reading.
//!
//! # Here and not in each program
//!
//! The two programs keep the same rules - the place, the week, the level,
//! the day's size limit (`logsize`) - and neither may depend on the other's
//! crate. The service hangs its own writer on `tracing`, with its audit and
//! its queue (ADR-0235); these two have neither.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use tracing_appender::rolling::{Builder, RollingFileAppender, Rotation};
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, fmt};

use crate::logsize::Cap;

/// How many daily files of each program are kept: a week (ADR-0017).
pub const KEEP_FILES: usize = 7;

/// What is written unless `HWCOCKPIT_LOG` says otherwise.
pub const DEFAULT_LEVEL: &str = "warn";

/// The variable that overrides it - the service's own (`hwcockpitd`).
pub const LEVEL_VARIABLE: &str = "HWCOCKPIT_LOG";

/// The start of the window's file names; the date and `.log` follow.
pub const WINDOW: &str = "ui";

/// The start of the command line's file names.
pub const COMMAND_LINE: &str = "cli";

/// Where the logs live, given the value of `%LOCALAPPDATA%`.
///
/// Nothing when the variable is missing or empty: guessing at a user
/// directory would scatter log files where nobody looks for them.
pub fn directory(local_app_data: Option<&OsStr>) -> Option<PathBuf> {
    let base = local_app_data.filter(|value| !value.is_empty())?;
    Some(PathBuf::from(base).join("HardwareCockpit").join("logs"))
}

/// The directory of this process's user, from `%LOCALAPPDATA%`.
pub fn this_user() -> Option<PathBuf> {
    directory(std::env::var_os("LOCALAPPDATA").as_deref())
}

/// The daily file of the program named by `prefix` in that directory,
/// creating the directory if need be.
///
/// # Errors
///
/// Why there is no file: the directory could not be made, or the file not
/// opened, in words.
pub fn appender(directory: &Path, prefix: &str) -> Result<RollingFileAppender, String> {
    std::fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    Builder::new()
        .rotation(Rotation::DAILY)
        .filename_prefix(prefix)
        .filename_suffix("log")
        .max_log_files(KEEP_FILES)
        .build(directory)
        .map_err(|error| error.to_string())
}

/// What is written: `HWCOCKPIT_LOG` if it is set and makes sense, else `warn`.
fn filter() -> EnvFilter {
    EnvFilter::try_from_env(LEVEL_VARIABLE).unwrap_or_else(|_| EnvFilter::new(DEFAULT_LEVEL))
}

/// Installs the log of the program named by `prefix` for the whole process,
/// and with `console` the same lines on stderr as well - for the window's
/// debug build started from a terminal; never for the command line, whose
/// stderr is what it says to the person.
///
/// Returns the directory it writes to.
///
/// # Errors
///
/// Why it writes to no file - in which case the console, where asked for,
/// still gets the lines, and the reason is the first thing it says there.
/// Installing twice is a mistake, not a catastrophe: the second attempt is
/// refused and reported the same way.
pub fn install(prefix: &str, console: bool) -> Result<PathBuf, String> {
    install_into(
        place_for(crate::is_elevated().ok(), this_user()),
        prefix,
        console,
    )
}

/// Where a run may keep its log in this user's profile, given whether it is
/// elevated: nowhere where it is, or where that cannot be told.
///
/// The profile is the user's to change from a process without elevation, and
/// the file appender creates folders, opens the day's file and removes old ones
/// there by name, following junctions and links. An elevated run of the command
/// line or of the window - started through a prompt somebody answered - would
/// do that with an administrator's token, wherever such a link points. The
/// price: the lines of an elevated run are not kept. The window that started it
/// learns what came of it from its exit code alone, and says that in its own
/// log.
fn place_for(elevated: Option<bool>, directory: Option<PathBuf>) -> Result<PathBuf, String> {
    match elevated {
        Some(false) => directory.ok_or_else(|| "LOCALAPPDATA is not set".to_owned()),
        Some(true) => Err("this run is elevated, and keeps no file in the user's profile".to_owned()),
        None => Err("whether this run is elevated cannot be told, so it keeps no file in the user's profile".to_owned()),
    }
}

/// [`install`] into `directory` in place of this user's: where a run of the
/// window against its made-up service keeps its log apart from the
/// installed one's (`own_folder` in `crates/hwcockpit-ui/src/mock.rs`).
///
/// # Errors
///
/// As [`install`]'s.
pub fn install_in(directory: PathBuf, prefix: &str, console: bool) -> Result<PathBuf, String> {
    install_into(Ok(directory), prefix, console)
}

/// [`install`] into `directory`, or into no file for the reason it gives.
fn install_into(
    directory: Result<PathBuf, String>,
    prefix: &str,
    console: bool,
) -> Result<PathBuf, String> {
    let file = directory
        .and_then(|directory| appender(&directory, prefix).map(|appender| (directory, appender)));

    let console = console.then(|| fmt::layer().with_writer(std::io::stderr));
    let (written, outcome) = match file {
        Ok((directory, appender)) => (
            Some(fmt::layer().with_writer(capped(appender)).with_ansi(false)),
            Ok(directory),
        ),
        Err(reason) => (None, Err(reason)),
    };

    tracing_subscriber::registry()
        .with(filter())
        .with(written)
        .with(console)
        .try_init()
        .map_err(|error| error.to_string())?;

    if let Err(reason) = &outcome {
        tracing::warn!(problem = reason.as_str(), "no log file is kept");
    }
    outcome
}

/// What a panic carried and where it happened, as a panic hook says them:
/// two downcasts that cannot fail and a place that may be absent, so that
/// nothing in a hook can panic a second time.
pub fn panic_parts(info: &std::panic::PanicHookInfo<'_>) -> (String, String) {
    let what = info
        .payload()
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| info.payload().downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic that carried no message".to_owned());
    let at = info
        .location()
        .map_or_else(|| "an unknown place".to_owned(), ToString::to_string);
    (what, at)
}

/// The file behind `appender`, with the size limit of a day (ADR-0030).
pub fn capped(appender: RollingFileAppender) -> impl for<'a> MakeWriter<'a> + Send + Sync {
    Capped {
        appender,
        cap: Cap::new(),
    }
}

/// The file, with the size limit of a day.
///
/// The judgement is here rather than in a filter because only the writer
/// knows how many bytes actually went in, and only the event's metadata says
/// whether a line is one to keep whatever the size.
struct Capped {
    appender: RollingFileAppender,
    cap: Cap,
}

impl<'a> MakeWriter<'a> for Capped {
    type Writer = Line<'a>;

    fn make_writer(&'a self) -> Self::Writer {
        Line::Keep(Counted {
            inner: self.appender.make_writer(),
            cap: &self.cap,
        })
    }

    fn make_writer_for(&'a self, meta: &tracing::Metadata<'_>) -> Self::Writer {
        // Warnings and errors go in whatever the size: they are what the
        // file is for. The rest stops once the day is full.
        // Past the second limit nothing goes in, not even those (ADR-0202).
        let keep = *meta.level() <= tracing::Level::WARN;
        let now = SystemTime::now();
        if self.cap.closed(now) || (!keep && self.cap.full(now)) {
            return Line::Skip;
        }
        self.make_writer()
    }
}

/// Where a line goes: into the file, or nowhere.
enum Line<'a> {
    Keep(Counted<'a>),
    Skip,
}

impl std::io::Write for Line<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::Keep(file) => file.write(buf),
            // Taken and dropped: a line the day has no room for is not a
            // failure to write.
            Self::Skip => Ok(buf.len()),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::Keep(file) => file.flush(),
            Self::Skip => Ok(()),
        }
    }
}

/// The file, counting what goes into it.
struct Counted<'a> {
    inner: tracing_appender::rolling::RollingWriter<'a>,
    cap: &'a Cap,
}

impl std::io::Write for Counted<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let written = self.inner.write(buf)?;
        if let Some(notice) = self.cap.wrote(
            u64::try_from(written).unwrap_or(u64::MAX),
            SystemTime::now(),
        ) {
            // Behind the line that filled it, so the gap that follows has a
            // reason right where it starts.
            let _ = self.inner.write_all(notice.as_bytes());
        }
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    /// A directory of its own under the system's temporary one, removed
    /// again when the test is done.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            let unique = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |since| since.as_nanos());
            Self(
                std::env::temp_dir()
                    .join(format!("hwcockpit-userlog-{}-{unique}", std::process::id())),
            )
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_logs_live_under_local_app_data() {
        let place = directory(Some(OsStr::new(r"C:\Users\ada\AppData\Local")));
        assert_eq!(
            place,
            Some(PathBuf::from(
                r"C:\Users\ada\AppData\Local\HardwareCockpit\logs"
            ))
        );
    }

    /// No user directory, no guess at one. An elevated run keeps no file in the
    /// user's profile, nor one that cannot tell whether it is; a run without
    /// elevation keeps its file where it always did.
    #[test]
    fn an_elevated_run_keeps_no_file_in_the_profile() {
        let profile = Some(PathBuf::from(
            r"C:\Users\ada\AppData\Local\HardwareCockpit\logs",
        ));
        assert_eq!(
            place_for(Some(false), profile.clone()),
            Ok(profile.clone().expect("a place"))
        );
        for elevated in [Some(true), None] {
            let refused = place_for(elevated, profile.clone());
            assert!(
                refused
                    .as_ref()
                    .is_err_and(|reason| reason.contains("user's profile")),
                "{elevated:?}: {refused:?}"
            );
        }
        assert!(place_for(Some(false), None).is_err());
    }

    #[test]
    fn without_local_app_data_there_is_no_place() {
        assert_eq!(directory(None), None);
        assert_eq!(directory(Some(OsStr::new(""))), None);
    }

    /// The files written by `subscriber`'s program into `folder` while `say`
    /// runs, by name, with their text.
    fn written(folder: &Path, prefix: &str, say: impl FnOnce()) -> Vec<(String, String)> {
        let appender = appender(folder, prefix).expect("the directory can be made");
        let subscriber = tracing_subscriber::registry()
            .with(EnvFilter::new(DEFAULT_LEVEL))
            .with(fmt::layer().with_writer(capped(appender)).with_ansi(false));
        tracing::subscriber::with_default(subscriber, say);
        let mut files: Vec<(String, String)> = std::fs::read_dir(folder)
            .expect("the directory exists")
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .map(|path| {
                let name = path
                    .file_name()
                    .and_then(OsStr::to_str)
                    .expect("a file name")
                    .to_owned();
                let text = std::fs::read_to_string(&path).expect("the file can be read");
                (name, text)
            })
            .collect();
        files.sort();
        files
    }

    /// What the tray could not do ends up in the window's file, at the
    /// default level - and what is merely informative does not.
    #[test]
    fn a_warning_reaches_the_file_and_information_does_not() {
        let scratch = Scratch::new();
        let files = written(&scratch.0, WINDOW, || {
            tracing::warn!(
                profile = "leise",
                "the profile could not be switched from the tray"
            );
            tracing::info!("the window opened");
        });
        assert_eq!(files.len(), 1, "{files:?}");
        let (name, text) = &files[0];
        assert!(name.starts_with("ui."), "{name}");
        assert!(
            Path::new(name)
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("log")),
            "{name}"
        );
        assert!(
            text.contains("the profile could not be switched from the tray"),
            "{text}"
        );
        assert!(text.contains("profile=\"leise\""), "{text}");
        assert!(!text.contains("the window opened"), "{text}");
        // A file, not a terminal: no colour codes in it.
        assert!(!text.contains('\u{1b}'), "{text}");
    }

    /// The command line's lines go to a file of its own beside the
    /// window's, named `cli.<date>.log` (decided on 2026-11-11).
    #[test]
    fn the_command_line_writes_a_file_of_its_own() {
        let scratch = Scratch::new();
        let _ = written(&scratch.0, WINDOW, || tracing::warn!("from the window"));
        let files = written(&scratch.0, COMMAND_LINE, || {
            tracing::warn!("from the command line");
        });
        assert_eq!(files.len(), 2, "{files:?}");
        let (cli, cli_text) = &files[0];
        let (ui, ui_text) = &files[1];
        assert!(cli.starts_with("cli."), "{cli}");
        assert!(
            Path::new(cli)
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("log")),
            "{cli}"
        );
        assert!(ui.starts_with("ui."), "{ui}");
        assert!(cli_text.contains("from the command line"), "{cli_text}");
        assert!(!cli_text.contains("from the window"), "{cli_text}");
        assert!(!ui_text.contains("from the command line"), "{ui_text}");
    }
}
