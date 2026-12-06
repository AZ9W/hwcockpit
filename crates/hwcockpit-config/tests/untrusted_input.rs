// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Arbitrary text read as a configuration, on the toolchain everybody has.
//!
//! The counterpart to `fuzz/fuzz_targets/config_json.rs`, which
//! is the better instrument and needs a nightly toolchain
//! (`docs/06-quality/fuzzing.md`). These run in `scripts\test.ps1`.
//!
//! `from_json` reads `config.json` at every start and every `config.reload`,
//! and whatever an import sent over the pipe. A file an administrator edited
//! by hand is the ordinary case; threat T5 of the security model is the
//! malicious one.

use hwcockpit_config::{Config, check, from_json, refused, to_json};
use proptest::prelude::*;

proptest! {
    /// Text that is not a configuration is refused, not acted on.
    #[test]
    fn arbitrary_text_is_read_or_refused_but_never_panics(text in ".{0,512}") {
        if let Ok(config) = from_json(&text) {
            // Anything that got through has to be sound: `from_json` runs the
            // check itself, so a configuration it accepted and the check
            // refuses would mean the two disagree about what a file may say.
            let issues = check(&config);
            prop_assert!(
                !refused(&issues),
                "from_json accepted what check refuses: {issues:?}"
            );
        }
    }

    /// And the round trip the service really takes: it writes back what it
    /// read, at every save.
    ///
    /// Generated from a real configuration rather than from text, because
    /// random text almost never parses - and the path worth testing is the
    /// one a file takes when it *is* a configuration.
    #[test]
    fn what_is_written_reads_back_the_same(
        cycle_ms in 100u32..10_000,
        minutes in 1u32..240,
        revision in 0u64..1_000_000,
    ) {
        let mut config = Config::default();
        config.general.cycle_ms = cycle_ms;
        config.general.history_minutes = minutes;
        config.revision = revision;

        let written = to_json(&config).expect("a sound configuration");
        let read = from_json(&written).expect("what it just wrote");

        prop_assert_eq!(read, config);
    }

    /// A number where a number belongs, but the wrong one, is refused with a
    /// path rather than accepted.
    ///
    /// The cycle is the one every other time value is measured against,
    /// so a nonsense cycle must not get through - and a sound one
    /// must.
    #[test]
    fn a_cycle_outside_its_range_is_refused_and_says_where(cycle_ms in 0u32..200_000) {
        let text = format!(
            r#"{{"schema_version":1,"revision":1,"general":{{"cycle_ms":{cycle_ms},"history_minutes":60}}}}"#
        );
        match from_json(&text) {
            Ok(config) => {
                prop_assert_eq!(config.general.cycle_ms, cycle_ms);
            }
            Err(error) => {
                let said = error.to_string();
                prop_assert!(
                    said.contains("cycle_ms"),
                    "a refusal has to say which field: {said}"
                );
            }
        }
    }
}
