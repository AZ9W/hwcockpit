// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One module per group of questions a client may ask.
//!
//! The split ADR-0070 named. `super::route` decides which handler answers;
//! these decide what the answer is. Nothing here reaches the hardware lock,
//! and nothing here decides whether the asker may - `super::rights` does that,
//! one layer out.

pub(super) mod alarms;
pub(super) mod calibration;
pub(super) mod config;
pub(super) mod controls;
pub(super) mod external;
pub(super) mod report;
pub(super) mod sensors;
