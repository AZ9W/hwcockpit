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
// No index or slice that can panic: the framing and the messages are read in
// the service as well (AGENTS.md, rule 5). `get`, iterators and checked splits
// instead. Turned on as a ratchet: a file that already indexed says so at its
// top with `#[expect]`, to be dropped when the file is next worked on. Tests
// may index; `clippy.toml` allows it there.
#![warn(clippy::indexing_slicing)]
//! Protocol between the service and its clients (ADR-0006).
//!
//! The crate contains messages and framing only, no transport: the named pipe
//! with its access control list lives in `hwcockpit-platform` (ADR-0012) so this
//! crate stays platform neutral and can be tested with in-memory buffers.
//!
//! Details: `docs/02-architecture/ipc.md`.
//!
//! # The interface others build on
//!
//! This crate and the protocol it speaks are what HardwareCockpit offers programs
//! of anybody else's - a plugin is a client of the pipe, as the window and
//! the command line are (ADR-0204). So every public type is
//! `#[non_exhaustive]`: a field or a variant a later version adds does not
//! break a program built against this one. Where a client builds a type,
//! there is a constructor. Every method is a type in [`methods`], for
//! [`Client::ask`]. The service, the command line and the window build
//! the types by their fields, with the feature `internal`, which is
//! not part of the interface.
//!
//! The engine, the hardware layer, the platform layer and the configuration's
//! crate are not an interface: they change with the service.

// Private, and what they hold is used from the crate's root: one public path
// for each name. `methods`, `exit_code`, `report_exit` and `service_exit` stay
// public, as the namespaces their items are named by (`methods::ConfigPut`,
// `exit_code::MISUSE`, `report_exit::MISPLACED`,
// `service_exit::ALREADY_RUNNING`), and are not repeated at the root.
mod client;
mod codec;
pub mod exit_code;
pub mod methods;
mod protocol;
pub mod report_exit;
mod rpc;
#[cfg(test)]
#[cfg(feature = "schema")]
mod schema;
pub mod service_exit;
mod waiting;

pub use client::{Client, ClientError, MAX_WAITING, Transport, Unexpected};
pub use codec::{CodecError, Decoder, MAX_FRAME_BYTES, encode};
pub use protocol::error_code;
pub use protocol::{
    Alarm, AlarmAcknowledge, AlarmsAcknowledged, BackupInfo, BackupList, BackupRestored,
    BatteryInfo, BoardInfo, Build, CalibrationCancelled, CalibrationProgress, CalibrationStart,
    CalibrationStarted, CalibrationState, ChipInfo, ClientInfo, ClientKind, ConfigChanged,
    ConfigCheck, ConfigImport, ConfigImported, ConfigPut, ConfigResult, ConfigStored, ConfigTooNew,
    ConfigVerdict, ConsentDecide, ConsentDecided, ConsentGive, ConsentGiven, ConsentRequest,
    ConsentState, Consents, ControlInfo, ControlReclaim, ControlsReclaimed, DeviceRuleInfo,
    DriveAttribute, DriveInfo, DriveJudged, DriveList, DrivePartition, DriveProfile, DriveVolume,
    DriverInfo, EmbeddedController, EmergencyBounds, EmergencyByItself, EmergencyInfo, ErrorCode,
    ExternalPush, ExternalPushed, ExternalRegister, ExternalRegistered, Follower, Frame,
    GraphicsInfo, GraphicsSensors, HeldTemperature, Hello, HelloResult, HistoryRequest,
    HistoryResult, HistorySeries, IdentifyCancelled, IdentifyProgress, IdentifyStart,
    IdentifyStarted, IdentifyState, Layout, LogEntries, LogEntry, LogTail, LoggingInfo,
    MAX_PROGRAMS, MemoryModule, Minute, ModuleInfo, ModuleTemperature, ModuleTemperatures,
    NetworkInfo, NetworkList, NotebookFans, PROTOCOL_VERSION, PowerInfo, PowerLimit, PowerLimits,
    PowerPlanChange, PowerPlanInfo, ProcessorCache, ProcessorInfo, ProcessorParticulars,
    ProcessorTelemetry, ProfileActivate, ProfileActivated, ProgramBusy, ProgramHeld, ProgramsAsked,
    ProgramsBusy, ProgramsHeld, ProofCancelled, ProofProgress, ProofStart, ProofStarted,
    ProofState, RescanStarted, RestoreBackup, Right, SensorInfo, SensorWiring, SessionRights,
    SmuTable, SourceTrust, SystemInfo, SystemStatus, TelemetryRegion, TelemetrySensors, UsbDevice,
    ValueQuality, ValueState, WindowsInfo,
};
pub use rpc::{Id, JSONRPC, Notification, Request, Response, RpcError};
pub use waiting::{Backoff, PACED, Pace};

/// The name of the pipe the service listens on and every client connects
/// to: `\\.\pipe\hwcockpit`, as Windows writes it
/// (`docs/02-architecture/ipc.md`).
///
/// The name alone; the prefix is the transport's (`hwcockpit-platform`). Kept
/// here, once, because the service, the window and the command line each
/// spelled it out, and only a test reading the service's source kept them
/// the same - and because a program of anybody else's connects by it too
/// (ADR-0204).
pub const PIPE_NAME: &str = "hwcockpit";
