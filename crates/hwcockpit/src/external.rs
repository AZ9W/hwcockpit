// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `hwcockpit external` - the programs that deliver sensors of their own
//! (F-025, ADR-0214).
//!
//! Without a further word it lists the programs allowed and the ones
//! waiting; `allow`, `deny` and `revoke` decide about one of them, which
//! takes the right "Operate", as the window's question does.
//!
//! - `allow` allows what a program asks for.
//! - `deny` refuses what a program asks for, and keeps an approval it had.
//!   It refuses a request and nothing else: where none waits it says so and
//!   changes nothing (ADR-0270).
//! - `revoke` takes everything back in one call (`revoke: true`, ADR-0270):
//!   the approval, and with it a request still waiting; the program's
//!   sensors leave the layout.

use hwcockpit_config::{ApiClient, ExternalSensor};
use hwcockpit_ipc::{
    Client, ClientError, ConsentDecided, ConsentRequest, Consents, HelloResult, Right, Transport,
};
use serde_json::json;

use crate::connection::{ANSWER_WITHIN, Problem};
use crate::words::{Deed, speech};

/// What was asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Asked {
    /// The programs allowed and waiting.
    List,
    /// Allow what the program asks for.
    Allow(String),
    /// Refuse what the program asks for.
    Deny(String),
    /// Take the program's approval back, and refuse what it asks for.
    Revoke(String),
}

/// Reads `external [list]` and `external allow|deny|revoke <program>`. The
/// error is the sentence to show.
pub(crate) fn parse(arguments: &[String]) -> Result<Asked, String> {
    let named = |rest: &[String], made: fn(String) -> Asked| match rest {
        [] => Err(speech().which_program().to_owned()),
        [program] => Ok(made(program.clone())),
        [_, extra, ..] => Err(speech().extra_argument(extra)),
    };
    match arguments {
        [] => Ok(Asked::List),
        [verb] if verb == "list" => Ok(Asked::List),
        [verb, extra, ..] if verb == "list" => Err(speech().extra_argument(extra)),
        [verb, rest @ ..] if verb == "allow" => named(rest, Asked::Allow),
        [verb, rest @ ..] if verb == "deny" => named(rest, Asked::Deny),
        [verb, rest @ ..] if verb == "revoke" => named(rest, Asked::Revoke),
        [verb, ..] => Err(speech().unknown_subcommand(verb, &["list", "allow", "deny", "revoke"])),
    }
}

/// Lists, or decides.
pub(crate) fn run<T: Transport>(
    client: &mut Client<T>,
    greeting: &HelloResult,
    asked: &Asked,
) -> Result<(), Problem> {
    let consents: Consents = client.call("api.consents.list", json!({}), ANSWER_WITHIN)?;
    let program = match asked {
        Asked::List => {
            for line in listed(&consents, hwcockpit_platform::account::name_of) {
                say!("{line}");
            }
            return Ok(());
        }
        Asked::Allow(program) | Asked::Deny(program) | Asked::Revoke(program) => program,
    };
    let words = speech();
    if !greeting.rights.contains(&Right::Operate) {
        eprintln!("{}", words.needs_right(Deed::Programs));
        return Err(Problem::Failed);
    }
    let waiting = consents
        .pending
        .iter()
        .any(|request| &request.id == program);
    let allowed = consents.granted.iter().any(|client| &client.id == program);
    match asked {
        Asked::Allow(_) if !waiting && allowed => {
            say!("{}", words.already_allowed(program));
            Ok(())
        }
        Asked::Allow(_) => {
            let decided = decide(client, program, Decision::Allow)?;
            say!("{}", words.allowed_now(&decided.id));
            Ok(())
        }
        Asked::Deny(_) if !waiting => {
            eprintln!("{}", words.not_waiting(program));
            Err(Problem::Failed)
        }
        Asked::Deny(_) => {
            let decided = decide(client, program, Decision::Deny)?;
            if decided.granted {
                say!("{}", words.denied_new(program));
            } else {
                say!("{}", words.denied(program));
            }
            Ok(())
        }
        Asked::Revoke(_) if !waiting && !allowed => {
            eprintln!("{}", words.neither(program));
            Err(Problem::Failed)
        }
        Asked::Revoke(_) => {
            // One call takes the approval back and refuses a request still
            // waiting with it (ADR-0270).
            decide(client, program, Decision::Revoke)?;
            say!("{}", words.revoked(program));
            Ok(())
        }
        Asked::List => Ok(()),
    }
}

/// What one call of `api.consents.decide` says (ADR-0270).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Decision {
    /// `allow: true`: allow the request that waits.
    Allow,
    /// `allow: false`: refuse the request that waits, and nothing else.
    Deny,
    /// `revoke: true`: take the approval back, and a request still waiting
    /// with it.
    Revoke,
}

impl Decision {
    /// The parameters the service takes for it.
    fn params(self, program: &str) -> serde_json::Value {
        match self {
            Self::Allow => json!({ "id": program, "allow": true }),
            Self::Deny => json!({ "id": program, "allow": false }),
            Self::Revoke => json!({ "id": program, "allow": false, "revoke": true }),
        }
    }

    /// What a `not_found` means for it - the list said otherwise a moment
    /// before, and the request left meanwhile: for `deny` that nothing
    /// waits, whether the program is allowed or not; for the others that
    /// the program is neither allowed nor waiting.
    fn not_found(self, program: &str) -> String {
        match self {
            Self::Deny => speech().not_waiting(program),
            Self::Allow | Self::Revoke => speech().neither(program),
        }
    }
}

/// Sends one decision, and says a refusal the way this end words it.
fn decide<T: Transport>(
    client: &mut Client<T>,
    program: &str,
    decision: Decision,
) -> Result<ConsentDecided, Problem> {
    let answer: Result<ConsentDecided, ClientError> = client.call(
        "api.consents.decide",
        decision.params(program),
        ANSWER_WITHIN,
    );
    match answer {
        Ok(decided) => Ok(decided),
        Err(ClientError::Refused(error)) if error.message == "not_found" => {
            eprintln!("{}", decision.not_found(program));
            Err(Problem::Failed)
        }
        Err(other) => Err(other.into()),
    }
}

/// The lines of the list: the programs waiting first, since they wait for
/// somebody, then the ones allowed. `name_of` finds an account's name by
/// its SID; where it cannot, the SID is shown.
fn listed(consents: &Consents, name_of: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let mut lines = Vec::new();
    if consents.pending.is_empty() && consents.granted.is_empty() {
        lines.push(speech().no_programs().to_owned());
        return lines;
    }
    for request in &consents.pending {
        lines.extend(waiting(request));
    }
    for client in &consents.granted {
        lines.extend(allowed(client, &name_of));
    }
    lines
}

/// One program waiting, with the way to decide.
fn waiting(request: &ConsentRequest) -> Vec<String> {
    let words = speech();
    let mut lines = vec![words.program_waiting(
        &request.name,
        &request.id,
        &request.account_name,
        request.validity_s,
    )];
    lines.extend(request.sensors.iter().map(sensor_line));
    lines.push(words.allow_or_deny(&request.id));
    lines
}

/// One program allowed.
fn allowed(client: &ApiClient, name_of: &impl Fn(&str) -> Option<String>) -> Vec<String> {
    let account = name_of(&client.account).unwrap_or_else(|| client.account.clone());
    let mut lines =
        vec![speech().program_allowed(&client.name, &client.id, &account, client.validity_s)];
    lines.extend(client.sensors.iter().map(sensor_line));
    lines
}

fn sensor_line(sensor: &ExternalSensor) -> String {
    format!(
        "  {} ({}): {}",
        sensor.name,
        sensor.id,
        speech().external_kind(sensor.kind)
    )
}

#[cfg(test)]
mod tests;
