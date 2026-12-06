// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The chips on the mainboard itself.
//!
//! Reached over the LPC bus through the PawnIO driver ([`crate::pawnio`]):
//! detection ([`superio`]), the register block behind it ([`hwm`]) and the two
//! families whose registers are mapped ([`nct`], [`ite`]), and what a board puts
//! on a chip's inputs ([`board`]). Every access runs
//! under the system wide bus lock ([`bus_lock`]), because the port pair these
//! chips are addressed through belongs to the whole machine.

pub mod asus_ec;
pub mod board;
pub mod fintek;
// Generated (`scripts/generate-board-table.mjs`), and kept as the generator
// writes it, so that running it again changes only what changed.
#[rustfmt::skip]
mod boards;
pub mod bus_lock;
pub mod hwm;
pub mod ite;
pub mod nct;
pub mod nuvoton_ec;
pub mod superio;
pub mod takeover;
pub mod winbond;
