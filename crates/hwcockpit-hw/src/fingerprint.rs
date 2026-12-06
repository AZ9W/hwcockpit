// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The short digest a device is recognised by across restarts.
//!
//! Windows hands out its numbers afresh at every enumeration, so a device that
//! is to keep the place it was given has to be recognisable by something that
//! does not move: a drive's serial number, an interface's GUID, a graphics
//! adapter's device instance path. Whatever that is, it is hashed here and the
//! first eight bytes are kept.
//!
//! # Why a digest and not the thing itself
//!
//! Because the result goes into `config.json`, which a person reads, shares in
//! a bug report and carries to another machine. A serial number in there is a
//! serial number given away; eight bytes of SHA-256 are enough to tell this
//! machine's few devices apart and are not the serial number
//! (`07-operations/support.md` makes the same argument about the diagnostic
//! report, and settles it differently there because that file is written to be
//! sent).
//!
//! # Why one place for it
//!
//! It was written out twice, in `storage` and in `network`, and a third copy
//! was about to be written for the graphics. Two spellings of a digest are two
//! digests the day one of them is changed - and the symptom would be every
//! device in that class losing its place at once, on an update, for no reason
//! anybody could see from the outside.

/// How many hex characters a fingerprint has.
///
/// Eight bytes of SHA-256. The thing being told apart is the handful of
/// devices in one machine, not a key space.
pub const FINGERPRINT: usize = 16;

/// The digest these bytes are recognised by.
#[must_use]
pub fn of(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    use std::fmt::Write as _;

    let digest = Sha256::digest(bytes);
    digest.iter().take(FINGERPRINT / 2).fold(
        String::with_capacity(FINGERPRINT),
        |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_device_is_the_same_fingerprint() {
        assert_eq!(of(b"S4EWNX0T123456"), of(b"S4EWNX0T123456"));
        assert_ne!(of(b"S4EWNX0T123456"), of(b"S4EWNX0T123457"));
    }

    #[test]
    fn a_fingerprint_is_sixteen_hex_characters() {
        let mark = of(b"anything at all");
        assert_eq!(mark.len(), FINGERPRINT);
        assert!(
            mark.chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_uppercase()),
            "{mark}"
        );
    }

    /// Not a security claim, a readability one: what goes into a file somebody
    /// reads must not be the serial number that went in.
    #[test]
    fn the_thing_itself_does_not_appear_in_the_digest() {
        let serial = "S4EWNX0T123456";
        assert!(!of(serial.as_bytes()).contains(&serial.to_lowercase()));
    }
}
