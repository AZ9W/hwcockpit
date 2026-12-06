// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Arbitrary bytes into the frame decoder.
//!
//! The decoder is the first thing an untrusted local user's bytes reach: a
//! four-byte length and then that many bytes of UTF-8 JSON, arriving in
//! whatever pieces the pipe hands over (`docs/02-architecture/ipc.md`). It runs
//! in the service, as LocalSystem, so what it must never do is panic, loop
//! without end, or hand out a frame it should have refused.
//!
//! The input is split into chunks at a size the fuzzer also chooses, because
//! the bug this shape of code has is almost always in the partial read - a
//! header that arrives in two pieces, a length that straddles the boundary.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    // The first byte decides how the rest is fed in, so one input covers both
    // "everything at once" and "one byte at a time".
    let Some((&first, rest)) = data.split_first() else {
        return;
    };
    let chunk = usize::from(first).max(1);

    let mut decoder = hwcockpit_ipc::Decoder::new();
    for piece in rest.chunks(chunk) {
        decoder.push(piece);
        loop {
            match decoder.next_frame() {
                Ok(Some(frame)) => {
                    // A frame that came out has to be one the limit allows.
                    // The decoder refuses a longer announcement, so a longer
                    // frame could only mean it lost count.
                    assert!(
                        frame.len() <= hwcockpit_ipc::MAX_FRAME_BYTES,
                        "a frame of {} bytes came out of the decoder",
                        frame.len()
                    );
                }
                // Nothing complete yet, or a refusal. Both are answers.
                Ok(None) | Err(_) => break,
            }
        }
    }
});
