// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The data directory, made what the data model says it is before anything is
//! written into it (`docs/02-architecture/data-model.md`, section 7).
//!
//! `%ProgramData%` lets every user create files and folders in it, and a
//! folder made there the ordinary way passes that on. For a service that runs
//! as LocalSystem and trusts what it finds in its own folder - a configuration
//! that decides what the fans do, a saved hardware state it writes back to
//! the chip, a log it appends to - that is the difference between a data
//! directory and an open door. So every run that writes here first secures
//! it (`hwcockpit_platform::folder`):
//!
//! | Folder | Readers besides SYSTEM and administrators |
//! |---|---|
//! | the data directory itself | users may open and list it, and read nothing made in it |
//! | `logs\` | users may read |
//! | `state\`, `backups\`, `audit\` | nobody |
//!
//! `audit\` holds who changed what (ADR-0084): what the window keeps from a
//! reader without the right to operate, the disk keeps from them too. So do the
//! data directory and `backups\` for the configuration and its copies, which
//! name the operators and the accounts of the programs allowed to deliver
//! sensors (ADR-0265): the users' entry on the data directory applies to the
//! folder alone, so that `logs\` can be found in the Explorer, and a file made
//! in it takes nothing for them. A file made there while an earlier build let
//! users read keeps that until its folder is set again - at every start, by
//! `secure`, which hands the new list down onto what is already inside
//! (`hwcockpit_platform::folder`).
//!
//! A sub-folder that already existed and belonged to another account is not
//! trusted with its contents, nor written to - not even its access list
//! (`hwcockpit_platform::folder`): it is moved aside as
//! `<name>.untrusted-<time>-<hex>` for somebody to look at, and made afresh -
//! the last part one nobody can guess, so that a name taken beforehand cannot
//! refuse the move (ADR-0260). One that belongs to another account again once
//! it is made afresh - made by that account in the moment between - is not
//! secured, as the data directory would not be: see below for what follows.
//! Files directly in the data directory - the configuration - are judged one by
//! one before they are read (`settings.rs`).
//!
//! # The data directory itself (ADR-0221)
//!
//! Every user may create a folder in `%ProgramData%`, so where
//! `%ProgramData%\HardwareCockpit` does not exist yet, any account can make it - its
//! own, or a junction to a place of its choosing. It is **repaired** before anything
//! else: a junction or symbolic link is removed as the link it is
//! (`hwcockpit_platform::folder::remove_link`) and the folder made afresh; a folder
//! another account made is not adopted but moved aside whole, as
//! `HardwareCockpit.untrusted-<time>-<hex>`, and made afresh - and so is one whose
//! access list gives the service nothing, not even the right to read its owner
//! (ADR-0260): moving it takes only the leave to delete in `%ProgramData%`. A move
//! Windows refuses - a handle without delete sharing still open on it - is a failed
//! repair.
//!
//! **What a run that only reads believes** (ADR-0260): a file only where the
//! data directory and the sub-folder holding it are the service's as well
//! (`hwcockpit_platform::folder::owned_by_the_service`). A file keeps its owner
//! when it is moved, so its own owner says nothing about who put it into a
//! folder another account made; the stores take the defaults, list no saved
//! copy of the configuration and adopt no saved state there (`settings.rs`,
//! `restore.rs`, `places.rs`).
//!
//! **Where the data directory, `state` or `backups` cannot be made the
//! service's own, the run only reads**: [`Prepared::own`] is `None`, every
//! writer finds nowhere to write ([`own`]), and nothing is taken over
//! (`control::unarmed`). A failed `logs` or `audit` costs its file and nothing
//! more.
//!
//! # Where the writers write
//!
//! What preparing came to is kept for the rest of the process ([`keep`]), and
//! every writer takes its folder from there ([`own`], [`kept`]) - not from
//! `hwcockpit_platform::data_dir` again, which names the place whatever was
//! found there.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use hwcockpit_platform::PlatformError;
use hwcockpit_platform::folder::{Readers, Secured};

/// The service's sub-folders and who may read them. None is written by anybody
/// but the service and the administrators (ADR-0224); the copies of the
/// configuration in `backups` are theirs alone to read, as `state` is
/// (ADR-0265).
const FOLDERS: [(&str, Readers); 4] = [
    ("state", Readers::Nobody),
    ("backups", Readers::Nobody),
    ("logs", Readers::Users),
    ("audit", Readers::Nobody),
];

/// Who may read the data directory itself besides SYSTEM and the
/// administrators: every user may open it and list it, so that `logs` can be
/// found, and read nothing made in it - `config.json` and the copies of older
/// formats lie directly in it (ADR-0265).
const ROOT: Readers = Readers::Listing;

/// What preparing the data directory came to.
#[derive(Debug, Default, Clone)]
pub(crate) struct Prepared {
    /// The folders the service writes to, every one of them made its own -
    /// or `None`, and the run only reads (ADR-0221).
    pub(crate) own: Option<Own>,
    /// The folder the log may be written to, when it is safe to write there.
    pub(crate) logs: Option<PathBuf>,
    /// The folder the audit may be written to, when it is safe to write there
    /// (ADR-0084).
    pub(crate) audit: Option<PathBuf>,
    /// What was found or went wrong, in words for the log once there is one.
    pub(crate) findings: Vec<String>,
}

/// The folders a run writes to, all made the service's own (ADR-0221): the
/// data directory with the configuration, `state` with the saved hardware
/// state and the proofs, and `backups`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Own {
    /// The data directory, `config.json` directly in it.
    pub(crate) root: PathBuf,
    /// `state\`.
    pub(crate) state: PathBuf,
    /// `backups\`.
    pub(crate) backups: PathBuf,
}

/// What preparing came to, kept for the rest of the process.
static KEPT: OnceLock<Prepared> = OnceLock::new();

/// Keeps what preparing came to, once, for every writer to take its folder
/// from. A second call keeps the first and hands it back.
pub(crate) fn keep(prepared: Prepared) -> &'static Prepared {
    KEPT.get_or_init(|| prepared)
}

/// What preparing came to, or `None` where nothing was prepared - the
/// hardware report, which writes nothing here.
pub(crate) fn kept() -> Option<&'static Prepared> {
    KEPT.get()
}

/// The folders this process may write to, or `None`: the data directory was not
/// made the service's own, or nothing was prepared at all. A writer that finds
/// `None` has nowhere to write (ADR-0221).
pub(crate) fn own() -> Option<&'static Own> {
    kept().and_then(|prepared| prepared.own.as_ref())
}

/// Secures the data directory at its documented place.
pub(crate) fn prepare() -> Prepared {
    match hwcockpit_platform::data_dir() {
        Ok(root) => prepare_at(&root, hwcockpit_platform::folder::secure_directory, now()),
        Err(problem) => Prepared {
            findings: vec![format!(
                "the data directory is unknown: {problem}; this run only reads"
            )],
            ..Prepared::default()
        },
    }
}

/// Secures a data directory with the given means - the real one, or in tests
/// one that does not need elevation.
pub(crate) fn prepare_at(
    root: &Path,
    secure: impl Fn(&Path, Readers) -> Result<Secured, PlatformError>,
    now: u64,
) -> Prepared {
    let mut prepared = Prepared::default();
    if let Err(problem) = make_root(root, &secure, now, &mut prepared) {
        prepared.findings.push(format!(
            "{} could not be made the service's own ({problem}); other accounts may still \
             change it, so nothing is written there and nothing is taken over - this run only \
             reads",
            root.display()
        ));
        return prepared;
    }

    let (mut state, mut backups) = (None, None);
    for (name, readers) in FOLDERS {
        let path = root.join(name);
        let secured = match secure(&path, readers) {
            Ok(Secured::TakenOver) => move_aside(&path, &aside(&path, now), &mut prepared)
                .and_then(|()| made_afresh(&path, secure(&path, readers))),
            other => other.map(|_| ()),
        };
        match secured {
            Ok(()) => match name {
                "logs" => prepared.logs = Some(path),
                "audit" => prepared.audit = Some(path),
                "state" => state = Some(path),
                _ => backups = Some(path),
            },
            Err(problem) => prepared.findings.push(format!(
                "{} could not be secured: {problem}",
                path.display()
            )),
        }
    }

    match (state, backups) {
        (Some(state), Some(backups)) => {
            prepared.own = Some(Own {
                root: root.to_path_buf(),
                state,
                backups,
            });
        }
        _ => prepared.findings.push(format!(
            "a folder the service writes to under {} could not be made its own - nothing is \
             written there and nothing is taken over; this run only reads",
            root.display()
        )),
    }
    prepared
}

/// Makes the data directory itself the service's own, repairing what is in the
/// way (ADR-0221): a junction or a symbolic link is removed as the link it is
/// and the folder made afresh; a folder another account made is moved aside
/// whole - nothing set in it first - and made afresh.
///
/// Anything else that keeps it from being secured - a move Windows refuses,
/// and a folder that belongs to another account again once it is made
/// afresh - is a failed repair, handed back as the error.
fn make_root(
    root: &Path,
    secure: &impl Fn(&Path, Readers) -> Result<Secured, PlatformError>,
    now: u64,
    prepared: &mut Prepared,
) -> Result<(), PlatformError> {
    match secure(root, ROOT) {
        Ok(Secured::Created | Secured::Kept) => return Ok(()),
        // Not adopted: what that account put there, and a handle it may
        // still hold open on it, stay with the folder it made.
        Ok(Secured::TakenOver) => move_aside(root, &aside(root, now), prepared)?,
        Err(problem) => {
            if !hwcockpit_platform::folder::remove_link(root)? {
                return Err(problem);
            }
            prepared.findings.push(format!(
                "{} was a junction or a symbolic link; the link was removed - not what it \
                 pointed to - and the folder made afresh",
                root.display()
            ));
        }
    }
    made_afresh(root, secure(root, ROOT))
}

/// What making a folder afresh came to, once another account's was moved aside:
/// the service's own, or refused where it belongs to another account again -
/// made by that account in the moment between. Not secured then, and nothing
/// set in it: for the data directory, `state` and `backups` the run only reads;
/// for `logs` and `audit` there is no file.
fn made_afresh(path: &Path, secured: Result<Secured, PlatformError>) -> Result<(), PlatformError> {
    match secured? {
        Secured::Created | Secured::Kept => Ok(()),
        Secured::TakenOver => Err(PlatformError::Refused {
            path: path.display().to_string(),
            reason: "it belonged to another account again once it was made afresh",
        }),
    }
}

/// Where a folder another account made is moved to: beside it, as
/// `<name>.untrusted-<time>-<sixteen hex digits nobody can guess>` (ADR-0260).
/// The time alone could be guessed, and a name somebody took beforehand would
/// have refused the move.
fn aside(path: &Path, now: u64) -> PathBuf {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    path.with_file_name(format!("{name}.untrusted-{now}-{:016x}", unguessable()))
}

/// Sixty-four bits no other process can guess: the keys of a `RandomState`
/// come from the operating system's random source, and the clock is mixed in
/// so that two names made in one moment differ as well.
fn unguessable() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
    );
    hasher.finish()
}

/// Moves a folder another account made out of the way, for inspection.
///
/// Not emptied and not deleted: what somebody put there may be worth seeing,
/// and it can no longer do anything where it now lies - nothing reads it.
fn move_aside(from: &Path, to: &Path, prepared: &mut Prepared) -> Result<(), PlatformError> {
    std::fs::rename(from, to).map_err(|source| PlatformError::Call {
        call: "rename",
        source,
    })?;
    prepared.findings.push(format!(
        "{} belonged to another account; moved aside to {} and made afresh",
        from.display(),
        to.display()
    ));
    Ok(())
}

/// Seconds since the Unix epoch, for a name that sorts.
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Writes a file that is new - never through a name that is already there -
/// and does not return until the bytes are on the disk.
///
/// What is there is removed first, and the file is then created with
/// `create_new`, which fails rather than open an existing name. Removing a
/// hard link or a junction removes the name, not what it points to, so a
/// link planted under this name - before the folder was secured - can no
/// longer steer the write into some other file.
///
/// **`sync_all` at the end**. `write_all` only hands the bytes to the operating
/// system; the disk may have them minutes later, and a machine that loses power
/// in between comes up with a file that is empty or cut in half. For
/// `config.json` that is the whole configuration, because a file that cannot be
/// read is treated as unreadable and this run drives nothing (ADR-0008).
///
/// This is one half. The other is the rename that follows it, which has to
/// reach the disk too - `hwcockpit_platform::folder::replace_through`. A
/// flushed file under a name that never arrived is as lost as an arrived name
/// over content that never reached the disk.
pub(crate) fn write_fresh(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Scratch;

    /// Secures the way the service does, except for what a test without
    /// elevation needs (`secure_directory_for_tests`).
    fn secure(path: &Path, readers: Readers) -> Result<Secured, PlatformError> {
        hwcockpit_platform::folder::secure_directory_for_tests(path, readers)
    }

    /// Where `name` was moved aside to in `folder` at the second `now`, if it
    /// was: the name's last part is sixteen hex digits nobody can guess
    /// (ADR-0260).
    fn aside_of(folder: &Path, name: &str, now: u64) -> Option<PathBuf> {
        let prefix = format!("{name}.untrusted-{now}-");
        std::fs::read_dir(folder)
            .ok()?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .find(|path| {
                path.file_name()
                    .and_then(|found| found.to_str())
                    .and_then(|found| found.strip_prefix(&prefix))
                    .is_some_and(|last| {
                        last.len() == 16 && last.chars().all(|digit| digit.is_ascii_hexdigit())
                    })
            })
    }

    #[test]
    fn a_fresh_data_directory_is_made_with_its_folders_and_a_place_for_the_log() {
        let scratch = Scratch::new();
        let root = scratch.path().join("HardwareCockpit");

        let prepared = prepare_at(&root, secure, 1_000);

        assert!(prepared.findings.is_empty(), "{:?}", prepared.findings);
        assert_eq!(prepared.logs, Some(root.join("logs")));
        // And a place for the audit, apart from the log (ADR-0084).
        assert_eq!(prepared.audit, Some(root.join("audit")));
        for (name, _) in FOLDERS {
            assert!(root.join(name).is_dir(), "{name}");
        }
        // And the folders the writers take theirs from (ADR-0221).
        assert_eq!(
            prepared.own,
            Some(Own {
                root: root.clone(),
                state: root.join("state"),
                backups: root.join("backups"),
            })
        );
    }

    /// Secures as [`secure`] does, with the data directory as an earlier start
    /// of the service left it: made here, protected, before anything else -
    /// `secure` answers `Created` for it -, and the service's own from then on.
    /// Without elevation a folder that is there belongs to the test's own
    /// account, which `secure` takes for another account's and leaves alone;
    /// this one was made protected, and is answered as kept rather than
    /// judged again.
    fn with_our_root(root: &Path) -> impl Fn(&Path, Readers) -> Result<Secured, PlatformError> {
        assert_eq!(
            secure(root, ROOT).expect("made"),
            Secured::Created,
            "the data directory is made here, protected"
        );
        let root = root.to_path_buf();
        move |path: &Path, readers: Readers| {
            if path == root {
                return Ok(Secured::Kept);
            }
            secure(path, readers)
        }
    }

    /// Secures as `ours` does, but `name` is made again by another account
    /// whenever it is missing - before it is secured, and again in the moment
    /// after it was moved aside.
    fn made_again_by_another(
        name: &'static str,
        ours: impl Fn(&Path, Readers) -> Result<Secured, PlatformError>,
    ) -> impl Fn(&Path, Readers) -> Result<Secured, PlatformError> {
        move |path: &Path, readers: Readers| {
            if path.ends_with(name) && !path.exists() {
                std::fs::create_dir(path).expect("made the ordinary way");
            }
            ours(path, readers)
        }
    }

    /// `state` or `backups` that belongs to another account again once it was
    /// moved aside and made afresh is not secured: the run only reads, as with
    /// a data directory it could not secure (ADR-0221), and nothing is set in
    /// the folder that account made.
    #[test]
    fn a_state_or_backups_folder_made_again_by_another_account_leaves_the_run_reading() {
        // Elevated, what this test makes belongs to the administrators, and
        // there is no other account here to make it.
        if hwcockpit_platform::is_elevated().unwrap_or(false) {
            return;
        }
        for name in ["state", "backups"] {
            let scratch = Scratch::new();
            let root = scratch.path().join("HardwareCockpit");

            let prepared = prepare_at(
                &root,
                made_again_by_another(name, with_our_root(&root)),
                1_000,
            );

            assert_eq!(prepared.own, None, "{name}: {:?}", prepared.findings);
            assert_eq!(prepared.logs, Some(root.join("logs")), "{name}");
            assert!(
                aside_of(&root, name, 1_000).is_some_and(|aside| aside.is_dir()),
                "{name}: the first one moved aside"
            );
            for wanted in ["again once it was made afresh", "only reads"] {
                assert!(
                    prepared
                        .findings
                        .iter()
                        .any(|finding| finding.contains(wanted)),
                    "{name}: {:?}",
                    prepared.findings
                );
            }
            let access = hwcockpit_platform::folder::access_of(&root.join(name)).expect("readable");
            assert!(!access.starts_with("D:P"), "{name}: not set: {access}");
        }
    }

    /// `logs` or `audit` that belongs to another account again once it was
    /// moved aside and made afresh gets no file; the run goes on with
    /// everything else.
    #[test]
    fn a_log_or_audit_folder_made_again_by_another_account_gets_no_file() {
        // Elevated, what this test makes belongs to the administrators, and
        // there is no other account here to make it.
        if hwcockpit_platform::is_elevated().unwrap_or(false) {
            return;
        }
        for name in ["logs", "audit"] {
            let scratch = Scratch::new();
            let root = scratch.path().join("HardwareCockpit");

            let prepared = prepare_at(
                &root,
                made_again_by_another(name, with_our_root(&root)),
                1_000,
            );

            let (refused, other) = if name == "logs" {
                (&prepared.logs, &prepared.audit)
            } else {
                (&prepared.audit, &prepared.logs)
            };
            assert_eq!(*refused, None, "{name}: {:?}", prepared.findings);
            assert!(other.is_some(), "{name}: the other one is kept");
            assert!(prepared.own.is_some(), "{name}: {:?}", prepared.findings);
            assert!(
                prepared
                    .findings
                    .iter()
                    .any(|finding| finding.contains("again once it was made afresh")),
                "{name}: {:?}",
                prepared.findings
            );
        }
    }

    /// ADR-0221: a data directory that is a junction is replaced - the link
    /// removed, the folder made afresh - and nothing is written through it:
    /// what it pointed to is as it was.
    #[test]
    fn a_data_directory_that_is_a_junction_is_replaced_and_nothing_written_through_it() {
        let scratch = Scratch::new();
        let target = scratch.path().join("elsewhere");
        let root = scratch.path().join("HardwareCockpit");
        std::fs::create_dir(&target).expect("target");
        std::fs::write(target.join("precious"), b"somebody else's").expect("written");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&root)
            .arg(&target)
            .output()
            .expect("cmd runs");
        assert!(made.status.success(), "{made:?}");

        let prepared = prepare_at(&root, secure, 1_000);

        assert!(prepared.own.is_some(), "{:?}", prepared.findings);
        let listed: Vec<_> = std::fs::read_dir(&target)
            .expect("still there")
            .map(|entry| entry.expect("listed").file_name())
            .collect();
        assert_eq!(listed, ["precious"], "nothing was made where it pointed");
        assert!(
            prepared
                .findings
                .iter()
                .any(|finding| finding.contains("junction")),
            "{:?}",
            prepared.findings
        );
    }

    /// ADR-0221: a data directory another account made is not adopted - moved
    /// aside whole, with what is in it, and made afresh.
    #[test]
    fn a_data_directory_another_account_made_is_moved_aside_whole() {
        // Elevated, what this test makes belongs to the administrators, and
        // there is no other account here to make it.
        if hwcockpit_platform::is_elevated().unwrap_or(false) {
            return;
        }
        let scratch = Scratch::new();
        let root = scratch.path().join("HardwareCockpit");
        std::fs::create_dir_all(root.join("state")).expect("made the ordinary way");
        std::fs::write(root.join("state").join("restore.json"), b"planted").expect("planted");

        let prepared = prepare_at(&root, secure, 1_000);

        let aside = aside_of(scratch.path(), "HardwareCockpit", 1_000).expect("moved aside");
        assert!(
            aside.join("state").join("restore.json").is_file(),
            "{:?}",
            prepared.findings
        );
        assert!(!root.join("state").join("restore.json").exists());
        assert!(prepared.own.is_some(), "{:?}", prepared.findings);
    }

    /// ADR-0260: a name somebody took beforehand - the one the time alone would
    /// have given - does not refuse the move, and is left as it was.
    #[test]
    fn a_name_taken_beforehand_does_not_stop_the_move() {
        // Elevated, what this test makes belongs to the administrators, and
        // there is no other account here to make it.
        if hwcockpit_platform::is_elevated().unwrap_or(false) {
            return;
        }
        let scratch = Scratch::new();
        let root = scratch.path().join("HardwareCockpit");
        std::fs::create_dir(&root).expect("made the ordinary way");
        for taken in [
            "HardwareCockpit.untrusted-1000",
            "HardwareCockpit.untrusted-1000-0",
        ] {
            std::fs::create_dir(scratch.path().join(taken)).expect("taken beforehand");
        }

        let prepared = prepare_at(&root, secure, 1_000);

        assert!(prepared.own.is_some(), "{:?}", prepared.findings);
        assert!(
            aside_of(scratch.path(), "HardwareCockpit", 1_000).is_some(),
            "moved aside"
        );
        assert!(
            scratch
                .path()
                .join("HardwareCockpit.untrusted-1000")
                .is_dir()
        );
        assert!(
            scratch
                .path()
                .join("HardwareCockpit.untrusted-1000-0")
                .is_dir()
        );
    }

    /// ADR-0221: a move Windows refuses - a handle without delete sharing still
    /// open on the folder - is a failed repair, and the run only reads: nowhere
    /// to write, not even a log.
    #[test]
    fn a_data_directory_that_cannot_be_moved_aside_leaves_the_run_reading() {
        use std::os::windows::fs::OpenOptionsExt as _;

        // Elevated, what this test makes belongs to the administrators, and
        // there is no other account here to make it.
        if hwcockpit_platform::is_elevated().unwrap_or(false) {
            return;
        }
        let scratch = Scratch::new();
        let root = scratch.path().join("HardwareCockpit");
        std::fs::create_dir(&root).expect("made the ordinary way");
        // Reading and writing shared, deleting not; BACKUP_SEMANTICS opens a
        // folder at all.
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0x1 | 0x2)
            .custom_flags(0x0200_0000)
            .open(&root)
            .expect("a handle on the folder");

        let prepared = prepare_at(&root, secure, 1_000);
        drop(held);

        assert_eq!(prepared.own, None, "{:?}", prepared.findings);
        assert_eq!(prepared.logs, None);
        assert!(aside_of(scratch.path(), "HardwareCockpit", 1_000).is_none());
        assert!(
            prepared
                .findings
                .iter()
                .any(|finding| finding.contains("only reads")),
            "{:?}",
            prepared.findings
        );
    }

    /// ADR-0221: `state` that cannot be made the service's own leaves the run
    /// reading, and the log is still kept where it may be.
    #[test]
    fn a_state_folder_that_cannot_be_secured_leaves_the_run_reading_with_its_log() {
        let scratch = Scratch::new();
        let root = scratch.path().join("HardwareCockpit");
        let ours = with_our_root(&root);
        let refuse_state = |path: &Path, readers: Readers| {
            if path.ends_with("state") {
                return Err(PlatformError::Refused {
                    path: path.display().to_string(),
                    reason: "it is a junction or a symbolic link",
                });
            }
            ours(path, readers)
        };

        let prepared = prepare_at(&root, refuse_state, 1_000);

        assert_eq!(prepared.own, None);
        assert_eq!(prepared.logs, Some(root.join("logs")));
        assert!(
            prepared
                .findings
                .iter()
                .any(|finding| finding.contains("only reads")),
            "{:?}",
            prepared.findings
        );
    }

    /// The audit's folder is for SYSTEM and the administrators alone; the log's
    /// is for every user to read (ADR-0084).
    #[test]
    fn the_audit_is_kept_from_other_readers() {
        let scratch = Scratch::new();
        let root = scratch.path().join("HardwareCockpit");
        let asked = std::cell::RefCell::new(Vec::new());

        prepare_at(
            &root,
            |path: &Path, readers: Readers| {
                asked.borrow_mut().push((
                    path.file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or_default()
                        .to_owned(),
                    readers,
                ));
                secure(path, readers)
            },
            1_000,
        );

        let asked = asked.into_inner();
        assert!(
            asked.contains(&("audit".to_owned(), Readers::Nobody)),
            "{asked:?}"
        );
        assert!(
            asked.contains(&("logs".to_owned(), Readers::Users)),
            "{asked:?}"
        );
    }

    /// ADR-0265: the configuration and its copies are for SYSTEM and the
    /// administrators alone - the data directory hands the users nothing
    /// down, and `backups` is theirs as `state` is - while the log stays
    /// every user's to read, in a data directory every user may list. The
    /// files written the way the service writes them: `config.json` and its
    /// copy by `Store::save`, the copy of an older format by `write_fresh`,
    /// as `Store::keep_format` does.
    #[test]
    fn the_configuration_and_its_copies_are_kept_from_other_readers_and_the_log_is_not() {
        use hwcockpit_platform::folder::access_of;

        let scratch = Scratch::new();
        let root = scratch.path().join("HardwareCockpit");
        let asked = std::cell::RefCell::new(Vec::new());

        let prepared = prepare_at(
            &root,
            |path: &Path, readers: Readers| {
                asked.borrow_mut().push((
                    path.file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or_default()
                        .to_owned(),
                    readers,
                ));
                secure(path, readers)
            },
            1_000,
        );

        assert!(prepared.own.is_some(), "{:?}", prepared.findings);
        let asked = asked.into_inner();
        for (name, readers) in [
            ("HardwareCockpit", Readers::Listing),
            ("backups", Readers::Nobody),
            ("logs", Readers::Users),
        ] {
            assert!(
                asked.contains(&(name.to_owned(), readers)),
                "{name}: {asked:?}"
            );
        }
        let own = access_of(&root).expect("readable");
        assert!(own.contains("(A;;0x1200a9;;;BU)"), "listed by users: {own}");

        let store = crate::settings::Store::at(&root);
        store
            .save(&hwcockpit_config::Config::default())
            .expect("written");
        store
            .save(&hwcockpit_config::Config::default())
            .expect("written again, with a copy of the first");
        write_fresh(&root.join("config.v1.json"), b"{}").expect("written");
        let log = root.join("logs").join("hwcockpitd.2026-11-16.log");
        std::fs::write(&log, b"a line").expect("written");

        let copies: Vec<PathBuf> = std::fs::read_dir(root.join("backups"))
            .expect("listed")
            .map(|entry| entry.expect("listed").path())
            .collect();
        assert_eq!(copies.len(), 1, "{copies:?}");
        for file in [root.join("config.json"), root.join("config.v1.json")]
            .iter()
            .chain(&copies)
        {
            let access = access_of(file).expect("readable");
            assert!(!access.contains(";;;BU)"), "{}: {access}", file.display());
            assert!(
                access.contains(";;;SY)") && access.contains(";;;BA)"),
                "{}: {access}",
                file.display()
            );
        }
        let access = access_of(&log).expect("readable");
        assert!(access.contains(";;;BU)"), "the log: {access}");
    }

    /// A folder somebody else made before the service does not keep what they
    /// put in it: it is moved aside, and the service gets a clean one.
    #[test]
    fn a_folder_another_account_made_is_moved_aside_with_what_is_in_it() {
        // Elevated, what this test makes belongs to the administrators, and
        // there is no other account here to make it.
        if hwcockpit_platform::is_elevated().unwrap_or(false) {
            return;
        }
        let scratch = Scratch::new();
        let root = scratch.path().join("HardwareCockpit");
        let ours = with_our_root(&root);
        std::fs::create_dir(root.join("logs")).expect("made the ordinary way");
        std::fs::write(
            root.join("logs").join("hwcockpitd.2030-01-01.log"),
            b"planted",
        )
        .expect("planted");

        let prepared = prepare_at(&root, ours, 1_000);

        let aside = aside_of(&root, "logs", 1_000).expect("moved aside");
        assert!(
            aside.join("hwcockpitd.2030-01-01.log").is_file(),
            "{:?}",
            prepared.findings
        );
        assert_eq!(
            std::fs::read_dir(root.join("logs"))
                .expect("made afresh")
                .count(),
            0
        );
        assert_eq!(prepared.logs, Some(root.join("logs")));
        assert!(
            prepared
                .findings
                .iter()
                .any(|finding| finding.contains("moved aside")),
            "{:?}",
            prepared.findings
        );
    }

    /// Without the right to secure it, nothing is written to a log file.
    #[test]
    fn a_data_directory_that_cannot_be_secured_gets_no_log() {
        let scratch = Scratch::new();
        let root = scratch.path().join("HardwareCockpit");
        let refuse = |_: &Path, _: Readers| -> Result<Secured, PlatformError> {
            Err(PlatformError::Call {
                call: "SetSecurityInfo",
                source: std::io::Error::from(std::io::ErrorKind::PermissionDenied),
            })
        };

        let prepared = prepare_at(&root, refuse, 1_000);

        assert_eq!(prepared.logs, None);
        assert_eq!(prepared.own, None, "and nowhere to write (ADR-0221)");
        assert_eq!(prepared.findings.len(), 1, "{:?}", prepared.findings);
    }

    /// The attack this is for: a link planted under the name of a temporary
    /// file. The write replaces the name and leaves the file it pointed to
    /// untouched.
    #[test]
    fn a_planted_hard_link_does_not_steer_the_write() {
        let scratch = Scratch::new();
        let precious = scratch.path().join("precious");
        let temporary = scratch.path().join("config.json.new");
        std::fs::write(&precious, b"somebody else's").expect("written");
        std::fs::hard_link(&precious, &temporary).expect("linked");

        write_fresh(&temporary, b"{}").expect("written fresh");

        assert_eq!(
            std::fs::read(&precious).expect("still there"),
            b"somebody else's"
        );
        assert_eq!(std::fs::read(&temporary).expect("written"), b"{}");
    }
}
