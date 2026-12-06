// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a machine's firmware reports through its own ACPI interfaces, as
//! Windows publishes them in WMI - no driver of HardwareCockpit's own, no PawnIO
//! module, no port.
//!
//! - [`asus`]: an ASUS notebook's fans, read through the status query of the
//!   firmware's ATK device (ADR-0185).

pub mod asus;
