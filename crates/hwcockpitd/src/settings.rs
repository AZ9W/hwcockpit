// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The configuration file, and the one copy the service runs from.
//!
//! `config.json` under the data directory, written atomically, with a backup
//! of what was there before (ADR-0008, `data-model.md`, section 7). Two
//! things live here: [`Store`], which is the file, and [`Settings`], which is
//! the configuration the loop and the protocol share.
//!
//! # Why the revision is set here and nowhere else
//!
//! Two clients may edit the same configuration - the window and the command
//! line, or two windows. Each sends the revision it started from; this module
//! compares it with the one in force and refuses a change built on an older
//! one (`ipc.md`, `conflict`). The number a client sends inside the document
//! itself is ignored, because a client that could choose its own revision
//! could also overwrite somebody quietly.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use hwcockpit_config::{Config, Issue};

/// Largest configuration this reads, in bytes.
///
/// A hundred curves with thirty points each are a few tens of kilobytes. The
/// limit is there so a damaged or hostile file cannot be read into memory
/// unbounded (`security-model.md`, 3.1).
const SIZE_LIMIT: u64 = 1024 * 1024;

/// How many backups are kept.
///
/// Enough to get back past a bad afternoon, few enough that the directory
/// stays readable. Older ones are removed as new ones appear.
const KEEP_BACKUPS: usize = 10;

/// Why reading or writing the configuration failed.
#[derive(Debug, thiserror::Error)]
pub(crate) enum StoreError {
    /// The directory could not be determined.
    #[error("the data directory is unavailable: {0}")]
    Location(#[from] hwcockpit_platform::PlatformError),
    /// A file operation failed.
    #[error("{path}: {source}")]
    File {
        /// The file involved.
        path: String,
        /// What the operating system said.
        #[source]
        source: std::io::Error,
    },
    /// The file is larger than [`SIZE_LIMIT`].
    #[error("{path} holds {size} bytes, more than the {SIZE_LIMIT} this reads")]
    TooLarge {
        /// The file involved.
        path: String,
        /// Its size.
        size: u64,
    },
    /// The file may not be believed: it is a link, belongs to an account
    /// that is neither this service nor the administrators, or lies, in a
    /// run that only reads, in a folder that is not the service's own
    /// (ADR-0260).
    #[error("{path} is not trusted: {why}")]
    Untrusted {
        /// The file involved.
        path: String,
        /// Why not.
        why: String,
    },
    /// The file is not one this build can read, or holds something unusable.
    #[error("{path} cannot be used: {source}")]
    Unusable {
        /// The file involved.
        path: String,
        /// What is wrong with it.
        #[source]
        source: hwcockpit_config::ConfigError,
    },
    /// The data directory was not made the service's own, so nothing is
    /// written there (ADR-0221).
    #[error("{path} is not written: the data directory could not be made the service's own")]
    Unsecured {
        /// The file involved.
        path: String,
    },
}

impl StoreError {
    /// What went wrong, for a client: the same words without the file's path.
    ///
    /// A path names the account's folders and the service's own layout, and
    /// a service that hands out its file paths hands out more than it was
    /// asked for (`security-model.md`, 3.1). Which file it was is clear
    /// from the request; the log keeps the path.
    pub(crate) fn without_path(&self) -> String {
        match self {
            Self::Location(_) => "the data directory is unavailable".to_owned(),
            Self::File { source, .. } => source.to_string(),
            Self::TooLarge { size, .. } => {
                format!("the file holds {size} bytes, more than the {SIZE_LIMIT} this reads")
            }
            Self::Untrusted { why, .. } => format!("the file is not trusted: {why}"),
            Self::Unusable { source, .. } => format!("the file cannot be used: {source}"),
            Self::Unsecured { .. } => {
                "the data directory could not be made the service's own, so nothing is written \
                 there"
                    .to_owned()
            }
        }
    }
}

/// Why a change was not stored.
#[derive(Debug, thiserror::Error)]
pub(crate) enum PutError {
    /// Somebody else changed the configuration first (`ipc.md`, `conflict`).
    #[error("the configuration has moved on to revision {current}")]
    Conflict {
        /// The revision in force now.
        current: u64,
    },
    /// The configuration is well formed but unusable.
    #[error("the configuration is invalid")]
    Invalid {
        /// Everything wrong with it, for `data.issues`.
        issues: Vec<Issue>,
    },
    /// It would be stored, but somebody has to look first (ADR-0039).
    ///
    /// Nothing about it is malformed: it says something that is almost
    /// certainly not meant - a curve that turns a fan down as the machine
    /// gets hotter. The caller shows the warnings to whoever is there and
    /// asks again with `accept_warnings`.
    #[error("the configuration was not stored until its warnings are accepted")]
    Warned {
        /// The warnings that are asked about, for `data.issues` - and only
        /// those: the ones the document brings, or all it carries where the
        /// whole of it is asked about (ADR-0146,
        /// [`Writable::asked_of_the_whole`]).
        issues: Vec<Issue>,
    },
    /// It could not be written.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The file on disk could not be read, so nothing is written over it.
    #[error(transparent)]
    Sealed(#[from] Sealed),
}

/// The configuration file is there and cannot be read, so it is left alone.
///
/// Not a failure of the write: the write never happened. `config.json` holds
/// something this build cannot use, and the one thing that must not follow is
/// overwriting it with defaults - which is exactly what used to happen, two
/// files further on and without anybody noticing (ADR-0062).
///
/// The way out is a person: repair the file or put a backup from
/// `backups\config-<seconds>.json` in its place, then `config.reload`.
#[derive(Debug, Clone, thiserror::Error)]
#[error("the configuration file cannot be read, so it is left as it is: {why}")]
pub(crate) struct Sealed {
    /// What was wrong with it when it was read, without its path
    /// ([`StoreError::without_path`]): clients are told this.
    pub(crate) why: String,
    /// Where the file was written by a newer version, in a format this build
    /// does not know (ADR-0231): nothing is damaged, and the way back is the
    /// copy kept before that version moved the format on.
    pub(crate) too_new: Option<Newer>,
}

/// A configuration of a newer format than this build reads (ADR-0231).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Newer {
    /// The format the file is in.
    pub(crate) found: u32,
    /// The newest format this build reads.
    pub(crate) known: u32,
}

impl Sealed {
    /// The seal of a file that could not be used, for that reason.
    pub(crate) fn of(problem: &StoreError) -> Self {
        let too_new = match problem {
            StoreError::Unusable {
                source: hwcockpit_config::ConfigError::TooNew { found, supported },
                ..
            } => Some(Newer {
                found: *found,
                known: *supported,
            }),
            _ => None,
        };
        Self {
            why: problem.without_path(),
            too_new,
        }
    }

    /// The language-neutral code `system.status` says it with
    /// (`config_sealed`): `too_new` for a file of a newer format (ADR-0231),
    /// `unreadable` for every other (ADR-0062).
    pub(crate) fn code(&self) -> &'static str {
        if self.too_new.is_some() {
            "too_new"
        } else {
            "unreadable"
        }
    }
}

/// One backup on disk, as a client should see it (ADR-0069).
///
/// No path: the client needs to tell the copies apart and to name the one it
/// wants, and a second is enough for both (`security-model.md`, 3.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Backup {
    /// When it was taken, in Unix seconds. Also the identifier.
    pub(crate) taken: u64,
    /// The revision it holds, where it could be read.
    ///
    /// `None` means this copy is damaged too. It is still listed, because a
    /// gap in a list of afternoons is worse than a copy marked unusable - but
    /// it is not offered.
    pub(crate) revision: Option<u64>,
    /// How many curves it holds, so two copies can be told apart at a glance.
    pub(crate) curves: Option<usize>,
    /// And how many profiles.
    pub(crate) profiles: Option<usize>,
    /// The format of the file, where it is the copy kept before a newer
    /// version moved the format on, `config.v<N>.json` (ADR-0231); `None`
    /// for the copies every change keeps.
    pub(crate) format: Option<u32>,
}

/// The format a kept copy's file name says it holds.
///
/// `config.v<N>.json` and nothing else (ADR-0231), as [`backup_seconds`]
/// takes only the names this service writes.
fn format_of(path: &Path) -> Option<u32> {
    let name = path.file_name()?.to_str()?;
    let rest = name.strip_prefix("config.v")?;
    rest.strip_suffix(".json")?.parse().ok()
}

/// The moment a backup file name says it was taken.
///
/// `config-<seconds>.json` and nothing else - a file somebody dropped into the
/// directory by hand is not a backup this service wrote and is left alone.
fn backup_seconds(path: &Path) -> Option<u64> {
    let name = path.file_name()?.to_str()?;
    let rest = name.strip_prefix("config-")?;
    rest.strip_suffix(".json")?.parse().ok()
}

/// Where a backup taken at the second `taken` stands among the others at
/// the second `now`, the oldest first: by its second, except that one taken
/// at a later second than `now` - while the clock was ahead - is older than
/// every other (decided on 2026-11-14). After
/// the clock is put right, the copies taken since are the newest: they are
/// the ones kept, and offered first, rather than the ones dated ahead.
fn age_order(taken: u64, now: u64) -> (bool, u64) {
    (taken <= now, taken)
}

/// Reads a file of the store, if it may be believed and is not too large.
///
/// `Ok(None)` is no such file. Judged and read through one handle: judging by
/// one and reading by the path again left a moment in which the file could be
/// swapped for another, and the other one was what got read. The configuration
/// and every backup go through here - a backup is put back in its place, so it
/// is believed no more readily than the file itself.
fn read_judged(path: &Path) -> Result<Option<String>, StoreError> {
    let shown = || path.display().to_string();
    let file = match hwcockpit_platform::folder::open_trusted(path) {
        Ok(hwcockpit_platform::folder::Opened::Trusted(file)) => file,
        Ok(hwcockpit_platform::folder::Opened::Missing) => return Ok(None),
        Ok(hwcockpit_platform::folder::Opened::Untrusted(why)) => {
            return Err(StoreError::Untrusted {
                path: shown(),
                why: why.to_string(),
            });
        }
        Err(problem) => {
            return Err(StoreError::Untrusted {
                path: shown(),
                why: format!("it cannot be checked: {problem}"),
            });
        }
    };

    let size = file
        .metadata()
        .map_err(|source| StoreError::File {
            path: shown(),
            source,
        })?
        .len();
    if size > SIZE_LIMIT {
        return Err(StoreError::TooLarge {
            path: shown(),
            size,
        });
    }
    // No further than the limit, should the file grow meanwhile: what is cut
    // off then does not parse, and is refused as any damaged file is.
    let mut text = String::new();
    std::io::Read::read_to_string(&mut std::io::Read::take(&file, SIZE_LIMIT), &mut text).map_err(
        |source| StoreError::File {
            path: shown(),
            source,
        },
    )?;
    Ok(Some(text))
}

/// What a read found.
#[derive(Debug)]
pub(crate) enum Loaded {
    /// A stored configuration.
    Stored(Config),
    /// A stored configuration from before curves belonged to a profile,
    /// converted as it was read (ADR-0193) and not yet written back. The start
    /// writes it back once (`convert_back` in `main.rs`); `config.reload`
    /// stores it as it stores any file it reads.
    Converted(Config, hwcockpit_config::Conversion),
    /// No file yet. A machine nobody has configured regulates nothing.
    Fresh(Config),
}

/// The one line that says a file from before ADR-0193 - or one that still
/// held an output by hand, `Mode::Manual` - was converted and stored as
/// `revision`, with what the conversion did.
pub(crate) fn say_converted(conversion: &hwcockpit_config::Conversion, revision: u64) {
    tracing::info!(
        revision,
        copied = conversion.copied,
        unused = conversion.unused,
        fixed = conversion.fixed,
        shortened = conversion.shortened,
        "the configuration was converted: every curve now belongs to a profile, and a fixed duty is a curve (ADR-0193)"
    );
}

/// The configuration file and its backups.
#[derive(Debug, Clone)]
pub(crate) struct Store {
    path: PathBuf,
    backups: PathBuf,
    /// Whether the folders are the service's own and may be written to
    /// (ADR-0221). A store that may not refuses every save.
    writable: bool,
    /// Whether a file found in the data directory may be believed at all - the
    /// configuration, and the copies of older formats beside it: always in a
    /// store that may write, and in one that only reads where the data
    /// directory is the service's as well (ADR-0260). A store that may not
    /// believes nothing and loads the defaults.
    believed: bool,
    /// Whether a copy in `backups\` may be believed: where the data
    /// directory may, and `backups\` is the service's as well (ADR-0260). A
    /// store whose copies may not be believed lists none of them and puts
    /// none back.
    copies_believed: bool,
}

impl Store {
    /// The store at the documented place, `config.json` under the data
    /// directory (ADR-0008) - in the folders preparing made the service's own
    /// (`folders::own`, ADR-0221).
    ///
    /// Where there are none, a store that only reads: nothing is written - not
    /// the file, not a backup -, and the configuration is loaded only where the
    /// data directory is the service's as well (ADR-0260) and the file passes
    /// the check of its owner (`read_judged`). In a data directory another
    /// account made, the defaults: a file keeps its owner when it is moved, so
    /// a file there the administrators own says nothing about who put it there.
    /// The same holds for the hardware report, which prepares nothing.
    ///
    /// The saved copies by the same rule (ADR-0260): those in `backups\` only
    /// where that folder is the service's as well, the copies of older formats
    /// beside the configuration where the data directory is. Elsewhere none is
    /// listed or put back: what `config.backups` counts of a copy would be
    /// taken from a file another account may have placed.
    pub(crate) fn open() -> Result<Self, StoreError> {
        if let Some(own) = crate::folders::own() {
            return Ok(Self {
                path: own.root.join("config.json"),
                backups: own.backups.clone(),
                writable: true,
                believed: true,
                copies_believed: true,
            });
        }
        let root = hwcockpit_platform::data_dir()?;
        let reading = Self::reading(&root);
        let believed = hwcockpit_platform::folder::owned_by_the_service(&root);
        let copies_believed =
            believed && hwcockpit_platform::folder::owned_by_the_service(&reading.backups);
        Ok(Self {
            believed,
            copies_believed,
            ..reading
        })
    }

    /// A store under a given directory, which is what tests use.
    pub(crate) fn at(root: &Path) -> Self {
        Self {
            path: root.join("config.json"),
            backups: root.join("backups"),
            writable: true,
            believed: true,
            copies_believed: true,
        }
    }

    /// The same store, believing nothing it finds: a store that only reads, in
    /// a data directory that is not the service's (ADR-0260).
    #[cfg(test)]
    pub(crate) fn unbelieved(root: &Path) -> Self {
        Self {
            believed: false,
            copies_believed: false,
            ..Self::reading(root)
        }
    }

    /// A store under a given directory that only reads (ADR-0221).
    pub(crate) fn reading(root: &Path) -> Self {
        Self {
            writable: false,
            ..Self::at(root)
        }
    }

    /// Where the file is.
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// Reads the configuration.
    ///
    /// A missing file is not a failure - it is a machine that has not been
    /// configured yet, and the answer is the default. A file that is there and
    /// cannot be read is a failure, and deliberately so: overwriting somebody's
    /// settings because a byte went wrong would be the worst of the options
    /// (ADR-0008).
    pub(crate) fn load(&self) -> Result<Loaded, StoreError> {
        self.load_moving().map(|(loaded, _)| loaded)
    }

    /// [`Store::load`], handing over the places of the devices a file from
    /// before ADR-0228 held (`hwcockpit_config::Opened::places`): the start
    /// moves them to `state\places.json` and writes the file back without
    /// them.
    ///
    /// A file of an older format than this build writes is kept as it was,
    /// `config.v<N>.json` beside it, before anything is written over it in
    /// the new format (ADR-0231, ADR-0008): the way back for the version
    /// that wrote it, which cannot read the new one. Kept where the store
    /// may write; a copy that cannot be written is said and does not stop
    /// the start - the file itself is not touched until the next save.
    pub(crate) fn load_moving(
        &self,
    ) -> Result<(Loaded, Option<hwcockpit_config::Places>), StoreError> {
        // Not even looked at in a data directory that is not the service's
        // (ADR-0260): what it names - who may operate, what is read - is not
        // taken from a folder another account made. Left where it is, and said.
        if !self.believed {
            if std::fs::symlink_metadata(&self.path).is_ok() {
                tracing::warn!(
                    path = %self.display(),
                    "the configuration is left unread: the data directory is not the service's own, so a file in it is not believed - this run goes by the defaults"
                );
            }
            return Ok((Loaded::Fresh(Config::default()), None));
        }

        // Judged before it is read. A configuration another account put here
        // before the folder was secured decides what every fan does; it is
        // treated like a damaged file - kept for somebody to look at, and not
        // followed (`folders.rs`).
        let Some(text) = read_judged(&self.path)? else {
            return Ok((Loaded::Fresh(Config::default()), None));
        };

        let opened = hwcockpit_config::open_json(&text).map_err(|source| StoreError::Unusable {
            path: self.display(),
            source,
        })?;
        if let Some(format) = opened.migrated_from
            && let Err(problem) = self.keep_format(format, text.as_bytes())
        {
            tracing::warn!(
                format,
                problem = %problem,
                "the configuration of the older format could not be kept before it is migrated"
            );
        }
        let loaded = match opened.converted {
            Some(conversion) => Loaded::Converted(opened.config, conversion),
            None => Loaded::Stored(opened.config),
        };
        Ok((loaded, opened.places))
    }

    /// Where the copy of a file of format `format` is kept (ADR-0231).
    fn format_path(&self, format: u32) -> PathBuf {
        self.path.with_file_name(format!("config.v{format}.json"))
    }

    /// Keeps a file of an older format as `config.v<format>.json`, in place of
    /// an earlier copy of the same format: the newest file of each format is
    /// the one kept (ADR-0231). Never pruned - the copies of every change
    /// ([`Store::prune`]) are counted by another name.
    fn keep_format(&self, format: u32, bytes: &[u8]) -> Result<(), StoreError> {
        if !self.writable {
            return Err(StoreError::Unsecured {
                path: self.display(),
            });
        }
        let kept = self.format_path(format);
        let temporary = kept.with_extension("json.new");
        crate::folders::write_fresh(&temporary, bytes).map_err(|source| StoreError::File {
            path: temporary.display().to_string(),
            source,
        })?;
        hwcockpit_platform::folder::replace_through(&temporary, &kept).map_err(|error| {
            StoreError::File {
                path: kept.display().to_string(),
                source: std::io::Error::other(error),
            }
        })
    }

    /// The copies kept before a newer version moved the format on, one per
    /// format, as [`Backup`]s with their format (ADR-0231). `taken` is when
    /// the copy was written.
    ///
    /// None in a data directory whose files are not believed (ADR-0260):
    /// they lie beside the configuration, which is left unread there, and
    /// are not looked at either.
    fn kept_formats(&self) -> Vec<Backup> {
        if !self.believed {
            return Vec::new();
        }
        let Some(folder) = self.path.parent() else {
            return Vec::new();
        };
        let Ok(entries) = std::fs::read_dir(folder) else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                let format = format_of(&path)?;
                let taken = entry
                    .metadata()
                    .and_then(|metadata| metadata.modified())
                    .ok()
                    .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |since| since.as_secs());
                Some(Backup {
                    format: Some(format),
                    ..Self::look_at_backup(&path, taken)
                })
            })
            .collect()
    }

    /// Writes the configuration, keeping what was there.
    ///
    /// The backup is taken first. If it cannot be taken the write does not
    /// happen either: a change that loses the only copy of the previous state
    /// is not a change anybody asked for.
    pub(crate) fn save(&self, config: &Config) -> Result<(), StoreError> {
        if !self.writable {
            return Err(StoreError::Unsecured {
                path: self.display(),
            });
        }
        let text = hwcockpit_config::to_json(config).map_err(|source| StoreError::Unusable {
            path: self.display(),
            source,
        })?;

        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| StoreError::File {
                path: parent.display().to_string(),
                source,
            })?;
        }
        self.keep_a_copy()?;

        // Written beside the file and renamed over it, as everything this
        // service writes is: a power cut halfway through a direct write leaves
        // a half configuration, which reads as a valid one that is missing
        // curves.
        //
        // Both steps wait for the disk. `write_fresh` flushes the content,
        // `replace_through` does not return until the swapped name is on the
        // disk as well. Without the second, a power cut can leave the name
        // pointing at nothing - and an unreadable configuration means this run
        // drives nothing at all (ADR-0008).
        let temporary = self.path.with_extension("json.new");
        crate::folders::write_fresh(&temporary, text.as_bytes()).map_err(|source| {
            StoreError::File {
                path: temporary.display().to_string(),
                source,
            }
        })?;
        hwcockpit_platform::folder::replace_through(&temporary, &self.path).map_err(|error| {
            StoreError::File {
                path: self.display(),
                source: std::io::Error::other(error),
            }
        })
    }

    /// Copies the current file into `backups\config-<seconds>.json`.
    ///
    /// Named by the second rather than by a readable date: the service has no
    /// date formatting and does not need one for a file name that is only ever
    /// sorted, and the second is the backup's identifier in the protocol.
    fn keep_a_copy(&self) -> Result<(), StoreError> {
        let when = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        self.keep_a_copy_at(when)
    }

    /// [`Self::keep_a_copy`], taken at `when`.
    ///
    /// Two saves inside one second land on the same name, and **the first copy
    /// stays**. It holds what was there before the first save - the state
    /// somebody may want back - and the second would hold what existed for less
    /// than a second in between. The second one used to win, which threw away
    /// the one worth keeping.
    fn keep_a_copy_at(&self, when: u64) -> Result<(), StoreError> {
        if !self.path.exists() {
            return Ok(());
        }
        std::fs::create_dir_all(&self.backups).map_err(|source| StoreError::File {
            path: self.backups.display().to_string(),
            source,
        })?;

        let copy = self.backups.join(format!("config-{when}.json"));
        if copy.exists() {
            return Ok(());
        }
        // Read and written fresh rather than copied: a copy opens the target
        // name as it finds it (`folders::write_fresh`).
        let current = std::fs::read(&self.path).map_err(|source| StoreError::File {
            path: self.display(),
            source,
        })?;
        crate::folders::write_fresh(&copy, &current).map_err(|source| StoreError::File {
            path: copy.display().to_string(),
            source,
        })?;

        self.prune(&copy);
        Ok(())
    }

    /// Every backup on disk, newest first (ADR-0069) - one dated ahead of
    /// the clock last ([`age_order`]).
    ///
    /// Each is read and checked, because the one thing this list must not do
    /// is offer a way out that leads to another unreadable file. What cannot
    /// be used is still listed - somebody looking for an afternoon they lost
    /// is better served by "this one is damaged" than by a gap.
    ///
    /// A copy in a folder whose files are not believed is not listed at all
    /// (ADR-0260): not damaged, but unread, as the configuration beside it
    /// is - its revision and its counts would be whatever another account
    /// wrote into it.
    pub(crate) fn backups(&self) -> Vec<Backup> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        self.backups_at(now)
    }

    /// [`Self::backups`], at the second `now`.
    fn backups_at(&self, now: u64) -> Vec<Backup> {
        let mut found: Vec<Backup> = if self.copies_believed {
            std::fs::read_dir(&self.backups)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|entry| {
                    let path = entry.path();
                    let taken = backup_seconds(&path)?;
                    Some(Self::look_at_backup(&path, taken))
                })
                .collect()
        } else {
            // Not even looked at (ADR-0260), and said where there is a
            // folder to leave unread.
            if std::fs::symlink_metadata(&self.backups).is_ok() {
                tracing::warn!(
                    folder = %self.backups.display(),
                    "the saved copies are left unread: their folder is not the service's own, so a file in it is not believed - none is listed"
                );
            }
            Vec::new()
        };
        // With the copies of older formats (ADR-0231): the way back for a
        // version that cannot read the newer one, offered as a backup is.
        found.extend(self.kept_formats());
        // Newest first: the one somebody wants is almost always the last one
        // before things went wrong. One dated ahead is not that one, however
        // late its second (decided on 2026-11-14): it goes last.
        found.sort_by_key(|copy| std::cmp::Reverse(age_order(copy.taken, now)));
        found
    }

    /// The newest kept copy of a format this build reads, offered where a
    /// newer version's file seals the configuration (ADR-0231): when it was
    /// written, and its format. `None` where there is none, or none this
    /// build could put back - and in a data directory whose files are not
    /// believed, where none is looked at ([`Store::kept_formats`]).
    pub(crate) fn way_back(&self) -> Option<(u64, u32)> {
        self.kept_formats()
            .into_iter()
            .filter(|copy| copy.revision.is_some())
            .filter_map(|copy| Some((copy.taken, copy.format?)))
            .filter(|(_, format)| *format <= hwcockpit_config::CURRENT_SCHEMA_VERSION)
            .max_by_key(|(_, format)| *format)
    }

    /// Reads one backup far enough to say whether it could be put back.
    fn look_at_backup(path: &Path, taken: u64) -> Backup {
        let read = read_judged(path)
            .ok()
            .flatten()
            .and_then(|text| hwcockpit_config::from_json(&text).ok());
        match read {
            Some(config) => Backup {
                taken,
                revision: Some(config.revision),
                curves: Some(config.curves.len()),
                profiles: Some(config.profiles.len()),
                format: None,
            },
            None => Backup {
                taken,
                revision: None,
                curves: None,
                profiles: None,
                format: None,
            },
        }
    }

    /// Reads one backup, ready to be put in place of the current file.
    ///
    /// Reading only: what follows goes through [`Writable::put`] like every
    /// other change, so a backup that no longer validates is refused there and
    /// not written.
    ///
    /// With a `format`, the copy kept before a newer version moved the format
    /// on, `config.v<format>.json` (ADR-0231); `taken` is not asked then,
    /// there being one copy per format.
    ///
    /// A copy in a folder whose files are not believed is refused as
    /// [`StoreError::Untrusted`] without being opened (ADR-0260) - as a copy
    /// that is a link is: it is not offered by [`Store::backups`] either.
    pub(crate) fn read_backup(
        &self,
        taken: u64,
        format: Option<u32>,
    ) -> Result<Config, StoreError> {
        let (path, believed) = match format {
            Some(format) => (self.format_path(format), self.believed),
            None => (
                self.backups.join(format!("config-{taken}.json")),
                self.copies_believed,
            ),
        };
        if !believed {
            return Err(StoreError::Untrusted {
                path: path.display().to_string(),
                why: "it lies in a folder that is not the service's own".to_owned(),
            });
        }
        let text = read_judged(&path)?.ok_or_else(|| StoreError::File {
            path: path.display().to_string(),
            source: std::io::Error::from(std::io::ErrorKind::NotFound),
        })?;
        hwcockpit_config::from_json(&text).map_err(|source| StoreError::Unusable {
            path: path.display().to_string(),
            source,
        })
    }

    /// Moves the current file out of the way instead of overwriting it.
    ///
    /// For the moment a backup takes its place (ADR-0069). The file that could
    /// not be read is the only record of what went wrong, and a way out that
    /// destroyed it would trade one loss for another. Named and bounded the
    /// way `restore.rs` names a state file from another boot, and for the same
    /// reasons: no date formatting in the service, and a name that is taken is
    /// not overwritten.
    ///
    /// Refused where the store may not write (ADR-0221), as [`Store::save`]
    /// is: a rename is a write, and so is the pruning after it. A restore in
    /// a run that only reads used to move the file aside, find the save
    /// refused, and move it back - a rename there and back, and the oldest
    /// file set aside before removed, in a directory nothing may be written
    /// to.
    ///
    /// `Ok(None)` means there was nothing to move.
    pub(crate) fn set_aside(&self) -> Result<Option<PathBuf>, StoreError> {
        if !self.writable {
            return Err(StoreError::Unsecured {
                path: self.display(),
            });
        }
        if !self.path.exists() {
            return Ok(None);
        }
        let when = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let named = |suffix: &str| -> PathBuf {
            let mut name = self.path.clone().into_os_string();
            name.push(suffix);
            PathBuf::from(name)
        };

        let mut aside = named(&format!(".broken-{when}"));
        for attempt in 1..100u32 {
            if !aside.exists() {
                break;
            }
            aside = named(&format!(".broken-{when}-{attempt}"));
        }
        std::fs::rename(&self.path, &aside).map_err(|source| StoreError::File {
            path: aside.display().to_string(),
            source,
        })?;
        self.prune_set_aside();
        Ok(Some(aside))
    }

    /// Keeps the newest [`KEEP_BACKUPS`] files set aside, as many as backups.
    ///
    /// Each one is the record of something that went wrong, which is why it
    /// is kept at all; a directory that collects them for as long as the
    /// machine lives is not a record anybody reads. Ignored where it fails,
    /// like [`Self::prune`].
    fn prune_set_aside(&self) {
        let (Some(folder), Some(name)) = (
            self.path.parent(),
            self.path.file_name().and_then(|name| name.to_str()),
        ) else {
            return;
        };
        let Ok(entries) = std::fs::read_dir(folder) else {
            return;
        };
        let prefix = format!("{name}.broken-");
        let mut aside: Vec<((u64, u32), PathBuf)> = entries
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                let rest = path
                    .file_name()?
                    .to_str()?
                    .strip_prefix(&prefix)?
                    .to_owned();
                // `<seconds>` or `<seconds>-<attempt>`, as `set_aside` names them.
                let (seconds, attempt) = rest.split_once('-').unwrap_or((&rest, "0"));
                Some(((seconds.parse().ok()?, attempt.parse().ok()?), path))
            })
            .collect();
        if aside.len() <= KEEP_BACKUPS {
            return;
        }
        aside.sort_by_key(|(when, _)| *when);
        for (_, old) in aside.iter().take(aside.len() - KEEP_BACKUPS) {
            let _ = std::fs::remove_file(old);
        }
    }

    /// Puts a file set aside by [`Store::set_aside`] back where it was.
    ///
    /// The way back when what was meant to take its place could not be written.
    /// Refused rather than overwriting: if something is at the path by now, it
    /// is newer than the file being put back.
    pub(crate) fn put_back(&self, aside: &Path) -> Result<(), StoreError> {
        if self.path.exists() {
            return Err(StoreError::File {
                path: self.path.display().to_string(),
                source: std::io::Error::new(
                    std::io::ErrorKind::AlreadyExists,
                    "something is in place already",
                ),
            });
        }
        std::fs::rename(aside, &self.path).map_err(|source| StoreError::File {
            path: aside.display().to_string(),
            source,
        })
    }

    /// Removes all but the newest [`KEEP_BACKUPS`] copies, and never
    /// `written`, the copy just taken.
    ///
    /// Failures are ignored on purpose: a backup that could not be deleted is
    /// a directory that is one file larger than intended, and turning that
    /// into a refused configuration change would be the wrong trade.
    ///
    /// **The copy just taken stays**. The order is the number in the names, the
    /// second of the wall clock each was taken at; after copies taken while the
    /// clock was ahead, the one just taken was by its number the oldest and
    /// went at once, at every save - the one copy of what was there a moment
    /// before. Now the oldest of the others goes in its place, and the log says
    /// that a copy on disk is newer by its number than the one just taken.
    ///
    /// **A copy dated ahead goes first** (decided on 2026-11-14): one
    /// whose second is later than the copy just taken - the moment now - is
    /// the oldest ([`age_order`]). By their numbers alone the copies taken
    /// since the clock was put right went one after the other, the first of
    /// them at the second save, while the ones dated ahead stayed.
    fn prune(&self, written: &Path) {
        let Ok(entries) = std::fs::read_dir(&self.backups) else {
            return;
        };
        // Only the names this service writes (`backup_seconds`), and in the
        // order of the number in them. Any `config-*.json` used to count, a
        // file somebody put there by hand included, and they were sorted as
        // text - where `config-9` comes after `config-10`.
        let mut others: Vec<(u64, PathBuf)> = entries
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                Some((backup_seconds(&path)?, path))
            })
            .filter(|(_, path)| path != written)
            .collect();
        // The copy just written was taken now; a name it cannot be read from
        // is not one `keep_a_copy_at` writes, and then nothing is dated ahead.
        let now = backup_seconds(written).unwrap_or(u64::MAX);
        if let Some(newest) = others.iter().map(|(taken, _)| *taken).max()
            && newest > now
        {
            tracing::warn!(
                taken = now,
                newest,
                "a backup on disk was taken at a later second than the one just taken - the clock was ahead or went back; the one just taken is kept, and the ones dated ahead count as the oldest"
            );
        }
        // The copy just written is one of the copies kept.
        let keep_others = KEEP_BACKUPS.saturating_sub(1);
        if others.len() <= keep_others {
            return;
        }
        others.sort_by_key(|(taken, _)| age_order(*taken, now));
        for (_, old) in others.iter().take(others.len() - keep_others) {
            let _ = std::fs::remove_file(old);
        }
    }

    fn display(&self) -> String {
        self.path.display().to_string()
    }
}

/// The configuration the service is running.
///
/// Shared between the control loop, which reads it once a cycle, and the
/// protocol, which reads and replaces it. Cloned freely; every clone refers to
/// the same configuration.
#[derive(Debug, Clone)]
pub(crate) struct Settings(Arc<Inner>);

#[derive(Debug)]
struct Inner {
    store: Store,
    /// Held by whoever is writing, and by nobody else.
    ///
    /// The disk write is the slow part - a backup copy, a prune, two flushes
    /// and a durable rename - and it used to happen under `held`, the lock
    /// the control loop asks every pass and every client every 20 ms. A slow
    /// disk therefore slowed the regulation down, for a write that had
    /// nothing to do with it.
    ///
    /// Two locks instead of one, and this is the outer of the two: writers
    /// queue here, readers never touch it. Because a writer holds it across
    /// reading the current revision, writing the file and swapping the result
    /// in, no second writer can move underneath - which is what a
    /// compare-and-swap over an atomic revision would be for.
    ///
    /// It is not a nicety. `held` used to serialise the writers as a side
    /// effect of being held the whole way, and taking that away without
    /// putting this in its place breaks two things at once: two amendments
    /// read the same configuration and the second writes the first one away,
    /// and - sooner - both reach `config.json.new`, which `folders::write_fresh`
    /// creates and refuses to open twice. The second writer fails outright
    /// with `AlreadyExists`. `two_writers_do_not_lose_each_other_s_change`
    /// holds both ends of that down.
    ///
    /// The order is always this one first and `held` second; nothing takes
    /// them the other way round.
    writing: Mutex<()>,
    held: Mutex<Held>,
}

/// The configuration in force, and where it came from.
#[derive(Debug)]
struct Held {
    config: Config,
    /// Why nothing may be written, if nothing may.
    ///
    /// Set at the one moment it can be - when the file was read at start -
    /// and only ever cleared, by a write that puts a whole file in place of
    /// the one that could not be read. There is therefore no window in which
    /// a caller holding a [`Writable`] finds the rules changed underneath it.
    sealed: Option<Sealed>,
    /// The account that last changed it over the protocol.
    ///
    /// `None` for what was read from disk on start: nobody changed that while
    /// this service was running, and naming the last person who ever edited
    /// the file would be a claim this service cannot make.
    by: Option<String>,
}

impl Settings {
    /// Holds a configuration that came from that store.
    pub(crate) fn new(store: Store, config: Config) -> Self {
        Self(Arc::new(Inner {
            store,
            writing: Mutex::new(()),
            held: Mutex::new(Held {
                config,
                sealed: None,
                by: None,
            }),
        }))
    }

    /// Holds the defaults, because the file could not be read.
    ///
    /// The defaults regulate nothing, which is the right thing for a machine
    /// whose configuration is unreadable. What they must not do is reach the
    /// disk: the file stays exactly as it is until somebody looks at it
    /// (ADR-0008, ADR-0062).
    #[cfg(test)]
    pub(crate) fn unreadable(store: Store, why: String) -> Self {
        Self::sealed_by(store, Sealed { why, too_new: None })
    }

    /// Holds the defaults under this seal - one of a file this build could
    /// not read, or of one a newer version wrote (ADR-0231).
    pub(crate) fn sealed_by(store: Store, sealed: Sealed) -> Self {
        Self(Arc::new(Inner {
            store,
            writing: Mutex::new(()),
            held: Mutex::new(Held {
                config: Config::default(),
                sealed: Some(sealed),
                by: None,
            }),
        }))
    }

    /// The way back from a file of a newer format: when the copy of the
    /// newest format this build reads was kept, and that format (ADR-0231).
    pub(crate) fn way_back(&self) -> Option<(u64, u32)> {
        self.0.store.way_back()
    }

    /// Why nothing may be written, if nothing may.
    ///
    /// For `system.status`: a window that shows no curves should say that the
    /// file could not be read, not look like a machine nobody has configured
    /// (ADR-0026).
    pub(crate) fn sealed(&self) -> Option<Sealed> {
        self.lock().sealed.clone()
    }

    /// The writing side, or the reason there is none.
    ///
    /// Everything that changes the configuration goes through here. That is
    /// the whole point of the type: before ADR-0062 the promise that an
    /// unreadable file is left alone lived in a comment, and a second caller
    /// two files away broke it without noticing. A caller now cannot reach
    /// `amend` or `put` without having been handed them.
    pub(crate) fn writable(&self) -> Result<Writable<'_>, Sealed> {
        match self.lock().sealed.clone() {
            Some(sealed) => Err(sealed),
            None => Ok(Writable {
                settings: self,
                unseals: false,
                heat: None,
                whole: false,
            }),
        }
    }

    /// The writing side for a write that replaces the whole file.
    ///
    /// `config.reload` and nothing else: it reads what is on disk now, and a
    /// file that reads is the end of the seal. Every other write changes part
    /// of a configuration this service is holding - and while the file cannot
    /// be read, that configuration is the defaults and not the user's.
    pub(crate) fn replacing(&self) -> Writable<'_> {
        Writable {
            settings: self,
            unseals: true,
            heat: None,
            whole: false,
        }
    }

    /// The saved copies of the configuration, newest first (ADR-0069).
    pub(crate) fn backups(&self) -> Vec<Backup> {
        self.0.store.backups()
    }

    /// Reads one saved copy, ready to be put in place of the current file.
    pub(crate) fn read_backup(
        &self,
        taken: u64,
        format: Option<u32>,
    ) -> Result<Config, StoreError> {
        self.0.store.read_backup(taken, format)
    }

    /// Reads the file again, as it is on disk now (`config.reload`,
    /// ADR-0027).
    ///
    /// Nothing is swapped in here: what comes back goes through the same
    /// check and the same write as any other change.
    pub(crate) fn reread(&self) -> Result<Loaded, StoreError> {
        self.0.store.load()
    }

    /// The configuration in force.
    pub(crate) fn current(&self) -> Config {
        self.lock().config.clone()
    }

    /// The revision in force.
    pub(crate) fn revision(&self) -> u64 {
        self.lock().config.revision
    }

    /// The profile in force, without copying the rest of the configuration.
    ///
    /// Asked for with every `system.status`, which every window sends every
    /// few seconds.
    pub(crate) fn active_profile(&self) -> Option<String> {
        self.lock().config.active_profile.clone()
    }

    /// The revision in force and who put it there.
    ///
    /// Both under one lock, so a client is never told a revision beside the
    /// name of whoever made a different one.
    pub(crate) fn change(&self) -> (u64, Option<String>) {
        let held = self.lock();
        (held.config.revision, held.by.clone())
    }

    /// The held configuration, whatever a previous panic did to the lock.
    ///
    /// A poisoned lock means a thread panicked while holding it. The
    /// configuration behind it is a plain value that nothing was halfway
    /// through changing - and refusing to regulate because of a panic
    /// somewhere else is the failure this project keeps arguing against
    /// (rule 5).
    ///
    /// Said once and then cleared: left poisoned, every look at the
    /// configuration - each client's, each cycle's - said it again.
    fn lock(&self) -> std::sync::MutexGuard<'_, Held> {
        self.0.held.lock().unwrap_or_else(|poisoned| {
            tracing::warn!("the configuration lock was poisoned by an earlier panic");
            self.0.held.clear_poison();
            poisoned.into_inner()
        })
    }

    /// The writer's turn, waiting for whoever has it.
    ///
    /// Taken before [`Settings::lock`] and never the other way round, which
    /// is what keeps the two locks from deadlocking. A poisoned gate is
    /// recovered for the same reason as the other one: the guarded value is
    /// `()`, there is nothing to be halfway through, and refusing to write
    /// because a different thread panicked is the failure this project keeps
    /// arguing against (rule 5). What a panic mid-write can leave behind is a
    /// `config.json.new` beside the file; the file itself is only ever
    /// replaced by a rename.
    fn writing(&self) -> std::sync::MutexGuard<'_, ()> {
        self.0.writing.lock().unwrap_or_else(|poisoned| {
            tracing::warn!("the configuration writer's lock was poisoned by an earlier panic");
            self.0.writing.clear_poison();
            poisoned.into_inner()
        })
    }
}

/// The writing side of the configuration.
///
/// Obtained from [`Settings::writable`] or [`Settings::replacing`], and
/// nowhere else. `amend` and `put` live here rather than on [`Settings`] so
/// that no caller can change the configuration without having first met the
/// question of whether it may be changed at all (ADR-0062).
pub(crate) struct Writable<'a> {
    settings: &'a Settings,
    /// Whether a write through this handle ends the seal.
    unseals: bool,
    /// What the machine knows about heat, for the warning of ADR-0109 -
    /// `None` where nobody is asked.
    heat: Option<&'a hwcockpit_config::Heat>,
    /// Whether a store that asks, asks about every warning the document
    /// carries - and not only about those it brings (ADR-0146).
    whole: bool,
}

impl<'a> Writable<'a> {
    /// The same handle, asking the rule of ADR-0109 as well.
    ///
    /// That rule needs the machine - which sensor the emergency rule watches,
    /// and the limits the devices report - and this module has neither. A
    /// change somebody sends (`config.put`, `config.import`) is checked with
    /// it, so that its warnings come back with the others and one
    /// confirmation answers them all. A write that accepts warnings anyway -
    /// `amend`, a restored copy - has nobody to ask, and does not need it.
    /// `config.reload` goes through the same `store` as `config.put` and is
    /// handed it as well; it accepts its warnings and writes them to the log
    /// (`say_unasked` in `crates/hwcockpitd/src/ipc/handlers/config.rs`). A
    /// restored copy is not handed it, and its warnings reach the log all the
    /// same: the handler computes them with the machine and says them once
    /// the copy is in force (`restored`, same file).
    pub(crate) fn knowing(self, heat: &'a hwcockpit_config::Heat) -> Self {
        Self {
            heat: Some(heat),
            ..self
        }
    }

    /// The same handle, asking about every warning a document carries.
    ///
    /// A store asks only about the warnings its document brings - those the
    /// configuration in force does not carry already (ADR-0146,
    /// [`Writable::brought`]). That is right for a change somebody makes on
    /// this machine, and not for a file from elsewhere: `config.import` puts
    /// a whole document in the place of this one, and that this machine
    /// stores a curve like one of the file's is no reason to take the file's
    /// unasked.
    pub(crate) fn asked_of_the_whole(self) -> Self {
        Self {
            whole: true,
            ..self
        }
    }
}

impl Writable<'_> {
    /// Replaces the configuration, if it is sound and nobody got there first.
    ///
    /// Returns the revision it now has. The order matters: checked, then
    /// written, then swapped in. A configuration that reached the loop but not
    /// the disk would come back different after a restart.
    pub(crate) fn put(
        &self,
        base_revision: u64,
        mut config: Config,
        by: &str,
        accept_warnings: bool,
    ) -> Result<u64, PutError> {
        // The writer's turn, held until the new configuration is in force. The
        // revision read on the next line therefore cannot move before `commit`
        // builds on it.
        let writing = self.settings.writing();
        let current = self.settings.lock().config.revision;
        if base_revision != current {
            return Err(PutError::Conflict { current });
        }
        self.commit(&writing, &mut config, by, accept_warnings)
    }

    /// Changes the configuration in force, in one step.
    ///
    /// For a change the service makes itself - a calibration storing what it
    /// measured - rather than one a client sends. Read, change and write
    /// happen under one lock, so there is no revision to quote and no window
    /// in which somebody else's save could slip in between and be lost. The
    /// change goes through the same check, the same backup and the same
    /// atomic write as any other.
    pub(crate) fn amend(
        &self,
        by: &str,
        change: impl FnOnce(&mut Config),
    ) -> Result<u64, PutError> {
        // Read, change and write under the writer's turn rather than under the
        // lock everybody else reads through: still no window in which somebody
        // else's save could slip in between and be lost, and no reader waiting
        // on a disk while this runs.
        let writing = self.settings.writing();
        let mut config = self.settings.lock().config.clone();
        change(&mut config);
        // Warnings are accepted without asking, and deliberately: what
        // `amend` writes are the service's own facts - the places of the
        // drives, what a calibration measured, which profile is in force.
        // A curve somebody was warned about and kept must not stop the
        // service from writing down where a drive sits (ADR-0039).
        self.commit(&writing, &mut config, by, true)
    }

    /// Puts a saved copy in place of the configuration (ADR-0069), the file
    /// that is there set aside first - as one step under the writer's turn, and
    /// undone if the copy cannot be written. A file that is not sealed is kept
    /// as a backup before it is set aside, so that the state before the restore
    /// can be chosen as any other.
    ///
    /// Returns the revision it now has and where the file went, if there was
    /// one. The two halves used to be separate calls, the setting aside
    /// outside the writer's turn: a write that failed after it - a conflict, a
    /// full disk, a copy the check refused - left no `config.json` at all, the
    /// next start ran on defaults, and the next `amend` wrote them down for
    /// good, the user's file left as `config.json.broken-<t>`.
    ///
    /// Warnings are accepted, as for any copy put back: it is a configuration
    /// somebody stored before, warnings and all (ADR-0039). Writing them to
    /// the log is the caller's part (`restored` in
    /// `crates/hwcockpitd/src/ipc/handlers/config.rs`).
    pub(crate) fn restore(
        &self,
        mut config: Config,
        by: &str,
    ) -> Result<(u64, Option<PathBuf>), PutError> {
        let writing = self.settings.writing();
        let store = &self.settings.0.store;
        // A file this build reads is kept as a backup first, as every save
        // keeps it: set aside alone, it left the save below no file to copy, so
        // the state before the restore was offered nowhere until
        // `prune_set_aside` removed it. ADR-0069 sets aside the file that
        // cannot be read; a sealed one is that file, or one of a newer format,
        // and is only set aside. Not where the run only reads (ADR-0221):
        // `save` refuses there, and a backup would be a write all the same.
        // `set_aside` refuses there too, so the restore ends below with nothing
        // moved.
        if store.writable && self.settings.lock().sealed.is_none() {
            store.keep_a_copy()?;
        }
        let aside = store.set_aside()?;
        match self.commit(&writing, &mut config, by, true) {
            Ok(revision) => Ok((revision, aside)),
            Err(problem) => {
                if let Some(aside) = &aside
                    && let Err(stuck) = self.settings.0.store.put_back(aside)
                {
                    tracing::error!(
                        set_aside = %aside.display(),
                        problem = %stuck,
                        "the configuration could not be put back after a failed restore"
                    );
                }
                Err(problem)
            }
        }
    }

    /// Checks, writes and swaps in a configuration.
    ///
    /// In this order, whoever the change comes from: a configuration that
    /// reached the loop but not the disk would come back different after a
    /// restart.
    ///
    /// **The caller holds the writer's turn** ([`Settings::writing`]) - it is
    /// asked for by reference rather than assumed, so that the requirement is a
    /// thing the compiler knows and not a sentence somebody has to read. This then
    /// takes the reading lock twice for a moment each - once to see what is in
    /// force, once to put the result in its place. Between the two sits the disk,
    /// and no reader waits for it. What the reading lock guaranteed before, the
    /// writer's turn guarantees now: nothing about the held configuration can
    /// change under this function, because only a writer changes it and there is
    /// only ever one.
    fn commit(
        &self,
        _writing: &std::sync::MutexGuard<'_, ()>,
        config: &mut Config,
        by: &str,
        accept_warnings: bool,
    ) -> Result<u64, PutError> {
        // The configuration in force is taken along only where it will be
        // held against the new one's warnings (ADR-0146).
        let (sealed, previous, in_force) = {
            let held = self.settings.lock();
            let in_force = (!accept_warnings && !self.whole).then(|| held.config.clone());
            (held.sealed.clone(), held.config.revision, in_force)
        };

        // Checked again here rather than only where the handle was handed
        // out. The handle says a caller asked; this says nothing has changed
        // since - and for a handle from `replacing`, it is what the seal is
        // measured against before it is cleared.
        if let Some(sealed) = sealed.clone()
            && !self.unseals
        {
            return Err(PutError::Sealed(sealed));
        }

        config.schema_version = hwcockpit_config::CURRENT_SCHEMA_VERSION;
        config.revision = previous.saturating_add(1);
        // The board an exported file names was compared when it came in, and is
        // no setting of this machine: its own board is kept with the places of
        // the devices (ADR-0228), so the file holds none.
        config.board = None;
        let mut issues = hwcockpit_config::check(config);
        if let Some(heat) = self.heat {
            issues.extend(hwcockpit_config::check_heat(config, heat));
        }
        if hwcockpit_config::refused(&issues) {
            return Err(PutError::Invalid { issues });
        }
        if !accept_warnings {
            let asked = match &in_force {
                Some(in_force) => self.brought(issues, config, in_force),
                None => issues,
            };
            if !asked.is_empty() {
                return Err(PutError::Warned { issues: asked });
            }
        }

        self.settings.0.store.save(config)?;

        let revision = config.revision;
        *self.settings.lock() = Held {
            config: config.clone(),
            sealed: None,
            by: Some(by.to_owned()),
        };
        if let Some(sealed) = sealed {
            tracing::info!(
                why = sealed.why.as_str(),
                revision,
                "the configuration can be written again"
            );
        }
        Ok(revision)
    }

    /// The warnings a document brings: those of `issues` the configuration
    /// in force does not carry (ADR-0146).
    ///
    /// A warning in a configuration that is stored was accepted when it was
    /// stored, or written by hand and loaded, which ADR-0039 lets pass at
    /// the start as well. Asking about it again with every later store asks
    /// nobody anything new - and stood in the way of every change from a
    /// place that cannot ask: until this, one confirmed curve refused an
    /// output's ramp, the setup's stores and the take-back of an import.
    ///
    /// The same warning is the same finding: its code, its parameters, its
    /// sentence, and where it is. One whose numbers changed is not the same
    /// and is asked about. Checked with what this handle knows about heat,
    /// as the document was, so that a limit a drive reports counts on both
    /// sides alike.
    ///
    /// **Where it is, is the curve and not the curve's place** (ADR-0148).
    /// A finding names a curve by its position in the list -
    /// `curves[3].points` - and a position is not the curve: the setup
    /// writes the curves in an order of its own, and a curve somebody
    /// confirmed stood at another index afterwards and was asked about as
    /// if it were new, by a page that cannot ask. So both sides are held
    /// against each other with the curve's identifier in the position's
    /// place ([`by_curve`]). The other way round holds as well: another
    /// curve that comes to stand where a confirmed one stood, with the same
    /// numbers, is another curve and is asked about.
    ///
    /// What comes back are the findings as they were handed in, positions
    /// and all: whoever shows them shows them against the document sent.
    ///
    /// While the file cannot be read, what is in force is the defaults
    /// (ADR-0062), which carry no warning: everything is brought then.
    fn brought(&self, issues: Vec<Issue>, config: &Config, in_force: &Config) -> Vec<Issue> {
        if issues.is_empty() {
            return issues;
        }
        let mut standing = hwcockpit_config::check(in_force);
        if let Some(heat) = self.heat {
            standing.extend(hwcockpit_config::check_heat(in_force, heat));
        }
        for issue in &mut standing {
            issue.path = by_curve(&issue.path, in_force);
        }
        issues
            .into_iter()
            .filter(|issue| {
                let named = Issue {
                    path: by_curve(&issue.path, config),
                    ..issue.clone()
                };
                !standing.contains(&named)
            })
            .collect()
    }
}

/// A finding's path with the curve it is about named by its identifier
/// instead of its place in the list: `curves[3].points` becomes
/// `curves[id=backwards].points` ([`Writable::brought`], ADR-0148).
///
/// `id=` so that the result cannot be taken for a position, whatever a
/// curve is called. Any other path - an output's, which is keyed by its
/// identifier already, or one that names a place the document does not
/// have - comes back as it is.
fn by_curve(path: &str, config: &Config) -> String {
    path.strip_prefix("curves[")
        .and_then(|rest| rest.split_once(']'))
        .and_then(|(index, after)| {
            let curve = config.curves.get(index.parse::<usize>().ok()?)?;
            Some(format!("curves[id={}]{after}", curve.id()))
        })
        .unwrap_or_else(|| path.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use hwcockpit_config::{CurveDef, Mode};

    use crate::testing::Scratch;

    /// The writing side of a configuration that can be written.
    ///
    /// Most tests here are about what a write does, not about whether one is
    /// allowed; the ones about the seal ask for the handle themselves.
    fn writing(settings: &Settings) -> Writable<'_> {
        settings
            .writable()
            .expect("a readable configuration may be written")
    }

    fn a_curve(id: &str) -> CurveDef {
        CurveDef::Flat {
            id: id.to_owned(),
            name: id.to_owned(),
            profile: "standard".to_owned(),
            percent: 40.0,
            output: hwcockpit_config::Output::Percent,
        }
    }

    /// ADR-0221: a store whose data directory was not made the service's own
    /// loads a configuration that passes the check of its owner, and writes
    /// nothing - not the file, not a backup, and it sets nothing aside.
    #[test]
    fn a_store_that_only_reads_loads_and_writes_nothing() {
        let scratch = Scratch::new();
        Store::at(scratch.path())
            .save(&Config::default())
            .expect("saved by a run that could");
        let before = std::fs::read(scratch.path().join("config.json")).expect("there");

        let reading = Store::reading(scratch.path());
        assert!(matches!(reading.load(), Ok(Loaded::Stored(_))));
        let refused = reading.save(&Config::default());
        assert!(
            matches!(refused, Err(StoreError::Unsecured { .. })),
            "{refused:?}"
        );
        let refused = reading.set_aside();
        assert!(
            matches!(refused, Err(StoreError::Unsecured { .. })),
            "{refused:?}"
        );
        assert_eq!(
            std::fs::read(scratch.path().join("config.json")).expect("still there"),
            before
        );
        assert!(!scratch.path().join("backups").exists(), "no backup either");
    }

    /// ADR-0260: in a data directory that is not the service's, a configuration
    /// whose owner check passes is not read - the defaults stand in for it,
    /// whatever it names - and stays as it was.
    #[test]
    fn a_configuration_in_a_folder_not_the_service_s_is_left_unread() {
        let scratch = Scratch::new();
        let mut planted = Config::default();
        planted.general.smu_table = true;
        planted.security.operators = vec!["S-1-5-32-545".to_owned()];
        Store::at(scratch.path())
            .save(&planted)
            .expect("a file its owner check passes");
        let before = std::fs::read(scratch.path().join("config.json")).expect("there");

        let unbelieved = Store::unbelieved(scratch.path());
        let Ok(Loaded::Fresh(config)) = unbelieved.load() else {
            panic!("the defaults");
        };
        assert_eq!(config, Config::default());
        assert_eq!(
            std::fs::read(scratch.path().join("config.json")).expect("still there"),
            before
        );
    }

    /// Puts a copy into `backups\` and one of the current format beside the
    /// configuration, both of them files their owner check passes, and
    /// answers when the first was taken.
    fn two_copies(root: &Path) -> u64 {
        let taken = 1_700_000_200;
        let mut copy = Config::default();
        copy.curves.push(a_curve("planted"));
        copy.revision = 7;
        let text = hwcockpit_config::to_json(&copy).expect("serialises");
        let backups = root.join("backups");
        std::fs::create_dir_all(&backups).expect("creatable");
        std::fs::write(backups.join(format!("config-{taken}.json")), &text).expect("writable");
        Store::at(root)
            .keep_format(hwcockpit_config::CURRENT_SCHEMA_VERSION, text.as_bytes())
            .expect("kept");
        taken
    }

    /// Every file under `root`, by its path, with what it holds.
    fn files_under(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut found = Vec::new();
        let mut folders = vec![root.to_path_buf()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(&folder).expect("readable").flatten() {
                let path = entry.path();
                if path.is_dir() {
                    folders.push(path);
                } else {
                    let held = std::fs::read(&path).expect("readable");
                    found.push((path, held));
                }
            }
        }
        found.sort();
        found
    }

    /// ADR-0260: in a data directory that is not the service's,
    /// the saved copies are not believed either - not those in `backups\`,
    /// not the copies of older formats beside the configuration. None is
    /// listed, none offered as the way back, and none put back, where the
    /// same files are listed and read in a folder that is the service's.
    #[test]
    fn copies_in_a_folder_not_the_service_s_are_neither_listed_nor_read() {
        let scratch = Scratch::new();
        let taken = two_copies(scratch.path());
        let format = hwcockpit_config::CURRENT_SCHEMA_VERSION;
        // The same files, where they are believed.
        let believed = Store::reading(scratch.path());
        assert_eq!(believed.backups().len(), 2, "{:?}", believed.backups());
        assert!(believed.way_back().is_some());
        assert!(believed.read_backup(taken, None).is_ok());
        let before = files_under(scratch.path());

        let unbelieved = Store::unbelieved(scratch.path());
        let listed = unbelieved.backups();
        assert!(listed.is_empty(), "{listed:?}");
        assert_eq!(unbelieved.way_back(), None);
        for asked in [None, Some(format)] {
            let refused = unbelieved.read_backup(taken, asked);
            assert!(
                matches!(refused, Err(StoreError::Untrusted { .. })),
                "{asked:?}: {refused:?}"
            );
        }
        assert_eq!(files_under(scratch.path()), before, "every file as it was");
    }

    /// ADR-0260: the copies in `backups\` are believed only
    /// where that folder is the service's as well - a data directory that is
    /// the service's does not vouch for them. The copy of an older format,
    /// beside the configuration, is listed and read as before.
    #[test]
    fn copies_in_a_backups_folder_not_the_service_s_are_neither_listed_nor_read() {
        let scratch = Scratch::new();
        let taken = two_copies(scratch.path());
        let format = hwcockpit_config::CURRENT_SCHEMA_VERSION;
        let store = Store {
            copies_believed: false,
            ..Store::reading(scratch.path())
        };

        let listed = store.backups();
        assert_eq!(listed.len(), 1, "{listed:?}");
        assert_eq!(
            (listed[0].format, listed[0].revision),
            (Some(format), Some(7))
        );
        assert!(matches!(
            store.read_backup(taken, None),
            Err(StoreError::Untrusted { .. })
        ));
        assert_eq!(
            store
                .read_backup(taken, Some(format))
                .expect("the copy beside the configuration")
                .revision,
            7
        );
    }

    /// A copy put back takes the file's place, and the file is kept beside
    /// it (ADR-0069).
    #[test]
    fn a_restore_sets_the_file_aside_and_writes_the_copy() {
        let scratch = Scratch::new();
        let settings = Settings::new(Store::at(scratch.path()), Config::default());
        let mut first = Config::default();
        first.curves.push(a_curve("first"));
        writing(&settings)
            .put(0, first, "test", true)
            .expect("stored");

        let mut copy = Config::default();
        copy.curves.push(a_curve("copy"));
        let (revision, aside) = settings
            .replacing()
            .restore(copy, "test")
            .expect("restored");

        assert_eq!(revision, 2);
        let aside = aside.expect("the file was set aside");
        assert!(aside.exists());
        assert_eq!(settings.current().curves[0].id(), "copy");
    }

    /// The readable file a restore replaces is a backup as well, to be
    /// chosen as any other - it used to be only set aside, the save after it
    /// finding no file to copy - and the backup is the file as it was.
    #[test]
    fn a_restore_over_a_readable_file_keeps_it_as_a_backup() {
        let scratch = Scratch::new();
        let store = Store::at(scratch.path());
        let path = store.path().to_path_buf();
        let settings = Settings::new(store, Config::default());
        let mut first = Config::default();
        first.curves.push(a_curve("first"));
        writing(&settings)
            .put(0, first, "test", true)
            .expect("stored");
        let before = std::fs::read(&path).expect("the file");
        assert!(settings.backups().is_empty(), "nothing to copy before");

        let mut copy = Config::default();
        copy.curves.push(a_curve("copy"));
        settings
            .replacing()
            .restore(copy, "test")
            .expect("restored");

        let listed = settings.backups();
        assert_eq!(listed.len(), 1, "{listed:?}");
        assert_eq!(
            (listed[0].revision, listed[0].curves),
            (Some(1), Some(1)),
            "{listed:?}"
        );
        let kept = settings
            .read_backup(listed[0].taken, None)
            .expect("the backup reads");
        assert_eq!(kept.curves[0].id(), "first");
        let file = scratch
            .path()
            .join("backups")
            .join(format!("config-{}.json", listed[0].taken));
        assert_eq!(std::fs::read(file).expect("the backup"), before);
    }

    /// A copy that cannot be written leaves the file where it was. It used to
    /// be gone: set aside first, and nothing written after it.
    #[test]
    fn a_restore_that_fails_leaves_the_file_where_it_was() {
        let scratch = Scratch::new();
        let store = Store::at(scratch.path());
        let path = store.path().to_path_buf();
        let settings = Settings::new(store, Config::default());
        let mut first = Config::default();
        first.curves.push(a_curve("first"));
        writing(&settings)
            .put(0, first, "test", true)
            .expect("stored");
        let before = std::fs::read(&path).expect("the file");

        // A copy the check refuses: a cycle far too short.
        let mut broken = Config::default();
        broken.general.cycle_ms = 1;
        let refused = settings.replacing().restore(broken, "test");

        assert!(
            matches!(refused, Err(PutError::Invalid { .. })),
            "{refused:?}"
        );
        assert_eq!(std::fs::read(&path).expect("still there"), before);
        assert_eq!(settings.current().curves[0].id(), "first");
    }

    /// ADR-0221: a restore in a run that only reads moves nothing - the file
    /// stays under its own name, and nothing is set aside.
    ///
    /// It used to set the file aside, find the save refused and put the file
    /// back: a rename there and back, and the oldest file set aside before
    /// removed by the pruning in between. The rename back hides the first, so
    /// files set aside earlier, as many as are kept, are the witness - the
    /// folder holds the same names after the restore as before it.
    #[test]
    fn a_restore_in_a_run_that_only_reads_moves_nothing() {
        let scratch = Scratch::new();
        Store::at(scratch.path())
            .save(&Config::default())
            .expect("saved by a run that could");
        for earlier in 0..KEEP_BACKUPS {
            let name = format!("config.json.broken-{}", 1_700_000_000 + earlier);
            std::fs::write(scratch.path().join(name), b"broken").expect("writable");
        }
        let listing = || -> Vec<String> {
            let mut names: Vec<String> = std::fs::read_dir(scratch.path())
                .expect("readable")
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        };
        let file = scratch.path().join("config.json");
        let (names, before) = (listing(), std::fs::read(&file).expect("there"));

        let settings = Settings::new(Store::reading(scratch.path()), Config::default());
        let mut copy = Config::default();
        copy.curves.push(a_curve("copy"));
        let refused = settings.replacing().restore(copy, "test");

        assert!(
            matches!(refused, Err(PutError::Store(StoreError::Unsecured { .. }))),
            "{refused:?}"
        );
        assert_eq!(listing(), names, "nothing set aside, nothing pruned");
        assert_eq!(std::fs::read(&file).expect("still there"), before);
        assert!(
            settings
                .current()
                .curves
                .iter()
                .all(|curve| curve.id() != "copy"),
            "the copy is not in force"
        );
    }

    #[test]
    fn a_machine_nobody_configured_starts_from_the_default() {
        let scratch = Scratch::new();
        let store = Store::at(scratch.path());
        let loaded = store.load().expect("a missing file is not a failure");
        assert!(matches!(loaded, Loaded::Fresh(_)));
        // And nothing was written on the way: a service that started once and
        // was uninstalled again leaves no file behind.
        assert!(!store.path().exists());
    }

    #[test]
    fn what_is_saved_comes_back() {
        let scratch = Scratch::new();
        let store = Store::at(scratch.path());
        let mut config = Config::default();
        config.curves.push(a_curve("pump"));
        store.save(&config).expect("it should be writable");

        let Loaded::Stored(back) = store.load().expect("it should be readable") else {
            panic!("a file that is there should not read as fresh");
        };
        assert_eq!(back, config);
    }

    /// ADR-0224: a file written while there were file sensors, with a curve
    /// on one, is loaded as it is - the service starts with it - and its
    /// check warns at the curve rather than refusing it.
    #[test]
    fn a_file_that_names_a_file_sensor_is_loaded_with_a_warning() {
        let scratch = Scratch::new();
        let store = Store::at(scratch.path());
        let text = r#"{
          "schema_version": 1, "revision": 4,
          "general": { "cycle_ms": 1000, "history_minutes": 60 },
          "profiles": [{ "id": "standard", "name": "Standard" }],
          "active_profile": "standard",
          "curves": [
            { "id": "wasser", "name": "Wasser", "type": "graph", "profile": "standard",
              "sensor": "file/wasser", "points": [[30, 20], [50, 60]] }
          ]
        }"#;
        std::fs::write(store.path(), text).expect("writable");

        let Loaded::Stored(config) = store.load().expect("loaded, not refused") else {
            panic!("a file that is there should not read as fresh");
        };
        assert_eq!(config.curves[0].sensor(), Some("file/wasser"));
        let issues = hwcockpit_config::check(&config);
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(issues[0].level, hwcockpit_config::Level::Warn);
        assert_eq!(
            issues[0].code.as_deref(),
            Some(hwcockpit_config::IssueCode::FileSensorGone.as_str())
        );
        assert_eq!(issues[0].path, "curves[0].sensor");
    }

    #[test]
    fn a_damaged_file_is_reported_rather_than_replaced() {
        let scratch = Scratch::new();
        let store = Store::at(scratch.path());
        std::fs::write(store.path(), b"{ this is not json").expect("writable");

        assert!(matches!(store.load(), Err(StoreError::Unusable { .. })));
        // Still there, byte for byte: the user can repair it or restore a
        // backup, which they cannot do if the service overwrote it on start.
        assert_eq!(
            std::fs::read(store.path()).expect("readable"),
            b"{ this is not json"
        );
    }

    #[test]
    fn the_previous_state_is_kept_before_it_is_replaced() {
        let scratch = Scratch::new();
        let store = Store::at(scratch.path());
        let mut first = Config::default();
        first.curves.push(a_curve("first"));
        store.save(&first).expect("writable");
        let mut second = first.clone();
        second.curves.push(a_curve("second"));
        store.save(&second).expect("writable");

        let backups: Vec<_> = std::fs::read_dir(scratch.path().join("backups"))
            .expect("the backup directory should be there")
            .flatten()
            .collect();
        assert_eq!(backups.len(), 1, "the first save has nothing to keep");
        let kept = std::fs::read_to_string(backups[0].path()).expect("readable");
        let kept = hwcockpit_config::from_json(&kept).expect("a backup is a configuration");
        assert_eq!(kept, first);
    }

    /// A file is read up to the size limit and refused past it, by its
    /// size alone (found by `cargo mutants` on 2026-10-25: no test went
    /// past the limit).
    #[test]
    fn a_file_past_the_size_limit_is_refused_and_one_at_it_is_read() {
        let scratch = Scratch::new();
        let store = Store::at(scratch.path());
        let limit = usize::try_from(SIZE_LIMIT).expect("a size");

        std::fs::write(scratch.path().join("config.json"), vec![b' '; limit + 1])
            .expect("writable");
        assert!(matches!(store.load(), Err(StoreError::TooLarge { .. })));

        std::fs::write(scratch.path().join("config.json"), vec![b' '; limit]).expect("writable");
        assert!(
            !matches!(store.load(), Err(StoreError::TooLarge { .. })),
            "at the limit it is read - and found not to be a configuration"
        );
    }

    /// Of the files set aside, the newest are kept, as many as backups are.
    #[test]
    fn old_files_set_aside_are_thrown_away() {
        let scratch = Scratch::new();
        let store = Store::at(scratch.path());
        for second in 0..KEEP_BACKUPS + 5 {
            std::fs::write(
                scratch
                    .path()
                    .join(format!("config.json.broken-{second:012}")),
                b"{",
            )
            .expect("writable");
        }
        std::fs::write(scratch.path().join("config.json"), b"{").expect("writable");

        store.set_aside().expect("set aside");

        let aside = std::fs::read_dir(scratch.path())
            .expect("readable")
            .flatten()
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("config.json.broken-")
            })
            .count();
        assert_eq!(aside, KEEP_BACKUPS);
    }

    /// The revision in force and who put it there, together - what a
    /// client is told of a change (`system.changed`).
    #[test]
    fn a_change_is_its_revision_and_who_made_it() {
        let scratch = Scratch::new();
        let settings = Settings::new(Store::at(scratch.path()), Config::default());
        assert_eq!(settings.change(), (0, None));

        let revision = settings
            .writable()
            .expect("writable")
            .amend(r"PC\operator", |config| config.general.history_minutes += 1)
            .expect("stored");

        assert_eq!(
            settings.change(),
            (revision, Some(r"PC\operator".to_owned()))
        );
    }

    #[test]
    fn old_backups_are_thrown_away() {
        let scratch = Scratch::new();
        let store = Store::at(scratch.path());
        // A file to copy: pruning happens when a copy is made, which is the
        // only moment the directory grows.
        store.save(&Config::default()).expect("writable");
        std::fs::create_dir_all(scratch.path().join("backups")).expect("creatable");
        for second in 0..KEEP_BACKUPS + 5 {
            std::fs::write(
                scratch
                    .path()
                    .join("backups")
                    .join(format!("config-{second:012}.json")),
                b"{}",
            )
            .expect("writable");
        }
        store.save(&Config::default()).expect("writable");

        let left: Vec<String> = std::fs::read_dir(scratch.path().join("backups"))
            .expect("readable")
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();
        assert_eq!(left.len(), KEEP_BACKUPS, "{left:?}");
        // The oldest went, not whichever the directory listed first.
        assert!(!left.iter().any(|name| name.contains("000000000000")));
    }

    /// Only this service's backups are thrown away, the oldest by number and
    /// not by name.
    #[test]
    fn pruning_counts_its_own_copies_by_their_number() {
        let scratch = Scratch::new();
        let store = Store::at(scratch.path());
        let backups = scratch.path().join("backups");
        std::fs::create_dir_all(&backups).expect("creatable");
        // 9 to 19: as text, `config-9` sorts after all the others.
        for second in 9..=9 + KEEP_BACKUPS as u64 {
            std::fs::write(backups.join(format!("config-{second}.json")), b"{}").expect("writable");
        }
        std::fs::write(backups.join("config-by-hand.json"), b"{}").expect("writable");

        store.prune(&backups.join(format!("config-{}.json", 9 + KEEP_BACKUPS)));
        let mut left: Vec<String> = std::fs::read_dir(&backups)
            .expect("readable")
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();
        left.sort();
        assert!(left.contains(&"config-by-hand.json".to_owned()), "{left:?}");
        assert!(
            !left.contains(&"config-9.json".to_owned()),
            "the oldest went: {left:?}"
        );
        assert!(left.contains(&"config-10.json".to_owned()), "{left:?}");
        assert_eq!(left.len(), KEEP_BACKUPS + 1, "{left:?}");
    }

    /// Two saves in one second keep the copy of what was there before the
    /// first.
    #[test]
    fn a_second_save_in_the_same_second_keeps_the_first_copy() {
        let scratch = Scratch::new();
        let store = Store::at(scratch.path());
        std::fs::write(scratch.path().join("config.json"), b"before").expect("writable");
        store.keep_a_copy_at(100).expect("a copy");
        std::fs::write(scratch.path().join("config.json"), b"between").expect("writable");
        store.keep_a_copy_at(100).expect("no failure");

        let kept =
            std::fs::read(scratch.path().join("backups").join("config-100.json")).expect("kept");
        assert_eq!(kept, b"before");
    }

    /// After copies taken while the clock was ahead, the copy just
    /// taken is the oldest by its number - and stays, the oldest of the
    /// others going in its place, save after save. It used to go at once.
    #[test]
    fn the_copy_just_taken_stays_after_the_clock_went_back() {
        let scratch = Scratch::new();
        let store = Store::at(scratch.path());
        let backups = scratch.path().join("backups");
        std::fs::create_dir_all(&backups).expect("creatable");
        // A full set from a clock that was ahead.
        let ahead = 4_000_000_000_u64;
        for step in 0..KEEP_BACKUPS as u64 {
            std::fs::write(backups.join(format!("config-{}.json", ahead + step)), b"{}")
                .expect("writable");
        }

        for (now, content) in [(1_000_u64, &b"first"[..]), (1_001, &b"second"[..])] {
            std::fs::write(scratch.path().join("config.json"), content).expect("writable");
            store.keep_a_copy_at(now).expect("a copy");

            let copy = backups.join(format!("config-{now}.json"));
            assert_eq!(std::fs::read(&copy).expect("kept"), content);
            let own = std::fs::read_dir(&backups)
                .expect("readable")
                .flatten()
                .filter(|entry| backup_seconds(&entry.path()).is_some())
                .count();
            assert_eq!(own, KEEP_BACKUPS);
        }
    }

    /// Decided on 2026-11-14: after the clock is put right, the copies
    /// taken since are the ones kept, save after save, and the ones dated
    /// ahead go first. By their numbers alone the copy of the first save
    /// went at the second.
    #[test]
    fn the_copies_dated_ahead_go_before_the_ones_taken_since_the_clock_was_put_right() {
        let scratch = Scratch::new();
        let store = Store::at(scratch.path());
        let backups = scratch.path().join("backups");
        std::fs::create_dir_all(&backups).expect("creatable");
        let ahead = 4_000_000_000_u64;
        for step in 0..KEEP_BACKUPS as u64 {
            std::fs::write(backups.join(format!("config-{}.json", ahead + step)), b"{}")
                .expect("writable");
        }

        let saves = [1_000_u64, 1_001, 1_002, 1_003];
        for now in saves {
            std::fs::write(scratch.path().join("config.json"), now.to_string()).expect("writable");
            store.keep_a_copy_at(now).expect("a copy");
        }
        let mut left: Vec<u64> = std::fs::read_dir(&backups)
            .expect("readable")
            .flatten()
            .filter_map(|entry| backup_seconds(&entry.path()))
            .collect();
        left.sort_unstable();
        assert_eq!(left.len(), KEEP_BACKUPS, "{left:?}");
        for now in saves {
            assert!(left.contains(&now), "the copy of {now} was kept: {left:?}");
        }
        // The ones dated ahead went, the earliest first.
        assert_eq!(
            left.iter().filter(|taken| **taken >= ahead).count(),
            KEEP_BACKUPS - saves.len()
        );
        assert!(!left.contains(&ahead), "{left:?}");
    }

    /// Decided on 2026-11-14: a copy dated ahead of the clock is not
    /// offered as the newest - it comes after every other.
    #[test]
    fn a_backup_dated_ahead_is_listed_last() {
        let scratch = Scratch::new();
        let store = Store::at(scratch.path());
        let backups = scratch.path().join("backups");
        std::fs::create_dir_all(&backups).expect("creatable");
        for taken in [900_u64, 4_000_000_000, 1_000, 4_000_000_001] {
            std::fs::write(backups.join(format!("config-{taken}.json")), b"{}").expect("writable");
        }

        let listed: Vec<u64> = store
            .backups_at(2_000)
            .iter()
            .map(|copy| copy.taken)
            .collect();
        assert_eq!(listed, [1_000, 900, 4_000_000_001, 4_000_000_000]);
        // Once the clock has passed them, they are the newest again.
        let later: Vec<u64> = store
            .backups_at(4_000_000_002)
            .iter()
            .map(|copy| copy.taken)
            .collect();
        assert_eq!(later, [4_000_000_001, 4_000_000_000, 1_000, 900]);
    }

    /// A backup that is a hard link is not believed - it is put back in the
    /// configuration's place, so it is judged like it.
    #[test]
    fn a_backup_is_believed_no_more_readily_than_the_file() {
        let scratch = Scratch::new();
        let store = Store::at(scratch.path());
        let backups = scratch.path().join("backups");
        std::fs::create_dir_all(&backups).expect("creatable");
        let elsewhere = scratch.path().join("elsewhere.json");
        std::fs::write(
            &elsewhere,
            hwcockpit_config::to_json(&Config::default()).expect("json"),
        )
        .expect("writable");
        std::fs::hard_link(&elsewhere, backups.join("config-200.json")).expect("linked");

        assert!(matches!(
            store.read_backup(200, None),
            Err(StoreError::Untrusted { .. })
        ));
        assert_eq!(store.backups()[0].revision, None, "listed, as unusable");
    }

    /// Files set aside do not collect for ever.
    #[test]
    fn files_set_aside_are_kept_to_a_bound() {
        let scratch = Scratch::new();
        let store = Store::at(scratch.path());
        for _ in 0..KEEP_BACKUPS + 3 {
            std::fs::write(scratch.path().join("config.json"), b"broken").expect("writable");
            store.set_aside().expect("set aside");
        }
        let aside = std::fs::read_dir(scratch.path())
            .expect("readable")
            .flatten()
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("config.json.broken-")
            })
            .count();
        assert_eq!(aside, KEEP_BACKUPS);
    }

    #[test]
    fn a_change_built_on_an_older_revision_is_refused() {
        let scratch = Scratch::new();
        let settings = Settings::new(Store::at(scratch.path()), Config::default());

        let mut mine = settings.current();
        mine.curves.push(a_curve("mine"));
        let mut theirs = settings.current();
        theirs.curves.push(a_curve("theirs"));

        assert_eq!(
            writing(&settings)
                .put(0, theirs, "Bediener", true)
                .expect("the first one goes in"),
            1
        );
        assert!(matches!(
            writing(&settings).put(0, mine, "Bediener", true),
            Err(PutError::Conflict { current: 1 })
        ));
        // And what is in force is the one that got there first, not a merge of
        // the two.
        assert_eq!(settings.current().curves[0].id(), "theirs");
    }

    #[test]
    fn an_invalid_change_reaches_neither_the_disk_nor_the_loop() {
        let scratch = Scratch::new();
        let settings = Settings::new(Store::at(scratch.path()), Config::default());
        let mut config = settings.current();
        config.profiles[0].assignments.insert(
            "lpc/nct6791d/control/0".to_owned(),
            Mode::Curve {
                curve: "nothing".to_owned(),
            },
        );

        let Err(PutError::Invalid { issues }) = writing(&settings).put(0, config, "Bediener", true)
        else {
            panic!("a profile pointing at nothing should be refused");
        };
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(settings.revision(), 0);
        assert!(!scratch.path().join("config.json").exists());
    }

    /// A curve that falls as it gets hotter is not stored unasked, and is
    /// stored once somebody says they mean it (ADR-0039).
    #[test]
    fn a_warned_configuration_waits_for_a_word() {
        let scratch = Scratch::new();
        let settings = Settings::new(Store::at(scratch.path()), Config::default());
        let mut config = settings.current();
        config.curves.push(CurveDef::Graph {
            id: "backwards".to_owned(),
            name: "Rückwärts".to_owned(),
            profile: "standard".to_owned(),
            sensor: "lpc/nct6791d/temp/1".to_owned(),
            points: vec![
                hwcockpit_config::Point {
                    celsius: 40.0,
                    percent: 80.0,
                },
                hwcockpit_config::Point {
                    celsius: 90.0,
                    percent: 20.0,
                },
            ],
            hysteresis: hwcockpit_config::Hysteresis::default(),
            output: hwcockpit_config::Output::Percent,
        });

        let Err(PutError::Warned { issues }) =
            writing(&settings).put(0, config.clone(), "Bediener", false)
        else {
            panic!("a curve that falls should be held back until somebody says they mean it");
        };
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert!(!issues[0].denies());
        assert_eq!(settings.revision(), 0, "and nothing was written");

        // Said plainly, it goes in.
        assert_eq!(
            writing(&settings)
                .put(0, config, "Bediener", true)
                .expect("stored"),
            1
        );
    }

    /// A curve that falls as it gets hotter, as `id`.
    fn backwards(id: &str) -> CurveDef {
        CurveDef::Graph {
            id: id.to_owned(),
            name: id.to_owned(),
            profile: "standard".to_owned(),
            sensor: "lpc/nct6791d/temp/1".to_owned(),
            points: vec![
                hwcockpit_config::Point {
                    celsius: 40.0,
                    percent: 80.0,
                },
                hwcockpit_config::Point {
                    celsius: 90.0,
                    percent: 20.0,
                },
            ],
            hysteresis: hwcockpit_config::Hysteresis::default(),
            output: hwcockpit_config::Output::Percent,
        }
    }

    /// Settings in which one curve that falls is stored, its warning
    /// accepted.
    fn with_a_confirmed_curve(scratch: &Scratch) -> Settings {
        let settings = Settings::new(Store::at(scratch.path()), Config::default());
        let mut config = settings.current();
        config.curves.push(backwards("backwards"));
        writing(&settings)
            .put(0, config, "Bediener", true)
            .expect("stored once it is meant");
        settings
    }

    /// ADR-0146: a warning that stands in the configuration in force was
    /// accepted when it was stored, and a later change that has nothing to
    /// do with it is not asked about it again.
    #[test]
    fn a_warning_that_stands_is_not_asked_about_again() {
        let scratch = Scratch::new();
        let settings = with_a_confirmed_curve(&scratch);
        let mut config = settings.current();
        config.curves.push(a_curve("pump"));

        assert_eq!(
            writing(&settings)
                .put(1, config, "Bediener", false)
                .expect("nothing new to ask about"),
            2
        );
        assert_eq!(settings.current().curves.len(), 2);
    }

    /// And a warning the change brings is asked about - that one, and not
    /// the one that stood.
    #[test]
    fn a_warning_the_change_brings_is_asked_about_and_only_that_one() {
        let scratch = Scratch::new();
        let settings = with_a_confirmed_curve(&scratch);
        let mut config = settings.current();
        config.curves.push(backwards("another"));

        let Err(PutError::Warned { issues }) =
            writing(&settings).put(1, config.clone(), "Bediener", false)
        else {
            panic!("a second curve that falls is a new thing to ask about");
        };
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(issues[0].path, "curves[1].points");
        assert_eq!(settings.revision(), 1, "and nothing was written");

        assert_eq!(
            writing(&settings)
                .put(1, config, "Bediener", true)
                .expect("stored once it is meant"),
            2
        );
    }

    /// ADR-0148: a warning is a curve's and not a place's. A confirmed
    /// curve that stands elsewhere in the list - the curve before it
    /// deleted, or the list written in another order, as the setup writes
    /// it - is the same curve and is not asked about again.
    #[test]
    fn a_confirmed_curve_that_moved_is_not_asked_about_again() {
        let scratch = Scratch::new();
        let settings = Settings::new(Store::at(scratch.path()), Config::default());
        let mut config = settings.current();
        config.curves.push(a_curve("pump"));
        config.curves.push(a_curve("case"));
        config.curves.push(backwards("backwards"));
        writing(&settings)
            .put(0, config.clone(), "Bediener", true)
            .expect("stored once it is meant");

        // The curve before it deleted.
        config.curves.remove(0);
        assert_eq!(
            writing(&settings)
                .put(1, config.clone(), "Bediener", false)
                .expect("the same curve at another place"),
            2
        );

        // And the list turned round.
        config.curves.reverse();
        assert_eq!(
            writing(&settings)
                .put(2, config, "Bediener", false)
                .expect("the same curve at the front"),
            3
        );
        assert_eq!(settings.current().curves[0].id(), "backwards");
    }

    /// The other half: another curve that comes to stand where a confirmed
    /// one stood, with the very same points, is another curve - and is
    /// asked about, where a comparison by place would have let it through.
    #[test]
    fn another_curve_in_a_confirmed_ones_place_is_asked_about() {
        let scratch = Scratch::new();
        let settings = with_a_confirmed_curve(&scratch);
        let mut config = settings.current();
        config.curves[0] = backwards("another");

        let Err(PutError::Warned { issues }) = writing(&settings).put(1, config, "Bediener", false)
        else {
            panic!("a curve nobody was asked about");
        };
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(issues[0].path, "curves[0].points", "as the document has it");
    }

    /// The path a finding is compared by names the curve; every other path
    /// is left as it is.
    #[test]
    fn a_curves_finding_is_placed_by_the_curves_identifier() {
        let mut config = Config::default();
        config.curves.push(a_curve("pump"));
        config.curves.push(backwards("backwards"));

        assert_eq!(
            by_curve("curves[1].points", &config),
            "curves[id=backwards].points"
        );
        assert_eq!(by_curve("curves[0]", &config), "curves[id=pump]");
        for other in [
            "curves[7].points",
            "curves[x].points",
            "curves",
            "controls[lpc/x/control/1].params.step_up",
            "",
        ] {
            assert_eq!(by_curve(other, &config), other);
        }
    }

    /// A curve that was confirmed and is changed is a curve to ask about
    /// again: its warning says other numbers.
    #[test]
    fn a_confirmed_curve_that_changes_is_asked_about_again() {
        let scratch = Scratch::new();
        let settings = with_a_confirmed_curve(&scratch);
        let mut config = settings.current();
        let CurveDef::Graph { points, .. } = &mut config.curves[0] else {
            panic!("a graph was stored");
        };
        points[1].percent = 10.0;

        let Err(PutError::Warned { issues }) = writing(&settings).put(1, config, "Bediener", false)
        else {
            panic!("it falls further than what was confirmed");
        };
        assert_eq!(issues.len(), 1, "{issues:?}");
    }

    /// A file from elsewhere is asked about as a whole
    /// ([`Writable::asked_of_the_whole`]): that this machine stores the same
    /// curve is no reason to take the file's unasked.
    #[test]
    fn asked_of_the_whole_a_standing_warning_is_asked_about_as_well() {
        let scratch = Scratch::new();
        let settings = with_a_confirmed_curve(&scratch);
        let config = settings.current();

        let Err(PutError::Warned { issues }) = writing(&settings)
            .asked_of_the_whole()
            .put(1, config, "Bediener", false)
        else {
            panic!("the whole of a file is asked about");
        };
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(settings.revision(), 1);
    }

    /// What the service writes about itself is never held up by a curve
    /// somebody was warned about and kept.
    #[test]
    fn the_service_amends_its_own_facts_through_a_warning() {
        let scratch = Scratch::new();
        let settings = Settings::new(Store::at(scratch.path()), Config::default());
        let mut config = settings.current();
        config.curves.push(CurveDef::Flat {
            id: "still".to_owned(),
            name: "Still".to_owned(),
            profile: "standard".to_owned(),
            percent: 0.0,
            output: hwcockpit_config::Output::Percent,
        });
        config.profiles[0].assignments.insert(
            "mock/board/control/1".to_owned(),
            Mode::Curve {
                curve: "still".to_owned(),
            },
        );
        writing(&settings)
            .put(0, config, "Bediener", true)
            .expect("stored once it is meant");

        let revision = writing(&settings)
            .amend("service", |config| {
                config.active_profile = None;
            })
            .expect("which profile is in force is the service's own business");

        assert_eq!(revision, 2);
        assert_eq!(settings.current().active_profile, None);
    }

    /// The document says what it is; the service says which revision it is.
    #[test]
    fn the_revision_a_client_sends_inside_the_document_is_ignored() {
        let scratch = Scratch::new();
        let settings = Settings::new(Store::at(scratch.path()), Config::default());
        let mut config = settings.current();
        config.revision = 9_000;
        config.curves.push(a_curve("pump"));

        assert_eq!(
            writing(&settings)
                .put(0, config, "Bediener", true)
                .expect("it should go in"),
            1
        );
        assert_eq!(settings.revision(), 1);
    }

    /// The finding in one test.
    ///
    /// The control loop asks `revision()` every pass and every client asks
    /// `change()` every 20 ms. Until this was split in two, a writer held the
    /// same lock from the first look at the configuration until the new one
    /// was in force - across a backup copy, a prune, two flushes and a
    /// durable rename. A slow disk therefore slowed the regulation.
    ///
    /// The writer here blocks in the middle of `amend`, in the very stretch
    /// that used to hold the readers' lock, and the readers must come back
    /// while it does. Put the stretch back under one lock and this test does
    /// not fail - it hangs, which is why the reading is done on a thread of
    /// its own and given a deadline.
    #[test]
    fn a_reader_does_not_wait_for_a_writer() {
        let scratch = Scratch::new();
        let settings = Settings::new(Store::at(scratch.path()), Config::default());

        let (inside, waiting) = std::sync::mpsc::channel();
        let (go, carry_on) = std::sync::mpsc::channel();

        let writer = {
            let settings = settings.clone();
            std::thread::spawn(move || {
                writing(&settings)
                    .amend("service", |config| {
                        inside.send(()).expect("the test is listening");
                        carry_on.recv().expect("the test says when");
                        config.curves.push(a_curve("pump"));
                    })
                    .expect("the change should go in")
            })
        };

        waiting.recv().expect("the writer should get that far");

        let (read, readings) = std::sync::mpsc::channel();
        let reader = {
            let settings = settings.clone();
            std::thread::spawn(move || {
                let seen = (settings.revision(), settings.sealed(), settings.change());
                read.send(seen).expect("the test is listening");
            })
        };

        let seen = readings
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("a reader waited on a writer");
        assert_eq!(seen.0, 0, "the change is not in force yet");
        assert!(seen.1.is_none());
        assert_eq!(seen.2, (0, None));

        go.send(()).expect("the writer is listening");
        assert_eq!(writer.join().expect("the writer"), 1);
        reader.join().expect("the reader");
        assert_eq!(settings.revision(), 1, "and then it is");
    }

    /// The other half of the same change: two writers still queue.
    ///
    /// Dropping the readers' lock for the disk write would be wrong on its
    /// own - two amendments could read the same configuration, and the second
    /// to finish would write the first one away. What keeps that from
    /// happening is the writer's turn, held from the first look until the
    /// result is in force. Take it out and this test loses updates: the
    /// counter ends below its target and the revisions do not match it.
    #[test]
    fn two_writers_do_not_lose_each_other_s_change() {
        const WRITERS: u32 = 4;
        const EACH: u32 = 15;

        let scratch = Scratch::new();
        let settings = Settings::new(Store::at(scratch.path()), Config::default());

        let hands: Vec<_> = (0..WRITERS)
            .map(|_| {
                let settings = settings.clone();
                std::thread::spawn(move || {
                    for _ in 0..EACH {
                        writing(&settings)
                            .amend("service", |config| {
                                config.general.history_minutes += 1;
                            })
                            .expect("the change should go in");
                    }
                })
            })
            .collect();
        for hand in hands {
            hand.join().expect("a writer");
        }

        let config = settings.current();
        assert_eq!(
            config.general.history_minutes,
            Config::default().general.history_minutes + WRITERS * EACH,
            "an amendment was read and written away"
        );
        assert_eq!(config.revision, u64::from(WRITERS * EACH));
    }

    /// A configuration of a newer format than this build reads (ADR-0231).
    fn a_newer_file() -> String {
        let mut value = serde_json::to_value(Config::default()).expect("the defaults");
        value["schema_version"] = serde_json::json!(hwcockpit_config::CURRENT_SCHEMA_VERSION + 1);
        value.to_string()
    }

    /// A file written by a newer version seals the configuration with a code of
    /// its own, `too_new`, and the formats - not as damaged (ADR-0231). The
    /// file stays as it is.
    #[test]
    fn a_file_of_a_newer_format_is_sealed_as_too_new() {
        let scratch = Scratch::new();
        let store = Store::at(scratch.path());
        let newer = a_newer_file();
        std::fs::write(store.path(), &newer).expect("writable");

        let problem = store.load().expect_err("a newer format is not read");
        let sealed = Sealed::of(&problem);
        assert_eq!(sealed.code(), "too_new");
        assert_eq!(
            sealed.too_new,
            Some(Newer {
                found: hwcockpit_config::CURRENT_SCHEMA_VERSION + 1,
                known: hwcockpit_config::CURRENT_SCHEMA_VERSION,
            })
        );
        assert_eq!(
            std::fs::read_to_string(store.path()).expect("readable"),
            newer,
            "left exactly as it was found"
        );

        // Anything else that cannot be read is said as before.
        std::fs::write(store.path(), b"{ this is not json").expect("writable");
        let damaged = Sealed::of(&store.load().expect_err("damaged"));
        assert_eq!(damaged.code(), "unreadable");
        assert_eq!(damaged.too_new, None);
    }

    /// The copy kept before a newer version moved the format on is offered
    /// as the way back - listed with the backups, with its format - and put
    /// back the way a backup is: through the seal, the newer file set aside
    /// rather than overwritten (ADR-0231; ADR-0069).
    #[test]
    fn the_copy_of_the_older_format_is_the_way_back() {
        let scratch = Scratch::new();
        let store = Store::at(scratch.path());
        let mut older = Config::default();
        older.curves.push(a_curve("from-before"));
        older.revision = 7;
        store
            .keep_format(
                hwcockpit_config::CURRENT_SCHEMA_VERSION,
                hwcockpit_config::to_json(&older)
                    .expect("serialises")
                    .as_bytes(),
            )
            .expect("kept");
        std::fs::write(store.path(), a_newer_file()).expect("writable");
        let settings =
            Settings::sealed_by(store.clone(), Sealed::of(&store.load().expect_err("newer")));

        let (taken, format) = settings.way_back().expect("a way back");
        assert_eq!(format, hwcockpit_config::CURRENT_SCHEMA_VERSION);
        let listed = settings.backups();
        let copy = listed
            .iter()
            .find(|copy| copy.format == Some(format))
            .expect("listed with the backups");
        assert_eq!(
            (copy.taken, copy.revision, copy.curves),
            (taken, Some(7), Some(1))
        );

        let config = settings
            .read_backup(taken, Some(format))
            .expect("the copy reads");
        let (_, aside) = settings
            .replacing()
            .restore(config, "Verwalter")
            .expect("put back through the seal");
        assert!(settings.sealed().is_none(), "the seal is spent");
        assert_eq!(settings.current().curves.len(), 1);
        let aside = aside.expect("the newer file was set aside");
        assert!(
            std::fs::read_to_string(aside)
                .expect("still there")
                .contains("schema_version"),
            "the newer file is kept, not overwritten"
        );
    }

    /// The copy of an older format is outside the pruning of the backups:
    /// however many changes follow, it stays (ADR-0231). A second copy of the
    /// same format replaces the first - the newest file of each format is the
    /// one kept.
    #[test]
    fn the_copy_of_an_older_format_is_never_pruned() {
        let scratch = Scratch::new();
        let store = Store::at(scratch.path());
        store.keep_format(1, b"first").expect("kept");
        store.keep_format(1, b"second").expect("kept again");
        for _ in 0..KEEP_BACKUPS + 3 {
            store.save(&Config::default()).expect("writable");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let kept = scratch.path().join("config.v1.json");
        assert_eq!(std::fs::read(&kept).expect("still there"), b"second");

        // A store that may not write keeps nothing (ADR-0221).
        let reading = Store::reading(scratch.path());
        assert!(matches!(
            reading.keep_format(1, b"third"),
            Err(StoreError::Unsecured { .. })
        ));
        assert_eq!(std::fs::read(&kept).expect("unchanged"), b"second");
    }

    /// A copy of a format newer than this build reads is no way back for
    /// it, and a damaged copy is none either.
    #[test]
    fn no_way_back_is_offered_that_this_build_cannot_read() {
        let scratch = Scratch::new();
        let store = Store::at(scratch.path());
        store
            .keep_format(
                hwcockpit_config::CURRENT_SCHEMA_VERSION + 1,
                a_newer_file().as_bytes(),
            )
            .expect("kept");
        assert_eq!(store.way_back(), None);
        store
            .keep_format(hwcockpit_config::CURRENT_SCHEMA_VERSION, b"{ damaged")
            .expect("kept");
        assert_eq!(store.way_back(), None);
    }

    /// What a client is told about a file names no path.
    #[test]
    fn a_client_is_told_what_went_wrong_without_the_path() {
        let path = r"C:\ProgramData\HardwareCockpit\config.json".to_owned();
        let problems = [
            StoreError::File {
                path: path.clone(),
                source: std::io::Error::from(std::io::ErrorKind::PermissionDenied),
            },
            StoreError::TooLarge {
                path: path.clone(),
                size: 9_000_000,
            },
            StoreError::Untrusted {
                path: path.clone(),
                why: "it belongs to another account".to_owned(),
            },
            StoreError::Unusable {
                path: path.clone(),
                source: hwcockpit_config::ConfigError::TooNew {
                    found: 9,
                    supported: 2,
                },
            },
        ];
        for problem in &problems {
            assert!(problem.to_string().contains(&path), "the log keeps it");
            let told = problem.without_path();
            assert!(!told.contains("ProgramData"), "{told}");
            assert_ne!(told, "");
        }
    }
}
