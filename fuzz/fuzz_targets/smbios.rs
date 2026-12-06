// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Arbitrary bytes as the firmware's SMBIOS table.
//!
//! The service reads the table Windows hands over for `RSMB` - an 8-byte
//! header, then structures whose lengths and string sets the firmware
//! chooses - for the memory modules and the board (`memory::firmware` in
//! `hwcockpit-hw`). A firmware is not HardwareCockpit's to trust: a table shorter
//! than it says, a structure that runs past its end or one shorter than its
//! own header must end the walk, never the service.

#![no_main]

use hwcockpit_hw::memory::firmware;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    // The three readings the service takes from the same table.
    let _ = firmware::modules(data);
    let _ = firmware::board(data);
    let _ = firmware::firmware_version(data);
});
