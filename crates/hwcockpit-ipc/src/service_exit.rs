// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How the service ends, where the command line says something of its own
//! for it.
//!
//! The command line starts the service through the service control manager
//! and has nothing but the code of its stop to go by. The service's binary
//! names its codes in `crates/hwcockpitd/src/exit.rs`; the one the command line
//! tells apart is here, once, and that file takes it from here, so that a
//! code cannot mean one thing to the service and another to its client - as
//! `report_exit` does for the detailed report.

/// Another run of the service held the hardware - a service, or one started
/// with `--console` -, and this one ended without touching anything
/// (ADR-0248). Written to the Windows event log as `already_running`, number
/// 32, whatever its setting says.
///
/// Its own code because what helps is to end the other run, not to look in a
/// log the run never wrote.
pub const ALREADY_RUNNING: i32 = 13;
