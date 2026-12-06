// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Exporting and importing the configuration (F-041, ADR-0023).
//!
//! The file is the event loop's to read and write (`control::Host`), in the
//! person's own account and through the system's own dialogs: this window never
//! names a path it could write to. What is left here is the rest of an import -
//! the summary a file is shown in before anything is replaced, storing it, and
//! the question after that, which stands until somebody keeps the import or
//! takes it back - and the receipts of an export.
//!
//! One for the window, kept by the frame's state (`State::transfer`): the
//! settings page and the command palette both start from here, and the
//! dialog that shows it is drawn once (`dialogs/import.rs`), so an import
//! outlives the page it was started on.
//!
//! **Windows' open and save dialogs are errands of the event loop**
//! (`Errand::OpenConfig`, `Errand::ExportConfig`): Windows' own dialogs
//! over the window in the real one (`control::Host`); the made-up Windows
//! of `--mock` hands over its file and says where it exported.
//!
//! **The export's receipt offers "Ordner öffnen"**: Explorer on the folder the
//! file went to, with the file selected (`Errand::Reveal`); the receipt stays
//! until it is closed while it offers that, so the path does not go after four
//! seconds either. `control::Host` shows only a file it exported itself in this
//! run, by the path it answered the export with.
//!
//! The window's copy of what is stored is read again by the bridge after
//! the import and after the take-back (`STORES_A_CONFIGURATION` in
//! `bridge.rs`). Where nobody can say what
//! became of them - an import that timed out, a take-back that failed -
//! what is in force is read here (`config.get`, `Reply::ImportRead`), and
//! the bridge hands what it read to every page (`stored.refresh()`).

use hwcockpit_config::Config;
use hwcockpit_ipc::methods::{self, Nothing};
use hwcockpit_ipc::{ConfigImported, ConfigResult};
use serde::Deserialize;
use serde_json::Value;

use crate::bridge::{Failure, FailureCode};
use crate::contents::{Contents, contents_of};
use crate::requests::{Answer, Errand, Reply, Requests};
use crate::shell::toasts::{Does, ToastAction, ToastKind, Toasts};
use crate::words::Words;

/// How often an import is sent when somebody saves in between
/// (`ATTEMPTS`): an import replaces everything whatever it replaces, so a
/// save that got there first is read again and replaced - a few times, not
/// for ever.
const ATTEMPTS: u32 = 3;

/// A file picked for importing, as the open dialog hands it over (`Opened`): its
/// name, the document as it was read - which is what is sent - and the
/// configuration it reads as after migration and checks - which is what the
/// summary is built from.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub(crate) struct Opened {
    pub(crate) file: String,
    pub(crate) document: Value,
    pub(crate) config: Config,
}

/// The window's one transfer (`Transfer`).
#[derive(Debug, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is one step of an export or an import, kept apart as the store keeps them"
)]
pub(crate) struct Transfer {
    /// Whether an export is under way - most of that time, the save dialog.
    pub(crate) exporting: bool,
    /// Whether the open dialog is up, waiting for a file to be picked.
    pub(crate) picking: bool,
    /// The file picked for importing, while its summary is shown.
    pub(crate) opened: Option<Opened>,
    /// Why the file picked cannot be imported, while that is shown.
    pub(crate) unreadable: Option<Failure>,
    /// Why the service did not take the file, shown under its summary.
    pub(crate) refusal: Option<Failure>,
    /// Whether the file is on its way to the service.
    pub(crate) storing: bool,
    /// Whether the import is in force and waits to be kept or taken back.
    pub(crate) confirming: bool,
    /// What the import brought, while it waits to be kept or taken back: the
    /// summary's own reading of the file, kept past the summary.
    pub(crate) brought: Option<Contents>,
    /// Whether the take-back is on its way.
    pub(crate) reverting: bool,
    /// Which try of the import is out, and what was in force when it was
    /// read.
    attempt: u32,
    current: Option<ConfigResult>,
    /// What the take-back stores, and the revision it quotes.
    undo: Option<(u64, Config)>,
    /// What the service kept rather than took from the file.
    kept: Vec<String>,
}

impl Transfer {
    /// Whether an answer is this store's.
    pub(crate) fn asks(reply: Reply) -> bool {
        matches!(
            reply,
            Reply::Opened
                | Reply::Exported
                | Reply::ImportBase(_)
                | Reply::Imported
                | Reply::ImportReverted
                | Reply::ImportRead
                | Reply::Revealed
        )
    }

    /// Shows an exported file in its folder (`reveal`) - what the export's
    /// receipt offers. The path is the one the export was answered with,
    /// handed back as it came.
    pub(crate) fn reveal(path: &str, requests: &mut Requests) {
        requests.run(Errand::Reveal(path.to_owned()), Reply::Revealed);
    }

    /// Whether the dialog is open: a summary, or why there is none
    /// (`asking`).
    pub(crate) fn asking(&self) -> bool {
        self.opened.is_some() || self.unreadable.is_some()
    }

    /// Whether any of this holds the window - from the first press to the
    /// last receipt (`busy`). Nothing else starts meanwhile, and the palette
    /// stays shut.
    pub(crate) fn busy(&self) -> bool {
        self.exporting
            || self.picking
            || self.asking()
            || self.storing
            || self.confirming
            || self.reverting
    }

    /// Writes the configuration to a file somebody picks. Whether this
    /// session may is the caller's to check.
    pub(crate) fn export(&mut self, requests: &mut Requests) {
        if self.busy() {
            return;
        }
        self.exporting = true;
        requests.run(Errand::ExportConfig, Reply::Exported);
    }

    /// Asks for a file to import, and shows what it holds - or why it
    /// cannot be imported. Stores nothing; not over another
    /// dialog (`covered`), and not twice.
    pub(crate) fn import(&mut self, covered: bool, requests: &mut Requests) {
        if self.busy() || covered {
            return;
        }
        self.picking = true;
        requests.run(Errand::OpenConfig, Reply::Opened);
    }

    /// Closes the dialog without importing, or once it has said why not
    /// (`cancel`). Sent is sent: while the file is on its way the answer
    /// decides what comes next, not the Escape key.
    pub(crate) fn cancel(&mut self) {
        if self.storing {
            return;
        }
        self.opened = None;
        self.unreadable = None;
        self.refusal = None;
    }

    /// Sends the file in place of the whole configuration, and only then asks
    /// whether it may stay: what is stored is read first - it is what the
    /// take-back puts back, and its revision is what the import quotes
    /// (`confirm`).
    pub(crate) fn confirm(&mut self, requests: &mut Requests) {
        if self.opened.is_none() || self.storing {
            return;
        }
        self.storing = true;
        self.refusal = None;
        self.attempt = 1;
        requests.ask::<methods::ConfigGet>(&Nothing {}, Reply::ImportBase(1));
    }

    /// The import stays: says so, and what the service kept (`keep`).
    pub(crate) fn keep(&mut self, toasts: &mut Toasts, now: f64, words: &dyn Words) {
        if !self.confirming {
            return;
        }
        self.confirming = false;
        self.undo = None;
        let kept = std::mem::take(&mut self.kept);
        toasts.show(
            if kept.is_empty() {
                ToastKind::Ok
            } else {
                ToastKind::Warn
            },
            words.imported(),
            Some(&words.imported_kept(&kept)),
            now,
        );
    }

    /// Puts back what was stored before the import - the take-back of the
    /// question, by a press or by Escape (`revert`): quoting the revision
    /// the import produced, its warnings accepted (ADR-0147), and only once.
    pub(crate) fn revert(&mut self, requests: &mut Requests) {
        if !self.confirming {
            return;
        }
        let Some((base, config)) = self.undo.take() else {
            return;
        };
        self.confirming = false;
        self.reverting = true;
        requests.ask::<methods::ConfigPutStored>(
            &hwcockpit_ipc::ConfigPut {
                base_revision: base,
                config,
                accept_warnings: true,
            },
            Reply::ImportReverted,
        );
    }

    /// Takes an answer of an errand or of the service.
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
            Reply::Exported => {
                self.exporting = false;
                match answer {
                    // A dialog closed without a choice is a change of mind, and
                    // says nothing. The receipt offers the folder, and stays
                    // until it is closed because it offers something.
                    Ok(Value::String(path)) => {
                        toasts.offer(
                            ToastKind::Ok,
                            words.exported(),
                            Some(&words.exported_to(path)),
                            Some(ToastAction::new(
                                words.export_reveal(),
                                Does::Reveal(path.clone()),
                            )),
                            now,
                        );
                    }
                    Ok(_) => {}
                    Err(failure) => {
                        toasts.show(
                            ToastKind::Crit,
                            words.not_exported(),
                            Some(&words.export_problem(&failure.code.to_string())),
                            now,
                        );
                    }
                }
            }
            // Nothing is said when it worked - the folder opening is the
            // answer -, and a failure is a receipt of its own, because the
            // one that offered this was closed by the press.
            Reply::Revealed => {
                if let Err(failure) = answer {
                    toasts.show(
                        ToastKind::Crit,
                        words.not_revealed(),
                        Some(&words.reveal_problem(&failure.code.to_string())),
                        now,
                    );
                }
            }
            Reply::Opened => {
                self.picking = false;
                match answer {
                    Ok(Value::Null) => {}
                    Ok(value) => match serde_json::from_value::<Opened>(value.clone()) {
                        Ok(opened) => {
                            self.refusal = None;
                            self.opened = Some(opened);
                        }
                        Err(error) => {
                            self.unreadable =
                                Some(Failure::logged(FailureCode::ProtocolError, &error));
                        }
                    },
                    Err(failure) => self.unreadable = Some(failure.clone()),
                }
            }
            Reply::ImportBase(attempt) => self.base_read(attempt, answer, requests),
            Reply::Imported => self.imported(answer, requests),
            Reply::ImportReverted => {
                self.reverting = false;
                match answer {
                    Ok(_) => {
                        toasts.show(
                            ToastKind::Ok,
                            words.import_taken_back(),
                            Some(words.import_taken_back_why()),
                            now,
                        );
                    }
                    Err(failure) => {
                        // What is in force is whatever it is; the window
                        // should show that.
                        requests.ask::<methods::ConfigGet>(&Nothing {}, Reply::ImportRead);
                        toasts.show(
                            ToastKind::Crit,
                            words.import_not_taken_back(),
                            Some(&words.import_revert_problem(&failure.code.to_string())),
                            now,
                        );
                    }
                }
            }
            _ => {}
        }
    }

    /// What is stored, read for a try: the document is sent on top of it.
    fn base_read(&mut self, attempt: u32, answer: &Answer, requests: &mut Requests) {
        if !self.storing || attempt != self.attempt {
            return;
        }
        let Some(opened) = &self.opened else {
            return;
        };
        match answer.clone().and_then(|value| {
            serde_json::from_value::<ConfigResult>(value)
                .map_err(|error| Failure::logged(FailureCode::ProtocolError, &error))
        }) {
            Ok(current) => {
                requests.ask::<methods::ConfigImportFile>(
                    &hwcockpit_ipc::ConfigImport {
                        base_revision: current.revision,
                        config: opened.document.clone(),
                        accept_warnings: false,
                    },
                    Reply::Imported,
                );
                self.current = Some(current);
            }
            Err(failure) => self.failed(failure),
        }
    }

    /// The import stored - the summary goes and the question comes, in one
    /// breath -, or refused: a conflict read and tried again a few times.
    fn imported(&mut self, answer: &Answer, requests: &mut Requests) {
        if !self.storing {
            return;
        }
        match answer.clone().and_then(|value| {
            serde_json::from_value::<ConfigImported>(value)
                .map_err(|error| Failure::logged(FailureCode::ProtocolError, &error))
        }) {
            Ok(imported) => {
                let Some(current) = self.current.take() else {
                    return;
                };
                self.undo = Some((imported.revision, current.config));
                self.kept = imported.kept;
                self.brought = self
                    .opened
                    .take()
                    .map(|opened| contents_of(&opened.config, None));
                self.storing = false;
                self.confirming = true;
            }
            Err(failure) if failure.code == FailureCode::Conflict && self.attempt < ATTEMPTS => {
                self.attempt += 1;
                requests.ask::<methods::ConfigGet>(&Nothing {}, Reply::ImportBase(self.attempt));
            }
            Err(failure) => {
                // Nobody knows whether it arrived. If it did, what the
                // window shows should be what is in force - reading it costs
                // nothing.
                if failure.code == FailureCode::Timeout {
                    requests.ask::<methods::ConfigGet>(&Nothing {}, Reply::ImportRead);
                }
                self.failed(failure);
            }
        }
    }

    /// Why the service did not take the file, said under its summary; the
    /// summary stays, the file still there to be looked at.
    fn failed(&mut self, failure: Failure) {
        self.storing = false;
        self.current = None;
        self.refusal = Some(failure);
    }

    /// The summary of a file, as a picture shows it.
    #[cfg(test)]
    #[cfg(feature = "mock")]
    pub(crate) fn pictured(opened: Opened, refusal: Option<Failure>) -> Self {
        Self {
            opened: Some(opened),
            refusal,
            ..Self::default()
        }
    }

    /// The question after an import, as a picture shows it.
    #[cfg(test)]
    #[cfg(feature = "mock")]
    pub(crate) fn pictured_kept(brought: Contents) -> Self {
        Self {
            confirming: true,
            brought: Some(brought),
            ..Self::default()
        }
    }
}

#[cfg(test)]
mod tests {
    //! as far as the store goes; what the dialog says is in
    //! `dialogs/import.rs`.

    use serde_json::json;

    use super::*;
    use crate::contents::tests::{a_config, a_profile};
    use crate::words::Speech;

    /// What is stored before the import, and what the take-back puts back.
    fn before() -> Config {
        a_config(json!({ "revision": 4 }))
    }

    /// The file somebody picked, as the open dialog hands it over.
    fn a_file() -> Value {
        let config = a_config(json!({ "profiles": [a_profile("p1", json!({}), "Leise")] }));
        json!({ "file": "hwcockpit.json", "document": config, "config": config })
    }

    struct World {
        transfer: Transfer,
        requests: Requests,
        toasts: Toasts,
        speech: Speech,
        /// Every method and errand asked, in turn.
        asked: Vec<(String, Value)>,
    }

    impl World {
        fn new() -> Self {
            Self {
                transfer: Transfer::default(),
                requests: Requests::default(),
                toasts: Toasts::default(),
                speech: Speech::default(),
                asked: Vec::new(),
            }
        }

        fn answer(&mut self, reply: Reply, answer: &Answer) {
            self.transfer.answered(
                reply,
                answer,
                &mut self.requests,
                &mut self.toasts,
                1.0,
                &*self.speech,
            );
        }

        /// Answers what was asked, in turn, as `answers` says by method or
        /// errand, until nothing more is asked.
        fn serve(&mut self, answers: &mut dyn FnMut(&str, &Value) -> Answer) {
            loop {
                let errands = self.requests.take_errands();
                let taken = self.requests.take();
                if errands.is_empty() && taken.is_empty() {
                    return;
                }
                for (errand, reply) in errands {
                    let name = match errand {
                        Errand::OpenConfig => "config_open",
                        Errand::ExportConfig => "config_export",
                        _ => "other",
                    };
                    self.asked.push((name.to_owned(), Value::Null));
                    let answer = answers(name, &Value::Null);
                    self.answer(reply, &answer);
                }
                for request in taken {
                    self.asked
                        .push((request.method.to_owned(), request.params.clone()));
                    let answer = answers(request.method, &request.params);
                    self.answer(request.reply, &answer);
                }
            }
        }

        fn times(&self, name: &str) -> usize {
            self.asked.iter().filter(|(asked, _)| asked == name).count()
        }

        fn last(&self, name: &str) -> Option<&Value> {
            self.asked
                .iter()
                .rev()
                .find(|(asked, _)| asked == name)
                .map(|(_, params)| params)
        }

        fn last_toast(&self) -> Option<(ToastKind, String, Option<String>)> {
            self.toasts
                .receipts()
                .chain(self.toasts.failures())
                .last()
                .map(|toast| (toast.kind, toast.title.clone(), toast.hint.clone()))
        }

        /// The dialog, with a file in it.
        fn picked(&mut self) {
            self.transfer.import(false, &mut self.requests);
            self.serve(&mut |name, _| match name {
                "config_open" => Ok(a_file()),
                other => panic!("not asked for: {other}"),
            });
        }
    }

    /// The service's answers by default.
    #[expect(
        clippy::unnecessary_wraps,
        reason = "an answer in the shape the service's answers have"
    )]
    fn service(name: &str, _: &Value) -> Answer {
        match name {
            "config.get" => Ok(json!({ "revision": 4, "config": before() })),
            "config.import" => Ok(json!({ "revision": 5 })),
            "config.put" => Ok(json!({ "revision": 6 })),
            other => panic!("not asked for: {other}"),
        }
    }

    #[test]
    fn picking_a_file_shows_what_it_holds_and_stores_nothing() {
        let mut world = World::new();
        world.picked();
        assert_eq!(
            world
                .transfer
                .opened
                .as_ref()
                .map(|opened| opened.file.as_str()),
            Some("hwcockpit.json")
        );
        assert_eq!(world.times("config.import"), 0);
    }

    #[test]
    fn a_dialog_closed_without_a_choice_says_nothing() {
        let mut world = World::new();
        world.transfer.import(false, &mut world.requests);
        world.serve(&mut |_, _| Ok(Value::Null));
        assert!(world.transfer.opened.is_none());
        assert!(world.transfer.unreadable.is_none());
        assert!(!world.transfer.busy());
    }

    #[test]
    fn it_says_why_a_file_cannot_be_imported_at_all() {
        let mut world = World::new();
        world.transfer.import(false, &mut world.requests);
        world.serve(&mut |_, _| Err(Failure::of(FailureCode::UnsupportedVersion)));
        assert_eq!(
            world
                .transfer
                .unreadable
                .as_ref()
                .map(|failure| failure.code),
            Some(FailureCode::UnsupportedVersion)
        );
        assert!(world.transfer.opened.is_none());
        assert!(world.transfer.asking());
    }

    /// Not over the setup, a calibration watched or another dialog, and
    /// not twice.
    #[test]
    fn it_does_not_open_over_another_dialog_nor_twice() {
        let mut world = World::new();
        world.transfer.import(true, &mut world.requests);
        assert_eq!(world.requests.take_errands(), Vec::new());
        world.picked();
        world.transfer.import(false, &mut world.requests);
        assert_eq!(world.requests.take_errands(), Vec::new());
    }

    #[test]
    fn storing_reads_what_is_in_force_first_because_that_is_what_it_puts_back() {
        let mut world = World::new();
        world.picked();
        world.transfer.confirm(&mut world.requests);
        world.serve(&mut service);
        assert_eq!(
            world
                .last("config.import")
                .map(|sent| &sent["base_revision"]),
            Some(&json!(4))
        );
        // The summary goes and the confirmation comes, in one breath.
        assert!(world.transfer.opened.is_none());
        assert!(world.transfer.confirming);
        // What the file brought, kept for the question after it.
        let brought = world.transfer.brought.clone().expect("what came in");
        assert_eq!(brought.profiles, ["Leise"]);
        assert_eq!(brought.curves, 0);
    }

    /// The file is what is being imported; what the summary was built from
    /// is the same document migrated and checked.
    #[test]
    fn it_sends_the_document_as_it_was_read_not_the_checked_one() {
        let mut world = World::new();
        let document = json!({ "schema_version": 1, "something": "as it stood in the file" });
        world.transfer.import(false, &mut world.requests);
        let mut file = a_file();
        file["document"] = document.clone();
        world.serve(&mut |_, _| Ok(file.clone()));
        world.transfer.confirm(&mut world.requests);
        world.serve(&mut service);
        assert_eq!(
            world.last("config.import").map(|sent| &sent["config"]),
            Some(&document)
        );
    }

    #[test]
    fn it_reads_and_replaces_again_when_somebody_stored_in_between() {
        let mut world = World::new();
        world.picked();
        world.transfer.confirm(&mut world.requests);
        let mut tries = 0;
        world.serve(&mut |name, params| {
            if name == "config.import" {
                tries += 1;
                if tries < 3 {
                    return Err(Failure {
                        code: FailureCode::Conflict,
                        data: Some(json!({ "current_revision": 4 + tries })),
                    });
                }
                return Ok(json!({ "revision": 9 }));
            }
            service(name, params)
        });
        assert_eq!(tries, 3);
        assert!(world.transfer.confirming);
        // Three reads for the three tries, each quoting what it just read;
        // the read after the store is the bridge's.
        assert_eq!(world.times("config.get"), 3);
    }

    #[test]
    fn it_gives_up_after_a_few_tries_because_somebody_is_busy_with_the_same_thing() {
        let mut world = World::new();
        world.picked();
        world.transfer.confirm(&mut world.requests);
        world.serve(&mut |name, params| {
            if name == "config.import" {
                return Err(Failure::of(FailureCode::Conflict));
            }
            service(name, params)
        });
        assert_eq!(world.times("config.import"), 3);
        assert_eq!(
            world.transfer.refusal.as_ref().map(|failure| failure.code),
            Some(FailureCode::Conflict)
        );
        assert!(!world.transfer.confirming);
    }

    #[test]
    fn it_says_why_the_service_would_not_take_the_file_and_the_summary_stays() {
        let mut world = World::new();
        world.picked();
        world.transfer.confirm(&mut world.requests);
        world.serve(&mut |name, params| {
            if name == "config.import" {
                return Err(Failure::of(FailureCode::ValidationFailed));
            }
            service(name, params)
        });
        assert_eq!(
            world.transfer.refusal.as_ref().map(|failure| failure.code),
            Some(FailureCode::ValidationFailed)
        );
        assert!(world.transfer.opened.is_some());
    }

    /// "reads what is in force when nobody can say whether it arrived".
    #[test]
    fn it_reads_what_is_in_force_when_nobody_can_say_whether_it_arrived() {
        let mut world = World::new();
        world.picked();
        world.transfer.confirm(&mut world.requests);
        world.serve(&mut |name, params| {
            if name == "config.import" {
                return Err(Failure::of(FailureCode::Timeout));
            }
            service(name, params)
        });
        // Once before the import, as always, and once after it.
        assert_eq!(world.times("config.get"), 2);
        assert_eq!(
            world.asked.last().map(|(name, _)| name.as_str()),
            Some("config.get")
        );
        assert_eq!(
            world.transfer.refusal.as_ref().map(|failure| failure.code),
            Some(FailureCode::Timeout)
        );
        // A refusal says what became of it: nothing is read again.
        let mut world = World::new();
        world.picked();
        world.transfer.confirm(&mut world.requests);
        world.serve(&mut |name, params| {
            if name == "config.import" {
                return Err(Failure::of(FailureCode::ValidationFailed));
            }
            service(name, params)
        });
        assert_eq!(world.times("config.get"), 1);
    }

    #[test]
    fn it_cannot_be_taken_back_by_the_escape_key_once_it_has_been_sent() {
        let mut world = World::new();
        world.picked();
        world.transfer.confirm(&mut world.requests);
        // Sent is sent: the answer decides what comes next.
        world.transfer.cancel();
        assert!(world.transfer.storing);
        world.serve(&mut service);
        assert!(world.transfer.confirming);
    }

    #[test]
    fn keeping_it_says_so_and_lets_the_take_back_go() {
        let mut world = World::new();
        world.picked();
        world.transfer.confirm(&mut world.requests);
        world.serve(&mut service);
        let speech = world.speech;
        world.transfer.keep(&mut world.toasts, 2.0, &*speech);
        assert!(!world.transfer.confirming);
        let (kind, title, _) = world.last_toast().expect("a receipt");
        assert_eq!(kind, ToastKind::Ok);
        assert_eq!(title, speech.imported());
        world.transfer.revert(&mut world.requests);
        assert!(!world.requests.any());
    }

    /// C1: a session without "Verwalten" does not get to change the level
    /// of the log by importing a file.
    #[test]
    fn it_warns_when_the_service_kept_something_rather_than_taking_it() {
        let mut world = World::new();
        world.picked();
        world.transfer.confirm(&mut world.requests);
        world.serve(&mut |name, params| {
            if name == "config.import" {
                return Ok(json!({ "revision": 5, "kept": ["general.log_level"] }));
            }
            service(name, params)
        });
        let speech = world.speech;
        world.transfer.keep(&mut world.toasts, 2.0, &*speech);
        let (kind, _, hint) = world.last_toast().expect("a receipt");
        assert_eq!(kind, ToastKind::Warn);
        assert!(hint.expect("a hint").contains("die Protokollstufe"));
    }

    #[test]
    fn taking_it_back_puts_back_exactly_what_was_in_force_quoting_the_import() {
        let mut world = World::new();
        world.picked();
        world.transfer.confirm(&mut world.requests);
        world.serve(&mut service);
        world.transfer.revert(&mut world.requests);
        world.serve(&mut service);
        let sent = world.last("config.put").expect("a store");
        assert_eq!(sent["base_revision"], 5);
        assert_eq!(
            sent["config"],
            serde_json::to_value(before()).expect("a document")
        );
        // ADR-0147: what it puts back stood a moment ago, warnings and all.
        assert_eq!(sent["accept_warnings"], true);
        let (kind, title, _) = world.last_toast().expect("a receipt");
        assert_eq!(kind, ToastKind::Ok);
        assert_eq!(title, world.speech.import_taken_back());
        // Once: the copy was let go before it was sent.
        world.transfer.revert(&mut world.requests);
        assert!(!world.requests.any());
    }

    #[test]
    fn a_take_back_somebody_stored_over_puts_nothing_back_and_says_so() {
        let mut world = World::new();
        world.picked();
        world.transfer.confirm(&mut world.requests);
        world.serve(&mut service);
        world.transfer.revert(&mut world.requests);
        world.serve(&mut |name, params| {
            if name == "config.put" {
                return Err(Failure::of(FailureCode::Conflict));
            }
            service(name, params)
        });
        assert_eq!(world.times("config.put"), 1);
        let (kind, title, _) = world.last_toast().expect("a failure");
        assert_eq!(kind, ToastKind::Crit);
        assert_eq!(title, world.speech.import_not_taken_back());
        // What is in force is whatever it is: read, for the window to show.
        assert_eq!(
            world.asked.last().map(|(name, _)| name.as_str()),
            Some("config.get")
        );
    }

    #[test]
    fn the_export_says_where_the_file_went_nothing_when_closed_and_why_not() {
        let mut world = World::new();
        world.transfer.export(&mut world.requests);
        assert!(world.transfer.busy());
        world.serve(&mut |_, _| Ok(json!(r"C:\Users\somebody\hwcockpit.json")));
        let (kind, title, hint) = world.last_toast().expect("a receipt");
        assert_eq!(kind, ToastKind::Ok);
        assert_eq!(title, world.speech.exported());
        assert_eq!(
            hint.as_deref(),
            Some(r"Gespeichert unter C:\Users\somebody\hwcockpit.json")
        );
        assert!(!world.transfer.busy());

        let mut closed = World::new();
        closed.transfer.export(&mut closed.requests);
        closed.serve(&mut |_, _| Ok(Value::Null));
        assert_eq!(closed.last_toast(), None);

        let mut refused = World::new();
        refused.transfer.export(&mut refused.requests);
        refused.serve(&mut |_, _| Err(Failure::of(FailureCode::Unauthorized)));
        let (kind, title, _) = refused.last_toast().expect("a failure");
        assert_eq!(kind, ToastKind::Crit);
        assert_eq!(title, refused.speech.not_exported());
    }

    /// The folder of an export.
    #[test]
    fn the_export_s_receipt_offers_its_folder_and_stays() {
        const PATH: &str = r"C:\Users\somebody\Documents\hwcockpit.json";
        let mut world = World::new();
        world.transfer.export(&mut world.requests);
        world.serve(&mut |_, _| Ok(json!(PATH)));
        let receipt = world.toasts.receipts().next().expect("a receipt").clone();
        let action = receipt.action.clone().expect("the folder offered");
        assert_eq!(action.label, world.speech.export_reveal());
        assert_eq!(action.does, Does::Reveal(PATH.to_owned()));
        // The path used to be gone after four seconds; and nothing was opened
        // by exporting alone.
        assert_eq!(world.toasts.follow(60.0), None);
        assert_eq!(world.toasts.receipts().count(), 1);
        assert_eq!(world.requests.take_errands(), []);

        // Pressed: the receipt closed first, then the folder asked for at
        // exactly the path the export answered with; a folder that opened says
        // nothing more.
        assert_eq!(world.toasts.act(receipt.id), Some(action.does));
        Transfer::reveal(PATH, &mut world.requests);
        assert_eq!(
            world.requests.take_errands(),
            [(Errand::Reveal(PATH.to_owned()), Reply::Revealed)]
        );
        world.transfer.answered(
            Reply::Revealed,
            &Ok(Value::Null),
            &mut world.requests,
            &mut world.toasts,
            1.0,
            &*world.speech,
        );
        assert_eq!(world.last_toast(), None);

        // A folder that did not open, or a file this window did not export, is
        // a failure of its own, each with its own sentence.
        for code in [FailureCode::RevealFailed, FailureCode::NotExported] {
            world.transfer.answered(
                Reply::Revealed,
                &Err(Failure::of(code)),
                &mut world.requests,
                &mut world.toasts,
                1.0,
                &*world.speech,
            );
            let (kind, title, hint) = world.last_toast().expect("a failure");
            assert_eq!(kind, ToastKind::Crit);
            assert_eq!(title, world.speech.not_revealed());
            assert_eq!(
                hint.as_deref(),
                Some(world.speech.reveal_problem(&code.to_string()).as_str())
            );
        }
        assert_ne!(
            world.speech.reveal_problem("not_exported"),
            world.speech.reveal_problem("reveal_failed")
        );
    }

    /// "opens each export's own folder where two receipts stand": each
    /// receipt offers the path its own export was answered with.
    #[test]
    fn each_receipt_opens_its_own_export_s_folder() {
        const FIRST: &str = r"C:\Users\somebody\Documents\hwcockpit.json";
        const SECOND: &str = r"D:\Sicherung\zweite.json";
        let mut world = World::new();
        world.transfer.export(&mut world.requests);
        world.serve(&mut |_, _| Ok(json!(FIRST)));
        world.transfer.export(&mut world.requests);
        world.serve(&mut |_, _| Ok(json!(SECOND)));
        let receipts: Vec<u64> = world.toasts.receipts().map(|toast| toast.id).collect();
        assert_eq!(receipts.len(), 2);
        assert_eq!(
            world.toasts.act(receipts[0]),
            Some(Does::Reveal(FIRST.to_owned()))
        );
        assert_eq!(
            world.toasts.act(receipts[1]),
            Some(Does::Reveal(SECOND.to_owned()))
        );
    }
}
