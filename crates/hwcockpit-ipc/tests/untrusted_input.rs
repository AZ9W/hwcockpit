// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The same inputs the fuzz targets use, on the toolchain everybody has.
//!
//! `fuzz/` holds libFuzzer targets for these two parsers, and they are the
//! better instrument: coverage-guided, millions of cases, a corpus that grows.
//! They also need a nightly toolchain and a sanitizer runtime that
//! `rust-toolchain.toml` deliberately does not pin
//! (`docs/06-quality/fuzzing.md`).
//!
//! So the same questions are asked here, with `proptest`, and these run in
//! `scripts\test.ps1` on every commit. Thousands of cases rather than
//! millions, and unguided - but a regression in the decoder is caught by
//! whoever broke it rather than by whoever next remembers to fuzz.
//!
//! What both ask is the same: the service reads these bytes as LocalSystem, so
//! a panic here takes the regulation with it (ADR-0052), and a frame that got
//! past the limit is a limit that is not one.

use hwcockpit_ipc::MAX_FRAME_BYTES;
use hwcockpit_ipc::{Decoder, Request, Response};
use proptest::prelude::*;

proptest! {
    /// Arbitrary bytes, arriving in arbitrary pieces, always get an answer.
    ///
    /// The chunking is the point: the bug this shape of code has is in the
    /// partial read - a four-byte header split across two arrivals, a length
    /// that straddles the boundary. The decoder's own tests cover one split at
    /// one place; this covers every split at every place it is given.
    ///
    /// What is asserted is only that there *is* an answer, because that is all
    /// five hundred random bytes can show. The limit is a separate property
    /// below, and it has to be, as the control said: with inputs this short a
    /// frame can never exceed four mebibytes, so asserting that none does
    /// passes whether the decoder checks or not.
    #[test]
    fn the_decoder_answers_whatever_arrives(
        bytes in proptest::collection::vec(any::<u8>(), 0..512),
        chunk in 1usize..64,
    ) {
        let mut decoder = Decoder::new();
        let mut answers = 0u32;
        for piece in bytes.chunks(chunk) {
            decoder.push(piece);
            while let Ok(Some(_)) = decoder.next_frame() {
                answers += 1;
            }
        }
        // Not a claim about how many; a claim that the loop above ended.
        prop_assert!(answers < u32::MAX);
    }

    /// An announced length over the limit is refused, not waited for.
    ///
    /// This is what the limit is for, and the property the first test could
    /// not carry. A client may announce four gibibytes in four bytes; if the
    /// decoder merely kept waiting for them, the connection would sit there
    /// holding a place (threat T11) until one of ADR-0061's deadlines ended
    /// it - and a megabyte at a time, a flood of such announcements would be
    /// cheap to send and expensive to hold.
    ///
    /// So: over the limit is an error, within it is "not yet". Both in the
    /// same property, because what matters is the boundary between them.
    #[test]
    fn an_announcement_over_the_limit_is_refused_at_once(announced in any::<u32>()) {
        let mut decoder = Decoder::new();
        decoder.push(&announced.to_le_bytes());

        let answer = decoder.next_frame();
        if announced as usize > MAX_FRAME_BYTES {
            prop_assert!(
                answer.is_err(),
                "an announcement of {announced} bytes was accepted"
            );
        } else {
            prop_assert!(
                matches!(answer, Ok(None)),
                "an announcement of {announced} bytes should wait for its payload"
            );
        }
    }

    /// A well-formed frame comes back exactly, however it was split.
    ///
    /// The other half of the property above: not only does the decoder not
    /// break, it also does not lose anything. Generated as a real frame so
    /// that the interesting path - a complete message - is reached, which
    /// random bytes almost never do.
    #[test]
    fn a_framed_message_survives_any_split(
        payload in proptest::collection::vec(any::<u8>(), 0..256),
        chunk in 1usize..16,
    ) {
        let frame = hwcockpit_ipc::encode(&payload).expect("short enough");
        let mut decoder = Decoder::new();
        let mut out = Vec::new();
        for piece in frame.chunks(chunk) {
            decoder.push(piece);
            while let Ok(Some(message)) = decoder.next_frame() {
                out.push(message);
            }
        }
        prop_assert_eq!(out, vec![payload]);
    }

    /// Arbitrary text read as a request.
    ///
    /// What is asserted is that there is an answer - the `match` arms are the
    /// assertion. A panic in here is the failure (ADR-0052); so is an endless
    /// loop, which the test runner's own timeout catches.
    #[test]
    fn a_request_is_read_or_refused_but_never_panics(text in ".{0,256}") {
        if let Ok(request) = serde_json::from_str::<Request>(&text) {
            // Everything the dispatcher reads before it decides.
            prop_assert!(request.method.len() <= text.len());
        }
        let _ = serde_json::from_str::<Response>(&text);
    }

    /// And text that is a request, so the accepting path is reached too.
    #[test]
    fn a_well_formed_request_keeps_its_method(
        method in "[a-z]{1,16}\\.[a-z]{1,16}",
        id in 0i64..1000,
    ) {
        let text = format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"{method}"}}"#);
        let request: Request = serde_json::from_str(&text).expect("a request");
        prop_assert_eq!(request.method, method);
    }
}
