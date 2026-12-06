// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The JSON-RPC 2.0 envelope.
//!
//! Deliberately not a JSON-RPC library. What the protocol needs is a request,
//! a response, an error and a notification, and writing them out here keeps
//! the wire format under the project's own control - including the parts a
//! general library would be lenient about and this one is not
//! (`docs/02-architecture/ipc.md`).

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The only version string this speaks.
pub const JSONRPC: &str = "2.0";

/// Identifier of a request, echoed in its response.
///
/// JSON-RPC allows a number or a string. Both are carried through unchanged
/// rather than normalised: the client chose it, and it is the client that has
/// to recognise it again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub enum Id {
    /// A number, which is what every HardwareCockpit client uses.
    Number(i64),
    /// A string, which the specification allows.
    Text(String),
}

/// A call from a client.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct Request {
    /// Must be `2.0`.
    pub jsonrpc: String,
    /// Absent for a notification from the client, which this service ignores.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<Id>,
    /// The method being called.
    pub method: String,
    /// Its parameters, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

/// What went wrong.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct RpcError {
    /// One of the codes in [`crate::protocol::error_code`] or a standard one.
    pub code: i32,
    /// A short, language-neutral name.
    ///
    /// The service does not translate. The interface does (NF-012), which is
    /// why this is a name like `unauthorized` rather than a sentence.
    pub message: String,
    /// Whatever the error needs to be acted on: the missing right, the current
    /// revision, the failing path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl RpcError {
    /// The code as a client reads it, with one this build does not know
    /// kept as [`crate::protocol::ErrorCode::Unknown`] (ADR-0086).
    pub fn kind(&self) -> crate::protocol::ErrorCode {
        crate::protocol::ErrorCode::from(self.code)
    }

    /// An error with nothing to add.
    pub fn new(code: i32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }

    /// An error carrying something the client can act on.
    pub fn with_data(code: i32, message: impl Into<String>, data: Value) -> Self {
        Self {
            code,
            message: message.into(),
            data: Some(data),
        }
    }
}

/// The answer to a [`Request`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct Response {
    /// Must be `2.0`.
    pub jsonrpc: String,
    /// The identifier of the request being answered.
    ///
    /// Null when the request could not be parsed far enough to find one, which
    /// is what the specification asks for.
    pub id: Option<Id>,
    /// Present when the call succeeded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    /// Present when it did not. Never both.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

impl Response {
    /// A successful answer.
    pub fn ok(id: Option<Id>, result: Value) -> Self {
        Self {
            jsonrpc: JSONRPC.to_owned(),
            id,
            result: Some(result),
            error: None,
        }
    }

    /// A failed one.
    pub fn failed(id: Option<Id>, error: RpcError) -> Self {
        Self {
            jsonrpc: JSONRPC.to_owned(),
            id,
            result: None,
            error: Some(error),
        }
    }
}

/// A message from the service that answers nothing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(not(feature = "internal"), non_exhaustive)]
pub struct Notification {
    /// Must be `2.0`.
    pub jsonrpc: String,
    /// What is being reported.
    pub method: String,
    /// Its content.
    pub params: Value,
}

impl Notification {
    /// Builds a notification.
    pub fn new(method: impl Into<String>, params: Value) -> Self {
        Self {
            jsonrpc: JSONRPC.to_owned(),
            method: method.into(),
            params,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_request_reads_the_way_the_documentation_writes_it() {
        let text = r#"{"jsonrpc":"2.0","id":1,"method":"session.ping"}"#;
        let request: Request = serde_json::from_str(text).unwrap();

        assert_eq!(request.jsonrpc, JSONRPC);
        assert_eq!(request.id, Some(Id::Number(1)));
        assert_eq!(request.method, "session.ping");
        assert!(request.params.is_none());
    }

    #[test]
    fn a_string_identifier_comes_back_as_a_string() {
        // Carried through rather than normalised: the client has to recognise
        // its own identifier.
        let text = r#"{"jsonrpc":"2.0","id":"abc","method":"session.ping"}"#;
        let request: Request = serde_json::from_str(text).unwrap();
        assert_eq!(request.id, Some(Id::Text("abc".to_owned())));

        let answer = Response::ok(request.id, json!({}));
        let written = serde_json::to_string(&answer).unwrap();
        assert!(written.contains(r#""id":"abc""#), "{written}");
    }

    #[test]
    fn a_response_carries_either_a_result_or_an_error() {
        let good = serde_json::to_value(Response::ok(Some(Id::Number(1)), json!({"a":1}))).unwrap();
        assert!(good.get("result").is_some());
        assert!(good.get("error").is_none(), "{good}");

        let bad = serde_json::to_value(Response::failed(
            Some(Id::Number(1)),
            RpcError::new(-32601, "method_not_found"),
        ))
        .unwrap();
        assert!(bad.get("result").is_none(), "{bad}");
        assert!(bad.get("error").is_some());
    }

    #[test]
    fn an_unparseable_request_is_answered_with_a_null_identifier() {
        // What the specification asks for, and the only honest answer: the
        // identifier could not be read.
        let answer = Response::failed(None, RpcError::new(-32700, "parse_error"));
        let written = serde_json::to_value(&answer).unwrap();
        assert_eq!(written.get("id"), Some(&Value::Null), "{written}");
    }

    #[test]
    fn a_deeply_nested_message_is_refused_before_it_can_recurse() {
        // The security model names a depth limit (3.3, "Eingaben"). It is not
        // the project's own: `serde_json` stops at 128 levels unless the `unbounded_depth`
        // feature is on, and it is not. A borrowed default is not a promise,
        // so this holds it in place - if a dependency update ever lifts it,
        // or someone switches the feature on, this test says so rather than
        // the service overflowing its stack on a message anyone may send.
        let deep = format!("{}{}", "[".repeat(1024), "]".repeat(1024));
        let text = format!(r#"{{"jsonrpc":"2.0","id":1,"method":"x","params":{deep}}}"#);

        let refused = serde_json::from_str::<Request>(&text);

        assert!(refused.is_err(), "1024 levels of nesting were accepted");
    }

    #[test]
    fn an_unknown_field_is_ignored_rather_than_refused() {
        // Tolerance between versions, and written down because the security
        // model claimed the opposite until 2026-09-30: a newer client may send
        // a field this service has never heard of, and the request still
        // arrives.
        //
        // It is safe here for one reason, which is worth stating: every reader
        // honours the same fields. Lenient parsing becomes a vulnerability when
        // a second reader honours a field the first one skipped. The daemon
        // reads a request twice - its envelope first, without keeping the
        // parameters, and the whole once the request is let through (`Envelope`
        // in `crates/hwcockpitd/src/ipc/transport.rs`) - and both readings take
        // these fields and skip the same unknown ones, and it acts on what it
        // got. `hwcockpit-config` is the other way round
        // (`deny_unknown_fields`), because a configuration file is written by
        // hand and a typo there should be refused, not silently dropped.
        let text = r#"{"jsonrpc":"2.0","id":1,"method":"session.ping","whatever":42}"#;

        let request: Request = serde_json::from_str(text).expect("the request was refused");

        assert_eq!(request.method, "session.ping");
    }

    #[test]
    fn a_notification_has_no_identifier_at_all() {
        let frame = Notification::new("sensors.frame", json!({"seq": 1}));
        let written = serde_json::to_value(&frame).unwrap();
        assert!(written.get("id").is_none(), "{written}");
        assert_eq!(written["method"], "sensors.frame");
    }
}
