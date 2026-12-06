// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The configuration over the pipe: reading it, changing it, putting a saved
//! copy back.
//!
//! Every path that writes `config.json` from a document goes through
//! [`store`], whoever asked: a client with `config.put`, an import, a
//! `config.reload` (ADR-0008, ADR-0023, ADR-0062). A restored backup does not:
//! `restored` hands the saved copy to `Writable::restore`, which sets the
//! current file aside first (ADR-0069), and computes and logs the copy's
//! warnings itself. Cut out of `ipc.rs` by ADR-0070.

use hwcockpit_ipc::error_code as code;
use hwcockpit_ipc::{
    BackupInfo, BackupList, BackupRestored, ConfigCheck, ConfigImport, ConfigImported, ConfigPut,
    ConfigResult, ConfigStored, ConfigVerdict, Id, Response, RestoreBackup, Right, RpcError,
};
use serde_json::{Value, json};
use std::sync::{Condvar, Mutex, PoisonError};
use tracing::{error, info, warn};

use crate::settings::{Loaded, PutError, Settings, StoreError};

use crate::ipc::rights::{guarded, permitted, shows_account, unauthorized};
use crate::ipc::{Call, Params, Service, Session, answered, to_value};

/// Answers the methods that read, check or replace the configuration.
pub(in crate::ipc) fn configuration(
    service: &Service,
    session: &mut Session,
    request: &Call<'_>,
    id: Option<Id>,
) -> Response {
    // A whole configuration read from the request and checked is the most
    // work a request can ask for, and `config.validate` asks it of any
    // reader. So no more than `CHECKS_AT_ONCE` of them run at once over every
    // connection together, and the rest wait their turn.
    let _turn = matches!(
        request.method.as_str(),
        "config.validate" | "config.import" | "config.put"
    )
    .then(|| CHECKS.enter());
    match request.method.as_str() {
        "config.get" => guarded(session, Right::Read, id, || {
            held(&service.settings, session, service.facts.places.board())
        }),
        "config.validate" => permitted(session, Right::Read, id, |id| {
            checked(service, request.params, id)
        }),
        // The right checked here rather than through `permitted`: storing
        // tells the session the revision it now knows.
        "config.import" | "config.put" if !session.may(Right::Operate) => {
            unauthorized(id, Right::Operate)
        }
        "config.import" => imported(service, session, request.params, id),
        "config.put" => stored(service, session, request.params, id),
        "config.reload" | "config.restore_backup" if !session.may(Right::Manage) => {
            unauthorized(id, Right::Manage)
        }
        "config.reload" => reloaded(service, session, id),
        // Reading, but behind the same right as restoring one: the list says
        // what afternoons this machine still has, and that is not something a
        // reader needs (ADR-0069). `permitted` is the one check; there used to
        // be a second, in an arm of its own above this one.
        "config.backups" => permitted(session, Right::Manage, id, |id| {
            answered(id, to_value(&saved_copies(service)))
        }),
        "config.restore_backup" => restored(service, session, request.params, id),
        _ => Response::failed(
            id,
            RpcError::new(code::METHOD_NOT_FOUND, "method_not_found"),
        ),
    }
}

/// How many requests may read and check a whole configuration at once, over
/// every connection together.
///
/// A reader may ask for the check (`config.validate`), with a document of up
/// to 4 MiB, from eight connections. Two at once keep the window's own checks
/// and saves moving while somebody else asks for more, and leave the other
/// cores to the loop and the samplers. A request over the number waits for a
/// turn rather than being refused: `busy` says that an operation of the
/// client's is running already, which a check is not, and a turn lasts one
/// check.
const CHECKS_AT_ONCE: usize = 2;

/// The turns of [`CHECKS_AT_ONCE`].
static CHECKS: Turns = Turns::new(CHECKS_AT_ONCE);

/// A number of turns, taken and given back by threads: a counting semaphore.
struct Turns {
    taken: Mutex<usize>,
    freed: Condvar,
    most: usize,
}

/// A turn, given back when it is dropped.
struct Turn<'a>(&'a Turns);

impl Turns {
    /// `most` turns, none taken.
    const fn new(most: usize) -> Self {
        Self {
            taken: Mutex::new(0),
            freed: Condvar::new(),
            most,
        }
    }

    /// A turn, once one is free.
    fn enter(&self) -> Turn<'_> {
        let mut taken = self.taken.lock().unwrap_or_else(PoisonError::into_inner);
        while *taken >= self.most.max(1) {
            taken = self
                .freed
                .wait(taken)
                .unwrap_or_else(PoisonError::into_inner);
        }
        *taken += 1;
        Turn(self)
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        let mut taken = self.0.taken.lock().unwrap_or_else(PoisonError::into_inner);
        *taken = taken.saturating_sub(1);
        drop(taken);
        self.0.freed.notify_one();
    }
}

/// Answers `config.get`.
///
/// The revision beside the document as well as inside it: a client sends it
/// back as `base_revision`, and reading it off the envelope keeps that one
/// number in one place.
///
/// For a session without the right to operate, the accounts are left out
/// and the answer says where (ADR-0225): the operators' SIDs, and the
/// account of every program allowed under another account than the
/// session's own. Nothing a reader needs is missing - it can change none
/// of it.
pub(in crate::ipc) fn held(
    settings: &Settings,
    session: &Session,
    board: Option<hwcockpit_config::Board>,
) -> Result<Value, crate::ipc::Unwritable> {
    let mut config = settings.current();
    let mut withheld = Vec::new();
    if !session.may(Right::Operate) {
        // Always, and not only where the list holds something: that nobody
        // is named is something about the machine's accounts as well.
        config.security.operators.clear();
        withheld.push("security.operators".to_owned());
    }
    for (index, client) in config.api_clients.iter_mut().enumerate() {
        if !shows_account(session, &client.account) {
            client.account.clear();
            withheld.push(format!("api_clients[{index}].account"));
        }
    }
    to_value(&ConfigResult {
        revision: config.revision,
        config,
        withheld,
        // For an export, which names the board it was made on (ADR-0228).
        board,
    })
}

/// Answers `config.validate`.
///
/// An answer rather than an error, whatever it finds: asking whether something
/// would be accepted is not itself a failure, and an interface that checks
/// while somebody is typing should not have to read error objects to do it. A
/// document that does not even parse is the exception - that is a question
/// this method cannot answer.
fn checked(service: &Service, params: Params<'_>, id: Option<Id>) -> Response {
    let asked: ConfigCheck = match crate::ipc::params_of(params) {
        Ok(asked) => asked,
        Err(refusal) => return Response::failed(id, refusal),
    };
    // Everything `config.put` would refuse, the machine's part included: a
    // verdict of "fine" followed by a refusal on saving would be no verdict.
    // And everything it would ask about, this machine's limits included
    // (ADR-0109).
    let mut issues = hwcockpit_config::check(&asked.config);
    issues.extend(machine_issues(service, &asked.config));
    issues.extend(hwcockpit_config::check_heat(&asked.config, &heat(service)));
    answered(
        id,
        to_value(&ConfigVerdict {
            ok: issues.is_empty(),
            issues,
        }),
    )
}

/// Answers `config.put`.
///
/// In this order: the right, checked by the caller; then the shape, the
/// right to change what only `manage` may, the contents, the disk, and only
/// then what the loop will run. Every step that fails leaves the
/// configuration in force exactly as it was.
fn stored(
    service: &Service,
    session: &mut Session,
    params: Params<'_>,
    id: Option<Id>,
) -> Response {
    let asked: ConfigPut = match crate::ipc::params_of(params) {
        Ok(asked) => asked,
        Err(refusal) => return Response::failed(id, refusal),
    };
    if !session.may(Right::Manage) {
        let quoted = match quoted(service, asked.base_revision) {
            Ok(quoted) => quoted,
            Err(current) => return conflict(id, current),
        };
        if !changes_only_manage_may(&quoted, &asked.config).is_empty() {
            return unauthorized(id, Right::Manage);
        }
    }
    store(
        service,
        session,
        (asked.base_revision, asked.config),
        (
            Warnings::of_a_change(asked.accept_warnings),
            Writing::Change,
        ),
        id,
        |revision, _account| {
            // The session in the line, said by its span; the account in the
            // audit only (ADR-0203) - this line reaches the log every user
            // may read, at `info`.
            info!(revision, "the configuration was changed");
            to_value(&ConfigStored { revision })
        },
    )
}

/// Answers `config.import` (ADR-0023).
///
/// A document of this or an older version: migrated as the file is when the
/// service starts, checked, and then stored exactly as `config.put` stores -
/// the whole configuration replaced (A1). What only `manage` may change is
/// kept from the configuration in force for a session without that right,
/// and the answer says so (C1): refusing the whole import over the level of
/// the log would make a backup from an elevated session unusable without
/// one.
fn imported(
    service: &Service,
    session: &mut Session,
    params: Params<'_>,
    id: Option<Id>,
) -> Response {
    // The document as a free `Value`: it is migrated from the version it
    // names before it is read as a configuration. Read from the message
    // once, where it used to be read twice - the request whole, and the
    // document copied out of it (decided on 2026-11-14).
    let asked: ConfigImport = match crate::ipc::params_of(params) {
        Ok(asked) => asked,
        Err(refusal) => return Response::failed(id, refusal),
    };
    let (mut config, older_places) = match hwcockpit_config::open_value(asked.config) {
        Ok(opened) => (opened.config, opened.places),
        Err(hwcockpit_config::ConfigError::TooNew { found, supported }) => {
            return too_new(id, found, supported);
        }
        Err(hwcockpit_config::ConfigError::Invalid(issues)) => return refused(id, &issues),
        // Not the shape of a configuration at all. No path to point at -
        // the parser says where, in words.
        Err(hwcockpit_config::ConfigError::Malformed(error)) => {
            let issue = hwcockpit_config::Issue::deny(
                "",
                hwcockpit_config::IssueCode::Malformed,
                error.to_string(),
            );
            return refused(id, &[issue]);
        }
    };

    // A configuration from another machine, before anything of it is stored.
    if !asked.accept_warnings {
        let strangers = from_another_machine(service, &config, older_places.as_ref());
        if !strangers.is_empty() {
            return Response::failed(
                id,
                RpcError::with_data(
                    code::VALIDATION_FAILED,
                    "needs_confirmation",
                    json!({ "issues": strangers }),
                ),
            );
        }
    }

    // What only an elevated session may change is kept from the
    // configuration in force, and the answer says which (ADR-0023).
    let mut kept = Vec::new();
    if !session.may(Right::Manage) {
        let current = match quoted(service, asked.base_revision) {
            Ok(quoted) => quoted,
            Err(current) => return conflict(id, current),
        };
        for field in changes_only_manage_may(&current, &config) {
            field.keep_from(&current, &mut config);
            kept.push(field.name().to_owned());
        }
    }

    store(
        service,
        session,
        (asked.base_revision, config),
        (Warnings::of_a_file(asked.accept_warnings), Writing::Change),
        id,
        |revision, _account| {
            // The session in the line, said by its span; the account in the
            // audit only (ADR-0203).
            info!(
                revision,
                kept = kept.join(", "),
                "the configuration was imported"
            );
            to_value(&ConfigImported { revision, kept })
        },
    )
}

/// Whether an imported configuration was written for different hardware.
///
/// A configuration anchors each device to a short digest of something that
/// does not move, so that `storage/0` keeps meaning the same drive. Carry that
/// file to another machine and every one of those digests is about a device
/// that is not here - so `storage/0` and `gpu/intel/0` in its curves are about
/// devices this machine does not have, and the ones it does have will be given
/// those places for the first time. Nothing would look wrong. Every curve
/// would be on the wrong thing.
///
/// **A device that is merely absent is not that.** Unplug one drive of three
/// and the other two still match, so this says nothing - which is the whole
/// reason the test is "shares nothing" and not "misses one". A class is only
/// reported when the file anchors some, this machine has some, and the two
/// sets do not meet at all.
///
/// A warning and not a refusal, because the honest case exists: somebody who
/// really did replace the only drive in the machine, and means it. It comes
/// back as `needs_confirmation` like any other warning, and `accept_warnings`
/// is the yes. What is **not** offered is the quiet path - handing the new
/// device the old one's place because the numbers line up (ADR-0033;
/// `crate::slots`).
///
/// **Since ADR-0228 the places are no part of a configuration** (A2): an
/// export carries none, and the devices are compared only for a file from
/// before, whose places `hwcockpit_config::open_value` took out and hands in
/// as `older` - against the places this machine keeps in
/// `state\places.json`. What an export carries instead is the board it was
/// made on (C2): where the file names a board and this machine has kept
/// one, both named by their firmware and different, the import asks as well
/// (`foreign_board`) - a curve on header 2 there may be the pump's header
/// here. A board whose firmware names nothing anchors nothing, and the
/// question is left out (`hwcockpit_config::Board::named`).
pub(in crate::ipc) fn from_another_machine(
    service: &Service,
    config: &hwcockpit_config::Config,
    older: Option<&hwcockpit_config::Places>,
) -> Vec<hwcockpit_config::Issue> {
    let mut issues = Vec::new();
    if let (Some(theirs), Some(ours)) = (&config.board, service.facts.places.board())
        && theirs.differs_from(&ours)
    {
        issues.push(
            hwcockpit_config::Issue::warning(
                "board",
                hwcockpit_config::IssueCode::ForeignBoard,
                format!(
                    "this file was exported on another board ({} {}) - its curves may be on \
                     headers wired to something else here",
                    theirs.maker, theirs.product
                ),
            )
            .with("maker", theirs.maker.as_str())
            .with("product", theirs.product.as_str()),
        );
    }
    let Some(older) = older else {
        return issues;
    };
    let current = service.facts.places.places();
    let mut classes = vec![
        ("drives", &older.drives, &current.drives),
        ("networks", &older.networks, &current.networks),
    ];
    // Each graphics class by its own list, in the classes' order (ADR-0178).
    classes.extend(
        crate::graphics::CLASSES
            .iter()
            .map(|class| (class.section(), class.stored(older), class.stored(&current))),
    );

    for (name, theirs, ours) in classes {
        if theirs.is_empty() || ours.is_empty() {
            continue;
        }
        let shared = theirs.iter().any(|anchor| {
            ours.iter()
                .any(|mine| mine.fingerprint == anchor.fingerprint)
        });
        if !shared {
            issues.push(
                hwcockpit_config::Issue::warning(
                    name,
                    hwcockpit_config::IssueCode::ForeignHardware,
                    format!(
                        "this file anchors {} device(s) of this class and none of them is in \
                         this machine - the curves that name them are about other hardware",
                        theirs.len()
                    ),
                )
                .with("count", theirs.len()),
            );
        }
    }
    issues
}

/// Answers `config.reload` (ADR-0027): the service's own file, read again.
///
/// For a file an administrator edited by hand. Read, migrated and checked as
/// on start, then stored exactly as `config.put` stores - so it gets the next
/// revision, the old file a backup, and every window the news. A file that
/// cannot be used is refused the way an import is, and the configuration in
/// force stays.
fn reloaded(service: &Service, session: &mut Session, id: Option<Id>) -> Response {
    let (config, converted) = match service.settings.reread() {
        Ok(Loaded::Stored(config)) => (config, None),
        // A file from before ADR-0193 that somebody put in place: stored
        // converted, like any file read again, and said once it is.
        Ok(Loaded::Converted(config, conversion)) => (config, Some(conversion)),
        // No file. Nothing was edited, and taking the defaults instead would
        // throw every curve away over a file somebody moved.
        Ok(Loaded::Fresh(_)) => {
            return Response::failed(
                id,
                RpcError::with_data(
                    code::NOT_FOUND,
                    "not_found",
                    json!({ "file": "config.json" }),
                ),
            );
        }
        Err(StoreError::Unusable {
            source: hwcockpit_config::ConfigError::TooNew { found, supported },
            ..
        }) => return too_new(id, found, supported),
        Err(StoreError::Unusable {
            source: hwcockpit_config::ConfigError::Invalid(issues),
            ..
        }) => return refused(id, &issues),
        // The file as a whole, not a place in it: not JSON, too large, or
        // not to be trusted. Said in words, with no path to point at.
        Err(
            problem @ (StoreError::Unusable { .. }
            | StoreError::TooLarge { .. }
            | StoreError::Untrusted { .. }),
        ) => {
            // The path stays in the log; the client is told the rest.
            warn!(problem = %problem, "the configuration file was not reloaded");
            let issue = hwcockpit_config::Issue::deny(
                "",
                hwcockpit_config::IssueCode::FileUnusable,
                problem.without_path(),
            );
            return refused(id, &[issue]);
        }
        Err(problem) => {
            error!(problem = %problem, "the configuration file could not be read again");
            return Response::failed(id, RpcError::new(code::INTERNAL_ERROR, "internal_error"));
        }
    };

    // Taken before the file is handed on, and said only once it is in force:
    // a file that is refused carries no warning anybody needs to read about.
    let warned = warnings(service, &config);
    store(
        service,
        session,
        // A file somebody edited by hand and asked the service to read
        // again: there is nobody to ask, and refusing would leave the
        // service on the old configuration with no way forward but the
        // editor (ADR-0039). The warnings go to the log, as at start.
        (service.settings.revision(), config),
        (Warnings::Accepted, Writing::Replace),
        id,
        |revision, _account| {
            info!(revision, "the configuration was read again from its file");
            if let Some(conversion) = &converted {
                crate::settings::say_converted(conversion, revision);
            }
            say_unasked(&warned, Unasked::Reload);
            to_value(&ConfigStored { revision })
        },
    )
}

/// Answers `config.backups`: the saved copies, newest first (ADR-0069).
///
/// A damaged copy is listed with no revision rather than left out. Somebody
/// looking for the afternoon they lost is better served by "this one is
/// unusable" than by a gap they cannot explain. A copy in a folder that is
/// not the service's own, in a run that only reads, is not listed at all:
/// it is not believed, and not read (ADR-0260; `Store::backups`).
pub(in crate::ipc) fn saved_copies(service: &Service) -> BackupList {
    BackupList {
        backups: service
            .settings
            .backups()
            .into_iter()
            .map(|backup| BackupInfo {
                taken: backup.taken,
                revision: backup.revision,
                curves: backup.curves,
                profiles: backup.profiles,
                format: backup.format,
            })
            .collect(),
    }
}

/// Answers `config.restore_backup`: puts a saved copy in place of the file
/// (ADR-0069).
///
/// The way out of the state ADR-0062 leaves a machine in, and the reason it
/// exists is the four steps it replaces: open `%ProgramData%`, which belongs
/// to SYSTEM and the administrators, find a name made of Unix seconds, copy it
/// over `config.json`, reload. The service has those rights already; the
/// person should not need them.
///
/// The order matters. The copy is read and checked **first**, so a damaged one
/// cannot take the place of the file that is there. Then the current file is
/// set aside under a name of its own rather than overwritten: it is the only
/// record of what went wrong, and a way out that destroyed it would trade one
/// loss for another. Only then is the copy written, through
/// [`Settings::replacing`] like `config.reload` - which is also what lets it
/// through the seal.
fn restored(
    service: &Service,
    session: &mut Session,
    params: Params<'_>,
    id: Option<Id>,
) -> Response {
    let asked: RestoreBackup = match crate::ipc::params_of(params) {
        Ok(asked) => asked,
        Err(refusal) => return Response::failed(id, refusal),
    };

    let config = match service.settings.read_backup(asked.taken, asked.format) {
        Ok(config) => config,
        Err(StoreError::Unusable {
            source: hwcockpit_config::ConfigError::TooNew { found, supported },
            ..
        }) => return too_new(id, found, supported),
        Err(StoreError::Unusable {
            source: hwcockpit_config::ConfigError::Invalid(issues),
            ..
        }) => return refused(id, &issues),
        Err(StoreError::File { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
            return Response::failed(
                id,
                RpcError::with_data(
                    code::NOT_FOUND,
                    "not_found",
                    json!({ "backup": asked.taken }),
                ),
            );
        }
        Err(problem) => {
            // The copy itself is damaged, or not believed - a link, or one in
            // a folder that is not the service's own (ADR-0260). Said as a
            // refusal of the copy and not as a fault of the service: the file
            // that is there stays exactly where it is, which is the whole
            // point. The path stays in the log; the client is told the rest.
            warn!(problem = %problem, "a saved copy could not be restored");
            let issue = hwcockpit_config::Issue::deny(
                "",
                hwcockpit_config::IssueCode::FileUnusable,
                problem.without_path(),
            );
            return refused(id, &[issue]);
        }
    };

    // What `config.put` refuses for this machine, refused here too:
    // a copy from before a hardware change may name an input that is not a
    // temperature any more.
    let issues = machine_issues(service, &config);
    if !issues.is_empty() {
        return refused(id, &issues);
    }

    // A copy put back is stored with its warnings accepted: it was stored
    // before, warnings and all, and nobody is asked again (ADR-0039). So it
    // goes as `config.reload` goes - the warnings, with this machine's heat
    // (ADR-0109), taken before the copy is handed on and said only once it
    // is in force. A copy that is refused carries no warning anybody needs
    // to read about.
    let warned = warnings(service, &config);

    let thresholds = (service.settings.current().safety, config.safety.clone());

    // Set aside and written as one step, and undone if the write fails (see
    // `Writable::restore`).
    match service.settings.replacing().restore(config, &session.user) {
        Ok((revision, set_aside)) => {
            service.logging.follow(&service.settings);
            session.known_revision = revision;
            say_thresholds(&thresholds.0, &thresholds.1, session.id);
            info!(
                session = session.id,
                taken = asked.taken,
                revision,
                code = "backup_restored",
                "a saved copy of the configuration was put back"
            );
            say_unasked(&warned, Unasked::Restore);
            answered(
                id,
                to_value(&BackupRestored {
                    revision,
                    set_aside: set_aside.and_then(|path| {
                        path.file_name()
                            .and_then(|name| name.to_str())
                            .map(str::to_owned)
                    }),
                }),
            )
        }
        Err(PutError::Invalid { issues } | PutError::Warned { issues }) => refused(id, &issues),
        Err(problem) => {
            error!(problem = %problem, "the saved copy could not be written");
            Response::failed(id, RpcError::new(code::INTERNAL_ERROR, "internal_error"))
        }
    }
}

/// `unsupported_version`, with what was found and what this build reads.
pub(in crate::ipc) fn too_new(id: Option<Id>, found: u32, supported: u32) -> Response {
    Response::failed(
        id,
        RpcError::with_data(
            code::UNSUPPORTED,
            "unsupported_version",
            json!({ "found": found, "supported": supported }),
        ),
    )
}

/// What this machine refuses in a configuration that the file alone cannot
/// tell: a custom sensor over a sensor it reports as anything but a
/// temperature (ADR-0022).
pub(in crate::ipc) fn machine_issues(
    service: &Service,
    config: &hwcockpit_config::Config,
) -> Vec<hwcockpit_config::Issue> {
    let mut issues =
        hwcockpit_config::check_temperatures(config, |input| service.board.is_temperature(input));
    // The entry of the emergency rule, where somebody set one: held to this
    // processor's limit, which no file knows (ADR-0142). Without a rule there
    // is no limit to hold it to, and nothing that would run with it.
    // The bounds of now: the throttling point may have moved since the
    // service started (ADR-0151).
    if let (Some(given), Some(set)) = (&service.facts.emergency, config.safety.emergency) {
        issues.extend(crate::emergency::entry_issue(&given.now(), &set));
    }
    issues
}

/// What this machine knows about heat that a file does not (ADR-0109): the
/// sensors the emergency rules watch, and the limits its devices report.
///
/// The rules' sensors are the processor's rule's sources and, since
/// ADR-0253, the one temperature each graphics card's and each drive's own
/// rule watches - taken from the graphics as the start found them and the
/// drives as they last said about themselves, through the very function the
/// loop arms the rules with (`watched_by_devices` and `for_devices` in
/// `crate::emergency`), so that a curve is left to a rule exactly where one
/// watches its sensor (decided on 2026-11-21).
///
/// Built when a document is checked rather than kept, because a drive says
/// its warning temperature with its health, and that is read after the start
/// and again every minute (`storage.rs`). A drive that has not said one yet
/// and a machine without an emergency rule leave the check with its fixed
/// values - which is what it does without a machine at all.
///
/// **The drives and the cards whose driver states a limit hand one in.** A
/// card's is the highest temperature before damage its driver states through
/// Windows (ADR-0215; `highest_celsius` of its `GraphicsInfo`), for the
/// one temperature the card is built round - the one Windows' figure is of -
/// and no other: a hot spot runs warmer than the core it is not the limit
/// of. The range NVAPI reports beside a reading is still no limit of the
/// card (ADR-0121; `sensors_of` in `crates/hwcockpitd/src/nvidia.rs`), and
/// the graphics in a processor report none. Where nothing is handed in, a
/// curve on a graphics temperature is held to the fixed value, and its
/// warning says `limit = "assumed"`.
pub(in crate::ipc) fn heat(service: &Service) -> hwcockpit_config::Heat {
    let mut limits = std::collections::BTreeMap::new();
    let temperatures = service.board.temperatures();
    for drive in service.drives.list() {
        let Some(warning) = drive.warning else {
            continue;
        };
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a temperature in degrees, which a drive reports as a 16-bit number"
        )]
        let warning = warning as f32;
        // `storage/0/` and not `storage/0`, or the tenth drive would take the
        // first one's limit as well.
        let own = format!("{}/", drive.prefix);
        for id in temperatures.iter().filter(|id| id.starts_with(&own)) {
            limits.insert(id.clone(), warning);
        }
    }
    for graphics in &service.facts.graphics {
        if let (Some(highest), Some(sensor)) =
            (graphics.highest_celsius, &graphics.sensors.temperature)
        {
            limits.insert(sensor.clone(), highest);
        }
    }
    hwcockpit_config::Heat {
        watched: service
            .facts
            .emergency
            .iter()
            .flat_map(|given| given.rule.sources.iter())
            .map(|source| source.as_str().to_owned())
            .collect(),
        devices: service
            .drives
            .with(|drives| crate::emergency::watched_by_devices(&service.facts.graphics, drives)),
        limits,
        // Where the processor's rule enters by itself as the processor
        // stands now (ADR-0151); a configuration that sets its own entry is
        // asked at that one (`check_heat`, ADR-0253).
        entry: service
            .facts
            .emergency
            .as_ref()
            .map(|given| given.now().rule.enter_celsius),
    }
}

/// The notice for a warning in a configuration put in force without anybody
/// being asked (ADR-0039).
///
/// A notice and not an event (ADR-0063): it carries a code, so that the ring
/// buffer keeps it whatever the log level says and the window's events page
/// can show it (ADR-0057), and no `eventlog` target. Nothing is broken and
/// nothing failed - the curve was confirmed once, or written by hand - so it
/// is not on the list of what an administrator has to know (ADR-0030).
pub(in crate::ipc) const CONFIGURATION_WARNED: &str = "configuration_warned";

/// How a configuration came to be in force without a question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::ipc) enum Unasked {
    /// Read from its file when the service started.
    Start,
    /// Read again from its file on `config.reload` (ADR-0027).
    Reload,
    /// A saved copy put back on `config.restore_backup` (ADR-0069).
    Restore,
}

impl Unasked {
    /// The word on the line, in the field `on`.
    const fn word(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Reload => "reload",
            Self::Restore => "restore",
        }
    }
}

/// What a configuration would be asked about if somebody sent it with
/// `config.put`: the warnings of ADR-0039 and, with what this machine knows
/// about heat, those of ADR-0109.
///
/// Warnings only. A refusal never reaches a configuration in force - the
/// file is refused at reading (`hwcockpit_config::from_json`) or at storing
/// (`Writable::commit`) - so what is left here is what was let through.
pub(in crate::ipc) fn warnings(
    service: &Service,
    config: &hwcockpit_config::Config,
) -> Vec<hwcockpit_config::Issue> {
    let mut issues = hwcockpit_config::check(config);
    issues.extend(hwcockpit_config::check_heat(config, &heat(service)));
    issues.retain(|issue| !issue.denies());
    issues
}

/// Writes each warning to the log, one line each, for a configuration that
/// is in force without anybody having been asked about it.
///
/// ADR-0039, "What follows from B1 and C1 together": loading at start does
/// not reject, and "there the warnings are written to the log and nothing
/// else". `config.reload` is the same case - a file edited by hand, stored
/// with its warnings accepted because nobody is there to answer them - and
/// so is `config.restore_backup`, a copy stored before with its warnings
/// accepted then (ADR-0069). Nothing is refused and nothing stored
/// differently here; the lines are all this does.
///
/// The fields are the finding's own: `issue` its code, `path` where it is,
/// `detail` its English message - last, because it is prose and the window
/// splits the fields on spaces.
pub(in crate::ipc) fn say_unasked(issues: &[hwcockpit_config::Issue], on: Unasked) {
    for issue in issues {
        warn!(
            code = CONFIGURATION_WARNED,
            issue = issue.code.as_deref().unwrap_or_default(),
            path = issue.path.as_str(),
            on = on.word(),
            detail = issue.message.as_str(),
            "the configuration in force carries a warning - it is followed all the same"
        );
    }
}

/// Says what the configuration in force was warned about, once the hardware
/// is known (ADR-0039; ADR-0109).
///
/// Called by the start after the layout is on the board and the drives have
/// said their warning temperatures - before that, [`heat`] would hold every
/// curve to the fixed values and warn about a drive that reports a higher
/// limit of its own. A sealed configuration is
/// the defaults (ADR-0062), which carry no curve and so no warning.
pub(crate) fn say_loaded(service: &Service) {
    say_unasked(
        &warnings(service, &service.settings.current()),
        Unasked::Start,
    );
}

/// The notice for a change to the emergency rule's thresholds (ADR-0142): who,
/// from what, to what.
///
/// A notice with a code and a warning's level: it stands in the file at the
/// shipped level and on the window's event page (ADR-0057), whoever made the
/// change and through which of the ways a configuration is stored - a
/// `config.put`, an import, a file read again, a copy put back.
pub(in crate::ipc) const EMERGENCY_THRESHOLDS_CHANGED: &str = "emergency_thresholds_changed";

/// Says that the emergency rule's thresholds were changed, if they were.
///
/// `from` and `to` are one word each, because the window splits a line's
/// fields on spaces: `auto` where the rule decides by itself, else the entry
/// in degrees, how far below it the exit lies in kelvin, and the hold in
/// seconds, with strokes between.
fn say_thresholds(
    before: &hwcockpit_config::Safety,
    after: &hwcockpit_config::Safety,
    session: u64,
) {
    if before == after {
        return;
    }
    let word = |safety: &hwcockpit_config::Safety| {
        safety.emergency.map_or_else(
            || "auto".to_owned(),
            |set| {
                format!(
                    "{}/{}/{}",
                    set.enter_celsius, set.exit_below_kelvin, set.hold_s
                )
            },
        )
    };
    warn!(
        code = EMERGENCY_THRESHOLDS_CHANGED,
        // The session and not its account: this line reaches the events
        // page of every window (ADR-0203).
        session,
        from = word(before),
        to = word(after),
        "the emergency rule's thresholds were changed"
    );
}

/// `validation_failed`, with the list.
pub(in crate::ipc) fn refused(id: Option<Id>, issues: &[hwcockpit_config::Issue]) -> Response {
    Response::failed(
        id,
        RpcError::with_data(
            code::VALIDATION_FAILED,
            "validation_failed",
            json!({ "issues": issues }),
        ),
    )
}

/// Which of the two writing sides a request uses.
///
/// Not a flag, because the two are not degrees of the same thing. One changes
/// part of the configuration this service is holding; the other puts a whole
/// file in place of the one on disk. While the file cannot be read, what the
/// service is holding is the defaults and not the user's - so the first would
/// write defaults over their file, and only the second can be allowed
/// (ADR-0062).
pub(in crate::ipc) enum Writing {
    /// Changes the configuration in force. Refused while the file is sealed.
    Change,
    /// Replaces the whole file, and thereby ends the seal: `config.reload`.
    Replace,
}

/// What a store asks about of a document's warnings (ADR-0039, ADR-0146).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::ipc) enum Warnings {
    /// Nothing: whoever sent it said they were seen (`accept_warnings`), or
    /// there is nobody to ask - a file read again.
    Accepted,
    /// The ones the document brings - those the configuration in force does
    /// not carry already. A change somebody makes: `config.put`.
    Brought,
    /// Every one the document carries. A file from elsewhere:
    /// `config.import`, where a curve this machine happens to store alike is
    /// no reason to take the file's unasked.
    All,
}

impl Warnings {
    /// For `config.put`, by its `accept_warnings`.
    const fn of_a_change(accepted: bool) -> Self {
        if accepted {
            Self::Accepted
        } else {
            Self::Brought
        }
    }

    /// For `config.import`, by its `accept_warnings`.
    const fn of_a_file(accepted: bool) -> Self {
        if accepted { Self::Accepted } else { Self::All }
    }
}

/// `config_sealed`, with the reason the file could not be read.
///
/// The reason goes to the client because it is the one thing that helps: it
/// says what was wrong at which place in the file. A window can show it
/// beside the way out, and somebody can act on it without going to the log
/// first. It names no path; the log of the start does.
pub(in crate::ipc) fn config_sealed(id: Option<Id>, sealed: &crate::settings::Sealed) -> Response {
    warn!(
        why = sealed.why.as_str(),
        "a change was refused: the configuration file cannot be read"
    );
    Response::failed(
        id,
        RpcError::with_data(
            code::CONFIG_SEALED,
            "config_sealed",
            json!({ "reason": sealed.why, "code": sealed.code() }),
        ),
    )
}

/// Stores a whole configuration for `config.put` and `config.import`.
///
/// The machine's check, then the disk; `answer` is what the client is told
/// once it is stored, and says in the log - with the user - that it was. Every step that fails
/// leaves the configuration in force exactly as it was.
pub(in crate::ipc) fn store(
    service: &Service,
    session: &mut Session,
    (base_revision, config): (u64, hwcockpit_config::Config),
    (warnings, writing): (Warnings, Writing),
    id: Option<Id>,
    answer: impl FnOnce(u64, &str) -> Result<Value, crate::ipc::Unwritable>,
) -> Response {
    let issues = machine_issues(service, &config);
    if !issues.is_empty() {
        return refused(id, &issues);
    }
    // For the line that says who moved the emergency rule's thresholds, if
    // this does (ADR-0142): what was in force, and what is asked for.
    let thresholds = (service.settings.current().safety, config.safety.clone());

    // Asked whoever sent the document: its warnings come back with the
    // others, and one confirmation answers them all (ADR-0109). Which of
    // them are asked about is `warnings` (ADR-0146).
    let heat = heat(service);
    let writable = match writing {
        // The way out of the seal, and the only one: it puts the whole file
        // in place of the one that could not be read (ADR-0062).
        Writing::Replace => service.settings.replacing(),
        Writing::Change => match service.settings.writable() {
            Ok(writable) => writable,
            Err(sealed) => return config_sealed(id, &sealed),
        },
    }
    .knowing(&heat);
    let writable = if warnings == Warnings::All {
        writable.asked_of_the_whole()
    } else {
        writable
    };

    match writable.put(
        base_revision,
        config,
        &session.user,
        warnings == Warnings::Accepted,
    ) {
        Ok(revision) => {
            service.logging.follow(&service.settings);
            // Its own change is not news to this session: it is holding the
            // answer that says so.
            session.known_revision = revision;
            say_thresholds(&thresholds.0, &thresholds.1, session.id);
            answered(id, answer(revision, &session.user))
        }
        Err(PutError::Conflict { current }) => conflict(id, current),
        Err(PutError::Invalid { issues }) => Response::failed(
            id,
            RpcError::with_data(
                code::VALIDATION_FAILED,
                "validation_failed",
                json!({ "issues": issues }),
            ),
        ),
        // Nothing is wrong with the document; something in it wants looking
        // at (ADR-0039). Its own code, so a client can tell "this cannot be
        // stored" from "this can, once it has been read".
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
            // The disk, not the request. Said in the log with the reason, and
            // to the client without it.
            error!(problem = %problem, "the configuration could not be written");
            Response::failed(id, RpcError::new(code::INTERNAL_ERROR, "internal_error"))
        }
    }
}

/// Somebody else changed the configuration first (`ipc.md`, `conflict`).
fn conflict(id: Option<Id>, current: u64) -> Response {
    Response::failed(
        id,
        RpcError::with_data(
            code::CONFLICT,
            "conflict",
            json!({ "current_revision": current }),
        ),
    )
}

/// The configuration a change quotes, which is the one it will replace - or
/// the revision in force, for a `conflict` at once, when that is not the one
/// quoted.
///
/// What only `manage` may change is judged against this. It used to be
/// judged against whatever was in force at the moment of asking, and the
/// revision a change quotes is a number anybody can guess: a session without
/// `manage` quoting the next one passed the check against this one, and if
/// an administrator's change took that next number before the write, the
/// write found its revision matching and put the administrator's setting
/// back. Judged against the configuration the quoted revision names, the
/// check holds for exactly what `put` replaces - `put` stores only if that
/// revision is still the one in force.
fn quoted(service: &Service, base_revision: u64) -> Result<hwcockpit_config::Config, u64> {
    let current = service.settings.current();
    if current.revision == base_revision {
        Ok(current)
    } else {
        Err(current.revision)
    }
}

/// What only an elevated client may change (`security-model.md`, 3.2):
/// the level of the service's log, whether it writes to the Windows
/// application log (ADR-0031), and the emergency rule's thresholds
/// (ADR-0142) - "a caller who may not set a fan's duty must not be able to
/// move the threshold the emergency rule fires at" (`rights.rs`), and one who
/// may set a duty may not either - and who may operate besides the
/// administrators (ADR-0006), which would otherwise let an operator hand
/// the right on. And whether the service reads the board's embedded
/// controller (ADR-0181): it changes what the service does to the hardware,
/// at a risk to the firmware's own exchange with it. And whether it reads the
/// SMU's power table (ADR-0183), which sends the processor's management unit
/// a command with every reading, through a mailbox other processes share.
/// And whether it reads the fans of an ASUS notebook not listed through its
/// firmware (ADR-0185), whose status query nobody has read on that firmware.
///
/// And the three changes that take a floor away from an output (ADR-0225):
/// taking the role "Pumpe" off, saying that no pump hangs on a header
/// (`pump_ruled_out`, ADR-0066), and allowing an output to stand still. They
/// are hardware limits as much as the emergency rule is - with the role gone
/// there is no pump left for the check of the file to hold to its floor -
/// and ADR-0006 put hardware limits behind `manage`. Judged per output; the
/// opposite direction - giving the role, forbidding standing still - raises
/// a floor and stays with `operate` (ADR-0225).
///
/// And lowering that floor itself (ADR-0251): the minimum and the stop
/// threshold of an output that is a pump or may not stand still are what it
/// is held at (`hwcockpit_config::held_floor`), so a change that takes them
/// lower takes `manage` as the three above do; raising them, and a change
/// that leaves the floor where it is, stays with `operate`. Last, so that
/// keeping it on an import judges the outputs as the three before it left
/// them.
pub(in crate::ipc) const ONLY_MANAGE_MAY: [ManageOnly; 11] = [
    ManageOnly::LogLevel,
    ManageOnly::EventLog,
    ManageOnly::Safety,
    ManageOnly::Security,
    ManageOnly::EmbeddedController,
    ManageOnly::SmuTable,
    ManageOnly::AsusFirmwareFans,
    ManageOnly::PumpRole,
    ManageOnly::PumpRuledOut,
    ManageOnly::Standing,
    ManageOnly::Floor,
];

/// One of [`ONLY_MANAGE_MAY`].
///
/// An enum rather than the field's name, so that every question about one -
/// whether a change touches it, how it is kept as it was - is a `match` the
/// compiler holds complete. The import kept these by name with a catch-all
/// that reset `security`: a field added to the list and forgotten there
/// would have been taken from the file, and `security` reset in its place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::ipc) enum ManageOnly {
    /// `general.log_level`.
    LogLevel,
    /// `general.event_log`.
    EventLog,
    /// `safety`.
    Safety,
    /// `security`.
    Security,
    /// `general.embedded_controller`.
    EmbeddedController,
    /// `general.smu_table`.
    SmuTable,
    /// `general.asus_firmware_fans`.
    AsusFirmwareFans,
    /// `controls.*.role`, where it was "pump" and is no longer.
    PumpRole,
    /// `controls.*.pump_ruled_out`, where it is said and was not.
    PumpRuledOut,
    /// `controls.*.zero_rpm_allowed`, where an output may stand still and
    /// could not before (`hwcockpit_config::standing_rank`).
    Standing,
    /// `controls.*.params` - the minimum and the stop threshold - where they
    /// lower the duty a pump or a fan that may not stand still is held at,
    /// and the output is held in both documents (ADR-0251).
    Floor,
}

impl ManageOnly {
    /// The field's path in the document, as the answer names it.
    pub(in crate::ipc) fn name(self) -> &'static str {
        match self {
            Self::LogLevel => "general.log_level",
            Self::EventLog => "general.event_log",
            Self::Safety => "safety",
            Self::Security => "security",
            Self::EmbeddedController => "general.embedded_controller",
            Self::SmuTable => "general.smu_table",
            Self::AsusFirmwareFans => "general.asus_firmware_fans",
            Self::PumpRole => "controls.role",
            Self::PumpRuledOut => "controls.pump_ruled_out",
            Self::Standing => "controls.zero_rpm_allowed",
            Self::Floor => "controls.params",
        }
    }

    /// Whether `asked` sets this field otherwise than `current`.
    fn differs(self, current: &hwcockpit_config::Config, asked: &hwcockpit_config::Config) -> bool {
        let (now, then) = (&current.general, &asked.general);
        match self {
            Self::LogLevel => {
                now.log_level.unwrap_or_default() != then.log_level.unwrap_or_default()
            }
            Self::EventLog => now.event_log != then.event_log,
            Self::Safety => current.safety != asked.safety,
            Self::Security => current.security != asked.security,
            Self::EmbeddedController => now.embedded_controller != then.embedded_controller,
            Self::SmuTable => now.smu_table != then.smu_table,
            Self::AsusFirmwareFans => now.asus_firmware_fans != then.asus_firmware_fans,
            Self::PumpRole | Self::PumpRuledOut | Self::Standing | Self::Floor => {
                !self.lowered(current, asked).is_empty()
            }
        }
    }

    /// The outputs whose entry in `asked` takes away a floor `current`
    /// holds, for the three per-output fields (ADR-0225): the role
    /// "pump" gone, `pump_ruled_out` said, or standing still allowed where it
    /// was not. And for the floor (ADR-0251): an output held in both
    /// documents, held lower in `asked` - one no longer held at all is the
    /// three's to name. Every output either document names; an entry removed
    /// is an entry with nothing in it. Nothing for the other fields.
    fn lowered(
        self,
        current: &hwcockpit_config::Config,
        asked: &hwcockpit_config::Config,
    ) -> Vec<String> {
        let ids: std::collections::BTreeSet<&String> = current
            .controls
            .keys()
            .chain(asked.controls.keys())
            .collect();
        // The judgement itself is the configuration's, which the window
        // reads as well to hand such a change to the command line elevated
        // (`hwcockpit_config::FloorTaken`, ADR-0263).
        let taken = match self {
            Self::PumpRole => hwcockpit_config::FloorTaken::PumpRole,
            Self::PumpRuledOut => hwcockpit_config::FloorTaken::PumpRuledOut,
            Self::Standing => hwcockpit_config::FloorTaken::Standing,
            Self::Floor => hwcockpit_config::FloorTaken::Floor,
            _ => return Vec::new(),
        };
        ids.into_iter()
            .filter(|id| taken.by(current.controls.get(*id), asked.controls.get(*id)))
            .cloned()
            .collect()
    }

    /// Puts this field of `config` back to what `current` holds.
    fn keep_from(self, current: &hwcockpit_config::Config, config: &mut hwcockpit_config::Config) {
        match self {
            Self::LogLevel => config.general.log_level = current.general.log_level,
            Self::EventLog => config.general.event_log = current.general.event_log,
            // The emergency rule's thresholds (ADR-0142): a file from an
            // elevated session, imported without the right, leaves the rule
            // as it runs here.
            Self::Safety => config.safety = current.safety.clone(),
            // Who may operate (ADR-0006): handing the right on is managing.
            Self::Security => config.security = current.security.clone(),
            // Reading the board's embedded controller (ADR-0181): a risk to
            // the firmware's exchange, taken by whoever manages the machine.
            Self::EmbeddedController => {
                config.general.embedded_controller = current.general.embedded_controller;
            }
            // Reading the SMU's power table (ADR-0183): commands into a
            // mailbox other processes share, taken by whoever manages the
            // machine.
            Self::SmuTable => config.general.smu_table = current.general.smu_table,
            // Reading an unlisted notebook's fans through its firmware
            // (ADR-0185): a status query nobody has read on that firmware,
            // asked at the choice of whoever manages the machine.
            Self::AsusFirmwareFans => {
                config.general.asus_firmware_fans = current.general.asus_firmware_fans;
            }
            // The three that take a floor away (ADR-0225):
            // per output, only where the file lowers it - the rest of the
            // output's entry comes from the file like everything else.
            Self::PumpRole => {
                for id in self.lowered(current, config) {
                    config.controls.entry(id).or_default().role =
                        Some(hwcockpit_config::FanRole::Pump);
                }
            }
            Self::PumpRuledOut => {
                for id in self.lowered(current, config) {
                    let was = current.controls.get(&id).and_then(|now| now.pump_ruled_out);
                    let entry = config.controls.entry(id.clone()).or_default();
                    entry.pump_ruled_out = was;
                    // An entry the file brought for nothing but this, about an
                    // output the configuration in force says nothing of, goes
                    // with it rather than staying behind empty.
                    if *entry == hwcockpit_config::ControlConfig::default()
                        && !current.controls.contains_key(&id)
                    {
                        config.controls.remove(&id);
                    }
                }
            }
            Self::Standing => {
                for id in self.lowered(current, config) {
                    let now = current.controls.get(&id);
                    let entry = config.controls.entry(id).or_default();
                    entry.zero_rpm_allowed = now.and_then(|now| now.zero_rpm_allowed);
                    // Still allowed where nothing was decided: the file took
                    // the role "CPU" away, which is what kept it turning
                    // (ADR-0225). The role goes back with it.
                    if hwcockpit_config::standing_rank(Some(&*entry))
                        > hwcockpit_config::standing_rank(now)
                    {
                        entry.role = now.and_then(|now| now.role);
                    }
                }
            }
            // The output's limits as they stand (ADR-0251): the
            // minimum and the stop threshold make the floor, and the start
            // goes back with the stop, so that the check's `stop <= start`
            // holds as it did. Judged after the three above put back what
            // they keep, as the list's order has it.
            Self::Floor => {
                for id in self.lowered(current, config) {
                    let Some(now) = current.controls.get(&id) else {
                        continue;
                    };
                    let entry = config.controls.entry(id).or_default();
                    entry.params.minimum = now.params.minimum;
                    entry.params.start = now.params.start;
                    entry.params.stop = now.params.stop;
                }
            }
        }
    }
}

/// Which of [`ONLY_MANAGE_MAY`] a configuration would change.
///
/// Compared with the configuration the change quotes ([`quoted`]), which is
/// the one it would replace.
pub(in crate::ipc) fn changes_only_manage_may(
    current: &hwcockpit_config::Config,
    asked: &hwcockpit_config::Config,
) -> Vec<ManageOnly> {
    ONLY_MANAGE_MAY
        .into_iter()
        .filter(|field| field.differs(current, asked))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::ipc::tests::{a_backup, only_service, request, service, session};

    use crate::testing::Scratch;

    /// No more checks run at once than there are turns; one more waits until
    /// a turn is given back, and then goes on.
    #[test]
    fn a_check_over_the_turns_waits_until_one_is_given_back() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};

        let turns = Arc::new(Turns::new(2));
        let one = turns.enter();
        let two = turns.enter();
        let entered = Arc::new(AtomicBool::new(false));
        let third = {
            let (turns, entered) = (Arc::clone(&turns), Arc::clone(&entered));
            std::thread::spawn(move || {
                let _turn = turns.enter();
                entered.store(true, Ordering::SeqCst);
            })
        };
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(!entered.load(Ordering::SeqCst), "a third ran beside two");
        drop(one);
        third.join().expect("the third");
        assert!(entered.load(Ordering::SeqCst));
        // Its turn is back too: two can be held again beside the one kept.
        drop(two);
        let (_a, _b) = (turns.enter(), turns.enter());
    }

    /// A flat twenty per cent up to a hundred degrees on `sensor`,
    /// followed by nothing.
    fn timid_on(sensor: &str) -> hwcockpit_config::CurveDef {
        hwcockpit_config::CurveDef::Graph {
            id: "quiet".to_owned(),
            name: "Leise".to_owned(),
            profile: "standard".to_owned(),
            sensor: sensor.to_owned(),
            points: vec![
                hwcockpit_config::Point {
                    celsius: 30.0,
                    percent: 20.0,
                },
                hwcockpit_config::Point {
                    celsius: 100.0,
                    percent: 20.0,
                },
            ],
            hysteresis: hwcockpit_config::Hysteresis::default(),
            output: hwcockpit_config::Output::Percent,
        }
    }

    /// The curve of ADR-0039's context: up to 62 % at 75 °C, then down to
    /// 43 % at 87 °C.
    fn falling_on(sensor: &str) -> hwcockpit_config::CurveDef {
        let point = |celsius: f32, percent: f32| hwcockpit_config::Point { celsius, percent };
        hwcockpit_config::CurveDef::Graph {
            id: "falling".to_owned(),
            name: "Fallend".to_owned(),
            profile: "standard".to_owned(),
            sensor: sensor.to_owned(),
            points: vec![point(30.0, 20.0), point(75.0, 62.0), point(87.0, 43.0)],
            hysteresis: hwcockpit_config::Hysteresis::default(),
            output: hwcockpit_config::Output::Percent,
        }
    }

    /// A configuration with one warning of ADR-0039 and one of ADR-0109: a
    /// falling curve on the sensor the emergency rule watches, a timid one
    /// on a drive.
    fn warned(service: &Service) -> hwcockpit_config::Config {
        let mut config = service.settings.current();
        config.curves.push(falling_on("mock/board/temp/1"));
        config.curves.push(timid_on("storage/0/temp/composite"));
        config
    }

    /// Every field only an elevated session may change is found when
    /// it changes and put back as it was, each by its own arm.
    #[test]
    fn every_field_only_manage_may_change_is_found_and_kept() {
        let mut current = hwcockpit_config::Config::default();
        // A pump, a processor fan nobody allowed to stand, and a header
        // nobody has said anything about (ADR-0225).
        current.controls.insert(
            "p/0".to_owned(),
            hwcockpit_config::ControlConfig {
                role: Some(hwcockpit_config::FanRole::Pump),
                ..hwcockpit_config::ControlConfig::default()
            },
        );
        current.controls.insert(
            "p/1".to_owned(),
            hwcockpit_config::ControlConfig {
                role: Some(hwcockpit_config::FanRole::Cpu),
                ..hwcockpit_config::ControlConfig::default()
            },
        );
        // A second pump, held at its own minimum (ADR-0251).
        let mut held = hwcockpit_config::ControlConfig {
            role: Some(hwcockpit_config::FanRole::Pump),
            ..hwcockpit_config::ControlConfig::default()
        };
        held.params.minimum = 70.0;
        current.controls.insert("p/3".to_owned(), held);
        let mut asked = current.clone();
        asked.general.log_level = Some(hwcockpit_config::LogLevel::Info);
        asked.general.event_log = !current.general.event_log;
        asked.general.embedded_controller = !current.general.embedded_controller;
        asked.general.smu_table = !current.general.smu_table;
        asked.general.asus_firmware_fans = !current.general.asus_firmware_fans;
        asked.security.operators = vec!["S-1-5-32-545".to_owned()];
        asked.controls.remove("p/0");
        asked
            .controls
            .entry("p/2".to_owned())
            .or_default()
            .pump_ruled_out = Some(true);
        // The role "CPU" taken off: undecided is "may" again (A2).
        asked.controls.get_mut("p/1").expect("the entry").role =
            Some(hwcockpit_config::FanRole::Case);
        asked
            .controls
            .get_mut("p/3")
            .expect("the entry")
            .params
            .minimum = 40.0;

        let changed = changes_only_manage_may(&current, &asked);
        let names: Vec<&str> = changed.iter().map(|field| field.name()).collect();
        assert_eq!(
            names,
            [
                "general.log_level",
                "general.event_log",
                "security",
                "general.embedded_controller",
                "general.smu_table",
                "general.asus_firmware_fans",
                "controls.role",
                "controls.pump_ruled_out",
                "controls.zero_rpm_allowed",
                "controls.params",
            ]
        );

        for field in changed {
            field.keep_from(&current, &mut asked);
        }
        assert_eq!(asked, current, "each put back, and nothing else touched");

        let mut all: Vec<&str> = ONLY_MANAGE_MAY.iter().map(|field| field.name()).collect();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), ONLY_MANAGE_MAY.len(), "named once each");
    }

    /// What the service said while `run` ran, from `warn` up.
    ///
    /// Through the ring buffer's own layer, kept at `error`: what comes back
    /// is therefore only what a code kept (ADR-0057) - which is how the
    /// window's events page will find it too.
    fn said(run: impl FnOnce()) -> Vec<hwcockpit_ipc::LogEntry> {
        use tracing_subscriber::Registry;
        use tracing_subscriber::layer::SubscriberExt;

        let buffer = crate::logbuffer::Buffer::default();
        buffer.keep_from(hwcockpit_config::LogLevel::Error);
        tracing::subscriber::with_default(Registry::default().with(buffer.clone()), run);
        buffer.tail(tracing::Level::WARN, 100, true)
    }

    /// The finding codes on the lines, in the order they were said.
    fn issues_in(lines: &[hwcockpit_ipc::LogEntry]) -> Vec<&str> {
        lines
            .iter()
            .filter_map(|line| {
                line.fields
                    .split(' ')
                    .find_map(|field| field.strip_prefix("issue="))
            })
            .collect()
    }

    /// ADR-0039: loading at start does not reject, and the warnings go to
    /// the log - one line each, with the finding's code, path and message,
    /// as a notice the events page can show. Nothing is stored.
    #[test]
    fn the_start_writes_the_warnings_of_the_file_to_the_log_and_nothing_else() {
        let (service, _scratch) = service();
        let config = warned(&service);
        service
            .settings
            .writable()
            .expect("a fresh configuration is writable")
            .amend("test", |held| *held = config)
            .expect("stored, warnings and all");
        let revision = service.settings.revision();

        let lines = said(|| say_loaded(&service));

        assert_eq!(
            issues_in(&lines),
            [
                format!("{:?}", hwcockpit_config::CURVE_FALLS),
                format!("{:?}", hwcockpit_config::CURVE_TOO_LOW_HOT),
            ],
            "{lines:?}"
        );
        for line in &lines {
            assert_eq!(line.level, "warn");
            assert_eq!(line.code.as_deref(), Some(CONFIGURATION_WARNED));
            assert!(line.fields.contains("on=\"start\""), "{line:?}");
            assert!(line.fields.contains("path=\"curves["), "{line:?}");
            assert!(line.fields.contains("detail=\"the curve "), "{line:?}");
        }
        assert_eq!(service.settings.revision(), revision, "nothing was stored");
        assert_eq!(service.settings.current().curves.len(), 2);
    }

    /// The curve on the watched sensor is not held to ADR-0109 at start
    /// either: the start asks the machine, as `config.put` does. And a
    /// configuration without a warning says nothing at all.
    #[test]
    fn the_start_asks_the_machine_about_the_heat() {
        let (service, _scratch) = service();
        let mut config = service.settings.current();
        config.curves.push(timid_on("mock/board/temp/1"));

        assert_eq!(
            warnings(&service, &config),
            [] as [hwcockpit_config::Issue; 0]
        );
        assert_eq!(
            said(|| say_loaded(&only_service())),
            [] as [hwcockpit_ipc::LogEntry; 0]
        );
    }

    /// `config.reload` stores a hand-edited file with its warnings accepted
    /// (ADR-0039), and says them the way the start does.
    #[test]
    fn a_reload_writes_the_warnings_it_accepted_to_the_log() {
        let (service, scratch) = service();
        std::fs::write(
            scratch.path().join("config.json"),
            hwcockpit_config::to_json(&warned(&service)).expect("a document"),
        )
        .expect("the file");
        let mut manager = session(vec![Right::Read, Right::Operate, Right::Manage]);

        let mut answer = None;
        let lines = said(|| {
            answer = Some(
                crate::ipc::dispatch(&service, &mut manager, &request("config.reload", json!({})))
                    .0,
            );
        });

        let answer = answer.expect("an answer");
        assert!(
            answer.error.is_none(),
            "stored without a question: {answer:?}"
        );
        assert_eq!(service.settings.revision(), 1);
        assert_eq!(issues_in(&lines).len(), 2, "{lines:?}");
        assert!(
            lines
                .iter()
                .all(|line| line.fields.contains("on=\"reload\"")),
            "{lines:?}"
        );
    }

    /// Puts `config` into the store's backup folder as the copy taken at
    /// `taken`, as a save would.
    fn a_copy_of(scratch: &Scratch, taken: u64, config: &hwcockpit_config::Config) {
        let folder = scratch.path().join("backups");
        std::fs::create_dir_all(&folder).expect("the backup folder");
        std::fs::write(
            folder.join(format!("config-{taken}.json")),
            hwcockpit_config::to_json(config).expect("a document"),
        )
        .expect("a backup");
    }

    /// Restores the copy taken at `taken`, and returns the answer and what
    /// the service said meanwhile.
    fn restoring(service: &Service, taken: u64) -> (Response, Vec<hwcockpit_ipc::LogEntry>) {
        let mut manager = session(vec![Right::Read, Right::Operate, Right::Manage]);
        let mut answer = None;
        let lines = said(|| {
            answer = Some(
                crate::ipc::dispatch(
                    service,
                    &mut manager,
                    &request("config.restore_backup", json!({ "taken": taken })),
                )
                .0,
            );
        });
        (answer.expect("an answer"), lines)
    }

    /// `config.restore_backup` puts a copy back with its warnings accepted
    /// (ADR-0039, ADR-0069), and says them the way the start and a reload
    /// do - judged with this machine's heat (ADR-0109), and only once the
    /// copy is in force.
    #[test]
    fn a_restored_copy_writes_the_warnings_it_accepted_to_the_log() {
        let (service, scratch) = service();
        a_copy_of(&scratch, 1_700_000_200, &warned(&service));

        let (answer, lines) = restoring(&service, 1_700_000_200);

        assert!(
            answer.error.is_none(),
            "put back without a question: {answer:?}"
        );
        assert_eq!(service.settings.revision(), 1);
        assert_eq!(service.settings.current().curves.len(), 2);
        assert_eq!(
            issues_in(&lines),
            [
                format!("{:?}", hwcockpit_config::CURVE_FALLS),
                format!("{:?}", hwcockpit_config::CURVE_TOO_LOW_HOT),
            ],
            "{lines:?}"
        );
        for line in &lines {
            assert_eq!(line.level, "warn");
            assert_eq!(line.code.as_deref(), Some(CONFIGURATION_WARNED));
            assert!(line.fields.contains("on=\"restore\""), "{line:?}");
            assert!(line.fields.contains("path=\"curves["), "{line:?}");
        }
    }

    /// A copy this machine refuses is not put back, and its warnings are
    /// not said: what is in force did not change, so there is nothing in
    /// force to warn about.
    #[test]
    fn a_refused_copy_says_no_warning() {
        let (service, scratch) = service();
        let mut config = warned(&service);
        config
            .sensors
            .custom
            .push(hwcockpit_config::CustomSensor::TimeAverage {
                id: "custom/fan-avg".to_owned(),
                name: "Lüfter gemittelt".to_owned(),
                sensor: "mock/board/fan/1".to_owned(),
                window_s: 10.0,
            });
        a_copy_of(&scratch, 1_700_000_200, &config);

        let (answer, lines) = restoring(&service, 1_700_000_200);

        assert_eq!(
            answer.error.map(|error| error.code),
            Some(code::VALIDATION_FAILED)
        );
        assert_eq!(service.settings.revision(), 0, "nothing was put back");
        assert!(issues_in(&lines).is_empty(), "{lines:?}");
    }

    /// A curve on a drive that gives too little in the heat is asked about,
    /// and stored once the caller says it has been seen (ADR-0109, through
    /// the path ADR-0039 laid down).
    #[test]
    fn too_little_in_the_heat_is_asked_about_and_stored_once_accepted() {
        let (service, _scratch) = service();
        let mut config = service.settings.current();
        config.curves.push(timid_on("storage/0/temp/composite"));
        let put = |accept_warnings: bool| {
            request(
                "config.put",
                json!({
                    "base_revision": 0,
                    "config": config,
                    "accept_warnings": accept_warnings,
                }),
            )
        };
        let mut operator = session(vec![Right::Read, Right::Operate]);

        let (asked, _) = crate::ipc::dispatch(&service, &mut operator, &put(false));
        let error = asked.error.expect("asked first");
        assert_eq!(error.message, "needs_confirmation");
        let data = error.data.expect("the warnings");
        assert_eq!(
            data["issues"][0]["code"],
            hwcockpit_config::CURVE_TOO_LOW_HOT
        );
        assert_eq!(data["issues"][0]["params"]["what"], "drive");
        assert_eq!(service.settings.revision(), 0, "nothing was stored");

        let (stored, _) = crate::ipc::dispatch(&service, &mut operator, &put(true));
        assert!(stored.error.is_none(), "{stored:?}");
        assert_eq!(service.settings.revision(), 1);
    }

    /// ADR-0146, through the protocol: with a falling curve and a timid one
    /// stored and accepted, a change that brings no warning is stored by
    /// `config.put` without `accept_warnings` - an output's name here, which
    /// until then stood before a wall.
    #[test]
    fn a_change_beside_confirmed_curves_is_stored_without_a_question() {
        let (service, _scratch) = service();
        let mut operator = session(vec![Right::Read, Right::Operate]);
        let confirmed = warned(&service);
        let (stored, _) = crate::ipc::dispatch(
            &service,
            &mut operator,
            &request(
                "config.put",
                json!({ "base_revision": 0, "config": confirmed, "accept_warnings": true }),
            ),
        );
        assert!(stored.error.is_none(), "{stored:?}");

        let mut named = service.settings.current();
        named
            .controls
            .entry("mock/board/control/1".to_owned())
            .or_default()
            .name = Some("Deckel".to_owned());
        let (stored, _) = crate::ipc::dispatch(
            &service,
            &mut operator,
            &request("config.put", json!({ "base_revision": 1, "config": named })),
        );
        assert!(stored.error.is_none(), "{stored:?}");
        assert_eq!(service.settings.revision(), 2);
    }

    /// And why the question cannot be answered by a warning's path: an
    /// output's minimum, lowered, brings a warning that is said at the curve
    /// (ADR-0109) and names no output. It is asked about, alone - the
    /// falling curve stored beside it is not.
    #[test]
    fn a_minimum_lowered_brings_the_curves_warning_and_is_asked_about() {
        let (service, _scratch) = service();
        let mut operator = session(vec![Right::Read, Right::Operate]);
        let control = "mock/board/control/1";
        let mut config = service.settings.current();
        config.curves.push(falling_on("mock/board/temp/1"));
        config.curves.push(timid_on("storage/0/temp/composite"));
        config.profiles[0].assignments.insert(
            control.to_owned(),
            hwcockpit_config::Mode::Curve {
                curve: "quiet".to_owned(),
            },
        );
        // Held up by the output: whatever the curve asks for, it gets sixty.
        config
            .controls
            .entry(control.to_owned())
            .or_default()
            .params
            .minimum = 60.0;
        let (stored, _) = crate::ipc::dispatch(
            &service,
            &mut operator,
            &request(
                "config.put",
                json!({ "base_revision": 0, "config": config, "accept_warnings": true }),
            ),
        );
        assert!(stored.error.is_none(), "{stored:?}");
        let standing = warnings(&service, &service.settings.current());
        assert_eq!(standing.len(), 1, "only the falling curve: {standing:?}");

        let mut lowered = service.settings.current();
        lowered
            .controls
            .entry(control.to_owned())
            .or_default()
            .params
            .minimum = 0.0;
        let (asked, _) = crate::ipc::dispatch(
            &service,
            &mut operator,
            &request(
                "config.put",
                json!({ "base_revision": 1, "config": lowered }),
            ),
        );
        let error = asked.error.expect("asked about what the change brings");
        assert_eq!(error.message, "needs_confirmation");
        let data = error.data.expect("the warning");
        let issues = data["issues"].as_array().expect("a list");
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(issues[0]["code"], hwcockpit_config::CURVE_TOO_LOW_HOT);
        assert_eq!(issues[0]["path"], "curves[1].points");
        assert_eq!(service.settings.revision(), 1, "nothing was stored");
    }

    /// ADR-0148, as the setup does it: the curves written again in another
    /// order, the confirmed ones among them. Nothing of them changed, so
    /// nothing is asked about - the heat's warning included, which is said
    /// at a curve's place as well.
    #[test]
    fn curves_written_in_another_order_are_stored_without_a_question() {
        let (service, _scratch) = service();
        let mut operator = session(vec![Right::Read, Right::Operate]);
        let confirmed = warned(&service);
        let (stored, _) = crate::ipc::dispatch(
            &service,
            &mut operator,
            &request(
                "config.put",
                json!({ "base_revision": 0, "config": confirmed, "accept_warnings": true }),
            ),
        );
        assert!(stored.error.is_none(), "{stored:?}");
        assert_eq!(warnings(&service, &service.settings.current()).len(), 2);

        let mut reordered = service.settings.current();
        reordered.curves.reverse();
        let (stored, _) = crate::ipc::dispatch(
            &service,
            &mut operator,
            &request(
                "config.put",
                json!({ "base_revision": 1, "config": reordered }),
            ),
        );
        assert!(stored.error.is_none(), "{stored:?}");
        assert_eq!(service.settings.revision(), 2);
    }

    /// A file is asked about as a whole (ADR-0146): importing the very
    /// document that is stored, warnings and all, asks about every one of
    /// them, where `config.put` of it would ask about none.
    #[test]
    fn an_import_asks_about_every_warning_the_file_carries() {
        let (service, _scratch) = service();
        let mut operator = session(vec![Right::Read, Right::Operate]);
        let confirmed = warned(&service);
        let (stored, _) = crate::ipc::dispatch(
            &service,
            &mut operator,
            &request(
                "config.put",
                json!({ "base_revision": 0, "config": confirmed, "accept_warnings": true }),
            ),
        );
        assert!(stored.error.is_none(), "{stored:?}");
        let document = serde_json::to_value(service.settings.current()).expect("a document");

        let (asked, _) = crate::ipc::dispatch(
            &service,
            &mut operator,
            &request(
                "config.import",
                json!({ "base_revision": 1, "config": document }),
            ),
        );
        let error = asked.error.expect("asked about the file");
        assert_eq!(error.message, "needs_confirmation");
        let data = error.data.expect("the warnings");
        assert_eq!(data["issues"].as_array().map(Vec::len), Some(2), "{data}");

        let (put, _) = crate::ipc::dispatch(
            &service,
            &mut operator,
            &request(
                "config.put",
                json!({ "base_revision": 1, "config": document }),
            ),
        );
        assert!(
            put.error.is_none(),
            "the same document as a change: {put:?}"
        );
    }

    /// A curve on the sensor the emergency rule watches is left to that rule
    /// (ADR-0109) - here the simulator's, which is the rule the tests arm.
    #[test]
    fn a_curve_on_the_watched_sensor_is_stored_without_a_question() {
        let (service, _scratch) = service();
        let mut config = service.settings.current();
        config.curves.push(timid_on("mock/board/temp/1"));

        let (stored, _) = crate::ipc::dispatch(
            &service,
            &mut session(vec![Right::Read, Right::Operate]),
            &request(
                "config.put",
                json!({ "base_revision": 0, "config": config }),
            ),
        );
        assert!(stored.error.is_none(), "{stored:?}");
    }

    /// `config.validate` says what `config.put` would ask about, with this
    /// machine's limits.
    #[test]
    fn validating_says_what_saving_would_ask_about() {
        let (service, _scratch) = service();
        let mut config = service.settings.current();
        config.curves.push(timid_on("gpu/nvidia/0/temp/core"));

        let (answer, _) = crate::ipc::dispatch(
            &service,
            &mut session(vec![Right::Read]),
            &request("config.validate", json!({ "config": config })),
        );
        let verdict: ConfigVerdict =
            serde_json::from_value(answer.result.expect("a verdict")).expect("a verdict");
        assert!(!verdict.ok);
        assert_eq!(
            verdict.issues[0].code.as_deref(),
            Some(hwcockpit_config::CURVE_TOO_LOW_HOT)
        );
        assert!(!verdict.issues[0].denies());
    }

    /// The limits come from what the devices said, and the drives are the
    /// devices that say one: with their health, for each temperature of that
    /// drive, and not for the drive whose number merely begins the same. A
    /// graphics card on the same machine has none (ADR-0121).
    #[test]
    fn the_limits_are_the_ones_the_devices_reported() {
        use hwcockpit_engine::backend::{Inventory, SensorDescriptor};
        use hwcockpit_engine::model::{SensorId, SensorKind};

        let temperature = |id: &str| SensorDescriptor {
            wiring: None,
            id: SensorId::new(id).expect("identifier"),
            kind: SensorKind::Temperature,
            name: "Temperature".to_owned(),
        };
        let board = crate::ipc::Board::new();
        board.set_layout(Inventory {
            sensors: vec![
                temperature("gpu/nvidia/0/temp/core"),
                temperature("storage/1/temp/composite"),
                temperature("storage/12/temp/composite"),
            ],
            controls: Vec::new(),
        });
        let drive = |number: u32, warning: Option<f64>| hwcockpit_ipc::DriveInfo {
            prefix: format!("storage/{number}"),
            number,
            warning,
            ..hwcockpit_ipc::DriveInfo::default()
        };
        let service = Service {
            board,
            drives: crate::storage::Drives::holding(vec![drive(1, Some(75.0)), drive(12, None)]),
            ..only_service()
        };

        let heat = heat(&service);
        assert_eq!(
            heat.limits,
            [("storage/1/temp/composite".to_owned(), 75.0)].into()
        );
        assert_eq!(heat.watched, ["mock/board/temp/1".to_owned()].into());
    }

    /// ADR-0121: what NVAPI reports beside a reading is the range of the
    /// sensor, not a limit of the card. The card measured answers -40 to 127
    /// (`docs/03-hardware/gpu-nvidia.md`), and its 127 reaches nobody: a
    /// curve on its core is asked about at the assumed 85 °C, with a warning
    /// that says the temperature is assumed - not passed because it reaches
    /// its minimum by 117 °C, "the critical temperature the device reports".
    #[test]
    fn a_card_that_reports_127_is_held_to_the_assumed_temperature() {
        use hwcockpit_engine::backend::{Inventory, SensorDescriptor};
        use hwcockpit_engine::model::SensorKind;
        use hwcockpit_hw::gpu::nvapi::Thermal;

        // The core sensor as that card answered it, taken the way the
        // backend takes it.
        let answered = [Thermal {
            target: 1,
            controller: 1,
            celsius: 47,
            lowest: -40,
            highest: 127,
        }];
        let sensors = crate::nvidia::sensors_of(&answered, 0);
        let core = sensors
            .first()
            .map(|(_, id)| id.as_str().to_owned())
            .expect("the core sensor");
        assert_eq!(core, "gpu/nvidia/0/temp/core");

        let board = crate::ipc::Board::new();
        board.set_layout(Inventory {
            sensors: sensors
                .into_iter()
                .map(|(_, id)| SensorDescriptor {
                    wiring: None,
                    id,
                    kind: SensorKind::Temperature,
                    name: "GPU Core".to_owned(),
                })
                .collect(),
            controls: Vec::new(),
        });
        let service = Service {
            board,
            ..only_service()
        };
        assert!(
            heat(&service).limits.is_empty(),
            "no limit from the card: {:?}",
            heat(&service).limits
        );

        // 40 % at 85 °C and 55 % at 117 °C: too little at the assumed
        // temperature, enough at 127 less ten.
        let point = |celsius: f32, percent: f32| hwcockpit_config::Point { celsius, percent };
        let mut config = service.settings.current();
        config.curves.push(hwcockpit_config::CurveDef::Graph {
            id: "late".to_owned(),
            name: "Spät".to_owned(),
            profile: "standard".to_owned(),
            sensor: core,
            points: vec![point(30.0, 20.0), point(85.0, 40.0), point(117.0, 55.0)],
            hysteresis: hwcockpit_config::Hysteresis::default(),
            output: hwcockpit_config::Output::Percent,
        });

        let (answer, _) = crate::ipc::dispatch(
            &service,
            &mut session(vec![Right::Read]),
            &request("config.validate", json!({ "config": config })),
        );
        let verdict: ConfigVerdict =
            serde_json::from_value(answer.result.expect("a verdict")).expect("a verdict");
        let issue = verdict
            .issues
            .iter()
            .find(|issue| issue.code.as_deref() == Some(hwcockpit_config::CURVE_TOO_LOW_HOT))
            .expect("asked about at 85 °C");
        let said = serde_json::to_value(issue).expect("a finding");
        assert_eq!(said["params"]["limit"], "assumed");
        assert_eq!(said["params"]["celsius"], 85.0);
        assert_eq!(said["params"]["found"], 40.0);
        assert_eq!(said["params"]["what"], "graphics");
        assert!(
            issue.message.contains("the critical temperature assumed"),
            "{}",
            issue.message
        );
    }

    /// A graphics card as the GTX 1650's driver describes it through
    /// Windows: its core's temperature read, throttling at 83 °C, 92 °C its
    /// highest - or, `integrated`, the graphics in a processor with the
    /// same.
    fn a_card(prefix: &str, integrated: bool) -> hwcockpit_ipc::GraphicsInfo {
        hwcockpit_ipc::GraphicsInfo {
            vendor: "nvidia".to_owned(),
            name: "NVIDIA GeForce GTX 1650".to_owned(),
            integrated,
            pci: Some("10DE:1F82".to_owned()),
            prefix: prefix.to_owned(),
            sensors: hwcockpit_ipc::GraphicsSensors {
                total: None,
                engines: Vec::new(),
                shared_used: None,
                shared_total: None,
                dedicated_used: None,
                dedicated_total: None,
                power: None,
                clock: None,
                temperature: Some(format!("{prefix}/temp/core")),
                voltage: None,
                fan_speed: None,
            },
            power_module: None,
            library: Some("nvapi64.dll".to_owned()),
            throttle_celsius: Some(83.0),
            highest_celsius: Some(92.0),
        }
    }

    /// ADR-0215: a card whose driver states 92 °C through Windows, as
    /// the GTX 1650's does, hands it in for its core - the one temperature
    /// it is built round - and not for its hot spot. The core is the one its
    /// own rule watches (ADR-0253), so a curve on it is left to that rule
    /// (decided on 2026-11-21); an offset that takes it to nought is asked
    /// about at 92 less ten, and its warning says the limit is the device's.
    #[test]
    fn a_card_whose_driver_states_a_limit_hands_it_in_for_its_core() {
        use hwcockpit_engine::backend::{Inventory, SensorDescriptor};
        use hwcockpit_engine::model::{SensorId, SensorKind};

        let temperature = |id: &str| SensorDescriptor {
            wiring: None,
            id: SensorId::new(id).expect("identifier"),
            kind: SensorKind::Temperature,
            name: "GPU".to_owned(),
        };
        let board = crate::ipc::Board::new();
        board.set_layout(Inventory {
            sensors: vec![
                temperature("gpu/nvidia/0/temp/core"),
                temperature("gpu/nvidia/0/temp/hotspot"),
            ],
            controls: Vec::new(),
        });
        let mut service = Service {
            board,
            ..only_service()
        };
        service.facts.graphics = vec![a_card("gpu/nvidia/0", false)];
        let limits = heat(&service).limits;
        assert_eq!(
            limits,
            [("gpu/nvidia/0/temp/core".to_owned(), 92.0)].into(),
            "the core alone"
        );

        // 40 % at 90 °C and about 37 at 82: under the card's 50 %, and taken
        // to nought by an offset of -40.
        let point = |celsius: f32, percent: f32| hwcockpit_config::Point { celsius, percent };
        let mut config = service.settings.current();
        config.curves.push(hwcockpit_config::CurveDef::Graph {
            id: "late".to_owned(),
            name: "Spät".to_owned(),
            profile: "standard".to_owned(),
            sensor: "gpu/nvidia/0/temp/core".to_owned(),
            points: vec![point(30.0, 20.0), point(90.0, 40.0)],
            hysteresis: hwcockpit_config::Hysteresis::default(),
            output: hwcockpit_config::Output::Percent,
        });
        let fan = "lpc/nct6798d/control/2";
        config
            .controls
            .entry(fan.to_owned())
            .or_default()
            .params
            .offset = -40.0;
        if let Some(profile) = config.profiles.iter_mut().find(|p| p.id == "standard") {
            profile.assignments.insert(
                fan.to_owned(),
                hwcockpit_config::Mode::Curve {
                    curve: "late".to_owned(),
                },
            );
        }
        let (answer, _) = crate::ipc::dispatch(
            &service,
            &mut session(vec![Right::Read]),
            &request("config.validate", json!({ "config": config })),
        );
        let verdict: ConfigVerdict =
            serde_json::from_value(answer.result.expect("a verdict")).expect("a verdict");
        assert!(
            !verdict
                .issues
                .iter()
                .any(|issue| issue.code.as_deref() == Some(hwcockpit_config::CURVE_TOO_LOW_HOT)),
            "left to the card's own rule: {:?}",
            verdict.issues
        );
        let issue = verdict
            .issues
            .iter()
            .find(|issue| issue.code.as_deref() == Some(hwcockpit_config::OFFSET_ZERO_HOT))
            .expect("the offset asked about at 82 °C");
        let said = serde_json::to_value(issue).expect("a finding");
        assert_eq!(said["params"]["limit"], "device");
        assert_eq!(said["params"]["celsius"], 82.0);
    }

    /// Decided on 2026-11-21: the check of ADR-0109 is handed the sensors
    /// the devices' own rules watch - the card's core, the fixed drive's
    /// composite - from the graphics and the drives the loop arms the rules
    /// from, so the two are the same; and the graphics in a processor, a
    /// drive whose medium can be taken out and another temperature of a
    /// drive with a rule are asked about as before.
    #[test]
    fn the_heat_leaves_to_each_device_s_rule_the_sensor_it_watches() {
        let drive = |number: u32, removable: bool| hwcockpit_ipc::DriveInfo {
            prefix: format!("storage/{number}"),
            number,
            bus: "nvme".to_owned(),
            removable,
            ..hwcockpit_ipc::DriveInfo::default()
        };
        let mut service = Service {
            drives: crate::storage::Drives::holding(vec![drive(0, false), drive(1, true)]),
            ..only_service()
        };
        service.facts.graphics = vec![a_card("gpu/nvidia/0", false), a_card("gpu/intel/0", true)];

        let heat = heat(&service);
        assert_eq!(
            heat.devices,
            [
                "gpu/nvidia/0/temp/core".to_owned(),
                "storage/0/temp/composite".to_owned()
            ]
            .into()
        );
        let armed: std::collections::BTreeSet<String> =
            crate::emergency::Devices::new(service.facts.graphics.clone(), service.drives.clone())
                .given()
                .iter()
                .map(|given| given.rule.source.as_str().to_owned())
                .collect();
        assert_eq!(heat.devices, armed, "what the loop arms");

        let too_little = |sensor: &str| {
            let mut config = service.settings.current();
            config.curves.push(timid_on(sensor));
            warnings(&service, &config)
                .iter()
                .any(|issue| issue.code.as_deref() == Some(hwcockpit_config::CURVE_TOO_LOW_HOT))
        };
        assert!(!too_little("gpu/nvidia/0/temp/core"));
        assert!(!too_little("storage/0/temp/composite"));
        assert!(too_little("gpu/nvidia/0/temp/hotspot"));
        assert!(too_little("gpu/intel/0/temp/core"));
        assert!(too_little("storage/1/temp/composite"));
        assert!(too_little("storage/0/temp/sensor-1"));
    }

    /// The configuration in force with the emergency rule's thresholds set
    /// (ADR-0142).
    fn with_thresholds(service: &Service, enter: f32) -> hwcockpit_config::Config {
        let mut config = service.settings.current();
        config.safety.emergency = Some(hwcockpit_config::EmergencyThresholds {
            enter_celsius: enter,
            exit_below_kelvin: 12.0,
            hold_s: 20.0,
        });
        config
    }

    fn put(config: &hwcockpit_config::Config, base: u64) -> hwcockpit_ipc::Request {
        request(
            "config.put",
            json!({ "base_revision": base, "config": config }),
        )
    }

    /// ADR-0142: the thresholds are changed with the right to manage
    /// and with no lesser one - somebody who may set a fan's duty may not
    /// move the threshold the emergency rule fires at.
    #[test]
    fn the_thresholds_of_the_rule_take_the_right_to_manage() {
        let (service, _scratch) = service();
        let asked = with_thresholds(&service, 80.0);

        let mut operator = session(vec![Right::Read, Right::Operate]);
        let (refused, _) = crate::ipc::dispatch(&service, &mut operator, &put(&asked, 0));
        let error = refused.error.expect("refused");
        assert_eq!(error.code, code::UNAUTHORIZED);
        assert_eq!(error.data.expect("data")["required"], "manage");
        assert!(service.settings.current().safety.is_empty());

        let mut manager = session(vec![Right::Read, Right::Operate, Right::Manage]);
        let (stored, _) = crate::ipc::dispatch(&service, &mut manager, &put(&asked, 0));
        assert!(stored.error.is_none(), "{stored:?}");
        assert_eq!(service.settings.current().safety, asked.safety);

        // And back to what the rule does by itself, the same way.
        let mut cleared = service.settings.current();
        cleared.safety = hwcockpit_config::Safety::default();
        let (refused, _) = crate::ipc::dispatch(&service, &mut operator, &put(&cleared, 1));
        assert_eq!(refused.error.expect("refused").code, code::UNAUTHORIZED);
        let (stored, _) = crate::ipc::dispatch(&service, &mut manager, &put(&cleared, 1));
        assert!(stored.error.is_none(), "{stored:?}");
        assert!(service.settings.current().safety.is_empty());
    }

    /// ADR-0006: who may operate besides the administrators is changed with
    /// the right to manage - an operator must not hand the right on.
    #[test]
    fn naming_an_operator_takes_the_right_to_manage() {
        let (service, _scratch) = service();
        let mut asked = service.settings.current();
        asked.security.operators = vec!["S-1-5-21-1-2-3-1001".to_owned()];

        let mut operator = session(vec![Right::Read, Right::Operate]);
        let (refused, _) = crate::ipc::dispatch(&service, &mut operator, &put(&asked, 0));
        let error = refused.error.expect("refused");
        assert_eq!(error.code, code::UNAUTHORIZED);
        assert_eq!(error.data.expect("data")["required"], "manage");
        assert!(service.settings.current().security.is_empty());

        let mut manager = session(vec![Right::Read, Right::Operate, Right::Manage]);
        let (stored, _) = crate::ipc::dispatch(&service, &mut manager, &put(&asked, 0));
        assert!(stored.error.is_none(), "{stored:?}");
        assert_eq!(service.settings.current().security, asked.security);
    }

    /// The entry is held to this machine's limit - the simulator's rule is
    /// given a limit of 100 - and refused beyond it with both bounds in the
    /// answer, not clamped. `config.validate` says the same before anybody
    /// saves.
    #[test]
    fn an_entry_beyond_this_machines_limit_is_refused_with_the_bounds() {
        let (service, _scratch) = service();
        let mut manager = session(vec![Right::Read, Right::Operate, Right::Manage]);
        let asked = with_thresholds(&service, 100.5);

        let (answer, _) = crate::ipc::dispatch(&service, &mut manager, &put(&asked, 0));
        let error = answer.error.expect("refused");
        assert_eq!(error.message, "validation_failed");
        let issue = &error.data.expect("the findings")["issues"][0];
        assert_eq!(issue["path"], "safety.emergency.enter_celsius");
        assert_eq!(issue["code"], "out_of_range");
        assert_eq!(issue["params"]["min"], 60.0);
        assert_eq!(issue["params"]["max"], 100.0);
        assert!(
            service.settings.current().safety.is_empty(),
            "nothing stored"
        );

        let (verdict, _) = crate::ipc::dispatch(
            &service,
            &mut session(vec![Right::Read]),
            &request("config.validate", json!({ "config": asked })),
        );
        let verdict: ConfigVerdict =
            serde_json::from_value(verdict.result.expect("a verdict")).expect("a verdict");
        assert!(!verdict.ok);
        assert_eq!(verdict.issues[0].path, "safety.emergency.enter_celsius");

        // At the limit itself it is stored: a reading reaches the limit.
        let (stored, _) = crate::ipc::dispatch(
            &service,
            &mut manager,
            &put(&with_thresholds(&service, 100.0), 0),
        );
        assert!(stored.error.is_none(), "{stored:?}");
    }

    /// Every change says who, from what, to what - as a notice the window's
    /// event page shows, at a level the file keeps as shipped.
    #[test]
    fn a_change_of_the_thresholds_says_who_from_what_to_what() {
        let (service, _scratch) = service();
        let mut manager = session(vec![Right::Read, Right::Operate, Right::Manage]);

        let lines = said(|| {
            let asked = with_thresholds(&service, 80.0);
            let (stored, _) = crate::ipc::dispatch(&service, &mut manager, &put(&asked, 0));
            assert!(stored.error.is_none(), "{stored:?}");
        });
        let line = lines
            .iter()
            .find(|line| line.code.as_deref() == Some(EMERGENCY_THRESHOLDS_CHANGED))
            .unwrap_or_else(|| panic!("no line about the change: {lines:?}"));
        assert_eq!(line.level, "warn");
        assert!(line.fields.contains("from=\"auto\""), "{line:?}");
        assert!(line.fields.contains("to=\"80/12/20\""), "{line:?}");
        assert!(line.fields.contains("session="), "{line:?}");
        assert!(
            !line.fields.contains("user="),
            "no account (ADR-0203): {line:?}"
        );

        // A change of something else says nothing about the thresholds.
        let lines = said(|| {
            let mut other = service.settings.current();
            other.curves.push(timid_on("mock/board/temp/1"));
            let (stored, _) = crate::ipc::dispatch(&service, &mut manager, &put(&other, 1));
            assert!(stored.error.is_none(), "{stored:?}");
        });
        assert!(
            lines
                .iter()
                .all(|line| line.code.as_deref() != Some(EMERGENCY_THRESHOLDS_CHANGED)),
            "{lines:?}"
        );
    }

    /// Imported without the right to manage, the thresholds stay as they
    /// are here, and the answer names what was kept (ADR-0023).
    #[test]
    fn without_manage_an_import_keeps_the_thresholds() {
        let (service, _scratch) = service();
        let document = with_thresholds(&service, 80.0);
        let mut operator = session(vec![Right::Read, Right::Operate]);

        let (answer, _) = crate::ipc::dispatch(
            &service,
            &mut operator,
            &request(
                "config.import",
                json!({ "base_revision": 0, "config": document }),
            ),
        );
        let imported: ConfigImported =
            serde_json::from_value(answer.result.expect("imported")).expect("an answer");
        assert_eq!(imported.kept, ["safety"]);
        assert!(service.settings.current().safety.is_empty());
    }

    /// The configuration in force with a pump on one header and a processor
    /// fan on another, for ADR-0225's tests.
    fn with_a_pump(service: &Service) -> u64 {
        service
            .settings
            .writable()
            .expect("a fresh configuration is writable")
            .amend("test", |config| {
                config
                    .controls
                    .entry("mock/board/control/1".to_owned())
                    .or_default()
                    .role = Some(hwcockpit_config::FanRole::Pump);
                config
                    .controls
                    .entry("mock/board/control/0".to_owned())
                    .or_default()
                    .role = Some(hwcockpit_config::FanRole::Cpu);
            })
            .expect("stored")
    }

    /// A change made to a configuration, for the tests of ADR-0225.
    type Change = fn(&mut hwcockpit_config::Config);

    /// ADR-0225: the three changes that take a floor away - the role
    /// "Pumpe" off, `pump_ruled_out` said, standing still allowed - take the
    /// right to manage, each refused to a session that may only operate as
    /// the thresholds are, and stored for one that may manage.
    #[test]
    fn taking_a_floor_away_takes_the_right_to_manage() {
        let (service, _scratch) = service();
        let base = with_a_pump(&service);
        let changes: [(&str, Change); 4] = [
            ("the pump's role off", |config| {
                config
                    .controls
                    .get_mut("mock/board/control/1")
                    .expect("the pump")
                    .role = Some(hwcockpit_config::FanRole::Case);
            }),
            ("no pump said", |config| {
                config
                    .controls
                    .entry("mock/board/control/2".to_owned())
                    .or_default()
                    .pump_ruled_out = Some(true);
            }),
            ("standing still allowed", |config| {
                config
                    .controls
                    .get_mut("mock/board/control/0")
                    .expect("the processor fan")
                    .zero_rpm_allowed = Some(true);
            }),
            // Undecided is "may not" for a processor fan only (A2): taking
            // the role away allows it as surely as the box does.
            ("the processor's role off", |config| {
                config.controls.remove("mock/board/control/0");
            }),
        ];
        let mut operator = session(vec![Right::Read, Right::Operate]);
        for (what, change) in changes {
            let mut asked = service.settings.current();
            change(&mut asked);
            let (refused, _) = crate::ipc::dispatch(&service, &mut operator, &put(&asked, base));
            let error = refused.error.unwrap_or_else(|| panic!("{what}: refused"));
            assert_eq!(error.code, code::UNAUTHORIZED, "{what}");
            assert_eq!(error.data.expect("data")["required"], "manage", "{what}");
            assert_eq!(service.settings.current().revision, base, "{what}");
        }

        let mut manager = session(vec![Right::Read, Right::Operate, Right::Manage]);
        let mut asked = service.settings.current();
        for (_, change) in changes {
            change(&mut asked);
        }
        let (stored, _) = crate::ipc::dispatch(&service, &mut manager, &put(&asked, base));
        assert!(stored.error.is_none(), "{stored:?}");
        assert!(
            !service
                .settings
                .current()
                .controls
                .contains_key("mock/board/control/0")
        );
    }

    /// ADR-0271: the service is unchanged. The role "CPU"
    /// taken off an output nobody decided about is refused to a session
    /// that may only operate while the standstill is left undecided, and
    /// stored for it with "may not stand still" beside the new role - as
    /// the window writes it -, which takes no floor away.
    #[test]
    fn the_processor_s_role_off_with_standing_forbidden_stays_with_operate() {
        let (service, _scratch) = service();
        let base = with_a_pump(&service);
        let mut operator = session(vec![Right::Read, Right::Operate]);
        let mut asked = service.settings.current();
        let entry = asked
            .controls
            .get_mut("mock/board/control/0")
            .expect("the processor fan");
        entry.role = Some(hwcockpit_config::FanRole::Case);
        let (refused, _) = crate::ipc::dispatch(&service, &mut operator, &put(&asked, base));
        let error = refused.error.expect("undecided: refused");
        assert_eq!(error.code, code::UNAUTHORIZED);
        assert_eq!(service.settings.current().revision, base);

        if let Some(entry) = asked.controls.get_mut("mock/board/control/0") {
            entry.zero_rpm_allowed = Some(false);
        }
        let (stored, _) = crate::ipc::dispatch(&service, &mut operator, &put(&asked, base));
        assert!(stored.error.is_none(), "{stored:?}");
        let now = service.settings.current();
        let entry = &now.controls["mock/board/control/0"];
        assert_eq!(entry.role, Some(hwcockpit_config::FanRole::Case));
        assert_eq!(entry.zero_rpm_allowed, Some(false));
    }

    /// ADR-0225: what raises a floor stays with operate
    /// - giving an output the role "Pumpe", taking "Darf stillstehen" back.
    #[test]
    fn raising_a_floor_stays_with_operate() {
        let (service, _scratch) = service();
        let mut manager = session(vec![Right::Read, Right::Operate, Right::Manage]);
        let mut allowed = service.settings.current();
        allowed
            .controls
            .entry("mock/board/control/2".to_owned())
            .or_default()
            .zero_rpm_allowed = Some(true);
        let (stored, _) = crate::ipc::dispatch(&service, &mut manager, &put(&allowed, 0));
        assert!(stored.error.is_none(), "{stored:?}");

        let mut operator = session(vec![Right::Read, Right::Operate]);
        let mut asked = service.settings.current();
        let entry = asked
            .controls
            .get_mut("mock/board/control/2")
            .expect("the entry");
        entry.zero_rpm_allowed = Some(false);
        asked
            .controls
            .entry("mock/board/control/1".to_owned())
            .or_default()
            .role = Some(hwcockpit_config::FanRole::Pump);
        let (stored, _) = crate::ipc::dispatch(&service, &mut operator, &put(&asked, 1));
        assert!(stored.error.is_none(), "{stored:?}");
        let now = service.settings.current();
        assert_eq!(
            now.controls["mock/board/control/2"].zero_rpm_allowed,
            Some(false)
        );
        assert_eq!(
            now.controls["mock/board/control/1"].role,
            Some(hwcockpit_config::FanRole::Pump)
        );
    }

    /// ADR-0225: imported without the right to manage, the
    /// three changes are kept as they stand here and the answer names them,
    /// as the thresholds are; the rest of the file is taken.
    #[test]
    fn without_manage_an_import_keeps_what_takes_a_floor_away() {
        let (service, _scratch) = service();
        let base = with_a_pump(&service);
        let mut document = service.settings.current();
        document.controls.remove("mock/board/control/1");
        let processor = document
            .controls
            .get_mut("mock/board/control/0")
            .expect("the processor fan");
        processor.zero_rpm_allowed = Some(true);
        processor.name = Some("Prozessor".to_owned());
        document
            .controls
            .entry("mock/board/control/2".to_owned())
            .or_default()
            .pump_ruled_out = Some(true);
        let mut operator = session(vec![Right::Read, Right::Operate]);

        let (answer, _) = crate::ipc::dispatch(
            &service,
            &mut operator,
            &request(
                "config.import",
                json!({ "base_revision": base, "config": document }),
            ),
        );
        let imported: ConfigImported =
            serde_json::from_value(answer.result.expect("imported")).expect("an answer");
        assert_eq!(
            imported.kept,
            [
                "controls.role",
                "controls.pump_ruled_out",
                "controls.zero_rpm_allowed"
            ]
        );
        let now = service.settings.current();
        assert_eq!(
            now.controls["mock/board/control/1"].role,
            Some(hwcockpit_config::FanRole::Pump)
        );
        let processor = &now.controls["mock/board/control/0"];
        assert_eq!(processor.zero_rpm_allowed, None);
        assert_eq!(
            processor.name.as_deref(),
            Some("Prozessor"),
            "the rest taken"
        );
        assert!(!now.controls.contains_key("mock/board/control/2"));
    }

    /// The configuration in force with limits on the outputs ADR-0251 is
    /// about: a pump held at its minimum of 70 %, a processor fan held at
    /// its stop threshold of 25 % above a minimum of 20 %, and a case fan
    /// nobody said anything about standing still, with a minimum of 30 %.
    fn with_limits(service: &Service) -> u64 {
        service
            .settings
            .writable()
            .expect("a fresh configuration is writable")
            .amend("test", |config| {
                let pump = config
                    .controls
                    .entry("mock/board/control/1".to_owned())
                    .or_default();
                pump.role = Some(hwcockpit_config::FanRole::Pump);
                pump.params.minimum = 70.0;
                let processor = config
                    .controls
                    .entry("mock/board/control/0".to_owned())
                    .or_default();
                processor.role = Some(hwcockpit_config::FanRole::Cpu);
                processor.params.minimum = 20.0;
                processor.params.start = Some(35.0);
                processor.params.stop = Some(25.0);
                config
                    .controls
                    .entry("mock/board/control/2".to_owned())
                    .or_default()
                    .params
                    .minimum = 30.0;
            })
            .expect("stored")
    }

    /// ADR-0251: lowering what a pump or a fan that may not stand still is
    /// held at - its minimum, its stop threshold - takes the right to
    /// manage, each refused to a session that may only operate, and stored
    /// for one that may manage.
    #[test]
    fn lowering_a_floor_takes_the_right_to_manage() {
        let (service, _scratch) = service();
        let base = with_limits(&service);
        let changes: [(&str, Change); 3] = [
            ("the pump's minimum lowered", |config| {
                config
                    .controls
                    .get_mut("mock/board/control/1")
                    .expect("the pump")
                    .params
                    .minimum = 40.0;
            }),
            // Nought is no minimum: the pump falls back to sixty, which is
            // still lower than the seventy it was held at.
            ("the pump's minimum taken away", |config| {
                config
                    .controls
                    .get_mut("mock/board/control/1")
                    .expect("the pump")
                    .params
                    .minimum = 0.0;
            }),
            ("the processor fan's thresholds taken away", |config| {
                let params = &mut config
                    .controls
                    .get_mut("mock/board/control/0")
                    .expect("the processor fan")
                    .params;
                params.minimum = 10.0;
                params.start = None;
                params.stop = None;
            }),
        ];
        let mut operator = session(vec![Right::Read, Right::Operate]);
        for (what, change) in changes {
            let mut asked = service.settings.current();
            change(&mut asked);
            let (refused, _) = crate::ipc::dispatch(&service, &mut operator, &put(&asked, base));
            let error = refused.error.unwrap_or_else(|| panic!("{what}: refused"));
            assert_eq!(error.code, code::UNAUTHORIZED, "{what}");
            assert_eq!(error.data.expect("data")["required"], "manage", "{what}");
            assert_eq!(service.settings.current().revision, base, "{what}");
        }

        let mut manager = session(vec![Right::Read, Right::Operate, Right::Manage]);
        let mut asked = service.settings.current();
        for (_, change) in changes {
            change(&mut asked);
        }
        let (stored, _) = crate::ipc::dispatch(&service, &mut manager, &put(&asked, base));
        assert!(stored.error.is_none(), "{stored:?}");
        let now = service.settings.current();
        assert_eq!(now.controls["mock/board/control/0"].params.stop, None);
    }

    /// ADR-0251, and the opposite direction: raising a floor, a
    /// change that leaves it where it is, and the minimum of a fan that may
    /// stand still stay with operate.
    #[test]
    fn raising_or_keeping_a_floor_stays_with_operate() {
        let (service, _scratch) = service();
        let base = with_limits(&service);
        let mut operator = session(vec![Right::Read, Right::Operate]);
        let mut asked = service.settings.current();
        asked
            .controls
            .get_mut("mock/board/control/1")
            .expect("the pump")
            .params
            .minimum = 80.0;
        let processor = asked
            .controls
            .get_mut("mock/board/control/0")
            .expect("the processor fan");
        // Under the stop threshold, which still holds it at 25 %.
        processor.params.minimum = 10.0;
        asked
            .controls
            .get_mut("mock/board/control/2")
            .expect("the case fan")
            .params
            .minimum = 0.0;
        let (stored, _) = crate::ipc::dispatch(&service, &mut operator, &put(&asked, base));
        assert!(stored.error.is_none(), "{stored:?}");
        let now = service.settings.current();
        assert_eq!(now.controls["mock/board/control/0"].params.stop, Some(25.0));
        assert!(now.controls["mock/board/control/1"].params.minimum > 79.0);
    }

    /// ADR-0251: imported without the right to manage, a
    /// lowered floor is kept as it stands here - the minimum, the stop
    /// threshold and the start with it - and the answer names it; the rest of
    /// the file is taken.
    #[test]
    fn without_manage_an_import_keeps_a_lowered_floor() {
        let (service, _scratch) = service();
        let base = with_limits(&service);
        let mut document = service.settings.current();
        document
            .controls
            .get_mut("mock/board/control/1")
            .expect("the pump")
            .params
            .minimum = 40.0;
        let processor = document
            .controls
            .get_mut("mock/board/control/0")
            .expect("the processor fan");
        processor.params.minimum = 10.0;
        processor.params.start = None;
        processor.params.stop = None;
        processor.name = Some("Prozessor".to_owned());
        let mut operator = session(vec![Right::Read, Right::Operate]);

        let (answer, _) = crate::ipc::dispatch(
            &service,
            &mut operator,
            &request(
                "config.import",
                json!({ "base_revision": base, "config": document }),
            ),
        );
        let imported: ConfigImported =
            serde_json::from_value(answer.result.expect("imported")).expect("an answer");
        assert_eq!(imported.kept, ["controls.params"]);
        let now = service.settings.current();
        assert!(now.controls["mock/board/control/1"].params.minimum > 69.0);
        let processor = &now.controls["mock/board/control/0"];
        assert_eq!(processor.params.start, Some(35.0));
        assert_eq!(processor.params.stop, Some(25.0));
        assert!(processor.params.minimum > 19.0);
        assert_eq!(
            processor.name.as_deref(),
            Some("Prozessor"),
            "the rest taken"
        );
    }

    /// `system.info` describes the rule as it runs: with what was set, what
    /// the machine gives beside it, and the bounds.
    #[test]
    fn the_rule_is_described_as_it_runs() {
        let (service, _scratch) = service();
        let info = |service: &Service| -> hwcockpit_ipc::SystemInfo {
            let (answer, _) = crate::ipc::dispatch(
                service,
                &mut session(vec![Right::Read]),
                &request("system.info", json!({})),
            );
            serde_json::from_value(answer.result.expect("info")).expect("info")
        };

        let before = info(&service).emergency.expect("armed");
        assert_eq!(before.basis, "simulator");
        assert!((before.enter_celsius - 100.0).abs() < f32::EPSILON);

        let mut manager = session(vec![Right::Read, Right::Operate, Right::Manage]);
        let (stored, _) = crate::ipc::dispatch(
            &service,
            &mut manager,
            &put(&with_thresholds(&service, 80.0), 0),
        );
        assert!(stored.error.is_none(), "{stored:?}");

        let after = info(&service).emergency.expect("armed");
        assert_eq!(after.basis, "set");
        assert!((after.enter_celsius - 80.0).abs() < f32::EPSILON);
        assert!((after.exit_celsius - 68.0).abs() < f32::EPSILON);
        assert!((after.hold_s - 20.0).abs() < f32::EPSILON);
        let by_itself = after.by_itself.expect("what the machine gives");
        assert!((by_itself.enter_celsius - 100.0).abs() < f32::EPSILON);
        assert!((after.bounds.expect("bounds").enter_max_celsius - 100.0).abs() < f32::EPSILON);
    }

    /// A configuration from before ADR-0228, written for another machine, is
    /// not stored quietly: its places are compared with the ones this
    /// machine keeps in `state\places.json`.
    #[test]
    fn a_configuration_from_another_machine_asks_first() {
        use hwcockpit_config::{Anchor, Places};

        // This machine: two drives and a graphics adapter, anchored.
        let mut facts = crate::ipc::tests::facts();
        facts.places = crate::places::KeptPlaces::holding(Places {
            drives: vec![
                Anchor {
                    slot: 0,
                    fingerprint: "1111111111111111".to_owned(),
                },
                Anchor {
                    slot: 1,
                    fingerprint: "2222222222222222".to_owned(),
                },
            ],
            gpu_intel: vec![Anchor {
                slot: 0,
                fingerprint: "3333333333333333".to_owned(),
            }],
            ..Places::default()
        });
        let service = Service {
            facts,
            ..only_service()
        };

        let imported = |drives: Vec<Anchor>, graphics: Vec<Anchor>| {
            let older = Places {
                drives,
                gpu_intel: graphics,
                ..Places::default()
            };
            from_another_machine(&service, &hwcockpit_config::Config::default(), Some(&older))
                .into_iter()
                .map(|issue| issue.path)
                .collect::<Vec<_>>()
        };

        // Somebody else's machine: nothing in common.
        assert_eq!(
            imported(
                vec![Anchor {
                    slot: 0,
                    fingerprint: "9999999999999999".to_owned(),
                }],
                vec![Anchor {
                    slot: 0,
                    fingerprint: "8888888888888888".to_owned(),
                }],
            ),
            vec!["drives".to_owned(), "gpu_intel".to_owned()],
            "every class that shares nothing is named"
        );

        // The same machine with one drive unplugged: one still matches, so
        // nothing is said. This is the case a cruder test would fail on.
        assert!(
            imported(
                vec![Anchor {
                    slot: 1,
                    fingerprint: "2222222222222222".to_owned(),
                }],
                vec![Anchor {
                    slot: 0,
                    fingerprint: "3333333333333333".to_owned(),
                }],
            )
            .is_empty(),
            "a device that is merely absent is not another machine"
        );

        // A file that anchors nothing at all - a hand-written one, say.
        assert!(
            imported(Vec::new(), Vec::new()).is_empty(),
            "nothing to compare is not a mismatch"
        );
        // And a file of today, which carries no places (A2).
        assert!(
            from_another_machine(&service, &hwcockpit_config::Config::default(), None).is_empty(),
            "nothing to compare"
        );
    }

    /// Each graphics vendor's places are compared by themselves, and named
    /// by their own section, in this order (ADR-0178 keeps the lists per
    /// vendor): a card of one vendor is no evidence about another's.
    #[test]
    fn each_graphics_vendor_is_compared_by_itself() {
        use hwcockpit_config::{Anchor, Places};

        let anchor = |fingerprint: &str| {
            vec![Anchor {
                slot: 0,
                fingerprint: fingerprint.to_owned(),
            }]
        };
        let mut facts = crate::ipc::tests::facts();
        facts.places = crate::places::KeptPlaces::holding(Places {
            gpu_intel: anchor("3333333333333333"),
            gpu_nvidia: anchor("4444444444444444"),
            gpu_amd: anchor("5555555555555555"),
            ..Places::default()
        });
        let service = Service {
            facts,
            ..only_service()
        };
        let named = |older: Places| {
            from_another_machine(&service, &hwcockpit_config::Config::default(), Some(&older))
                .into_iter()
                .map(|issue| issue.path)
                .collect::<Vec<_>>()
        };

        assert_eq!(
            named(Places {
                gpu_intel: anchor("9999999999999999"),
                gpu_nvidia: anchor("8888888888888888"),
                gpu_amd: anchor("7777777777777777"),
                ..Places::default()
            }),
            vec![
                "gpu_intel".to_owned(),
                "gpu_nvidia".to_owned(),
                "gpu_amd".to_owned()
            ]
        );
        // This machine's AMD card, filed under another vendor: not a match.
        assert_eq!(
            named(Places {
                gpu_intel: anchor("5555555555555555"),
                gpu_amd: anchor("5555555555555555"),
                ..Places::default()
            }),
            vec!["gpu_intel".to_owned()]
        );
    }

    /// A configuration exported on another board asks before it drives
    /// (ADR-0228): the import is answered `needs_confirmation` with
    /// `foreign_board`, and `accept_warnings` is the yes. The same board, a
    /// board named by nobody, or a file that names none ask nothing.
    #[test]
    fn a_configuration_from_another_board_asks_first() {
        let board = |maker: &str, product: &str| hwcockpit_config::Board {
            maker: maker.to_owned(),
            product: product.to_owned(),
        };
        let mut facts = crate::ipc::tests::facts();
        facts.places = crate::places::KeptPlaces::holding(hwcockpit_config::Places::default());
        facts
            .places
            .keep_board(board("ASUSTeK COMPUTER INC.", "P8Z77-I DELUXE"))
            .expect("kept in memory");
        let service = Service {
            facts,
            ..only_service()
        };
        let asked = |exported_on: Option<hwcockpit_config::Board>| {
            let document = hwcockpit_config::Config {
                board: exported_on,
                ..hwcockpit_config::Config::default()
            };
            from_another_machine(&service, &document, None)
                .into_iter()
                .map(|issue| (issue.code, issue.level))
                .collect::<Vec<_>>()
        };

        assert_eq!(
            asked(Some(board(
                "Gigabyte Technology Co., Ltd.",
                "B550I AORUS PRO AX"
            ))),
            vec![(
                Some("foreign_board".to_owned()),
                hwcockpit_config::Level::Warn
            )]
        );
        assert!(
            asked(Some(board("ASUSTeK COMPUTER INC.", "P8Z77-I DELUXE"))).is_empty(),
            "the same board"
        );
        assert!(
            asked(Some(board(
                "To be filled by O.E.M.",
                "To be filled by O.E.M."
            )))
            .is_empty(),
            "a board that names nothing"
        );
        assert!(asked(None).is_empty(), "a file that names no board");
    }

    #[test]
    fn the_saved_copies_are_listed_newest_first_and_the_damaged_one_says_so() {
        // ADR-0069. A damaged copy is listed rather than left out: somebody
        // looking for the afternoon they lost is better served by "this one is
        // unusable" than by a gap they cannot explain.
        let (service, scratch) = service();
        a_backup(&scratch, 1_700_000_100, 2);
        a_backup(&scratch, 1_700_000_200, 5);
        std::fs::write(
            scratch
                .path()
                .join("backups")
                .join("config-1700000300.json"),
            b"{ not json",
        )
        .expect("a damaged backup");
        // Not a backup this service wrote, so not listed at all.
        std::fs::write(
            scratch.path().join("backups").join("notes.txt"),
            b"somebody put this here",
        )
        .expect("a stray file");

        let listed = saved_copies(&service).backups;
        assert_eq!(listed.len(), 3, "{listed:?}");
        assert_eq!(listed[0].taken, 1_700_000_300);
        assert_eq!(listed[0].revision, None, "the damaged one has no revision");
        assert_eq!(listed[1].taken, 1_700_000_200);
        assert_eq!(listed[1].curves, Some(5), "so two copies can be told apart");
        assert_eq!(listed[2].taken, 1_700_000_100);
        assert_eq!(listed[2].curves, Some(2));
    }
}
