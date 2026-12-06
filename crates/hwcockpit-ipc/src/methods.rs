// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Every method of the protocol as a type: its name, what it takes, what it
//! answers, and the right it needs (ADR-0204).
//!
//! The pipe protocol is the interface HardwareCockpit offers others - a plugin is a
//! program of its own and a client like the window and the command line (ADR-0204).
//! [`crate::Client::call`] takes a name and an untyped value, and a typo in either
//! is found by the service, at run time. With a [`Method`] the name, the parameters
//! and the result are the compiler's business: [`crate::Client::ask`].
//!
//! The right is what the service asks for, held together with the service by
//! a test of its own that sends every method to a session without rights
//! (`every_method_asks_for_the_right_its_type_names` in
//! `crates/hwcockpitd/src/ipc.rs`). What a method does is in
//! `docs/02-architecture/ipc.md`, section 5.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::protocol::{
    AlarmAcknowledge, AlarmsAcknowledged, BackupList, BackupRestored, CalibrationCancelled,
    CalibrationStart, CalibrationStarted, ConfigCheck, ConfigImport, ConfigImported, ConfigPut,
    ConfigResult, ConfigStored, ConfigVerdict, ConsentDecide, ConsentDecided, ConsentGive,
    ConsentGiven, Consents, ControlReclaim, ControlsReclaimed, DriveList, ExternalPush,
    ExternalPushed, ExternalRegister, ExternalRegistered, Hello, HelloResult, HistoryRequest,
    HistoryResult, IdentifyCancelled, IdentifyStart, IdentifyStarted, Layout, LogEntries, LogTail,
    NetworkList, ProfileActivate, ProfileActivated, ProgramsAsked, ProgramsBusy, ProgramsHeld,
    ProofCancelled, ProofStart, ProofStarted, RescanStarted, RestoreBackup, Right, SystemInfo,
    SystemStatus,
};

/// A method of the protocol.
pub trait Method {
    /// Its name on the wire, `system.status`.
    const NAME: &'static str;
    /// The right it needs; `None` for the greeting, which comes before
    /// there are rights.
    const RIGHT: Option<Right>;
    /// Whether it changes something, and so is audited with who asked
    /// (`security-model.md`, 3.3).
    const WRITES: bool;
    /// What it takes.
    type Params: Serialize;
    /// What it answers.
    type Result: DeserializeOwned;
}

/// The parameters of a method that takes none, written `{}`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct Nothing {}

/// The answer of `controls.release_all` and `controls.resume`: whether
/// everything is with the firmware now (ADR-0037).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct Released {
    /// `true` after `controls.release_all`, `false` after `controls.resume`.
    pub released: bool,
}

/// The answer of `controls.full`: every output run at full without a saved
/// state, in a run whose state file could not be read (ADR-0223).
///
/// What was asked, not what the loop has done: the request is left for the
/// loop like a release, and `system.status` says `all_full` once it is
/// done. The outputs stay at full until the machine restarts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct AllFull {
    /// Always `true`: a run that may not have it refuses the method.
    pub asked: bool,
}

/// The answer of `diagnostics.report`: the hardware report as text
/// (ADR-0043).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct DiagnosticReport {
    /// The report, as `hwcockpitd --diagnose` writes it to a file.
    pub text: String,
    /// The report's own name - the token in its header -, not the machine's.
    pub report: String,
}

/// Declares the methods, one unit type each, and [`ALL`] beside them.
///
/// Each method's doc comment is its summary in the protocol's OpenRPC
/// document as well (ADR-0232, `crate::schema`), which is why the table takes
/// doc comments and no other attribute.
macro_rules! methods {
    ($(
        $(#[doc = $doc:literal])*
        $name:ident = $wire:literal, $right:expr, $writes:literal, $params:ty => $result:ty;
    )*) => {
        $(
            $(#[doc = $doc])*
            #[derive(Debug, Clone, Copy, PartialEq, Eq)]
            pub struct $name;

            impl Method for $name {
                const NAME: &'static str = $wire;
                const RIGHT: Option<Right> = $right;
                const WRITES: bool = $writes;
                type Params = $params;
                type Result = $result;
            }
        )*

        /// Every method: its name, its right and whether it writes, in the
        /// order of `ipc.md`.
        pub const ALL: &[(&str, Option<Right>, bool)] = &[
            $(($wire, $right, $writes),)*
        ];

        /// Every method with its summary and the schemas of what it takes
        /// and answers, for the protocol's OpenRPC document (ADR-0232).
        #[cfg(test)]
        #[cfg(feature = "schema")]
        pub(crate) fn described(
            generator: &mut schemars::SchemaGenerator,
        ) -> Vec<crate::schema::Described> {
            vec![$(
                crate::schema::Described {
                    name: $wire,
                    right: $right,
                    writes: $writes,
                    summary: concat!($($doc, "\n",)*),
                    params: generator.subschema_for::<$params>(),
                    result: generator.subschema_for::<$result>(),
                },
            )*]
        }
    };
}

const READ: Option<Right> = Some(Right::Read);
const OPERATE: Option<Right> = Some(Right::Operate);
const MANAGE: Option<Right> = Some(Right::Manage);

methods! {
    /// Opens the session; the first message of every connection.
    SessionHello = "session.hello", None, false, Hello => HelloResult;
    /// Keeps the session alive.
    SessionPing = "session.ping", READ, false, Nothing => Nothing;
    /// What does not change while the service runs.
    SystemInfoGet = "system.info", READ, false, Nothing => SystemInfo;
    /// The state of the control, the emergency rule and the alarms.
    SystemStatusGet = "system.status", READ, false, Nothing => SystemStatus;
    /// The last lines the service said (ADR-0034).
    LogTailGet = "log.tail", READ, false, LogTail => LogEntries;
    /// The hardware report as text (ADR-0043).
    DiagnosticsReport = "diagnostics.report", OPERATE, false, Nothing => DiagnosticReport;
    /// The drives (F-034).
    StorageList = "storage.list", READ, false, Nothing => DriveList;
    /// The network interfaces (F-036).
    NetworkListGet = "network.list", READ, false, Nothing => NetworkList;
    /// The programs that hold the most memory (ADR-0158).
    MemoryPrograms = "memory.programs", READ, false, ProgramsAsked => ProgramsHeld;
    /// The programs that keep the processor busiest (ADR-0155).
    ProcessorPrograms = "processor.programs", READ, false, ProgramsAsked => ProgramsBusy;
    /// Every sensor and every output, in the order of every frame.
    SensorsList = "sensors.list", READ, false, Nothing => Layout;
    /// The same, and a frame every cycle from now on.
    SensorsSubscribe = "sensors.subscribe", READ, false, Nothing => Layout;
    /// No more frames.
    SensorsUnsubscribe = "sensors.unsubscribe", READ, false, Nothing => Nothing;
    /// The hour of readings (ADR-0056).
    SensorsHistory = "sensors.history", READ, false, HistoryRequest => HistoryResult;
    /// Enumerates the hardware again (ADR-0027).
    SensorsRescan = "sensors.rescan", OPERATE, true, Nothing => RescanStarted;
    /// The configuration in force.
    ConfigGet = "config.get", READ, false, Nothing => ConfigResult;
    /// Checks a configuration without storing it.
    ConfigValidate = "config.validate", READ, false, ConfigCheck => ConfigVerdict;
    /// Stores a configuration from a file.
    ConfigImportFile = "config.import", OPERATE, true, ConfigImport => ConfigImported;
    /// Stores a configuration.
    ConfigPutStored = "config.put", OPERATE, true, ConfigPut => ConfigStored;
    /// Reads the configuration file again (ADR-0062).
    ConfigReload = "config.reload", MANAGE, true, Nothing => ConfigStored;
    /// The saved copies of the configuration (ADR-0069).
    ConfigBackups = "config.backups", MANAGE, false, Nothing => BackupList;
    /// Puts a saved copy in place (ADR-0069).
    ConfigRestoreBackup = "config.restore_backup", MANAGE, true, RestoreBackup => BackupRestored;
    /// Everything to the firmware (ADR-0037).
    ControlsReleaseAll = "controls.release_all", OPERATE, true, Nothing => Released;
    /// Back from the firmware (ADR-0037).
    ControlsResume = "controls.resume", OPERATE, true, Nothing => Released;
    /// Takes outputs back that another program wrote to (ADR-0065), or that
    /// were given up on after their writes kept failing (ADR-0223).
    ControlsReclaim = "controls.reclaim", OPERATE, true, ControlReclaim => ControlsReclaimed;
    /// Every output at full without a saved state, in a run whose state file
    /// could not be read (ADR-0223).
    ControlsFull = "controls.full", MANAGE, true, Nothing => AllFull;
    /// Runs a profile.
    ProfilesActivate = "profiles.activate", OPERATE, true, ProfileActivate => ProfileActivated;
    /// Measures a fan (F-004).
    CalibrationStartRun = "calibration.start", OPERATE, true, CalibrationStart => CalibrationStarted;
    /// Ends a measurement.
    CalibrationCancel = "calibration.cancel", OPERATE, true, Nothing => CalibrationCancelled;
    /// Finds which fan an output drives.
    IdentifyStartRun = "identify.start", OPERATE, true, IdentifyStart => IdentifyStarted;
    /// Ends an identification.
    IdentifyCancel = "identify.cancel", OPERATE, true, Nothing => IdentifyCancelled;
    /// Proves that a chip's writes reach the fan (ADR-0173). `operate` is the
    /// least it takes: the first run of what it proves on this machine's model
    /// takes `manage`, which the service asks for once it knows the output
    /// (ADR-0262).
    ProofStartRun = "proof.start", OPERATE, true, ProofStart => ProofStarted;
    /// Ends a proof run, whoever started it (ADR-0262).
    ProofCancel = "proof.cancel", OPERATE, true, Nothing => ProofCancelled;
    /// Agrees to the first takeover of a chip behind an EC window (ADR-0173),
    /// or with `control` to the takeover of one output nothing can check
    /// beforehand (ADR-0252). `operate` is the least it takes: a new consent
    /// takes `manage`, and one given before is answered as given (ADR-0262).
    ControlsConsent = "controls.consent", OPERATE, true, ConsentGive => ConsentGiven;
    /// Acknowledges alarms (ADR-0105).
    AlarmsAcknowledge = "alarms.acknowledge", OPERATE, true, AlarmAcknowledge => AlarmsAcknowledged;
    /// A program names itself and the sensors it would deliver (ADR-0214).
    ExternalRegisterProgram = "external.register", READ, false, ExternalRegister => ExternalRegistered;
    /// Values of the sensors the session's program registered (ADR-0214).
    /// Not audited: a program sends them every second, and they change no
    /// setting.
    ExternalPushValues = "external.push", READ, false, ExternalPush => ExternalPushed;
    /// The programs allowed, and the ones waiting (ADR-0214).
    ApiConsentsList = "api.consents.list", READ, false, Nothing => Consents;
    /// Allows a program waiting, refuses it, or takes an approval back
    /// (ADR-0214).
    ApiConsentsDecide = "api.consents.decide", OPERATE, true, ConsentDecide => ConsentDecided;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A method named twice would be two types answering one name.
    #[test]
    fn every_name_is_there_once() {
        let mut names: Vec<&str> = ALL.iter().map(|(name, _, _)| *name).collect();
        names.sort_unstable();
        let before = names.len();
        names.dedup();
        assert_eq!(names.len(), before);
    }

    /// No parameters are written as an empty object, as the service reads
    /// them.
    #[test]
    fn nothing_is_an_empty_object() {
        assert_eq!(
            serde_json::to_value(Nothing::default()).expect("json"),
            serde_json::json!({})
        );
    }
}
