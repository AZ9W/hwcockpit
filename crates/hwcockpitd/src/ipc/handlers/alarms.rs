// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a client may say about the alarms: that somebody has seen them
//! (ADR-0105).
//!
//! Reading them needs no method of its own - they come with `system.status`,
//! which every window already asks every few seconds. Acknowledging is the
//! one thing to answer here, and it needs `operate` (ADR-0105, decided with
//! C1): an acknowledged alarm stops colouring every window's light, and
//! whoever may not set a fan's duty should not be able to make a stopped pump
//! look seen.

use hwcockpit_ipc::{AlarmAcknowledge, AlarmsAcknowledged, Id, Response, Right};
use tracing::info;

use crate::ipc::rights::permitted;
use crate::ipc::{Call, Service, Session, answered, params_of, to_value};

/// Answers `alarms.acknowledge`: these alarms, or every one, have been seen.
///
/// The answer names what this request acknowledged. A number that was
/// acknowledged already, or that the service does not hold, is left out
/// rather than refused: two windows may acknowledge at once, and the second
/// has got what it wanted.
///
/// Written to the audit like every other method that changes something
/// (`rights::WRITING`), with the account; this line adds which alarms.
///
/// Needs `operate`, as ADR-0105 decided: an acknowledged alarm stops colouring
/// every window's light. Nothing here touches the hardware - the book has a
/// lock of its own (`Board::alarms`).
pub(in crate::ipc) fn acknowledged(
    service: &Service,
    session: &Session,
    request: &Call<'_>,
    id: Option<Id>,
) -> Response {
    permitted(session, Right::Operate, id, |id| {
        acknowledged_by(service, session, request, id)
    })
}

/// The answer, once the right is there.
fn acknowledged_by(
    service: &Service,
    session: &Session,
    request: &Call<'_>,
    id: Option<Id>,
) -> Response {
    let asked: AlarmAcknowledge = match params_of(request.params) {
        Ok(asked) => asked,
        Err(refusal) => return Response::failed(id, refusal),
    };
    let acknowledged = service.board.alarms().acknowledge(&asked.alarms, asked.all);
    if !acknowledged.is_empty() {
        info!(
            session = session.id,
            alarms = ?acknowledged,
            all = asked.all,
            "alarms acknowledged"
        );
    }
    answered(id, to_value(&AlarmsAcknowledged { acknowledged }))
}
