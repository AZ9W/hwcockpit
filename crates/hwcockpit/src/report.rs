// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `hwcockpit report` - the hardware report, at either of its two depths
//! (ADR-0187).
//!
//! - **Quick**, `hwcockpit report [<file>]`: the report the window's button
//!   "Bericht erzeugen …" shows, asked of the running service
//!   (`diagnostics.report`, ADR-0068) with the right "Bedienen" it demands,
//!   and written to a file.
//! - **Detailed**, `hwcockpit report --detailed [--load] [--firmware]
//!   [--registers] [--seconds N] [<file>]`: the service's binary started
//!   elevated as a process of its own, `--diagnose --measure`, which runs a
//!   minute - two with load - and writes one file. It needs no running
//!   service, which is often the reason for a report. Windows asks for the
//!   rights; this program waits for the run and says how it ended.
//!
//! The command and its flags are English, as every word the command line
//! takes is since 2026-10-21; what it prints is in the language spoken
//! (NF-012, ADR-0240).
//!
//! # The file's name
//!
//! Without a file named, it goes into the current folder under the report's
//! own token and not the machine's name: `hwcockpit-report-<token>.txt`,
//! the detailed one `hwcockpit-report-detailed-<token>.txt`. The detailed
//! run has to be told where to write before it has drawn its token, so it
//! writes under a working name first, and the file is renamed once its
//! header says the token.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use std::path::{Path, PathBuf};
use std::time::Duration;

use hwcockpit_ipc::Right;
use hwcockpit_ipc::{Client, ClientError, HelloResult, Transport};
use hwcockpit_platform::PlatformError;
use hwcockpit_platform::desktop::elevate::Elevated;
use serde_json::{Value, json};

use crate::connection::Problem;
use crate::words::speech;
use crate::{FAILED, MISUSE, OK};

/// How long the quick report may take: it detects the chips and reads a
/// whole register block. The window waits as long (`answer_within` in
/// `crates/hwcockpit-ui-core/src/bridge.rs`).
const REPORT_WITHIN: Duration = Duration::from_secs(60);

/// How long the detailed run measures without `--seconds`: a minute, two
/// with load (ADR-0187, decision).
const PLAIN_SECONDS: u32 = 60;
const LOADED_SECONDS: u32 = 120;

/// The longest run `--seconds` asks for: an hour. A watch over hours is a
/// question for an ADR of its own (ADR-0187, consequences).
const MOST_SECONDS: u32 = 3600;

/// What the detailed run is waited for beyond its length: the quick report
/// it begins with, the captures, and Windows starting it.
const MARGIN: Duration = Duration::from_secs(60);

/// The service's binary, as the installer names it beside this program
/// (`scripts/build-installer.ps1`, ADR-0096) and as Cargo builds it.
const INSTALLED_SERVICE: &str = "hwcockpit-service.exe";
const BUILT_SERVICE: &str = "hwcockpitd.exe";

/// What was asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Asked {
    /// The report of the running service, to this file or the default one.
    Quick(Option<PathBuf>),
    /// The run over time, in a process of its own.
    Detailed(Detailed),
}

/// The detailed run's ticks, its length and its file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Detailed {
    /// Put load on the processor and the memory for part of the run; the
    /// fans get loud.
    pub(crate) load: bool,
    /// Send the commands to the firmware the run needs: the SMU's table.
    pub(crate) firmware: bool,
    /// Read the registers the service does not: the memory controller's.
    pub(crate) registers: bool,
    /// How long the run measures, where somebody said.
    pub(crate) seconds: Option<u32>,
    /// Where the report goes, where somebody said.
    pub(crate) file: Option<PathBuf>,
}

impl Detailed {
    /// How long the run measures.
    pub(crate) fn length(&self) -> u32 {
        self.seconds.unwrap_or(if self.load {
            LOADED_SECONDS
        } else {
            PLAIN_SECONDS
        })
    }

    /// How long it is waited for: its length and [`MARGIN`].
    pub(crate) fn patience(&self) -> Duration {
        Duration::from_secs(u64::from(self.length())) + MARGIN
    }

    /// The service binary's arguments, `--out` with the file to write.
    ///
    /// `--seconds` only where somebody said: the binary knows its own
    /// minute, and two with load.
    pub(crate) fn arguments(&self, out: &Path) -> Vec<String> {
        let mut arguments = vec!["--diagnose".to_owned(), "--measure".to_owned()];
        if let Some(seconds) = self.seconds {
            arguments.push("--seconds".to_owned());
            arguments.push(seconds.to_string());
        }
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

/// Does what `report …` asks: the quick report through the pipe, the
/// detailed one in a process of its own, elevated, without the pipe.
/// Returns the exit code.
pub(crate) fn command(arguments: &[String]) -> i32 {
    match parse(arguments) {
        Ok(Asked::Quick(file)) => {
            crate::run(|client, greeting| quick(client, greeting, file.as_deref()))
        }
        Ok(Asked::Detailed(asked)) => detailed(&asked),
        Err(sentence) => {
            eprintln!("{sentence}");
            MISUSE
        }
    }
}

/// Reads `report [--detailed [--load] [--firmware] [--registers]
/// [--seconds N]] [<file>]`. The flags in any case and in any order.
pub(crate) fn parse(arguments: &[String]) -> Result<Asked, String> {
    let mut detailed = false;
    let mut ticks = Detailed::default();
    let mut tick_named: Option<String> = None;
    let mut file: Option<PathBuf> = None;

    let mut rest = arguments.iter();
    while let Some(argument) = rest.next() {
        let lower = argument.to_lowercase();
        match lower.as_str() {
            "--detailed" => detailed = true,
            "--load" => {
                ticks.load = true;
                tick_named.get_or_insert_with(|| argument.clone());
            }
            "--firmware" => {
                ticks.firmware = true;
                tick_named.get_or_insert_with(|| argument.clone());
            }
            "--registers" => {
                ticks.registers = true;
                tick_named.get_or_insert_with(|| argument.clone());
            }
            "--seconds" => {
                let Some(value) = rest.next() else {
                    return Err(speech().seconds_missing(argument));
                };
                ticks.seconds = Some(seconds(value)?);
                tick_named.get_or_insert_with(|| argument.clone());
            }
            flag if flag.starts_with("--") => {
                return Err(speech().unknown_flag(
                    argument,
                    &[
                        "--detailed",
                        "--load",
                        "--firmware",
                        "--registers",
                        "--seconds",
                    ],
                ));
            }
            _ if file.is_some() => return Err(speech().extra_argument(argument)),
            _ => file = Some(PathBuf::from(argument)),
        }
    }

    if detailed {
        ticks.file = file;
        return Ok(Asked::Detailed(ticks));
    }
    if let Some(flag) = tick_named {
        return Err(speech().detailed_only(&flag));
    }
    Ok(Asked::Quick(file))
}

/// The seconds `--seconds` names, from 1 to [`MOST_SECONDS`].
fn seconds(value: &str) -> Result<u32, String> {
    match value.parse::<u32>() {
        Ok(seconds) if (1..=MOST_SECONDS).contains(&seconds) => Ok(seconds),
        _ => Err(speech().not_a_duration(value, MOST_SECONDS)),
    }
}

/// The quick report: asked of the service, written to the file.
pub(crate) fn quick<T: Transport>(
    client: &mut Client<T>,
    greeting: &HelloResult,
    file: Option<&Path>,
) -> Result<(), Problem> {
    let words = speech();
    if !greeting.rights.contains(&Right::Operate) {
        eprintln!("{}", words.report_right_missing());
        return Err(Problem::Failed);
    }
    let answer: Result<Value, ClientError> =
        client.call("diagnostics.report", json!({}), REPORT_WITHIN);
    let answer = match answer {
        Ok(answer) => answer,
        // One report at a time (ADR-0068): the window's, or another
        // command line's.
        Err(ClientError::Refused(error)) if error.message == "busy" => {
            eprintln!("{}", words.report_busy());
            return Err(Problem::Failed);
        }
        Err(other) => return Err(other.into()),
    };
    let text = answer["text"].as_str().unwrap_or_default();
    let token = answer["report"].as_str().unwrap_or_default();
    if text.is_empty() {
        eprintln!("{}", words.report_empty());
        return Err(Problem::Failed);
    }

    let path = file.map_or_else(|| PathBuf::from(quick_name(token)), Path::to_path_buf);
    let path = std::path::absolute(&path).unwrap_or(path);
    if let Err(error) = crate::files::write_whole(&path, text) {
        eprintln!("{}", words.not_written(&path, &error));
        return Err(Problem::Failed);
    }
    say!("{}", words.report_written(&path));
    say!("{}", words.report_read_first());
    Ok(())
}

/// Starts the detailed run elevated, waits for it, and says how it ended.
/// Returns the exit code.
pub(crate) fn detailed(asked: &Detailed) -> i32 {
    let own = std::env::current_exe().unwrap_or_default();
    let Some(program) = service_program(&own, Path::is_file) else {
        eprintln!(
            "{}",
            missing(own.parent().unwrap_or_else(|| Path::new(".")))
        );
        return FAILED;
    };
    detailed_with(asked, &program, |program, arguments, patience| {
        hwcockpit_platform::desktop::elevate::run_elevated(program, arguments, patience)
    })
}

/// [`detailed`] with the program found and the elevated start handed in, so
/// that a test can stand in for Windows and the service binary both.
pub(crate) fn detailed_with(
    asked: &Detailed,
    program: &Path,
    start: impl FnOnce(&Path, &[&str], Duration) -> Result<Elevated, PlatformError>,
) -> i32 {
    // Absolute: the elevated process does not start in this folder.
    let named = asked
        .file
        .as_deref()
        .map(|file| std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf()));
    let out = named.clone().unwrap_or_else(|| {
        let working = PathBuf::from(working_name(std::process::id()));
        std::path::absolute(&working).unwrap_or(working)
    });

    for line in announcement(asked) {
        say!("{line}");
    }

    let arguments = asked.arguments(&out);
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let ran = start(program, &arguments, asked.patience());

    let ended = Ended::of(&ran, out.is_file());
    if ended != Ended::Written {
        // A run that failed may still have left a file behind; the reader
        // is told where, rather than it being taken away unseen.
        for line in ended.words(asked, &out) {
            eprintln!("{line}");
        }
        if let Err(problem) = &ran {
            eprintln!("  ({problem})");
        }
        return FAILED;
    }

    let path = match named {
        Some(named) => named,
        None => renamed(&out),
    };
    say!("{}", speech().detailed_written(&path));
    say!("{}", speech().report_read_first());
    OK
}

/// How a detailed run ended, as far as this program can tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ended {
    /// It ended with 0 and the file is there.
    Written,
    /// Somebody said no to Windows' prompt; nothing ran.
    Declined,
    /// It ended with 0 and wrote nothing: a service binary from before
    /// `--measure`, which does not know where to write.
    NoFile,
    /// It wrote no report, because its file would not have lain where it was
    /// asked for: a junction or link in place of a folder of the path
    /// (`hwcockpit_ipc::report_exit::MISPLACED`).
    Misplaced,
    /// It ended with another code.
    Failed(u32),
    /// It did not end within its length and the margin.
    StillRunning,
    /// Windows did not start it.
    NotStarted,
}

impl Ended {
    /// What came back, and whether the file is there.
    pub(crate) fn of(ran: &Result<Elevated, PlatformError>, written: bool) -> Self {
        match ran {
            Ok(Elevated::Finished(0)) if written => Self::Written,
            Ok(Elevated::Finished(0)) => Self::NoFile,
            Ok(Elevated::Finished(code))
                if i64::from(*code) == i64::from(hwcockpit_ipc::report_exit::MISPLACED) =>
            {
                Self::Misplaced
            }
            Ok(Elevated::Finished(code)) => Self::Failed(*code),
            Ok(Elevated::Declined) => Self::Declined,
            Ok(Elevated::StillRunning) => Self::StillRunning,
            Err(_) => Self::NotStarted,
        }
    }

    /// What is said of it, a line at a time - with how long it was waited
    /// for, and, where it failed, whether it left a file behind.
    pub(crate) fn words(self, asked: &Detailed, out: &Path) -> Vec<String> {
        speech().detailed_ended(self, &span(asked.patience()), out, out.is_file())
    }
}

/// What is said before the run starts: how long it takes, and what each
/// tick that is set does.
pub(crate) fn announcement(asked: &Detailed) -> Vec<String> {
    let words = speech();
    let mut lines =
        vec![words.detailed_announced(&span(Duration::from_secs(u64::from(asked.length()))))];
    if asked.load {
        lines.push(format!(
            "  {}: {}",
            words.tick_load(),
            words.tick_load_risk()
        ));
    }
    if asked.firmware {
        lines.push(format!(
            "  {}: {}",
            words.tick_firmware(),
            words.tick_firmware_risk()
        ));
    }
    if asked.registers {
        lines.push(format!(
            "  {}: {}",
            words.tick_registers(),
            words.tick_registers_risk()
        ));
    }
    if !(asked.load || asked.firmware || asked.registers) {
        lines.push(format!("  {}", words.no_ticks()));
    }
    lines.push(words.waited_at_most(&span(asked.patience())));
    lines
}

/// A span as a person says it: "60 s", "2 min", "2 min 30 s" - in every
/// language.
fn span(span: Duration) -> String {
    let seconds = span.as_secs();
    match (seconds / 60, seconds % 60) {
        (0, seconds) => format!("{seconds} s"),
        (minutes, 0) => format!("{minutes} min"),
        (minutes, seconds) => format!("{minutes} min {seconds} s"),
    }
}

/// The service's binary beside `own`, this program.
///
/// Paired by name: the installed command line, `hwcockpit-cli.exe`, sits
/// beside the installed service; the one Cargo builds, `hwcockpit.exe`, beside
/// the `hwcockpitd.exe` of the same build, where the service's installed name
/// may also stand as an older copy left by an earlier build. The other one
/// is tried after.
pub(crate) fn service_program(own: &Path, exists: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    // Beside this program, and only where it is known where that is: from a
    // path that is not absolute - an empty one, where Windows could not say
    // - the name would be looked up in the working folder, and the program
    // found there started elevated (CWE-427).
    if !own.is_absolute() {
        return None;
    }
    let built = own
        .file_stem()
        .is_some_and(|stem| stem.eq_ignore_ascii_case("hwcockpit"));
    let names = if built {
        [BUILT_SERVICE, INSTALLED_SERVICE]
    } else {
        [INSTALLED_SERVICE, BUILT_SERVICE]
    };
    names
        .into_iter()
        .map(|name| own.with_file_name(name))
        .find(|candidate| exists(candidate))
}

/// Said where the service's binary is not beside this program.
fn missing(folder: &Path) -> String {
    speech().service_program_missing(folder, INSTALLED_SERVICE, BUILT_SERVICE)
}

/// The quick report's file name, after its token.
pub(crate) fn quick_name(token: &str) -> String {
    format!("hwcockpit-report-{}.txt", plain(token))
}

/// The detailed report's file name, after its token.
pub(crate) fn detailed_name(token: &str) -> String {
    format!("hwcockpit-report-detailed-{}.txt", plain(token))
}

/// The name the detailed run writes under before its token is known.
fn working_name(process: u32) -> String {
    format!("hwcockpit-report-detailed-{process}.txt")
}

/// A token as a file name may carry it: letters, digits and hyphens, the
/// rest a hyphen; "unnamed" where nothing is left.
fn plain(token: &str) -> String {
    let plain: String = token
        .chars()
        .map(|letter| {
            if letter.is_ascii_alphanumeric() || letter == '-' {
                letter
            } else {
                '-'
            }
        })
        .collect();
    let plain = plain.trim_matches('-');
    if plain.is_empty() {
        "unnamed".to_owned()
    } else {
        plain.to_owned()
    }
}

/// The token in a report's header, `Report:       <token>`; none where
/// the report had no salt and says so.
pub(crate) fn token_of(text: &str) -> Option<&str> {
    text.lines()
        .take(40)
        .find_map(|line| line.strip_prefix("Report:"))
        .map(str::trim)
        .filter(|token| !token.is_empty() && !token.starts_with('-'))
}

/// The working file under the report's own name, where its header names
/// one; as it is where it does not, or where the rename fails.
fn renamed(working: &Path) -> PathBuf {
    let Ok(text) = std::fs::read_to_string(working) else {
        return working.to_path_buf();
    };
    let Some(token) = token_of(&text) else {
        return working.to_path_buf();
    };
    let named = working.with_file_name(detailed_name(token));
    if std::fs::rename(working, &named).is_ok() {
        named
    } else {
        working.to_path_buf()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(arguments: &[&str]) -> Result<Asked, String> {
        let arguments: Vec<String> = arguments.iter().map(|&word| word.to_owned()).collect();
        parse(&arguments)
    }

    #[test]
    fn without_a_flag_it_is_the_quick_report() {
        assert_eq!(parsed(&[]), Ok(Asked::Quick(None)));
        assert_eq!(
            parsed(&["mein-report.txt"]),
            Ok(Asked::Quick(Some(PathBuf::from("mein-report.txt"))))
        );
        assert!(parsed(&["a.txt", "b.txt"]).is_err());
    }

    #[test]
    fn the_detailed_run_takes_its_ticks_in_any_order_and_case() {
        let asked = parsed(&[
            "lauf.txt",
            "--registers",
            "--seconds",
            "300",
            "--LOAD",
            "--firmware",
            "--Detailed",
        ]);
        let wanted = Asked::Detailed(Detailed {
            load: true,
            firmware: true,
            registers: true,
            seconds: Some(300),
            file: Some(PathBuf::from("lauf.txt")),
        });
        assert_eq!(asked, Ok(wanted));
        assert_eq!(
            parsed(&["--detailed"]),
            Ok(Asked::Detailed(Detailed::default()))
        );
    }

    /// A new command, and English from its first day (asked for on
    /// 2026-10-21): no German spelling of it or of its flags.
    #[test]
    fn german_spellings_are_not_read() {
        for german in [
            "--ausführlich",
            "--ausfuehrlich",
            "--last",
            "--register",
            "--sekunden",
        ] {
            let refused = parsed(&["--detailed", german, "30"]).expect_err(german);
            assert!(refused.contains("--detailed, --load"), "{refused}");
        }
    }

    /// A tick without `--detailed` would otherwise be a quick report that
    /// quietly did not do what was asked.
    #[test]
    fn a_tick_without_the_detailed_run_is_refused() {
        let refused = parsed(&["--load"]).expect_err("refused");
        assert!(refused.contains("--detailed --load"), "{refused}");
        assert!(parsed(&["--seconds", "30"]).is_err());
    }

    #[test]
    fn the_seconds_are_whole_and_bounded() {
        for wrong in ["0", "-5", "zehn", "3601", "1.5"] {
            let refused = parsed(&["--detailed", "--seconds", wrong]).expect_err(wrong);
            assert!(refused.contains("1 bis 3600"), "{refused}");
        }
        assert!(parsed(&["--detailed", "--seconds"]).is_err());
        assert!(parsed(&["--detailed", "--quick"]).is_err());
    }

    #[test]
    fn a_run_is_a_minute_two_with_load_or_what_was_said() {
        let plain = Detailed::default();
        assert_eq!(plain.length(), 60);
        assert_eq!(plain.patience(), Duration::from_secs(120));
        let loaded = Detailed {
            load: true,
            ..Detailed::default()
        };
        assert_eq!(loaded.length(), 120);
        assert_eq!(loaded.patience(), Duration::from_secs(180));
        let said = Detailed {
            load: true,
            seconds: Some(20),
            ..Detailed::default()
        };
        assert_eq!(said.length(), 20);
        assert_eq!(said.patience(), Duration::from_secs(80));
    }

    #[test]
    fn the_service_binary_is_given_the_ticks_and_the_file() {
        let out = Path::new(r"C:\Berichte\lauf.txt");
        assert_eq!(
            Detailed::default().arguments(out),
            ["--diagnose", "--measure", "--out", r"C:\Berichte\lauf.txt"]
        );
        let all = Detailed {
            load: true,
            firmware: true,
            registers: true,
            seconds: Some(90),
            file: None,
        };
        assert_eq!(
            all.arguments(out),
            [
                "--diagnose",
                "--measure",
                "--seconds",
                "90",
                "--load",
                "--firmware",
                "--registers",
                "--out",
                r"C:\Berichte\lauf.txt"
            ]
        );
    }

    /// Before Windows asks: how long, and what each tick that is set does -
    /// load makes the fans loud, the firmware tick asks the SMU.
    #[test]
    fn the_announcement_names_the_length_and_each_tick_set() {
        let loaded = announcement(&Detailed {
            load: true,
            firmware: true,
            ..Detailed::default()
        })
        .join("\n");
        assert!(loaded.contains("misst 2 min lang"), "{loaded}");
        assert!(loaded.contains("Last erzeugen: ") && loaded.contains("Lüfter werden laut"));
        assert!(loaded.contains("Firmware-Befehle senden: ") && loaded.contains("SMU"));
        assert!(!loaded.contains("Erweiterte Register"), "{loaded}");
        assert!(loaded.contains("höchstens 3 min"), "{loaded}");

        let plain = announcement(&Detailed::default()).join("\n");
        assert!(plain.contains("misst 1 min lang"), "{plain}");
        assert!(plain.contains("Ohne Last"), "{plain}");
    }

    #[test]
    fn spans_read_as_a_person_says_them() {
        assert_eq!(span(Duration::from_secs(45)), "45 s");
        assert_eq!(span(Duration::from_secs(120)), "2 min");
        assert_eq!(span(Duration::from_secs(150)), "2 min 30 s");
    }

    #[test]
    fn each_ending_is_told_apart() {
        let failed = || {
            Err(PlatformError::Call {
                call: "ShellExecuteExW",
                source: std::io::Error::other("no"),
            })
        };
        assert_eq!(Ended::of(&Ok(Elevated::Finished(0)), true), Ended::Written);
        assert_eq!(Ended::of(&Ok(Elevated::Finished(0)), false), Ended::NoFile);
        assert_eq!(
            Ended::of(&Ok(Elevated::Finished(1)), true),
            Ended::Failed(1)
        );
        assert_eq!(Ended::of(&Ok(Elevated::Declined), false), Ended::Declined);
        assert_eq!(
            Ended::of(&Ok(Elevated::StillRunning), false),
            Ended::StillRunning
        );
        assert_eq!(Ended::of(&failed(), false), Ended::NotStarted);
        // A file that would have lain elsewhere is its own ending.
        assert_eq!(
            Ended::of(&Ok(Elevated::Finished(12)), false),
            Ended::Misplaced
        );
        assert_eq!(hwcockpit_ipc::report_exit::MISPLACED, 12);
    }

    #[test]
    fn each_ending_is_worded() {
        let asked = Detailed::default();
        let out = Path::new(r"C:\nirgends\lauf.txt");
        let words = |ended: Ended| ended.words(&asked, out).join("\n");
        assert!(words(Ended::Declined).contains("abgelehnt"));
        assert!(words(Ended::NoFile).contains("selben Version"));
        let failed = words(Ended::Failed(1));
        assert!(
            failed.contains("Code 1") && failed.contains("nicht geschrieben"),
            "{failed}"
        );
        let running = words(Ended::StillRunning);
        assert!(running.contains("nach 2 min") && running.contains(r"C:\nirgends\lauf.txt"));
        assert!(words(Ended::NotStarted).contains("nicht gestartet"));
        let misplaced = words(Ended::Misplaced);
        assert!(
            misplaced.contains("Verknüpfung") && misplaced.contains(r"C:\nirgends"),
            "{misplaced}"
        );
        assert!(!misplaced.contains("Code"), "{misplaced}");
    }

    #[test]
    fn the_service_binary_is_paired_with_this_program_s_name() {
        let both = |_: &Path| true;
        let installed = service_program(Path::new(r"C:\HardwareCockpit\hwcockpit-cli.exe"), both);
        assert_eq!(
            installed,
            Some(PathBuf::from(r"C:\HardwareCockpit\hwcockpit-service.exe"))
        );
        let built = service_program(Path::new(r"C:\src\target\debug\hwcockpit.exe"), both);
        assert_eq!(
            built,
            Some(PathBuf::from(r"C:\src\target\debug\hwcockpitd.exe"))
        );
        let only_built = |path: &Path| path.ends_with("hwcockpitd.exe");
        assert_eq!(
            service_program(Path::new(r"C:\x\hwcockpit-cli.exe"), only_built),
            Some(PathBuf::from(r"C:\x\hwcockpitd.exe"))
        );
        assert_eq!(
            service_program(Path::new(r"C:\x\hwcockpit-cli.exe"), |_| false),
            None
        );
        // Where this program's place is not known, nothing is looked
        // for in the working folder, however a file there is called.
        assert_eq!(service_program(Path::new(""), both), None);
        assert_eq!(service_program(Path::new("hwcockpit-cli.exe"), both), None);
        assert!(missing(Path::new(r"C:\x")).contains("hwcockpit-service.exe"));
    }

    #[test]
    fn the_files_are_named_after_the_report_s_token() {
        assert_eq!(quick_name("1a2b3c4d"), "hwcockpit-report-1a2b3c4d.txt");
        assert_eq!(
            detailed_name("1a2b3c4d"),
            "hwcockpit-report-detailed-1a2b3c4d.txt"
        );
        assert_eq!(quick_name("..\\x"), "hwcockpit-report-x.txt");
        assert_eq!(quick_name(""), "hwcockpit-report-unnamed.txt");
    }

    #[test]
    fn the_token_is_read_from_the_header() {
        let header = "HardwareCockpit hardware report\n========================\n\n\
                      Tool:         hwcockpitd 0.1.0\nReport:       1a2b3c4d\nUptime: 5 s\n";
        assert_eq!(token_of(header), Some("1a2b3c4d"));
        assert_eq!(token_of("Report:       - (no salt)\n"), None);
        assert_eq!(token_of("nothing here"), None);
    }

    /// The whole road with a stand-in for Windows that writes what the
    /// service binary would: given the file, told where to put it.
    #[test]
    fn a_run_that_wrote_its_file_ends_well_and_one_that_did_not_fails() {
        let folder =
            std::env::temp_dir().join(format!("hwcockpit-report-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("folder");
        let file = folder.join("lauf.txt");
        let asked = Detailed {
            firmware: true,
            file: Some(file.clone()),
            ..Detailed::default()
        };

        let mut seen = Vec::new();
        let code = detailed_with(
            &asked,
            Path::new("hwcockpitd.exe"),
            |_, arguments, patience| {
                seen = arguments.iter().map(|&word| word.to_owned()).collect();
                assert_eq!(patience, Duration::from_secs(120));
                let out = arguments.last().expect("the file");
                std::fs::write(out, "Report:       1a2b3c4d\n").expect("written");
                Ok(Elevated::Finished(0))
            },
        );
        assert_eq!(code, OK);
        assert!(seen.contains(&"--firmware".to_owned()), "{seen:?}");
        assert_eq!(seen.last().map(PathBuf::from), Some(file.clone()));
        assert!(file.is_file());

        let gone = Detailed {
            file: Some(folder.join("nie.txt")),
            ..Detailed::default()
        };
        let declined = detailed_with(&gone, Path::new("hwcockpitd.exe"), |_, _, _| {
            Ok(Elevated::Declined)
        });
        let silent = detailed_with(&gone, Path::new("hwcockpitd.exe"), |_, _, _| {
            Ok(Elevated::Finished(0))
        });
        let _ = std::fs::remove_dir_all(&folder);
        assert_eq!(declined, FAILED);
        assert_eq!(silent, FAILED);
    }
}
