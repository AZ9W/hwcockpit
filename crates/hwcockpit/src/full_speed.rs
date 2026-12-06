// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `hwcockpit full-speed` - every fan at 100 %, in a run whose saved
//! hardware state could not be read (`controls.full`, ADR-0223).
//!
//! The way out the window offers under its band "Der gespeicherte
//! Hardwarezustand ist unlesbar", for a console: the service writes nothing
//! in such a run, and an earlier run of this boot may have left fans in
//! manual mode at whatever duty it last wrote. Asked as the window asks it,
//! without a question first - it is an emergency's button there, and a
//! question nobody is there to answer would hang a script here (decided on
//! 2026-11-12). The right to manage, which the service asks for it,
//! is said before the service refuses.
//!
//! What was asked is all the answer says: the loop does it at the top of
//! its next pass, and `hwcockpit status` says "Alle auf 100 %" once it is
//! done.

use hwcockpit_ipc::methods::{ControlsFull, Nothing};
use hwcockpit_ipc::{Client, ClientError, HelloResult, Right, RpcError, Transport};
use serde_json::Value;

use crate::connection::{ANSWER_WITHIN, Problem};
use crate::words::{Deed, speech};

/// Asks for every fan at full and says what came of it.
pub(crate) fn run<T: Transport>(
    client: &mut Client<T>,
    greeting: &HelloResult,
) -> Result<(), Problem> {
    let words = speech();
    if !greeting.rights.contains(&Right::Manage) {
        eprintln!("{}", words.needs_right(Deed::FullSpeed));
        eprintln!(
            "{}",
            words.then_as_administrator(Some("hwcockpit full-speed"))
        );
        return Err(Problem::Failed);
    }
    match client.ask::<ControlsFull>(&Nothing {}, ANSWER_WITHIN) {
        Ok(_) => {
            say!("{}", words.full_speed_asked());
            Ok(())
        }
        Err(ClientError::Refused(error)) if not_unreadable(&error) => {
            eprintln!("{}", words.full_speed_not_unreadable());
            Err(Problem::Failed)
        }
        Err(other) => Err(other.into()),
    }
}

/// Whether the service refused because this run's state could be read.
fn not_unreadable(error: &RpcError) -> bool {
    error.message == "unsupported"
        && error
            .data
            .as_ref()
            .and_then(|data| data.get("reason"))
            .and_then(Value::as_str)
            == Some("not_unreadable")
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex, PoisonError};

    use hwcockpit_ipc::{Id, Request, Response, encode, error_code};
    use serde_json::json;

    use super::*;

    /// A service that answers each request with the next answer queued,
    /// and keeps what it was asked.
    #[derive(Debug, Default)]
    struct Script {
        answers: VecDeque<Result<Value, RpcError>>,
        sent: Arc<Mutex<Vec<String>>>,
        waiting: VecDeque<Vec<u8>>,
    }

    impl Transport for Script {
        fn send(&self, bytes: &[u8]) -> Result<(), std::io::Error> {
            // The length prefix of the frame, then the request.
            if let Some(request) = bytes
                .get(4..)
                .and_then(|body| serde_json::from_slice::<Request>(body).ok())
            {
                self.sent
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(request.method);
            }
            Ok(())
        }

        fn receive(&mut self, out: &mut Vec<u8>) -> Result<usize, std::io::Error> {
            if self.waiting.is_empty()
                && let Some(answer) = self.answers.pop_front()
            {
                let id = Some(Id::Number(1));
                let response = match answer {
                    Ok(result) => Response::ok(id, result),
                    Err(error) => Response::failed(id, error),
                };
                let payload = serde_json::to_vec(&response).expect("serialise");
                self.waiting.push_back(encode(&payload).expect("encode"));
            }
            Ok(self.waiting.pop_front().map_or(0, |frame| {
                out.extend_from_slice(&frame);
                frame.len()
            }))
        }
    }

    fn greeting(rights: Vec<Right>) -> HelloResult {
        HelloResult {
            protocol: hwcockpit_ipc::PROTOCOL_VERSION,
            server: "test".to_owned(),
            user: "test".to_owned(),
            rights,
        }
    }

    fn client(answer: Result<Value, RpcError>) -> (Client<Script>, Arc<Mutex<Vec<String>>>) {
        let script = Script {
            answers: VecDeque::from([answer]),
            ..Script::default()
        };
        let sent = Arc::clone(&script.sent);
        (Client::new(script), sent)
    }

    /// ADR-0223: with the right to manage it asks `controls.full` at
    /// once and ends well; without it, it asks nothing and fails.
    #[test]
    fn it_asks_at_once_with_the_right_to_manage_and_not_without() {
        let managing = greeting(vec![Right::Read, Right::Operate, Right::Manage]);
        let (mut asking, sent) = client(Ok(json!({ "asked": true })));
        assert!(run(&mut asking, &managing).is_ok());
        assert_eq!(
            *sent.lock().unwrap_or_else(PoisonError::into_inner),
            ["controls.full"]
        );

        let operating = greeting(vec![Right::Read, Right::Operate]);
        let (mut refused, sent) = client(Ok(json!({ "asked": true })));
        assert!(matches!(
            run(&mut refused, &operating),
            Err(Problem::Failed)
        ));
        assert!(
            sent.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .is_empty()
        );
    }

    /// A run whose state could be read is said in the window's words and
    /// ends as a failure; any other refusal goes to the common report.
    #[test]
    fn a_refusal_ends_as_a_failure() {
        let managing = greeting(vec![Right::Manage]);
        let (mut readable, _) = client(Err(RpcError::with_data(
            error_code::UNSUPPORTED,
            "unsupported",
            json!({ "reason": "not_unreadable" }),
        )));
        assert!(matches!(
            run(&mut readable, &managing),
            Err(Problem::Failed)
        ));
        let (mut other, _) = client(Err(RpcError::new(error_code::UNAUTHORIZED, "unauthorized")));
        assert!(matches!(
            run(&mut other, &managing),
            Err(Problem::Conversation(ClientError::Refused(_)))
        ));
    }
}
