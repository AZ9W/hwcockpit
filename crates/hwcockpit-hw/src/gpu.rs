// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Graphics (ADR-0024): read, except an NVIDIA card's coolers ([`nvapi`]).
//!
//! # Status
//!
//! The graphics in an Intel processor ([`IntelGraphics`]): the load of every
//! engine and the memory through Windows' graphics kernel ([`d3dkmt`]), the
//! power through the processor's energy counter, and clock, temperature and
//! voltage through Intel's own library ([`igcl`]) where it is installed.
//!
//! The engines, their load and the memory of any adapter, whatever its
//! vendor, through [`Adapter`] - for the graphics in a processor and for an
//! NVIDIA card alike (ADR-0161).
//!
//! Graphics cards: NVIDIA through NVAPI ([`nvapi`], ADR-0041), read, and
//! its coolers set through two functions for the writer of their own in the
//! service (ADR-0175, ADR-0188; `crates/hwcockpitd/src/nvidia/writer.rs`);
//! AMD through ADL and `atiadlxx.dll` ([`amd`], ADR-0118), read only, with
//! no setting function bound (`crates/hwcockpit-hw/src/gpu/amd/library.rs`).
//! Loaded dynamically, so a missing one disables only that vendor (AGENTS.md,
//! rule 8). Each library has one gate
//! for the process that every call into it passes (`gate`).
//!
//! ADL and not AMD's newer library, which would be the better interface and
//! is the one its vendor maintains. Its SDK agreement and this project cannot
//! both hold: derivative works may be distributed in object code only, and
//! whoever distributes must forbid downstream copying - while HardwareCockpit is
//! MPL-2.0 and published. ADR-0118 quotes the clauses. ADL asks nothing of us,
//! for the reason NVAPI asks nothing: the library comes with the driver, and
//! what we know about it is ported from LibreHardwareMonitor under MPL-2.0
//! rather than taken from a vendor SDK.
//!
//! The cost of that is worth knowing before anybody looks for it: through ADL,
//! setting a fan exists in the Overdrive5 family alone, so on a recent card
//! HardwareCockpit will read everything and drive nothing.
//!
//! Both vendors impose limits HardwareCockpit has to show rather than hide: a minimum
//! duty around 30 per cent, and zero RPM only where the card allows it.

#[cfg(windows)]
mod adapter;
#[cfg(windows)]
pub mod d3dkmt;
#[cfg(windows)]
pub mod igcl;
#[cfg(windows)]
mod intel;

/// One caller at a time inside a vendor's library (ADR-0175).
mod gate;

/// Reading an NVIDIA card through NVAPI (ADR-0041), and setting its coolers
/// for the writer of their own (ADR-0175, ADR-0188): reads, and the two
/// setting functions the module names.
pub mod nvapi;

/// Reading an AMD card through ADL (ADR-0118). Reads only.
pub mod amd;

#[cfg(windows)]
pub use adapter::{Adapter, Engine, Load, Npu, engines};
#[cfg(windows)]
pub use intel::{Graphics, IntelGraphics, Reading};
