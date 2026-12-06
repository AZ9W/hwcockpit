// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The list of saved copies, and putting one of them back (ADR-0069), with what
//! the dialog keeps while it stands - the copies read, the one chosen, why the
//! list or the restore did not come about.
//!
//! One for the window, kept by the frame's state (`State::backups`): the row
//! on the settings page and the command palette open the list, and the
//! dialog is drawn once, outside the pages (`dialogs/backups.rs`), so that a
//! restore outlives the page it was started on.
//!
//! **What is in the list is read when the dialog opens and forgotten when it
//! closes**: the folder the copies live in belongs to the service, and a
//! list kept between two openings would be a claim about a folder nobody has
//! looked at since. Who may open it - the right "Verwalten", which
//! `config.backups` asks for - is decided where the button is.
//!
//! **Put back first, asked afterwards.** A restore replaces the whole
//! configuration, as an import does, so it ends the way an import ends: the
//! copy is in force, and a question stands until somebody keeps it or takes it
//! back (ADR-0023). Nothing about a copy but its counts can be read before it
//! is put back, so the question comes after the restore. Not where the file
//! that was there could not be read (ADR-0062, `config_sealed`): the service
//! runs on defaults then, a take-back would put those in force, and the restore
//! ends with a receipt.
//!
//! Each step is a request whose answer starts the next
//! ([`Backups::answered`]). The window's copy of what is stored is read again
//! by the bridge after a restore and after the take-back
//! (`STORES_A_CONFIGURATION` in `bridge.rs`); a failed take-back is
//! not read again, as the curve editor's is not.

use hwcockpit_config::Config;
use hwcockpit_ipc::methods::{self, Nothing};
use hwcockpit_ipc::{BackupInfo, BackupList, BackupRestored, ConfigResult};

use crate::bridge::{Failure, FailureCode};
use crate::contents::{Contents, contents_of};
use crate::requests::{Answer, Reply, Requests};
use crate::shell::toasts::{ToastKind, Toasts};
use crate::words::Words;

/// What the question after a restore weighs: the copy, against what was
/// (`Compared`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Compared {
    /// When the copy was taken - also its identifier.
    pub(crate) taken: u64,
    /// What is in force now; none where it could not be read back.
    pub(crate) now: Option<Contents>,
    /// What was in force a moment ago, and what the take-back puts back.
    pub(crate) before: Contents,
}

/// A restore on its way: the copy, what was in force before it - none where
/// the file that was there could not be read - and the service's answer
/// once it came.
#[derive(Debug, Clone)]
struct Restoring {
    taken: u64,
    /// The copy's format, where it is the one kept before a newer version
    /// moved the format on (ADR-0231): put back by its format.
    format: Option<u32>,
    sealed: bool,
    before: Option<Config>,
    restored: Option<BackupRestored>,
}

/// The window's one list of copies (`Backups`).
#[derive(Debug, Default)]
pub(crate) struct Backups {
    /// Whether the list stands.
    pub(crate) open: bool,
    /// The copies the service reports, newest first - none while nothing
    /// has been read yet (`copies`).
    pub(crate) copies: Option<Vec<BackupInfo>>,
    /// The copy chosen, by the second it was taken (`chosen`).
    pub(crate) chosen: Option<u64>,
    /// Why the list did not arrive, or why the restore did not go through:
    /// only one of the two can be standing (`refusal`).
    pub(crate) refusal: Option<Failure>,
    /// Whether the question after a restore stands, and what it says.
    pub(crate) confirming: bool,
    pub(crate) compared: Option<Compared>,
    /// Whether the take-back is on its way.
    pub(crate) reverting: bool,
    /// Which opening the list is read for: an answer for an earlier one is
    /// dropped.
    opening: u64,
    /// The restore on its way.
    restoring: Option<Restoring>,
    /// What the take-back stores, and the revision it quotes.
    undo: Option<(u64, Config)>,
    /// The name the file that was there went under, said with the receipt.
    set_aside: Option<String>,
}

impl Backups {
    /// Whether an answer is this store's.
    pub(crate) fn asks(reply: Reply) -> bool {
        matches!(
            reply,
            Reply::Backups(_)
                | Reply::BackupBefore
                | Reply::BackupRestored
                | Reply::BackupReadBack
                | Reply::BackupReverted
        )
    }

    /// Which opening of the list stands: what the dialog keeps for one
    /// opening is keyed by it.
    pub(crate) fn opening(&self) -> u64 {
        self.opening
    }

    /// Whether a restore is on its way (`restoring`).
    pub(crate) fn restoring(&self) -> bool {
        self.restoring.is_some()
    }

    /// Opens the list, and reads the copies as it appears: every opening
    /// asks again.
    pub(crate) fn show(&mut self, requests: &mut Requests) {
        if self.open {
            return;
        }
        self.open = true;
        self.read(requests);
    }

    /// Asks the service which copies there are (`read`).
    fn read(&mut self, requests: &mut Requests) {
        self.opening += 1;
        self.refusal = None;
        self.copies = None;
        self.chosen = None;
        requests.ask::<methods::ConfigBackups>(&Nothing {}, Reply::Backups(self.opening));
    }

    /// Lets the list go, and forgets what it read (`close`).
    pub(crate) fn close(&mut self) {
        self.open = false;
        self.copies = None;
        self.chosen = None;
        self.refusal = None;
    }

    /// Chooses a copy, by the second it was taken.
    pub(crate) fn choose(&mut self, taken: u64) {
        if self.restoring.is_none() {
            self.chosen = Some(taken);
        }
    }

    /// Puts the chosen copy back, and then asks whether it may stay
    /// (`restore`). `sealed` says the file that is there could not be read
    /// (`config_sealed` in the service's status): then there is nothing a
    /// take-back could go back to. What is in force is read first: it is
    /// what the take-back puts back.
    pub(crate) fn restore(&mut self, sealed: bool, requests: &mut Requests) {
        let Some(taken) = self.chosen else {
            return;
        };
        if self.restoring.is_some() || self.confirming || self.reverting {
            return;
        }
        self.refusal = None;
        let format = self
            .copies
            .as_ref()
            .and_then(|copies| copies.iter().find(|copy| copy.taken == taken))
            .and_then(|copy| copy.format);
        self.restoring = Some(Restoring {
            taken,
            format,
            sealed,
            before: None,
            restored: None,
        });
        if sealed {
            requests.ask::<methods::ConfigRestoreBackup>(
                &hwcockpit_ipc::RestoreBackup { taken, format },
                Reply::BackupRestored,
            );
        } else {
            requests.ask::<methods::ConfigGet>(&Nothing {}, Reply::BackupBefore);
        }
    }

    /// The copy stays: says so, and where the file that was there went
    /// (`keep`).
    pub(crate) fn keep(&mut self, toasts: &mut Toasts, now: f64, words: &dyn Words) {
        if !self.confirming {
            return;
        }
        let name = self.set_aside.take();
        self.confirming = false;
        self.compared = None;
        self.undo = None;
        let hint = name.map(|name| words.backup_set_aside(&name, false));
        toasts.show(ToastKind::Ok, words.backup_restored(), hint.as_deref(), now);
    }

    /// Puts back what was in force before the restore - the take-back of the
    /// question, by a press or by Escape (`revert`). A save like any other,
    /// quoting the revision the restore produced, with its warnings accepted:
    /// what goes back was stored before, warnings and all. Only once: the
    /// copy is let go before it is sent.
    pub(crate) fn revert(&mut self, requests: &mut Requests) {
        if !self.confirming {
            return;
        }
        let Some((base, config)) = self.undo.take() else {
            return;
        };
        self.confirming = false;
        self.compared = None;
        self.reverting = true;
        requests.ask::<methods::ConfigPutStored>(
            &hwcockpit_ipc::ConfigPut {
                base_revision: base,
                config,
                accept_warnings: true,
            },
            Reply::BackupReverted,
        );
    }

    /// Takes an answer of the service.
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
            Reply::Backups(opening) => {
                if opening != self.opening || !self.open {
                    return;
                }
                match answer {
                    Ok(value) => match serde_json::from_value::<BackupList>(value.clone()) {
                        Ok(list) => self.copies = Some(list.backups),
                        Err(error) => {
                            self.refusal =
                                Some(Failure::logged(FailureCode::ProtocolError, &error));
                        }
                    },
                    Err(failure) => self.refusal = Some(failure.clone()),
                }
            }
            Reply::BackupBefore => self.before_read(answer, requests),
            Reply::BackupRestored => self.restored(answer, requests),
            Reply::BackupReadBack => self.read_back(answer, toasts, now, words),
            Reply::BackupReverted => {
                self.reverting = false;
                let name = self.set_aside.take();
                match answer {
                    Ok(_) => {
                        toasts.show(
                            ToastKind::Ok,
                            words.backup_taken_back(),
                            Some(words.backup_taken_back_why()),
                            now,
                        );
                    }
                    Err(failure) => {
                        toasts.show(
                            ToastKind::Crit,
                            words.backup_not_taken_back(),
                            Some(
                                &words.backup_revert_problem(
                                    &failure.code.to_string(),
                                    name.as_deref(),
                                ),
                            ),
                            now,
                        );
                    }
                }
            }
            _ => {}
        }
    }

    /// What was in force, read: the copy is put back next.
    fn before_read(&mut self, answer: &Answer, requests: &mut Requests) {
        let Some(restoring) = self.restoring.as_mut() else {
            return;
        };
        match answer.clone().and_then(|value| {
            serde_json::from_value::<ConfigResult>(value)
                .map_err(|error| Failure::logged(FailureCode::ProtocolError, &error))
        }) {
            Ok(before) => {
                restoring.before = Some(before.config);
                requests.ask::<methods::ConfigRestoreBackup>(
                    &hwcockpit_ipc::RestoreBackup {
                        taken: restoring.taken,
                        format: restoring.format,
                    },
                    Reply::BackupRestored,
                );
            }
            Err(failure) => self.refused(failure),
        }
    }

    /// The copy is put back: what is in force is read back, and the copy
    /// counted off that reading - the service tells every session but this
    /// one (`ipc.md`, 8b).
    fn restored(&mut self, answer: &Answer, requests: &mut Requests) {
        let Some(restoring) = self.restoring.as_mut() else {
            return;
        };
        match answer.clone().and_then(|value| {
            serde_json::from_value::<BackupRestored>(value)
                .map_err(|error| Failure::logged(FailureCode::ProtocolError, &error))
        }) {
            Ok(restored) => {
                restoring.restored = Some(restored);
                requests.ask::<methods::ConfigGet>(&Nothing {}, Reply::BackupReadBack);
            }
            Err(failure) => self.refused(failure),
        }
    }

    /// What is in force, read back: the list goes, and the question comes in
    /// one breath - or, where the file that was there could not be read,
    /// the receipt.
    fn read_back(&mut self, answer: &Answer, toasts: &mut Toasts, now: f64, words: &dyn Words) {
        let Some(Restoring {
            taken,
            sealed,
            before,
            restored: Some(restored),
            ..
        }) = self.restoring.take()
        else {
            return;
        };
        // Counted where it is the copy just put back.
        let held = answer
            .as_ref()
            .ok()
            .and_then(|value| serde_json::from_value::<ConfigResult>(value.clone()).ok())
            .filter(|stored| stored.revision == restored.revision)
            .map(|stored| contents_of(&stored.config, None));
        self.close();
        match before {
            Some(before) if !sealed => {
                self.set_aside = restored.set_aside;
                self.compared = Some(Compared {
                    taken,
                    now: held,
                    before: contents_of(&before, None),
                });
                self.undo = Some((restored.revision, before));
                self.confirming = true;
            }
            _ => {
                let hint = words.backup_restored_hint(
                    held.as_ref().map(Contents::counted).as_ref(),
                    restored.set_aside.as_deref(),
                );
                toasts.show(ToastKind::Ok, words.backup_restored(), hint.as_deref(), now);
            }
        }
    }

    /// The restore did not go through: said under the copies, where the
    /// button was pressed, and nothing put back after it.
    fn refused(&mut self, failure: Failure) {
        self.restoring = None;
        self.refusal = Some(failure);
    }

    /// The question after a restore, as a picture shows it.
    #[cfg(test)]
    #[cfg(feature = "mock")]
    pub(crate) fn pictured_kept(compared: Compared) -> Self {
        Self {
            confirming: true,
            compared: Some(compared),
            ..Self::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::contents::tests::{a_config, a_profile};
    use crate::words::Speech;

    /// When the chosen copy was taken - also its identifier.
    const TAKEN: u64 = 1_700_000_200;

    /// The name the service set the file that was there aside under.
    const ASIDE: &str = "config.json.broken-1700000300";

    /// What is in force before the restore: three profiles, one running.
    fn before() -> Config {
        a_config(json!({
            "revision": 7,
            "profiles": [
                a_profile("p1", json!({}), "Leise"),
                a_profile("p2", json!({}), "Laut"),
                a_profile("p3", json!({}), "Nacht"),
            ],
            "active_profile": "p2",
            "controls": { "pwm/0": {}, "pwm/1": {} },
        }))
    }

    /// What the copy holds, as it reads once it is in force.
    fn after() -> Config {
        a_config(json!({
            "revision": 8,
            "profiles": [a_profile("p1", json!({}), "Leise"), a_profile("p2", json!({}), "Laut")],
            "active_profile": "p1",
            "controls": { "pwm/0": {}, "pwm/1": {} },
            "curves": [{ "profile": "p1", "type": "flat", "id": "c1", "name": "Fest", "percent": 40 }],
        }))
    }

    #[expect(
        clippy::unnecessary_wraps,
        reason = "an answer in the shape the service's answers have"
    )]
    fn stored(revision: u64, config: &Config) -> Answer {
        Ok(json!({ "revision": revision, "config": config }))
    }

    /// The store, the copy chosen, and a restore asked for and answered as
    /// the service answers it.
    struct World {
        backups: Backups,
        requests: Requests,
        toasts: Toasts,
        speech: Speech,
    }

    impl World {
        fn new() -> Self {
            let mut world = Self {
                backups: Backups::default(),
                requests: Requests::default(),
                toasts: Toasts::default(),
                speech: Speech::default(),
            };
            world.backups.show(&mut world.requests);
            let read = world.requests.take();
            assert_eq!(read[0].method, "config.backups");
            world.answer(
                read[0].reply,
                &Ok(json!({ "backups": [{ "taken": TAKEN, "revision": 3, "curves": 1, "profiles": 2 }] })),
            );
            world.backups.choose(TAKEN);
            world
        }

        fn answer(&mut self, reply: Reply, answer: &Answer) {
            self.backups.answered(
                reply,
                answer,
                &mut self.requests,
                &mut self.toasts,
                1.0,
                &*self.speech,
            );
        }

        /// Answers what was asked, in turn, as `answers` says by method.
        fn serve(&mut self, answers: &dyn Fn(&str) -> Answer) -> Vec<(&'static str, Value)> {
            let mut asked = Vec::new();
            loop {
                let taken = self.requests.take();
                if taken.is_empty() {
                    return asked;
                }
                for request in taken {
                    asked.push((request.method, request.params.clone()));
                    let answer = answers(request.method);
                    self.answer(request.reply, &answer);
                }
            }
        }

        fn last_toast(&self) -> Option<(ToastKind, String, Option<String>)> {
            self.toasts
                .receipts()
                .chain(self.toasts.failures())
                .last()
                .map(|toast| (toast.kind, toast.title.clone(), toast.hint.clone()))
        }
    }

    /// The service's answers: the copy put back is what is stored from then
    /// on.
    fn service(method: &str) -> Answer {
        match method {
            "config.get" => stored(7, &before()),
            "config.restore_backup" => Ok(json!({ "revision": 8, "set_aside": ASIDE })),
            "config.put" => Ok(json!({ "revision": 9 })),
            other => panic!("not asked for: {other}"),
        }
    }

    /// The same, `config.get` reading the copy once it is put back.
    fn restoring(world: &mut World, sealed: bool) -> Vec<(&'static str, Value)> {
        world.backups.restore(sealed, &mut world.requests);
        let mut restored = false;
        let mut asked = Vec::new();
        loop {
            let taken = world.requests.take();
            if taken.is_empty() {
                return asked;
            }
            for request in taken {
                asked.push((request.method, request.params.clone()));
                let answer = match request.method {
                    "config.get" if restored => stored(8, &after()),
                    "config.restore_backup" => {
                        restored = true;
                        service(request.method)
                    }
                    other => service(other),
                };
                world.answer(request.reply, &answer);
            }
        }
    }

    #[test]
    fn it_reads_what_is_in_force_first_because_that_is_what_the_take_back_puts_back() {
        let mut world = World::new();
        let asked = restoring(&mut world, false);
        let methods: Vec<&str> = asked.iter().map(|(method, _)| *method).collect();
        assert_eq!(
            methods,
            ["config.get", "config.restore_backup", "config.get"]
        );
        assert_eq!(asked[1].1, json!({ "taken": TAKEN }));
    }

    #[test]
    fn it_asks_afterwards_and_counts_the_copy_against_what_was_there() {
        let mut world = World::new();
        restoring(&mut world, false);
        assert!(!world.backups.open);
        assert!(world.backups.confirming);
        let compared = world.backups.compared.clone().expect("the question");
        assert_eq!(compared.taken, TAKEN);
        let now = compared.now.expect("read back");
        assert_eq!(now.profiles, ["Leise", "Laut"]);
        assert_eq!(now.curves, 1);
        assert_eq!(compared.before.profiles.len(), 3);
        assert_eq!(compared.before.active.as_deref(), Some("Laut"));
        // Nothing is said before the question is answered.
        assert_eq!(world.last_toast(), None);
        // In its own words, counting what came back.
        let body = world.speech.backup_kept_body(
            compared.taken,
            Some(&now.counted()),
            &compared.before.counted(),
        );
        assert!(body.contains("2 Profile (vorher 3)"), "{body}");
        assert!(body.contains("„Leise“ (vorher „Laut“)"), "{body}");
    }

    #[test]
    fn it_says_a_refusal_and_puts_nothing_in_force() {
        let mut world = World::new();
        world.backups.restore(false, &mut world.requests);
        let asked = world.serve(&|method| match method {
            "config.restore_backup" => Err(Failure::of(FailureCode::ValidationFailed)),
            other => service(other),
        });
        assert!(asked.iter().all(|(method, _)| *method != "config.put"));
        assert_eq!(
            world.backups.refusal.as_ref().map(|failure| failure.code),
            Some(FailureCode::ValidationFailed)
        );
        assert!(!world.backups.confirming);
        assert!(world.backups.open, "the refusal stays under the copies");
    }

    /// The service runs on defaults then: a take-back would put those in
    /// force, not the file, and no command puts the file back.
    #[test]
    fn it_does_not_ask_where_the_file_that_was_there_could_not_be_read() {
        let mut world = World::new();
        let asked = restoring(&mut world, true);
        assert_eq!(asked[0].0, "config.restore_backup");
        assert!(!world.backups.confirming);
        let (kind, title, hint) = world.last_toast().expect("a receipt");
        assert_eq!(kind, ToastKind::Ok);
        assert_eq!(title, world.speech.backup_restored());
        let hint = hint.expect("a hint");
        assert!(hint.contains(&world.speech.backup_set_aside(ASIDE, true)));
        assert!(hint.contains("2 Profile"));
    }

    #[test]
    fn keeping_it_says_so_and_where_the_file_went_and_lets_the_take_back_go() {
        let mut world = World::new();
        restoring(&mut world, false);
        let speech = world.speech;
        world.backups.keep(&mut world.toasts, 2.0, &*speech);
        world.backups.revert(&mut world.requests);
        assert!(!world.backups.confirming);
        assert!(!world.requests.any());
        let (_, title, hint) = world.last_toast().expect("a receipt");
        assert_eq!(title, speech.backup_restored());
        assert_eq!(hint, Some(speech.backup_set_aside(ASIDE, false)));
    }

    #[test]
    fn taking_it_back_puts_back_exactly_what_was_in_force_quoting_the_restore() {
        let mut world = World::new();
        restoring(&mut world, false);
        world.backups.revert(&mut world.requests);
        let asked = world.serve(&service);
        assert_eq!(asked[0].0, "config.put");
        assert_eq!(asked[0].1["base_revision"], 8);
        assert_eq!(
            asked[0].1["config"],
            serde_json::to_value(before()).expect("a document")
        );
        // What goes back was stored before, warnings and all.
        assert_eq!(asked[0].1["accept_warnings"], true);
        assert!(!world.backups.confirming);
        assert_eq!(
            world.last_toast().map(|toast| toast.1),
            Some(world.speech.backup_taken_back().to_owned())
        );
        // Once: the copy was let go before it was sent.
        world.backups.revert(&mut world.requests);
        assert!(!world.requests.any());
    }

    #[test]
    fn a_take_back_that_did_not_go_through_says_where_the_configuration_from_before_lies() {
        let mut world = World::new();
        restoring(&mut world, false);
        world.backups.revert(&mut world.requests);
        world.serve(&|method| match method {
            "config.put" => Err(Failure::of(FailureCode::InternalError)),
            other => service(other),
        });
        let (kind, title, hint) = world.last_toast().expect("a failure");
        assert_eq!(kind, ToastKind::Crit);
        assert_eq!(title, world.speech.backup_not_taken_back());
        assert!(hint.expect("a hint").contains(ASIDE));
    }

    /// The list is read as it opens, and forgotten as it closes.
    #[test]
    fn the_list_is_read_anew_with_every_opening_and_an_old_answer_dropped() {
        let mut world = World::new();
        assert_eq!(world.backups.copies.as_ref().map(Vec::len), Some(1));
        world.backups.close();
        assert!(world.backups.copies.is_none());
        world.backups.show(&mut world.requests);
        let read = world.requests.take();
        // An answer of the first opening is not this one's.
        world.answer(Reply::Backups(1), &Ok(json!({ "backups": [] })));
        assert!(world.backups.copies.is_none());
        world.answer(read[0].reply, &Ok(json!({ "backups": [] })));
        assert_eq!(world.backups.copies.as_ref().map(Vec::len), Some(0));
        let failed = Err(Failure::of(FailureCode::Unauthorized));
        world.backups.close();
        world.backups.show(&mut world.requests);
        let read = world.requests.take();
        world.answer(read[0].reply, &failed);
        assert_eq!(
            world.backups.refusal.as_ref().map(|failure| failure.code),
            Some(FailureCode::Unauthorized)
        );
    }
}
