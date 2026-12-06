// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `hwcockpit consent <chip>` - agreeing to the first takeover of a chip behind
//! an EC window on this machine (ADR-0173).
//!
//! Such a chip is written through its embedded controller and was proven on
//! no machine; until somebody agrees, the service writes nothing to it - no
//! curve, no calibration, no proof run. This end says what the agreement is
//! about and sends it; the window asks the same question beside the outputs
//! that wait.
//!
//! `hwcockpit consent <chip> <output>` - agreeing to the takeover of one
//! output of a chip of an unproven family that nothing can check beforehand:
//! a pump, or an output without a speed signal (ADR-0252). The service
//! regulates it only once somebody has, or a proof run has passed on one of
//! the chip's fan outputs; `hwcockpit status` names such outputs under
//! "Wartet".
//!
//! A new consent takes the right to manage, and one given before is answered as
//! given (ADR-0262). The service judges which it is; refused for the right,
//! this says so and ends with its own exit code, [`UNAUTHORIZED`] - a window
//! without the right runs this command elevated, and an elevated process
//! started from a window has no console anybody reads.

use hwcockpit_ipc::exit_code::UNAUTHORIZED;
use hwcockpit_ipc::{Client, ClientError, ConsentGiven, RpcError, Transport};
use serde_json::json;

use crate::connection::{ANSWER_WITHIN, Problem};
use crate::words::{Deed, speech};

/// What `consent` was asked to agree to: a chip, or one output of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Asked {
    /// The chip, by its prefix.
    pub(crate) chip: String,
    /// The one output, for a consent to it alone (ADR-0252).
    pub(crate) control: Option<String>,
}

/// Reads `consent <chip> [<output>]`. The error is the sentence to show.
pub(crate) fn parse(arguments: &[String]) -> Result<Asked, String> {
    match arguments {
        [] => Err(speech().which_chip().to_owned()),
        [flag, ..] | [_, flag, ..] if flag.starts_with('-') => Err(speech().unknown_option(flag)),
        [chip] => Ok(Asked {
            chip: chip.clone(),
            control: None,
        }),
        [chip, control] => Ok(Asked {
            chip: chip.clone(),
            control: Some(control.clone()),
        }),
        [_, _, extra, ..] => Err(speech().extra_argument(extra)),
    }
}

/// Sends the agreement and says what follows from it.
pub(crate) fn give<T: Transport>(client: &mut Client<T>, asked: &Asked) -> Result<(), Problem> {
    let words = speech();
    let (question, deed, params) = match &asked.control {
        None => (
            words.consent_question(),
            Deed::Consent,
            json!({ "chip": asked.chip }),
        ),
        Some(control) => (
            words.output_consent_question(),
            Deed::OutputConsent,
            json!({ "chip": asked.chip, "control": control }),
        ),
    };
    say!("{question}");
    let given: ConsentGiven = match client.call("controls.consent", params, ANSWER_WITHIN) {
        Ok(given) => given,
        Err(ClientError::Refused(error)) if wants_manage(&error) => {
            eprintln!("{}", words.needs_right(deed));
            eprintln!("{}", words.then_as_administrator(None));
            return Err(Problem::Ending(UNAUTHORIZED));
        }
        Err(other) => return Err(other.into()),
    };
    match &given.control {
        None => {
            say!("{}", words.consented(&given.chip));
            say!("{}", words.consent_given_why());
        }
        Some(control) => {
            say!("{}", words.consented(control));
            say!("{}", words.output_consent_given_why());
        }
    }
    Ok(())
}

/// Whether the service refused for want of the right to manage
/// (`unauthorized` with `data.required` `manage`), as it refuses a new
/// consent or a first proof run to a session that may only operate
/// (ADR-0262).
pub(crate) fn wants_manage(error: &RpcError) -> bool {
    error.message == "unauthorized"
        && error
            .data
            .as_ref()
            .is_some_and(|data| data["required"] == "manage")
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::VecDeque;

    use hwcockpit_ipc::{Id, Request, Response, encode, error_code};
    use serde_json::Value;

    use super::*;

    /// A service that answers each request with the next answer queued, and
    /// keeps the methods it was asked.
    #[derive(Debug, Default)]
    pub(crate) struct Script {
        pub(crate) answers: VecDeque<Result<Value, RpcError>>,
        pub(crate) sent: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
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
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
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

    /// A client whose service answers once, so.
    pub(crate) fn answering(answer: Result<Value, RpcError>) -> Client<Script> {
        Client::new(Script {
            answers: VecDeque::from([answer]),
            ..Script::default()
        })
    }

    /// The refusal of a session that may only operate, for a new consent or
    /// a first proof run (ADR-0262).
    pub(crate) fn wanting_manage() -> RpcError {
        RpcError::with_data(
            error_code::UNAUTHORIZED,
            "unauthorized",
            json!({ "required": "manage" }),
        )
    }

    /// ADR-0262: a new consent refused for want of the right to manage ends
    /// with the exit code of its own, `UNAUTHORIZED`; a consent the service
    /// gives - a new one with the right, or one given before - ends well;
    /// any other refusal goes to the common report.
    /// A consent to the chip.
    fn chip(chip: &str) -> Asked {
        Asked {
            chip: chip.to_owned(),
            control: None,
        }
    }

    #[test]
    fn a_consent_refused_for_the_right_to_manage_ends_with_its_own_code() {
        let mut refused = answering(Err(wanting_manage()));
        assert!(matches!(
            give(&mut refused, &chip("lpc/nct6687d")),
            Err(Problem::Ending(UNAUTHORIZED))
        ));
        let mut given = answering(Ok(json!({ "chip": "lpc/nct6687d" })));
        assert!(give(&mut given, &chip("lpc/nct6687d")).is_ok());
        let mut unknown = answering(Err(RpcError::with_data(
            error_code::NOT_FOUND,
            "not_found",
            json!({ "chip": "lpc/x" }),
        )));
        assert!(matches!(
            give(&mut unknown, &chip("lpc/x")),
            Err(Problem::Conversation(ClientError::Refused(_)))
        ));
        // Refused for `operate`, the right the table names: as every
        // refusal, not as the one of the right to manage.
        let mut reader = answering(Err(RpcError::with_data(
            error_code::UNAUTHORIZED,
            "unauthorized",
            json!({ "required": "operate" }),
        )));
        assert!(matches!(
            give(&mut reader, &chip("lpc/nct6687d")),
            Err(Problem::Conversation(ClientError::Refused(_)))
        ));
    }

    /// ADR-0252: a consent to one output, refused for want of the right to
    /// manage, ends with the same exit code as a chip's; given, it ends well.
    #[test]
    fn a_consent_to_one_output_takes_the_right_to_manage_as_a_chip_s() {
        let pump = Asked {
            chip: "lpc/it8688e".to_owned(),
            control: Some("lpc/it8688e/control/2".to_owned()),
        };
        let mut refused = answering(Err(wanting_manage()));
        assert!(matches!(
            give(&mut refused, &pump),
            Err(Problem::Ending(UNAUTHORIZED))
        ));
        let mut given = answering(Ok(
            json!({ "chip": "lpc/it8688e", "control": "lpc/it8688e/control/2" }),
        ));
        assert!(give(&mut given, &pump).is_ok());
    }

    /// The words of the refusal name the deed and the right, in both
    /// languages (NF-012).
    #[test]
    fn the_refusal_names_the_consent_and_the_right_to_manage() {
        use crate::words::{English, German, Words};
        assert_eq!(
            German.needs_right(Deed::Consent),
            "Der ersten Übernahme eines Chips hinter einem EC-Fenster zustimmen darf nur eine Sitzung mit dem Recht „Verwalten“."
        );
        assert!(English.needs_right(Deed::Consent).contains("“Manage”"));
    }

    /// A chip is all a consent to the chip takes; a consent to one output
    /// names its chip and the output (ADR-0252), and nothing more.
    #[test]
    fn a_chip_is_all_it_takes_and_an_output_is_named_after_it() {
        assert_eq!(
            parse(&["lpc/nct6687d".to_owned()]),
            Ok(chip("lpc/nct6687d"))
        );
        assert_eq!(
            parse(&["lpc/it8688e".to_owned(), "lpc/it8688e/control/2".to_owned()]),
            Ok(Asked {
                chip: "lpc/it8688e".to_owned(),
                control: Some("lpc/it8688e/control/2".to_owned()),
            })
        );
        assert!(parse(&[]).is_err());
        assert!(parse(&["a".to_owned(), "--b".to_owned()]).is_err());
        assert!(parse(&["a".to_owned(), "b".to_owned(), "c".to_owned()]).is_err());
    }
}
