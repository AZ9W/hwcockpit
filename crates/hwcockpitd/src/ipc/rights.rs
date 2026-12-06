// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Who may ask for what, and the gate every answer passes.
//!
//! The rights model of ADR-0006 in one file: how a client's token becomes a
//! list of rights, which methods change something, and the one function every
//! handler is wrapped in. Cut out of `ipc.rs` by ADR-0070.
//!
//! Reading it in one go is the point. Before the cut these pieces sat two
//! thousand lines apart - the rights at the top, the gate near the bottom -
//! and a question about who may do what meant two searches.

use hwcockpit_ipc::error_code as code;
use hwcockpit_ipc::{Id, Response, Right, RpcError};
use serde_json::{Value, json};

use super::Session;

/// Turns what Windows says about a client into what the protocol calls it.
///
/// `read` for anyone who got this far - reaching the pipe at all means an
/// authenticated account. `operate` for administrators, including through a
/// token UAC has filtered, which is the delegation ADR-0006 decided on - and
/// for the accounts and groups the configuration names besides them
/// (`security.operators`, ADR-0006), by SID: the client's account, or a group
/// enabled in its token. Asked once, when the client connects.
///
/// **`manage` asks for both: elevated *and* a member of the administrators group**. It used to ask
/// only whether the token was elevated, and that allowed a combination nobody ever chose -
/// `manage` without `operate`. Managing is the stronger of the two: it sets the emergency limits
/// and hands out rights. A caller who may not set a fan's duty must not be able to move the
/// threshold the emergency rule fires at.
///
/// The security model says "nur Clients mit erhöhtem Token (UAC)", and in
/// practice that means an administrator who accepted the prompt - a standard
/// user cannot elevate their own token at all. The loose reading was the code's,
/// not the decision's.
///
/// What kept it from mattering so far is the pipe's own list: only SYSTEM,
/// administrators and interactive users reach it (ADR-0006). That is a second
/// lock, and it was doing the work this one should do.
///
/// Naming an account there grants it `operate` and never `manage`: managing
/// stays with an elevated administrator, so the list cannot be used to
/// widen itself.
pub(super) fn rights_of(
    identity: &hwcockpit_platform::pipe::ClientIdentity,
    security: &hwcockpit_config::Security,
) -> Vec<Right> {
    let mut rights = vec![Right::Read];
    let sids = identity.sids.iter().map(String::as_str);
    if identity.administrator || security.names_any(sids) {
        rights.push(Right::Operate);
    }
    if identity.elevated && identity.administrator {
        rights.push(Right::Manage);
    }
    rights
}

/// The methods that change something, each of which leaves a line in the
/// audit (`security-model.md`, 3.3).
pub(super) const WRITING: [&str; 19] = [
    "config.put",
    "config.import",
    "config.reload",
    "config.restore_backup",
    "sensors.rescan",
    "controls.release_all",
    "controls.resume",
    "controls.reclaim",
    "controls.full",
    "profiles.activate",
    "calibration.start",
    "calibration.cancel",
    "identify.start",
    "identify.cancel",
    "proof.start",
    "proof.cancel",
    "controls.consent",
    "alarms.acknowledge",
    "api.consents.decide",
];

/// What a client may say about the regulation itself.
///
/// One list rather than four arms in `route`, so that the table of methods
/// stays a table and the four are answered in the one place that knows what
/// they have in common.
pub(super) const REGULATION: [&str; 5] = [
    "controls.release_all",
    "controls.resume",
    "controls.reclaim",
    "controls.full",
    "profiles.activate",
];

/// The target of the audit lines, which the log file always takes in
/// (`logging.rs`).
pub(crate) const AUDIT: &str = "audit";

/// Answers a method, or refuses it for want of a right.
pub(super) fn guarded(
    session: &Session,
    needed: Right,
    id: Option<Id>,
    answer: impl FnOnce() -> Result<Value, super::Unwritable>,
) -> Response {
    if session.may(needed) {
        super::answered(id, answer())
    } else {
        unauthorized(id, needed)
    }
}

/// Answers with `answer` if the session holds the right, and refuses if not.
///
/// For the methods whose answer can itself be a refusal - a configuration
/// that does not check, a calibration that cannot start - where [`guarded`]
/// only knows how to wrap a result.
pub(super) fn permitted(
    session: &Session,
    needed: Right,
    id: Option<Id>,
    answer: impl FnOnce(Option<Id>) -> Response,
) -> Response {
    if session.may(needed) {
        answer(id)
    } else {
        unauthorized(id, needed)
    }
}

/// Whether a session is shown an account, by its SID (ADR-0225).
///
/// A session that may operate is shown every one: it may change who
/// operates and which program is allowed, and has to see what it changes. A
/// session that may only read is shown its own account alone - a SID carries
/// the machine's or the domain's identifier, and ADR-0203 drew the line that
/// accounts are not shown to whoever merely reads. Its own is the first SID
/// of its token (`ClientIdentity::sids`); a session built without a pipe has
/// none and is shown none.
pub(super) fn shows_account(session: &Session, sid: &str) -> bool {
    session.may(Right::Operate)
        || session
            .identity
            .as_ref()
            .and_then(|identity| identity.sids.first())
            .is_some_and(|own| own.trim().eq_ignore_ascii_case(sid.trim()))
}

/// The refusal, with the right that was missing (`ipc.md`, section 6).
pub(super) fn unauthorized(id: Option<Id>, needed: Right) -> Response {
    Response::failed(
        id,
        RpcError::with_data(
            code::UNAUTHORIZED,
            "unauthorized",
            json!({ "required": needed }),
        ),
    )
}
