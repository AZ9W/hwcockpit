// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the window and the command line need of the desktop (ADR-0230).
//!
//! The window's notifications (`toast`, ADR-0106) and a press on one in the
//! notification centre (`activator`, ADR-0245), the open and save dialogs
//! and Explorer for its files (`file_dialog`, ADR-0023), what Windows asks
//! of its look - a contrast theme, no animation (`appearance`, ADR-0218) -,
//! the language of the session (`language`, ADR-0107), the pictures of its
//! tray (`icon`, F-053), starting with Windows (`autostart`, F-053) and
//! starting a program elevated (`elevate`, ADR-0006), which the command line
//! uses as well.
//!
//! None of it is for the service, which runs in no desktop. Its sources
//! never name this module: the test `the_service_names_no_desktop_function`
//! in `crates/hwcockpitd/src/main.rs` reads them and fails where one does. So
//! the line is held by a test, not by the compiler - the price of keeping
//! `unsafe` in two crates (AGENTS.md, rule 3; ADR-0012).

pub mod activator;
pub mod appearance;
pub mod autostart;
pub mod elevate;
pub mod file_dialog;
pub mod icon;
pub mod language;
pub mod toast;
