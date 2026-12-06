// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The pages' questions to the service, put through the bridge's desk.
//!
//! A page writes its question down while it draws ([`Requests::ask`]), the
//! event loop puts each to the service on a thread of its own and hands the
//! answer back as `UserEvent::Answered` (`app.rs`), and the frame's state
//! passes it to whoever asked ([`Reply`], `shell::State::answered`). The
//! pictures answer from the made-up service at the shot's instant instead,
//! as the strip with the log is answered there.
//!
//! The log's lines - the strip's and the log page's - keep their own asks
//! (`logs/feed.rs`), which came first and have their own type; what comes
//! later goes through here.

use hwcockpit_ipc::methods::Method;
use serde::Deserialize;
use serde_json::Value;

use crate::bridge::{Failure, FailureCode};

/// How often a page that waits for an answer is drawn again meanwhile.
///
/// The answer is drawn the moment it lands (`UserEvent::Answered` in
/// `app.rs`), so this is only the beat that keeps the page current while it
/// waits. Until 2026-11-11 a page that had asked asked for the next frame at
/// once, every frame, and was drawn at the screen's rate until the answer
/// came.
pub const WHILE_WAITING: std::time::Duration = std::time::Duration::from_secs(1);

/// Who an answer goes back to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    /// The drives, for the inventory's round.
    Drives(u64),
    /// The network interfaces, for the inventory's round.
    Interfaces(u64),
    /// The programs that hold the most memory, for the round.
    Programs(u64),
    /// The programs that use the processor most, for the round.
    Busy(u64),
    /// A profile put in force.
    Activated,
    /// What is stored, read after a profile was put in force.
    ActivatedRead,
    /// The board's choice stored.
    BoardStored,
    /// The hour of the sensor picked on the sensors page, by the number of
    /// the pick.
    SensorHour(u64),
    /// The hour of sensors the bridge's own answer did not name, by the
    /// number of the question.
    Extremes(u64),
    /// The service's lines for the events page, by the number of the ask.
    EventLines(u64),
    /// The curve editor's draft stored.
    CurvesStored,
    /// What was stored before taken back.
    CurvesReverted,
    /// The stored configuration read again for the curve editor ("Neu
    /// laden").
    CurvesReloaded,
    /// The running check of the curve editor's draft, by its number
    /// (ADR-0039).
    CurvesChecked(u64),
    /// The stored configuration read for a change of the outputs' page, by
    /// the number of the change.
    ControlRead(u64),
    /// That change stored, by its number.
    ControlStored(u64),
    /// Outputs another program had taken asked back.
    Reclaimed,
    /// Alarms acknowledged from the header's list, and an output taken back
    /// from there (ADR-0105).
    AlarmsAcknowledged,
    AlarmReclaimed,
    /// A chip's first takeover agreed to; and agreed to by the command line
    /// run elevated (`Errand::Consent`, ADR-0262).
    ConsentGiven,
    ConsentElevated,
    /// The takeover of one output nothing can check beforehand agreed to;
    /// and agreed to by the command line run elevated (ADR-0252).
    OutputConsentGiven,
    OutputConsentElevated,
    /// Every output handed to the BIOS, or taken back.
    Handed(bool),
    /// Every output at full without a saved state, asked for from the band
    /// of a state file the service could not read (ADR-0223).
    AllFull,
    /// An identification started, and one cancelled.
    IdentifyStarted,
    IdentifyCancelled,
    /// A calibration started, and one cancelled.
    CalibrationStarted,
    CalibrationCancelled,
    /// A proof run started, and one cancelled (ADR-0173); and the
    /// command line's run of it ended, where it was run elevated
    /// (`Errand::Prove`, ADR-0262).
    ProofStarted,
    ProofCancelled,
    ProofElevated,
    /// The stored configuration read for the answer that no pump hangs on
    /// an output, by the number of the answer, and that answer stored
    /// (`rule_out_pump`, ADR-0066); or, without the right to manage, that
    /// answer given by the command line run elevated (`floor ... no-pump`,
    /// ADR-0263).
    RuleOutRead(u64),
    RuleOutStored(u64),
    RuleOutElevated(u64),
    /// The stored configuration read for what the setup writes, by the
    /// number of the store, and that store.
    SetupRead(u64),
    SetupStored(u64),
    /// The service's lines for the card "Zuletzt" of the service's page, by
    /// the number of the ask.
    RecentLines(u64),
    /// What Windows said of the installed service, by the number of the
    /// question.
    Facts(u64),
    /// Which build the window is.
    WindowBuild,
    /// A start type set.
    StartTypeSet(crate::service::ServiceStartType),
    /// The level of the log set, and the application log switched.
    LogLevelSet(hwcockpit_config::LogLevel),
    EventLogSet(bool),
    /// The level of the log set from the log page's head, through the same
    /// errand.
    RecordingSet(hwcockpit_config::LogLevel),
    /// The stored configuration read for a change of the settings page, by
    /// the number of the change, and that change stored.
    SettingsRead(u64),
    SettingsStored(u64),
    /// Whether HardwareCockpit starts with Windows, as read, by the number of the
    /// reading; and a change of it written.
    Autostart(u64),
    AutostartSet,
    /// The SID of a typed name, by the number of the question; the names of
    /// the approved SIDs, by the number of the question.
    AccountSid(u64),
    AccountNames(u64),
    /// The programs that deliver sensors of their own, by the number of the
    /// reading; a decision about one, by the number of the decision; and the
    /// names Windows gives the accounts of the programs allowed, by the
    /// number of the question.
    Consents(u64),
    ConsentDecided(u64),
    ConsentNames(u64),
    /// The hardware report, by the number of the press.
    Report(u64),
    /// The detailed report, by the number of the run.
    Detailed(u64),
    /// Which build the window is, and which the command line beside it is,
    /// for the info page; what the window holds in memory, by the round of
    /// the page's clock (ADR-0137).
    InfoBuild,
    CliBuild,
    MemoryHeld(u64),
    /// The answer "yes" to one of the questions about the service, by the
    /// number of the answer.
    Stopping(u64),
    /// The kernel driver installed, by the number of the press
    /// (ADR-0013).
    DriverInstalled(u64),
    /// A change only the right to manage may make, carried out by the
    /// command line run elevated (`Errand::Floor`, ADR-0263), by the number
    /// of the change: an output allowed to stand still from the curve
    /// editor, a minimum or a stop threshold lowered on the page
    /// "Ausgänge", the role "Pumpe" taken off in the setup.
    StandingAllowed(u64),
    FloorTuned(u64),
    PumpTakenOff(u64),
    /// The saved copies, by the number of the dialog's opening; and a
    /// restore's three steps - what is in force read first, the copy put
    /// back, what is in force then read back - and its take-back.
    Backups(u64),
    BackupBefore,
    BackupRestored,
    BackupReadBack,
    BackupReverted,
    /// The file picked for the import, the export written, what is in force
    /// read before the import is sent, by the number of the try, the import
    /// stored, and its take-back (`transfer.rs`).
    Opened,
    Exported,
    ImportBase(u32),
    Imported,
    ImportReverted,
    /// What is in force, read where nobody can say what became of the import
    /// or of its take-back: the bridge hands what it read to every page, and
    /// the answer is nobody's.
    ImportRead,
    /// An exported file shown in its folder.
    Revealed,
    /// The diagnostic bundle, by the number of the press (ADR-0017).
    Bundled(u64),
    /// A text of the report's dialog written to a file, by which kind it was.
    TextSaved(TextKind),
    /// A proof run's record written to a file (ADR-0173).
    RecordSaved,
}

/// Which text the report's dialog shows: the quick report, the detailed one
/// or the bundle.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TextKind {
    #[default]
    Report,
    Detailed,
    Bundle,
}

/// What a page asks of Windows rather than of the service, run through
/// `control::Control` by the event loop on a thread of its own, its answer
/// handed back as the service's are.
#[derive(Debug, Clone, PartialEq)]
pub enum Errand {
    /// What Windows says of the installed service.
    Facts,
    /// Sets the start type, elevated.
    StartType(crate::service::ServiceStartType),
    /// Sets the level of the service's log, elevated.
    LogLevel(hwcockpit_config::LogLevel),
    /// Switches the Windows application log, elevated.
    EventLog(bool),
    /// Which build the window is.
    WindowBuild,
    /// Whether HardwareCockpit starts with Windows, and the entry written or taken
    /// away.
    Autostart,
    SetAutostart(bool),
    /// The SID of an account's or a group's name.
    AccountSid(String),
    /// The names of SIDs, in their order.
    AccountNames(Vec<String>),
    /// The detailed report with its three ticks: the service's binary run
    /// elevated, a minute or two (ADR-0187).
    Detailed {
        load: bool,
        firmware: bool,
        registers: bool,
    },
    /// Which build the command line beside the window is (ADR-0128).
    CliBuild,
    /// What this window's process holds in memory now (ADR-0137).
    MemoryHeld,
    /// Stops the service, elevated.
    Stop,
    /// Stops and starts the service in one elevated run (ADR-0129).
    Restart,
    /// A configuration file picked in Windows' open dialog, read and
    /// checked: what it holds, or nothing where the dialog was closed
    /// without a choice.
    OpenConfig,
    /// The stored configuration written to a file picked in Windows' save
    /// dialog: where it went, or nothing.
    ExportConfig,
    /// A file exported in this run shown in its folder, in Explorer, by
    /// the path the export was answered with.
    Reveal(String),
    /// A report the window showed written to a file picked in Windows'
    /// save dialog, under the name it calls itself by: the quick report and
    /// the detailed one.
    SaveReport {
        text: String,
        report: String,
    },
    /// A proof run's record written to a file picked there, under the name
    /// the service kept its copy under (ADR-0173).
    SaveRecord {
        text: String,
        name: String,
    },
    /// The diagnostic bundle the window showed written to a file picked
    /// there (ADR-0017).
    SaveBundle {
        text: String,
        name: String,
    },
    /// The diagnostic bundle put together: the service's answers and the
    /// logs of two days, cleaned of this session's names.
    Bundle,
    /// The PawnIO package the installation carries installed, elevated, and
    /// the service restarted (ADR-0013).
    InstallDriver,
    /// One field of one output that holds its floor, changed by the command
    /// line run elevated - `hwcockpit-cli floor <output> <change>`, one
    /// prompt (ADR-0263): what only the right to manage may change, from a
    /// window that does not have it.
    Floor {
        control: String,
        change: hwcockpit_config::FloorChange,
    },
    /// A chip's first takeover agreed to by the command line run elevated -
    /// `hwcockpit-cli consent <chip>`, one prompt (ADR-0262):
    /// a new consent takes the right to manage, from a window that does not
    /// have it. With `control`, the takeover of that one output of the chip,
    /// which nothing can check beforehand - `consent <chip> <output>`
    /// (ADR-0252).
    Consent {
        chip: String,
        control: Option<String>,
    },
    /// A proof run started by the command line run elevated -
    /// `hwcockpit-cli prove <output> [--tachometer <sensor>]`, one prompt
    /// (ADR-0262): the first run of what it proves on this
    /// machine's model takes the right to manage, from a window that does
    /// not have it. Answered once the command line has ended, which is when
    /// the run has; the window follows the run meanwhile by the service's
    /// `proof.progress`.
    Prove {
        control: String,
        tachometer: Option<String>,
    },
}

/// One question, as it goes on the wire: written down typed
/// ([`Requests::ask`]), put as the protocol's name and parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    /// The service's method: a [`Method`]'s name.
    pub method: &'static str,
    /// Its parameters, written from that method's own.
    pub params: Value,
    /// Who the answer goes back to.
    pub reply: Reply,
}

/// An answer: what the service said, or why there is nothing.
pub type Answer = Result<Value, Failure>;

/// The answer to a question of method `M`, read as what `M` answers
/// (ADR-0226): what the service said, or why there is nothing - an answer
/// of another shape is a `protocol_error`, said in the log.
pub fn answer_of<M: Method>(answer: &Answer) -> Result<M::Result, Failure> {
    match answer {
        Ok(value) => M::Result::deserialize(value)
            .map_err(|error| Failure::logged(FailureCode::ProtocolError, &error)),
        Err(failure) => Err(failure.clone()),
    }
}

/// The parameters of method `M` as they go on the wire. Never null for the
/// protocol's own types, which are plain structures; where one could not be
/// written all the same, the service is handed nothing and refuses it, and
/// the log says why.
pub fn params_of<M: Method>(params: &M::Params) -> Value {
    serde_json::to_value(params).unwrap_or_else(|error| {
        tracing::error!(method = M::NAME, %error, "the parameters could not be written");
        Value::Null
    })
}

/// The questions written down and not yet put.
#[derive(Debug, Default)]
pub struct Requests {
    waiting: Vec<Request>,
    /// The errands written down, each with who its answer goes back to.
    errands: Vec<(Errand, Reply)>,
}

impl Requests {
    /// Writes an errand to Windows down.
    pub fn run(&mut self, errand: Errand, reply: Reply) {
        self.errands.push((errand, reply));
    }

    /// The errands written down since the last time, for the event loop to
    /// run.
    pub fn take_errands(&mut self) -> Vec<(Errand, Reply)> {
        std::mem::take(&mut self.errands)
    }

    /// Writes a question down, typed by its method (ADR-0226): the name and the
    /// shape of the parameters are the compiler's business, not the service's
    /// at run time.
    pub fn ask<M: Method>(&mut self, params: &M::Params, reply: Reply) {
        self.waiting.push(Request {
            method: M::NAME,
            params: params_of::<M>(params),
            reply,
        });
    }

    /// Writes a question taken from here down again, as it was: for the
    /// tests and the pictures that answer some questions themselves and
    /// hand the rest on.
    pub fn put_back(&mut self, request: Request) {
        self.waiting.push(request);
    }

    /// The questions written down since the last time, for the event loop
    /// to put.
    pub fn take(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.waiting)
    }

    /// Whether a question is waiting: the pictures and the tests ask.
    pub fn any(&self) -> bool {
        !self.waiting.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hwcockpit_ipc::methods::{
        NetworkListGet, Nothing, ProfilesActivate, SensorsHistory, StorageList,
    };
    use hwcockpit_ipc::{HistoryRequest, ProfileActivate};

    #[test]
    fn questions_are_taken_once_in_the_order_they_were_written() {
        let mut requests = Requests::default();
        requests.ask::<StorageList>(&Nothing {}, Reply::Drives(1));
        requests.ask::<NetworkListGet>(&Nothing {}, Reply::Interfaces(1));
        assert!(requests.any());
        let taken = requests.take();
        assert_eq!(
            taken
                .iter()
                .map(|request| request.method)
                .collect::<Vec<_>>(),
            ["storage.list", "network.list"]
        );
        assert!(!requests.any());
        assert_eq!(requests.take(), []);
    }

    /// A question goes on the wire under its method's name, with the
    /// parameters its method takes written as the service reads them.
    #[test]
    fn a_question_is_written_from_its_method() {
        let mut requests = Requests::default();
        requests.ask::<ProfilesActivate>(
            &ProfileActivate {
                profile: "leise".to_owned(),
            },
            Reply::Activated,
        );
        requests.ask::<SensorsHistory>(
            &HistoryRequest {
                ids: vec!["lpc/nct6798d/temp/0".to_owned()],
                from: None,
                to: None,
            },
            Reply::SensorHour(3),
        );
        let taken = requests.take();
        assert_eq!(taken[0].method, "profiles.activate");
        assert_eq!(taken[0].params, serde_json::json!({ "profile": "leise" }));
        assert_eq!(taken[1].method, "sensors.history");
        assert_eq!(
            taken[1].params,
            serde_json::json!({ "ids": ["lpc/nct6798d/temp/0"] })
        );
        requests.put_back(taken[0].clone());
        assert_eq!(requests.take(), [taken[0].clone()]);
    }

    /// An answer is read as what its method answers; one of another
    /// shape is a protocol error, and a failure stays the failure it was.
    #[test]
    fn an_answer_is_read_as_its_method_answers() {
        let said: Answer = Ok(serde_json::json!({ "profile": "leise", "revision": 4 }));
        let activated = answer_of::<ProfilesActivate>(&said).expect("the shape it answers");
        assert_eq!(activated.profile, "leise");
        assert_eq!(activated.revision, 4);
        let odd: Answer = Ok(serde_json::json!({ "profile": 4 }));
        assert_eq!(
            answer_of::<ProfilesActivate>(&odd)
                .map(|_| ())
                .map_err(|failure| failure.code),
            Err(FailureCode::ProtocolError)
        );
        let refused: Answer = Err(Failure::of(FailureCode::Unauthorized));
        assert_eq!(
            answer_of::<ProfilesActivate>(&refused)
                .map(|_| ())
                .map_err(|failure| failure.code),
            Err(FailureCode::Unauthorized)
        );
    }
}
