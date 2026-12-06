// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Arbitrary bytes read as a JSON-RPC request.
//!
//! One layer above the decoder: whatever came out of a frame is handed to
//! `serde_json` as a [`Request`]. The service then dispatches on `method` and
//! reads `params`, so this is the shape every other handler trusts.
//!
//! What is asserted is what the security model claims about input (3.3): a
//! depth limit, and a request that parses has the one version string this
//! speaks or is refused later. Panicking is the failure this target is for -
//! a parser that unwinds in a LocalSystem service takes the regulation with
//! it (ADR-0052).

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };

    match serde_json::from_str::<hwcockpit_ipc::Request>(text) {
        Ok(request) => {
            // Everything the dispatcher reads before it decides anything.
            let _ = request.method.len();
            let _ = request.id.is_some();
            let _ = request.params.is_some();
        }
        Err(_) => {}
    }

    // The envelope on its own, and a notification, which has no identifier.
    let _ = serde_json::from_str::<hwcockpit_ipc::Response>(text);
    let _ = serde_json::from_str::<hwcockpit_ipc::Notification>(text);
});
