// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A program that delivers sensors of its own (F-025, ADR-0214):
//! `external.register` and `external.push`, and the approvals,
//! `api.consents.list` and `api.consents.decide`.
//!
//! The program's two take the right "Read", which every account signed in
//! at the machine has: what keeps a program's values out of the curves is
//! the approval, not the right, and asking for an approval is what any
//! program may do. Giving one takes "Operate".

use std::time::Instant;

use hwcockpit_ipc::error_code as code;
use hwcockpit_ipc::{
    ConsentDecide, ConsentDecided, Consents, ExternalPush, ExternalPushed, ExternalRegister,
    ExternalRegistered, Id, Response, Right, RpcError,
};
use serde_json::json;
use tracing::{error, info};

use crate::external::{
    Account, EXTERNAL_DECLINED, EXTERNAL_GRANTED, EXTERNAL_REVOKED, approval_of,
};
use crate::ipc::handlers::config::{config_sealed, refused};
use crate::ipc::rights::{guarded, shows_account, unauthorized};
use crate::ipc::{Call, Service, Session, answered, params_of, to_value};
use crate::settings::PutError;

/// Answers `external.register` and `external.push`.
pub(in crate::ipc) fn delivered(
    service: &Service,
    session: &mut Session,
    request: &Call<'_>,
    id: Option<Id>,
) -> Response {
    if !session.may(Right::Read) {
        return unauthorized(id, Right::Read);
    }
    // Who the program runs as is what it is allowed under; a session the
    // pipe did not name has nobody to allow.
    let Some(account) = account_of(session) else {
        return Response::failed(
            id,
            RpcError::with_data(
                code::UNAUTHORIZED,
                "unauthorized",
                json!({ "reason": "account_unknown" }),
            ),
        );
    };
    let config = service.settings.current();
    if request.method == "external.register" {
        let asked: ExternalRegister = match params_of(request.params) {
            Ok(asked) => asked,
            Err(refusal) => return Response::failed(id, refusal),
        };
        // The request goes with this session (ADR-0268): its end takes it
        // off the list, at the end of `serve_connection` in `transport.rs`.
        match service
            .facts
            .external
            .register(&config, &account, session.id, &asked)
        {
            Ok(state) => {
                session.program = Some(asked.id);
                answered(id, to_value(&ExternalRegistered { state }))
            }
            Err(refusal) => Response::failed(id, refusal),
        }
    } else {
        let pushed: ExternalPush = match params_of(request.params) {
            Ok(pushed) => pushed,
            Err(refusal) => return Response::failed(id, refusal),
        };
        let Some(program) = session.program.as_deref() else {
            return Response::failed(
                id,
                RpcError::with_data(
                    code::CONSENT_REQUIRED,
                    "consent_required",
                    json!({ "reason": "not_registered" }),
                ),
            );
        };
        match service.facts.external.push(
            &config,
            &account,
            program,
            &pushed.values,
            Instant::now(),
        ) {
            Ok(taken) => answered(id, to_value(&ExternalPushed { taken })),
            Err(refusal) => Response::failed(id, refusal),
        }
    }
}

/// The answer of `api.consents.list` as `session` may see it: every account it
/// is not shown answered empty (ADR-0225) - the SID of a program allowed, the
/// SID and the name of one waiting.
fn listed(
    mut granted: Vec<hwcockpit_config::ApiClient>,
    mut pending: Vec<hwcockpit_ipc::ConsentRequest>,
    session: &Session,
) -> Consents {
    for client in &mut granted {
        if !shows_account(session, &client.account) {
            client.account.clear();
        }
    }
    for request in &mut pending {
        if !shows_account(session, &request.account) {
            request.account.clear();
            request.account_name.clear();
        }
    }
    Consents { granted, pending }
}

/// Answers `api.consents.list` and `api.consents.decide`.
pub(in crate::ipc) fn consents(
    service: &Service,
    session: &mut Session,
    request: &Call<'_>,
    id: Option<Id>,
) -> Response {
    if request.method == "api.consents.list" {
        return guarded(session, Right::Read, id, || {
            to_value(&listed(
                service.settings.current().api_clients,
                service.facts.external.waiting(),
                session,
            ))
        });
    }
    if !session.may(Right::Operate) {
        return unauthorized(id, Right::Operate);
    }
    let asked: ConsentDecide = match params_of(request.params) {
        Ok(asked) => asked,
        Err(refusal) => return Response::failed(id, refusal),
    };
    decided(service, session, &asked, id)
}

/// Carries a decision out: a request allowed goes into the approvals, one
/// refused is dropped, and an approval taken back leaves them - and its
/// sensors leave the layout with the next pass.
///
/// What a decision answers is said by it, not found by what waits
/// (ADR-0270):
///
/// - `allow: true` allows a request that waits; with none waiting, a program
///   allowed is answered as allowed and nothing changes, any other is
///   `not_found`.
/// - `allow: false` refuses a request that waits and nothing else: a
///   program allowed that asks for more keeps what it has. With none
///   waiting it is `not_found` and changes nothing - the request may have
///   left with its connection (ADR-0268) while the question stood, and
///   "Ablehnen" must not take an approval back.
/// - `revoke: true` takes the approval back and refuses a request of the
///   program still waiting with it, in one call. A program not allowed
///   that waits has its request refused and is answered `granted: false`,
///   as the two calls the window and the command line sent before did; one
///   neither allowed nor waiting is `not_found`. With `allow: true` it is
///   `invalid_params`: one call does not allow and take back at once.
fn decided(
    service: &Service,
    session: &mut Session,
    asked: &ConsentDecide,
    id: Option<Id>,
) -> Response {
    if asked.allow && asked.revoke {
        return Response::failed(
            id,
            RpcError::with_data(
                code::INVALID_PARAMS,
                "invalid_params",
                json!({ "problem": "revoke: only with allow false" }),
            ),
        );
    }
    let config = service.settings.current();
    let allowed = config
        .api_clients
        .iter()
        .any(|client| client.id == asked.id);
    let waiting = service
        .facts
        .external
        .waiting()
        .into_iter()
        .find(|request| request.id == asked.id);
    let answer = |granted: bool, revision: u64| {
        answered(
            id.clone(),
            to_value(&ConsentDecided {
                id: asked.id.clone(),
                granted,
                revision,
            }),
        )
    };
    let refuse = |request: &hwcockpit_ipc::ConsentRequest| {
        service.facts.external.take(&asked.id);
        info!(
            code = EXTERNAL_DECLINED,
            program = asked.id.as_str(),
            name = request.name.as_str(),
            "a program was refused what it asked for (ADR-0214)"
        );
    };
    match (asked.allow, asked.revoke, waiting) {
        (true, _, Some(request)) => {
            let approval = approval_of(&request);
            let stored = amended(service, session, |config| {
                match config
                    .api_clients
                    .iter_mut()
                    .find(|client| client.id == approval.id)
                {
                    Some(client) => *client = approval,
                    None => config.api_clients.push(approval),
                }
            });
            let revision = match stored {
                Ok(revision) => revision,
                Err(refusal) => return refusal(id),
            };
            service.facts.external.take(&asked.id);
            info!(
                code = EXTERNAL_GRANTED,
                program = asked.id.as_str(),
                name = request.name.as_str(),
                sensors = request.sensors.len(),
                "a program may deliver sensors of its own (ADR-0214)"
            );
            answer(true, revision)
        }
        (true, _, None) if allowed => answer(true, config.revision),
        (false, false, Some(request)) => {
            refuse(&request);
            answer(allowed, config.revision)
        }
        (false, true, waiting) if allowed => {
            // Stored first: a take-back the configuration refuses leaves the
            // request waiting as well.
            let stored = amended(service, session, |config| {
                config.api_clients.retain(|client| client.id != asked.id);
            });
            let revision = match stored {
                Ok(revision) => revision,
                Err(refusal) => return refusal(id),
            };
            if let Some(request) = waiting {
                refuse(&request);
            }
            service.facts.external.forget(&asked.id);
            info!(
                code = EXTERNAL_REVOKED,
                program = asked.id.as_str(),
                "a program's approval was taken back - its sensors leave (ADR-0214)"
            );
            answer(false, revision)
        }
        (false, true, Some(request)) => {
            refuse(&request);
            answer(false, config.revision)
        }
        _ => Response::failed(
            id,
            RpcError::with_data(code::NOT_FOUND, "not_found", json!({ "id": asked.id })),
        ),
    }
}

/// A refusal waiting for the request's id.
type Refusal = Box<dyn FnOnce(Option<Id>) -> Response>;

/// Changes the approvals in the configuration as `session`'s account, and
/// says the revision it has now - which is not news to that session.
fn amended(
    service: &Service,
    session: &mut Session,
    change: impl FnOnce(&mut hwcockpit_config::Config),
) -> Result<u64, Refusal> {
    let writable = match service.settings.writable() {
        Ok(writable) => writable,
        Err(sealed) => return Err(Box::new(move |id| config_sealed(id, &sealed))),
    };
    match writable.amend(&session.user, change) {
        Ok(revision) => {
            session.known_revision = revision;
            Ok(revision)
        }
        // The configuration's check refuses it - an approval past the
        // limits, most likely, from a file edited by hand meanwhile.
        Err(PutError::Invalid { issues } | PutError::Warned { issues }) => {
            Err(Box::new(move |id| refused(id, &issues)))
        }
        Err(PutError::Conflict { .. }) => Err(Box::new(|id| {
            Response::failed(id, RpcError::new(code::CONFLICT, "conflict"))
        })),
        Err(PutError::Sealed(sealed)) => Err(Box::new(move |id| config_sealed(id, &sealed))),
        Err(PutError::Store(problem)) => {
            error!(problem = %problem, "the configuration could not be written");
            Err(Box::new(|id| {
                Response::failed(id, RpcError::new(code::INTERNAL_ERROR, "internal_error"))
            }))
        }
    }
}

/// The account on the other end, by SID and by name, as the pipe found it.
fn account_of(session: &Session) -> Option<Account> {
    let identity = session.identity.as_ref()?;
    let sid = identity.sids.first()?.clone();
    Some(Account {
        sid,
        name: identity.user.clone(),
    })
}

#[cfg(test)]
mod tests {
    use hwcockpit_engine::backend::SensorSource;
    use hwcockpit_ipc::error_code as code;
    use hwcockpit_ipc::{Request, Right};
    use serde_json::{Value, json};

    use crate::ipc::tests::{request, service};
    use crate::ipc::{After, Session, dispatch};

    const SID: &str = "S-1-5-21-1-2-3-1001";

    /// A greeted session of an ordinary account, as the pipe makes one.
    fn program() -> Session {
        let identity = hwcockpit_platform::pipe::ClientIdentity {
            user: r"PC\wasser".to_owned(),
            administrator: false,
            elevated: false,
            sids: vec![SID.to_owned()],
        };
        let mut session = Session::new(identity.user.clone(), vec![Right::Read], 0).of(identity);
        session.greeted = true;
        session
    }

    fn registration() -> Request {
        request(
            "external.register",
            json!({ "id": "wasser-bruecke", "name": "Wasser-Brücke",
                    "sensors": [{ "id": "wasser-ein", "name": "Wasser ein",
                                  "kind": "temperature" }] }),
        )
    }

    fn push() -> Request {
        request("external.push", json!({ "values": { "wasser-ein": 31.5 } }))
    }

    fn error_of(answer: &hwcockpit_ipc::Response) -> (i32, String, Option<Value>) {
        let error = answer.error.clone().expect("refused");
        (error.code, error.message, error.data)
    }

    /// ADR-0214: a program registers with the right "Read", waits, and its
    /// values are refused until it is allowed; then they are taken.
    #[test]
    fn a_program_registers_waits_and_delivers_once_allowed() {
        let (service, _scratch) = service();
        let mut session = program();

        let (answer, after) = dispatch(&service, &mut session, &registration());
        assert_eq!(after, After::Continue);
        assert_eq!(
            answer.result,
            Some(json!({ "state": "pending" })),
            "{answer:?}"
        );
        assert_eq!(session.program.as_deref(), Some("wasser-bruecke"));

        let (answer, after) = dispatch(&service, &mut session, &push());
        assert_eq!(
            after,
            After::Continue,
            "a refused push keeps the connection"
        );
        assert_eq!(error_of(&answer).0, code::CONSENT_REQUIRED);

        // Allowed as `api.consents.decide` will allow it: the request as it
        // was asked, into the approvals.
        let approval = crate::external::approval_of(&service.facts.external.waiting()[0]);
        service
            .settings
            .writable()
            .expect("writable")
            .amend("test", |config| config.api_clients = vec![approval])
            .expect("stored");

        let (answer, _) = dispatch(&service, &mut session, &push());
        assert_eq!(answer.result, Some(json!({ "taken": 1 })), "{answer:?}");
        let (answer, _) = dispatch(&service, &mut session, &push());
        assert_eq!(error_of(&answer).1, "too_often");

        let (answer, _) = dispatch(&service, &mut session, &registration());
        assert_eq!(
            answer.result,
            Some(json!({ "state": "granted" })),
            "{answer:?}"
        );
    }

    /// A push before the session said which program it is has no program
    /// to be allowed.
    #[test]
    fn a_push_before_the_registration_is_refused() {
        let (service, _scratch) = service();
        let (answer, _) = dispatch(&service, &mut program(), &push());

        let (code, message, data) = error_of(&answer);
        assert_eq!(
            (code, message.as_str()),
            (code::CONSENT_REQUIRED, "consent_required")
        );
        assert_eq!(data, Some(json!({ "reason": "not_registered" })));
    }

    /// A session the pipe did not name has no account to be allowed under.
    #[test]
    fn a_session_without_an_account_cannot_register() {
        let (service, _scratch) = service();
        let mut session = Session::new(r"PC\x".to_owned(), vec![Right::Read], 0);
        session.greeted = true;

        let (answer, _) = dispatch(&service, &mut session, &registration());

        let (code, _, data) = error_of(&answer);
        assert_eq!(code, code::UNAUTHORIZED);
        assert_eq!(data, Some(json!({ "reason": "account_unknown" })));
        assert_eq!(service.facts.external.waiting().len(), 0);
        assert_eq!(session.program, None);
    }

    /// A refused registration does not tie the session to the program.
    #[test]
    fn a_refused_registration_names_no_program() {
        let (service, _scratch) = service();
        let mut session = program();
        let (answer, _) = dispatch(
            &service,
            &mut session,
            &request(
                "external.register",
                json!({ "id": "Wasser", "name": "W",
                        "sensors": [{ "id": "a", "name": "A", "kind": "flow" }] }),
            ),
        );

        assert_eq!(error_of(&answer).0, code::INVALID_PARAMS);
        assert_eq!(session.program, None);
    }

    /// ADR-0268: the third program of one account to wait is refused with
    /// `limit_reached` and `data.per_account` 2 beside `data.max`, and the
    /// session stays the program it was.
    #[test]
    fn an_account_s_third_program_waiting_is_refused_with_its_share() {
        let (service, _scratch) = service();
        let mut session = program();
        let named = |id: &str| {
            request(
                "external.register",
                json!({ "id": id, "name": "W",
                        "sensors": [{ "id": "a", "name": "A", "kind": "flow" }] }),
            )
        };
        for id in ["eins", "zwei"] {
            let (answer, _) = dispatch(&service, &mut session, &named(id));
            assert_eq!(
                answer.result,
                Some(json!({ "state": "pending" })),
                "{answer:?}"
            );
        }

        let (answer, after) = dispatch(&service, &mut session, &named("drei"));

        assert_eq!(after, After::Continue, "a refusal keeps the connection");
        let (code, message, data) = error_of(&answer);
        assert_eq!(
            (code, message.as_str()),
            (code::LIMIT_REACHED, "limit_reached")
        );
        assert_eq!(data, Some(json!({ "max": 8, "per_account": 2 })));
        assert_eq!(session.program.as_deref(), Some("zwei"));
        assert_eq!(service.facts.external.waiting().len(), 2);
    }

    /// A greeted session that may operate.
    fn operator() -> Session {
        let mut session = Session::new(
            r"PC\operator".to_owned(),
            vec![Right::Read, Right::Operate],
            0,
        );
        session.greeted = true;
        session
    }

    fn decide(id: &str, allow: bool) -> Request {
        request("api.consents.decide", json!({ "id": id, "allow": allow }))
    }

    /// A take-back (ADR-0270): `allow: false` with `revoke: true`.
    fn revoke(id: &str) -> Request {
        request(
            "api.consents.decide",
            json!({ "id": id, "allow": false, "revoke": true }),
        )
    }

    /// The service with the water loop's program waiting.
    fn asking() -> (crate::ipc::Service, crate::testing::Scratch) {
        let (service, scratch) = service();
        let (answer, _) = dispatch(&service, &mut program(), &registration());
        assert_eq!(answer.result, Some(json!({ "state": "pending" })));
        (service, scratch)
    }

    /// ADR-0214: whoever may read sees the programs allowed and the ones
    /// waiting.
    #[test]
    fn the_consents_list_what_is_allowed_and_what_waits() {
        let (service, _scratch) = asking();
        let mut reader = program();

        let (answer, _) = dispatch(
            &service,
            &mut reader,
            &request("api.consents.list", json!({})),
        );

        let listed = answer.result.expect("listed");
        assert_eq!(listed["granted"], json!([]));
        assert_eq!(listed["pending"][0]["id"], "wasser-bruecke");
        assert_eq!(listed["pending"][0]["account"], SID);
        assert_eq!(listed["pending"][0]["account_name"], r"PC\wasser");
    }

    /// ADR-0225: a session that may only read is shown no account but its own -
    /// in the list of approvals and in the configuration, whose answer says
    /// what was left out; a session that may operate is shown every one.
    #[test]
    fn a_reader_is_shown_no_account_but_its_own() {
        let (service, _scratch) = asking();
        let identity = hwcockpit_platform::pipe::ClientIdentity {
            user: r"PC\gast".to_owned(),
            administrator: false,
            elevated: false,
            sids: vec!["S-1-5-21-1-2-3-1002".to_owned()],
        };
        let mut stranger = Session::new(identity.user.clone(), vec![Right::Read], 0).of(identity);
        stranger.greeted = true;
        let list = request("api.consents.list", json!({}));

        let (answer, _) = dispatch(&service, &mut stranger, &list);
        let listed = answer.result.expect("listed");
        assert_eq!(listed["pending"][0]["id"], "wasser-bruecke");
        assert_eq!(listed["pending"][0]["account"], "");
        assert_eq!(listed["pending"][0]["account_name"], "");

        // Allowed, with an operator named besides.
        let (answer, _) = dispatch(&service, &mut operator(), &decide("wasser-bruecke", true));
        assert!(answer.error.is_none(), "{answer:?}");
        service
            .settings
            .writable()
            .expect("writable")
            .amend("test", |config| {
                config.security.operators = vec!["S-1-5-21-1-2-3-1003".to_owned()];
            })
            .expect("stored");

        let (answer, _) = dispatch(&service, &mut stranger, &list);
        assert_eq!(answer.result.expect("listed")["granted"][0]["account"], "");
        let get = request("config.get", json!({}));
        let (answer, _) = dispatch(&service, &mut stranger, &get);
        let read = answer.result.expect("read");
        assert_eq!(read["config"]["api_clients"][0]["account"], "");
        assert!(read["config"].get("security").is_none(), "{read}");
        assert_eq!(
            read["withheld"],
            json!(["security.operators", "api_clients[0].account"])
        );

        // The program's own account is its own to see; the operators are not.
        let (answer, _) = dispatch(&service, &mut program(), &get);
        let read = answer.result.expect("read");
        assert_eq!(read["config"]["api_clients"][0]["account"], SID);
        assert_eq!(read["withheld"], json!(["security.operators"]));

        // An operator is shown everything, and told of nothing left out.
        let (answer, _) = dispatch(&service, &mut operator(), &get);
        let read = answer.result.expect("read");
        assert_eq!(read["config"]["api_clients"][0]["account"], SID);
        assert_eq!(
            read["config"]["security"]["operators"],
            json!(["S-1-5-21-1-2-3-1003"])
        );
        assert!(read.get("withheld").is_none(), "{read}");
        let (answer, _) = dispatch(&service, &mut operator(), &list);
        assert_eq!(answer.result.expect("listed")["granted"][0]["account"], SID);
    }

    /// ADR-0214: allowing takes the request into the approvals, under the
    /// account it asked from, and the program delivers from then on; the
    /// change is not news to the session that made it.
    #[test]
    fn a_program_allowed_is_in_the_approvals_and_delivers() {
        let (service, _scratch) = asking();
        let mut session = operator();

        let (answer, _) = dispatch(&service, &mut session, &decide("wasser-bruecke", true));

        let revision = service.settings.revision();
        assert_eq!(
            answer.result,
            Some(json!({ "id": "wasser-bruecke", "granted": true, "revision": revision }))
        );
        assert_eq!(session.known_revision, revision);
        let config = service.settings.current();
        assert_eq!(config.api_clients.len(), 1);
        assert_eq!(config.api_clients[0].account, SID);
        assert_eq!(config.api_clients[0].sensors[0].id, "wasser-ein");
        assert_eq!(service.facts.external.waiting().len(), 0);

        let mut program = program();
        let (answer, _) = dispatch(&service, &mut program, &registration());
        assert_eq!(answer.result, Some(json!({ "state": "granted" })));
        let (answer, _) = dispatch(&service, &mut program, &push());
        assert_eq!(answer.result, Some(json!({ "taken": 1 })), "{answer:?}");

        // Allowed again with nothing waiting: nothing changes.
        let (answer, _) = dispatch(&service, &mut session, &decide("wasser-bruecke", true));
        assert_eq!(answer.result.expect("answered")["revision"], revision);
    }

    /// Decided with the steps: a program allowed that asks for more has its
    /// approval replaced by what it asks once allowed, and keeps what it has
    /// when that is refused.
    #[test]
    fn a_program_asking_for_more_is_replaced_or_kept() {
        let (service, _scratch) = asking();
        let mut session = operator();
        dispatch(&service, &mut session, &decide("wasser-bruecke", true));
        let more = more();
        let (answer, _) = dispatch(&service, &mut program(), &more);
        assert_eq!(answer.result, Some(json!({ "state": "pending" })));

        let (answer, _) = dispatch(&service, &mut session, &decide("wasser-bruecke", false));
        assert_eq!(answer.result.expect("answered")["granted"], true, "kept");
        assert_eq!(service.settings.current().api_clients[0].sensors.len(), 1);

        dispatch(&service, &mut program(), &more);
        dispatch(&service, &mut session, &decide("wasser-bruecke", true));
        let config = service.settings.current();
        assert_eq!(config.api_clients.len(), 1, "replaced, not added");
        assert_eq!(config.api_clients[0].sensors.len(), 2);
    }

    /// Decided with the steps: a request refused is dropped and nothing is
    /// stored; an approval taken back - with `revoke` since ADR-0270 -
    /// leaves the configuration, and the program's values with it.
    #[test]
    fn a_request_refused_is_dropped_and_an_approval_taken_back_leaves() {
        let (service, _scratch) = asking();
        let mut session = operator();
        let before = service.settings.revision();

        let (answer, _) = dispatch(&service, &mut session, &decide("wasser-bruecke", false));
        assert_eq!(
            answer.result,
            Some(json!({ "id": "wasser-bruecke", "granted": false, "revision": before }))
        );
        assert_eq!(service.facts.external.waiting().len(), 0);
        assert_eq!(service.settings.revision(), before, "nothing stored");

        dispatch(&service, &mut program(), &registration());
        dispatch(&service, &mut session, &decide("wasser-bruecke", true));
        let mut program = program();
        dispatch(&service, &mut program, &registration());
        dispatch(&service, &mut program, &push());
        let mut source = crate::external::ExternalSensors::new(
            service.facts.external.clone(),
            service.settings.clone(),
        );
        assert_eq!(source.enumerate().expect("enumerated").sensors.len(), 1);

        let (answer, _) = dispatch(&service, &mut session, &revoke("wasser-bruecke"));
        assert_eq!(answer.result.expect("answered")["granted"], false);
        assert_eq!(service.settings.current().api_clients.len(), 0);
        let (answer, _) = dispatch(&service, &mut program, &push());
        assert_eq!(error_of(&answer).0, code::CONSENT_REQUIRED);
        assert!(source.changed(), "the layout follows at once");
        assert_eq!(source.enumerate().expect("enumerated").sensors.len(), 0);

        // Allowed again, it starts without the value it sent before.
        dispatch(&service, &mut program, &registration());
        dispatch(&service, &mut session, &decide("wasser-bruecke", true));
        assert!(source.changed());
        source.enumerate().expect("enumerated");
        let mut readings = hwcockpit_engine::backend::Readings::new();
        source.read(&mut readings).expect("read");
        let sensor =
            hwcockpit_engine::model::SensorId::new("ext/wasser-bruecke/wasser-ein").expect("an id");
        assert_eq!(
            readings
                .get(&sensor)
                .and_then(hwcockpit_engine::model::SensorValue::as_valid),
            None,
            "forgotten when it was taken back"
        );
    }

    /// The water loop's program asking for a second sensor besides the one
    /// it may deliver.
    fn more() -> Request {
        request(
            "external.register",
            json!({ "id": "wasser-bruecke", "name": "Wasser-Brücke",
                    "sensors": [{ "id": "wasser-ein", "name": "Wasser ein", "kind": "temperature" },
                                { "id": "wasser-aus", "name": "Wasser aus", "kind": "temperature" }] }),
        )
    }

    /// ADR-0270: a refusal with nothing waiting changes nothing and is answered
    /// `not_found` - the approval stays, and with it the program's sensor and
    /// its value.
    #[test]
    fn a_refusal_with_nothing_waiting_changes_nothing_and_is_not_found() {
        let (service, _scratch) = asking();
        let mut session = operator();
        dispatch(&service, &mut session, &decide("wasser-bruecke", true));
        let mut program = program();
        dispatch(&service, &mut program, &registration());
        let (answer, _) = dispatch(&service, &mut program, &push());
        assert_eq!(answer.result, Some(json!({ "taken": 1 })), "{answer:?}");
        let mut source = crate::external::ExternalSensors::new(
            service.facts.external.clone(),
            service.settings.clone(),
        );
        assert_eq!(source.enumerate().expect("enumerated").sensors.len(), 1);
        let before = service.settings.revision();

        let (answer, _) = dispatch(&service, &mut session, &decide("wasser-bruecke", false));

        let (code, message, data) = error_of(&answer);
        assert_eq!((code, message.as_str()), (code::NOT_FOUND, "not_found"));
        assert_eq!(data, Some(json!({ "id": "wasser-bruecke" })));
        assert_eq!(service.settings.revision(), before, "nothing stored");
        assert_eq!(
            service.settings.current().api_clients.len(),
            1,
            "the approval stays"
        );
        assert!(!source.changed(), "the layout stays");
        let mut readings = hwcockpit_engine::backend::Readings::new();
        source.read(&mut readings).expect("read");
        let sensor =
            hwcockpit_engine::model::SensorId::new("ext/wasser-bruecke/wasser-ein").expect("an id");
        assert_eq!(
            readings
                .get(&sensor)
                .and_then(hwcockpit_engine::model::SensorValue::as_valid),
            Some(31.5),
            "its value is kept"
        );
    }

    /// ADR-0270: `revoke` takes back an approval and a request of the program
    /// still waiting, in one call and one stored change.
    #[test]
    fn revoke_takes_back_an_approval_and_a_request_waiting_in_one_call() {
        let (service, _scratch) = asking();
        let mut session = operator();
        dispatch(&service, &mut session, &decide("wasser-bruecke", true));
        let (answer, _) = dispatch(&service, &mut program(), &more());
        assert_eq!(answer.result, Some(json!({ "state": "pending" })));
        let before = service.settings.revision();

        let (answer, _) = dispatch(&service, &mut session, &revoke("wasser-bruecke"));

        let revision = service.settings.revision();
        assert_ne!(revision, before, "stored");
        assert_eq!(
            answer.result,
            Some(json!({ "id": "wasser-bruecke", "granted": false, "revision": revision }))
        );
        assert_eq!(session.known_revision, revision);
        assert_eq!(service.settings.current().api_clients.len(), 0);
        assert_eq!(
            service.facts.external.waiting().len(),
            0,
            "the request refused with it"
        );
    }

    /// Chosen with ADR-0270: `revoke` for a program that only waits refuses
    /// its request, stores nothing and answers `granted: false`, as the two
    /// calls of a take-back did before; for one neither allowed nor waiting
    /// it is `not_found`.
    #[test]
    fn revoke_of_a_program_that_only_waits_refuses_its_request() {
        let (service, _scratch) = asking();
        let before = service.settings.revision();

        let (answer, _) = dispatch(&service, &mut operator(), &revoke("wasser-bruecke"));

        assert_eq!(
            answer.result,
            Some(json!({ "id": "wasser-bruecke", "granted": false, "revision": before }))
        );
        assert_eq!(service.facts.external.waiting().len(), 0);
        assert_eq!(service.settings.revision(), before, "nothing stored");
        let (answer, _) = dispatch(&service, &mut operator(), &revoke("wasser-bruecke"));
        assert_eq!(error_of(&answer).0, code::NOT_FOUND);
    }

    /// Chosen with ADR-0270: one call does not allow and take back at once
    /// - `invalid_params`, and nothing changes.
    #[test]
    fn allowing_and_taking_back_at_once_is_refused() {
        let (service, _scratch) = asking();

        let (answer, _) = dispatch(
            &service,
            &mut operator(),
            &request(
                "api.consents.decide",
                json!({ "id": "wasser-bruecke", "allow": true, "revoke": true }),
            ),
        );

        let (code, message, data) = error_of(&answer);
        assert_eq!(
            (code, message.as_str()),
            (code::INVALID_PARAMS, "invalid_params")
        );
        assert_eq!(
            data,
            Some(json!({ "problem": "revoke: only with allow false" }))
        );
        assert_eq!(service.facts.external.waiting().len(), 1, "still waiting");
        assert_eq!(service.settings.current().api_clients.len(), 0);
    }

    /// ADR-0270: a program allowed asks for more and its connection closes
    /// (ADR-0268) while the question stands. "Ablehnen" is `not_found` and
    /// takes nothing back; "Zulassen" is answered as allowed and changes
    /// nothing. A program not allowed whose request left is `not_found` either
    /// way.
    #[test]
    fn an_answer_to_a_request_that_left_with_its_connection_changes_nothing() {
        let (service, _scratch) = asking();
        let mut session = operator();
        dispatch(&service, &mut session, &decide("wasser-bruecke", true));
        let mut asker = program();
        let (answer, _) = dispatch(&service, &mut asker, &more());
        assert_eq!(answer.result, Some(json!({ "state": "pending" })));
        service.facts.external.disconnected(asker.id);
        assert_eq!(service.facts.external.waiting().len(), 0);
        let before = service.settings.revision();

        let (answer, _) = dispatch(&service, &mut session, &decide("wasser-bruecke", false));
        assert_eq!(error_of(&answer).0, code::NOT_FOUND);
        let (answer, _) = dispatch(&service, &mut session, &decide("wasser-bruecke", true));
        assert_eq!(
            answer.result,
            Some(json!({ "id": "wasser-bruecke", "granted": true, "revision": before }))
        );
        assert_eq!(service.settings.revision(), before, "nothing stored");
        let config = service.settings.current();
        assert_eq!(config.api_clients.len(), 1, "the approval stays");
        assert_eq!(config.api_clients[0].sensors.len(), 1, "as it was");

        let mut stranger = program();
        let (answer, _) = dispatch(
            &service,
            &mut stranger,
            &request(
                "external.register",
                json!({ "id": "pumpe", "name": "Pumpe",
                        "sensors": [{ "id": "drehzahl", "name": "Drehzahl", "kind": "speed" }] }),
            ),
        );
        assert_eq!(answer.result, Some(json!({ "state": "pending" })));
        service.facts.external.disconnected(stranger.id);
        for allow in [true, false] {
            let (answer, _) = dispatch(&service, &mut session, &decide("pumpe", allow));
            assert_eq!(error_of(&answer).0, code::NOT_FOUND, "{allow}");
        }
        assert_eq!(service.settings.current().api_clients.len(), 1);
    }

    /// A program nobody allowed and nobody asked for is not found, and a
    /// session that may only read cannot decide.
    #[test]
    fn a_decision_needs_a_program_and_the_right_to_operate() {
        let (service, _scratch) = asking();

        let (answer, _) = dispatch(&service, &mut operator(), &decide("pumpe", true));
        assert_eq!(error_of(&answer).0, code::NOT_FOUND);

        let (answer, _) = dispatch(&service, &mut program(), &decide("wasser-bruecke", true));
        let (code, _, data) = error_of(&answer);
        assert_eq!(code, code::UNAUTHORIZED);
        assert_eq!(data, Some(json!({ "required": "operate" })));
        assert_eq!(service.facts.external.waiting().len(), 1, "still waiting");
    }

    /// ADR-0062: while the file cannot be read, no approval is written over
    /// it.
    #[test]
    fn nothing_is_allowed_into_a_sealed_configuration() {
        let (mut service, scratch) = asking();
        service.settings = crate::settings::Settings::unreadable(
            crate::settings::Store::at(scratch.path()),
            "test".to_owned(),
        );

        let (answer, _) = dispatch(&service, &mut operator(), &decide("wasser-bruecke", true));

        assert_eq!(error_of(&answer).1, "config_sealed");
        assert_eq!(service.facts.external.waiting().len(), 1, "still waiting");
    }
}
