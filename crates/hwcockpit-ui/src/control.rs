// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the window asks of Windows for its service, past the service itself:
//! what runs the command line elevated - the start the connection panel and
//! the service's page offer, the start type, the level of the log and the
//! Windows application log the service's page sets - and what is answered
//! without the service: what Windows says of the installed service, which
//! build the window is, whether HardwareCockpit starts with Windows, the names and
//! SIDs of the accounts the settings page approves, the detailed report the
//! settings page starts (`detailed.rs`), and for the info page which build
//! the command line beside the window is and what the window holds in memory;
//! and the files the person picks in Windows' own dialogs over the window -
//! the configuration exported and opened, the reports, a proof run's record
//! and the diagnostic bundle saved, the bundle put together and an export
//! shown in its folder; behind a trait, so that a window against the made-up
//! service asks a made-up Windows (`mock/standing.rs`) and never the real one -
//! which opens no dialog and writes no file.
//!
//! What Windows says of the service is `service.rs`'s; this file only runs
//! it. Stopping and restarting the service are the answers of the window's
//! question about them (`dialogs/service_stop.rs`); installing the driver
//! is one more errand ([`Control::install_driver`]), and a change only the
//! right to manage may make to an output's floor another
//! ([`Control::change_floor`], ADR-0263), and a chip's new consent and the
//! first proof run of what it proves two more ([`Control::consent`],
//! [`Control::prove`], ADR-0262) - the window itself never starts anew
//! elevated.

use std::time::Duration;

use hwcockpit_config::{FloorChange, LogLevel};
use hwcockpit_ipc::exit_code;
use hwcockpit_platform::desktop::autostart::{self, APPROVED_KEY, RUN_KEY};
use hwcockpit_platform::desktop::elevate::{Elevated, run_elevated};
use serde_json::Value;

use crate::bridge::{Failure, FailureCode};
use crate::requests::{Answer, Errand};
use crate::service::{ProgramBuild, ServiceFacts, ServiceStartType};

/// The window's way to Windows for the service.
///
/// Blocking: a start waits for Windows' prompt and for the service. The
/// event loop calls it on a thread of its own (`app.rs`).
pub(crate) trait Control: Send + Sync {
    /// Starts the service; `Ok` once it runs by Windows' account. The window
    /// does not wait for this to connect: the bridge tries the pipe every two
    /// seconds by itself.
    ///
    /// # Errors
    ///
    /// The codes the connection panel words: `cli_missing`, `declined`,
    /// `elevated_failed`, `timeout`, `service_held` where another run of the
    /// service holds the hardware (ADR-0248), and `unreachable` or
    /// `internal_error` where those come.
    fn start(&self) -> Result<(), FailureCode>;

    /// Stops the service; `Ok` once it has stopped, or was not running. The
    /// window learns of it the way it learns of any loss, from the pipe.
    ///
    /// # Errors
    ///
    /// The codes the question words: `cli_missing`, `declined`,
    /// `elevated_failed`, `timeout`, and `unreachable` or `internal_error`
    /// where those come.
    fn stop(&self) -> Result<(), FailureCode>;

    /// Stops the service and starts it again in one elevated run, and so
    /// one prompt (`service_restart`, ADR-0129).
    ///
    /// # Errors
    ///
    /// The codes of [`Control::stop`], and `service_held` where the start
    /// found another run of the service holding the hardware (ADR-0248).
    fn restart(&self) -> Result<(), FailureCode>;

    /// Installs the PawnIO package the installation carries and restarts
    /// the service, in one elevated run and so one prompt
    /// (`driver_install`, ADR-0013, F-046); `Ok` once the driver is
    /// installed and the service runs again.
    ///
    /// # Errors
    ///
    /// `reboot_needed`, which is none - installed, and not used before
    /// Windows is restarted -, `setup_altered` where the setup beside the
    /// command line is not the one HardwareCockpit came with, and the codes
    /// of [`Control::start`], `service_held` among them for the restart
    /// after the setup (`driver_install_refusal`).
    fn install_driver(&self) -> Result<(), FailureCode>;

    /// Changes one field of one output that holds its floor, through the
    /// command line run elevated - `floor <control> <change>`, one prompt
    /// (ADR-0263): what only the right to manage may change, from a window
    /// that does not have it - the role "Pumpe" off, no pump said, standing
    /// still allowed, the minimum or the stop threshold lowered (ADR-0225,
    /// ADR-0251). `Ok` once it is stored; the window learns of the new
    /// revision as of any other client's, from `config.changed`.
    ///
    /// # Errors
    ///
    /// `declined` for a declined prompt; the command line's own ends -
    /// `unauthorized`, `conflict` where somebody stored in between,
    /// `not_found` for an output the service does not have,
    /// `validation_failed` for a value its check refuses, `invalid_params`
    /// for words it did not understand -; and the codes every elevated run
    /// has: `cli_missing`, `timeout`, `unreachable`, `elevated_failed`.
    fn change_floor(&self, control: &str, change: FloorChange) -> Result<(), FailureCode>;

    /// Agrees to a chip's first takeover through the command line run
    /// elevated - `consent <chip>`, one prompt (ADR-0262): a
    /// new consent takes the right to manage, from a window that does not
    /// have it. With `control`, to the takeover of that one output of the
    /// chip, which nothing can check beforehand - `consent <chip> <output>`
    /// (ADR-0252). `Ok` once the service has taken it; the window
    /// learns of what it changed from `system.info` and the status, as of
    /// any other client's.
    ///
    /// # Errors
    ///
    /// `declined` for a declined prompt; `unauthorized` where even the
    /// elevated run was refused for the right, `invalid_params` for words it
    /// did not understand; and the codes every elevated run has:
    /// `cli_missing`, `timeout`, `unreachable`, `elevated_failed`.
    fn consent(&self, chip: &str, control: Option<&str>) -> Result<(), FailureCode>;

    /// Starts a proof run through the command line run elevated -
    /// `prove <control> [--tachometer <sensor>]`, one prompt (ADR-0262):
    /// the first run of what it proves on this machine's
    /// model takes the right to manage, from a window that does not have
    /// it. Waits for the command line, which follows the run to its end:
    /// `Ok` where it passed. The window follows the run meanwhile by the
    /// service's `proof.progress`.
    ///
    /// # Errors
    ///
    /// The codes of [`Control::consent`]; `elevated_failed` as well for a
    /// run that started and did not pass; and `timeout` for a command line
    /// still running at the end of `PROOF_WITHIN`, which is no failure of
    /// the run - it goes on, its words with it.
    fn prove(&self, control: &str, tachometer: Option<&str>) -> Result<(), FailureCode>;

    /// What Windows says about the installed service (`service_facts`):
    /// `None` where no service of that name is installed.
    ///
    /// # Errors
    ///
    /// `service_unknown` where the question itself failed - which is not
    /// "not installed" and must not be shown as that.
    fn facts(&self) -> Result<Option<ServiceFacts>, FailureCode>;

    /// Sets how the service starts, through the elevated command line
    /// (`service_start_type_set`).
    ///
    /// # Errors
    ///
    /// `invalid_params` for the start type only Windows sets, and the codes
    /// of the elevated command line.
    fn set_start_type(&self, start_type: ServiceStartType) -> Result<(), FailureCode>;

    /// Sets the level of the service's log, elevated (`log_level_set`).
    ///
    /// # Errors
    ///
    /// The codes of the elevated command line.
    fn set_log_level(&self, level: LogLevel) -> Result<(), FailureCode>;

    /// Switches the Windows application log, elevated (`event_log_set`).
    ///
    /// # Errors
    ///
    /// The codes of the elevated command line.
    fn set_event_log(&self, on: bool) -> Result<(), FailureCode>;

    /// Which build this window is (ADR-0128).
    fn window_build(&self) -> ProgramBuild;

    /// Whether HardwareCockpit starts at logon, as Windows will do it ([`Autostart`]):
    /// an entry that cannot be read is off.
    fn autostart(&self) -> Autostart;

    /// Writes that entry, or takes it away; written, it is also marked on
    /// again where Windows' list of startup apps switched it off.
    ///
    /// # Errors
    ///
    /// `write_failed` where the registry refuses.
    fn set_autostart(&self, on: bool) -> Result<(), FailureCode>;

    /// The SID of an account or a group Windows knows by this name; nothing
    /// where it knows none (`account_sid`).
    fn account_sid(&self, name: &str) -> Option<String>;

    /// The names of these SIDs, in their order; nothing for a SID Windows
    /// knows no name for (`account_names`).
    fn account_names(&self, sids: &[String]) -> Vec<Option<String>>;

    /// The detailed report with its three ticks (`diagnostics_detailed`,
    /// ADR-0187): the report as `detailed::Detailed` writes it, or why
    /// there is none.
    ///
    /// # Errors
    ///
    /// `missing`, `declined`, `failed` (with `data.exit_code` and
    /// `data.no_file` where they are known), `timeout` and `busy`, as
    /// `detailed.rs` says them.
    fn detailed(&self, load: bool, firmware: bool, registers: bool) -> Answer;

    /// Which build the command line beside the window is
    /// (`command_line_build`, ADR-0128): nothing where it is not there or
    /// does not answer in the form read, which an older one does not.
    fn cli_build(&self) -> Option<ProgramBuild>;

    /// What this window's process holds in memory now (`memory_held`,
    /// ADR-0137): a figure, or the code of the reason there is none.
    fn memory_held(&self) -> crate::memory::Held;

    /// A configuration file the person picks in Windows' open dialog, read
    /// and checked before anything is sent (`config_open`, ADR-0023): the
    /// file's name, the document as it was read and the configuration it
    /// reads as (`transfer::Opened`), or null where the dialog was closed
    /// without a choice.
    ///
    /// # Errors
    ///
    /// The codes the import's dialog words for a file it cannot import
    /// (`unreadable_why`): `read_failed`, `file_too_large`, `not_json`,
    /// `unsupported_version`, `validation_failed`.
    fn open_config(&self) -> Answer;

    /// The stored configuration written to a file the person picks in
    /// Windows' save dialog (`config_export`): where it went, or null.
    ///
    /// # Errors
    ///
    /// The codes of `export_problem`: `write_failed`, and the service's.
    fn export_config(&self) -> Answer;

    /// Shows a file exported in this run in its folder, by the path the
    /// export was answered with (`folder_reveal`): null once
    /// Explorer was asked.
    ///
    /// # Errors
    ///
    /// The codes of `reveal_problem`: `not_exported` for any path this
    /// window did not export to, `reveal_failed` where Explorer did not
    /// open there.
    fn reveal(&self, path: &str) -> Answer;

    /// A text the window showed written to a file the person picks in
    /// Windows' save dialog: where it went, or null. `what` says which
    /// text - a report under the name it calls itself by
    /// (`Errand::SaveReport`), a proof run's record (`Errand::SaveRecord`) or
    /// the bundle (`Errand::SaveBundle`).
    ///
    /// # Errors
    ///
    /// `write_failed` where the file could not be written.
    fn save_text(&self, what: Saving, text: &str, name: &str) -> Answer;

    /// The diagnostic bundle put together: its text and the name it is
    /// offered under (`bundle_build`, ADR-0017). Whatever the service does
    /// not answer is said inside the text.
    ///
    /// # Errors
    ///
    /// `internal_error` where the text could not be put together at all.
    fn bundle(&self) -> Answer;

    /// The window the file dialogs stand over while it is open: its handle,
    /// or nothing while the program sits in the tray. Nothing to do where no
    /// dialog is shown.
    fn own(&self, _window: Option<isize>) {}

    /// Carries out an errand of a page and says what came of it in the shape
    /// the service's answers have (`requests.rs`).
    fn run(&self, errand: Errand) -> Answer {
        let done =
            |result: Result<(), FailureCode>| result.map(|()| Value::Null).map_err(Failure::of);
        match errand {
            Errand::Facts => self.facts().map_err(Failure::of).and_then(|facts| {
                serde_json::to_value(facts)
                    .map_err(|error| Failure::logged(FailureCode::InternalError, &error))
            }),
            Errand::StartType(start_type) => done(self.set_start_type(start_type)),
            Errand::LogLevel(level) => done(self.set_log_level(level)),
            Errand::EventLog(on) => done(self.set_event_log(on)),
            Errand::WindowBuild => serde_json::to_value(self.window_build())
                .map_err(|error| Failure::logged(FailureCode::InternalError, &error)),
            Errand::Autostart => serde_json::to_value(self.autostart())
                .map_err(|error| Failure::logged(FailureCode::InternalError, &error)),
            Errand::SetAutostart(on) => done(self.set_autostart(on)),
            Errand::AccountSid(name) => {
                Ok(self.account_sid(&name).map_or(Value::Null, Value::String))
            }
            Errand::AccountNames(sids) => serde_json::to_value(self.account_names(&sids))
                .map_err(|error| Failure::logged(FailureCode::InternalError, &error)),
            Errand::Detailed {
                load,
                firmware,
                registers,
            } => self.detailed(load, firmware, registers),
            Errand::CliBuild => serde_json::to_value(self.cli_build())
                .map_err(|error| Failure::logged(FailureCode::InternalError, &error)),
            Errand::MemoryHeld => serde_json::to_value(self.memory_held())
                .map_err(|error| Failure::logged(FailureCode::InternalError, &error)),
            Errand::Stop => done(self.stop()),
            Errand::Restart => done(self.restart()),
            Errand::InstallDriver => done(self.install_driver()),
            Errand::Floor { control, change } => done(self.change_floor(&control, change)),
            Errand::Consent { chip, control } => done(self.consent(&chip, control.as_deref())),
            Errand::Prove {
                control,
                tachometer,
            } => done(self.prove(&control, tachometer.as_deref())),
            Errand::OpenConfig => self.open_config(),
            Errand::ExportConfig => self.export_config(),
            Errand::Reveal(path) => self.reveal(&path),
            Errand::SaveReport { text, report } => self.save_text(Saving::Report, &text, &report),
            Errand::SaveRecord { text, name } => self.save_text(Saving::Record, &text, &name),
            Errand::SaveBundle { text, name } => self.save_text(Saving::Bundle, &text, &name),
            Errand::Bundle => self.bundle(),
        }
    }
}

/// Whether HardwareCockpit starts when the person logs on, as Windows will do it:
/// what the settings page's box and the tray's tick show
/// ([`Control::autostart`]), the answer of `Errand::Autostart` by its word.
///
/// Two places decide it (`hwcockpit_platform::desktop::autostart`): the entry
/// in `Run`, and beside it the switch Windows' list of startup apps keeps -
/// the Task Manager's and the settings' page of them. An entry Windows
/// switched off there starts nothing, and an entry that starts another
/// installation's program does not start this one: both are shown as off,
/// and the first also says why under the box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Autostart {
    /// The entry starts this program, and Windows lets it.
    On,
    /// No entry, one that cannot be read, or one that starts a program
    /// somewhere else.
    Off,
    /// The entry starts this program, and Windows' list of startup apps has
    /// it switched off.
    SwitchedOffInWindows,
}

impl Autostart {
    /// Whether HardwareCockpit starts at logon: the box ticked.
    pub(crate) fn is_on(self) -> bool {
        self == Self::On
    }
}

/// [`Autostart`] from what the registry holds: the command of the entry in
/// `Run` (`command`, nothing where there is none), what Windows' list of
/// startup apps says of it (`approved`, nothing where it says nothing) and
/// the program asking (`program`, nothing where it cannot say where it lies -
/// then an entry is taken as this program's, there being no sign it is
/// another's).
fn autostart_of(
    command: Option<&str>,
    approved: Option<bool>,
    program: Option<&std::path::Path>,
) -> Autostart {
    let Some(command) = command else {
        return Autostart::Off;
    };
    if program.is_some_and(|program| !autostart::starts(command, program)) {
        return Autostart::Off;
    }
    if approved == Some(false) {
        Autostart::SwitchedOffInWindows
    } else {
        Autostart::On
    }
}

/// Which text goes to a file: the three kinds the window shows and writes,
/// each with its dialog's title and the name it offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Saving {
    Report,
    Record,
    Bundle,
}

impl Saving {
    /// The name the file is offered under, from the name the text came
    /// with: a report's token and the day (`report_name`), a record's or
    /// the bundle's name held to letters, digits and dashes
    /// (`record_name`).
    pub(crate) fn file_name(self, name: &str, date: Option<(u16, u16, u16)>) -> String {
        match self {
            Self::Report => crate::files::report_name(name, date),
            Self::Record | Self::Bundle => crate::files::record_name(name),
        }
    }

    /// The save dialog's title, in the words of `words::Host`.
    fn title(self, words: &crate::words::Host) -> &'static str {
        match self {
            Self::Report => words.report_title,
            Self::Record => words.record_title,
            Self::Bundle => words.bundle_title,
        }
    }

    /// What the log calls it.
    fn what(self) -> &'static str {
        match self {
            Self::Report => "report",
            Self::Record => "record",
            Self::Bundle => "bundle",
        }
    }
}

/// How long the elevated command line may take once it runs: a margin for a
/// machine that is very busy, not an estimate.
const ELEVATED_WITHIN: Duration = Duration::from_secs(30);

/// How long a restart may take: a stop and a start, each of which the
/// command line waits thirty seconds for, and a margin.
const RESTART_WITHIN: Duration = Duration::from_secs(70);

/// How long the command line may take to follow a proof run it was run
/// elevated for (ADR-0262): the run's own parts at their
/// longest - ten seconds watched, eight to settle, five measured, thirty for
/// the speed to return and three held (`Settings::default` in
/// `crates/hwcockpit-engine/src/proof.rs`), fifty-six in all -, the answers
/// around them, and a margin. A command line still running then is not a
/// failure: the run goes on, and the window follows it by the service's
/// words.
const PROOF_WITHIN: Duration = Duration::from_secs(120);

/// How long installing the driver may take: its setup, then a restart of
/// the service ([`RESTART_WITHIN`]), and a margin.
const DRIVER_WITHIN: Duration = Duration::from_secs(130);

/// What the command line is asked to install the driver with: nothing from
/// the window but the wish.
const DRIVER_INSTALL: [&str; 2] = ["driver", "install"];

/// The real one: `hwcockpit-cli.exe` beside this program, run elevated, with
/// Windows asking the person first (ADR-0006). Nothing comes from the window
/// but the wish; the program and its words are fixed here.
///
/// The files the person picks go through Windows' own dialogs over the
/// window (`hwcockpit_platform::desktop::file_dialog`), and only the file picked there
/// is read or written (ADR-0023); what the export and the bundle ask of the
/// service goes through the bridge's desk.
pub(crate) struct Host {
    /// Where the export and the bundle put their questions to the service.
    desk: crate::bridge::Desk,
    /// The files exported in this run, the only ones shown in their folder
    /// (`files::Exports`).
    exports: crate::files::Exports,
    /// The window the dialogs stand over, by its handle; nought while there
    /// is none.
    owner: std::sync::atomic::AtomicIsize,
}

impl Host {
    /// The host asking the service through `desk`.
    pub(crate) fn new(desk: crate::bridge::Desk) -> Self {
        Self {
            desk,
            exports: crate::files::Exports::default(),
            owner: std::sync::atomic::AtomicIsize::new(0),
        }
    }

    /// The window the dialogs stand over, where one is open.
    fn owner(&self) -> Option<isize> {
        Some(self.owner.load(std::sync::atomic::Ordering::Relaxed)).filter(|handle| *handle != 0)
    }

    /// Asks in Windows' save dialog where `text` goes, offered as `name`,
    /// and writes it there: where it went, or null where the dialog was
    /// closed without a choice. A dialog Windows could not show counts as
    /// one closed without a choice; the log says why.
    fn saved(
        &self,
        title: &str,
        name: &str,
        filter: &str,
        extensions: &[&str],
        text: &str,
        what: &'static str,
    ) -> Result<Option<(String, std::path::PathBuf)>, Failure> {
        let ask = hwcockpit_platform::desktop::file_dialog::Ask {
            title,
            filter,
            extensions,
            file_name: Some(name),
        };
        let path = match hwcockpit_platform::desktop::file_dialog::save(self.owner(), &ask) {
            Ok(Some(path)) => path,
            Ok(None) => return Ok(None),
            Err(problem) => {
                tracing::warn!(problem = %problem, what, "the save dialog could not be shown");
                return Ok(None);
            }
        };
        let shown = path.display().to_string();
        std::fs::write(&path, text).map_err(|error| {
            tracing::warn!(file = %shown, problem = %error, what, "a file could not be written");
            Failure::of(FailureCode::WriteFailed)
        })?;
        Ok(Some((shown, path)))
    }
}

impl Control for Host {
    fn start(&self) -> Result<(), FailureCode> {
        elevated(&["service", "start"], ELEVATED_WITHIN).map_err(|failure| failure.code)
    }

    /// `hwcockpit service stop` elevated, with Windows asking first
    /// (ADR-0006, ADR-0027). The question is the window's; nothing here asks
    /// twice.
    fn stop(&self) -> Result<(), FailureCode> {
        elevated(&["service", "stop"], ELEVATED_WITHIN).map_err(|failure| failure.code)
    }

    /// `hwcockpit service restart` elevated: a stop and a start said as each
    /// would be alone; a stop that did not work ends it there.
    fn restart(&self) -> Result<(), FailureCode> {
        elevated(&["service", "restart"], RESTART_WITHIN).map_err(|failure| failure.code)
    }

    /// `hwcockpit driver install` elevated: the package beside the command
    /// line, nothing downloaded; one prompt for the setup and the restart.
    fn install_driver(&self) -> Result<(), FailureCode> {
        elevated(&DRIVER_INSTALL, DRIVER_WITHIN).map_err(|failure| failure.code)
    }

    /// `hwcockpit floor <control> <change>` elevated: the output as the
    /// layout names it, and the change in the words the command line reads
    /// (`FloorChange::words`) - its closed set, nothing else.
    fn change_floor(&self, control: &str, change: FloorChange) -> Result<(), FailureCode> {
        let arguments = floor_arguments(control, change);
        let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
        let program = cli().map_err(|failure| failure.code)?;
        floor_answer_of(run_elevated(&program, &arguments, ELEVATED_WITHIN))
            .map_err(|failure| failure.code)
    }

    /// `hwcockpit consent <chip> [<output>]` elevated: the chip as the
    /// description names it, and the output as the layout names it where
    /// the consent is to one (ADR-0262, ADR-0252) - nothing else.
    fn consent(&self, chip: &str, control: Option<&str>) -> Result<(), FailureCode> {
        let arguments = consent_arguments(chip, control);
        let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
        let program = cli().map_err(|failure| failure.code)?;
        right_answer_of(run_elevated(&program, &arguments, ELEVATED_WITHIN))
            .map_err(|failure| failure.code)
    }

    /// `hwcockpit prove <control> [--tachometer <sensor>]` elevated, with
    /// the patience of a whole run (`PROOF_WITHIN`, ADR-0262).
    fn prove(&self, control: &str, tachometer: Option<&str>) -> Result<(), FailureCode> {
        let arguments = prove_arguments(control, tachometer);
        let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
        let program = cli().map_err(|failure| failure.code)?;
        right_answer_of(run_elevated(&program, &arguments, PROOF_WITHIN))
            .map_err(|failure| failure.code)
    }

    fn facts(&self) -> Result<Option<ServiceFacts>, FailureCode> {
        crate::service::facts().map_err(|problem| {
            tracing::warn!(problem = %problem, "the service control manager did not answer");
            FailureCode::ServiceUnknown
        })
    }

    fn set_start_type(&self, start_type: ServiceStartType) -> Result<(), FailureCode> {
        let Some(word) = start_type.word() else {
            return Err(FailureCode::InvalidParams);
        };
        elevated(&["service", "start-type", word], ELEVATED_WITHIN).map_err(|failure| failure.code)
    }

    fn set_log_level(&self, level: LogLevel) -> Result<(), FailureCode> {
        elevated(&["log-level", level.directive()], ELEVATED_WITHIN).map_err(|failure| failure.code)
    }

    fn set_event_log(&self, on: bool) -> Result<(), FailureCode> {
        elevated(
            &["event-log", if on { "on" } else { "off" }],
            ELEVATED_WITHIN,
        )
        .map_err(|failure| failure.code)
    }

    fn window_build(&self) -> ProgramBuild {
        own_build()
    }

    /// The entry in `Run`, and Windows' switch beside it
    /// (`autostart::APPROVED_KEY`); either that cannot be read is said in
    /// the log, the entry then off and the switch as saying nothing.
    fn autostart(&self) -> Autostart {
        let command = match autostart::read(RUN_KEY, AUTOSTART_NAME) {
            Ok(autostart::Autostart::On { command }) => Some(command),
            Ok(autostart::Autostart::Off) => None,
            Err(problem) => {
                tracing::warn!(problem = %problem, "the autostart entry could not be read");
                None
            }
        };
        let approved = autostart::approved(APPROVED_KEY, AUTOSTART_NAME).unwrap_or_else(|problem| {
            tracing::warn!(problem = %problem, "Windows' switch for the autostart entry could not be read");
            None
        });
        let program = std::env::current_exe().ok();
        autostart_of(command.as_deref(), approved, program.as_deref())
    }

    /// Registers the program with `--minimized` (`set_autostart` in
    /// `tray.rs`): somebody who logs on wants their machine, not a window
    /// they did not open. Written over an entry that starts a program
    /// elsewhere, and marked on again where Windows' list of startup apps
    /// switched it off - as Windows itself marks it when it is switched on
    /// there: ticking the box is the same wish, and without it the entry
    /// would start nothing. Taken away, Windows' switch is left as it stands.
    fn set_autostart(&self, on: bool) -> Result<(), FailureCode> {
        let written = if on {
            std::env::current_exe()
                .map_err(|error| error.to_string())
                .and_then(|executable| {
                    let command = autostart::command_for(&executable, &[MINIMIZED]);
                    autostart::enable(RUN_KEY, AUTOSTART_NAME, &command)
                        .map_err(|error| error.to_string())
                })
                .and_then(|()| match autostart::approved(APPROVED_KEY, AUTOSTART_NAME) {
                    Ok(Some(false)) => autostart::approve(APPROVED_KEY, AUTOSTART_NAME)
                        .map_err(|error| error.to_string()),
                    Ok(_) => Ok(()),
                    // Read back afterwards and shown as it stands.
                    Err(problem) => {
                        tracing::warn!(problem = %problem, "Windows' switch for the autostart entry could not be read");
                        Ok(())
                    }
                })
        } else {
            autostart::disable(RUN_KEY, AUTOSTART_NAME).map_err(|error| error.to_string())
        };
        written.map_err(|problem| {
            tracing::error!(problem = %problem, "could not change the autostart entry from the window");
            FailureCode::WriteFailed
        })
    }

    fn account_sid(&self, name: &str) -> Option<String> {
        hwcockpit_platform::account::sid_of(name)
    }

    fn account_names(&self, sids: &[String]) -> Vec<Option<String>> {
        sids.iter()
            .map(|sid| hwcockpit_platform::account::name_of(sid))
            .collect()
    }

    /// The service's binary beside this program, run elevated with the ticks
    /// and waited for: one run at a time, refused with `busy` while one is
    /// waited for; the text cleaned of this session's names.
    fn detailed(&self, load: bool, firmware: bool, registers: bool) -> Answer {
        let Some(_claim) = crate::detailed::Claim::this_program() else {
            return Err(Failure::of(FailureCode::Busy));
        };
        let program = std::env::current_exe()
            .map(|host| host.with_file_name(crate::detailed::SERVICE_PROGRAM))
            .map_err(|error| Failure::logged(FailureCode::InternalError, &error))?;
        let out = crate::detailed::out_file(&std::env::temp_dir().join("HardwareCockpit"));
        let ticks = crate::detailed::Ticks {
            load,
            firmware,
            registers,
        };
        let names = crate::bundle::Names::of_this_session();
        let detailed = crate::detailed::run(ticks, &program, &out, &names, run_elevated)?;
        serde_json::to_value(detailed)
            .map_err(|error| Failure::logged(FailureCode::InternalError, &error))
    }

    /// `hwcockpit-cli version --plain` beside this program, started
    /// unelevated and read.
    fn cli_build(&self) -> Option<ProgramBuild> {
        let program = std::env::current_exe()
            .ok()?
            .with_file_name("hwcockpit-cli.exe");
        crate::service::command_line_build(&program)
    }

    /// This process, asking Windows about itself (`memory.rs`).
    fn memory_held(&self) -> crate::memory::Held {
        crate::memory::own()
    }

    /// Windows' open dialog over the window, and the file picked read and
    /// checked (`files::read`): nothing is stored yet - the window shows what
    /// the file holds and asks first.
    fn open_config(&self) -> Answer {
        let words = crate::words::current().host();
        let ask = hwcockpit_platform::desktop::file_dialog::Ask {
            title: words.import_title,
            filter: words.config_filter,
            extensions: crate::files::FILTER_EXTENSIONS,
            file_name: None,
        };
        let path = match hwcockpit_platform::desktop::file_dialog::open(self.owner(), &ask) {
            Ok(Some(path)) => path,
            Ok(None) => return Ok(Value::Null),
            Err(problem) => {
                tracing::warn!(problem = %problem, "the open dialog could not be shown");
                return Ok(Value::Null);
            }
        };
        let file = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (document, config) = crate::files::read(&path)?;
        serde_json::to_value(crate::files::Opened {
            file,
            document,
            config,
        })
        .map_err(|error| Failure::logged(FailureCode::InternalError, &error))
    }

    /// What is stored, asked of the service, written to a file picked in
    /// Windows' save dialog, and the place remembered once it is written -
    /// which makes it one the window may show in its folder.
    fn export_config(&self) -> Answer {
        let stored = self
            .desk
            .call::<hwcockpit_ipc::methods::ConfigGet>(&hwcockpit_ipc::methods::Nothing {})?;
        // Without what the service left out for a window that may only
        // read (ADR-0225).
        let text = hwcockpit_config::to_json(&stored.exportable())
            .map_err(|error| Failure::logged(FailureCode::InternalError, &error))?;
        let words = crate::words::current().host();
        let name = crate::files::export_name(words.export_stem, hwcockpit_platform::local_date());
        let Some((shown, path)) = self.saved(
            words.export_title,
            &name,
            words.config_filter,
            crate::files::FILTER_EXTENSIONS,
            &text,
            "export",
        )?
        else {
            return Ok(Value::Null);
        };
        self.exports
            .note(crate::files::Export::new(shown.clone(), path));
        Ok(Value::String(shown))
    }

    /// Explorer on the folder of a file this host exported in this run: the
    /// path is looked up among the exports and never used as a path itself.
    fn reveal(&self, path: &str) -> Answer {
        let Some(file) = self.exports.find(path) else {
            // Without the string: it is the window's, and it has no business
            // in a log somebody may be asked to send.
            tracing::warn!("asked to show a file in its folder that this run did not export");
            return Err(Failure::of(FailureCode::NotExported));
        };
        hwcockpit_platform::desktop::file_dialog::reveal(&file)
            .map(|()| Value::Null)
            .map_err(|problem| {
                tracing::warn!(problem = %problem, "an exported file could not be shown in its folder");
                Failure::of(FailureCode::RevealFailed)
            })
    }

    /// A text the window showed, written where the person says - exactly
    /// what was read, not a second run taken a minute later.
    fn save_text(&self, what: Saving, text: &str, name: &str) -> Answer {
        let words = crate::words::current().host();
        let name = what.file_name(name, hwcockpit_platform::local_date());
        Ok(self
            .saved(
                what.title(words),
                &name,
                words.report_filter,
                crate::files::REPORT_EXTENSIONS,
                text,
                what.what(),
            )?
            .map_or(Value::Null, |(shown, _)| Value::String(shown)))
    }

    /// The bundle from the service's answers and the logs of two days,
    /// cleaned of this session's names.
    fn bundle(&self) -> Answer {
        let (mut sections, token) =
            crate::bundle::service_sections(|method| self.desk.ask(method, serde_json::json!({})));
        let service_logs = hwcockpit_platform::data_dir()
            .map(|root| root.join("logs"))
            .ok();
        let window_logs = hwcockpit_platform::userlog::this_user();
        sections.extend(crate::bundle::log_sections(
            service_logs.as_deref(),
            window_logs.as_deref(),
        ));
        let names = crate::bundle::Names::of_this_session();
        let text = crate::bundle::cleaned(&crate::bundle::assembled(&sections), &names);
        Ok(serde_json::json!({
            "text": text,
            "name": crate::bundle::file_name(token.as_deref(), hwcockpit_platform::local_date()),
        }))
    }

    fn own(&self, window: Option<isize>) {
        self.owner
            .store(window.unwrap_or(0), std::sync::atomic::Ordering::Relaxed);
    }
}

/// The name of the autostart entry: the program's own (`NAME` in
/// `window.rs`).
const AUTOSTART_NAME: &str = hwcockpit_platform::instance::INTERFACE;

/// The argument a start at logon carries, which starts the window hidden in
/// the notification area (`MINIMIZED` in `window.rs`).
const MINIMIZED: &str = "--minimized";

/// This window's own build, as its build script wrote it in (`build.rs`,
/// through `build/identity.rs`): the commit and its day, or the word it
/// writes where git could name nothing, `unbekannt` - and the service's page
/// says that the builds cannot be compared, which is true of such a build.
///
/// Read here, in the crate whose build script runs: an environment variable
/// a build script hands over reaches that crate alone, and read in
/// `hwcockpit-ui-core` it was never there - every window called its own build
/// `unbekannt`. `env!` and not `option_env!`, so
/// that a build script that stops handing them over fails the build rather
/// than the comparison.
pub(crate) fn own_build() -> ProgramBuild {
    ProgramBuild {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        commit: env!("HWCOCKPIT_COMMIT").to_owned(),
        committed: env!("HWCOCKPIT_COMMITTED").to_owned(),
    }
}

/// What the command line is asked to change an output's floor with
/// (ADR-0263): the verb, the output, and the change in its own words.
fn floor_arguments(control: &str, change: FloorChange) -> Vec<String> {
    let mut arguments = vec!["floor".to_owned(), control.to_owned()];
    arguments.extend(change.words());
    arguments
}

/// What the command line is asked to agree to a chip's first takeover with
/// (ADR-0262): the verb and the chip, by the prefix the description names;
/// and, for the takeover of one output nothing can check beforehand, the
/// output after it (ADR-0252).
fn consent_arguments(chip: &str, control: Option<&str>) -> Vec<String> {
    let mut arguments = vec!["consent".to_owned(), chip.to_owned()];
    if let Some(control) = control {
        arguments.push(control.to_owned());
    }
    arguments
}

/// What the command line is asked to prove an output with (ADR-0262): the
/// verb, the output as the layout names it, and the speed sensor chosen in
/// the dialog where one was.
fn prove_arguments(control: &str, tachometer: Option<&str>) -> Vec<String> {
    let mut arguments = vec!["prove".to_owned(), control.to_owned()];
    if let Some(tachometer) = tachometer {
        arguments.extend(["--tachometer".to_owned(), tachometer.to_owned()]);
    }
    arguments
}

/// The command line beside this program, or why there is none to run.
///
/// `hwcockpit-cli.exe` and not `hwcockpit.exe`: the name the command line is
/// installed under beside the window (ADR-0096).
fn cli() -> Result<std::path::PathBuf, Failure> {
    let program = std::env::current_exe()
        .map(|host| host.with_file_name("hwcockpit-cli.exe"))
        .map_err(|error| Failure::logged(FailureCode::InternalError, &error))?;
    if !program.is_file() {
        tracing::warn!(program = %program.display(), "the command line is missing");
        return Err(Failure::of(FailureCode::CliMissing));
    }
    Ok(program)
}

/// Runs the command line elevated with `arguments` and turns what came of
/// it into a code the window can say, on the thread `app.rs` runs it on.
fn elevated(arguments: &[&str], within: Duration) -> Result<(), Failure> {
    let program = cli()?;
    answer_of(run_elevated(&program, arguments, within))
}

/// What came of an elevated run of `floor`, as a code the window can say
/// (ADR-0263): the command line's own ends of it, each its own
/// code, and every other end as every elevated run's.
fn floor_answer_of(
    ran: Result<Elevated, hwcockpit_platform::PlatformError>,
) -> Result<(), Failure> {
    let code = match ran {
        Ok(Elevated::Finished(code)) => code,
        other => return answer_of(other),
    };
    let ended = |exit: i32| code == exit.unsigned_abs();
    let failed = if ended(exit_code::UNAUTHORIZED) {
        FailureCode::Unauthorized
    } else if ended(exit_code::CONFLICT) {
        FailureCode::Conflict
    } else if ended(exit_code::UNKNOWN_OUTPUT) {
        FailureCode::NotFound
    } else if ended(exit_code::INVALID) {
        FailureCode::ValidationFailed
    } else if ended(exit_code::MISUSE) {
        // Words the command line did not understand: the window's own
        // fault, said as such in the log.
        tracing::warn!(
            code,
            "the command line did not understand the floor's words"
        );
        FailureCode::InvalidParams
    } else {
        return answer_of(Ok(Elevated::Finished(code)));
    };
    Err(Failure::of(failed))
}

/// What came of an elevated run of `consent` or `prove`, as a code the
/// window can say (ADR-0262): refused for the right even so - the command
/// line's [`exit_code::UNAUTHORIZED`] -, words it did not understand, and
/// every other end as every elevated run's. A `prove` still running at the
/// end of its patience is `timeout` as every such run, which the proof
/// dialog does not take for a failure of the run.
fn right_answer_of(
    ran: Result<Elevated, hwcockpit_platform::PlatformError>,
) -> Result<(), Failure> {
    let code = match ran {
        Ok(Elevated::Finished(code)) => code,
        other => return answer_of(other),
    };
    if code == exit_code::UNAUTHORIZED.unsigned_abs() {
        Err(Failure::of(FailureCode::Unauthorized))
    } else if code == exit_code::MISUSE.unsigned_abs() {
        // Words the command line did not understand: the window's own
        // fault, said as such in the log.
        tracing::warn!(
            code,
            "the command line did not understand the window's words"
        );
        Err(Failure::of(FailureCode::InvalidParams))
    } else {
        answer_of(Ok(Elevated::Finished(code)))
    }
}

/// What came of an elevated run of the command line, as a code the window
/// can say.
fn answer_of(ran: Result<Elevated, hwcockpit_platform::PlatformError>) -> Result<(), Failure> {
    match ran {
        // The command line's own exit codes (`hwcockpit_ipc::exit_code`).
        Ok(Elevated::Finished(code)) if code == exit_code::OK.unsigned_abs() => Ok(()),
        Ok(Elevated::Finished(code)) if code == exit_code::UNREACHABLE.unsigned_abs() => {
            Err(Failure::of(FailureCode::Unreachable))
        }
        // Only `driver install` ends so: done, and Windows has to restart.
        Ok(Elevated::Finished(code)) if code == exit_code::REBOOT.unsigned_abs() => {
            Err(Failure::of(FailureCode::RebootNeeded))
        }
        // Only `driver install` ends so: the setup beside it is not the one
        // HardwareCockpit came with, and was not started (decided on
        // 2026-11-14).
        Ok(Elevated::Finished(code)) if code == exit_code::SETUP_ALTERED.unsigned_abs() => {
            Err(Failure::of(FailureCode::SetupAltered))
        }
        // A start - or the one in a restart, or after the driver's setup -
        // that ended at once because another run of the service holds the
        // hardware (ADR-0248, decided on 2026-11-15).
        Ok(Elevated::Finished(code)) if code == exit_code::SERVICE_HELD.unsigned_abs() => {
            Err(Failure::of(FailureCode::ServiceHeld))
        }
        // The code a Rust program ends with after a panic: the command line
        // said what happened on its error output, which went with the
        // console Windows gave the elevated run (`report_panics` in
        // `crates/hwcockpit/src/main.rs`), so the log at least names it.
        Ok(Elevated::Finished(101)) => {
            tracing::warn!(
                code = 101,
                "the elevated command line panicked - what it said went with its console"
            );
            Err(Failure::of(FailureCode::ElevatedFailed))
        }
        Ok(Elevated::Finished(code)) => {
            tracing::warn!(code, "the elevated command line failed");
            Err(Failure::of(FailureCode::ElevatedFailed))
        }
        Ok(Elevated::Declined) => Err(Failure::of(FailureCode::Declined)),
        Ok(Elevated::StillRunning) => Err(Failure::of(FailureCode::Timeout)),
        Err(problem) => {
            tracing::warn!(problem = %problem, "the command line could not be started elevated");
            Err(Failure::of(FailureCode::ElevatedFailed))
        }
    }
}

#[cfg(test)]
mod tests {
    //! What the window would run for the driver, held without running it:
    //! an elevated run starts Windows' prompt and the PawnIO setup, which
    //! no test may.

    use super::*;

    /// The window names the build its own build script found: the commit
    /// and its day as git gives them, not the word for nothing - which the
    /// window said of itself wherever it was built while the build was read
    /// in a crate whose build script does not name it. Where git cannot
    /// describe the checkout now, it could not for the build script either, and
    /// `unbekannt` is what such a build rightly says: nothing to hold it to.
    #[test]
    fn the_window_names_the_build_its_build_script_found() {
        let own = own_build();
        assert_eq!(own.version, env!("CARGO_PKG_VERSION"));
        let described = std::process::Command::new("git")
            .args(["describe", "--always"])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .output()
            .is_ok_and(|done| done.status.success());
        if described {
            assert_ne!(own.commit, "unbekannt", "{own:?}");
            assert_ne!(own.committed, "unbekannt", "{own:?}");
        }
    }

    #[test]
    fn the_driver_is_installed_by_the_command_line_with_its_words_and_patience() {
        assert_eq!(DRIVER_INSTALL, ["driver", "install"]);
        assert_eq!(DRIVER_WITHIN, Duration::from_secs(130));
        // The setup and then a restart, each of which takes longer than a
        // start alone.
        assert!(DRIVER_WITHIN > RESTART_WITHIN && RESTART_WITHIN > ELEVATED_WITHIN);
    }

    #[test]
    fn the_command_line_s_ends_are_said_as_failure_codes() {
        let code = |ran| answer_of(ran).map_err(|failure| failure.code);
        assert_eq!(code(Ok(Elevated::Finished(0))), Ok(()));
        assert_eq!(
            code(Ok(Elevated::Finished(exit_code::REBOOT.unsigned_abs()))),
            Err(FailureCode::RebootNeeded)
        );
        assert_eq!(
            code(Ok(Elevated::Finished(
                exit_code::UNREACHABLE.unsigned_abs()
            ))),
            Err(FailureCode::Unreachable)
        );
        // Decided on 2026-11-14: a setup that is not the one carried.
        assert_eq!(
            code(Ok(Elevated::Finished(
                exit_code::SETUP_ALTERED.unsigned_abs()
            ))),
            Err(FailureCode::SetupAltered)
        );
        // Decided on 2026-11-15: a service turned away by another run of
        // it (ADR-0248), not the failure every other end of a start is.
        assert_eq!(
            code(Ok(Elevated::Finished(
                exit_code::SERVICE_HELD.unsigned_abs()
            ))),
            Err(FailureCode::ServiceHeld)
        );
        assert_eq!(
            code(Ok(Elevated::Finished(1))),
            Err(FailureCode::ElevatedFailed)
        );
        // A panic of the command line, logged as one, said as a failure.
        assert_eq!(
            code(Ok(Elevated::Finished(101))),
            Err(FailureCode::ElevatedFailed)
        );
        assert_eq!(code(Ok(Elevated::Declined)), Err(FailureCode::Declined));
        assert_eq!(code(Ok(Elevated::StillRunning)), Err(FailureCode::Timeout));
        assert_eq!(
            code(Err(hwcockpit_platform::PlatformError::Call {
                call: "run_elevated",
                source: std::io::Error::from(std::io::ErrorKind::Unsupported),
            })),
            Err(FailureCode::ElevatedFailed)
        );
    }

    /// Starting with Windows as Windows will do it: an entry of this program
    /// is on unless Windows' list of startup apps switched it off; no entry,
    /// or one that starts another installation's program, is off whatever
    /// that list says; and a program that cannot say where it lies takes the
    /// entry as its own.
    #[test]
    fn autostart_is_on_only_where_windows_starts_this_program() {
        let here = std::path::Path::new(r"C:\Program Files\HardwareCockpit\hwcockpit-ui.exe");
        let ours = r#""C:\Program Files\HardwareCockpit\hwcockpit-ui.exe" --minimized"#;
        let elsewhere = r#""D:\Old\HardwareCockpit\hwcockpit-ui.exe" --minimized"#;
        assert_eq!(autostart_of(Some(ours), None, Some(here)), Autostart::On);
        assert_eq!(
            autostart_of(Some(ours), Some(true), Some(here)),
            Autostart::On
        );
        assert_eq!(
            autostart_of(Some(ours), Some(false), Some(here)),
            Autostart::SwitchedOffInWindows
        );
        for approved in [None, Some(true), Some(false)] {
            assert_eq!(autostart_of(None, approved, Some(here)), Autostart::Off);
            assert_eq!(
                autostart_of(Some(elsewhere), approved, Some(here)),
                Autostart::Off
            );
        }
        assert_eq!(autostart_of(Some(elsewhere), None, None), Autostart::On);
        assert!(Autostart::On.is_on());
        assert!(!Autostart::SwitchedOffInWindows.is_on());
        assert!(!Autostart::Off.is_on());
    }

    /// The errand's answer is the state's word, and is read back as it.
    #[test]
    fn autostart_is_answered_by_its_word() {
        for (state, word) in [
            (Autostart::On, "on"),
            (Autostart::Off, "off"),
            (Autostart::SwitchedOffInWindows, "switched_off_in_windows"),
        ] {
            let answer = serde_json::to_value(state).expect("a word");
            assert_eq!(answer, Value::String(word.to_owned()));
            assert_eq!(
                serde_json::from_value::<Autostart>(answer).expect("read back"),
                state
            );
        }
    }

    /// ADR-0263: the command line is asked for one field of one output in
    /// its own words, the output as the layout names it.
    #[test]
    fn a_floor_is_changed_by_the_command_line_with_its_words() {
        assert_eq!(
            floor_arguments("lpc/nct6798d/control/1", FloorChange::MayStand),
            ["floor", "lpc/nct6798d/control/1", "may-stand"]
        );
        assert_eq!(
            floor_arguments("lpc/nct6798d/control/1", FloorChange::Minimum(20.0)),
            ["floor", "lpc/nct6798d/control/1", "minimum", "20"]
        );
        assert_eq!(
            floor_arguments("lpc/nct6798d/control/2", FloorChange::PumpOff),
            ["floor", "lpc/nct6798d/control/2", "pump", "off"]
        );
    }

    /// ADR-0262: the command line is asked for a consent by
    /// the chip's prefix, and for a proof run by the output and - where one
    /// was chosen - the speed sensor, in the words `calibrate::parse` reads.
    #[test]
    fn a_consent_and_a_proof_are_asked_of_the_command_line_with_its_words() {
        assert_eq!(
            consent_arguments("lpc/nct6687d", None),
            ["consent", "lpc/nct6687d"]
        );
        // ADR-0252: one output nothing can check, after its chip.
        assert_eq!(
            consent_arguments("lpc/it8688e", Some("lpc/it8688e/control/2")),
            ["consent", "lpc/it8688e", "lpc/it8688e/control/2"]
        );
        assert_eq!(
            prove_arguments("lpc/nct6798d/control/1", None),
            ["prove", "lpc/nct6798d/control/1"]
        );
        assert_eq!(
            prove_arguments("hid/kraken-x/0/control/0", Some("hid/kraken-x/0/fan/0")),
            [
                "prove",
                "hid/kraken-x/0/control/0",
                "--tachometer",
                "hid/kraken-x/0/fan/0"
            ]
        );
    }

    /// ADR-0262: the ends of `consent` and `prove` - refused for the right
    /// even elevated, words not understood, a declined prompt, every other
    /// end as every elevated run's; and a proof run outlasting a command
    /// line's patience longer than a run takes, which is `timeout` and no
    /// failure.
    #[test]
    fn a_consent_s_and_a_proof_s_ends_are_said_each_as_its_own_code() {
        let code = |ran| right_answer_of(ran).map_err(|failure| failure.code);
        let ended = |exit: i32| Ok(Elevated::Finished(exit.unsigned_abs()));
        assert_eq!(code(ended(exit_code::OK)), Ok(()));
        assert_eq!(
            code(ended(exit_code::UNAUTHORIZED)),
            Err(FailureCode::Unauthorized)
        );
        assert_eq!(
            code(ended(exit_code::MISUSE)),
            Err(FailureCode::InvalidParams)
        );
        assert_eq!(
            code(ended(exit_code::FAILED)),
            Err(FailureCode::ElevatedFailed)
        );
        assert_eq!(
            code(ended(exit_code::UNREACHABLE)),
            Err(FailureCode::Unreachable)
        );
        assert_eq!(code(Ok(Elevated::Declined)), Err(FailureCode::Declined));
        assert_eq!(code(Ok(Elevated::StillRunning)), Err(FailureCode::Timeout));
        assert!(PROOF_WITHIN >= Duration::from_secs(56) * 2 && PROOF_WITHIN > ELEVATED_WITHIN);
    }

    /// ADR-0263: each end of `floor` the window words apart -
    /// refused for the right, changed meanwhile, an unknown output, a value
    /// refused, words not understood - is its own code; a declined prompt
    /// and every other end are said as every elevated run's.
    #[test]
    fn the_floor_s_ends_are_said_each_as_its_own_code() {
        let code = |ran| floor_answer_of(ran).map_err(|failure| failure.code);
        let ended = |exit: i32| Ok(Elevated::Finished(exit.unsigned_abs()));
        assert_eq!(code(ended(exit_code::OK)), Ok(()));
        assert_eq!(
            code(ended(exit_code::UNAUTHORIZED)),
            Err(FailureCode::Unauthorized)
        );
        assert_eq!(code(ended(exit_code::CONFLICT)), Err(FailureCode::Conflict));
        assert_eq!(
            code(ended(exit_code::UNKNOWN_OUTPUT)),
            Err(FailureCode::NotFound)
        );
        assert_eq!(
            code(ended(exit_code::INVALID)),
            Err(FailureCode::ValidationFailed)
        );
        assert_eq!(
            code(ended(exit_code::MISUSE)),
            Err(FailureCode::InvalidParams)
        );
        assert_eq!(
            code(ended(exit_code::UNREACHABLE)),
            Err(FailureCode::Unreachable)
        );
        assert_eq!(
            code(ended(exit_code::FAILED)),
            Err(FailureCode::ElevatedFailed)
        );
        assert_eq!(code(Ok(Elevated::Declined)), Err(FailureCode::Declined));
        assert_eq!(code(Ok(Elevated::StillRunning)), Err(FailureCode::Timeout));
    }
}
