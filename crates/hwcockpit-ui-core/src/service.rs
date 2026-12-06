// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the window learns about its own programs from Windows and from the
//! command line beside it, rather than from the service (ADR-0128,
//! ADR-0129).
//!
//! The service says how it regulates. It cannot say how it is registered,
//! and when it is gone it says nothing at all - which is exactly when the
//! service's page has to have something to show. So two questions go past
//! it:
//!
//! - **to the service control manager**: whether the service is installed,
//!   whether it runs, how it is set to start, as what and from which file.
//!   Windows answers these to every user, so asking raises no prompt
//!   (`hwcockpit_platform::scm::facts`);
//! - **to the command line beside this program**: which build it is. The
//!   window is built with it and is meant to be installed with it, and
//!   nothing makes sure of that (ADR-0128).
//!
//! Kept apart from what asks Windows (`control.rs`) so that what is plain
//! arithmetic - a path out of a registered command line, three facts out of
//! three lines - can be tested without a window and without a service.

use std::path::Path;
use std::time::UNIX_EPOCH;

use hwcockpit_platform::registration::SERVICE_NAME;
use hwcockpit_platform::scm::{self, Running, StartType};
use serde::{Deserialize, Serialize};

/// Whether the service runs, as Windows reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceRunning {
    /// It runs.
    Running,
    /// It does not.
    Stopped,
    /// On its way from one to the other.
    Moving,
}

/// How the service is set to start.
///
/// Read and written: the window shows it and, through the elevated command
/// line, sets it (`control::Control::set_start_type`). `Other` is only
/// ever read - a way drivers start, which no HardwareCockpit is registered with and
/// which is offered to nobody as a setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceStartType {
    /// With Windows.
    Automatic,
    /// When somebody starts it.
    Manual,
    /// Not at all, until the setting is changed.
    Disabled,
    /// None of the three.
    Other,
}

impl ServiceStartType {
    /// The word the command line reads for this start type
    /// (`hwcockpit service start-type`, `crates/hwcockpit/src/service.rs`), or
    /// nothing for the one that cannot be set. English since 2026-10-21, as
    /// every word the command line takes; the German ones it was called with
    /// before are still read there.
    pub fn word(self) -> Option<&'static str> {
        match self {
            Self::Automatic => Some("automatic"),
            Self::Manual => Some("manual"),
            Self::Disabled => Some("disabled"),
            Self::Other => None,
        }
    }
}

/// What Windows says about the installed service (ADR-0129).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceFacts {
    /// Whether it runs.
    pub running: ServiceRunning,
    /// How it is set to start.
    pub start_type: ServiceStartType,
    /// The account it runs as, as the service manager names it.
    pub account: String,
    /// The program it is registered with - the path alone, without the
    /// quotes and the arguments of the registered command line.
    pub program: String,
    /// The process, while there is one.
    pub process: Option<u32>,
    /// When that program's file was last written, in seconds since 1970 -
    /// which for an installed program is when it was installed. A fact
    /// about this machine and not about the build: a file copied yesterday
    /// from a build of last month says yesterday (ADR-0128). Absent where
    /// the file cannot be asked - it is in a folder this account may not
    /// read, or it is gone.
    pub written: Option<u64>,
}

/// Asks Windows about the service.
///
/// `Ok(None)` where no service of that name is installed - a fact, and the
/// page says it. `Err` where the question itself failed, which is not the
/// same thing and must not be shown as "not installed".
pub fn facts() -> Result<Option<ServiceFacts>, String> {
    let Some(found) = scm::facts(SERVICE_NAME).map_err(|problem| problem.to_string())? else {
        return Ok(None);
    };
    let program = program_of(&found.program).to_owned();
    let written = std::fs::metadata(&program)
        .and_then(|file| file.modified())
        .ok()
        .and_then(|moment| moment.duration_since(UNIX_EPOCH).ok())
        .map(|since| since.as_secs());
    Ok(Some(ServiceFacts {
        running: match found.running {
            Running::Running => ServiceRunning::Running,
            Running::Stopped => ServiceRunning::Stopped,
            Running::Moving => ServiceRunning::Moving,
        },
        start_type: match found.start_type {
            StartType::Automatic => ServiceStartType::Automatic,
            StartType::Manual => ServiceStartType::Manual,
            StartType::Disabled => ServiceStartType::Disabled,
            StartType::Other => ServiceStartType::Other,
        },
        account: found.account,
        program,
        process: found.process,
        written,
    }))
}

/// The program's path out of the command line a service is registered with.
///
/// Windows keeps one string: the path, in quotes where it has blanks, and
/// whatever arguments follow. HardwareCockpit registers its own in quotes
/// (`registration::register`), so the quoted form is the one that matters;
/// an unquoted one is read up to its first blank, which is right for every
/// path without one and the best that can be said of the rest.
fn program_of(command_line: &str) -> &str {
    let text = command_line.trim();
    if let Some(quoted) = text.strip_prefix('"') {
        return quoted.split('"').next().unwrap_or(quoted);
    }
    text.split(' ').next().unwrap_or(text)
}

/// Which build a program is: its version, the commit it was built from and
/// the day of that commit (ADR-0128).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgramBuild {
    /// The version, which names a release and not a build.
    pub version: String,
    /// `git describe --always --dirty`, or `unbekannt`.
    pub commit: String,
    /// The day of that commit, `2026-10-11`, or `unbekannt`.
    pub committed: String,
}

/// The build out of what `hwcockpit version --plain` prints: one fact a line,
/// `name=value`.
///
/// All three or nothing. A command line from before it knew `--plain`
/// answers with its ordinary sentences, in which no line reads `commit=`,
/// and half a build is not something to put beside two whole ones.
fn build_of(said: &str) -> Option<ProgramBuild> {
    let fact = |name: &str| {
        said.lines()
            .filter_map(|line| line.trim().split_once('='))
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    };
    Some(ProgramBuild {
        version: fact("version")?,
        commit: fact("commit")?,
        committed: fact("committed")?,
    })
}

/// Asks the command line at `program` which build it is.
///
/// Started as this account and unelevated, with a fixed word and a fixed
/// switch; it opens no pipe and waits for nobody
/// (`version_plain` in `crates/hwcockpit/src/main.rs`). `None` where the
/// program is not there, does not start, or does not answer in the form
/// this reads - an older command line, which is itself the finding the page
/// is for.
pub fn command_line_build(program: &Path) -> Option<ProgramBuild> {
    let mut asking = std::process::Command::new(program);
    asking.args(["version", "--plain"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // `CREATE_NO_WINDOW`: a console program started from a window would
        // otherwise flash a console of its own for the moment it runs.
        asking.creation_flags(0x0800_0000);
    }
    // What `output` sets up, done by hand, because the child's number is
    // needed while it runs: nothing to read from, and both of its streams
    // caught.
    asking
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let child = asking.spawn().ok()?;
    let said = child.wait_with_output().ok()?;
    build_of(&String::from_utf8_lossy(&said.stdout))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_is_read_out_of_the_registered_command_line() {
        // As HardwareCockpit registers itself: quoted, with its one argument after.
        assert_eq!(
            program_of(
                r#""C:\Program Files\HardwareCockpit\hwcockpit-service.exe" --restore-only"#
            ),
            r"C:\Program Files\HardwareCockpit\hwcockpit-service.exe"
        );
        assert_eq!(
            program_of(r#""C:\Program Files\HardwareCockpit\hwcockpit-service.exe""#),
            r"C:\Program Files\HardwareCockpit\hwcockpit-service.exe"
        );
        // Unquoted, as other services are: up to the first blank.
        assert_eq!(
            program_of(r"C:\Windows\System32\svchost.exe -k netsvcs"),
            r"C:\Windows\System32\svchost.exe"
        );
        assert_eq!(program_of(r"C:\Tools\service.exe"), r"C:\Tools\service.exe");
        assert_eq!(program_of(""), "");
    }

    #[test]
    fn a_build_is_read_from_three_plain_lines() {
        let said = "version=0.1.0\r\ncommit=a1b2c3d-dirty\r\ncommitted=2026-10-11\r\n";
        assert_eq!(
            build_of(said),
            Some(ProgramBuild {
                version: "0.1.0".to_owned(),
                commit: "a1b2c3d-dirty".to_owned(),
                committed: "2026-10-11".to_owned(),
            })
        );
    }

    #[test]
    fn a_command_line_that_answers_in_sentences_names_no_build() {
        // What `hwcockpit version` said before it knew `--plain`: the switch
        // is ignored and the ordinary sentences come.
        let said = "hwcockpit 0.1.0\nProtokoll 1\nDienst nicht erreichbar\n";
        assert_eq!(build_of(said), None);
        // And half a build is none.
        assert_eq!(build_of("version=0.1.0\ncommit=a1b2c3d\n"), None);
        assert_eq!(
            build_of("version=0.1.0\ncommit=\ncommitted=2026-10-11\n"),
            None
        );
        assert_eq!(build_of(""), None);
    }

    #[test]
    fn a_command_line_that_is_not_there_names_no_build() {
        let nowhere = std::env::temp_dir().join(format!(
            "hwcockpit-no-such-program-{}.exe",
            std::process::id()
        ));
        assert_eq!(command_line_build(&nowhere), None);
    }

    #[test]
    fn only_three_start_types_have_a_word_for_the_command_line() {
        assert_eq!(ServiceStartType::Automatic.word(), Some("automatic"));
        assert_eq!(ServiceStartType::Manual.word(), Some("manual"));
        assert_eq!(ServiceStartType::Disabled.word(), Some("disabled"));
        assert_eq!(ServiceStartType::Other.word(), None);
    }
}
