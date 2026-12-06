// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Framing: 4-byte length prefix (little endian) followed by UTF-8 JSON.
//!
//! Chosen over line delimiting because it needs no escaping and is robust
//! against partial reads (`docs/02-architecture/ipc.md`).

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
/// Largest allowed message. Protects the service against flooding (threat T11
/// in the security model) and is enough to import a configuration.
pub const MAX_FRAME_BYTES: usize = 4 * 1024 * 1024;

/// Error while decoding a stream.
#[derive(Debug, Clone, thiserror::Error, PartialEq, Eq)]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub enum CodecError {
    /// The announced length exceeds [`MAX_FRAME_BYTES`].
    ///
    /// The connection is closed in response.
    #[error("message is {0} bytes, at most {max} are allowed", max = MAX_FRAME_BYTES)]
    TooLarge(usize),
    /// The announced length exceeds the lower limit the decoder was held to
    /// ([`Decoder::limit_to`]): the service holds a connection that has not
    /// greeted yet to what a greeting needs.
    ///
    /// The connection is closed in response, as for [`Self::TooLarge`].
    #[error("message is {bytes} bytes, at most {limit} are allowed here")]
    AboveLimit {
        /// What the message announced.
        bytes: usize,
        /// What the decoder takes.
        limit: usize,
    },
}

/// Wraps a message with its length prefix.
///
/// # Errors
///
/// [`CodecError::TooLarge`] for a message longer than [`MAX_FRAME_BYTES`].
///
/// # Examples
///
/// ```
/// use hwcockpit_ipc::{Decoder, encode};
///
/// let frame = encode(br#"{"jsonrpc":"2.0","method":"session.ping"}"#)?;
/// let mut decoder = Decoder::new();
/// decoder.push(&frame[..3]);
/// assert_eq!(decoder.next_frame()?, None, "not all there yet");
/// decoder.push(&frame[3..]);
/// assert_eq!(
///     decoder.next_frame()?.as_deref(),
///     Some(&br#"{"jsonrpc":"2.0","method":"session.ping"}"#[..])
/// );
/// # Ok::<(), hwcockpit_ipc::CodecError>(())
/// ```
pub fn encode(payload: &[u8]) -> Result<Vec<u8>, CodecError> {
    if payload.len() > MAX_FRAME_BYTES {
        return Err(CodecError::TooLarge(payload.len()));
    }
    #[expect(
        clippy::map_err_ignore,
        reason = "the length is held to `MAX_FRAME_BYTES` just above, so this cannot fail, and its error would say nothing"
    )]
    let length = u32::try_from(payload.len()).map_err(|_| CodecError::TooLarge(payload.len()))?;
    let mut frame = Vec::with_capacity(4 + payload.len());
    frame.extend_from_slice(&length.to_le_bytes());
    frame.extend_from_slice(payload);
    Ok(frame)
}

/// Collects incoming bytes and hands out complete messages.
#[derive(Debug)]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct Decoder {
    buffer: Vec<u8>,
    /// The largest message taken, [`MAX_FRAME_BYTES`] unless held lower.
    limit: usize,
}

impl Default for Decoder {
    fn default() -> Self {
        Self {
            buffer: Vec::new(),
            limit: MAX_FRAME_BYTES,
        }
    }
}

impl Decoder {
    /// New, empty decoder, taking messages of up to [`MAX_FRAME_BYTES`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes messages of up to `limit` bytes from the next one on, and never
    /// more than [`MAX_FRAME_BYTES`].
    ///
    /// The service holds a connection that has not greeted to what a
    /// greeting needs, and lets it have the whole frame once it has
    /// (`docs/02-architecture/ipc.md`, "Limits of a connection"). A message
    /// over the limit is refused at its length, before any of it is
    /// collected.
    ///
    /// # Examples
    ///
    /// ```
    /// use hwcockpit_ipc::{CodecError, Decoder};
    ///
    /// let mut decoder = Decoder::new();
    /// decoder.limit_to(16);
    /// decoder.push(&17u32.to_le_bytes());
    /// assert_eq!(
    ///     decoder.next_frame(),
    ///     Err(CodecError::AboveLimit { bytes: 17, limit: 16 })
    /// );
    /// ```
    pub fn limit_to(&mut self, limit: usize) {
        self.limit = limit.min(MAX_FRAME_BYTES);
    }

    /// Accepts bytes that were read from the transport.
    pub fn push(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes);
    }

    /// Returns the next complete message, if one is available.
    ///
    /// # Errors
    ///
    /// [`CodecError::TooLarge`] when the next message announces more than
    /// [`MAX_FRAME_BYTES`], [`CodecError::AboveLimit`] when it announces
    /// more than the decoder was held to ([`Self::limit_to`]). The stream
    /// cannot be trusted after that, and the connection is closed.
    pub fn next_frame(&mut self) -> Result<Option<Vec<u8>>, CodecError> {
        if self.buffer.len() < 4 {
            return Ok(None);
        }
        let mut header = [0u8; 4];
        header.copy_from_slice(&self.buffer[..4]);
        let length = u32::from_le_bytes(header) as usize;

        if length > MAX_FRAME_BYTES {
            return Err(CodecError::TooLarge(length));
        }
        if length > self.limit {
            return Err(CodecError::AboveLimit {
                bytes: length,
                limit: self.limit,
            });
        }
        if self.buffer.len() < 4 + length {
            return Ok(None);
        }
        let payload = self.buffer[4..4 + length].to_vec();
        self.buffer.drain(..4 + length);
        Ok(Some(payload))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_arrives_unchanged() {
        let frame = encode(b"hello").unwrap();
        let mut decoder = Decoder::new();
        decoder.push(&frame);
        assert_eq!(decoder.next_frame().unwrap(), Some(b"hello".to_vec()));
        assert_eq!(decoder.next_frame().unwrap(), None);
    }

    #[test]
    fn message_split_across_reads() {
        let frame = encode(b"two parts").unwrap();
        let (a, b) = frame.split_at(6);
        let mut decoder = Decoder::new();
        decoder.push(a);
        assert_eq!(decoder.next_frame().unwrap(), None);
        decoder.push(b);
        assert_eq!(decoder.next_frame().unwrap(), Some(b"two parts".to_vec()));
    }

    #[test]
    fn several_messages_in_one_read() {
        let mut stream = encode(b"one").unwrap();
        stream.extend(encode(b"two").unwrap());
        let mut decoder = Decoder::new();
        decoder.push(&stream);
        assert_eq!(decoder.next_frame().unwrap(), Some(b"one".to_vec()));
        assert_eq!(decoder.next_frame().unwrap(), Some(b"two".to_vec()));
        assert_eq!(decoder.next_frame().unwrap(), None);
    }

    #[test]
    fn oversized_announcement_is_rejected() {
        let mut decoder = Decoder::new();
        let length = u32::try_from(MAX_FRAME_BYTES + 1).unwrap();
        decoder.push(&length.to_le_bytes());
        assert!(matches!(decoder.next_frame(), Err(CodecError::TooLarge(_))));
    }

    /// A decoder held to a lower limit refuses a longer message at its length,
    /// before any of it has come, takes one of the limit's length, and takes
    /// the whole frame again once it is let (decided on 2026-11-14).
    #[test]
    fn a_decoder_held_lower_refuses_at_the_length_and_can_be_let_go() {
        let mut decoder = Decoder::new();
        decoder.limit_to(8);
        decoder.push(&9u32.to_le_bytes());
        assert_eq!(
            decoder.next_frame(),
            Err(CodecError::AboveLimit { bytes: 9, limit: 8 }),
            "refused at the length, with nothing of the message there"
        );

        let mut decoder = Decoder::new();
        decoder.limit_to(8);
        decoder.push(&encode(b"12345678").unwrap());
        assert_eq!(decoder.next_frame().unwrap(), Some(b"12345678".to_vec()));
        decoder.limit_to(MAX_FRAME_BYTES);
        decoder.push(&encode(b"longer than eight").unwrap());
        assert_eq!(
            decoder.next_frame().unwrap(),
            Some(b"longer than eight".to_vec())
        );

        // Never above the frame's own limit.
        decoder.limit_to(usize::MAX);
        let length = u32::try_from(MAX_FRAME_BYTES + 1).unwrap();
        decoder.push(&length.to_le_bytes());
        assert!(matches!(decoder.next_frame(), Err(CodecError::TooLarge(_))));
    }
}
