// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use hwcockpit_ipc::{Id, Response, encode};
use serde_json::Value;

use super::*;

fn arguments(words: &[&str]) -> Vec<String> {
    words.iter().map(|&word| word.to_owned()).collect()
}

/// A service that answers the test's queue in order, and keeps what it was
/// asked.
#[derive(Debug, Default)]
struct Script {
    answers: VecDeque<Vec<u8>>,
    asked: Arc<Mutex<Vec<Value>>>,
}

impl Script {
    fn will_answer(&mut self, id: i64, result: Value) {
        let response = Response::ok(Some(Id::Number(id)), result);
        let payload = serde_json::to_vec(&response).expect("serialise");
        self.answers.push_back(encode(&payload).expect("encode"));
    }

    fn will_refuse(&mut self, id: i64, code: i32, message: &str) {
        let response = Response::failed(
            Some(Id::Number(id)),
            hwcockpit_ipc::RpcError::new(code, message),
        );
        let payload = serde_json::to_vec(&response).expect("serialise");
        self.answers.push_back(encode(&payload).expect("encode"));
    }
}

impl Transport for Script {
    fn send(&self, bytes: &[u8]) -> Result<(), std::io::Error> {
        // A frame is a four byte length and the JSON (`codec.rs`).
        let request: Value = serde_json::from_slice(&bytes[4..]).expect("a request");
        self.asked.lock().expect("lock").push(request);
        Ok(())
    }

    fn receive(&mut self, out: &mut Vec<u8>) -> Result<usize, std::io::Error> {
        Ok(self.answers.pop_front().map_or(0, |frame| {
            out.extend_from_slice(&frame);
            frame.len()
        }))
    }
}

fn greeting(rights: &[&str]) -> HelloResult {
    serde_json::from_value(json!({
        "protocol": 1, "server": "test", "user": "PC\\x", "rights": rights
    }))
    .expect("a greeting")
}

/// The water loop's program, as the list says it.
fn program() -> Value {
    json!({ "id": "wasser-bruecke", "name": "Wasser-Brücke",
            "account": "S-1-5-21-1-2-3-1001", "validity_s": 30,
            "sensors": [{ "id": "wasser-ein", "name": "Wasser ein", "kind": "temperature" },
                        { "id": "pumpe", "name": "Pumpe", "kind": "speed" }] })
}

fn waiting() -> Value {
    let mut request = program();
    request["account_name"] = json!("PC\\wasser");
    request
}

/// Runs a command against a service answering the list and then these
/// decisions, and says what was asked of it, by method and parameters.
fn asked_of(
    list: Value,
    decisions: &[Value],
    rights: &[&str],
    asked: &Asked,
) -> (Result<(), Problem>, Vec<(String, Value)>) {
    let mut script = Script::default();
    script.will_answer(1, list);
    for (n, decision) in (2..).zip(decisions) {
        script.will_answer(n, decision.clone());
    }
    let seen = Arc::clone(&script.asked);
    let mut client = Client::new(script);
    let outcome = run(&mut client, &greeting(rights), asked);
    let seen = seen
        .lock()
        .expect("lock")
        .iter()
        .map(|request| {
            (
                request["method"].as_str().unwrap_or_default().to_owned(),
                request["params"].clone(),
            )
        })
        .collect();
    (outcome, seen)
}

#[test]
fn the_words_are_read() {
    assert_eq!(parse(&[]), Ok(Asked::List));
    assert_eq!(parse(&arguments(&["list"])), Ok(Asked::List));
    assert_eq!(
        parse(&arguments(&["allow", "wasser-bruecke"])),
        Ok(Asked::Allow("wasser-bruecke".to_owned()))
    );
    assert_eq!(
        parse(&arguments(&["deny", "w"])),
        Ok(Asked::Deny("w".to_owned()))
    );
    assert_eq!(
        parse(&arguments(&["revoke", "w"])),
        Ok(Asked::Revoke("w".to_owned()))
    );
    assert!(parse(&arguments(&["allow"])).is_err());
    assert!(parse(&arguments(&["allow", "a", "b"])).is_err());
    assert!(parse(&arguments(&["list", "a"])).is_err());
    assert!(parse(&arguments(&["erlauben", "a"])).is_err());
}

/// The list names the programs waiting first, with the way to decide, then
/// the ones allowed with the account's name where it is found.
#[test]
fn the_list_says_who_waits_and_who_is_allowed() {
    let consents: Consents = serde_json::from_value(json!({
        "granted": [program()], "pending": [waiting()]
    }))
    .expect("the consents");

    let lines = listed(&consents, |sid| {
        (sid == "S-1-5-21-1-2-3-1001").then(|| "PC\\wasser".to_owned())
    });

    assert_eq!(
        lines,
        [
            "Wartet: Wasser-Brücke (wasser-bruecke), Konto PC\\wasser, Werte gelten 30 s",
            "  Wasser ein (wasser-ein): Temperatur",
            "  Pumpe (pumpe): Drehzahl",
            "  Zulassen: hwcockpit external allow wasser-bruecke   \
             Ablehnen: hwcockpit external deny wasser-bruecke",
            "Zugelassen: Wasser-Brücke (wasser-bruecke), Konto PC\\wasser, Werte gelten 30 s",
            "  Wasser ein (wasser-ein): Temperatur",
            "  Pumpe (pumpe): Drehzahl",
        ]
    );
    let unnamed = listed(&consents, |_| None);
    assert!(
        unnamed[4].contains("Konto S-1-5-21-1-2-3-1001"),
        "{unnamed:?}"
    );

    let empty: Consents =
        serde_json::from_value(json!({ "granted": [], "pending": [] })).expect("the consents");
    assert_eq!(
        listed(&empty, |_| None),
        ["Kein Programm ist zugelassen, und keines wartet."]
    );
}

/// `allow` sends the decision for a program waiting, and nothing for one
/// allowed with nothing new.
#[test]
fn allow_decides_for_a_program_that_waits() {
    let (outcome, asked) = asked_of(
        json!({ "granted": [], "pending": [waiting()] }),
        &[json!({ "id": "wasser-bruecke", "granted": true, "revision": 5 })],
        &["read", "operate"],
        &Asked::Allow("wasser-bruecke".to_owned()),
    );
    assert!(outcome.is_ok());
    assert_eq!(
        asked[1],
        (
            "api.consents.decide".to_owned(),
            json!({ "id": "wasser-bruecke", "allow": true })
        )
    );

    let (outcome, asked) = asked_of(
        json!({ "granted": [program()], "pending": [] }),
        &[],
        &["read", "operate"],
        &Asked::Allow("wasser-bruecke".to_owned()),
    );
    assert!(outcome.is_ok());
    assert_eq!(asked.len(), 1, "nothing to decide");
}

/// ADR-0270: `revoke` sends `revoke: true` once - the service takes the
/// approval back and refuses what still waits with it -, for a program allowed
/// with a request waiting as for one with none, and for one that only waits.
#[test]
fn revoke_sends_one_decision_that_takes_everything_back() {
    let decisions = |asked: &[(String, Value)]| -> Vec<Value> {
        asked
            .iter()
            .filter(|(method, _)| method == "api.consents.decide")
            .map(|(_, params)| params.clone())
            .collect()
    };
    let one = [json!({ "id": "wasser-bruecke", "allow": false, "revoke": true })];
    for list in [
        json!({ "granted": [program()], "pending": [waiting()] }),
        json!({ "granted": [program()], "pending": [] }),
        json!({ "granted": [], "pending": [waiting()] }),
    ] {
        let (outcome, asked) = asked_of(
            list.clone(),
            &[json!({ "id": "wasser-bruecke", "granted": false, "revision": 6 })],
            &["read", "operate"],
            &Asked::Revoke("wasser-bruecke".to_owned()),
        );
        assert!(outcome.is_ok(), "{list}");
        assert_eq!(decisions(&asked), one, "{list}");
    }
}

/// ADR-0270: `deny` refuses a request with `allow: false` alone; where the
/// request left between the list and the decision, the service answers
/// `not_found`, which `deny` says as nothing waiting - the program may well be
/// allowed - and `revoke` and `allow` as neither allowed nor waiting.
#[test]
fn deny_refuses_a_request_only_and_says_a_request_gone_as_nothing_waiting() {
    let (outcome, asked) = asked_of(
        json!({ "granted": [program()], "pending": [waiting()] }),
        &[json!({ "id": "wasser-bruecke", "granted": true, "revision": 5 })],
        &["read", "operate"],
        &Asked::Deny("wasser-bruecke".to_owned()),
    );
    assert!(outcome.is_ok());
    assert_eq!(
        asked[1],
        (
            "api.consents.decide".to_owned(),
            json!({ "id": "wasser-bruecke", "allow": false })
        )
    );

    let mut script = Script::default();
    script.will_answer(1, json!({ "granted": [program()], "pending": [waiting()] }));
    script.will_refuse(2, hwcockpit_ipc::error_code::NOT_FOUND, "not_found");
    let mut client = Client::new(script);
    let outcome = run(
        &mut client,
        &greeting(&["read", "operate"]),
        &Asked::Deny("wasser-bruecke".to_owned()),
    );
    assert!(matches!(outcome, Err(Problem::Failed)));

    assert_eq!(
        Decision::Deny.not_found("p"),
        speech().not_waiting("p"),
        "deny: nothing waits"
    );
    assert_eq!(
        Decision::Deny.not_found("p"),
        "p wartet auf keine Entscheidung."
    );
    assert_eq!(Decision::Revoke.not_found("p"), speech().neither("p"));
    assert_eq!(Decision::Allow.not_found("p"), speech().neither("p"));
}

/// `deny` refuses a request and nothing else; a program that waits for
/// nothing is a failure, and so is any decision without the right to
/// operate - asked before anything is sent.
#[test]
fn a_decision_needs_something_to_decide_and_the_right() {
    let (outcome, asked) = asked_of(
        json!({ "granted": [program()], "pending": [] }),
        &[],
        &["read", "operate"],
        &Asked::Deny("wasser-bruecke".to_owned()),
    );
    assert!(matches!(outcome, Err(Problem::Failed)));
    assert_eq!(asked.len(), 1, "no approval taken back by deny");

    let (outcome, asked) = asked_of(
        json!({ "granted": [], "pending": [] }),
        &[],
        &["read", "operate"],
        &Asked::Revoke("pumpe".to_owned()),
    );
    assert!(matches!(outcome, Err(Problem::Failed)));
    assert_eq!(asked.len(), 1);

    let (outcome, asked) = asked_of(
        json!({ "granted": [], "pending": [waiting()] }),
        &[],
        &["read"],
        &Asked::Allow("wasser-bruecke".to_owned()),
    );
    assert!(matches!(outcome, Err(Problem::Failed)));
    assert_eq!(asked.len(), 1, "nothing sent without the right");
}
