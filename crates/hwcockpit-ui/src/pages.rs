// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The pages, one module each, with what one page uses (ADR-0152), in the
//! side bar's order.

pub(crate) mod battery;
pub(crate) mod control;
pub(crate) mod curve_editor;
pub(crate) mod events;
pub(crate) mod graphics;
pub(crate) mod info;
pub(crate) mod logs;
pub(crate) mod memory;
pub(crate) mod network;
pub(crate) mod overview;
pub(crate) mod processor;
pub(crate) mod sensors;
pub(crate) mod service;
pub(crate) mod settings;
pub(crate) mod setup_wizard;
pub(crate) mod storage;
// The wireless card and the networks it hears (ADR-0278).
pub(crate) mod wireless;

// The glyphs before the cards' names of the overview and the hardware pages.
#[cfg(test)]
#[cfg(feature = "mock")]
mod card_glyphs;
#[cfg(test)]
#[cfg(feature = "mock")]
mod english;
