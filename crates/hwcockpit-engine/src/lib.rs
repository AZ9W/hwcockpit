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
// No index or slice that can panic in the service path (AGENTS.md, rule 5):
// `get`, iterators and checked splits instead. Tests may index; `clippy.toml`
// allows it there.
#![warn(clippy::indexing_slicing)]
//! HardwareCockpit control engine: model of sensors and controls, later curves and the
//! control cycle.
//!
//! **Not an interface for others** (ADR-0204). What HardwareCockpit offers programs
//! of anybody else's is the pipe protocol (`hwcockpit-ipc`); this crate changes
//! with the service, and a version of it promises nothing to a caller outside
//! the workspace.
//!
//! The crate is deliberately platform neutral and knows no hardware (ADR-0002,
//! ADR-0012). Hardware enters solely through the [`Backend`] trait; the adapter
//! for `hwcockpit-hw` lives in the service so that the hardware library stays
//! usable on its own (ADR-0001).
//!
//! Domain background: `docs/02-architecture/data-model.md`.

pub mod backend;
pub mod backends;
pub mod calibration;
pub mod curve;
pub mod custom;
pub mod identify;
pub mod model;
pub mod plan;
pub mod plausibility;
pub mod proof;
pub mod regulation;
pub mod sampling;

pub use backend::{
    Backend, BackendError, ControlDescriptor, Inventory, Readings, SensorDescriptor, SensorSource,
    Wired,
};
pub use backends::{Backends, CompositionError};
pub use custom::{CustomSensors, Unreadable};
pub use model::{ControlId, Duty, IdError, SensorId, SensorKind, SensorStatus, SensorValue};
pub use plan::{Complaint, Plan, plan};
pub use sampling::Sampling;
