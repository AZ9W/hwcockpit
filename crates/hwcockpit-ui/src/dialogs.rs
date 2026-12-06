// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The dialogs a page or the frame opens, one file each (ADR-0152), in the
//! one frame of `shell.rs`.

pub(crate) mod apply;
pub(crate) mod backups;
mod bench;
pub(crate) mod calibration;
pub(crate) mod import;
pub(crate) mod program;
pub(crate) mod proof;
pub(crate) mod said;
pub(crate) mod service_stop;
pub(crate) mod shell;
