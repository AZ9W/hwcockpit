// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

#![forbid(unsafe_code)]
// The functions of this crate say how they fail. Off for the workspace, where
// most fallible functions are the service's own plumbing; on here, where the
// types are what the service, the window and the command line all build on.
#![warn(clippy::missing_errors_doc)]
// No index or slice that can panic: the configuration is read and checked in
// the service as well (AGENTS.md, rule 5). `get`, iterators and checked splits
// instead. Turned on as a ratchet: a file that indexed on that day says so at
// its top with `#[expect]`, to be dropped when the file is next worked on.
// Tests may index; `clippy.toml` allows it there.
#![warn(clippy::indexing_slicing)]
//! Persisted configuration model of HardwareCockpit.
//!
//! **Only the model is an interface** (ADR-0204). The configuration's types
//! travel in the pipe protocol (`config.get`, `config.put` in `hwcockpit-ipc`)
//! and are read by others there; how a file is checked, migrated and stored
//! is not an interface and changes with the service.
//!
//! Responsible for loading, validating and migrating the configuration
//! (ADR-0008). The crate knows neither hardware nor runtime: it only describes
//! what is stored on disk and therefore stays platform neutral (ADR-0002,
//! ADR-0012).
//!
//! Layout and fields: `docs/02-architecture/data-model.md`.

// Private, and what they hold is used from the crate's root: one public path for
// each name. They used to be public as well, so that
// `hwcockpit_config::ControlConfig` and `hwcockpit_config::controls::ControlConfig`
// were the same type under two names.
mod controls;
mod conversion;
mod curves;
mod external;
mod floor;
mod profiles;
mod safety;
#[cfg(feature = "schema")]
mod schema;
mod security;
mod sensors;
mod validate;

use std::collections::BTreeMap;

#[cfg(feature = "schema")]
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub use controls::{Calibration, ControlConfig, ControlParams, FanRole, OnError, allowed_to_stand};
pub use conversion::Conversion;
pub use curves::{CurveDef, Hysteresis, MixOperation, Output, Point, SyncOffset};
pub use external::{
    ApiClient, DEFAULT_VALIDITY_S, EXTERNAL_PREFIX, ExternalKind, ExternalSensor, MAX_API_CLIENTS,
    MAX_EXTERNAL_ID, MAX_EXTERNAL_SENSORS, MAX_VALIDITY_S, MIN_VALIDITY_S, is_external_id,
};
pub use floor::{FloorChange, FloorTaken, standing_rank, takes_a_floor_away};
pub use profiles::{Mode, Profile};
pub use safety::{
    EMERGENCY_ENTER_MIN, EMERGENCY_EXIT_BELOW_MAX, EMERGENCY_EXIT_BELOW_MIN, EMERGENCY_HOLD_MAX,
    EmergencyThresholds, Safety,
};
pub use security::{MAX_OPERATORS, Security, is_sid};
pub use sensors::{CUSTOM_PREFIX, CustomSensor, SensorOffset, Sensors, is_custom};
pub use validate::{
    CLEAR_REQUEST, CONTROL_HOLD_S, CURVE_FALLS, CURVE_FLAT_ZERO, CURVE_STANDSTILL,
    CURVE_TOO_LOW_HOT, Heat, Issue, IssueCode, IssueParam, Level, MANUAL_ZERO, MAX_SLOT,
    OFFSET_ZERO_FLAT, OFFSET_ZERO_HOT, OFFSET_ZERO_MANUAL, PUMP_FLOOR, PathProblem, RUNNING_FLOOR,
    check, check_heat, check_places, check_temperatures, held_floor, path_problem, pump_floor,
    refused, running_floor, well_formed_id,
};
// The limits a file is checked against, public as they were before the
// module was made private.
pub use validate::{
    MAX_CELSIUS, MAX_CONTROL_HOLD_S, MAX_CONTROLS, MAX_CURVES, MAX_CUSTOM_SENSORS, MAX_DEADBAND,
    MAX_HOLD_S, MAX_HYSTERESIS, MAX_MIX_DEPTH, MAX_MIX_INPUTS, MAX_NAME, MAX_OFFSET_CELSIUS,
    MAX_OVERVIEW_SENSORS, MAX_POINTS, MAX_PROFILES, MAX_RPM, MAX_SENSOR_FACTOR, MAX_SENSOR_NAMES,
    MAX_SYNC_FACTOR, MAX_TABLE, MAX_WINDOW_S, MIN_CELSIUS, MIN_POINTS, MIN_STEP_PER_S,
    MIN_WINDOW_S,
};

/// Schema version written by this build.
///
/// **It stays at 1 until the first release, whatever the file format does**
/// (decided 2026-09-30). Not a principle, a fact: nothing is shipped, so there
/// is no `config.json` on anybody else's machine, and a version nobody's file
/// ever carried is a version nobody ever migrates past. Fields have been added
/// this way - `event_log`, `drives`, `networks` - and `step_up` and `step_down`
/// changed their unit without the number moving.
///
/// **From the first package on, every change to the file format bumps it**, and
/// each step gets a migration in `migrate` and a test with a fixture of the
/// version before it (ADR-0008). Adding a field and leaving the number alone
/// stops being possible then: `deny_unknown_fields` means the shipped build
/// cannot read the newer file although both call themselves 1.
///
/// What that day changes, and what has to be written down on it, is in
/// `docs/07-operations/release-process.md`.
pub const CURRENT_SCHEMA_VERSION: u32 = 1;

/// Identifier of the profile a fresh configuration starts with.
pub const DEFAULT_PROFILE: &str = "standard";

/// Length of one control cycle when the file does not say, in milliseconds
/// (NF-003).
pub const DEFAULT_CYCLE_MS: u32 = 1000;

/// Complete control configuration of one machine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Version of the file format, see [`CURRENT_SCHEMA_VERSION`].
    pub schema_version: u32,
    /// Counter that increases with every stored change.
    ///
    /// Clients send it along when writing; if it differs, the service rejects
    /// the change instead of overwriting someone else's (`ipc.md`).
    pub revision: u64,
    /// Settings that apply to the control loop as a whole.
    pub general: General,
    /// Sensors computed from other sensors (ADR-0022).
    ///
    /// Optional, like `log_level`: a file from before there were any simply
    /// does not have the section, and one without any does not write it.
    #[serde(default, skip_serializing_if = "Sensors::is_empty")]
    pub sensors: Sensors,
    /// What somebody has set about the safeguards (ADR-0142): the emergency
    /// rule's thresholds, for the machine and not for a profile.
    ///
    /// Optional in the same way. Changing it takes the right to manage
    /// (`ipc.md`, `config.put`).
    #[serde(default, skip_serializing_if = "Safety::is_empty")]
    pub safety: Safety,
    /// Who may operate besides the administrators (ADR-0006).
    ///
    /// Optional in the same way, and changing it takes the right to manage
    /// as well: a caller who may operate must not hand the right on.
    #[serde(default, skip_serializing_if = "Security::is_empty")]
    pub security: Security,
    /// The programs allowed to deliver sensors of their own (F-025,
    /// ADR-0214).
    ///
    /// Optional in the same way. Changed by whoever may operate, as
    /// `api.consents.decide` does: allowing a program is what operating the
    /// machine includes, and nothing a program delivers can reach the
    /// emergency rule (`security-model.md`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub api_clients: Vec<ApiClient>,
    /// Every curve, each naming the profile it belongs to (F-010 to F-016,
    /// ADR-0193), whether or not an output follows it.
    #[serde(default)]
    pub curves: Vec<CurveDef>,
    /// What is stored about each control, by control identifier (F-005).
    ///
    /// Shared across profiles: the minimum a fan needs to turn is a property
    /// of that fan, not of the mood somebody is in today.
    #[serde(default)]
    pub controls: BTreeMap<String, ControlConfig>,
    /// The profiles (F-042).
    #[serde(default)]
    pub profiles: Vec<Profile>,
    /// Which profile is in force.
    ///
    /// Optional, and absent means that nothing is being regulated - the state
    /// a machine is in before anybody has set anything up. It is not the same
    /// as a profile in which every control is on automatic, although the fans
    /// end up in the same place: one is a choice, the other is silence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_profile: Option<String>,
    /// The board the file was exported from, as its firmware names it
    /// (ADR-0228).
    ///
    /// Only in an exported file: the window writes it when it exports, from
    /// what the service keeps of this machine's board, and the service
    /// compares it with this machine's when the file is imported - a
    /// configuration from another board puts its curves on headers that may
    /// be wired to something else here, so the import asks first. The
    /// service never stores it in its own `config.json`; this machine's
    /// board is kept in `state\places.json` with the places of the devices.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub board: Option<Board>,
}

/// One device, and the place it keeps (ADR-0033; ADR-0035).
///
/// Windows numbers drives and network interfaces afresh whenever it
/// enumerates them, so the number it gives one today says nothing about
/// tomorrow: pull a drive out and the ones behind it move up; switch an
/// adapter off and on and it comes back with another number - Microsoft
/// says so itself. A curve that follows `storage/1` or `network/0` would
/// then follow another device without anybody touching it.
///
/// So the place is written down against the device that holds it, and the
/// device is recognised by a short digest - of a serial number for a drive,
/// of the interface GUID for a network card. A digest rather than the thing
/// itself: a serial number belongs on its owner's screen and not in a file
/// that travels with a bug report (`data-model.md`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Anchor {
    /// The place, which is the `<n>` of `storage/<n>` or `network/<n>`.
    pub slot: u32,
    /// The digest the device is recognised by, as `Drive::fingerprint` and
    /// `Interface::fingerprint` make it: sixteen lower-case hex characters.
    pub fingerprint: String,
}

/// A mainboard as its firmware names it: maker and product (ADR-0159;
/// ADR-0228).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Board {
    /// The maker; empty where the firmware names none.
    #[serde(default)]
    pub maker: String,
    /// The product; likewise.
    #[serde(default)]
    pub product: String,
}

impl Board {
    /// Whether the firmware names the board at all, rather than leaving the
    /// placeholder a board maker never filled in (ADR-0228: "a board whose
    /// firmware names it generically anchors nothing").
    ///
    /// Empty, or one of the placeholders firmware ships with - "To be filled
    /// by O.E.M.", "Default string", "System Product Name" and the like -
    /// is no name: two boards that both say it are not known to be the same
    /// board, and two that differ in it are not known to be different.
    #[must_use]
    pub fn named(&self) -> bool {
        named(&self.maker) && named(&self.product)
    }

    /// Whether two named boards are different ones. `false` where either
    /// names nothing ([`Board::named`]): a board without a name anchors
    /// nothing either way. Compared without regard to case or surrounding
    /// spaces, which firmware is not consistent about.
    #[must_use]
    pub fn differs_from(&self, other: &Board) -> bool {
        let same = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
        self.named()
            && other.named()
            && !(same(&self.maker, &other.maker) && same(&self.product, &other.product))
    }
}

/// Whether one of a board's names is a name, not a placeholder.
fn named(text: &str) -> bool {
    const PLACEHOLDERS: &[&str] = &[
        "to be filled by o.e.m.",
        "to be filled by oem",
        "default string",
        "system manufacturer",
        "system product name",
        "not applicable",
        "not specified",
        "none",
        "n/a",
        "o.e.m.",
        "oem",
        "base board product name",
        "type2 - board product name",
        "type2 - board vendor name",
    ];
    let text = text.trim();
    !text.is_empty()
        && !PLACEHOLDERS
            .iter()
            .any(|placeholder| text.eq_ignore_ascii_case(placeholder))
}

/// Which device holds which place, by class (ADR-0033; ADR-0035).
///
/// The service keeps these in `state\places.json`, not in the configuration
/// (ADR-0228). A configuration written before that held them in sections of the
/// same names; [`open_value`] takes them out of such a file and hands them over
/// in [`Opened::places`], so that the service can move them to where they live
/// now.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Places {
    /// The drives, by a digest of the serial number (ADR-0033).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drives: Vec<Anchor>,
    /// The network interfaces, by a digest of the interface GUID (ADR-0035).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub networks: Vec<Anchor>,
    /// The Intel graphics adapters, `gpu/intel/<n>`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gpu_intel: Vec<Anchor>,
    /// The NVIDIA cards, `gpu/nvidia/<n>` (ADR-0041). A list of its own: the
    /// vendors' places are separate runs of numbers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gpu_nvidia: Vec<Anchor>,
    /// The AMD cards, `gpu/amd/<n>` (ADR-0118).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gpu_amd: Vec<Anchor>,
}

impl Places {
    /// The sections a configuration from before ADR-0228 held these in, in
    /// the order of the fields.
    pub const SECTIONS: [&'static str; 5] =
        ["drives", "networks", "gpu_intel", "gpu_nvidia", "gpu_amd"];

    /// Whether no device holds a place.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.drives.is_empty()
            && self.networks.is_empty()
            && self.gpu_intel.is_empty()
            && self.gpu_nvidia.is_empty()
            && self.gpu_amd.is_empty()
    }
}

/// Takes the sections of the places out of a document from before ADR-0228,
/// where it has any (`Places::SECTIONS`).
fn places_taken_out(value: &mut serde_json::Value) -> Result<Option<Places>, ConfigError> {
    let Some(object) = value.as_object_mut() else {
        return Ok(None);
    };
    let mut taken = serde_json::Map::new();
    for section in Places::SECTIONS {
        if let Some(held) = object.remove(section) {
            taken.insert(section.to_owned(), held);
        }
    }
    if taken.is_empty() {
        return Ok(None);
    }
    let places: Places = serde_json::from_value(serde_json::Value::Object(taken))?;
    let issues = check_places(&places);
    if refused(&issues) {
        return Err(ConfigError::Invalid(issues));
    }
    Ok(Some(places))
}

/// Settings of the control loop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(deny_unknown_fields)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent switches of the configuration file, each a JSON boolean the \
              file and the schema name - not a state that an enumeration would describe"
)]
pub struct General {
    /// Length of one control cycle in milliseconds (NF-003: default 1000).
    pub cycle_ms: u32,
    /// Retention of the history buffer in minutes.
    pub history_minutes: u32,
    /// How much the service writes to its log file (ADR-0017).
    ///
    /// Absent is [`LogLevel::Warn`]: problems only, plus the audit of every
    /// write request, which the file takes in at any level. Changing it takes
    /// the right to manage (`ipc.md`, `config.put`): what the log holds, and
    /// how much of the disk it takes, is the administrator's decision
    /// (`security-model.md`, 3.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log_level: Option<LogLevel>,
    /// Whether the service also writes a few important events to the Windows
    /// application log (ADR-0030, ADR-0031).
    ///
    /// Off. On a private machine that log belongs to other people, and a fan
    /// controller has no business leaving entries there unasked; where a
    /// machine is watched by somebody whose tools read it, they switch it on.
    /// Changing it takes the right to manage, like the level above: what
    /// lands in a system-wide log is the administrator's decision.
    #[serde(default, skip_serializing_if = "is_off")]
    pub event_log: bool,
    /// Whether the service reads the board's embedded controller, on a board
    /// whose EC map it has (ADR-0181).
    ///
    /// Off. The EC is the firmware's, and HardwareCockpit reads it without the
    /// firmware's own lock, which is out of reach on Windows: an access of the
    /// firmware's in the same moment can read or write a wrong value. A risk
    /// a program cannot close is taken by whoever owns the machine, not by
    /// default. Changing it takes the right to manage (ADR-0142), as it
    /// changes what the service does to the hardware. On a board without a
    /// map it changes nothing.
    #[serde(default, skip_serializing_if = "is_off")]
    pub embedded_controller: bool,
    /// Whether the service reads the power table of the processor's system
    /// management unit, on an AMD processor whose table layout it knows
    /// (ADR-0183).
    ///
    /// Off. Reading the table is sending: every reading asks the SMU to copy
    /// it, through a mailbox other processes use as well. HardwareCockpit takes the
    /// shared lock and sends only the fixed commands that ask for the table;
    /// a program that does not take the lock can have its own command run
    /// with HardwareCockpit's arguments, or the other way round. A risk a program
    /// cannot close is taken by whoever owns the machine, not by default.
    /// Changing it takes the right to manage (ADR-0142), as it changes what
    /// the service does to the hardware. On any other processor it changes
    /// nothing.
    #[serde(default, skip_serializing_if = "is_off")]
    pub smu_table: bool,
    /// Whether the service reads the fans of an ASUS notebook through the
    /// firmware's status query, on a model whose firmware tables were not read
    /// (ADR-0185). A listed model is read without it.
    ///
    /// Off. On a firmware nobody has read, the same status query that reads a
    /// fan's speed can, for other IDs, set a value or hand the call to the
    /// firmware's system management mode, as it does on the one model read;
    /// HardwareCockpit asks only fixed fan IDs, but what this firmware does with them
    /// nobody has checked. A risk a program cannot close is taken by whoever
    /// owns the machine, not by default. Changing it takes the right to manage
    /// (ADR-0142), as it changes what the service asks of the firmware. On a
    /// listed model and on any other machine it changes nothing.
    #[serde(default, skip_serializing_if = "is_off")]
    pub asus_firmware_fans: bool,
}

/// Whether a flag is off, for `skip_serializing_if`: what nobody switched on
/// stays out of the file, and a file written by an older build is unchanged
/// by a newer one that only reads it.
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if hands the field by reference"
)]
fn is_off(flag: &bool) -> bool {
    !*flag
}

impl Default for General {
    fn default() -> Self {
        Self {
            cycle_ms: DEFAULT_CYCLE_MS,
            history_minutes: 60,
            log_level: None,
            event_log: false,
            embedded_controller: false,
            smu_table: false,
            asus_firmware_fans: false,
        }
    }
}

/// How much the service writes to its log file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    /// Errors only.
    Error,
    /// Warnings and errors - the default.
    #[default]
    Warn,
    /// Also what the service does: configurations taken on, duties that
    /// changed and why, controls handed back, clients coming and going.
    Info,
    /// Also every cycle - its readings, its duties, how long it took - every
    /// write to a control, every request and every calibration step. For
    /// finding a fault, not for every day: several lines a second.
    Debug,
}

impl LogLevel {
    /// The directive `tracing` understands.
    pub fn directive(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
        }
    }
}

impl Default for Config {
    /// A configuration that regulates nothing, with somewhere to put the first
    /// curve.
    ///
    /// The empty profile is deliberate: a machine that has just been installed
    /// leaves every fan to its board, and the first thing anybody does in the
    /// interface needs a profile to be assigned in.
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            revision: 0,
            general: General::default(),
            sensors: Sensors::default(),
            curves: Vec::new(),
            controls: BTreeMap::new(),
            board: None,
            safety: Safety::default(),
            security: Security::default(),
            api_clients: Vec::new(),
            profiles: vec![Profile {
                id: DEFAULT_PROFILE.to_owned(),
                name: "Standard".to_owned(),
                assignments: BTreeMap::new(),
            }],
            active_profile: Some(DEFAULT_PROFILE.to_owned()),
        }
    }
}

impl Config {
    /// The curve of that identifier, if there is one.
    pub fn curve(&self, id: &str) -> Option<&CurveDef> {
        self.curves.iter().find(|curve| curve.id() == id)
    }

    /// The curves of one profile, in the order of the file (ADR-0193).
    pub fn curves_of<'a>(&'a self, profile: &'a str) -> impl Iterator<Item = &'a CurveDef> + 'a {
        self.curves
            .iter()
            .filter(move |curve| curve.belongs_to(profile))
    }

    /// The custom sensor of that identifier, if there is one.
    pub fn custom_sensor(&self, id: &str) -> Option<&CustomSensor> {
        self.sensors.custom.iter().find(|sensor| sensor.id() == id)
    }

    /// The profile in force, if one is.
    pub fn active(&self) -> Option<&Profile> {
        let active = self.active_profile.as_deref()?;
        self.profiles.iter().find(|profile| profile.id == active)
    }
}

/// Error while loading or validating a configuration.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// The file is not valid JSON or does not match the model.
    #[error("configuration cannot be read: {0}")]
    Malformed(#[from] serde_json::Error),
    /// The file was written by a newer build.
    ///
    /// Rejected on purpose instead of guessing fields; the user can restore a
    /// backup (ADR-0008).
    #[error("configuration has version {found}, at most {supported} is supported")]
    TooNew {
        /// Version found in the file.
        found: u32,
        /// Highest version this build can read.
        supported: u32,
    },
    /// The configuration is well formed but unusable.
    ///
    /// Carries every problem rather than the first, because somebody
    /// correcting a file wants the whole list (`ipc.md`, `validation_failed`).
    #[error("configuration is invalid: {}", summarise(.0))]
    Invalid(Vec<Issue>),
}

/// The issues on one line, for a log or an error message.
fn summarise(issues: &[Issue]) -> String {
    issues
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; ")
}

/// Reads a configuration from JSON, migrates it and validates its contents.
///
/// A file whose curves name no profile, or that holds an output at a fixed
/// duty without a curve, is converted on the way (ADR-0193);
/// [`open_json`] says whether it was.
///
/// # Errors
///
/// [`ConfigError::Malformed`] when the text is not JSON or does not fit the
/// model, [`ConfigError::TooNew`] for a schema version this build does not
/// know, and [`ConfigError::Invalid`] when a migration fails or the check
/// refuses what it found - warnings alone do not.
///
/// # Examples
///
/// ```
/// use hwcockpit_config::{Config, from_json, to_json};
///
/// let text = to_json(&Config::default())?;
/// assert_eq!(from_json(&text)?, Config::default());
/// assert!(from_json("{ not json").is_err());
/// # Ok::<(), hwcockpit_config::ConfigError>(())
/// ```
pub fn from_json(text: &str) -> Result<Config, ConfigError> {
    from_value(serde_json::from_str(text)?)
}

/// The same for a document that has already been parsed - one that arrived
/// over the protocol to be imported (ADR-0023), say.
///
/// # Errors
///
/// As [`from_json`], except that the text was already JSON.
pub fn from_value(value: serde_json::Value) -> Result<Config, ConfigError> {
    open_value(value).map(|opened| opened.config)
}

/// A configuration as it was read, and whether reading it converted it.
#[derive(Debug, Clone, PartialEq)]
pub struct Opened {
    /// The configuration, converted where it had to be, and checked.
    pub config: Config,
    /// What the conversion of ADR-0193 did, where the file's curves named no
    /// profile; `None` for a file that was in shape already.
    ///
    /// The service writes a converted file back once, so that the next start
    /// reads it as it is (`serve` in `crates/hwcockpitd/src/main.rs`).
    pub converted: Option<Conversion>,
    /// The places of the devices a file from before ADR-0228 held, taken
    /// out of it and checked as they were checked in it; `None` for a file
    /// that holds none.
    ///
    /// The service keeps them in `state\places.json` now (ADR-0228), moves
    /// these there where it holds none yet, and writes the file back once
    /// without them, as it writes a converted file back.
    pub places: Option<Places>,
    /// The version of the format the file was written in, where it was an
    /// older one than this build writes and was migrated on reading
    /// (ADR-0008); `None` for a file of the current format.
    ///
    /// Before the file is written back in the new format, the service keeps
    /// it as it was, as `config.v<N>.json` (ADR-0231): the way back for an
    /// older version that cannot read the new one.
    pub migrated_from: Option<u32>,
}

/// [`from_json`], saying whether the file was converted.
///
/// # Errors
///
/// As [`from_json`].
pub fn open_json(text: &str) -> Result<Opened, ConfigError> {
    open_value(serde_json::from_str(text)?)
}

/// [`from_value`], saying whether the document was converted.
///
/// The order is migrated, read, converted, checked: a file from before curves
/// belonged to a profile is brought into that shape before the check holds it to it
/// (ADR-0193; `crates/hwcockpit-config/src/conversion.rs`).
///
/// # Errors
///
/// As [`from_value`].
pub fn open_value(mut value: serde_json::Value) -> Result<Opened, ConfigError> {
    let version = value
        .get("schema_version")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    let version = u32::try_from(version).unwrap_or(u32::MAX);

    if version > CURRENT_SCHEMA_VERSION {
        return Err(ConfigError::TooNew {
            found: version,
            supported: CURRENT_SCHEMA_VERSION,
        });
    }
    migrate(&mut value, version)?;
    let migrated_from = (version < CURRENT_SCHEMA_VERSION).then_some(version);
    // Before the model reads it, which knows no such sections any more and
    // would refuse the file for them (`deny_unknown_fields`, ADR-0228).
    let places = places_taken_out(&mut value)?;

    let mut config: Config = serde_json::from_value(value)?;
    // Converted only within the limits: the conversion puts a curve into every
    // profile that reaches it, and twenty thousand curves in fifty thousand
    // profiles were a billion copies before the check that refuses them had
    // run. Past a limit the check refuses the file for it either way.
    let converted = if validate::past_a_limit(&config) {
        None
    } else {
        conversion::convert(&mut config)
    };
    let issues = check(&config);
    // Refused, not merely remarked upon. This asked `!issues.is_empty()` and so
    // turned every warning into a reason to reject the whole file - while
    // `commit` stores those same warnings on purpose (`accept_warnings`) and
    // `amend` accepts them always (ADR-0039). A dangerous curve, accepted once
    // by the person whose fans they are, therefore made `config.json` unreadable
    // at the next start: the service came up on defaults, the hardware safe and
    // the configuration gone. `refused` exists for exactly this question, and
    // its own doc comment says why - "an empty report and a report of warnings
    // are both fit to store".
    if refused(&issues) {
        return Err(ConfigError::Invalid(issues));
    }
    Ok(Opened {
        config,
        converted,
        places,
        migrated_from,
    })
}

/// Writes a configuration as indented JSON.
///
/// Indented, but not to the last bracket: a point is written as `[60.0, 45.0]`
/// on one line. The file is meant to be opened and read by a person
/// (`data-model.md`, section 7), and a curve with thirty points would
/// otherwise be ninety lines of single numbers.
///
/// # Errors
///
/// [`ConfigError::Malformed`] if a value cannot be written as JSON, which a
/// configuration built from this model does not contain.
pub fn to_json(config: &Config) -> Result<String, ConfigError> {
    let mut out = Vec::new();
    let mut writer = serde_json::Serializer::with_formatter(&mut out, Readable::new());
    config.serialize(&mut writer)?;
    text_of(out)
}

/// The bytes `serde_json` wrote, as the text they are.
///
/// `serde_json` writes UTF-8 and escapes everything that is not, so the error
/// is not expected. Should it come all the same, it is the error the doc
/// comment of [`to_json`] names and not an empty text: an empty `config.json`
/// would be set aside as unreadable at the next start.
fn text_of(bytes: Vec<u8>) -> Result<String, ConfigError> {
    String::from_utf8(bytes)
        .map_err(|error| ConfigError::Malformed(serde::ser::Error::custom(error)))
}

/// Indented JSON, except that an array inside an array stays on one line.
///
/// The nesting is the whole rule: the only arrays this model puts inside
/// arrays are the points of a graph curve, and those are pairs. Everything
/// else - the list of curves, the list of profiles - keeps the ordinary
/// indentation.
struct Readable {
    inner: serde_json::ser::PrettyFormatter<'static>,
    /// How many arrays are open around the value being written.
    depth: usize,
}

impl Readable {
    fn new() -> Self {
        Self {
            inner: serde_json::ser::PrettyFormatter::new(),
            depth: 0,
        }
    }

    /// Whether what is being written now is inside an array inside an array.
    fn inline(&self) -> bool {
        self.depth > 1
    }
}

impl serde_json::ser::Formatter for Readable {
    fn begin_array<W>(&mut self, writer: &mut W) -> std::io::Result<()>
    where
        W: ?Sized + std::io::Write,
    {
        self.depth += 1;
        if self.inline() {
            writer.write_all(b"[")
        } else {
            self.inner.begin_array(writer)
        }
    }

    fn end_array<W>(&mut self, writer: &mut W) -> std::io::Result<()>
    where
        W: ?Sized + std::io::Write,
    {
        let inline = self.inline();
        self.depth -= 1;
        if inline {
            writer.write_all(b"]")
        } else {
            self.inner.end_array(writer)
        }
    }

    fn begin_array_value<W>(&mut self, writer: &mut W, first: bool) -> std::io::Result<()>
    where
        W: ?Sized + std::io::Write,
    {
        if self.inline() {
            if first {
                Ok(())
            } else {
                writer.write_all(b", ")
            }
        } else {
            self.inner.begin_array_value(writer, first)
        }
    }

    fn end_array_value<W>(&mut self, writer: &mut W) -> std::io::Result<()>
    where
        W: ?Sized + std::io::Write,
    {
        if self.inline() {
            Ok(())
        } else {
            self.inner.end_array_value(writer)
        }
    }

    fn begin_object<W>(&mut self, writer: &mut W) -> std::io::Result<()>
    where
        W: ?Sized + std::io::Write,
    {
        self.inner.begin_object(writer)
    }

    fn end_object<W>(&mut self, writer: &mut W) -> std::io::Result<()>
    where
        W: ?Sized + std::io::Write,
    {
        self.inner.end_object(writer)
    }

    fn begin_object_key<W>(&mut self, writer: &mut W, first: bool) -> std::io::Result<()>
    where
        W: ?Sized + std::io::Write,
    {
        self.inner.begin_object_key(writer, first)
    }

    fn begin_object_value<W>(&mut self, writer: &mut W) -> std::io::Result<()>
    where
        W: ?Sized + std::io::Write,
    {
        self.inner.begin_object_value(writer)
    }

    fn end_object_value<W>(&mut self, writer: &mut W) -> std::io::Result<()>
    where
        W: ?Sized + std::io::Write,
    {
        self.inner.end_object_value(writer)
    }
}

/// Lifts a document step by step to [`CURRENT_SCHEMA_VERSION`].
///
/// Only version 1 exists so far; every future step gets its own arm and a test
/// with a fixture of the older format.
fn migrate(_value: &mut serde_json::Value, from: u32) -> Result<(), ConfigError> {
    match from {
        0 => Err(ConfigError::Invalid(vec![Issue::deny(
            "schema_version",
            IssueCode::VersionMissing,
            "the file does not say which version it is",
        )])),
        1 => Ok(()),
        other => Err(ConfigError::TooNew {
            found: other,
            supported: CURRENT_SCHEMA_VERSION,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A configuration with one graph curve on one control.
    fn a_configuration() -> Config {
        let mut config = Config::default();
        config.curves.push(CurveDef::Graph {
            id: "cpu-graph".to_owned(),
            name: "CPU".to_owned(),
            profile: "standard".to_owned(),
            sensor: "lpc/nct6798d/temp/1".to_owned(),
            points: vec![
                Point {
                    celsius: 30.0,
                    percent: 20.0,
                },
                Point {
                    celsius: 80.0,
                    percent: 100.0,
                },
            ],
            hysteresis: Hysteresis {
                celsius: 2.0,
                ignore_at_limits: true,
            },
            output: Output::Percent,
        });
        config.profiles[0].assignments.insert(
            "lpc/nct6798d/control/2".to_owned(),
            Mode::Curve {
                curve: "cpu-graph".to_owned(),
            },
        );
        config
    }

    /// A file somebody opens in an editor. The points are the reason.
    #[test]
    fn a_point_is_written_on_one_line() {
        let text = to_json(&a_configuration()).unwrap();
        assert!(text.contains("[30.0, 20.0]"), "{text}");
        // And the rest is still indented, one curve per block.
        assert!(text.contains("\n  \"curves\": [\n"), "{text}");
    }

    /// Bytes that are not UTF-8 are the error `to_json` promises, not an empty
    /// text a save would write as the configuration.
    #[test]
    fn bytes_that_are_not_text_are_an_error_and_not_an_empty_file() {
        assert!(matches!(
            text_of(vec![b'{', 0xFF, b'}']),
            Err(ConfigError::Malformed(_))
        ));
        assert_eq!(text_of(b"{}".to_vec()).unwrap(), "{}");
    }

    #[test]
    fn a_machine_whose_drives_were_never_anchored_writes_no_such_section() {
        let text = to_json(&Config::default()).unwrap();
        assert!(!text.contains("drives"), "{text}");
    }

    #[test]
    fn an_anchored_drive_survives_a_round_trip_and_is_checked() {
        let mut places = Places::default();
        places.drives.push(Anchor {
            slot: 0,
            fingerprint: "a1b2c3d4e5f60718".to_owned(),
        });
        let text = serde_json::to_string(&places).unwrap();
        assert_eq!(serde_json::from_str::<Places>(&text).unwrap(), places);
        assert!(
            check_places(&places).is_empty(),
            "{:?}",
            check_places(&places)
        );

        // Two drives in one place, one drive in two, and a digest that was
        // not made by the service: each of them loses a curve its drive.
        let mut twice = places.clone();
        twice.drives.push(Anchor {
            slot: 0,
            fingerprint: "0718a1b2c3d4e5f6".to_owned(),
        });
        assert_eq!(check_places(&twice).len(), 1, "{:?}", check_places(&twice));

        let mut same = places.clone();
        same.drives.push(Anchor {
            slot: 1,
            fingerprint: "a1b2c3d4e5f60718".to_owned(),
        });
        assert_eq!(check_places(&same).len(), 1, "{:?}", check_places(&same));

        let mut odd = places;
        odd.drives[0].fingerprint = "A1B2C3D4E5F60718".to_owned();
        assert_eq!(check_places(&odd).len(), 1, "{:?}", check_places(&odd));
    }

    /// A place no machine reaches is refused - the service would make a list
    /// that long of it at every start - and the graphics hold their places
    /// under the same rules as drives and interfaces, which until now nothing
    /// checked.
    #[test]
    fn every_class_of_places_is_checked_and_bounded() {
        let mark = |at: u32| Anchor {
            slot: at,
            fingerprint: "a1b2c3d4e5f60718".to_owned(),
        };

        let mut far = Places::default();
        far.drives.push(mark(u32::MAX));
        let issues = check_places(&far);
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(issues[0].path, "drives[0].slot");

        let mut furthest = Places::default();
        furthest.networks.push(mark(MAX_SLOT));
        assert_eq!(check_places(&furthest), Vec::new());

        let mut graphics = Places::default();
        graphics.gpu_intel.push(mark(0));
        graphics.gpu_intel.push(mark(0));
        graphics.gpu_nvidia.push(Anchor {
            slot: 0,
            fingerprint: "not a digest".to_owned(),
        });
        graphics.gpu_amd.push(mark(u32::MAX));
        let issues = check_places(&graphics);
        let paths: Vec<&str> = issues.iter().map(|issue| issue.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "gpu_intel[1].slot",
                "gpu_intel[1].fingerprint",
                "gpu_nvidia[0].fingerprint",
                "gpu_amd[0].slot"
            ],
            "{issues:?}"
        );
    }

    /// A configuration from before ADR-0228 holds the places in sections of its
    /// own. They are taken out before the model reads the file - which knows no
    /// such sections and would refuse it - and handed over, so the service can
    /// move them to `state\places.json`.
    #[test]
    fn the_places_of_a_file_from_before_are_taken_out_and_handed_over() {
        let mut value = serde_json::to_value(a_configuration()).unwrap();
        value["drives"] = serde_json::json!([{ "slot": 0, "fingerprint": "a1b2c3d4e5f60718" }]);
        value["gpu_nvidia"] = serde_json::json!([{ "slot": 1, "fingerprint": "0718a1b2c3d4e5f6" }]);

        let opened = open_value(value).expect("a file from before is read");
        let places = opened.places.expect("its places are handed over");
        assert_eq!(places.drives[0].fingerprint, "a1b2c3d4e5f60718");
        assert_eq!(places.gpu_nvidia[0].slot, 1);
        assert_eq!(places.networks, [] as [Anchor; 0]);
        assert_eq!(opened.config, a_configuration());

        // As before, places that give two drives one place refuse the file.
        let mut value = serde_json::to_value(a_configuration()).unwrap();
        value["drives"] = serde_json::json!([
            { "slot": 0, "fingerprint": "a1b2c3d4e5f60718" },
            { "slot": 0, "fingerprint": "0718a1b2c3d4e5f6" }
        ]);
        assert!(matches!(open_value(value), Err(ConfigError::Invalid(_))));

        // A file of today has none, and says so.
        let today = open_json(&to_json(&a_configuration()).unwrap()).unwrap();
        assert_eq!(today.places, None);
        assert_eq!(today.migrated_from, None);
    }

    /// The board an exported file names is read and written; a board whose
    /// firmware names nothing, or only a placeholder, anchors nothing.
    #[test]
    fn a_board_is_compared_only_where_both_are_named() {
        let board = |maker: &str, product: &str| Board {
            maker: maker.to_owned(),
            product: product.to_owned(),
        };
        let here = board("Gigabyte Technology Co., Ltd.", "B550I AORUS PRO AX");
        assert!(here.named());
        assert!(!here.differs_from(&board(
            "GIGABYTE TECHNOLOGY CO., LTD. ",
            "b550i aorus pro ax"
        )));
        assert!(here.differs_from(&board("ASUSTeK COMPUTER INC.", "P8Z77-I DELUXE")));
        assert!(!here.differs_from(&board("To be filled by O.E.M.", "To be filled by O.E.M.")));
        assert!(!here.differs_from(&board("", "")));
        assert!(!board("Default string", "Default string").named());

        let mut exported = a_configuration();
        exported.board = Some(here.clone());
        let read = from_json(&to_json(&exported).unwrap()).unwrap();
        assert_eq!(read.board, Some(here));
        assert!(!to_json(&a_configuration()).unwrap().contains("\"board\""));
    }

    /// A band nothing leaves freezes the curve at its first answer.
    #[test]
    fn a_hysteresis_beyond_its_bound_is_refused() {
        for (celsius, refused) in [
            (0.0, false),
            (MAX_HYSTERESIS, false),
            (MAX_HYSTERESIS + 1.0, true),
            (1000.0, true),
            (-1.0, true),
            (f32::NAN, true),
        ] {
            let mut config = a_configuration();
            let Some(CurveDef::Graph { hysteresis, .. }) = config.curves.first_mut() else {
                panic!("the configuration has a graph curve first");
            };
            hysteresis.celsius = celsius;
            let issues = check(&config);
            assert_eq!(!issues.is_empty(), refused, "{celsius}: {issues:?}");
            if refused {
                assert_eq!(issues[0].path, "curves[0].hysteresis.celsius");
            }
        }
    }

    /// A configuration with one control whose ramps both are `step`.
    fn ramped(step: Option<f32>) -> Config {
        let mut config = Config::default();
        config.controls.insert(
            "lpc/x/control/1".to_owned(),
            ControlConfig {
                params: ControlParams {
                    step_up: step,
                    step_down: step,
                    ..ControlParams::default()
                },
                ..ControlConfig::default()
            },
        );
        config
    }

    /// A step limit of nought is a fan that never moves that way; no limit is
    /// written by leaving it out. Above nought and below the floor of half a
    /// percent a second is asked about, not refused (decided 2026-10-09,
    /// ADR-0039).
    #[test]
    fn a_step_limit_of_nought_is_refused() {
        for (step, denied, warned) in [
            (Some(0.0), true, false),
            (Some(-1.0), true, false),
            (Some(f32::NAN), true, false),
            (Some(0.1), false, true),
            (Some(0.49), false, true),
            (Some(MIN_STEP_PER_S), false, false),
            (Some(100.0), false, false),
            (Some(100.5), true, false),
            (None, false, false),
        ] {
            let issues = check(&ramped(step));
            let expected = if denied || warned { 2 } else { 0 };
            assert_eq!(issues.len(), expected, "{step:?}: {issues:?}");
            assert_eq!(refused(&issues), denied, "{step:?}: {issues:?}");
            for issue in &issues {
                assert_eq!(
                    issue.level,
                    if denied { Level::Deny } else { Level::Warn },
                    "{step:?}: {issue:?}"
                );
            }
        }
    }

    /// A hold time is nought to five minutes, and absent is the default
    /// (ADR-0205).
    #[test]
    fn a_hold_time_is_held_to_five_minutes() {
        for (hold, denied) in [
            (None, false),
            (Some(0.0), false),
            (Some(CONTROL_HOLD_S), false),
            (Some(MAX_CONTROL_HOLD_S), false),
            (Some(MAX_CONTROL_HOLD_S + 1.0), true),
            (Some(-1.0), true),
            (Some(f32::NAN), true),
        ] {
            let mut config = Config::default();
            config.controls.insert(
                "lpc/x/control/1".to_owned(),
                ControlConfig {
                    params: ControlParams {
                        hold_s: hold,
                        ..ControlParams::default()
                    },
                    ..ControlConfig::default()
                },
            );
            let issues = check(&config);
            assert_eq!(refused(&issues), denied, "{hold:?}: {issues:?}");
            if denied {
                assert_eq!(issues[0].path, "controls[lpc/x/control/1].params.hold_s");
            }
        }
    }

    /// Below the floor says the floor, so that the window can tell its person
    /// what the service runs instead.
    #[test]
    fn a_step_below_the_floor_is_out_of_range_with_its_floor() {
        let issues = check(&ramped(Some(0.49)));
        assert_eq!(issues.len(), 2, "{issues:?}");
        let paths: Vec<&str> = issues.iter().map(|issue| issue.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "controls[lpc/x/control/1].params.step_up",
                "controls[lpc/x/control/1].params.step_down"
            ]
        );
        for issue in &issues {
            assert_eq!(issue.code.as_deref(), Some(IssueCode::OutOfRange.as_str()));
            assert_eq!(issue.params["min"], IssueParam::from(MIN_STEP_PER_S));
            assert_eq!(issue.params["max"], IssueParam::from(100.0_f32));
            assert_eq!(issue.params["found"], IssueParam::from(0.49_f32));
            assert_eq!(issue.params["unit"], IssueParam::from("percent_per_second"));
        }
    }

    /// A file written before the floor, with a ramp of 0.1 per second, still
    /// loads: a file that was valid yesterday has to load today (ADR-0039).
    #[test]
    fn a_file_with_a_ramp_below_the_floor_still_loads() {
        let text = r#"{
          "schema_version": 1, "revision": 3,
          "general": { "cycle_ms": 1000, "history_minutes": 60 },
          "controls": {
            "lpc/x/control/1": { "params": { "step_up": 0.1, "step_down": 0.1 } }
          }
        }"#;
        let config = from_json(text).unwrap();
        let params = &config.controls["lpc/x/control/1"].params;
        assert_eq!(params.step_up, Some(0.1));
        assert_eq!(params.step_down, Some(0.1));
    }

    #[test]
    fn default_survives_a_round_trip() {
        let config = Config::default();
        let text = to_json(&config).unwrap();
        assert_eq!(from_json(&text).unwrap(), config);
    }

    /// Absent unless somebody chose one, and then in the words the data
    /// model uses.
    #[test]
    fn a_log_level_is_written_only_when_chosen() {
        let mut config = Config::default();
        assert!(!to_json(&config).unwrap().contains("log_level"));

        config.general.log_level = Some(LogLevel::Debug);
        let text = to_json(&config).unwrap();
        assert!(text.contains("\"log_level\": \"debug\""), "{text}");
        assert_eq!(from_json(&text).unwrap(), config);
    }

    /// Absent until somebody chooses; an empty choice is kept as one
    /// (ADR-0159).
    #[test]
    fn the_overview_s_choice_and_names_are_written_only_when_given() {
        let mut config = Config::default();
        let text = to_json(&config).unwrap();
        assert!(
            !text.contains("overview") && !text.contains("names"),
            "{text}"
        );

        config.sensors.overview = Some(Vec::new());
        let text = to_json(&config).unwrap();
        assert!(text.contains("\"overview\": []"), "{text}");
        assert_eq!(from_json(&text).unwrap(), config);

        config.sensors.overview = Some(vec!["lpc/nct6779d/temp/1".to_owned()]);
        config
            .sensors
            .names
            .insert("lpc/nct6779d/temp/1".to_owned(), "Gehäuse".to_owned());
        let text = to_json(&config).unwrap();
        assert_eq!(from_json(&text).unwrap(), config);
    }

    #[test]
    fn curves_and_profiles_survive_a_round_trip() {
        let config = a_configuration();
        let text = to_json(&config).unwrap();
        assert_eq!(from_json(&text).unwrap(), config);
    }

    /// The shape in `data-model.md` is what a person edits by hand, so it is
    /// what this crate has to read - points as pairs, the kind in `type`.
    #[test]
    fn the_documented_shape_is_read() {
        let text = r#"{
          "schema_version": 1, "revision": 17,
          "general": { "cycle_ms": 1000, "history_minutes": 60 },
          "sensors": {
            "custom": [
              { "id": "custom/cpu-avg", "name": "CPU, gemittelt", "type": "time_average",
                "sensor": "cpu/0/temp/package", "window_s": 10 }
            ]
          },
          "curves": [
            { "id": "cpu-graph", "name": "CPU", "type": "graph",
              "sensor": "custom/cpu-avg",
              "points": [[30, 20], [60, 45], [80, 100]],
              "hysteresis": { "celsius": 2, "ignore_at_limits": true } }
          ],
          "controls": {
            "lpc/nct6798d/control/2": {
              "name": "CPU fan",
              "paired_sensor": "lpc/nct6798d/fan/2",
              "role": "cpu",
              "params": { "step_up": 8, "step_down": 4, "start": 30, "stop": 20,
                          "offset": 0, "minimum": 25 } }
          },
          "profiles": [
            { "id": "standard", "name": "Standard",
              "assignments": { "lpc/nct6798d/control/2": { "mode": "curve", "curve": "cpu-graph" } } }
          ],
          "active_profile": "standard"
        }"#;
        let config = from_json(text).unwrap();
        assert_eq!(config.revision, 17);
        assert!(config.custom_sensor("custom/cpu-avg").is_some());
        assert_eq!(
            config.controls["lpc/nct6798d/control/2"].role,
            Some(FanRole::Cpu)
        );
        let Some(CurveDef::Graph { points, .. }) = config.curve("cpu-graph") else {
            panic!("the graph curve should be there");
        };
        assert_eq!(points[1].celsius, 60.0);
        assert_eq!(points[1].percent, 45.0);
        assert_eq!(
            config.active().unwrap().assignments["lpc/nct6798d/control/2"],
            Mode::Curve {
                curve: "cpu-graph".to_owned()
            }
        );
    }

    /// The shape these two are written in, as a person would meet it.
    #[test]
    fn a_trigger_and_a_sync_are_read_as_documented() {
        let text = r#"{
          "schema_version": 1, "revision": 2,
          "general": { "cycle_ms": 1000, "history_minutes": 60 },
          "curves": [
            { "id": "cpu-trigger", "name": "CPU", "type": "trigger",
              "sensor": "cpu/0/temp/package",
              "idle_celsius": 45, "load_celsius": 65,
              "idle_percent": 25, "load_percent": 80, "hold_s": 20 },
            { "id": "second-fan", "name": "Zweiter", "type": "sync",
              "control": "lpc/nct6798d/control/2",
              "offset": { "kind": "proportional", "factor": 0.9 } }
          ]
        }"#;
        let config = from_json(text).unwrap();

        let Some(CurveDef::Trigger {
            load_celsius,
            hold_s,
            ..
        }) = config.curve("cpu-trigger")
        else {
            panic!("the trigger should be there");
        };
        assert_eq!(*load_celsius, 65.0);
        assert_eq!(*hold_s, 20.0);

        let Some(CurveDef::Sync {
            control, offset, ..
        }) = config.curve("second-fan")
        else {
            panic!("the sync curve should be there");
        };
        assert_eq!(control, "lpc/nct6798d/control/2");
        assert_eq!(*offset, SyncOffset::Proportional { factor: 0.9 });
    }

    /// The shape an auto curve is written in (F-016).
    #[test]
    fn an_auto_curve_is_read_as_documented() {
        let text = r#"{
          "schema_version": 1, "revision": 3,
          "general": { "cycle_ms": 1000, "history_minutes": 60 },
          "curves": [
            { "id": "wasser", "name": "Wasser", "type": "auto",
              "sensor": "ext/wasser-bruecke/wasser-ein",
              "target_celsius": 35, "deadband": 1.5, "step_per_s": 2,
              "min_percent": 30, "max_percent": 90 }
          ]
        }"#;
        let config = from_json(text).unwrap();
        let Some(CurveDef::Auto {
            target_celsius,
            deadband,
            step_per_s,
            max_percent,
            ..
        }) = config.curve("wasser")
        else {
            panic!("the auto curve should be there");
        };
        assert_eq!(*target_celsius, 35.0);
        assert_eq!(*deadband, 1.5);
        assert_eq!(*step_per_s, 2.0);
        assert_eq!(*max_percent, 90.0);
    }

    /// A step of nought is a curve that decides once and never moves again -
    /// a curve that looks alive and is not.
    #[test]
    fn an_auto_curve_that_cannot_move_is_rejected() {
        let mut config = Config::default();
        config.curves.push(CurveDef::Auto {
            id: "a".to_owned(),
            name: "A".to_owned(),
            profile: "standard".to_owned(),
            sensor: "ext/wasser-bruecke/wasser-ein".to_owned(),
            target_celsius: 35.0,
            deadband: 1.0,
            step_per_s: 0.0,
            min_percent: 30.0,
            max_percent: 90.0,
            output: Output::Percent,
        });
        let issues = check(&config);
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(issues[0].path, "curves[0].step_per_s");
    }

    /// A graph curve with the points somebody drew on 2026-09-24.
    fn shaped(points: &[(f32, f32)]) -> Config {
        let mut config = Config::default();
        config.curves.push(CurveDef::Graph {
            id: "cpu".to_owned(),
            name: "CPU".to_owned(),
            profile: "standard".to_owned(),
            sensor: "lpc/nct6798d/temp/1".to_owned(),
            points: points
                .iter()
                .map(|(celsius, percent)| Point {
                    celsius: *celsius,
                    percent: *percent,
                })
                .collect(),
            hysteresis: Hysteresis::default(),
            output: Output::Percent,
        });
        config
    }

    /// The curve that started ADR-0039: it falls above 75 °C.
    ///
    /// Well formed in every way that was checked before - the points are in
    /// range, none shares a temperature with another - and it says that the
    /// hotter the processor gets, the slower the fan should turn.
    #[test]
    fn a_curve_that_falls_as_it_gets_hotter_is_warned_about() {
        let config = shaped(&[
            (30.0, 20.0),
            (45.0, 25.0),
            (62.0, 38.0),
            (75.0, 62.0),
            (87.0, 43.0),
        ]);

        let issues = check(&config);

        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(issues[0].path, "curves[0].points");
        assert_eq!(
            issues[0].code.as_deref(),
            Some(CURVE_FALLS),
            "the interface reads the code, never the English sentence"
        );
        assert!(issues[0].message.contains("falls as it gets hotter"));
        assert!(
            !issues[0].denies(),
            "it is storable, once somebody has read it"
        );
        assert!(!refused(&issues), "and the document is not refused for it");
    }

    /// The round trip that was missing, and a fault lived in the gap.
    ///
    /// Everything about warnings was tested on `check` alone - that they are
    /// warnings, that they do not deny, that `refused` says no. Nobody asked
    /// whether such a file comes back, and `from_json` refused it on any remark
    /// at all. So a curve the person had been warned about and stored anyway
    /// made the whole configuration unreadable at the next start: defaults, no
    /// curves, the fans at their firmware. The hardware stayed safe and the
    /// configuration was gone.
    ///
    /// Written as the round trip rather than as a call to `refused`, because
    /// what broke was not the question but that this path never asked it.
    #[test]
    fn a_configuration_stored_with_a_warning_can_be_read_again() {
        let config = shaped(&[
            (30.0, 20.0),
            (45.0, 25.0),
            (62.0, 38.0),
            (75.0, 62.0),
            (87.0, 43.0),
        ]);
        assert_eq!(
            check(&config).len(),
            1,
            "the warning is the point of this test"
        );

        let written = to_json(&config).expect("a warned-about curve still serialises");
        let read = from_json(&written).expect("and it comes back");

        assert_eq!(
            read, config,
            "unchanged: a warning is a remark about a document, not a change to it"
        );
        assert_eq!(
            check(&read).len(),
            1,
            "and it is still worth warning about after the round trip"
        );
    }

    /// The same curve without its last point is nobody's business.
    #[test]
    fn a_curve_that_only_rises_is_not_warned_about() {
        let config = shaped(&[(30.0, 20.0), (45.0, 25.0), (62.0, 38.0), (75.0, 62.0)]);
        assert_eq!(check(&config), Vec::new());
    }

    /// Two points at one duty are flat, not falling - and flat is a choice
    /// somebody may well have made.
    #[test]
    fn a_curve_that_holds_its_duty_is_not_falling() {
        let config = shaped(&[(30.0, 40.0), (60.0, 40.0), (90.0, 40.0)]);
        assert_eq!(check(&config), Vec::new());
    }

    /// Beyond the warmest point its value is what applies, however hot the
    /// machine gets (ADR-0039).
    #[test]
    fn a_curve_that_ends_at_a_standstill_is_warned_about() {
        let config = shaped(&[(30.0, 0.0), (80.0, 0.0)]);

        let issues = check(&config);

        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(issues[0].code.as_deref(), Some(CURVE_STANDSTILL));
        assert!(issues[0].message.contains("standstill"));
        assert!(!issues[0].denies());
    }

    /// A warning is not an excuse: a document that is warned about and
    /// malformed is still refused.
    #[test]
    fn a_warning_does_not_save_a_document_that_is_also_wrong() {
        let mut config = shaped(&[(30.0, 20.0), (80.0, 10.0)]);
        config.general.cycle_ms = 5;

        let issues = check(&config);

        assert!(refused(&issues), "{issues:?}");
        assert!(
            issues.iter().any(|issue| !issue.denies()),
            "and the warning is still said: {issues:?}"
        );
    }

    /// In rpm mode the numbers of a curve are speeds, and a speed of 1200 is
    /// not a percentage that is out of range (F-017).
    #[test]
    fn a_curve_in_rpm_may_hold_a_speed() {
        let mut config = Config::default();
        config.curves.push(CurveDef::Flat {
            id: "pump".to_owned(),
            name: "Pumpe".to_owned(),
            profile: "standard".to_owned(),
            percent: 1200.0,
            output: Output::Rpm,
        });
        config.controls.insert(
            "lpc/x/control/1".to_owned(),
            ControlConfig {
                calibration: Some(Calibration {
                    start: 25.0,
                    stop: 18.0,
                    rpm_min: 400,
                    rpm_max: 2000,
                    table: vec![(20.0, 400), (100.0, 2000)],
                }),
                ..ControlConfig::default()
            },
        );
        config.profiles[0].assignments.insert(
            "lpc/x/control/1".to_owned(),
            Mode::Curve {
                curve: "pump".to_owned(),
            },
        );

        assert_eq!(check(&config), Vec::new());
    }

    /// And the same curve on a control nobody has measured is refused: there
    /// is nothing to turn the speed into a duty with.
    #[test]
    fn a_curve_in_rpm_on_an_uncalibrated_control_is_rejected() {
        let mut config = Config::default();
        config.curves.push(CurveDef::Flat {
            id: "pump".to_owned(),
            name: "Pumpe".to_owned(),
            profile: "standard".to_owned(),
            percent: 1200.0,
            output: Output::Rpm,
        });
        config.profiles[0].assignments.insert(
            "lpc/x/control/1".to_owned(),
            Mode::Curve {
                curve: "pump".to_owned(),
            },
        );

        let issues = check(&config);
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert!(issues[0].message.contains("calibration"), "{issues:?}");
    }

    /// A mix combines numbers, and numbers of different units do not combine.
    #[test]
    fn a_mix_of_a_curve_in_rpm_is_rejected() {
        let mut config = Config::default();
        config.curves.push(CurveDef::Flat {
            id: "speed".to_owned(),
            name: "Speed".to_owned(),
            profile: "standard".to_owned(),
            percent: 1200.0,
            output: Output::Rpm,
        });
        config.curves.push(CurveDef::Flat {
            id: "duty".to_owned(),
            name: "Duty".to_owned(),
            profile: "standard".to_owned(),
            percent: 40.0,
            output: Output::Percent,
        });
        config.curves.push(CurveDef::Mix {
            id: "both".to_owned(),
            name: "Both".to_owned(),
            profile: "standard".to_owned(),
            operation: MixOperation::Max,
            curves: vec!["speed".to_owned(), "duty".to_owned()],
        });

        let issues = check(&config);
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(issues[0].path, "curves[2].curves[0]");
    }

    /// A calibration whose speeds fall as the duty rises would map one speed
    /// to two duties, and interpolation would pick whichever it met first.
    #[test]
    fn a_calibration_that_falls_is_rejected() {
        let mut config = Config::default();
        config.controls.insert(
            "lpc/x/control/1".to_owned(),
            ControlConfig {
                calibration: Some(Calibration {
                    start: 25.0,
                    stop: 18.0,
                    rpm_min: 400,
                    rpm_max: 2000,
                    table: vec![(20.0, 900), (60.0, 700), (100.0, 2000)],
                }),
                ..ControlConfig::default()
            },
        );

        let issues = check(&config);
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(
            issues[0].path,
            "controls[lpc/x/control/1].calibration.table[1][1]"
        );
    }

    /// The ceiling of a step follows the unit. A hundred per cent per second
    /// is the whole range at once; five hundred revolutions per second is an
    /// ordinary step for a fan that spans a thousand (F-017).
    #[test]
    fn the_step_of_an_auto_curve_is_measured_in_its_own_unit() {
        let auto = |output: Output| CurveDef::Auto {
            id: "a".to_owned(),
            name: "A".to_owned(),
            profile: "standard".to_owned(),
            sensor: "ext/wasser-bruecke/wasser-ein".to_owned(),
            target_celsius: 35.0,
            deadband: 1.0,
            step_per_s: 500.0,
            min_percent: 600.0,
            max_percent: 1800.0,
            output,
        };

        let mut in_rpm = Config::default();
        in_rpm.curves.push(auto(Output::Rpm));
        assert_eq!(check(&in_rpm), Vec::new());

        let mut in_percent = Config::default();
        in_percent.curves.push(auto(Output::Percent));
        let issues = check(&in_percent);
        assert!(
            issues
                .iter()
                .any(|issue| issue.path == "curves[0].step_per_s"),
            "{issues:?}"
        );
    }

    /// The gap between idle and load is the hysteresis of a trigger curve.
    /// Upside down there is none, and the fan changes on every flicker.
    #[test]
    fn a_trigger_without_a_gap_is_rejected() {
        let mut config = Config::default();
        config.curves.push(CurveDef::Trigger {
            id: "t".to_owned(),
            name: "T".to_owned(),
            profile: "standard".to_owned(),
            sensor: "cpu/0/temp/package".to_owned(),
            idle_celsius: 70.0,
            load_celsius: 60.0,
            idle_percent: 20.0,
            load_percent: 80.0,
            hold_s: 0.0,
            output: Output::Percent,
        });
        let issues = check(&config);
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(issues[0].path, "curves[0].load_celsius");
    }

    /// Two fans set to follow each other, which is a question with no answer.
    /// The ring only exists through a profile, so that is where it is named.
    #[test]
    fn two_controls_that_follow_each_other_are_rejected() {
        let mut config = Config::default();
        for (id, control) in [("one", "lpc/x/control/2"), ("two", "lpc/x/control/1")] {
            config.curves.push(CurveDef::Sync {
                id: id.to_owned(),
                name: id.to_owned(),
                profile: "standard".to_owned(),
                control: control.to_owned(),
                offset: SyncOffset::Absolute { percent: 0.0 },
            });
        }
        for (control, curve) in [("lpc/x/control/1", "one"), ("lpc/x/control/2", "two")] {
            config.profiles[0].assignments.insert(
                control.to_owned(),
                Mode::Curve {
                    curve: curve.to_owned(),
                },
            );
        }

        let issues = check(&config);
        assert_eq!(issues.len(), 2, "{issues:?}");
        assert!(
            issues
                .iter()
                .all(|issue| issue.path == "profiles[0].assignments"),
            "{issues:?}"
        );
    }

    /// And the other side of that check: a sync curve that follows a control
    /// driven by an ordinary curve is exactly what the kind is for.
    #[test]
    fn a_sync_curve_that_follows_a_plain_curve_is_accepted() {
        let mut config = Config::default();
        config.curves.push(CurveDef::Flat {
            id: "pump".to_owned(),
            name: "Pumpe".to_owned(),
            profile: "standard".to_owned(),
            percent: 60.0,
            output: Output::Percent,
        });
        config.curves.push(CurveDef::Sync {
            id: "second".to_owned(),
            name: "Zweiter".to_owned(),
            profile: "standard".to_owned(),
            control: "lpc/x/control/1".to_owned(),
            offset: SyncOffset::Absolute { percent: -5.0 },
        });
        config.profiles[0].assignments.insert(
            "lpc/x/control/1".to_owned(),
            Mode::Curve {
                curve: "pump".to_owned(),
            },
        );
        config.profiles[0].assignments.insert(
            "lpc/x/control/2".to_owned(),
            Mode::Curve {
                curve: "second".to_owned(),
            },
        );

        assert_eq!(check(&config), Vec::new());
    }

    /// A flat curve, for the mixes below to stand on.
    fn flat(id: &str) -> CurveDef {
        CurveDef::Flat {
            id: id.to_owned(),
            name: id.to_owned(),
            profile: "standard".to_owned(),
            percent: 50.0,
            output: Output::Percent,
        }
    }

    /// A mix of the curves named.
    fn mix(id: &str, inputs: &[&str]) -> CurveDef {
        CurveDef::Mix {
            id: id.to_owned(),
            name: id.to_owned(),
            profile: "standard".to_owned(),
            operation: MixOperation::Max,
            curves: inputs.iter().map(|&input| input.to_owned()).collect(),
        }
    }

    /// Two flats, then `layers` levels of two mixes each, every mix taking
    /// both of the level below - valid in every respect but its depth, and
    /// a graph whose paths double with every level.
    fn layered(layers: usize) -> Config {
        let mut config = Config::default();
        config.curves.push(flat("l0a"));
        config.curves.push(flat("l0b"));
        for layer in 1..=layers {
            let below = [format!("l{}a", layer - 1), format!("l{}b", layer - 1)];
            let below = [below[0].as_str(), below[1].as_str()];
            config.curves.push(mix(&format!("l{layer}a"), &below));
            config.curves.push(mix(&format!("l{layer}b"), &below));
        }
        config
    }

    /// A file past a limit is refused for it before it is converted. Converted,
    /// every curve that belongs to no profile went into every profile that
    /// reaches it - here fifty thousand.
    #[test]
    fn a_file_past_a_limit_is_refused_before_it_is_converted() {
        let curves: Vec<serde_json::Value> = (0..2_000)
            .map(|n| serde_json::json!({ "id": format!("f{n}"), "name": "F", "type": "flat", "percent": 30 }))
            .collect();
        let profiles: Vec<serde_json::Value> = (0..50_000)
            .map(|n| serde_json::json!({ "id": format!("p{n}"), "name": "P",
                                          "assignments": { "c/0": { "mode": "curve", "curve": "f0" } } }))
            .collect();
        let text = serde_json::json!({
            "schema_version": 1, "revision": 1,
            "general": { "cycle_ms": 1000, "history_minutes": 60 },
            "curves": curves, "profiles": profiles
        })
        .to_string();

        let started = std::time::Instant::now();
        let refused = from_json(&text);
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "{:?}",
            started.elapsed()
        );
        let Err(ConfigError::Invalid(issues)) = refused else {
            panic!("refused for its counts: {refused:?}");
        };
        assert!(
            issues
                .iter()
                .all(|issue| issue.code.as_deref() == Some("too_many")),
            "{issues:?}"
        );
    }

    /// The case of 126 curves, every one of them valid, which the search for
    /// sync rings walked once per path - two to the power of sixty-three. Any
    /// reader could ask for that check and keep a thread of the service busy
    /// for good.
    #[test]
    fn a_deep_mix_graph_is_checked_at_once_and_refused_for_its_depth() {
        let config = layered(63);
        assert_eq!(config.curves.len(), 128);

        let started = std::time::Instant::now();
        let issues = check(&config);
        assert!(
            started.elapsed() < std::time::Duration::from_secs(1),
            "took {:?}",
            started.elapsed()
        );

        assert_ne!(issues, [] as [Issue; 0]);
        assert!(
            issues
                .iter()
                .all(|issue| issue.message.starts_with("mixes nest at most")),
            "{issues:?}"
        );
    }

    #[test]
    fn mixes_nested_to_the_limit_are_accepted() {
        let config = layered(MAX_MIX_DEPTH);
        assert_eq!(check(&config), Vec::new());
    }

    #[test]
    fn one_level_deeper_is_refused_where_it_happens() {
        let config = layered(MAX_MIX_DEPTH + 1);
        let issues = check(&config);
        // The two mixes of the top level, and nothing below them.
        assert_eq!(issues.len(), 2, "{issues:?}");
        let top = config.curves.len() - 2;
        assert_eq!(issues[0].path, format!("curves[{top}].curves"));
        assert_eq!(issues[1].path, format!("curves[{}].curves", top + 1));
    }

    /// A sync that follows the control its own mix drives: round through the
    /// mix, back to itself. Both curves on that ring are named.
    #[test]
    fn a_ring_through_a_mix_is_found() {
        let mut config = Config::default();
        config.curves.push(flat("base"));
        config.curves.push(CurveDef::Sync {
            id: "follow".to_owned(),
            name: "follow".to_owned(),
            profile: "standard".to_owned(),
            control: "lpc/x/control/1".to_owned(),
            offset: SyncOffset::Absolute { percent: 0.0 },
        });
        config.curves.push(mix("both", &["base", "follow"]));
        config.profiles[0].assignments.insert(
            "lpc/x/control/1".to_owned(),
            Mode::Curve {
                curve: "both".to_owned(),
            },
        );

        let issues = check(&config);
        assert_eq!(issues.len(), 2, "{issues:?}");
        // Each by its name, in quotation marks (decided on 2026-11-21).
        assert!(
            issues[0].message.starts_with("\"follow\" follows"),
            "{issues:?}"
        );
        assert!(
            issues[1].message.starts_with("\"both\" follows"),
            "{issues:?}"
        );
    }

    /// A curve that only leads into a ring does not follow itself, and is not
    /// said to: the ring's own curves refuse the file well enough.
    #[test]
    fn a_curve_leading_into_a_ring_is_not_named() {
        let mut config = Config::default();
        for (id, control) in [("one", "lpc/x/control/2"), ("two", "lpc/x/control/1")] {
            config.curves.push(CurveDef::Sync {
                id: id.to_owned(),
                name: id.to_owned(),
                profile: "standard".to_owned(),
                control: control.to_owned(),
                offset: SyncOffset::Absolute { percent: 0.0 },
            });
        }
        config.curves.push(flat("base"));
        config.curves.push(mix("outside", &["base", "one"]));
        for (control, curve) in [
            ("lpc/x/control/1", "one"),
            ("lpc/x/control/2", "two"),
            ("lpc/x/control/3", "outside"),
        ] {
            config.profiles[0].assignments.insert(
                control.to_owned(),
                Mode::Curve {
                    curve: curve.to_owned(),
                },
            );
        }

        let issues = check(&config);
        assert_eq!(issues.len(), 2, "{issues:?}");
        assert!(
            issues
                .iter()
                .all(|issue| !issue.message.starts_with("outside")),
            "{issues:?}"
        );
    }

    #[test]
    fn newer_version_is_rejected() {
        let text = r#"{"schema_version":99,"revision":1,"general":{"cycle_ms":1000,"history_minutes":60}}"#;
        assert!(matches!(
            from_json(text),
            Err(ConfigError::TooNew { found: 99, .. })
        ));
    }

    #[test]
    fn unknown_field_is_rejected() {
        let text = r#"{"schema_version":1,"revision":1,"general":{"cycle_ms":1000,"history_minutes":60},"stray":true}"#;
        assert!(matches!(from_json(text), Err(ConfigError::Malformed(_))));
    }

    /// A pump that may stand still is a contradiction the file cannot hold
    /// (ADR-0019).
    #[test]
    fn a_pump_released_to_stand_still_is_rejected() {
        let mut config = Config::default();
        config.controls.insert(
            "lpc/x/control/1".to_owned(),
            ControlConfig {
                role: Some(FanRole::Pump),
                zero_rpm_allowed: Some(true),
                ..ControlConfig::default()
            },
        );

        let issues = check(&config);
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert!(issues[0].path.ends_with("zero_rpm_allowed"), "{issues:?}");
    }

    /// „A pump hangs here" and „no pump hangs here" cannot both be true
    /// (ADR-0066).
    ///
    /// Checked in the file and not only where the calibration is refused,
    /// because the file is a way in of its own - somebody editing it by hand,
    /// or importing one from elsewhere. That is the reason the pump protection
    /// lives here at all (ADR-0019).
    #[test]
    fn a_pump_that_is_also_no_pump_is_rejected() {
        let mut config = Config::default();
        config.controls.insert(
            "lpc/x/control/1".to_owned(),
            ControlConfig {
                role: Some(FanRole::Pump),
                pump_ruled_out: Some(true),
                ..ControlConfig::default()
            },
        );

        let issues = check(&config);
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert!(issues[0].path.ends_with("pump_ruled_out"), "{issues:?}");
    }

    /// And on a control without the role it is an ordinary answer, not a
    /// contradiction: it is what a person says about their own case.
    #[test]
    fn a_header_where_no_pump_hangs_is_an_ordinary_setting() {
        let mut config = Config::default();
        config.controls.insert(
            "lpc/x/control/1".to_owned(),
            ControlConfig {
                pump_ruled_out: Some(true),
                ..ControlConfig::default()
            },
        );

        assert_eq!(check(&config), Vec::new());
    }

    /// A pump follows a curve only with a floor somebody set; a fixed duty
    /// at or above the general floor needs no minimum of its own - by hand,
    /// or as a curve "Fest" in percent, which is how a fixed duty is held
    /// since ADR-0193.
    #[test]
    fn a_pump_on_a_curve_needs_a_minimum() {
        let mut config = Config::default();
        config.curves.push(CurveDef::Linear {
            id: "steady".to_owned(),
            name: "Steady".to_owned(),
            profile: "standard".to_owned(),
            sensor: "cpu/0/temp/package".to_owned(),
            min_celsius: 40.0,
            max_celsius: 80.0,
            min_percent: 70.0,
            max_percent: 100.0,
            hysteresis: Hysteresis::default(),
            output: Output::Percent,
        });
        config.curves.push(CurveDef::Flat {
            id: "fixed".to_owned(),
            name: "Fest 80 %".to_owned(),
            profile: "standard".to_owned(),
            percent: 80.0,
            output: Output::Percent,
        });
        config.profiles[0].assignments.insert(
            "lpc/x/control/1".to_owned(),
            Mode::Curve {
                curve: "fixed".to_owned(),
            },
        );
        config.controls.insert(
            "lpc/x/control/1".to_owned(),
            ControlConfig {
                role: Some(FanRole::Pump),
                ..ControlConfig::default()
            },
        );
        assert!(check(&config).is_empty(), "80 % fixed needs no minimum");
        if let Some(CurveDef::Flat { percent, .. }) = config.curves.get_mut(1) {
            *percent = 40.0;
        }
        let issues = check(&config);
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(
            issues[0].code.as_deref(),
            Some(IssueCode::PumpBelowFloor.as_str()),
            "{issues:?}"
        );
        assert_eq!(issues[0].path, "profiles[0].assignments[lpc/x/control/1]");
        config.controls.insert(
            "lpc/x/control/1".to_owned(),
            ControlConfig {
                role: Some(FanRole::Pump),
                ..ControlConfig::default()
            },
        );
        config.profiles[0].assignments.insert(
            "lpc/x/control/1".to_owned(),
            Mode::Manual { percent: 100.0 },
        );
        assert!(check(&config).is_empty(), "100 % by hand needs no minimum");

        config.profiles[0].assignments.insert(
            "lpc/x/control/1".to_owned(),
            Mode::Curve {
                curve: "steady".to_owned(),
            },
        );
        let issues = check(&config);
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert!(issues[0].path.ends_with("params.minimum"), "{issues:?}");

        config
            .controls
            .get_mut("lpc/x/control/1")
            .expect("the pump")
            .params
            .minimum = 60.0;
        assert!(check(&config).is_empty(), "with a floor it may follow one");
    }

    /// A pump held by hand is held at its own minimum at least, or at the
    /// general floor without one (ADR-0079). Nought used to pass as "a number
    /// somebody chose", and was written to the pump.
    #[test]
    fn a_pump_held_by_hand_is_held_at_its_floor_at_least() {
        let held_at = |percent: f32, minimum: f32| {
            let mut config = Config::default();
            config.controls.insert(
                "lpc/x/control/1".to_owned(),
                ControlConfig {
                    role: Some(FanRole::Pump),
                    params: ControlParams {
                        minimum,
                        ..ControlParams::default()
                    },
                    ..ControlConfig::default()
                },
            );
            config.profiles[0]
                .assignments
                .insert("lpc/x/control/1".to_owned(), Mode::Manual { percent });
            check(&config)
        };

        let floor = PUMP_FLOOR;
        assert_eq!(held_at(floor, 0.0), [] as [Issue; 0]);
        assert_eq!(held_at(100.0, 0.0), [] as [Issue; 0]);
        for refused in [0.0, floor - 1.0] {
            let issues = held_at(refused, 0.0);
            assert_eq!(issues.len(), 1, "{refused}: {issues:?}");
            assert_eq!(issues[0].path, "profiles[0].assignments[lpc/x/control/1]");
        }

        // A pump whose data sheet allows less has that as its minimum, and
        // then that is the floor.
        assert_eq!(held_at(40.0, 40.0), [] as [Issue; 0]);
        assert_eq!(held_at(30.0, 40.0).len(), 1);
    }

    /// A role the file does not know is refused like any other stray value:
    /// guessing "case" for it would give the fan a curve nobody chose.
    #[test]
    fn an_unknown_role_is_rejected() {
        let text = r#"{"schema_version":1,"revision":1,
          "general":{"cycle_ms":1000,"history_minutes":60},
          "controls":{"lpc/nct6798d/control/1":{"role":"fridge"}}}"#;
        assert!(matches!(from_json(text), Err(ConfigError::Malformed(_))));
    }

    /// Every role is written the way it is read, and none is written when
    /// there is none.
    #[test]
    fn a_role_survives_a_round_trip() {
        for role in [
            FanRole::Cpu,
            FanRole::Case,
            FanRole::Radiator,
            FanRole::Pump,
        ] {
            let mut config = Config::default();
            config.controls.insert(
                "lpc/nct6798d/control/1".to_owned(),
                ControlConfig {
                    role: Some(role),
                    ..ControlConfig::default()
                },
            );
            let text = to_json(&config).unwrap();
            assert_eq!(from_json(&text).unwrap(), config);
        }
        let text = to_json(&a_configuration()).unwrap();
        assert!(!text.contains("\"role\""), "{text}");
    }

    /// The same rule one level down: a curve with a field nobody knows is a
    /// file written for a different build, not a curve with a bonus.
    #[test]
    fn unknown_field_in_a_curve_is_rejected() {
        let text = r#"{"schema_version":1,"revision":1,
          "general":{"cycle_ms":1000,"history_minutes":60},
          "curves":[{"id":"a","name":"A","type":"flat","percent":50,"rpm":900}]}"#;
        assert!(matches!(from_json(text), Err(ConfigError::Malformed(_))));
    }

    #[test]
    fn implausible_cycle_is_rejected() {
        let text =
            r#"{"schema_version":1,"revision":1,"general":{"cycle_ms":5,"history_minutes":60}}"#;
        assert!(matches!(from_json(text), Err(ConfigError::Invalid(_))));
    }

    #[test]
    fn missing_version_is_rejected() {
        let text = r#"{"revision":1,"general":{"cycle_ms":1000,"history_minutes":60}}"#;
        assert!(matches!(from_json(text), Err(ConfigError::Invalid(_))));
    }

    /// An old file has none of the fields this version added, and it still
    /// has to load - that is what the schema version is for.
    #[test]
    fn a_file_without_curves_still_loads() {
        let text =
            r#"{"schema_version":1,"revision":3,"general":{"cycle_ms":1000,"history_minutes":60}}"#;
        let config = from_json(text).unwrap();
        assert_eq!(config.curves, [] as [CurveDef; 0]);
        assert_eq!(config.profiles, [] as [Profile; 0]);
        assert_eq!(config.active_profile, None);
    }

    #[test]
    fn a_profile_naming_a_curve_that_is_gone_is_rejected() {
        let mut config = a_configuration();
        config.curves.clear();
        let Err(ConfigError::Invalid(issues)) = from_json(&to_json(&config).unwrap()) else {
            panic!("a profile pointing at nothing should not load");
        };
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert!(issues[0].path.contains("assignments"), "{issues:?}");
    }

    /// A mix that reaches itself would be an endless nesting in the engine.
    #[test]
    fn a_mix_that_feeds_itself_is_rejected() {
        let mut config = Config::default();
        for (id, input) in [("a", "b"), ("b", "a")] {
            config.curves.push(CurveDef::Mix {
                id: id.to_owned(),
                name: id.to_owned(),
                profile: "standard".to_owned(),
                operation: MixOperation::Max,
                curves: vec![input.to_owned(), "flat".to_owned()],
            });
        }
        config.curves.push(CurveDef::Flat {
            id: "flat".to_owned(),
            name: "Flat".to_owned(),
            profile: "standard".to_owned(),
            percent: 40.0,
            output: Output::Percent,
        });
        let issues = check(&config);
        assert_eq!(issues.len(), 2, "{issues:?}");
        assert!(
            issues.iter().all(|issue| issue.message.contains("itself")),
            "{issues:?}"
        );
    }

    /// The other half of that check: a mix of two ordinary curves, and one
    /// curve used twice over, is not a circle.
    #[test]
    fn a_mix_of_plain_curves_is_accepted() {
        let mut config = Config::default();
        for id in ["cpu", "gpu"] {
            config.curves.push(CurveDef::Flat {
                id: id.to_owned(),
                name: id.to_owned(),
                profile: "standard".to_owned(),
                percent: 40.0,
                output: Output::Percent,
            });
        }
        config.curves.push(CurveDef::Mix {
            id: "both".to_owned(),
            name: "Both".to_owned(),
            profile: "standard".to_owned(),
            operation: MixOperation::Max,
            curves: vec!["cpu".to_owned(), "gpu".to_owned()],
        });
        config.curves.push(CurveDef::Mix {
            id: "again".to_owned(),
            name: "Again".to_owned(),
            profile: "standard".to_owned(),
            operation: MixOperation::Max,
            curves: vec!["both".to_owned(), "cpu".to_owned()],
        });
        assert_eq!(check(&config), Vec::new());
    }

    #[test]
    fn two_points_at_one_temperature_are_rejected() {
        let mut config = Config::default();
        config.curves.push(CurveDef::Graph {
            id: "a".to_owned(),
            name: "A".to_owned(),
            profile: "standard".to_owned(),
            sensor: "cpu/0/temp/package".to_owned(),
            points: vec![
                Point {
                    celsius: 40.0,
                    percent: 20.0,
                },
                Point {
                    celsius: 40.0,
                    percent: 60.0,
                },
            ],
            hysteresis: Hysteresis::default(),
            output: Output::Percent,
        });
        let issues = check(&config);
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(issues[0].path, "curves[0].points");
    }

    /// A sensor is named the way the engine names it, so a file that passes
    /// cannot name one the engine refuses later. `cpu` passed the check and
    /// failed in the engine with a message about something else.
    #[test]
    fn a_sensor_is_checked_by_the_engine_s_rule() {
        let mut config = Config::default();
        config.curves.push(CurveDef::Graph {
            id: "a".to_owned(),
            name: "A".to_owned(),
            profile: "standard".to_owned(),
            sensor: "cpu".to_owned(),
            points: vec![
                Point {
                    celsius: 30.0,
                    percent: 20.0,
                },
                Point {
                    celsius: 70.0,
                    percent: 80.0,
                },
            ],
            hysteresis: Hysteresis::default(),
            output: Output::Percent,
        });
        let issues = check(&config);
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(issues[0].path, "curves[0].sensor");
        assert!(
            issues[0].message.contains("two segments"),
            "{}",
            issues[0].message
        );

        // A curve itself may be named with one segment.
        assert!(well_formed_id("a"));
        assert_eq!(path_problem("cpu/0/temp/package"), None);
    }

    /// Identifiers are lower case paths, and the interface makes them; a file
    /// with a display name where an identifier belongs is a mistake worth
    /// naming (`data-model.md`, section 1).
    #[test]
    fn an_identifier_with_capitals_is_rejected() {
        assert!(well_formed_id("lpc/nct6798d/control/2"));
        assert!(!well_formed_id("LPC/Control"));
        assert!(!well_formed_id("lpc//control"));
        assert!(!well_formed_id("/lpc"));
        assert!(!well_formed_id(""));
    }

    /// Every problem, not the first one: somebody fixing a file by hand
    /// should not have to load it five times to find five mistakes.
    #[test]
    fn every_problem_is_reported_at_once() {
        let mut config = Config::default();
        config.general.cycle_ms = 5;
        config.curves.push(CurveDef::Flat {
            id: String::new(),
            name: "Pump".to_owned(),
            profile: "standard".to_owned(),
            percent: 140.0,
            output: Output::Percent,
        });
        let issues = check(&config);
        assert_eq!(issues.len(), 3, "{issues:?}");
        assert!(issues.iter().any(|issue| issue.path == "general.cycle_ms"));
        assert!(issues.iter().any(|issue| issue.path == "curves[0].id"));
        assert!(issues.iter().any(|issue| issue.path == "curves[0].percent"));
    }
}
