// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The detailed report, started from the window (ADR-0187).
//!
//! The service's binary beside this program, `hwcockpit-service.exe`, runs
//! `--diagnose --measure` elevated, as a process of its own - beside the
//! running service or without it. It measures a minute, two with load, and
//! writes one text file. This program tells it where, waits for it, reads the
//! file, deletes it and hands the text to the window, which shows it before
//! anything is saved, as it shows the quick report.
//!
//! # Where the file goes
//!
//! Into `%TEMP%\HardwareCockpit\`, under a name drawn at random for each run
//! (`detailed-<16 hex digits>.txt`): the folder belongs to the person whose
//! window this is, and a name nobody can know beforehand cannot be laid out
//! in advance for the elevated process to write through. The file is
//! deleted once it is read. A run that is still going when the window stops
//! waiting writes it later and leaves it there.
//!
//! # What comes back
//!
//! The text, cleaned as the diagnostic bundle is (`bundle::cleaned`): the
//! report names no machine already, and a path in a raw record would
//! still name the profile folder. With it the length the run measured, its
//! ticks, and the name it saves under (`Errand::SaveReport`): `detailed-<token>`,
//! after the token in the report's header.
//!
//! # Failures
//!
//! - `missing`: the service's binary is not beside this program;
//! - `declined`: somebody said no to Windows' prompt, and nothing ran;
//! - `failed`: it ended with another code than 0 (`data.exit_code`), ended
//!   with 0 and wrote no file (`data.exit_code: 0`, `data.no_file: true`; a
//!   binary from before `--measure`), or Windows did not start it (no data);
//! - `timeout`: it did not end within its length and a minute;
//! - `busy`: another detailed run from this program is still waited for.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use hwcockpit_platform::PlatformError;
use hwcockpit_platform::desktop::elevate::Elevated;
use serde_json::json;

use crate::bridge::{Failure, FailureCode};
use crate::bundle::{self, Names};

/// The service's binary as the installer lays it down beside this program
/// (ADR-0096). A development build finds one of that name beside it only
/// where one was put there, as for the command line (`elevated` in
/// `control.rs`).
pub(crate) const SERVICE_PROGRAM: &str = "hwcockpit-service.exe";

/// How long the run measures: a minute, two with load (ADR-0187, decision).
const PLAIN_SECONDS: u32 = 60;
const LOADED_SECONDS: u32 = 120;

/// What the run is waited for beyond its length: the quick report it begins
/// with, the captures, and Windows starting it.
const MARGIN: Duration = Duration::from_secs(60);

/// Whether a run of this program is being waited for.
static RUNNING: AtomicBool = AtomicBool::new(false);

/// The ticks the window sets, each off unless set (ADR-0187).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Ticks {
    /// "Last erzeugen": load on the processor and the memory; the fans get
    /// loud.
    pub(crate) load: bool,
    /// "Firmware-Befehle senden": the SMU's table.
    pub(crate) firmware: bool,
    /// "Erweiterte Register lesen": the memory controller.
    pub(crate) registers: bool,
}

impl Ticks {
    /// How long the run measures.
    pub(crate) fn seconds(self) -> u32 {
        if self.load {
            LOADED_SECONDS
        } else {
            PLAIN_SECONDS
        }
    }

    /// How long it is waited for.
    pub(crate) fn patience(self) -> Duration {
        Duration::from_secs(u64::from(self.seconds())) + MARGIN
    }

    /// The service binary's arguments, every one of them fixed here and none
    /// taken from what somebody typed: a command line assembled from input is
    /// a road into a process that runs as an administrator.
    pub(crate) fn arguments(self, out: &Path) -> Vec<String> {
        let mut arguments = vec!["--diagnose".to_owned(), "--measure".to_owned()];
        for (set, flag) in [
            (self.load, "--load"),
            (self.firmware, "--firmware"),
            (self.registers, "--registers"),
        ] {
            if set {
                arguments.push(flag.to_owned());
            }
        }
        arguments.push("--out".to_owned());
        arguments.push(out.display().to_string());
        arguments
    }
}

/// A detailed report, with how it was made and the name it saves under.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Detailed {
    /// The report itself, cleaned of this session's names.
    pub(crate) text: String,
    /// What it calls itself, for `Errand::SaveReport`: `detailed-<token>`.
    pub(crate) report: String,
    /// How long the run measured, in seconds.
    pub(crate) seconds: u32,
    /// Whether it put load on the machine.
    pub(crate) load: bool,
    /// Whether it sent the commands to the firmware.
    pub(crate) firmware: bool,
    /// Whether it read the extended registers.
    pub(crate) registers: bool,
}

/// One run claimed; given back when dropped.
pub(crate) struct Claim<'a>(&'a AtomicBool);

impl<'a> Claim<'a> {
    /// The run, unless one is waited for already.
    pub(crate) fn of(running: &'a AtomicBool) -> Option<Self> {
        running
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
            .then_some(Self(running))
    }

    /// This program's one run.
    pub(crate) fn this_program() -> Option<Claim<'static>> {
        Claim::of(&RUNNING)
    }
}

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Where this run writes: the folder, and a name drawn at random.
pub(crate) fn out_file(folder: &Path) -> PathBuf {
    let drawn = hwcockpit_platform::random_bytes::<8>().map_or_else(
        // No generator: the process and the moment, which still differ
        // between two runs.
        || {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |since| since.subsec_nanos());
            format!("{:08x}{nanos:08x}", std::process::id())
        },
        |bytes| {
            bytes.iter().fold(String::new(), |mut text, byte| {
                let _ = write!(text, "{byte:02x}");
                text
            })
        },
    );
    folder.join(format!("detailed-{drawn}.txt"))
}

/// The token in a report's header, `Report:       <token>`; none where the
/// report had no salt and says so.
pub(crate) fn token_of(text: &str) -> Option<&str> {
    text.lines()
        .take(40)
        .find_map(|line| line.strip_prefix("Report:"))
        .map(str::trim)
        .filter(|token| !token.is_empty() && !token.starts_with('-'))
}

/// Runs the binary through `start`, and turns what came of it into the
/// report or a failure. The file is deleted once it is read, and also
/// after a failure that left one.
pub(crate) fn run(
    ticks: Ticks,
    program: &Path,
    out: &Path,
    names: &Names,
    start: impl FnOnce(&Path, &[&str], Duration) -> Result<Elevated, PlatformError>,
) -> Result<Detailed, Failure> {
    if !program.is_file() {
        tracing::warn!(program = %program.display(), "the service's binary is missing");
        return Err(Failure::of(FailureCode::Missing));
    }
    if let Some(folder) = out.parent()
        && let Err(problem) = std::fs::create_dir_all(folder)
    {
        tracing::warn!(problem = %problem, "the folder for the detailed report could not be made");
        return Err(Failure::of(FailureCode::Failed));
    }
    // The folder is in the user's own temporary folder, and the program
    // started next runs elevated: a junction put there in its place would
    // turn the report's write into a write somewhere else, with an
    // administrator's rights (CWE-59).
    if let Some(folder) = out.parent()
        && redirects(folder)
    {
        tracing::warn!(folder = %folder.display(), "the folder for the detailed report is a link - not used");
        return Err(Failure::of(FailureCode::Failed));
    }

    let arguments = ticks.arguments(out);
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let ran = start(program, &arguments, ticks.patience());

    let code = match ran {
        Ok(Elevated::Finished(code)) => code,
        Ok(Elevated::Declined) => return Err(Failure::of(FailureCode::Declined)),
        // Still running: it writes the file later, and nobody here waits
        // for it any more. Left where it lands.
        Ok(Elevated::StillRunning) => {
            tracing::warn!(within = ?ticks.patience(), "the detailed report did not end in time");
            return Err(Failure::of(FailureCode::Timeout));
        }
        Err(problem) => {
            tracing::warn!(problem = %problem, "the service's binary could not be started elevated");
            return Err(Failure::of(FailureCode::Failed));
        }
    };
    let read = std::fs::read(out);
    let _ = std::fs::remove_file(out);
    if code != 0 {
        tracing::warn!(code, "the detailed report failed");
        return Err(failed(json!({ "exit_code": code })));
    }
    let Ok(bytes) = read else {
        tracing::warn!("the detailed report ended well and wrote no file");
        return Err(failed(json!({ "exit_code": 0, "no_file": true })));
    };

    let text = bundle::cleaned(&String::from_utf8_lossy(&bytes), names);
    let report = token_of(&text).map_or_else(
        || "detailed".to_owned(),
        |token| format!("detailed-{token}"),
    );
    Ok(Detailed {
        text,
        report,
        seconds: ticks.seconds(),
        load: ticks.load,
        firmware: ticks.firmware,
        registers: ticks.registers,
    })
}

/// Whether a folder is a link to somewhere else - a junction or a symbolic
/// link, both reparse points to Windows - rather than a folder of its own.
/// One that cannot be looked at counts as one.
fn redirects(folder: &Path) -> bool {
    /// `FILE_ATTRIBUTE_REPARSE_POINT` (`winnt.h`).
    #[cfg(windows)]
    const REPARSE_POINT: u32 = 0x400;

    let Ok(found) = std::fs::symlink_metadata(folder) else {
        return true;
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if found.file_attributes() & REPARSE_POINT != 0 {
            return true;
        }
    }
    found.file_type().is_symlink() || !found.is_dir()
}

/// `failed`, with what is known.
fn failed(data: serde_json::Value) -> Failure {
    Failure::with(FailureCode::Failed, data)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of its own is used, a file or nothing is not.
    #[test]
    fn only_a_folder_of_its_own_is_written_into() {
        let folder = Folder::new("plain");
        assert!(!redirects(&folder.0));
        let file = folder.0.join("a-file");
        std::fs::write(&file, b"").expect("a file");
        assert!(redirects(&file));
        assert!(redirects(&folder.0.join("not-there")));
    }

    /// A folder of the test's own, removed when dropped.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("hwcockpit-detailed-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&path).expect("folder");
            Self(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A stand-in for the service's binary: a file that is there.
    fn program(folder: &Folder) -> PathBuf {
        let program = folder.0.join(SERVICE_PROGRAM);
        std::fs::write(&program, b"").expect("program");
        program
    }

    fn names() -> Names {
        Names {
            account: Some("ada".to_owned()),
            domain: Some("WORKGROUP".to_owned()),
            computer: Some("ADA-DESK".to_owned()),
            profile: Some(r"C:\Users\ada".to_owned()),
        }
    }

    #[test]
    fn a_run_is_a_minute_or_two_with_load() {
        assert_eq!(Ticks::default().seconds(), 60);
        assert_eq!(Ticks::default().patience(), Duration::from_secs(120));
        let loaded = Ticks {
            load: true,
            ..Ticks::default()
        };
        assert_eq!(loaded.seconds(), 120);
        assert_eq!(loaded.patience(), Duration::from_secs(180));
    }

    #[test]
    fn the_binary_is_given_the_ticks_and_the_file() {
        let out = Path::new(r"C:\Temp\HardwareCockpit\detailed-00.txt");
        assert_eq!(
            Ticks::default().arguments(out),
            [
                "--diagnose",
                "--measure",
                "--out",
                r"C:\Temp\HardwareCockpit\detailed-00.txt"
            ]
        );
        let all = Ticks {
            load: true,
            firmware: true,
            registers: true,
        };
        assert_eq!(
            all.arguments(out),
            [
                "--diagnose",
                "--measure",
                "--load",
                "--firmware",
                "--registers",
                "--out",
                r"C:\Temp\HardwareCockpit\detailed-00.txt"
            ]
        );
    }

    #[test]
    fn two_runs_write_to_two_names_in_the_folder() {
        let folder = Path::new(r"C:\Temp\HardwareCockpit");
        let one = out_file(folder);
        let other = out_file(folder);
        assert_ne!(one, other);
        assert_eq!(one.parent(), Some(folder));
        let name = one.file_name().and_then(|name| name.to_str()).unwrap_or("");
        assert!(name.starts_with("detailed-"), "{name}");
        assert_eq!(
            one.extension().and_then(|extension| extension.to_str()),
            Some("txt")
        );
    }

    /// The whole road with a stand-in for Windows that writes what the
    /// binary would: read, cleaned, named after its token, and gone from
    /// the folder.
    #[test]
    fn a_run_that_wrote_its_file_is_read_cleaned_and_deleted() {
        let folder = Folder::new("written");
        let program = program(&folder);
        let out = folder.0.join("HardwareCockpit").join("detailed-1.txt");
        let ticks = Ticks {
            load: true,
            registers: true,
            ..Ticks::default()
        };
        let mut patience = Duration::ZERO;
        let detailed = run(ticks, &program, &out, &names(), |_, arguments, within| {
            patience = within;
            assert!(arguments.contains(&"--load") && arguments.contains(&"--registers"));
            assert!(!arguments.contains(&"--firmware"));
            let file = arguments.last().expect("the file");
            std::fs::write(
                file,
                "HardwareCockpit hardware report\nReport:       1a2b3c4d\nwritten to C:\\Users\\ada\\x on ADA-DESK\n",
            )
            .expect("written");
            Ok(Elevated::Finished(0))
        })
        .expect("the report");
        assert_eq!(patience, Duration::from_secs(180));
        assert_eq!(detailed.report, "detailed-1a2b3c4d");
        assert_eq!(detailed.seconds, 120);
        assert!(detailed.load && detailed.registers && !detailed.firmware);
        assert!(
            detailed.text.contains(r"%USERPROFILE%\x on <computer>"),
            "{}",
            detailed.text
        );
        assert!(!out.exists(), "the file is deleted once read");
    }

    fn code_of(result: Result<Detailed, Failure>) -> (FailureCode, Option<serde_json::Value>) {
        let failure = result.expect_err("a failure");
        (failure.code, failure.data)
    }

    #[test]
    fn each_ending_is_its_own_failure() {
        let folder = Folder::new("endings");
        let program = program(&folder);
        let out = folder.0.join("detailed-2.txt");
        let ticks = Ticks::default();

        let declined = run(ticks, &program, &out, &names(), |_, _, _| {
            Ok(Elevated::Declined)
        });
        assert_eq!(code_of(declined), (FailureCode::Declined, None));

        let timeout = run(ticks, &program, &out, &names(), |_, _, _| {
            Ok(Elevated::StillRunning)
        });
        assert_eq!(code_of(timeout), (FailureCode::Timeout, None));

        let failed = run(ticks, &program, &out, &names(), |_, arguments, _| {
            std::fs::write(arguments.last().expect("file"), "half").expect("written");
            Ok(Elevated::Finished(1))
        });
        assert_eq!(
            code_of(failed),
            (FailureCode::Failed, Some(json!({ "exit_code": 1 })))
        );
        assert!(!out.exists(), "a failed run's file is not left behind");

        let silent = run(ticks, &program, &out, &names(), |_, _, _| {
            Ok(Elevated::Finished(0))
        });
        assert_eq!(
            code_of(silent),
            (
                FailureCode::Failed,
                Some(json!({ "exit_code": 0, "no_file": true }))
            )
        );

        let unstarted = run(ticks, &program, &out, &names(), |_, _, _| {
            Err(PlatformError::Call {
                call: "ShellExecuteExW",
                source: std::io::Error::other("no"),
            })
        });
        assert_eq!(code_of(unstarted), (FailureCode::Failed, None));
    }

    #[test]
    fn a_missing_binary_starts_nothing() {
        let folder = Folder::new("missing");
        let program = folder.0.join(SERVICE_PROGRAM);
        let missing = run(
            Ticks::default(),
            &program,
            &folder.0.join("x.txt"),
            &names(),
            |_, _, _| panic!("nothing is started"),
        );
        assert_eq!(code_of(missing), (FailureCode::Missing, None));
    }

    #[test]
    fn a_second_run_is_refused_while_one_is_waited_for() {
        let running = AtomicBool::new(false);
        let first = Claim::of(&running).expect("the first");
        assert!(Claim::of(&running).is_none());
        drop(first);
        assert!(Claim::of(&running).is_some());
    }

    #[test]
    fn the_token_is_read_from_the_header() {
        assert_eq!(token_of("x\nReport:       1a2b3c4d\n"), Some("1a2b3c4d"));
        assert_eq!(token_of("Report:       - (no salt)\n"), None);
        assert_eq!(token_of("nothing"), None);
    }
}
