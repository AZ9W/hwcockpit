// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Talking to the service, without knowing what it is reached through.
//!
//! The transport is a [`Transport`], which is as much as this crate is allowed
//! to know: the named pipe lives in `hwcockpit-platform` (ADR-0012). Whoever
//! has a connection plugs it in here and gets calls and notifications.
//!
//! # Why a request cannot simply read the next message
//!
//! The service sends frames whenever it has them, including between a request
//! and its answer. A client that read the next message and called it the
//! response would, sooner or later, read a sensor frame instead - and the
//! busier the machine, the more often. So a call reads until it finds the
//! answer to *its* identifier and keeps everything else for later.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::codec::{Decoder, encode};
use crate::protocol::{ClientInfo, Hello, HelloResult, PROTOCOL_VERSION};
use crate::rpc::{Id, Notification, Request, Response, RpcError};

// How long to wait between looks at the transport.
//
// Not a constant any more. A fixed five milliseconds meant two
// hundred wakeups a second to catch a frame that arrives once a second, and
// this program exists to show a machine at rest. `Backoff` starts shorter
// than five milliseconds and lengthens while nothing arrives, back to the
// short one the moment something does.
use crate::waiting::Backoff;

/// A byte channel to the service.
///
/// Deliberately not `std::io::Read` and `Write`: reading must be able to
/// answer "nothing yet" without blocking, so that one thread can wait for an
/// answer and notice a timeout.
pub trait Transport {
    /// Sends a complete frame.
    ///
    /// # Errors
    ///
    /// Whatever the connection reports when the bytes cannot be written.
    fn send(&self, bytes: &[u8]) -> Result<(), std::io::Error>;

    /// Appends whatever has arrived. Zero means nothing has, which is not an
    /// error.
    ///
    /// `&mut self` because reading is not a passive act: a transport may have
    /// to hold a read that the system has not finished with.
    ///
    /// # Errors
    ///
    /// Whatever the connection reports when it cannot be read, including
    /// that the other end has gone.
    fn receive(&mut self, out: &mut Vec<u8>) -> Result<usize, std::io::Error>;
}

/// Why talking to the service failed.
#[derive(Debug, thiserror::Error)]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub enum ClientError {
    /// The connection itself failed.
    #[error("the connection to the service failed: {0}")]
    Transport(#[from] std::io::Error),
    /// Nothing came back in time.
    #[error("the service did not answer within {0:?}")]
    Timeout(Duration),
    /// Something came back, or was to be sent, that is not this protocol -
    /// with what was wrong with it as its source rather than as a sentence.
    #[error("the service answered something unexpected: {0}")]
    Protocol(#[source] Unexpected),
    /// The service refused, in the protocol's own terms.
    #[error("{} ({})", .0.message, .0.code)]
    Refused(RpcError),
}

/// What was wrong with a message that did not fit the protocol.
#[derive(Debug, thiserror::Error)]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub enum Unexpected {
    /// It was not the JSON this protocol describes.
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    /// It could not be framed.
    #[error(transparent)]
    Frame(#[from] crate::codec::CodecError),
}

/// How many notifications a client keeps for a caller that is not reading
/// them.
///
/// Ten minutes of frames at one a second, more than any call waits; a
/// window or a watch that reads them never comes near it.
pub const MAX_WAITING: usize = 600;

/// A session with the service.
#[derive(Debug)]
pub struct Client<T: Transport> {
    transport: T,
    decoder: Decoder,
    /// Identifier of the next request. Counts up so an answer can be matched.
    next_id: i64,
    /// Notifications that arrived while a call was waiting for its answer.
    ///
    /// At most [`MAX_WAITING`], the oldest given up first.
    waiting: VecDeque<Notification>,
    /// What put the stream out of step, once something has.
    ///
    /// A frame announced as larger than the limit is never read, so the
    /// bytes after its header are not the start of the next one: everything
    /// from there on is lost. Kept and handed out on every call after,
    /// rather than waiting on a buffer that would only grow.
    broken: Option<crate::codec::CodecError>,
    /// Scratch buffer, reused so a long watch does not allocate every look.
    incoming: Vec<u8>,
}

impl<T: Transport> Client<T> {
    /// Wraps a connection. Nothing has been said yet.
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            decoder: Decoder::new(),
            next_id: 1,
            waiting: VecDeque::new(),
            broken: None,
            incoming: Vec::new(),
        }
    }

    /// Opens the session.
    ///
    /// Must be the first thing said; the service closes a connection that
    /// starts with anything else (`docs/02-architecture/ipc.md`, section 3).
    ///
    /// # Errors
    ///
    /// As [`Self::call`] - and [`ClientError::Refused`] with the code
    /// `protocol_mismatch` when the service speaks another version.
    pub fn hello(
        &mut self,
        client: ClientInfo,
        within: Duration,
    ) -> Result<HelloResult, ClientError> {
        let hello = Hello {
            protocol: PROTOCOL_VERSION,
            client,
        };
        let params =
            serde_json::to_value(hello).map_err(|error| ClientError::Protocol(error.into()))?;
        self.call("session.hello", params, within)
    }

    /// Calls a method and waits for its answer.
    ///
    /// # Errors
    ///
    /// [`ClientError::Transport`] when the connection fails,
    /// [`ClientError::Timeout`] when no answer comes within `within`,
    /// [`ClientError::Refused`] when the service answers with an error, and
    /// [`ClientError::Protocol`] when the answer does not fit `R`.
    pub fn call<R: DeserializeOwned>(
        &mut self,
        method: &str,
        params: Value,
        within: Duration,
    ) -> Result<R, ClientError> {
        let id = Id::Number(self.next_id);
        self.next_id += 1;

        let request = Request {
            jsonrpc: crate::rpc::JSONRPC.to_owned(),
            id: Some(id.clone()),
            method: method.to_owned(),
            params: Some(params),
        };
        let payload =
            serde_json::to_vec(&request).map_err(|error| ClientError::Protocol(error.into()))?;
        let frame = encode(&payload).map_err(|error| ClientError::Protocol(error.into()))?;
        self.transport.send(&frame)?;

        let response = self.await_answer(&id, within)?;
        if let Some(error) = response.error {
            return Err(ClientError::Refused(error));
        }
        let result = response.result.unwrap_or(Value::Null);
        serde_json::from_value(result).map_err(|error| ClientError::Protocol(error.into()))
    }

    /// Calls a method by its type, and waits for its answer (ADR-0204).
    ///
    /// The name, the parameters and the result are the method's
    /// ([`crate::methods`]); a typo in any of them is the compiler's to find,
    /// where [`Self::call`] leaves it to the service.
    ///
    /// # Errors
    ///
    /// As [`Self::call`].
    pub fn ask<M: crate::methods::Method>(
        &mut self,
        params: &M::Params,
        within: Duration,
    ) -> Result<M::Result, ClientError> {
        let params =
            serde_json::to_value(params).map_err(|error| ClientError::Protocol(error.into()))?;
        self.call(M::NAME, params, within)
    }

    /// Returns the next notification, waiting up to `within` for one.
    ///
    /// `None` means none arrived in that time, which for a subscriber simply
    /// means the service has not finished a cycle yet.
    ///
    /// # Errors
    ///
    /// [`ClientError::Transport`] when the connection fails.
    pub fn next_notification(
        &mut self,
        within: Duration,
    ) -> Result<Option<Notification>, ClientError> {
        if let Some(notification) = self.waiting.pop_front() {
            return Ok(Some(notification));
        }

        let deadline = Instant::now() + within;
        let mut backoff = Backoff::new();
        loop {
            let arrived = self.pump()?;
            // Sorting is what moves a decoded message into `waiting`. Looking
            // at the queue without doing it first would wait for something
            // that has already arrived.
            self.sort(None)?;
            if let Some(notification) = self.waiting.pop_front() {
                return Ok(Some(notification));
            }
            if Instant::now() >= deadline {
                return Ok(None);
            }
            // Part of a message arrived: the rest follows as soon as the pipe
            // has room again (`await_answer`).
            if arrived {
                backoff.reset();
                continue;
            }
            backoff.wait();
        }
    }

    /// Waits for the answer to one request, keeping anything else.
    fn await_answer(&mut self, id: &Id, within: Duration) -> Result<Response, ClientError> {
        let deadline = Instant::now() + within;
        // Fresh for each answer: a question just went out, so the first look
        // comes quickly and only a service that is taking its time lengthens
        // the wait.
        let mut backoff = Backoff::new();
        loop {
            if let Some(response) = self.sort(Some(id))? {
                return Ok(response);
            }
            if Instant::now() >= deadline {
                return Err(ClientError::Timeout(within));
            }
            // An answer larger than the pipe's buffer arrives in pieces of
            // that size, the next one as soon as this one has been taken. So
            // after a piece the client looks again at once, and waits only
            // when nothing came.
            //
            // It used to wait after every look. The wait had grown to its
            // longest while the service was still working on the answer, so
            // every piece after that cost fifty milliseconds: measured on
            // 2026-10-16, a batch of the hour - 32 sensors over half an hour,
            // about half a megabyte - took 1.8 s, nearly all of it asleep.
            if self.pump()? {
                backoff.reset();
                continue;
            }
            backoff.wait();
        }
    }

    /// Reads whatever has arrived and hands it to the decoder; `true` if
    /// anything did.
    fn pump(&mut self) -> Result<bool, ClientError> {
        self.incoming.clear();
        self.transport.receive(&mut self.incoming)?;
        if self.incoming.is_empty() {
            return Ok(false);
        }

        // Once out of step nothing that arrives can be read, so nothing is
        // kept either: the buffer would only grow.
        if self.broken.is_some() {
            return Ok(true);
        }
        let arrived = std::mem::take(&mut self.incoming);
        self.decoder.push(&arrived);
        self.incoming = arrived;
        Ok(true)
    }

    /// Sorts everything that has been decoded, and returns the answer to
    /// `wanted` if it is among it.
    ///
    /// The one place that empties the decoder. Notifications are kept for the
    /// caller; a response nobody is waiting for any more is dropped.
    ///
    /// # Errors
    ///
    /// [`ClientError::Protocol`] when what arrived is not a frame of this
    /// protocol, or not JSON. The first is for good (see `broken`); the second
    /// is for this message - the frames around it are whole.
    fn sort(&mut self, wanted: Option<&Id>) -> Result<Option<Response>, ClientError> {
        loop {
            if let Some(broken) = &self.broken {
                return Err(ClientError::Protocol(Unexpected::Frame(broken.clone())));
            }
            let payload = match self.decoder.next_frame() {
                Ok(Some(payload)) => payload,
                Ok(None) => return Ok(None),
                Err(problem) => {
                    self.broken = Some(problem.clone());
                    return Err(ClientError::Protocol(Unexpected::Frame(problem)));
                }
            };

            // Which of the two it is has to be decided on the field that
            // distinguishes them, not by trying one and then the other: a
            // notification parses perfectly well as a response with nothing
            // in it, and would be silently thrown away.
            let value = serde_json::from_slice::<Value>(&payload)
                .map_err(|error| ClientError::Protocol(error.into()))?;

            if value.get("method").is_some() {
                if let Ok(notification) = serde_json::from_value::<Notification>(value) {
                    // A caller that is not reading them - a long call, or a
                    // command that only wanted one answer - must not make the
                    // queue grow for as long as the service sends a frame a
                    // second. The oldest is the least worth keeping.
                    if self.waiting.len() >= MAX_WAITING {
                        self.waiting.pop_front();
                    }
                    self.waiting.push_back(notification);
                }
                continue;
            }

            let Ok(response) = serde_json::from_value::<Response>(value) else {
                continue;
            };
            if wanted.is_some() && response.id.as_ref() == wanted {
                return Ok(Some(response));
            }
            // An answer with no identifier is the service reporting that it
            // could not read a request at all. It belongs to this client:
            // this client is the only one that sent anything.
            if wanted.is_some() && response.id.is_none() && response.error.is_some() {
                return Ok(Some(response));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::ClientKind;
    use crate::rpc::JSONRPC;
    use serde_json::json;
    use std::cell::RefCell;

    /// A transport that answers from a script.
    ///
    /// Not a pipe and not a thread: what is being checked here is how the
    /// client sorts what arrives, and that is easier to be sure of when the
    /// arriving is decided by the test.
    #[derive(Debug, Default)]
    struct Script {
        sent: RefCell<Vec<Vec<u8>>>,
        queued: RefCell<VecDeque<Vec<u8>>>,
    }

    impl Script {
        /// Queues a message to be received.
        fn will_answer<T: serde::Serialize>(&self, message: &T) {
            let payload = serde_json::to_vec(message).expect("serialise");
            self.queued
                .borrow_mut()
                .push_back(encode(&payload).expect("encode"));
        }

        /// What the client asked, as requests.
        fn requests(&self) -> Vec<Request> {
            self.sent
                .borrow()
                .iter()
                .map(|frame| serde_json::from_slice(&frame[4..]).expect("a request"))
                .collect()
        }
    }

    impl Transport for Script {
        fn send(&self, bytes: &[u8]) -> Result<(), std::io::Error> {
            self.sent.borrow_mut().push(bytes.to_vec());
            Ok(())
        }

        fn receive(&mut self, out: &mut Vec<u8>) -> Result<usize, std::io::Error> {
            match self.queued.borrow_mut().pop_front() {
                Some(frame) => {
                    out.extend_from_slice(&frame);
                    Ok(frame.len())
                }
                None => Ok(0),
            }
        }
    }

    fn response(id: i64, result: Value) -> Response {
        Response::ok(Some(Id::Number(id)), result)
    }

    /// A frame announced as too large ends the session for good, and says so
    /// on every call after. It used to stay in the buffer, unread,
    /// while every later call waited for an answer behind it.
    #[test]
    fn a_frame_too_large_ends_the_session_and_says_so() {
        let script = Script::default();
        let too_large = u32::try_from(crate::codec::MAX_FRAME_BYTES + 1).expect("fits");
        script
            .queued
            .borrow_mut()
            .push_back(too_large.to_le_bytes().to_vec());
        script.will_answer(&response(1, json!({ "cycles": 7 })));
        let mut client = Client::new(script);

        for _ in 0..2 {
            let answer =
                client.call::<Value>("system.status", json!({}), Duration::from_millis(50));
            assert!(
                matches!(answer, Err(ClientError::Protocol(Unexpected::Frame(_)))),
                "{answer:?}"
            );
        }
        assert!(matches!(
            client.next_notification(Duration::ZERO),
            Err(ClientError::Protocol(Unexpected::Frame(_)))
        ));
    }

    /// An answer that arrives in many pieces is read piece after piece, not
    /// with a wait between two of them. Two hundred pieces with the longest
    /// wait between each took ten seconds; read as they come, they take
    /// nothing worth measuring.
    #[test]
    fn an_answer_in_many_pieces_is_read_without_waiting_between_them() {
        let script = Script::default();
        let payload = serde_json::to_vec(&response(1, json!({ "values": vec![41.5; 4000] })))
            .expect("serialise");
        let frame = encode(&payload).expect("encode");
        for piece in frame.chunks(frame.len().div_ceil(200)) {
            script.queued.borrow_mut().push_back(piece.to_vec());
        }
        let mut client = Client::new(script);

        let started = Instant::now();
        let answer: Value = client
            .call("sensors.history", json!({}), Duration::from_secs(30))
            .expect("the answer");
        assert_eq!(answer["values"].as_array().map(Vec::len), Some(4000));
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
    }

    /// A frame that is not JSON is a protocol error, not silence.
    #[test]
    fn a_frame_that_is_not_json_is_said() {
        let script = Script::default();
        script
            .queued
            .borrow_mut()
            .push_back(encode(b"not json").expect("encode"));
        let mut client = Client::new(script);

        assert!(matches!(
            client.next_notification(Duration::ZERO),
            Err(ClientError::Protocol(Unexpected::Json(_)))
        ));
    }

    /// Notifications nobody reads are kept up to a bound, the oldest given
    /// up first.
    #[test]
    fn the_notifications_kept_have_a_bound() {
        // All of it in one read, as a busy pipe would hand it over.
        let mut burst = Vec::new();
        for seq in 0..MAX_WAITING + 5 {
            let frame = Notification::new("sensors.frame", json!({ "seq": seq }));
            burst.extend(encode(&serde_json::to_vec(&frame).expect("serialise")).expect("encode"));
        }
        let answer = response(1, json!({ "cycles": 7 }));
        burst.extend(encode(&serde_json::to_vec(&answer).expect("serialise")).expect("encode"));
        let script = Script::default();
        script.queued.borrow_mut().push_back(burst);
        let mut client = Client::new(script);

        let _: Value = client
            .call("system.status", json!({}), Duration::from_secs(5))
            .expect("an answer");
        assert_eq!(client.waiting.len(), MAX_WAITING);
        let oldest = client
            .next_notification(Duration::ZERO)
            .expect("no failure")
            .expect("one kept");
        assert_eq!(oldest.params["seq"], 5, "the first five were given up");
    }

    #[test]
    fn a_call_gets_its_own_answer() {
        let script = Script::default();
        script.will_answer(&response(1, json!({ "cycles": 7 })));
        let mut client = Client::new(script);

        let answer: Value = client
            .call("system.status", json!({}), Duration::from_secs(1))
            .expect("an answer");
        assert_eq!(answer["cycles"], 7);
    }

    /// An answer that does not fit the type asked for keeps what was wrong
    /// with it as its source. It used to be flattened into a string.
    #[test]
    fn an_answer_of_the_wrong_shape_keeps_why() {
        let script = Script::default();
        script.will_answer(&response(1, json!({ "cycles": "seven" })));
        let mut client = Client::new(script);

        let answer =
            client.call::<crate::SystemStatus>("system.status", json!({}), Duration::from_secs(1));
        let Err(error @ ClientError::Protocol(Unexpected::Json(_))) = answer else {
            panic!("expected a protocol error from JSON, got {answer:?}");
        };
        let source = std::error::Error::source(&error).expect("a source");
        assert!(source.is::<Unexpected>(), "{source}");
    }

    #[test]
    fn a_frame_arriving_mid_call_is_kept_rather_than_mistaken_for_the_answer() {
        // The failure this client is shaped around. On a busy machine a frame
        // between the request and its answer is the normal case, not a rare
        // one.
        let script = Script::default();
        script.will_answer(&Notification::new("sensors.frame", json!({ "seq": 41 })));
        script.will_answer(&response(1, json!({ "cycles": 7 })));
        let mut client = Client::new(script);

        let answer: Value = client
            .call("system.status", json!({}), Duration::from_secs(1))
            .expect("an answer");
        assert_eq!(answer["cycles"], 7, "the frame was taken for the answer");

        let kept = client
            .next_notification(Duration::ZERO)
            .expect("no failure")
            .expect("the frame should have been kept");
        assert_eq!(kept.method, "sensors.frame");
        assert_eq!(kept.params["seq"], 41);
    }

    #[test]
    fn a_frame_that_arrives_with_nothing_in_flight_is_delivered() {
        // What a subscriber does all day: no request outstanding, just
        // waiting. An earlier version of this client pulled the bytes in and
        // never decoded them here, so the frames only appeared as a side
        // effect of the next call - which for `hwcockpit watch` meant none at
        // all. Found by running it, not by reading it.
        let script = Script::default();
        script.will_answer(&Notification::new("sensors.frame", json!({ "seq": 3 })));
        let mut client = Client::new(script);

        let frame = client
            .next_notification(Duration::from_millis(100))
            .expect("no failure")
            .expect("the frame should have arrived");
        assert_eq!(frame.method, "sensors.frame");
        assert_eq!(frame.params["seq"], 3);
    }

    #[test]
    fn one_look_can_yield_several_frames() {
        // A slow reader falls behind and the service keeps sending. Every one
        // of them has to come out, in order.
        let script = Script::default();
        for seq in 1..=3 {
            script.will_answer(&Notification::new("sensors.frame", json!({ "seq": seq })));
        }
        let mut client = Client::new(script);

        for seq in 1..=3 {
            let frame = client
                .next_notification(Duration::from_millis(100))
                .expect("no failure")
                .expect("a frame");
            assert_eq!(frame.params["seq"], seq);
        }
    }

    #[test]
    fn an_answer_to_an_older_request_does_not_end_the_wait() {
        // Can only happen if a call timed out and its answer arrived later.
        // Taking it would answer the new question with the old reply.
        let script = Script::default();
        script.will_answer(&response(1, json!({ "stale": true })));
        script.will_answer(&response(2, json!({ "cycles": 9 })));
        let mut client = Client::new(script);
        client.next_id = 2;

        let answer: Value = client
            .call("system.status", json!({}), Duration::from_secs(1))
            .expect("an answer");
        assert_eq!(answer["cycles"], 9);
    }

    #[test]
    fn a_refusal_comes_back_as_a_refusal() {
        let script = Script::default();
        script.will_answer(&Response::failed(
            Some(Id::Number(1)),
            RpcError::new(-32601, "method_not_found"),
        ));
        let mut client = Client::new(script);

        let error = client
            .call::<Value>("preview.set", json!({}), Duration::from_secs(1))
            .expect_err("a refusal");
        let ClientError::Refused(refusal) = error else {
            panic!("expected a refusal, got {error}");
        };
        assert_eq!(refusal.message, "method_not_found");
    }

    #[test]
    fn a_service_that_says_nothing_is_given_up_on() {
        // Not a hang: a command that waits forever on a service that is not
        // answering is worse than one that says so.
        let mut client = Client::new(Script::default());
        let error = client
            .call::<Value>("session.ping", json!({}), Duration::from_millis(30))
            .expect_err("a timeout");
        assert!(matches!(error, ClientError::Timeout(_)), "{error}");
    }

    #[test]
    fn the_greeting_says_which_protocol_this_build_speaks() {
        let script = Script::default();
        script.will_answer(&response(
            1,
            json!({
                "protocol": PROTOCOL_VERSION,
                "server": "0.1.0",
                "user": "PC\\Bediener",
                "rights": ["read"]
            }),
        ));
        let mut client = Client::new(script);

        let hello = client
            .hello(
                ClientInfo {
                    kind: ClientKind::Cli,
                    name: "hwcockpit".to_owned(),
                    version: "0.1.0".to_owned(),
                },
                Duration::from_secs(1),
            )
            .expect("a greeting");
        assert_eq!(hello.user, "PC\\Bediener");

        let asked = &client.transport.requests()[0];
        assert_eq!(asked.jsonrpc, JSONRPC);
        assert_eq!(asked.method, "session.hello");
        assert_eq!(
            asked.params.as_ref().expect("parameters")["protocol"],
            PROTOCOL_VERSION
        );
    }

    #[test]
    fn each_request_gets_an_identifier_of_its_own() {
        let script = Script::default();
        script.will_answer(&response(1, json!({})));
        script.will_answer(&response(2, json!({})));
        let mut client = Client::new(script);

        let _: Value = client
            .call("session.ping", json!({}), Duration::from_secs(1))
            .expect("first");
        let _: Value = client
            .call("session.ping", json!({}), Duration::from_secs(1))
            .expect("second");

        let asked = client.transport.requests();
        assert_eq!(asked[0].id, Some(Id::Number(1)));
        assert_eq!(asked[1].id, Some(Id::Number(2)));
    }
}
