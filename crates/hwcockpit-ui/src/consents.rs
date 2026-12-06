// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The programs that deliver sensors of their own (ADR-0214): the ones
//! allowed, the ones waiting.
//!
//! One for the window, kept by the frame's state (`State::consents`): the
//! settings page's card reads it (`pages/settings/programs.rs`), and so does
//! the question the window asks about a new request (`dialogs/program.rs`),
//! so that a decision on either is seen on the other at once.
//!
//! # When the list is read
//!
//! - when the session comes to be allowed to operate - at the start, and at
//!   every connection after a lost one ([`Consents::follow`]);
//! - when a program asks (`api.consent_requested`, counted by the model);
//! - when the stored configuration changed, which is where the approvals
//!   live - a decision here, or one by the command line;
//! - after a decision of this window.
//!
//! Each reading asks `api.consents.list` through the bridge's desk, and the
//! names Windows gives the accounts of the programs allowed as an errand
//! (`account_names`); an answer a later reading overtook lands nowhere.
//!
//! **A decision** - allow, refuse, take back - goes out as one
//! `api.consents.decide` and reads the list again whatever came of it. Its
//! receipt or its refusal is said wherever the window stands, also after the
//! page was left. Taking an approval back says so, with `revoke: true`: the
//! service takes the approval back and refuses a request of the program
//! that still waits with it, in that one call, as the command line's
//! `revoke` does (ADR-0270). "Ablehnen" is `allow: false` alone, which
//! refuses a request and nothing else.
//!
//! # What is asked
//!
//! The requests in the order they came, one after the other (`queue`). A
//! request answered elsewhere meanwhile leaves the queue with the next
//! reading of the list; one let go without an answer (Escape, [`later`])
//! leaves it and goes on waiting at the service, where the settings page has
//! it. A request already asked in this window is not asked again from a
//! reading of the list - only a new `api.consent_requested` asks again,
//! which the service sends for a program that asks for more sensors. Only a
//! session that may operate is asked. The question's answer is said in the
//! dialog where it was refused, and by nothing where it went through - the
//! dialog goes, or the next request stands in it.
//!
//! **A request that has left** before its answer arrived - its program
//! closed its connection (ADR-0268), or it was answered elsewhere - is
//! answered `not_found`, whichever button was pressed, and nothing changed
//! at the service. That is no refusal to stand in the dialog: the question
//! goes, a toast says that the program no longer asks - a warning, which
//! stays until it is closed, since the dialog that was answered is gone -,
//! and the list is read again (ADR-0270). The window is not
//! told when a request leaves; the question stands until it is answered,
//! and the answer is harmless.
//!
//! [`later`]: Consents::later

use hwcockpit_ipc::methods::{self, Nothing};
use std::collections::BTreeMap;

use hwcockpit_config::ApiClient;
use hwcockpit_ipc::{ConsentRequest, Right};
use serde_json::Value;

use crate::bridge::{Failure, FailureCode};
use crate::model::Model;
use crate::requests::{Answer, Errand, Reply, Requests};
use crate::shell::toasts::{ToastKind, Toasts};
use crate::words::Words;

/// What a decision is, and what is said once it went through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Act {
    /// A request allowed.
    Allow,
    /// A request refused.
    Decline,
    /// An approval taken back.
    Revoke,
}

/// A decision on its way.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Deciding {
    /// The program, and the name it gave itself.
    id: String,
    name: String,
    act: Act,
    /// The number of the decision sent.
    number: u64,
    /// Whether it answers the window's question rather than the card: its
    /// refusal is said in the dialog, and nothing is said where it went
    /// through (`answer`).
    question: bool,
}

/// The window's one list of programs.
#[derive(Debug, Default)]
pub(crate) struct Consents {
    /// The programs allowed, as the configuration holds them.
    pub(crate) granted: Vec<ApiClient>,
    /// The programs waiting, in the order they asked.
    pub(crate) pending: Vec<ConsentRequest>,
    /// The names Windows gave the accounts of the programs allowed, by SID:
    /// a name, none where Windows knows none, no entry for one not asked
    /// yet.
    pub(crate) accounts: BTreeMap<String, Option<String>>,
    /// Whether the list has been read since the window started.
    pub(crate) read: bool,
    /// Whether this session may operate, as it last stood.
    may: bool,
    /// The requests still to be asked, the one on screen first (`queue`).
    pub(crate) queue: Vec<ConsentRequest>,
    /// Why the last answer to the question did not go through, while it
    /// stands (`refused`).
    pub(crate) refused: Option<Failure>,
    /// The programs asked about in this window already.
    asked: Vec<String>,
    /// Whether a reading on its way is to ask what waits.
    ask: bool,
    /// The number of the last reading asked for: an older answer is
    /// dropped.
    reading: u64,
    /// The decision on its way, and the number the next one gets.
    deciding: Option<Deciding>,
    decided: u64,
    /// The SIDs last asked for by name, and the number of that question.
    naming: Vec<String>,
    named: u64,
    /// What was seen of the model last: how many programs had asked, and
    /// the revision of the stored configuration.
    heard: u64,
    revision: Option<u64>,
}

impl Consents {
    /// Whether a decision is on its way, and for which program
    /// (`busy` of the card).
    pub(crate) fn busy(&self) -> Option<&str> {
        self.deciding.as_ref().map(|deciding| deciding.id.as_str())
    }

    /// The request the window asks about now, if any (`question`).
    pub(crate) fn question(&self) -> Option<&ConsentRequest> {
        self.queue.first().filter(|_| self.may)
    }

    /// What it does every frame (`follow` and the listeners of `start`):
    /// reads the list when the session comes to be allowed to operate, when
    /// a program asked and when the stored configuration changed.
    pub(crate) fn follow(&mut self, model: &Model, requests: &mut Requests) {
        let may = model.connected
            && model
                .connection
                .as_ref()
                .is_some_and(|connection| connection.rights.contains(&Right::Operate));
        let came = may && !self.may;
        self.may = may;
        let heard = model.consents_heard;
        let revision = model
            .profiles
            .as_ref()
            .and_then(|profiles| profiles.stored.as_ref())
            .map(|stored| stored.0.revision);
        let asked = heard != self.heard;
        let changed = revision.is_some() && revision != self.revision && self.revision.is_some();
        self.heard = heard;
        if revision.is_some() {
            self.revision = revision;
        }
        // A program asks: its request is asked, after those already waiting.
        if asked
            && may
            && let Some(request) = &model.consent
        {
            self.asked.push(request.id.clone());
            match self.queue.iter_mut().find(|each| each.id == request.id) {
                Some(each) => each.clone_from(request),
                None => self.queue.push(request.clone()),
            }
        }
        if came {
            // Each time the right comes, what waits is asked as well.
            self.ask = true;
        }
        if came || (model.connected && (asked || changed)) {
            self.refresh(requests);
        }
    }

    /// Reads the list (`refresh`).
    pub(crate) fn refresh(&mut self, requests: &mut Requests) {
        self.reading += 1;
        requests.ask::<methods::ApiConsentsList>(&Nothing {}, Reply::Consents(self.reading));
    }

    /// Decides about a program from the card (`decide`, `revoke`); nothing
    /// while another decision is on its way. Taking back refuses a request
    /// of the program that still waits with it, in the same call
    /// (ADR-0270).
    pub(crate) fn decide(&mut self, id: &str, name: &str, act: Act, requests: &mut Requests) {
        self.send(id, name, act, false, requests);
    }

    /// Answers the question on screen (`answer`): allowed or refused, it
    /// leaves the queue and the next one is asked; refused by the service, it
    /// stays with the reason - unless the request has left (`not_found`,
    /// ADR-0270), when it goes as well.
    pub(crate) fn answer(&mut self, allow: bool, requests: &mut Requests) {
        let Some(asked) = self.question().cloned() else {
            return;
        };
        if self.deciding.is_some() {
            return;
        }
        self.refused = None;
        let act = if allow { Act::Allow } else { Act::Decline };
        self.send(&asked.id, &asked.name, act, true, requests);
    }

    /// Lets the question on screen go without an answer (`later`): the
    /// request goes on waiting at the service, and the settings page has it.
    pub(crate) fn later(&mut self) {
        let Some(asked) = self.question().map(|asked| asked.id.clone()) else {
            return;
        };
        if self.deciding.is_some() {
            return;
        }
        self.drop_asked(&asked);
    }

    /// Takes a request out of the queue, and with it what was said of it.
    fn drop_asked(&mut self, id: &str) {
        if self.queue.first().is_some_and(|first| first.id == id) {
            self.refused = None;
        }
        self.queue.retain(|request| request.id != id);
    }

    /// Sends a decision, one call whatever it is (ADR-0270); nothing while
    /// another is on its way.
    fn send(&mut self, id: &str, name: &str, act: Act, question: bool, requests: &mut Requests) {
        if self.deciding.is_some() {
            return;
        }
        let decision = hwcockpit_ipc::ConsentDecide {
            id: id.to_owned(),
            allow: act == Act::Allow,
            revoke: act == Act::Revoke,
        };
        self.decided += 1;
        self.deciding = Some(Deciding {
            id: id.to_owned(),
            name: name.to_owned(),
            act,
            number: self.decided,
            question,
        });
        requests.ask::<methods::ApiConsentsDecide>(&decision, Reply::ConsentDecided(self.decided));
    }

    /// Whether this answer is one of the store's.
    pub(crate) fn asks(reply: Reply) -> bool {
        matches!(
            reply,
            Reply::Consents(_) | Reply::ConsentDecided(_) | Reply::ConsentNames(_)
        )
    }

    /// Takes an answer of the store's.
    pub(crate) fn answered(
        &mut self,
        reply: Reply,
        answer: &Answer,
        requests: &mut Requests,
        toasts: &mut Toasts,
        now: f64,
        words: &dyn Words,
    ) {
        match reply {
            Reply::Consents(number) if number == self.reading => {
                // A failure leaves what was known: the connection says why.
                let Ok(value) = answer else {
                    return;
                };
                let Ok(list) = serde_json::from_value::<hwcockpit_ipc::Consents>(value.clone())
                else {
                    return;
                };
                self.granted = list.granted;
                self.pending = list.pending;
                self.read = true;
                self.name(requests);
                // What still waits stays in the queue - and the one on
                // screen while it says why its answer did not go through.
                let refused = self.refused.is_some();
                let pending = &self.pending;
                let mut kept: Vec<ConsentRequest> = self
                    .queue
                    .iter()
                    .enumerate()
                    .filter_map(|(at, request)| {
                        pending
                            .iter()
                            .find(|each| each.id == request.id)
                            .cloned()
                            .or_else(|| (at == 0 && refused).then(|| request.clone()))
                    })
                    .collect();
                let asking = std::mem::take(&mut self.ask);
                if asking && self.may {
                    for request in &self.pending {
                        if !self.asked.contains(&request.id)
                            && !kept.iter().any(|each| each.id == request.id)
                        {
                            self.asked.push(request.id.clone());
                            kept.push(request.clone());
                        }
                    }
                }
                self.queue = kept;
            }
            Reply::ConsentNames(number) if number == self.named => {
                // A failure leaves the SIDs standing alone.
                if let Ok(Value::Array(found)) = answer {
                    for (sid, name) in self.naming.iter().zip(found) {
                        self.accounts
                            .insert(sid.clone(), name.as_str().map(str::to_owned));
                    }
                }
            }
            Reply::ConsentDecided(number) => {
                let Some(deciding) = self
                    .deciding
                    .take()
                    .filter(|deciding| deciding.number == number)
                else {
                    return;
                };
                match answer {
                    // The request left before the answer came (ADR-0270):
                    // nothing changed, and nothing is left to ask - the
                    // question goes, and the toast says why.
                    Err(failure) if deciding.question && failure.code == FailureCode::NotFound => {
                        self.drop_asked(&deciding.id);
                        toasts.show(
                            ToastKind::Warn,
                            &words.program_no_longer_asks(&deciding.name),
                            None,
                            now,
                        );
                    }
                    Err(failure) if deciding.question => self.refused = Some(failure.clone()),
                    Ok(_) if deciding.question => self.drop_asked(&deciding.id),
                    Err(failure) => Self::refused(failure, toasts, now, words),
                    Ok(_) => {
                        let title = match deciding.act {
                            Act::Allow => words.program_allowed(&deciding.name),
                            Act::Decline => words.program_declined(&deciding.name),
                            Act::Revoke => words.program_revoked(&deciding.name),
                        };
                        toasts.show(ToastKind::Ok, &title, None, now);
                    }
                }
                self.refresh(requests);
            }
            _ => {}
        }
    }

    /// A decision the service refused, said in the window's words.
    fn refused(failure: &Failure, toasts: &mut Toasts, now: f64, words: &dyn Words) {
        toasts.show(
            ToastKind::Crit,
            words.programs_not_changed(),
            Some(&words.programs_refusal(&failure.code.to_string())),
            now,
        );
    }

    /// Asks Windows for the names of the accounts of the programs allowed
    /// that it was not asked about yet - not about an account the service
    /// left out, which comes empty (ADR-0225).
    fn name(&mut self, requests: &mut Requests) {
        let mut asked: Vec<String> = Vec::new();
        for client in &self.granted {
            if !client.account.is_empty()
                && !asked.contains(&client.account)
                && !self.accounts.contains_key(&client.account)
            {
                asked.push(client.account.clone());
            }
        }
        if asked.is_empty() {
            return;
        }
        self.named += 1;
        self.naming.clone_from(&asked);
        requests.run(Errand::AccountNames(asked), Reply::ConsentNames(self.named));
    }
}

#[cfg(test)]
mod tests {
    //! The programs that deliver sensors, as far as the card uses them, and
    //! the logic of what is kept of them.

    use super::*;
    use crate::bridge::Connection;
    use crate::words::Speech;
    use serde_json::json;

    pub(crate) const WATER_ACCOUNT: &str = "S-1-5-21-1000-2000-3000-1002";

    pub(crate) fn water() -> ApiClient {
        serde_json::from_value(json!({
            "id": "wasser-bruecke",
            "name": "Wasser-Brücke",
            "account": WATER_ACCOUNT,
            "validity_s": 30,
            "sensors": [
                { "id": "wasser-ein", "name": "Wasser ein", "kind": "temperature" },
                { "id": "pumpe", "name": "Pumpe", "kind": "speed" },
            ],
        }))
        .expect("an approval")
    }

    pub(crate) fn lights() -> ConsentRequest {
        serde_json::from_value(json!({
            "id": "licht",
            "name": "Lichtsteuerung",
            "account": "S-1-5-21-1000-2000-3000-1003",
            "account_name": r"PC\licht",
            "validity_s": 60,
            "sensors": [{ "id": "gehaeuse", "name": "Gehäuse", "kind": "temperature" }],
        }))
        .expect("a request")
    }

    fn connected(rights: Vec<Right>) -> Model {
        Model {
            connected: true,
            connection: Some(Connection {
                connected: true,
                rights,
                ..Connection::default()
            }),
            ..Model::default()
        }
    }

    fn methods(requests: &mut Requests) -> Vec<(&'static str, Value)> {
        requests
            .take()
            .into_iter()
            .map(|request| (request.method, request.params))
            .collect()
    }

    #[test]
    fn it_reads_when_the_session_may_operate_when_a_program_asks_and_on_a_change() {
        let mut consents = Consents::default();
        let mut requests = Requests::default();
        // Without "Bedienen" nothing is read.
        consents.follow(&connected(vec![Right::Read]), &mut requests);
        assert!(!requests.any());
        let mut model = connected(vec![Right::Read, Right::Operate]);
        consents.follow(&model, &mut requests);
        assert_eq!(methods(&mut requests), [("api.consents.list", json!({}))]);
        consents.follow(&model, &mut requests);
        assert!(!requests.any());
        // A program asks.
        model.consents_heard += 1;
        consents.follow(&model, &mut requests);
        assert_eq!(methods(&mut requests).len(), 1);
        // An older answer is dropped, the newest taken; the names asked of
        // Windows for the approvals.
        let words = Speech::default();
        let mut toasts = Toasts::default();
        let list = json!({ "granted": [water()], "pending": [lights()] });
        consents.answered(
            Reply::Consents(1),
            &Ok(json!({ "granted": [], "pending": [] })),
            &mut requests,
            &mut toasts,
            0.0,
            &*words,
        );
        assert!(!consents.read);
        consents.answered(
            Reply::Consents(2),
            &Ok(list),
            &mut requests,
            &mut toasts,
            0.0,
            &*words,
        );
        assert!(consents.read);
        assert_eq!(consents.granted, [water()]);
        assert_eq!(consents.pending, [lights()]);
        assert_eq!(
            requests.take_errands(),
            [(
                Errand::AccountNames(vec![WATER_ACCOUNT.to_owned()]),
                Reply::ConsentNames(1)
            )]
        );
        consents.answered(
            Reply::ConsentNames(1),
            &Ok(json!([r"PC\wasser"])),
            &mut requests,
            &mut toasts,
            0.0,
            &*words,
        );
        assert_eq!(
            consents.accounts.get(WATER_ACCOUNT),
            Some(&Some(r"PC\wasser".to_owned()))
        );
    }

    /// ADR-0270: taking back is one `api.consents.decide` with
    /// `revoke: true`, also for a program allowed that asks for more - the
    /// service refuses the request with it -, and the receipt of a decision.
    #[test]
    fn taking_back_is_one_request_with_revoke_and_says_so_once() {
        let words = Speech::default();
        let mut consents = Consents {
            granted: vec![water()],
            pending: vec![
                serde_json::from_value(json!({
                    "id": "wasser-bruecke",
                    "name": "Wasser-Brücke",
                    "account": WATER_ACCOUNT,
                    "account_name": r"PC\wasser",
                    "validity_s": 30,
                    "sensors": [],
                }))
                .expect("a request"),
            ],
            read: true,
            ..Consents::default()
        };
        let mut requests = Requests::default();
        let mut toasts = Toasts::default();
        consents.decide(
            "wasser-bruecke",
            "Wasser-Brücke",
            Act::Revoke,
            &mut requests,
        );
        assert_eq!(consents.busy(), Some("wasser-bruecke"));
        // A second press while it is on its way does nothing.
        consents.decide("licht", "Lichtsteuerung", Act::Allow, &mut requests);
        let sent = methods(&mut requests);
        assert_eq!(
            sent,
            [(
                "api.consents.decide",
                json!({ "id": "wasser-bruecke", "allow": false, "revoke": true })
            )]
        );
        consents.answered(
            Reply::ConsentDecided(1),
            &Ok(json!({ "id": "wasser-bruecke", "granted": false, "revision": 8 })),
            &mut requests,
            &mut toasts,
            0.0,
            &*words,
        );
        assert_eq!(consents.busy(), None);
        let said: Vec<_> = toasts.receipts().cloned().collect();
        assert_eq!(said.len(), 1);
        assert_eq!(
            said[0].title,
            "„Wasser-Brücke“ zurückgenommen – seine Sensoren sind entfernt."
        );
        // The list is read again afterwards, and nothing more is decided.
        assert_eq!(methods(&mut requests), [("api.consents.list", json!({}))]);

        // With nothing waiting, the same one call.
        consents.pending.clear();
        consents.decide(
            "wasser-bruecke",
            "Wasser-Brücke",
            Act::Revoke,
            &mut requests,
        );
        assert_eq!(
            methods(&mut requests),
            [(
                "api.consents.decide",
                json!({ "id": "wasser-bruecke", "allow": false, "revoke": true })
            )]
        );
    }

    /// ADR-0270: a question answered after its request left is
    /// answered `not_found` - "Ablehnen" and "Zulassen" alike. It is no
    /// refusal to stand in the dialog: the question goes, the next one
    /// stands, a warning says that the program no longer asks, and the list
    /// is read again.
    #[test]
    fn a_question_answered_after_its_request_left_says_so_and_goes() {
        let words = Speech::default();
        for allow in [false, true] {
            let mut toasts = Toasts::default();
            let mut consents = Consents::default();
            let mut requests = Requests::default();
            let mut model = connected(vec![Right::Read, Right::Operate]);
            consents.follow(&model, &mut requests);
            for (id, name) in [("wasser", "Wasser-Brücke"), ("licht", "Lichtsteuerung")] {
                model.consents_heard += 1;
                model.consent = Some(asking(id, name));
                consents.follow(&model, &mut requests);
            }
            let _ = requests.take();
            consents.answer(allow, &mut requests);
            assert_eq!(
                methods(&mut requests),
                [(
                    "api.consents.decide",
                    json!({ "id": "wasser", "allow": allow })
                )]
            );

            consents.answered(
                Reply::ConsentDecided(1),
                &Err(Failure::of(FailureCode::NotFound)),
                &mut requests,
                &mut toasts,
                0.0,
                &*words,
            );

            assert_eq!(
                consents.question().map(|asked| asked.id.as_str()),
                Some("licht"),
                "{allow}"
            );
            assert!(consents.refused.is_none(), "{allow}");
            assert_eq!(consents.busy(), None);
            let said: Vec<_> = toasts.receipts().cloned().collect();
            assert_eq!(said.len(), 1, "{allow}");
            assert_eq!(said[0].kind, ToastKind::Warn);
            assert_eq!(
                said[0].title,
                "„Wasser-Brücke“ fragt nicht mehr an – geändert wurde nichts."
            );
            assert_eq!(toasts.failures().count(), 0);
            assert_eq!(methods(&mut requests), [("api.consents.list", json!({}))]);
        }
    }

    /// "says a refusal of the service in the window's words".
    #[test]
    fn a_refusal_is_said_in_the_window_s_words_and_the_list_read_again() {
        let words = Speech::default();
        let mut consents = Consents {
            pending: vec![lights()],
            read: true,
            ..Consents::default()
        };
        let mut requests = Requests::default();
        let mut toasts = Toasts::default();
        consents.decide("licht", "Lichtsteuerung", Act::Allow, &mut requests);
        let _ = requests.take();
        consents.answered(
            Reply::ConsentDecided(1),
            &Err(Failure::of(FailureCode::NotFound)),
            &mut requests,
            &mut toasts,
            0.0,
            &*words,
        );
        let said: Vec<_> = toasts.failures().cloned().collect();
        assert_eq!(said[0].title, words.programs_not_changed());
        assert_eq!(
            said[0].hint.as_deref(),
            Some(words.programs_refusal("not_found").as_str())
        );
        assert_eq!(methods(&mut requests)[0].0, "api.consents.list");
    }

    /// A request as the service sends it with `api.consent_requested`.
    fn asking(id: &str, name: &str) -> ConsentRequest {
        serde_json::from_value(json!({
            "id": id,
            "name": name,
            "account": "S-1-5-21-1000-2000-3000-1009",
            "account_name": r"PC\Wasser",
            "validity_s": 30,
            "sensors": [{ "id": "ein", "name": "Wasser ein", "kind": "temperature" }],
        }))
        .expect("a request")
    }

    /// The list answered with these requests waiting, to the reading last
    /// asked for.
    fn listed(consents: &mut Consents, pending: &[ConsentRequest], requests: &mut Requests) {
        let words = Speech::default();
        let mut toasts = Toasts::default();
        let number = consents.reading;
        consents.answered(
            Reply::Consents(number),
            &Ok(json!({ "granted": [], "pending": pending })),
            requests,
            &mut toasts,
            0.0,
            &*words,
        );
    }

    /// The question asks a program that asks while the window stands, asks
    /// several requests one after the other, and sends a yes for the program
    /// and lets the dialog go.
    #[test]
    fn the_question_asks_each_request_once_in_the_order_they_came() {
        let words = Speech::default();
        let mut toasts = Toasts::default();
        let mut consents = Consents::default();
        let mut requests = Requests::default();
        let mut model = connected(vec![Right::Read, Right::Operate]);
        consents.follow(&model, &mut requests);
        listed(&mut consents, &[], &mut requests);
        assert!(consents.question().is_none());
        for (id, name) in [("wasser", "Wasser-Brücke"), ("licht", "Lichtsteuerung")] {
            model.consents_heard += 1;
            model.consent = Some(asking(id, name));
            consents.follow(&model, &mut requests);
        }
        assert_eq!(
            consents.question().map(|asked| asked.id.as_str()),
            Some("wasser")
        );
        // A reading that lists both keeps their order.
        listed(
            &mut consents,
            &[
                asking("wasser", "Wasser-Brücke"),
                asking("licht", "Lichtsteuerung"),
            ],
            &mut requests,
        );
        let _ = requests.take();
        consents.answer(true, &mut requests);
        let sent = methods(&mut requests);
        assert_eq!(
            sent,
            [(
                "api.consents.decide",
                json!({ "id": "wasser", "allow": true })
            )]
        );
        consents.answered(
            Reply::ConsentDecided(1),
            &Ok(json!({ "id": "wasser", "granted": true, "revision": 3 })),
            &mut requests,
            &mut toasts,
            0.0,
            &*words,
        );
        // The next one stands at once, and nothing was said of the yes.
        assert_eq!(
            consents.question().map(|asked| asked.id.as_str()),
            Some("licht")
        );
        assert_eq!(toasts.receipts().count(), 0);
        consents.answer(false, &mut requests);
        let sent = methods(&mut requests);
        assert_eq!(
            sent.last(),
            Some(&(
                "api.consents.decide",
                json!({ "id": "licht", "allow": false })
            ))
        );
    }

    /// "says a refusal of the service in the dialog, and stays", and "lets
    /// Escape leave the request waiting, and sends nothing".
    #[test]
    fn a_refusal_stays_with_the_question_and_later_sends_nothing() {
        let words = Speech::default();
        let mut toasts = Toasts::default();
        let mut consents = Consents::default();
        let mut requests = Requests::default();
        let mut model = connected(vec![Right::Operate]);
        consents.follow(&model, &mut requests);
        model.consents_heard += 1;
        model.consent = Some(asking("wasser", "Wasser-Brücke"));
        consents.follow(&model, &mut requests);
        let _ = requests.take();
        consents.answer(true, &mut requests);
        // Both buttons rest while it is on its way.
        assert!(consents.busy().is_some());
        consents.answer(false, &mut requests);
        assert_eq!(methods(&mut requests).len(), 1);
        consents.answered(
            Reply::ConsentDecided(1),
            &Err(Failure::of(FailureCode::Unauthorized)),
            &mut requests,
            &mut toasts,
            0.0,
            &*words,
        );
        assert_eq!(
            consents.refused.as_ref().map(|failure| failure.code),
            Some(FailureCode::Unauthorized)
        );
        assert_eq!(toasts.failures().count(), 0);
        // The reading after it does not take the question away.
        listed(&mut consents, &[], &mut requests);
        assert_eq!(
            consents.question().map(|asked| asked.id.as_str()),
            Some("wasser")
        );
        let _ = requests.take();
        consents.later();
        assert!(consents.question().is_none());
        assert!(consents.refused.is_none());
        assert!(!requests.any());
    }

    /// "asks nothing of a session that may not operate", and "asks what
    /// waited once the right comes" - but not again what was asked.
    #[test]
    fn what_waited_is_asked_once_the_right_comes_and_never_twice() {
        let mut consents = Consents::default();
        let mut requests = Requests::default();
        let mut model = connected(vec![Right::Read]);
        model.consents_heard += 1;
        model.consent = Some(asking("wasser", "Wasser-Brücke"));
        consents.follow(&model, &mut requests);
        assert!(consents.question().is_none());
        model.connection = connected(vec![Right::Read, Right::Operate]).connection;
        consents.follow(&model, &mut requests);
        listed(
            &mut consents,
            &[asking("wasser", "Wasser-Brücke")],
            &mut requests,
        );
        assert_eq!(
            consents.question().map(|asked| asked.id.as_str()),
            Some("wasser")
        );
        consents.later();
        // A later reading does not ask it again.
        consents.refresh(&mut requests);
        listed(
            &mut consents,
            &[asking("wasser", "Wasser-Brücke")],
            &mut requests,
        );
        assert!(consents.question().is_none());
    }

    /// "reads the list again when the configuration changed": a new revision
    /// of the stored configuration asks once more, and the list then answered
    /// is the card's.
    #[test]
    fn it_reads_the_list_again_when_the_configuration_changed() {
        let mut consents = Consents::default();
        let mut requests = Requests::default();
        let words = Speech::default();
        let mut toasts = Toasts::default();
        let at = |revision: u64| {
            let mut config = crate::contents::tests::a_config(json!({}));
            config.revision = revision;
            let mut model = connected(vec![Right::Read, Right::Operate]);
            model.profiles = Some(crate::bridge::Profiles::of(&hwcockpit_ipc::ConfigResult {
                revision,
                config,
                withheld: Vec::new(),
                board: None,
            }));
            model
        };
        consents.follow(&at(7), &mut requests);
        let first = requests.take();
        assert_eq!(first.len(), 1);
        consents.answered(
            first[0].reply,
            &Ok(json!({ "granted": [], "pending": [] })),
            &mut requests,
            &mut toasts,
            0.0,
            &*words,
        );
        consents.follow(&at(7), &mut requests);
        assert!(!requests.any());
        // Somebody else stored: revision 9.
        consents.follow(&at(9), &mut requests);
        let again = requests.take();
        assert_eq!(
            again
                .iter()
                .map(|request| request.method)
                .collect::<Vec<_>>(),
            ["api.consents.list"]
        );
        consents.answered(
            again[0].reply,
            &Ok(json!({ "granted": [water()], "pending": [] })),
            &mut requests,
            &mut toasts,
            0.0,
            &*words,
        );
        assert_eq!(consents.granted, [water()]);
        assert_eq!(consents.granted[0].name, "Wasser-Brücke");
    }
}
