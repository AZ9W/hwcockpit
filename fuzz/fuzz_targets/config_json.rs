// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Arbitrary text read as a configuration.
//!
//! `from_json` reads `config.json` at every start and every `config.reload`,
//! and it reads whatever an import sent over the pipe. A file an administrator
//! edited by hand is the ordinary case; threat T5 of the security model is the
//! malicious one.
//!
//! What must hold: it answers rather than panics, and a configuration it
//! accepted is one the validation would also accept - because the service acts
//! on what came out of here, and `check` is what stands between a file and a
//! fan.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };

    match hwcockpit_config::from_json(text) {
        Ok(config) => {
            // Anything that got through is sound enough to check, and the
            // check must agree: `from_json` runs `check` itself and refuses
            // what `refused` says no to, so a configuration that came back
            // Ok and is then refused would mean the two disagree.
            let issues = hwcockpit_config::check(&config);
            assert!(
                !hwcockpit_config::refused(&issues),
                "from_json accepted a configuration that check refuses: {issues:?}"
            );
            // And it has to survive the round trip it will take: the service
            // writes back what it read.
            let written = hwcockpit_config::to_json(&config).expect("a configuration it accepted");
            let read = hwcockpit_config::from_json(&written).expect("what it wrote");
            assert_eq!(read, config, "a configuration changed on the way out and back");
        }
        Err(_) => {}
    }
});
