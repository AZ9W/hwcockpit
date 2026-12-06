// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Handing every output to the BIOS, and taking them back (ADR-0037).
//!
//! One for the window, kept by the frame's state (`State::handover`): the
//! overview's band, the outputs' page, the service's page and the command
//! palette all start from here, and the tray's menu asks for the
//! same two methods (`tray::call_handover`).
//!
//! **Neither direction is asked about** (ADR-0244): one press hands every
//! output to its board, from wherever it is made, as the tray's entry always
//! did. Handing over leads into the safe state, and the way back is one press
//! as well - so what covers a slip is not a question before it but a receipt
//! after it that carries the way back: "Regelung wieder aufnehmen" on the
//! toast that says every output is with the BIOS ([`Handover::answered`],
//! `Does::Resume`).
//!
//! The receipt is of the press, and stays only as long as it is true: it
//! offers something, so it does not go by itself (`toasts.rs`), and it is
//! taken away once the outputs are taken back - by this window, or by
//! anybody else, as the status says ([`Handover::follow`]). Taking back has
//! no receipt of its own: it restores the ordinary state, which the band,
//! the outputs' page's banner and the status bar say as they read `holding`
//! from the status - asked for again the moment the call returns
//! (`REFRESHES_STATUS` in `bridge.rs`, `live.refresh`). A refusal in either
//! direction is said as a failure that stays until it is closed.

use hwcockpit_ipc::Right;

use crate::model::Model;
use crate::requests::{Answer, Reply, Requests};
use crate::shell::toasts::{Does, ToastAction, ToastKind, Toasts};
use crate::words::Words;

/// The window's one handover.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Handover {
    /// Whether a call is on its way, so a second one cannot start beside it.
    pub(crate) busy: bool,
    /// Whether this session may do either, as the frame last saw it
    /// ([`allowed`]).
    allowed: bool,
    /// The receipt of the last hand-over, by its toast's identifier, while
    /// it may still be on screen.
    receipt: Option<u64>,
    /// Whether the status has said that every output is with the BIOS since
    /// that receipt came: until it has, a status that says otherwise is only
    /// older than the answer, not a taking back.
    seen: bool,
}

/// Whether the status says that every output is with the BIOS.
fn released(model: &Model) -> bool {
    model
        .status
        .as_ref()
        .and_then(|status| status.holding.as_deref())
        == Some("released")
}

/// Whether this session may do either: the service is there and the session
/// holds the right `operate` (`allowed`, the control page's `can_operate`).
pub(crate) fn allowed(model: &Model) -> bool {
    model.connected
        && model
            .connection
            .as_ref()
            .is_some_and(|connection| connection.rights.contains(&Right::Operate))
}

impl Handover {
    /// Takes in, every frame, whether this session may hand over at all, and
    /// takes the receipt away once the status says the outputs were taken
    /// back - from the tray, the command line or another window as well as
    /// from this one.
    pub(crate) fn follow(&mut self, model: &Model, toasts: &mut Toasts) {
        self.allowed = allowed(model);
        let Some(receipt) = self.receipt else {
            return;
        };
        if released(model) {
            self.seen = true;
        } else if self.seen {
            toasts.dismiss(receipt);
            self.receipt = None;
            self.seen = false;
        }
    }

    /// Hands every output to the BIOS, at once (ADR-0244); nothing where
    /// the session could not, or a call is on its way.
    pub(crate) fn release(&mut self, requests: &mut Requests) {
        self.send(true, requests);
    }

    /// Takes every output back, at once.
    pub(crate) fn resume(&mut self, requests: &mut Requests) {
        self.send(false, requests);
    }

    /// Sends the one call both directions are: the methods the tray's menu
    /// asks for as well (`tray::handover_method`).
    fn send(&mut self, on: bool, requests: &mut Requests) {
        if !self.allowed || self.busy {
            return;
        }
        self.busy = true;
        crate::tray::ask_handover(on, requests, Reply::Handed(on));
    }

    /// Takes the answer: a hand-over done is said by its receipt, with the
    /// way back on it; a taking back done takes that receipt away; a refusal
    /// in either direction is said as a failure that stays.
    pub(crate) fn answered(
        &mut self,
        on: bool,
        answer: &Answer,
        toasts: &mut Toasts,
        now: f64,
        words: &dyn Words,
    ) {
        self.busy = false;
        match answer {
            Err(failure) => {
                toasts.show(
                    ToastKind::Crit,
                    if on {
                        words.release_not_done()
                    } else {
                        words.resume_not_done()
                    },
                    Some(&words.save_problem(&failure.code.to_string())),
                    now,
                );
            }
            // One receipt at a time: a second hand-over, which the service
            // answers without changing anything, replaces the first.
            Ok(_) if on => {
                self.forget(toasts);
                self.receipt = Some(toasts.offer(
                    ToastKind::Ok,
                    words.released_all(),
                    Some(words.released_all_why()),
                    Some(ToastAction::new(words.resume_all(), Does::Resume)),
                    now,
                ));
            }
            Ok(_) => self.forget(toasts),
        }
    }

    /// Takes the receipt of the last hand-over away, where it stands.
    fn forget(&mut self, toasts: &mut Toasts) {
        if let Some(receipt) = self.receipt.take() {
            toasts.dismiss(receipt);
        }
        self.seen = false;
    }
}

#[cfg(test)]
mod tests {
    //! Every output handed to the BIOS and taken back.

    use super::*;
    use crate::bridge::{Connection, Failure, FailureCode};
    use crate::words::Speech;

    fn session(rights: Vec<Right>) -> Model {
        Model {
            connected: true,
            connection: Some(Connection {
                rights,
                ..Connection::default()
            }),
            ..Model::default()
        }
    }

    /// A session that may operate, with a status that says whether every
    /// output is with the BIOS.
    fn holding(released: bool) -> Model {
        let mut model = session(vec![Right::Operate]);
        model.status = Some(
            serde_json::from_value(serde_json::json!({
                "regulating": !released,
                "holding": released.then_some("released"),
                "emergency": false, "emergency_state": "armed",
                "emergency_controls": 0, "uptime_s": 0, "cycles": 0,
            }))
            .expect("a status"),
        );
        model
    }

    /// The receipts that offer the way back, by their titles.
    fn receipts(toasts: &Toasts) -> Vec<(String, Option<Does>)> {
        toasts
            .receipts()
            .map(|toast| {
                (
                    toast.title.clone(),
                    toast.action.as_ref().map(|action| action.does.clone()),
                )
            })
            .collect()
    }

    /// ADR-0244: one press sends the call, with no question before it, and
    /// no second call goes beside the first.
    #[test]
    fn it_hands_over_at_once_and_one_call_at_a_time() {
        let model = session(vec![Right::Read, Right::Operate]);
        let mut handover = Handover::default();
        let mut requests = Requests::default();
        let mut toasts = Toasts::default();
        handover.follow(&model, &mut toasts);
        handover.release(&mut requests);
        assert!(handover.busy);
        let sent = requests.take();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].method, "controls.release_all");
        assert_eq!(sent[0].reply, Reply::Handed(true));
        handover.release(&mut requests);
        handover.resume(&mut requests);
        assert!(!requests.any());
    }

    #[test]
    fn it_sends_nothing_without_the_right_to_operate_or_a_service() {
        let model = session(vec![Right::Read]);
        let mut handover = Handover::default();
        let mut requests = Requests::default();
        let mut toasts = Toasts::default();
        handover.follow(&model, &mut toasts);
        handover.release(&mut requests);
        handover.resume(&mut requests);
        assert!(!requests.any());
        handover.follow(&Model::default(), &mut toasts);
        handover.release(&mut requests);
        assert!(!requests.any());
    }

    /// ADR-0244: the receipt says that every output is with the BIOS and
    /// carries "Regelung wieder aufnehmen"; it stays until it is closed, and a
    /// second hand-over replaces it rather than stacking a second.
    #[test]
    fn a_hand_over_done_is_said_by_a_receipt_with_the_way_back() {
        let speech = Speech::default();
        let model = session(vec![Right::Operate]);
        let mut handover = Handover::default();
        let mut requests = Requests::default();
        let mut toasts = Toasts::default();
        handover.follow(&model, &mut toasts);
        handover.release(&mut requests);
        let done = Ok(serde_json::json!({ "released": true }));
        handover.answered(true, &done, &mut toasts, 1.0, &*speech);
        assert!(!handover.busy);
        assert_eq!(
            receipts(&toasts),
            [(speech.released_all().to_owned(), Some(Does::Resume))]
        );
        let toast = toasts.receipts().next().expect("the receipt");
        assert_eq!(toast.kind, ToastKind::Ok);
        assert_eq!(toast.hint.as_deref(), Some(speech.released_all_why()));
        assert_eq!(
            toast.action.as_ref().map(|action| action.label.as_str()),
            Some(speech.resume_all())
        );
        assert_eq!(toasts.follow(600.0), None, "it does not go by itself");
        assert_eq!(toasts.receipts().count(), 1);

        handover.release(&mut requests);
        handover.answered(true, &done, &mut toasts, 2.0, &*speech);
        assert_eq!(toasts.receipts().count(), 1, "one receipt at a time");
    }

    /// The receipt is taken away once the outputs are taken back: by this
    /// window's own call, or - seen in the status - by anybody else; a status
    /// older than the answer takes nothing away.
    #[test]
    fn the_receipt_goes_once_the_outputs_are_taken_back() {
        let speech = Speech::default();
        let model = session(vec![Right::Operate]);
        let done = Ok(serde_json::json!({ "released": true }));
        let mut handover = Handover::default();
        let mut requests = Requests::default();
        let mut toasts = Toasts::default();

        // Taken back by this window.
        handover.follow(&model, &mut toasts);
        handover.release(&mut requests);
        handover.answered(true, &done, &mut toasts, 1.0, &*speech);
        handover.resume(&mut requests);
        assert_eq!(requests.take()[1].method, "controls.resume");
        handover.answered(
            false,
            &Ok(serde_json::json!({ "released": false })),
            &mut toasts,
            2.0,
            &*speech,
        );
        assert_eq!(toasts.receipts().count(), 0);

        // Taken back elsewhere: the status before the answer's refresh says
        // nothing yet; the one after says released, the next one not.
        handover.release(&mut requests);
        handover.answered(true, &done, &mut toasts, 3.0, &*speech);
        handover.follow(&holding(false), &mut toasts);
        assert_eq!(toasts.receipts().count(), 1, "a status from before");
        handover.follow(&holding(true), &mut toasts);
        assert_eq!(toasts.receipts().count(), 1);
        handover.follow(&holding(false), &mut toasts);
        assert_eq!(toasts.receipts().count(), 0, "taken back from the tray");
    }

    #[test]
    fn a_refusal_in_either_direction_is_said_in_its_own_words() {
        let model = session(vec![Right::Operate]);
        let mut handover = Handover::default();
        let mut requests = Requests::default();
        let mut toasts = Toasts::default();
        handover.follow(&model, &mut toasts);
        handover.resume(&mut requests);
        let sent = requests.take();
        assert_eq!(sent[0].method, "controls.resume");
        let speech = Speech::default();
        handover.answered(
            false,
            &Err(Failure::of(FailureCode::Unauthorized)),
            &mut toasts,
            1.0,
            &*speech,
        );
        assert!(!handover.busy);
        let said: Vec<_> = toasts.failures().collect();
        assert_eq!(said.len(), 1);
        assert_eq!(said[0].title, speech.resume_not_done());
        assert_eq!(said[0].kind, ToastKind::Crit);
        handover.release(&mut requests);
        handover.answered(
            true,
            &Err(Failure::of(FailureCode::Timeout)),
            &mut toasts,
            2.0,
            &*speech,
        );
        assert!(
            toasts
                .failures()
                .any(|toast| toast.title == speech.release_not_done())
        );
        assert_eq!(toasts.receipts().count(), 0, "no receipt for a refusal");
    }
}
