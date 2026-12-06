// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How the service's binary ends a detailed report, where the window and the
//! command line say something of their own for it (ADR-0187).
//!
//! Both start `hwcockpit-service.exe --diagnose --measure` elevated and have
//! nothing but its exit code to go by. The service's binary names its codes
//! in `crates/hwcockpitd/src/exit.rs`; the one the two clients tell apart is
//! here, once, and that file takes it from here, so that a code cannot mean
//! one thing to the binary and another to the clients.

/// The report was not written: its new file did not lie where it was asked
/// for - a junction or link in place of a folder of the path, put there by
/// another account or by a profile moved elsewhere - and was deleted again
/// before anything was written into it
/// (`hwcockpit_platform::folder::create_new_where_asked`).
///
/// Its own code because what helps is another folder, not another run.
pub const MISPLACED: i32 = 12;
