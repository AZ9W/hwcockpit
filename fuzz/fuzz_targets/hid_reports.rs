// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Arbitrary bytes as the report of an external controller.
//!
//! A report is whatever a device on the USB bus sends - a device that is
//! broken, half plugged in, or not what its identifiers say it is - and the
//! service decodes it as LocalSystem, every cycle (ADR-0015). What must hold:
//! every family's decoder answers rather than panics, whatever length and
//! whatever bytes it is handed.
//!
//! The first byte picks the family, so that one corpus covers all of them;
//! the rest is the report, its id first, as `Reader::read` hands it over.
//! The two families read value by value (the Razer controller and the
//! Corsair supplies) refuse a report at once and are in the list only so
//! that no family is missing from it.

#![no_main]

use hwcockpit_hw::controller::Family;
use hwcockpit_hw::controller::aquacomputer::devices::Device;
use libfuzzer_sys::fuzz_target;

/// Every family, with each of its variants.
const FAMILIES: &[Family] = &[
    Family::Aquaero,
    Family::AquaComputer(Device::D5Next),
    Family::AquaComputer(Device::Octo),
    Family::AquaComputer(Device::Quadro),
    Family::AquaComputer(Device::Farbwerk),
    Family::AquaComputer(Device::Farbwerk360),
    Family::AquaComputer(Device::HighFlowNext),
    Family::AquaComputer(Device::AquastreamUltimate),
    Family::AquaComputer(Device::AquastreamXt),
    Family::AquaComputer(Device::Mps),
    Family::KrakenX,
    Family::KrakenV3 { fans: false },
    Family::KrakenV3 { fans: true },
    Family::Arctic,
    Family::CoreLiquid { s360: false },
    Family::CoreLiquid { s360: true },
    Family::Razer,
    Family::AeroCool,
    Family::CorsairPsu,
    Family::MsiPsu,
];

fuzz_target!(|data: &[u8]| {
    let Some((&first, report)) = data.split_first() else {
        return;
    };
    let family = FAMILIES[usize::from(first) % FAMILIES.len()];
    // A place for every sensor the family names, as the reader prepares it.
    let mut out = vec![None; family.sensors().len()];
    // A refusal is an answer; only a panic is a find.
    let _ = family.decode(report, &mut out);
});
