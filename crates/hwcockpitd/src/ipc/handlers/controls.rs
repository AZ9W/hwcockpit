// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a client may say about the fans themselves.
//!
//! Handing everything to the firmware and fetching it back, taking outputs
//! back after a foreign write, switching a profile - the methods that change
//! what a fan does. They need `operate`, and the one thing they all share is
//! that none of them comes near the hardware on this thread: each leaves a
//! wish or a change of the configuration, and the loop carries it out at the
//! top of its next cycle (`docs/02-architecture/ipc.md`). Which curve an
//! output follows is not said here: that is a change of the configuration
//! like any other, through `config.put` (ADR-0193). Cut out of `ipc.rs` by
//! ADR-0070.

use hwcockpit_engine::model::ControlId;
use hwcockpit_ipc::error_code as code;
use hwcockpit_ipc::{
    ControlReclaim, ControlsReclaimed, Id, ProfileActivate, ProfileActivated, Response, Right,
    RpcError,
};
use serde_json::json;
use tracing::{debug, error, info};

use crate::settings::PutError;

use crate::ipc::handlers::config::config_sealed;
use crate::ipc::rights::{permitted, unauthorized};
use crate::ipc::{Call, Params, Service, Session, answered, to_value};

/// Answers the methods that decide what the loop does with the fans.
///
/// All four take the right to operate and all four are written down in the
/// audit: handing everything to the firmware, fetching it back, taking
/// outputs back after a foreign write, and switching the profile. Together
/// they are the whole of what a client may ask about the regulation itself.
pub(in crate::ipc) fn regulation(
    service: &Service,
    session: &mut Session,
    request: &Call<'_>,
    id: Option<Id>,
) -> Response {
    let released = request.method.as_str() == "controls.release_all";
    match request.method.as_str() {
        // The answer to a foreign write (ADR-0065). Like a rescan: the
        // request is left here and the loop carries it out, so nothing on this
        // thread comes near the hardware.
        "controls.reclaim" => permitted(session, Right::Operate, id, |id| {
            reclaimed(service, session, request.params, id)
        }),
        // Not a configuration change and nothing written down in a file:
        // this holds for the run of the service and says so (ADR-0037).
        "controls.release_all" | "controls.resume" => {
            permitted(session, Right::Operate, id, |id| {
                let changed = service.released.set(released);
                info!(
                    session = session.id,
                    changed, released, "what the loop may drive was decided over the protocol"
                );
                answered(id, to_value(&hwcockpit_ipc::methods::Released { released }))
            })
        }
        "profiles.activate" => permitted(session, Right::Operate, id, |id| {
            activated(service, session, request.params, id)
        }),
        // Every output at full without a saved state (ADR-0223): behind
        // the right to manage, as the emergency thresholds are
        // (ADR-0142), and only in a run that may not write otherwise.
        "controls.full" => permitted(session, Right::Manage, id, |id| {
            all_full(service, session, id)
        }),
        // Named, not caught: the catch-all used to activate a
        // profile, so a method added to `REGULATION` and not here would have
        // switched profiles with whatever parameters it was given.
        other => Response::failed(
            id,
            RpcError::with_data(
                code::METHOD_NOT_FOUND,
                "method_not_found",
                json!({ "method": other }),
            ),
        ),
    }
}

/// Why a control may not be driven for a measurement at all: a chip this
/// build only reads, or what `unarmed` gives as the reason nothing is taken
/// over - no emergency rule to step in (ADR-0020), or a safeguard that
/// did not start (ADR-0082).
pub(in crate::ipc) fn not_driven(
    writable: bool,
    unarmed: Option<&'static str>,
) -> Option<&'static str> {
    if writable {
        unarmed
    } else {
        Some("not_writable")
    }
}

/// Whether a control's chip waits for somebody to agree to its first
/// takeover on this machine (ADR-0173) - which nothing may write to
/// before, not a calibration, an identification or a proof run either.
pub(in crate::ipc) fn awaiting_consent(service: &Service, control: &str) -> bool {
    let board = crate::proven::Board::of(service.facts.board.as_ref());
    service.facts.chips.iter().any(|chip| {
        chip.consent.is_some()
            && control.starts_with(&format!("{}/", chip.prefix))
            && !service.facts.proven.consented(&chip.prefix, &board)
    })
}

/// Answers `controls.consent` (ADR-0173): somebody agrees to the
/// first takeover of a chip behind an EC window on this machine.
///
/// Kept with the proofs, for this chip on this board, and the service lists
/// the outputs again, so that the plan takes them over - after their
/// calibration, as for every chip of an unproven family.
///
/// A new consent takes the right to manage (ADR-0262): it lets an untried
/// write path reach the hardware for the first time. A consent given before
/// stays given - asked again, it is answered as given with
/// `operate`, and nothing is kept anew or listed again.
///
/// With `control`, the consent is to that one output ([`output_consented`],
/// ADR-0252).
pub(in crate::ipc) fn consented(
    service: &Service,
    session: &Session,
    params: Params<'_>,
    id: Option<Id>,
) -> Response {
    let asked: hwcockpit_ipc::ConsentGive = match crate::ipc::params_of(params) {
        Ok(asked) => asked,
        Err(refusal) => return Response::failed(id, refusal),
    };
    if let Some(control) = asked.control.as_deref() {
        return output_consented(service, session, (&asked.chip, control), id);
    }
    let Some(chip) = service
        .facts
        .chips
        .iter()
        .find(|chip| chip.prefix == asked.chip && chip.consent.is_some())
    else {
        return Response::failed(
            id,
            RpcError::with_data(code::NOT_FOUND, "not_found", json!({ "chip": asked.chip })),
        );
    };
    let board = crate::proven::Board::of(service.facts.board.as_ref());
    if service.facts.proven.consented(&chip.prefix, &board) {
        return answered(
            id,
            to_value(&hwcockpit_ipc::ConsentGiven {
                chip: chip.prefix.clone(),
                control: None,
            }),
        );
    }
    if !session.may(Right::Manage) {
        return unauthorized(id, Right::Manage);
    }
    let date = crate::proving::stamp(std::time::SystemTime::now())
        .chars()
        .take(10)
        .collect();
    if let Err(problem) = service.facts.proven.consent(crate::proven::Consent {
        prefix: chip.prefix.clone(),
        model: chip.model.clone(),
        maker: board.maker,
        product: board.product,
        date,
    }) {
        tracing::warn!(problem = %problem, "a consent could not be kept");
        return Response::failed(id, RpcError::new(code::INTERNAL_ERROR, "not_stored"));
    }
    tracing::info!(
        session = session.id,
        chip = chip.prefix.as_str(),
        "the first takeover of a chip behind an EC window agreed to"
    );
    service.rescan.ask();
    answered(
        id,
        to_value(&hwcockpit_ipc::ConsentGiven {
            chip: chip.prefix.clone(),
            control: None,
        }),
    )
}

/// Answers `controls.consent` with `control` (ADR-0252): somebody agrees to
/// the takeover of one output that nothing can check beforehand - a pump, or
/// an output without a speed sensor, of a chip of an unproven family with
/// no proof on this board.
///
/// Kept per output, for this output on this board, beside the chips' proofs
/// and consents (`Proven::consent_output`), and the service lists
/// the outputs again, so that the plan takes it over. Only for an output the
/// status names as waiting for it (`SystemStatus::uncheckable`) - one the
/// profile gives a curve and one it gives none alike (decided on
/// 2026-11-21) -, named with its chip: any other is refused as `not_found`,
/// as a chip that asks for no consent is - a consent is given with the risk
/// in view, not stored ahead for an output that may never need one.
///
/// The right to manage, as every consent to a chip and every proof since
/// ADR-0262; a consent given before stays given with `operate`
/// (ADR-0262).
fn output_consented(
    service: &Service,
    session: &Session,
    (chip, control): (&str, &str),
    id: Option<Id>,
) -> Response {
    let not_found = || {
        RpcError::with_data(
            code::NOT_FOUND,
            "not_found",
            json!({ "chip": chip, "control": control }),
        )
    };
    let Some(found) = service
        .facts
        .chips
        .iter()
        .find(|each| each.prefix == chip && control.starts_with(&format!("{}/", each.prefix)))
    else {
        return Response::failed(id, not_found());
    };
    let given = hwcockpit_ipc::ConsentGiven {
        chip: found.prefix.clone(),
        control: Some(control.to_owned()),
    };
    let board = crate::proven::Board::of(service.facts.board.as_ref());
    if service.facts.proven.output_consented(control, &board) {
        return answered(id, to_value(&given));
    }
    if !service.board.waits_for_consent(control) {
        return Response::failed(id, not_found());
    }
    if !session.may(Right::Manage) {
        return unauthorized(id, Right::Manage);
    }
    let date = crate::proving::stamp(std::time::SystemTime::now())
        .chars()
        .take(10)
        .collect();
    if let Err(problem) = service
        .facts
        .proven
        .consent_output(crate::proven::OutputConsent {
            output: control.to_owned(),
            prefix: found.prefix.clone(),
            model: found.model.clone(),
            maker: board.maker,
            product: board.product,
            date,
        })
    {
        tracing::warn!(problem = %problem, "a consent to an output could not be kept");
        return Response::failed(id, RpcError::new(code::INTERNAL_ERROR, "not_stored"));
    }
    tracing::info!(
        session = session.id,
        control,
        "the takeover of an output nothing can check beforehand agreed to"
    );
    service.rescan.ask();
    answered(id, to_value(&given))
}

/// Answers `controls.full`: every output at full without a saved state, in a
/// run whose state file could not be read (ADR-0223).
///
/// The exception to rule 1 that ADR takes, and only for a person who asked:
/// refused as `unsupported`, reason `not_unreadable`, in every run that can save the original
/// state, where a fan that should run at full is given a duty the usual way.
/// Left for the loop like a release; the answer is the request, and
/// `system.status` says `all_full` once the loop has done it.
fn all_full(service: &Service, session: &Session, id: Option<Id>) -> Response {
    if service.facts.readable {
        return Response::failed(
            id,
            RpcError::with_data(
                code::UNSUPPORTED,
                "unsupported",
                json!({ "reason": "not_unreadable" }),
            ),
        );
    }
    service.board.ask_all_full();
    info!(
        session = session.id,
        "every output at full without a saved state was asked for over the protocol"
    );
    answered(
        id,
        to_value(&hwcockpit_ipc::methods::AllFull { asked: true }),
    )
}

/// Answers `controls.reclaim`: take these outputs back after a foreign write.
///
/// The answer names what was in that state, not what the loop has done: the
/// request is left for the loop like a rescan, and the outputs come back under
/// the curves on its next pass. A client watches the frame for that - an
/// output that is with its board because somebody else wrote to it carries the
/// reason `foreign`, and it stops carrying it (ADR-0065).
///
/// An identifier that was never displaced is quietly left out rather than
/// refused. Two windows may ask at once, and the second one has got what it
/// wanted.
fn reclaimed(service: &Service, session: &Session, params: Params<'_>, id: Option<Id>) -> Response {
    let asked: ControlReclaim = match crate::ipc::params_of(params) {
        Ok(asked) => asked,
        Err(refusal) => return Response::failed(id, refusal),
    };

    // What the loop currently holds in that state, so the answer says which of
    // the named outputs this request is actually about - an output given up on
    // after its writes kept failing among them, which stays with its firmware
    // until it is taken back the same way (ADR-0223).
    let mut displaced: Vec<String> = service.board.displaced();
    displaced.extend(service.board.undriveable());
    let (known, unknown): (Vec<String>, Vec<String>) = asked
        .controls
        .into_iter()
        .partition(|control| displaced.contains(control));

    if !unknown.is_empty() {
        debug!(
            session = session.id,
            controls = unknown.len(),
            "asked for outputs back that are not with their firmware - ignored"
        );
    }
    let wanted: Vec<ControlId> = known
        .iter()
        .filter_map(|control| ControlId::new(control).ok())
        .collect();
    if !wanted.is_empty() {
        info!(
            session = session.id,
            controls = wanted.len(),
            "asked for outputs back after a foreign write"
        );
        service.reclaim.ask(wanted);
    }

    answered(id, to_value(&ControlsReclaimed { reclaimed: known }))
}

/// Answers `profiles.activate` (F-042).
///
/// A change to the configuration like any other - checked, backed up, written
/// atomically, and picked up by the loop in the next cycle - but made here,
/// under the one lock, rather than sent whole by the client: switching a
/// profile is one field, and a window that had to send the entire document
/// for it would collide with every other window editing a curve meanwhile.
///
/// Unlike after `config.put`, the session that switched is told of the change
/// like everybody else. Its answer carries a revision, not the configuration,
/// and every view that shows the profile in force learns of it the same way.
fn activated(service: &Service, session: &Session, params: Params<'_>, id: Option<Id>) -> Response {
    let asked: ProfileActivate = match crate::ipc::params_of(params) {
        Ok(asked) => asked,
        Err(refusal) => return Response::failed(id, refusal),
    };

    let current = service.settings.current();
    if !current
        .profiles
        .iter()
        .any(|profile| profile.id == asked.profile)
    {
        return Response::failed(
            id,
            RpcError::with_data(
                code::NOT_FOUND,
                "not_found",
                json!({ "profile": asked.profile }),
            ),
        );
    }
    // Already in force: nothing to write, and a revision nobody changed.
    if current.active_profile.as_deref() == Some(asked.profile.as_str()) {
        return answered(
            id,
            to_value(&ProfileActivated {
                profile: asked.profile,
                revision: current.revision,
            }),
        );
    }

    let writable = match service.settings.writable() {
        Ok(writable) => writable,
        Err(sealed) => return config_sealed(id, &sealed),
    };
    let profile = asked.profile.clone();
    match writable.amend(&session.user, move |config| {
        config.active_profile = Some(profile);
    }) {
        Ok(revision) => {
            info!(
                session = session.id,
                profile = asked.profile.as_str(),
                revision,
                "profile activated"
            );
            answered(
                id,
                to_value(&ProfileActivated {
                    profile: asked.profile,
                    revision,
                }),
            )
        }
        // Removed between the look and the change, most likely: the check
        // says so in the same words as for a whole document.
        Err(PutError::Invalid { issues }) => Response::failed(
            id,
            RpcError::with_data(
                code::VALIDATION_FAILED,
                "validation_failed",
                json!({ "issues": issues }),
            ),
        ),
        Err(PutError::Conflict { .. }) => {
            // `amend` holds the lock from read to write; nobody can come
            // between. Answered all the same rather than assumed impossible.
            Response::failed(id, RpcError::new(code::CONFLICT, "conflict"))
        }
        // `amend` accepts warnings, so this cannot arrive - answered rather
        // than assumed away, and if it ever does the client sees the same
        // warnings it would have seen from a `config.put`.
        Err(PutError::Warned { issues }) => Response::failed(
            id,
            RpcError::with_data(
                code::VALIDATION_FAILED,
                "needs_confirmation",
                json!({ "issues": issues }),
            ),
        ),
        Err(PutError::Sealed(sealed)) => config_sealed(id, &sealed),
        Err(PutError::Store(problem)) => {
            error!(problem = %problem, "the configuration could not be written");
            Response::failed(id, RpcError::new(code::INTERNAL_ERROR, "internal_error"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A method of the regulation's group that is not answered here is not
    /// taken for a profile switch.
    #[test]
    fn a_method_nobody_answers_is_not_a_profile_switch() {
        let (service, _scratch) = crate::ipc::tests::service();
        let mut session = crate::ipc::tests::session(vec![Right::Read, Right::Operate]);
        let asked = crate::ipc::tests::request("controls.something_new", json!({ "profile": "p" }));
        let answer = regulation(&service, &mut session, &Call::of(&asked), asked.id.clone());
        let error = answer.error.expect("refused");
        assert_eq!(error.code, code::METHOD_NOT_FOUND, "{error:?}");
    }
}
