// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The saved original hardware state, on disk.
//!
//! Rule 1 says the original state is captured before the first write. This
//! module is what makes that survive the process: a service that saved a fan
//! output's registers and then crashed would, on its next start, read the
//! registers it had written itself and call that the original. The fan would
//! stay in manual mode until the next cold boot, at whatever duty the crash
//! left behind, and nobody would be told
//! (`docs/02-architecture/security-model.md`, 2.1).
//!
//! # What the file is worth, and for how long
//!
//! Exactly one boot. The saved bytes describe registers as the firmware left
//! them at that boot; after the next one the firmware has set them again, and
//! writing the old bytes back would restore a state that is no longer the one
//! the service displaced. So the file carries the boot it belongs to, and a
//! file from any other boot is discarded unread.
//!
//! A damaged file cannot say its boot. Its last write time can say part of it:
//! a file last written before the current boot began was written by no run of
//! this boot, and after the restart the firmware took every output back, so it
//! is set aside as a readable file of an earlier boot is (ADR-0239). A damaged
//! file written during this boot, or one whose write time or the boot's start
//! cannot be read, still blocks the run (ADR-0223).
//!
//! # What this module does not do
//!
//! Interpret. The bytes pass through as they came from the backend, and the
//! only things checked are that the file is the service's own, current and
//! well formed.
//! `kind` tells the backend whether the shape is one it knows. A store that
//! understood registers would have to be taught every chip.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use hwcockpit_engine::Backends;
use hwcockpit_engine::backend::{BackendError, OriginalState};
use hwcockpit_engine::model::{ControlId, Duty};
use hwcockpit_platform::BootIdentity;
use serde::{Deserialize, Serialize};

use crate::eventlog::{Event, report};

/// Version of this file format.
///
/// Raised whenever the meaning of a field changes. A service refuses a file of
/// another version rather than reading the parts it recognises: a partly
/// understood original state is the one thing worse than none.
const SCHEMA_VERSION: u32 = 1;

/// Largest file this reads, in bytes.
///
/// A few hundred controls with a handful of registers each stay far below it.
/// The limit is there so a damaged file cannot be read into memory unbounded
/// (`security-model.md`, 3.1).
const SIZE_LIMIT: u64 = 256 * 1024;

/// How far before the boot's start a damaged file's last write must lie to
/// count as written before the boot (ADR-0239).
///
/// The start is reckoned - the wall clock less the uptime, read a moment
/// apart - and a write time has its own rounding; the readable file allows the
/// reckoned identity the same two seconds
/// (`hwcockpit_platform::BootIdentity::same_boot`). A doubt counts as this
/// boot, which is the side ADR-0223 is on. No run writes the file within
/// seconds of the machine starting, nor in the seconds a shutdown and a start
/// lie apart.
const BEFORE_BOOT_MARGIN: Duration = Duration::from_secs(2);

/// What a read found.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Loaded {
    /// No file. Nothing was written in this boot, so there is nothing to undo.
    Nothing,
    /// A file from this boot, with everything it held.
    Saved(Vec<(ControlId, OriginalState)>),
    /// A file from another boot. Its bytes describe a machine state that no
    /// longer exists.
    Stale {
        /// The boot the file belongs to, for the log.
        boot_id: u64,
    },
    /// A damaged file, last written before the current boot began
    /// (ADR-0239). Which boot it names cannot be read, but no run of this
    /// boot wrote it, and the restart took back whatever it named.
    DamagedStale {
        /// What is wrong with it, for the log.
        problem: String,
    },
    /// A file in folders that are not the service's, left unread (ADR-0260).
    /// The service writes its state only into the folder it made its own, so
    /// this is not one of its records.
    Unvouched,
}

/// Why reading or writing the state failed.
#[derive(Debug, thiserror::Error)]
pub(crate) enum StoreError {
    /// The directory could not be determined.
    #[error("the state directory is unavailable: {0}")]
    Location(#[from] hwcockpit_platform::PlatformError),
    /// `state\` was not made the service's own, so nothing is written there
    /// (ADR-0221).
    #[error("{path} is not written: the data directory could not be made the service's own")]
    Unsecured {
        /// The file involved.
        path: String,
    },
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
    /// The file may not be believed: it is a link, or belongs to an account
    /// that is neither this service nor the administrators.
    #[error("{path} is not trusted: {why}")]
    Untrusted {
        /// The file involved.
        path: String,
        /// Why not.
        why: String,
    },
    /// The file is not one this build can read.
    #[error("{path} cannot be read: {problem}")]
    Malformed {
        /// The file involved.
        path: String,
        /// What is wrong with it.
        problem: String,
    },
}

/// The state file, and the boot it is judged against.
#[derive(Debug)]
pub(crate) struct Store {
    path: PathBuf,
    boot: BootIdentity,
    /// When the current boot began, as Windows reckons it
    /// (`hwcockpit_platform::boot_started`); `None` where it could not be
    /// worked out. Held against a damaged file's last write time (ADR-0239).
    started: Option<SystemTime>,
    /// Whether `state\` is the service's own and may be written to
    /// (ADR-0221). A store that may not refuses to save, clear or set aside.
    writable: bool,
    /// Whether a file found here may be believed at all: always in a store that
    /// may write, and in one that only reads where the data directory and
    /// `state\` are the service's as well (ADR-0260). A store that may not
    /// reads nothing and reports a file as [`Loaded::Unvouched`].
    believed: bool,
}

impl Store {
    /// The store at the documented place, `state\restore.json` under the data
    /// directory (ADR-0008) - in the `state` folder preparing made the
    /// service's own (`folders::own`, ADR-0221).
    ///
    /// Where there is none, a store that only reads: nothing is written,
    /// removed or moved, and a file there is read only where the data directory
    /// and `state\` are the service's as well (ADR-0260) and the file passes
    /// the check of its owner (`open_trusted`). In folders another account made
    /// it is not read at all: a file keeps its owner when it is moved, so its
    /// owner says nothing about who put it there, and what it names would be
    /// written into the chip at the hand-back. Such a run takes nothing over
    /// (`control::unarmed`), so it has nothing to save.
    pub(crate) fn open() -> Result<Self, StoreError> {
        let boot = hwcockpit_platform::boot_identity();
        if let Some(own) = crate::folders::own() {
            return Ok(Self::of(own.state.join("restore.json"), boot));
        }
        let root = hwcockpit_platform::data_dir()?;
        let state = root.join("state");
        let believed = hwcockpit_platform::folder::owned_by_the_service(&root)
            && hwcockpit_platform::folder::owned_by_the_service(&state);
        Ok(Self {
            writable: false,
            believed,
            ..Self::of(state.join("restore.json"), boot)
        })
    }

    /// A store at a given path, judged against a given boot.
    ///
    /// Both are parameters so that tests can use a directory of their own and
    /// a boot they choose. A test that had to reboot the machine to reach the
    /// stale case would never be run.
    pub(crate) fn of(path: PathBuf, boot: BootIdentity) -> Self {
        Self {
            path,
            boot,
            started: hwcockpit_platform::boot_started(),
            writable: true,
            believed: true,
        }
    }

    /// The same store, with the boot begun at a given moment, or at none
    /// that could be read (ADR-0239).
    #[cfg(test)]
    pub(crate) fn started_at(self, started: Option<SystemTime>) -> Self {
        Self { started, ..self }
    }

    /// The same store, refusing every write (ADR-0221).
    #[cfg(test)]
    pub(crate) fn only_reading(self) -> Self {
        Self {
            writable: false,
            ..self
        }
    }

    /// The same store, reading nothing it finds: one that only reads, in
    /// folders that are not the service's (ADR-0260).
    #[cfg(test)]
    pub(crate) fn unbelieved(self) -> Self {
        Self {
            writable: false,
            believed: false,
            ..self
        }
    }

    /// The refusal of a store that may not write.
    fn unsecured(&self) -> Result<(), StoreError> {
        if self.writable {
            return Ok(());
        }
        Err(StoreError::Unsecured {
            path: self.display(),
        })
    }

    /// A store judged against a boot named only by the reckoned identity.
    ///
    /// What every test used before ADR-0058, and what a machine without the
    /// system's counter still has.
    #[cfg(test)]
    pub(crate) fn at(path: PathBuf, reckoned: u64) -> Self {
        Self::of(
            path,
            BootIdentity {
                counter: None,
                reckoned,
            },
        )
    }

    /// Where the file is.
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// Whether the store may write: not in a run whose data directory is not
    /// the service's own (ADR-0221).
    pub(crate) fn writable(&self) -> bool {
        self.writable
    }

    /// Reads what an earlier run of this boot saved.
    ///
    /// A file from another boot is reported as [`Loaded::Stale`] and left
    /// alone. Deleting it is the caller's decision, because it is the caller
    /// that knows whether this run may change anything. So is a damaged file
    /// last written before this boot began, as [`Loaded::DamagedStale`]
    /// (ADR-0239); a damaged file of this boot is an error.
    pub(crate) fn load(&self) -> Result<Loaded, StoreError> {
        // Not read at all in folders that are not the service's (ADR-0260):
        // whether a file is there is all that is asked. One that cannot be
        // asked counts as there - the doubt falls on the side of handing
        // nothing back and saying so.
        if !self.believed {
            return match std::fs::symlink_metadata(&self.path) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Loaded::Nothing),
                _ => Ok(Loaded::Unvouched),
            };
        }

        // Judged before it is read. These are bytes this service writes back to
        // a chip; a file another account put here is not a record of anything
        // this service did, and is treated like one that cannot be read -
        // nothing is written this run (`security-model.md`, 2.1). Judged and
        // read through one handle: judging by one and reading by the path again
        // left a moment in which the file could be swapped for another, and the
        // other one was what got read.
        let file = match hwcockpit_platform::folder::open_trusted(&self.path) {
            Ok(hwcockpit_platform::folder::Opened::Trusted(file)) => file,
            Ok(hwcockpit_platform::folder::Opened::Missing) => return Ok(Loaded::Nothing),
            Ok(hwcockpit_platform::folder::Opened::Untrusted(why)) => {
                return Err(StoreError::Untrusted {
                    path: self.display(),
                    why: why.to_string(),
                });
            }
            Err(problem) => {
                return Err(StoreError::Untrusted {
                    path: self.display(),
                    why: format!("it cannot be checked: {problem}"),
                });
            }
        };

        let metadata = file.metadata().map_err(|source| StoreError::File {
            path: self.display(),
            source,
        })?;
        match self.read(&file, metadata.len()) {
            Err(damage) if damaged(&damage) && self.before_boot(metadata.modified().ok()) => {
                Ok(Loaded::DamagedStale {
                    problem: damage.to_string(),
                })
            }
            read => read,
        }
    }

    /// Whether a file last written at `written` was written before the current
    /// boot began, by more than [`BEFORE_BOOT_MARGIN`] (ADR-0239). `false`
    /// where either time is unknown: the doubt falls on the side of ADR-0223.
    fn before_boot(&self, written: Option<SystemTime>) -> bool {
        match (written, self.started) {
            (Some(written), Some(started)) => written
                .checked_add(BEFORE_BOOT_MARGIN)
                .is_some_and(|written| written < started),
            _ => false,
        }
    }

    /// Reads and checks the file opened and judged by [`Self::load`], of
    /// `size` bytes.
    fn read(&self, file: &std::fs::File, size: u64) -> Result<Loaded, StoreError> {
        if size > SIZE_LIMIT {
            return Err(StoreError::TooLarge {
                path: self.display(),
                size,
            });
        }
        // No further than the limit, should the file grow meanwhile: what is
        // cut off then does not parse, and is refused as any damaged file is.
        let mut text = String::new();
        std::io::Read::read_to_string(&mut std::io::Read::take(file, SIZE_LIMIT), &mut text)
            .map_err(|source| StoreError::File {
                path: self.display(),
                source,
            })?;

        let document: Document =
            serde_json::from_str(&text).map_err(|error| StoreError::Malformed {
                path: self.display(),
                problem: error.to_string(),
            })?;

        if document.schema_version != SCHEMA_VERSION {
            return Err(StoreError::Malformed {
                path: self.display(),
                problem: format!(
                    "written in format version {}, this build reads {SCHEMA_VERSION}",
                    document.schema_version
                ),
            });
        }

        let saved = BootIdentity {
            counter: document.boot_counter,
            reckoned: document.boot_id,
        };
        if !self.boot.same_boot(saved) {
            return Ok(Loaded::Stale {
                boot_id: document.boot_id,
            });
        }

        let mut states = Vec::with_capacity(document.controls.len());
        for (id, entry) in document.controls {
            let control = ControlId::new(id.clone()).map_err(|error| StoreError::Malformed {
                path: self.display(),
                problem: format!("{id} is not a usable identifier: {error}"),
            })?;
            states.push((control, entry.into_state()));
        }
        Ok(Loaded::Saved(states))
    }

    /// Writes the given states, replacing whatever was there.
    ///
    /// An empty set removes the file: no saved bytes means nothing is being
    /// driven, and a file claiming otherwise would send the next start looking
    /// for hardware to hand back.
    pub(crate) fn save(&self, states: &[(ControlId, OriginalState)]) -> Result<(), StoreError> {
        self.unsecured()?;
        if states.is_empty() {
            return self.clear();
        }

        let document = Document {
            schema_version: SCHEMA_VERSION,
            boot_id: self.boot.reckoned,
            boot_counter: self.boot.counter,
            controls: states
                .iter()
                .map(|(control, state)| (control.as_str().to_owned(), Entry::of(state)))
                .collect(),
        };
        let text =
            serde_json::to_string_pretty(&document).map_err(|error| StoreError::Malformed {
                path: self.display(),
                problem: error.to_string(),
            })?;

        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| StoreError::File {
                path: parent.display().to_string(),
                source,
            })?;
        }

        // Written beside the file and renamed over it. A power cut halfway
        // through a direct write would leave a truncated file, and a truncated
        // original state is indistinguishable from a complete one that happens
        // to be short.
        //
        // Both steps wait for the disk, the same way the configuration does.
        // The consequence here is smaller - a power cut is a new boot, and a
        // file from another boot is set aside unread (ADR-0058) - but "smaller"
        // is not "none": the crash that matters is the one where the machine
        // comes back up in the same boot, and then these bytes are the only
        // record of how the fans stood.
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

    /// Removes the file.
    ///
    /// Called once everything has been handed back. Succeeds when there is no
    /// file: the state it would describe is gone either way, and that is the
    /// condition this reports.
    pub(crate) fn clear(&self) -> Result<(), StoreError> {
        self.unsecured()?;
        match std::fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(source) => Err(StoreError::File {
                path: self.display(),
                source,
            }),
        }
    }

    /// Moves the file out of the way instead of removing it.
    ///
    /// For a file this run may not use (ADR-0058). Its bytes describe a
    /// machine state that no longer exists, so nothing here may act on them -
    /// but they are also the only record of how the hardware stood before an
    /// earlier run took it over, and the person who wants to know that is
    /// precisely the "next reader" this module used to delete the file for.
    /// Renamed, so that it cannot be picked up by accident and can still be
    /// read by somebody who goes looking.
    ///
    /// Named by the second, like the configuration backups (`settings.rs`,
    /// `keep_a_copy`), and for the same reason: no date formatting in the
    /// service. Unlike those, a name that is taken is **not** overwritten. Two
    /// files from one second describe the same displaced state, and the one
    /// already there was written closer to it.
    ///
    /// `Ok(None)` means there was nothing to move.
    pub(crate) fn set_aside(&self) -> Result<Option<PathBuf>, StoreError> {
        self.unsecured()?;
        if !self.path.exists() {
            return Ok(None);
        }

        let when = SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        // Built from the whole path rather than from its file name, so that
        // nothing has to guess a name when the path has none.
        let named = |suffix: &str| -> PathBuf {
            let mut name = self.path.clone().into_os_string();
            name.push(suffix);
            PathBuf::from(name)
        };

        let mut aside = named(&format!(".stale-{when}"));
        // A bound, not a loop that could run forever: a directory holding a
        // hundred files from the same second is a fault of its own, and one
        // more of them is not what needs reporting then.
        for attempt in 1..100u32 {
            if !aside.exists() {
                break;
            }
            aside = named(&format!(".stale-{when}-{attempt}"));
        }

        std::fs::rename(&self.path, &aside).map_err(|source| StoreError::File {
            path: aside.display().to_string(),
            source,
        })?;
        Ok(Some(aside))
    }

    fn display(&self) -> String {
        self.path.display().to_string()
    }
}

/// Whether a failed read says the file is damaged - cut off, garbled, too
/// large, of a format or with an identifier this build cannot read - rather
/// than that it could not be reached or may not be believed (ADR-0239).
///
/// Only a damaged file is held against the boot's start. A file that is not
/// trusted is about who put it there, not when; one that could not be read
/// at all says nothing of its contents.
fn damaged(error: &StoreError) -> bool {
    match error {
        StoreError::TooLarge { .. } | StoreError::Malformed { .. } => true,
        // Bytes that are not text: `read_to_string` refuses them so.
        StoreError::File { source, .. } => source.kind() == std::io::ErrorKind::InvalidData,
        StoreError::Location(_) | StoreError::Unsecured { .. } | StoreError::Untrusted { .. } => {
            false
        }
    }
}

/// The file, as it is stored.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    /// Format version, see [`SCHEMA_VERSION`].
    schema_version: u32,
    /// When this boot started, as a Unix timestamp worked out from the clock.
    ///
    /// Written by every build there has ever been, and still written, because
    /// it is what a machine without the system's counter has - and because a
    /// file this build wrote must stay readable by one that only has this
    /// (ADR-0058).
    boot_id: u64,
    /// The counter the system raises at every start, where this machine has
    /// one.
    ///
    /// Absent in a file from a build before ADR-0058, and on a machine where
    /// the value could not be read. Then the comparison falls back on `boot_id`
    /// and its tolerance, which is what a clock that jumps can split in two,
    /// and the reason this field exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    boot_counter: Option<u64>,
    /// One entry per control, keyed by its identifier.
    ///
    /// Sorted, because a file whose order changes between writes is harder to
    /// compare than it needs to be.
    controls: BTreeMap<String, Entry>,
}

/// The original state of one control, as it is stored.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    /// Shape of the bytes, as the backend named it.
    kind: String,
    /// The saved bytes, in the order they were read.
    bytes: Vec<Cell>,
}

impl Entry {
    fn of(state: &OriginalState) -> Self {
        Self {
            kind: state.kind.clone(),
            bytes: state
                .bytes
                .iter()
                .map(|(address, value)| Cell(*address, *value))
                .collect(),
        }
    }

    fn into_state(self) -> OriginalState {
        OriginalState {
            kind: self.kind,
            bytes: self
                .bytes
                .into_iter()
                .map(|cell| (cell.0, cell.1))
                .collect(),
        }
    }
}

/// One saved byte and the register it came from.
#[derive(Debug, Clone, Copy)]
struct Cell(u32, u8);

/// Written as one string per register, `0x0109=0x9E`.
///
/// Hexadecimal because that is how every register is documented: whoever opens
/// this file is holding it against a register dump or against
/// `docs/03-hardware/super-io.md`, and should not have to turn 265 into
/// `0x109` first. One line per register for the same reason - the file is read
/// when something has gone wrong, which is the worst moment to scroll.
impl Serialize for Cell {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&format!("0x{:04X}=0x{:02X}", self.0, self.1))
    }
}

impl<'de> Deserialize<'de> for Cell {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        let (address, value) = text.split_once('=').ok_or_else(|| {
            serde::de::Error::custom(format!("{text} is not a register and a byte"))
        })?;

        let address = parse_hex::<D>(address)?;
        let value = parse_hex::<D>(value)?;
        #[expect(
            clippy::map_err_ignore,
            reason = "the message carries the value that does not fit a byte, which is all the conversion's error says"
        )]
        let value = u8::try_from(value).map_err(|_| {
            serde::de::Error::custom(format!("0x{value:X} in {text} does not fit in a byte"))
        })?;
        Ok(Self(address, value))
    }
}

/// Reads `0x…`, or a bare hexadecimal number.
///
/// Everything in the file is hexadecimal, including a value that happens to
/// look decimal: `109` is 0x109. Mixing notations in one file would make every
/// number ambiguous. Anything that is not hexadecimal at all is rejected
/// rather than guessed at.
fn parse_hex<'de, D: serde::Deserializer<'de>>(text: &str) -> Result<u32, D::Error> {
    let digits = text.strip_prefix("0x").unwrap_or(text);
    u32::from_str_radix(digits, 16)
        .map_err(|error| serde::de::Error::custom(format!("{text} is not a register: {error}")))
}

/// The only path through which this service writes to hardware.
///
/// Rule 1 as a sequence instead of a comment: save, persist, write. A duty
/// whose original state is not on disk does not reach the hardware, because
/// the step that would send it fails first.
///
/// It also settles what an unreadable state file means. Not "nothing was
/// written" - that is the reading a service would prefer and the one that
/// leaves fans in manual mode. It means this run does not write at all.
#[derive(Debug)]
pub(crate) struct Driver {
    store: Store,
    /// What the file currently holds, so it is rewritten only when it changes.
    /// Sorted by control, as the file is.
    persisted: Vec<(ControlId, OriginalState)>,
    /// The states the file held at the start that no backend would take
    /// ([`Start::Adopted`], `refused`).
    ///
    /// Kept in the file for the rest of the run, whatever the backends save:
    /// each is a control this build cannot hand back, and the file is its
    /// only record. Until 2026-10-19 the first save after the start dropped
    /// them; with the file brought in line every pass ([`Driver::settle`])
    /// that would have been the first pass.
    refused: Vec<(ControlId, OriginalState)>,
    /// Why writing is refused this run, if it is.
    blocked: Option<String>,
}

/// Why a run that left a file from an earlier boot where it was writes nothing
/// to the state file (ADR-0222).
const STALE_LEFT: &str = "the data directory is not the service's own, so the file from an earlier boot stays where it is";

/// Why a run that left a file in folders that are not the service's unread
/// writes nothing and hands nothing back from it (ADR-0260); the reason
/// `--restore-only` and `--uninstall` end with `data_directory_unsafe` for
/// (`recovery.rs`).
pub(crate) const UNVOUCHED_LEFT: &str = "the data directory is not the service's own, so the saved state in it is not believed and stays where it is unread";

/// What the state file held when the service started.
#[derive(Debug)]
pub(crate) enum Start {
    /// No file. Nothing was left driven.
    Fresh,
    /// States an earlier run of this boot saved, now held by their backends.
    Adopted {
        /// The controls that came back under the service's control.
        controls: Vec<ControlId>,
        /// States that no backend would take, with the reason.
        ///
        /// Each of these is a control this service cannot hand back. Its entry
        /// stays in the file rather than being dropped, because the file is
        /// then the only remaining trace of it.
        refused: Vec<(ControlId, String)>,
    },
    /// A file from an earlier boot in a store that may not write, left where it
    /// is and unread (ADR-0222): it names nothing to hand back, since the
    /// firmware has set those registers since the boot (ADR-0058), and moving
    /// it aside would be a write.
    LeftStale {
        /// The boot it belonged to.
        boot_id: u64,
    },
    /// A file from an earlier boot, moved aside unread (ADR-0058).
    SetAside {
        /// The boot it belonged to.
        boot_id: u64,
        /// Where it was moved to, so that it can be named to whoever wants to
        /// know how the hardware stood. `None` when it was gone by the time
        /// this ran.
        kept: Option<String>,
    },
    /// A damaged file last written before this boot began, moved aside
    /// (ADR-0239): no run of this boot wrote it, and the restart took back
    /// whatever it named, so the run starts as after a file of an earlier
    /// boot.
    DamagedSetAside {
        /// What is wrong with it.
        problem: String,
        /// Where it was moved to; `None` when it was gone by then.
        kept: Option<String>,
    },
    /// The same, in a store that may not write: left where it is (ADR-0222), as
    /// [`Start::LeftStale`] is.
    LeftDamaged {
        /// What is wrong with it.
        problem: String,
    },
    /// A file in folders that are not the service's, left where it is and
    /// unread (ADR-0260): nothing adopted, nothing handed back from it.
    LeftUnvouched,
    /// The file could not be read. Nothing will be written this run.
    Blocked(String),
}

/// What a [`Driver::pause_apart`] could not do.
#[derive(Debug, Default)]
pub(crate) struct Paused {
    /// The controls the backend could not hand back: still taken over.
    pub(crate) unreturned: Vec<(ControlId, BackendError)>,
    /// The controls back with their board whose saved state the backend
    /// would not take again afterwards.
    pub(crate) unkept: Vec<(ControlId, BackendError)>,
}

/// Why a write did not happen.
#[derive(Debug, thiserror::Error)]
pub(crate) enum DriveError {
    /// Writing is refused for this whole run.
    #[error("nothing may be written this run: {0}")]
    Blocked(String),
    /// The machine is on its way into suspend.
    ///
    /// Separate from [`DriveError::Blocked`] because it passes: the run is
    /// fine, the machine is not awake. Reporting it as a blocked run would
    /// have whoever reads the log looking for a damaged state file.
    #[error("the machine is suspending - nothing is taken over now")]
    Suspending,
    /// The machine has woken and the chip has not been looked at yet.
    ///
    /// The firmware may have reset it while it slept (ADR-0067), and the look
    /// that tells whether the saved state still describes it belongs before the
    /// first write - or the write would be taken for what the board wanted.
    /// Passes at the control loop's next pass.
    #[error("the machine has just woken - nothing is written before the chip has been looked at")]
    Waking,
    /// Everything has been handed to the firmware until somebody says otherwise
    /// (`controls.release_all`, ADR-0037).
    ///
    /// Like [`DriveError::Suspending`] and for the same reason: the run is
    /// fine and the hardware is fine, somebody has simply asked for hands
    /// off. A calibration that starts here is refused with this rather than
    /// with a fault.
    #[error("every control has been handed back until the regulation is resumed")]
    Released,
    /// Another program wrote to this output, so it went back to the firmware
    /// and stays there until somebody says otherwise (ADR-0065).
    ///
    /// Not a fault of the hardware and not of the request. The output is in
    /// the safest place it can be - with its board - and the one thing that
    /// must not happen is this service taking it back on its own: from the
    /// first foreign write on, the bytes it saved are no longer the ones the
    /// other program expects to find.
    #[error("{0} is with its firmware: another program wrote to it")]
    Displaced(String),
    /// Its writes kept failing for longer than the watchdog's patience, so it
    /// was handed to its firmware - or, where that failed too, run at full -
    /// and is not driven until somebody takes it back (ADR-0223).
    ///
    /// Like [`DriveError::Displaced`] it holds until `controls.reclaim`: an
    /// output whose writes failed for a while is one a short fault may have
    /// left, and one a broken register may have left, and the service cannot
    /// tell the two apart from here.
    #[error(
        "{0} cannot be driven: its writes kept failing, and it is not driven until it is taken back"
    )]
    Undriveable(String),
    /// The control loop stalled and has not yet shown that it works again.
    #[error("the control loop is still recovering - {cycles} more cycles before taking over")]
    Recovering {
        /// How many good cycles are still wanted.
        cycles: u32,
    },
    /// The original state could not be stored, so nothing was written.
    #[error("{control} was not written: its original state could not be stored: {source}")]
    NotStored {
        /// The control that was not written.
        control: String,
        /// What went wrong.
        #[source]
        source: StoreError,
    },
    /// The control is back with its hardware, but the file still names it.
    #[error("{control} is back with its hardware, but the state file still lists it: {source}")]
    NotCleared {
        /// The control that was handed back.
        control: String,
        /// What went wrong.
        #[source]
        source: StoreError,
    },
    /// The backend refused.
    #[error(transparent)]
    Backend(#[from] BackendError),
}

impl Driver {
    /// Reads the store and settles what this run may do.
    ///
    /// Adopting happens before anything else runs: the hardware may still be
    /// driven from a run that ended badly, and reading its registers now would
    /// record that as the original state.
    pub(crate) fn start(store: Store, backends: &mut Backends) -> (Self, Start) {
        let mut kept = Vec::new();
        let (persisted, blocked, start) = match store.load() {
            Ok(Loaded::Nothing) => (Vec::new(), None, Start::Fresh),
            // A store that may not write leaves it where it is (ADR-0222). The
            // run writes nothing either way, so it is blocked for writing as
            // before - but it is not blocked over a file that names nothing,
            // which would stop an uninstallation for no fan.
            Ok(Loaded::Stale { boot_id }) if !store.writable() => (
                Vec::new(),
                Some(STALE_LEFT.to_owned()),
                Start::LeftStale { boot_id },
            ),
            Ok(Loaded::DamagedStale { problem }) if !store.writable() => (
                Vec::new(),
                Some(STALE_LEFT.to_owned()),
                Start::LeftDamaged { problem },
            ),
            // Never one of the service's records (ADR-0260): it writes only
            // into the folder it made its own. Blocked for writing, as every
            // run of a store that may not write is.
            Ok(Loaded::Unvouched) => (
                Vec::new(),
                Some(UNVOUCHED_LEFT.to_owned()),
                Start::LeftUnvouched,
            ),
            // Set aside like a readable file of an earlier boot (ADR-0239).
            // Kept rather than deleted for the same reason: it is still the
            // only record of how an earlier boot's run found the hardware.
            // A failure blocks the run, as there.
            Ok(Loaded::DamagedStale { problem }) => match store.set_aside() {
                Ok(kept) => (
                    Vec::new(),
                    None,
                    Start::DamagedSetAside {
                        problem,
                        kept: kept.map(|path| path.display().to_string()),
                    },
                ),
                Err(error) => {
                    let reason = error.to_string();
                    (Vec::new(), Some(reason.clone()), Start::Blocked(reason))
                }
            },
            Ok(Loaded::Stale { boot_id }) => {
                // Moved aside rather than deleted (ADR-0058). Nothing here may
                // use it - but somebody whose fans are stuck in manual mode
                // wants to know what was in it, and deleting it was the one
                // way to make sure nobody ever could.
                //
                // A failure still blocks this run, and that is not about the
                // stale file: a store that cannot be written is a store the
                // original state cannot be saved into, and rule 1 forbids
                // writing to hardware without it.
                match store.set_aside() {
                    Ok(kept) => (
                        Vec::new(),
                        None,
                        Start::SetAside {
                            boot_id,
                            kept: kept.map(|path| path.display().to_string()),
                        },
                    ),
                    Err(error) => {
                        let reason = error.to_string();
                        (Vec::new(), Some(reason.clone()), Start::Blocked(reason))
                    }
                }
            }
            Ok(Loaded::Saved(states)) => {
                let mut controls = Vec::new();
                let mut refused = Vec::new();
                for (control, state) in &states {
                    match backends.adopt(control, state) {
                        Ok(()) => controls.push(control.clone()),
                        Err(error) => {
                            kept.push((control.clone(), state.clone()));
                            refused.push((control.clone(), error.to_string()));
                        }
                    }
                }
                (sorted(states), None, Start::Adopted { controls, refused })
            }
            Err(error) => {
                let reason = error.to_string();
                (Vec::new(), Some(reason.clone()), Start::Blocked(reason))
            }
        };

        (
            Self {
                store,
                persisted,
                refused: kept,
                blocked,
            },
            start,
        )
    }

    /// Where the state is kept, for the log.
    pub(crate) fn path(&self) -> &Path {
        self.store.path()
    }

    /// Whether this run may write nothing because the state file could not
    /// be read, or could not be set aside ([`Start::Blocked`]) - the state
    /// ADR-0223 calls "the saved hardware state unreadable at the start" (C).
    ///
    /// Not for a file of an earlier boot left where it is in a data
    /// directory that is not the service's own ([`Start::LeftStale`]): that
    /// run is held for its data directory (ADR-0221), and nothing of an
    /// earlier run of this boot is in manual mode behind it. Nor for a file
    /// left unread in folders that are not the service's
    /// ([`Start::LeftUnvouched`], ADR-0260): the service never wrote it.
    pub(crate) fn unreadable(&self) -> bool {
        self.blocked
            .as_deref()
            .is_some_and(|reason| reason != STALE_LEFT && reason != UNVOUCHED_LEFT)
    }

    /// Runs every control in `controls` at full without saving its state
    /// first - the one write that breaks rule 1, and only on request (ADR-0223;
    /// `security-model.md`, 2.2).
    ///
    /// For a run whose state file could not be read: an earlier run of this
    /// boot may have left outputs in manual mode at whatever duty it last
    /// wrote, nobody can tell which, and nothing can be handed back because
    /// the original state is in the file this run cannot read. Full speed is
    /// the one duty that is safe without knowing the temperature, and a
    /// person who asked for it has been told that only a restart gives the
    /// fans back to the firmware.
    ///
    /// The backend still saves what it finds before its first write - it
    /// refuses to write otherwise - but that is the dead run's duty as often
    /// as the board's, so it is never put back: the file is left as it is
    /// ([`Driver::sync`] writes nothing while blocked), and the machine hands
    /// none of these controls back afterwards (`Machine::all_full`).
    ///
    /// Answers each control that refused, with why.
    pub(crate) fn full_unsaved(
        backends: &mut Backends,
        controls: &[ControlId],
    ) -> Vec<(ControlId, BackendError)> {
        let mut refused = Vec::new();
        for control in controls {
            let written = backends
                .prepare(control)
                .and_then(|()| backends.write(control, Duty::FULL));
            if let Err(error) = written {
                refused.push((control.clone(), error));
            }
        }
        refused
    }

    /// The controls with a saved state: taken over by this run, or by an
    /// earlier run of this boot and adopted from the file.
    pub(crate) fn held(&self) -> Vec<ControlId> {
        self.persisted
            .iter()
            .map(|(control, _)| control.clone())
            .collect()
    }

    /// Drives a control, having first made sure it can be given back.
    pub(crate) fn write(
        &mut self,
        backends: &mut Backends,
        control: &ControlId,
        duty: Duty,
    ) -> Result<(), DriveError> {
        if let Some(reason) = &self.blocked {
            return Err(DriveError::Blocked(reason.clone()));
        }
        self.take_on(backends, control)?;
        self.sync(backends)
            .map_err(|source| DriveError::NotStored {
                control: control.to_string(),
                source,
            })?;
        backends.write(control, duty)?;
        Ok(())
    }

    /// Drives several controls, each made sure of first, and the duties
    /// handed to the backends together (ADR-0199): a chip behind an EC
    /// window takes them in one request. Each answer in the order given.
    ///
    /// The file is written once for all of them. Where that fails, each is
    /// driven on its own as [`Driver::write`] drives it, so that each has
    /// the refusal it would have had.
    pub(crate) fn write_all(
        &mut self,
        backends: &mut Backends,
        writes: &[(ControlId, Duty)],
    ) -> Vec<Result<(), DriveError>> {
        if let Some(reason) = &self.blocked {
            return writes
                .iter()
                .map(|_| Err(DriveError::Blocked(reason.clone())))
                .collect();
        }
        let mut answers: Vec<Result<(), DriveError>> = Vec::with_capacity(writes.len());
        let mut ready: Vec<usize> = Vec::new();
        for (at, (control, _)) in writes.iter().enumerate() {
            match self.take_on(backends, control) {
                Ok(()) => {
                    ready.push(at);
                    answers.push(Ok(()));
                }
                Err(error) => answers.push(Err(error)),
            }
        }
        if ready.is_empty() {
            return answers;
        }
        // `ready` holds positions in `writes`, as in `answers`: every look-up
        // below finds its place.
        if self.sync(backends).is_err() {
            for &at in &ready {
                let Some((control, duty)) = writes.get(at) else {
                    continue;
                };
                let answer = self.write(backends, control, *duty);
                if let Some(slot) = answers.get_mut(at) {
                    *slot = answer;
                }
            }
            return answers;
        }
        let ready_writes: Vec<(ControlId, Duty)> = ready
            .iter()
            .filter_map(|&at| writes.get(at).cloned())
            .collect();
        for (&at, written) in ready.iter().zip(backends.write_all(&ready_writes)) {
            if let Some(slot) = answers.get_mut(at) {
                *slot = written.map_err(DriveError::from);
            }
        }
        answers
    }

    /// What every write does before the duty: the state from the file
    /// adopted where no backend took it, and the original saved.
    fn take_on(&mut self, backends: &mut Backends, control: &ControlId) -> Result<(), DriveError> {
        // A control whose state from the file no backend took at the start - a
        // USB device not yet there, say - has its original in the file, and
        // nowhere else. Preparing it now would save what it holds at this
        // moment, which can be the duty of the run that ended badly, and that
        // would be what the stop hands back (AGENTS.md, rule 1). So it is
        // adopted first, from the file, and not written at all while that is
        // still refused.
        if let Some(at) = self.refused.iter().position(|(held, _)| held == control) {
            let held = backends
                .saved_states()
                .iter()
                .any(|(saved, _)| saved == control);
            if !held && let Some((_, state)) = self.refused.get(at) {
                backends.adopt(control, state)?;
            }
            self.refused.swap_remove(at);
        }

        backends.prepare(control)?;
        Ok(())
    }

    /// Hands a control back and takes it out of the file.
    ///
    /// Allowed even when writing is refused: a run that may not take anything
    /// over may still give something back, and that is the direction which
    /// never needs permission.
    pub(crate) fn restore(
        &mut self,
        backends: &mut Backends,
        control: &ControlId,
    ) -> Result<(), DriveError> {
        backends.restore(control)?;
        self.sync(backends)
            .map_err(|source| DriveError::NotCleared {
                control: control.to_string(),
                source,
            })
    }

    /// Hands every control back without giving up the claim on them.
    ///
    /// Two things ask for this: a machine about to sleep and a control loop
    /// that has stopped. Both mean "not now", not "never again", which is the
    /// whole difference to [`Driver::finish`] - a clean stop ends the
    /// service's claim on the hardware, these two pause it.
    ///
    /// So the states go straight back into their backends afterwards, by the
    /// same route a state from the file takes after a crash. Nothing is
    /// written to disk: the file already says exactly this.
    ///
    /// Whether the kept state still describes the chip is decided when the
    /// machine wakes, by asking the chip ([`Driver::recapture`], ADR-0067;
    /// `docs/02-architecture/security-model.md`, 2.1). The saved bytes stand;
    /// the service's own last write means this very hand-back failed, and is
    /// never taken for what the board wanted; anything else is what the
    /// firmware set while it slept, and replaces them. This comment used to say
    /// the state was not read again after waking, which was the rule before
    /// ADR-0067.
    ///
    /// Answers the two kinds of refusal apart: the controls that could not be
    /// handed back - still in manual mode, at whatever they were last
    /// written - and those back with their board whose state the backend
    /// would not take again. A caller that needs them together joins them
    /// (`Machine::pause`); the outputs another program was left with need
    /// them apart (ADR-0272; found on 2026-11-20).
    ///
    /// With `until` - the suspend's, what the lock left of its budget
    /// (ADR-0236), or a panic's - each hand-back waits until then for the
    /// hardware to confirm it, as the clean stop does - for a pause the process
    /// does not outlive. A graphics card's cooler is handed back by its writer
    /// a round later, and without the wait a panic's exit came before the round
    /// did.
    pub(crate) fn pause_apart(
        &mut self,
        backends: &mut Backends,
        controls: &[ControlId],
        until: Option<std::time::Instant>,
    ) -> Paused {
        let unreturned = match until {
            Some(deadline) => backends.restore_all_until(controls, deadline),
            None => backends.restore_all(controls),
        };

        let mut unkept = Vec::new();
        let kept = self.persisted.clone();
        for (control, state) in &kept {
            if let Err(error) = backends.adopt(control, state) {
                unkept.push((control.clone(), error));
            }
        }
        Paused { unreturned, unkept }
    }

    /// Looks at every taken-over output again and re-saves what the firmware
    /// has reset (ADR-0067).
    ///
    /// For the moment the machine wakes. The state file is brought in line at
    /// once, because between here and the next write is exactly the window a
    /// crash would fall into - and a file naming bytes the chip no longer has
    /// is worse than no file, since it will be written back at the stop.
    ///
    /// Returns the controls whose state was replaced, and the reason the file
    /// could not be updated, if it could not.
    pub(crate) fn recapture(
        &mut self,
        backends: &mut Backends,
    ) -> (Vec<ControlId>, Option<StoreError>) {
        let afresh = backends.recapture();
        if afresh.is_empty() {
            return (afresh, None);
        }
        (afresh, self.sync(backends).err())
    }

    /// Hands every control back and removes the file.
    ///
    /// The clean stop. Everything is attempted before anything is reported, so
    /// one device refusing does not leave the rest of the machine in manual
    /// mode (`security-model.md`, 2.2). The two kinds of failure are
    /// returned apart because they mean different things: a control that
    /// refused is still being driven, while a file that would not go away
    /// names controls that are already back.
    pub(crate) fn finish(
        &mut self,
        backends: &mut Backends,
        controls: &[ControlId],
        deadline: std::time::Instant,
    ) -> (Vec<(ControlId, BackendError)>, Option<StoreError>) {
        // Until the deadline rather than once: nothing after a clean stop asks
        // again, so a hand-back a moment's wait would have got must wait that
        // moment (ADR-0083).
        let problems = backends.restore_all_until(controls, deadline);
        (problems, self.sync(backends).err())
    }

    /// Runs at full every control in `failed` that is still taken over, and says so
    /// with `occasion` - ADR-0078's rule for the two hand-backs after which nothing
    /// asks again: the clean stop (`Machine::finish`, ADR-0200) and the recovery
    /// run of `--restore-only` (`crate::recovery`). What HardwareCockpit cannot get
    /// rid of runs at the one value that is safe without anybody deciding, loud
    /// until a later run or a restart gives it back.
    ///
    /// Through [`Driver::write`]: past the control loop's gates, not past
    /// rule 1. Only a control whose backend still holds its saved state, or
    /// whose state from the file no backend took at the start, is written:
    /// `prepare` keeps a state it already holds (`Backend::prepare`), and
    /// one from the file is adopted from the file's bytes
    /// (`Driver::take_on`), so the write saves nothing new and the file
    /// keeps the original for the next run to hand back. A backend that
    /// forgot the state with a refused hand-back would have `prepare` save
    /// the duty a run left as the original; none does - each forgets it
    /// only once the hand-back is through (`hardware.rs`,
    /// `restore_many_with`; `nvidia/coolers.rs`, `restore_until`;
    /// `usb/outputs.rs`, `settle_hand_back`) - and such a control would be
    /// left as it is rather than trusted to.
    ///
    /// Not for a control nothing is saved for: it was never taken over and
    /// has nothing to hand back, whatever its backend said. Nor for a
    /// hand-back that was asked for and not yet confirmed
    /// ([`BackendError::Pending`]): a graphics card's or a USB device's
    /// writer is giving it back, and full would only be a second request
    /// behind the first.
    pub(crate) fn full_where_not_handed_back(
        &mut self,
        backends: &mut Backends,
        failed: &[(ControlId, BackendError)],
        occasion: &str,
    ) {
        let held = self.held();
        let saved = backends.saved_states();
        for (control, error) in failed {
            let still_taken = held.contains(control)
                && (saved.iter().any(|(kept, _)| kept == control)
                    || self.refused.iter().any(|(kept, _)| kept == control));
            if matches!(error, BackendError::Pending(_)) || !still_taken {
                continue;
            }
            match self.write(backends, control, Duty::FULL) {
                Ok(()) => report!(
                    Event::HandBackFailed,
                    control = control.as_str(),
                    occasion,
                    "could not hand back - left at full"
                ),
                Err(error) => tracing::error!(
                    control = control.as_str(),
                    problem = %error,
                    "could not hand back, nor leave it at full"
                ),
            }
        }
    }

    /// Brings the file in line with what the backends have saved, on a
    /// pass the machine reads (`Machine::read`).
    ///
    /// For an output whose hand-back is confirmed after the call that asked
    /// for it: a graphics card's cooler, handed back by a writer of its own
    /// and done once the card reports the policy it was found with
    /// (ADR-0175, ADR-0176). Its state stays saved until then, and leaves the
    /// file at the first pass after. For the mainboard nothing changes: its
    /// states change only with a write or a hand-back, which save at once.
    ///
    /// Nothing while this run may not write: a file that could not be read
    /// is the one record of what an earlier run took over, and is not
    /// replaced by what this run holds - which is nothing.
    pub(crate) fn settle(&mut self, backends: &Backends) -> Result<(), StoreError> {
        if self.blocked.is_some() {
            return Ok(());
        }
        self.sync(backends)
    }

    /// Brings the file in line with what the backends have saved, and the
    /// states no backend would take at the start.
    ///
    /// Writes only when something changed: at one cycle per second, a file
    /// rewritten every pass would be a thousand needless writes an hour on a
    /// machine where nothing moved.
    ///
    /// Nothing at all while this run may not write (ADR-0223): the file it
    /// could not read is the one record of what an earlier run took over, and
    /// what the backends saved before a full speed asked for without a saved
    /// state is not an original state of anything ([`Driver::full_unsaved`]).
    fn sync(&mut self, backends: &Backends) -> Result<(), StoreError> {
        if self.blocked.is_some() {
            return Ok(());
        }
        let mut saved = backends.saved_states();
        for (control, state) in &self.refused {
            if !saved.iter().any(|(held, _)| held == control) {
                saved.push((control.clone(), state.clone()));
            }
        }
        let saved = sorted(saved);
        if saved == self.persisted {
            return Ok(());
        }
        self.store.save(&saved)?;
        tracing::debug!(
            controls = saved.len(),
            file = %self.store.path().display(),
            "saved hardware state updated"
        );
        self.persisted = saved;
        Ok(())
    }
}

/// States in the order the file keeps them, by control.
fn sorted(mut states: Vec<(ControlId, OriginalState)>) -> Vec<(ControlId, OriginalState)> {
    states.sort_by(|(left, _), (right, _)| left.as_str().cmp(right.as_str()));
    states
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Scratch;
    use hwcockpit_engine::Readings;
    use hwcockpit_engine::backend::mock::MockBackend;
    use hwcockpit_engine::model::SensorValue;

    /// A store under a scratch directory.
    fn store_in(scratch: &Scratch, boot_id: u64) -> Store {
        Store::at(scratch.store_path(), boot_id)
    }

    fn control(id: &str) -> ControlId {
        ControlId::new(id).expect("identifier")
    }

    /// A set of backends holding the simulator.
    fn simulator() -> Backends {
        let mut backends = Backends::new();
        backends
            .add(Box::new(MockBackend::new()))
            .expect("the mock is the only backend here");
        backends
    }

    /// The duty the simulated fan is actually running at, if any.
    ///
    /// Read back through the tachometer rather than asked of the backend: a
    /// test that trusted the backend's own bookkeeping would not notice a
    /// duty that never reached it.
    fn last_duty(backends: &mut Backends) -> Option<f64> {
        let mut readings = Readings::new();
        let _ = backends.read(&mut readings);
        readings
            .get(&MockBackend::tachometer_id())
            .and_then(SensorValue::as_valid)
            .filter(|rpm| *rpm > 0.0)
    }

    fn sample() -> Vec<(ControlId, OriginalState)> {
        vec![(
            control("lpc/nct6791d/control/0"),
            OriginalState {
                kind: "superio-v1".to_owned(),
                bytes: vec![(0x0102, 0x40), (0x0109, 0x9E), (0x0004, 0x00)],
            },
        )]
    }

    #[test]
    fn what_was_written_comes_back_unchanged() {
        // The whole point: bytes in, the same bytes out. Including their
        // order, which is the order the registers were read in.
        let scratch = Scratch::new();
        let store = store_in(&scratch, 1_700_000_000);

        store.save(&sample()).expect("save");
        assert_eq!(store.load().expect("load"), Loaded::Saved(sample()));
    }

    /// The uninstaller reads the boot counter out of this file where the
    /// service's program is missing (ADR-0237), and it has no JSON parser:
    /// it looks for a line that begins, spaces aside, with
    /// `"boot_counter":` and takes the digits after it, comma or not
    /// (`un.StateFileBoot` in `crates/hwcockpit-ui/windows/installer.nsi`).
    /// That holds only while `save` writes indented JSON with the counter on
    /// a line of its own - a file written on one line would read as one
    /// without a counter, and stop every such uninstallation.
    #[test]
    fn the_uninstaller_finds_the_boot_counter_on_a_line_of_its_own() {
        let installer = include_str!("../../hwcockpit-ui/windows/installer.nsi");
        assert!(installer.contains(r#"StrCmpS $6 '"boot_counter":'"#));
        assert!(installer.contains(r#""$APPDATA\HardwareCockpit\state\restore.json""#));
        let named = |text: &str| -> Vec<String> {
            text.lines()
                .map(str::trim)
                .filter(|line| line.starts_with("\"boot_counter\":"))
                .map(str::to_owned)
                .collect()
        };

        // Above `i32::MAX`, where a comparison with sign would go wrong.
        let scratch = Scratch::new();
        Store::of(
            scratch.store_path(),
            BootIdentity {
                counter: Some(4_000_000_000),
                reckoned: 1_700_000_000,
            },
        )
        .save(&sample())
        .expect("save");
        let text = std::fs::read_to_string(scratch.store_path()).expect("read");
        assert_eq!(named(&text), vec!["\"boot_counter\": 4000000000,"]);

        // Without a counter, no such line: the uninstaller stops there.
        store_in(&scratch, 1_700_000_000)
            .save(&sample())
            .expect("save");
        let text = std::fs::read_to_string(scratch.store_path()).expect("read");
        assert!(named(&text).is_empty(), "{text}");
    }

    /// The uninstaller judges a state file whose counter it cannot find by
    /// its last write time, as `before_boot` judges a damaged one (ADR-0239;
    /// `un.StateFileBoot` in `crates/hwcockpit-ui/windows/installer.nsi`): with
    /// the same margin, in FILETIME's hundreds of nanoseconds, against the
    /// boot's start reckoned the same way - the wall clock less the uptime,
    /// which is what `boot_started` is.
    #[test]
    fn the_uninstaller_allows_the_service_s_margin_before_the_boot() {
        let installer = include_str!("../../hwcockpit-ui/windows/installer.nsi");
        let defined = format!(
            "!define HWCOCKPIT_BEFORE_BOOT_MARGIN {}",
            BEFORE_BOOT_MARGIN.as_nanos() / 100
        );
        assert!(
            installer.lines().any(|line| line.trim() == defined),
            "installer.nsi does not say `{defined}`"
        );

        if let Some(started) = hwcockpit_platform::boot_started() {
            let reckoned = SystemTime::now() - hwcockpit_platform::system_uptime();
            let apart = reckoned
                .duration_since(started)
                .unwrap_or_else(|early| early.duration());
            assert!(apart < Duration::from_secs(1), "{apart:?}");
        }
    }

    #[test]
    fn no_file_means_nothing_was_written() {
        let scratch = Scratch::new();
        assert_eq!(
            store_in(&scratch, 1_700_000_000).load().expect("load"),
            Loaded::Nothing
        );
    }

    #[test]
    fn a_file_from_another_boot_is_not_used() {
        // Its bytes describe registers as the firmware left them at a boot
        // that is over. The firmware has set them again since.
        let scratch = Scratch::new();
        store_in(&scratch, 1_700_000_000)
            .save(&sample())
            .expect("save");

        let after_reboot = store_in(&scratch, 1_700_000_600);
        assert_eq!(
            after_reboot.load().expect("load"),
            Loaded::Stale {
                boot_id: 1_700_000_000
            }
        );
    }

    #[test]
    fn a_second_of_drift_is_still_the_same_boot() {
        // `boot_id` is computed from the wall clock minus the uptime, so two
        // runs of the same boot can differ by a second. Treating that as a
        // reboot would throw away the only way back.
        let scratch = Scratch::new();
        store_in(&scratch, 1_700_000_000)
            .save(&sample())
            .expect("save");

        assert_eq!(
            store_in(&scratch, 1_700_000_001).load().expect("load"),
            Loaded::Saved(sample())
        );
    }

    #[test]
    fn an_empty_set_removes_the_file() {
        // Nothing is being driven, so nothing must claim otherwise.
        let scratch = Scratch::new();
        let store = store_in(&scratch, 1_700_000_000);

        store.save(&sample()).expect("save");
        store.save(&[]).expect("save nothing");
        assert!(!store.path().exists());
        assert_eq!(store.load().expect("load"), Loaded::Nothing);
    }

    /// ADR-0221: a store whose folder was not made the service's own reads what
    /// passes the check of its owner and writes nothing - no save, no clearing,
    /// no setting aside; the file stays as it was.
    #[test]
    fn a_store_that_only_reads_writes_nothing_and_still_reads() {
        let scratch = Scratch::new();
        store_in(&scratch, 1_700_000_000)
            .save(&sample())
            .expect("saved by a run that could");
        let before = std::fs::read(store_in(&scratch, 1_700_000_000).path()).expect("there");

        let reading = store_in(&scratch, 1_700_000_000).only_reading();
        assert_eq!(reading.load().expect("read"), Loaded::Saved(sample()));
        assert!(matches!(
            reading.save(&[]),
            Err(StoreError::Unsecured { .. })
        ));
        assert!(matches!(reading.clear(), Err(StoreError::Unsecured { .. })));
        assert!(matches!(
            reading.set_aside(),
            Err(StoreError::Unsecured { .. })
        ));
        assert_eq!(std::fs::read(reading.path()).expect("still there"), before);
    }

    /// ADR-0260: in folders that are not the service's, a file of this boot
    /// that passes the check of its owner is not read - reported as unvouched,
    /// left as it was -, and none there is nothing.
    #[test]
    fn a_store_in_folders_not_the_service_s_reads_nothing() {
        let scratch = Scratch::new();
        let unbelieved = store_in(&scratch, 1_700_000_000).unbelieved();
        assert_eq!(unbelieved.load().expect("asked"), Loaded::Nothing);

        store_in(&scratch, 1_700_000_000)
            .save(&sample())
            .expect("a file its owner check passes");
        let before = std::fs::read(store_in(&scratch, 1_700_000_000).path()).expect("there");

        let unbelieved = store_in(&scratch, 1_700_000_000).unbelieved();
        assert_eq!(unbelieved.load().expect("asked"), Loaded::Unvouched);
        assert_eq!(
            std::fs::read(unbelieved.path()).expect("still there"),
            before
        );
    }

    #[test]
    fn clearing_what_is_not_there_succeeds() {
        // Runs on the way out, after a restore that may have had nothing to
        // do. A failure here would be reported as a fault that is not one.
        let scratch = Scratch::new();
        store_in(&scratch, 1_700_000_000).clear().expect("clear");
    }

    /// And the other way round: a file that is there and will not go is a
    /// failure, not "nothing there" - the next start would take what it
    /// names for an earlier run's.
    #[test]
    fn a_file_that_will_not_go_is_not_taken_for_none() {
        let scratch = Scratch::new();
        let store = store_in(&scratch, 1_700_000_000);
        // Something under the file's name that removing a file cannot remove.
        std::fs::create_dir_all(store.path()).expect("a directory in its place");

        let cleared = store.clear();

        assert!(
            matches!(cleared, Err(StoreError::File { .. })),
            "{cleared:?}"
        );
    }

    #[test]
    fn a_damaged_file_is_refused_rather_than_ignored() {
        // The dangerous failure: treating an unreadable file as "nothing was
        // written". The service would then drive fans it cannot hand back.
        let scratch = Scratch::new();
        let store = store_in(&scratch, 1_700_000_000);
        store.save(&sample()).expect("save");
        std::fs::write(store.path(), b"{ this is not json").expect("damage it");

        assert!(matches!(store.load(), Err(StoreError::Malformed { .. })));
    }

    /// A damaged file last written before this boot began is no record of this
    /// boot (ADR-0239): it is reported as such, not refused. Written during
    /// this boot, or where the boot's start cannot be read, it is refused as
    /// before (ADR-0223).
    #[test]
    fn a_damaged_file_is_held_against_the_boot_s_start() {
        let scratch = Scratch::new();
        let store = store_in(&scratch, 1_700_000_000);
        store.save(&sample()).expect("save");
        std::fs::write(store.path(), b"{ this is not json").expect("damage it");
        let written = std::fs::metadata(store.path())
            .and_then(|metadata| metadata.modified())
            .expect("a write time");

        let after = store_in(&scratch, 1_700_000_000)
            .started_at(Some(written + Duration::from_secs(60)))
            .load();
        assert!(
            matches!(&after, Ok(Loaded::DamagedStale { problem }) if problem.contains("cannot be read")),
            "{after:?}"
        );

        let during = store_in(&scratch, 1_700_000_000)
            .started_at(Some(written - Duration::from_secs(60)))
            .load();
        assert!(
            matches!(during, Err(StoreError::Malformed { .. })),
            "{during:?}"
        );

        // Within the margin is this boot.
        let close = store_in(&scratch, 1_700_000_000)
            .started_at(Some(written + Duration::from_secs(1)))
            .load();
        assert!(
            matches!(close, Err(StoreError::Malformed { .. })),
            "{close:?}"
        );

        let unknown = store_in(&scratch, 1_700_000_000).started_at(None).load();
        assert!(
            matches!(unknown, Err(StoreError::Malformed { .. })),
            "{unknown:?}"
        );

        // Bytes that are not text are damage as well.
        std::fs::write(store.path(), [0xFF, 0xFE, 0x00, 0x7B]).expect("garble it");
        let garbled = store_in(&scratch, 1_700_000_000)
            .started_at(Some(SystemTime::now() + Duration::from_secs(60)))
            .load();
        assert!(
            matches!(garbled, Ok(Loaded::DamagedStale { .. })),
            "{garbled:?}"
        );
    }

    /// The same with the machine's own boot, as the service runs: a damaged
    /// file written now is of this boot, and one whose write time lies
    /// before the boot began is not (ADR-0239).
    #[test]
    #[cfg(windows)]
    fn a_damaged_file_is_judged_by_this_machine_s_boot() {
        let scratch = Scratch::new();
        let store = store_in(&scratch, 1_700_000_000);
        store.save(&sample()).expect("save");
        std::fs::write(store.path(), b"{ not json").expect("damage it");
        assert!(matches!(store.load(), Err(StoreError::Malformed { .. })));

        let started = hwcockpit_platform::boot_started().expect("this boot's start");
        std::fs::File::options()
            .write(true)
            .open(store.path())
            .and_then(|file| file.set_modified(started - Duration::from_secs(3600)))
            .expect("dated before the boot");
        assert!(matches!(store.load(), Ok(Loaded::DamagedStale { .. })));
    }

    #[test]
    fn a_file_of_another_format_version_is_refused() {
        let scratch = Scratch::new();
        let store = store_in(&scratch, 1_700_000_000);
        store.save(&sample()).expect("save");
        let text = std::fs::read_to_string(store.path()).expect("read");
        std::fs::write(
            store.path(),
            text.replace("\"schema_version\": 1", "\"schema_version\": 2"),
        )
        .expect("bump it");

        let problem = store.load().expect_err("must refuse").to_string();
        assert!(problem.contains("format version 2"), "{problem}");
    }

    #[test]
    fn a_field_this_build_does_not_know_is_refused() {
        // Reading the recognised fields and ignoring the rest would restore
        // part of a state, which is worse than restoring none of it.
        let scratch = Scratch::new();
        let store = store_in(&scratch, 1_700_000_000);
        store.save(&sample()).expect("save");
        let text = std::fs::read_to_string(store.path()).expect("read");
        std::fs::write(
            store.path(),
            text.replace("\"boot_id\"", "\"mode\": \"manual\",\n  \"boot_id\""),
        )
        .expect("add a field");

        assert!(matches!(store.load(), Err(StoreError::Malformed { .. })));
    }

    #[test]
    fn registers_are_written_the_way_they_are_documented() {
        // Hexadecimal, so the file can be held against a register dump
        // without converting anything.
        let scratch = Scratch::new();
        let store = store_in(&scratch, 1_700_000_000);
        store.save(&sample()).expect("save");

        let text = std::fs::read_to_string(store.path()).expect("read");
        assert!(text.contains("\"0x0109=0x9E\""), "{text}");
    }

    #[test]
    fn a_half_written_file_never_appears_under_the_real_name() {
        // The file is written beside itself and renamed over. Nothing may be
        // left lying around afterwards either.
        let scratch = Scratch::new();
        let store = store_in(&scratch, 1_700_000_000);
        store.save(&sample()).expect("save");

        let leftovers: Vec<_> = std::fs::read_dir(store.path().parent().expect("state directory"))
            .expect("list")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(leftovers, vec!["restore.json".to_owned()], "{leftovers:?}");
    }

    #[test]
    fn nothing_reaches_the_hardware_before_the_file_does() {
        // The order rule 1 asks for, proved the only way it can be: when the
        // file cannot be written, the duty must not arrive either.
        let scratch = Scratch::new();
        let blocked = scratch.path().join("blocked");
        std::fs::write(&blocked, b"a file where a directory would have to go").expect("block it");

        let mut backends = simulator();
        let store = Store::at(blocked.join("state").join("restore.json"), 1_700_000_000);
        let (mut driver, _) = Driver::start(store, &mut backends);

        let error = driver
            .write(&mut backends, &MockBackend::control_id(), Duty::new(60.0))
            .expect_err("the state cannot be stored, so nothing may be written");
        assert!(matches!(error, DriveError::NotStored { .. }), "{error}");
        assert!(
            last_duty(&mut backends).is_none(),
            "the duty must not have reached the simulator"
        );
    }

    #[test]
    fn a_write_records_the_original_state_before_the_duty() {
        let scratch = Scratch::new();
        let mut backends = simulator();
        let (mut driver, start) = Driver::start(store_in(&scratch, 1_700_000_000), &mut backends);
        assert!(matches!(start, Start::Fresh));

        driver
            .write(&mut backends, &MockBackend::control_id(), Duty::new(60.0))
            .expect("write");

        let stored = Store::at(driver.path().to_path_buf(), 1_700_000_000);
        let Loaded::Saved(states) = stored.load().expect("load") else {
            panic!("the file should hold what was saved");
        };
        assert_eq!(states.len(), 1);
        assert_eq!(states[0].0, MockBackend::control_id());
    }

    #[test]
    fn the_file_is_rewritten_only_when_something_changed() {
        // A thousand identical writes an hour would be a thousand needless
        // ones. Proved by damaging the file and checking nothing repaired it.
        let scratch = Scratch::new();
        let mut backends = simulator();
        let (mut driver, _) = Driver::start(store_in(&scratch, 1_700_000_000), &mut backends);
        let control = MockBackend::control_id();

        driver
            .write(&mut backends, &control, Duty::new(60.0))
            .expect("first write");
        std::fs::write(driver.path(), b"untouched").expect("mark it");

        driver
            .write(&mut backends, &control, Duty::new(70.0))
            .expect("second write");
        let text = std::fs::read_to_string(driver.path()).expect("read");
        assert_eq!(text, "untouched", "the file was rewritten without need");
    }

    #[test]
    fn what_an_earlier_run_left_driven_is_taken_back_over() {
        // The case the whole file exists for: the service died with a fan in
        // manual mode. The state comes from disk, not from the hardware.
        let scratch = Scratch::new();
        let control = MockBackend::control_id();

        let mut before = simulator();
        let (mut crashed, _) = Driver::start(store_in(&scratch, 1_700_000_000), &mut before);
        crashed
            .write(&mut before, &control, Duty::new(60.0))
            .expect("write");
        drop(crashed);
        drop(before);

        // A new process, same boot, hardware still driven.
        let mut after = simulator();
        let (mut driver, start) = Driver::start(store_in(&scratch, 1_700_000_000), &mut after);
        let Start::Adopted { controls, refused } = start else {
            panic!("the state of the run before should have been adopted");
        };
        assert_eq!(controls, vec![control.clone()]);
        assert!(refused.is_empty(), "{refused:?}");

        let (problems, leftover) = driver.finish(&mut after, &controls, std::time::Instant::now());
        assert!(problems.is_empty(), "{problems:?}");
        assert!(leftover.is_none());
        assert!(
            !driver.path().exists(),
            "a clean stop leaves nothing behind"
        );
    }

    #[test]
    fn a_state_no_backend_will_take_is_reported_and_kept() {
        // Its control cannot be handed back by this build. Dropping the entry
        // would remove the last trace of a fan stuck in manual mode.
        let scratch = Scratch::new();
        let store = store_in(&scratch, 1_700_000_000);
        store
            .save(&[(
                control("mock/board/control/1"),
                OriginalState {
                    kind: "from-a-build-that-saved-something-else".to_owned(),
                    bytes: vec![(0, 100)],
                },
            )])
            .expect("save");

        let mut backends = simulator();
        let (_driver, start) = Driver::start(store_in(&scratch, 1_700_000_000), &mut backends);
        let Start::Adopted { controls, refused } = start else {
            panic!("a file from this boot should have been read");
        };
        assert_eq!(controls, [] as [ControlId; 0]);
        assert_eq!(refused.len(), 1, "{refused:?}");
        assert!(
            store_in(&scratch, 1_700_000_000).path().exists(),
            "the entry must not be dropped"
        );
    }

    /// A state no backend would take stays in the file through the run:
    /// past a write that saves the others, and past every pass that brings
    /// the file in line (`Driver::settle`).
    #[test]
    fn a_refused_state_stays_in_the_file_through_the_run() {
        let scratch = Scratch::new();
        let stranger = control("gpu/nvidia/0/cooler/0");
        store_in(&scratch, 1_700_000_000)
            .save(&[(
                stranger.clone(),
                OriginalState {
                    kind: "nvapi-cooler-v1".to_owned(),
                    bytes: vec![(0, 16)],
                },
            )])
            .expect("save");

        let mut backends = simulator();
        let (mut driver, start) = Driver::start(store_in(&scratch, 1_700_000_000), &mut backends);
        assert!(matches!(&start, Start::Adopted { refused, .. } if refused.len() == 1));
        driver.settle(&backends).expect("settle");
        driver
            .write(&mut backends, &MockBackend::control_id(), Duty::new(60.0))
            .expect("write");
        driver.settle(&backends).expect("settle");

        let Loaded::Saved(states) = store_in(&scratch, 1_700_000_000).load().expect("load") else {
            panic!("the file is there");
        };
        let controls: Vec<ControlId> = states.into_iter().map(|(control, _)| control).collect();
        assert_eq!(controls, vec![stranger, MockBackend::control_id()]);
    }

    /// A state no backend would take at the start - its device was not there
    /// yet - is adopted from the file when the control is first written, not
    /// captured afresh. Afresh, the run's first write would have saved what the
    /// output held then for the original, and that can be the duty a run that
    /// ended badly left on it.
    #[test]
    fn a_state_refused_at_the_start_is_adopted_before_the_first_write() {
        let scratch = Scratch::new();
        let fan = MockBackend::control_id();
        let original = OriginalState {
            kind: "mock-v1".to_owned(),
            bytes: vec![(0, 35)],
        };
        store_in(&scratch, 1_700_000_000)
            .save(&[(fan.clone(), original.clone())])
            .expect("save");

        // At the start the device is not there: nothing owns the control.
        let mut absent = Backends::new();
        let (mut driver, start) = Driver::start(store_in(&scratch, 1_700_000_000), &mut absent);
        assert!(matches!(&start, Start::Adopted { refused, .. } if refused.len() == 1));

        // Then it is: the simulator, holding something other than the
        // original, which is what a fan left in manual mode looks like.
        let mut backends = simulator();
        driver
            .write(&mut backends, &fan, Duty::new(80.0))
            .expect("write");

        assert_eq!(
            backends.saved_states(),
            vec![(fan.clone(), original.clone())]
        );
        let Loaded::Saved(states) = store_in(&scratch, 1_700_000_000).load().expect("load") else {
            panic!("the file is there");
        };
        assert_eq!(states, vec![(fan, original)]);
    }

    /// The same with another output already driven: what decides is whether
    /// *this* control's original is held, not whether any is. Found by
    /// `cargo mutants` on 2026-10-25 - with one control, `==` and `!=` in
    /// that question could not be told apart.
    #[test]
    fn a_refused_state_is_adopted_beside_another_output_already_driven() {
        use crate::nvidia::NvidiaCoolers;
        use crate::testing::{FakeCard, waited_for};

        let scratch = Scratch::new();
        let fan = MockBackend::control_id();
        let original = OriginalState {
            kind: "mock-v1".to_owned(),
            bytes: vec![(0, 35)],
        };
        store_in(&scratch, 1_700_000_000)
            .save(&[(fan.clone(), original.clone())])
            .expect("save");
        let mut absent = Backends::new();
        let (mut driver, start) = Driver::start(store_in(&scratch, 1_700_000_000), &mut absent);
        assert!(matches!(&start, Start::Adopted { refused, .. } if refused.len() == 1));

        // The fan's device and a card's cooler, the cooler driven first.
        let card = FakeCard::new();
        let cooler = control("gpu/nvidia/0/cooler/0");
        let mut backends = simulator();
        backends
            .add(Box::new(
                NvidiaCoolers::of_cards(
                    std::sync::Arc::new(card.clone()),
                    Duration::from_millis(5),
                )
                .taking_over(),
            ))
            .expect("the card beside it");
        assert!(waited_for(|| driver
            .write(&mut backends, &cooler, Duty::new(60.0))
            .is_ok()));

        driver
            .write(&mut backends, &fan, Duty::new(80.0))
            .expect("write");

        assert!(
            backends
                .saved_states()
                .contains(&(fan.clone(), original.clone())),
            "the fan's original is the file's: {:?}",
            backends.saved_states()
        );
    }

    /// And while the backend still refuses the state, the control is not
    /// written - a write would capture its present state instead.
    #[test]
    fn a_state_still_refused_keeps_the_control_from_being_written() {
        let scratch = Scratch::new();
        let fan = MockBackend::control_id();
        let foreign = OriginalState {
            kind: "from-a-build-that-saved-something-else".to_owned(),
            bytes: vec![(0, 35)],
        };
        store_in(&scratch, 1_700_000_000)
            .save(&[(fan.clone(), foreign.clone())])
            .expect("save");

        let mut backends = simulator();
        let (mut driver, start) = Driver::start(store_in(&scratch, 1_700_000_000), &mut backends);
        assert!(matches!(&start, Start::Adopted { refused, .. } if refused.len() == 1));

        let refused = driver.write(&mut backends, &fan, Duty::new(80.0));
        assert!(
            matches!(
                refused,
                Err(DriveError::Backend(BackendError::Unsupported(_)))
            ),
            "{refused:?}"
        );
        assert!(backends.saved_states().is_empty(), "nothing captured");
        let Loaded::Saved(states) = store_in(&scratch, 1_700_000_000).load().expect("load") else {
            panic!("the file is there");
        };
        assert_eq!(states, vec![(fan, foreign)], "the file keeps its record");
    }

    /// A run that may not write leaves a file it could not read alone, on
    /// every pass.
    #[test]
    fn settling_leaves_an_unreadable_file_alone() {
        let scratch = Scratch::new();
        let store = store_in(&scratch, 1_700_000_000);
        store.save(&sample()).expect("save");
        std::fs::write(store.path(), b"{ not json").expect("damage it");

        let mut backends = simulator();
        let (mut driver, start) = Driver::start(store_in(&scratch, 1_700_000_000), &mut backends);
        assert!(matches!(start, Start::Blocked(_)));
        driver.settle(&backends).expect("settle");
        assert_eq!(
            std::fs::read(driver.path()).expect("read"),
            b"{ not json",
            "the record is kept as it was"
        );
    }

    #[test]
    fn a_file_from_an_earlier_boot_is_set_aside_and_the_run_starts_clean() {
        let scratch = Scratch::new();
        store_in(&scratch, 1_600_000_000)
            .save(&sample())
            .expect("save");
        let before = std::fs::read(store_in(&scratch, 1_600_000_000).path()).expect("read");

        let mut backends = simulator();
        let (mut driver, start) = Driver::start(store_in(&scratch, 1_700_000_000), &mut backends);
        let Start::SetAside {
            boot_id: 1_600_000_000,
            kept: Some(kept),
        } = &start
        else {
            panic!("{start:?}");
        };
        assert!(
            !driver.path().exists(),
            "the stale file must not be where this run would read it"
        );
        // The point of the whole change: the bytes are still somewhere a
        // person can read them (ADR-0058).
        assert_eq!(
            std::fs::read(kept).expect("the file that was set aside"),
            before,
            "it was moved, not rewritten"
        );

        // And this run may write, because nothing of the service's is
        // outstanding.
        driver
            .write(&mut backends, &MockBackend::control_id(), Duty::new(60.0))
            .expect("write");
    }

    /// ADR-0239: a damaged file from before the boot is set aside, kept as it
    /// was, and the run may write. One from this boot blocks it (ADR-0223) and
    /// stays where it is.
    #[test]
    fn a_damaged_file_from_before_the_boot_is_set_aside_and_one_from_this_boot_blocks() {
        let scratch = Scratch::new();
        store_in(&scratch, 1_700_000_000)
            .save(&sample())
            .expect("save");
        std::fs::write(scratch.store_path(), b"{ not json").expect("damage it");
        let written = std::fs::metadata(scratch.store_path())
            .and_then(|metadata| metadata.modified())
            .expect("a write time");

        // This boot's.
        let mut backends = simulator();
        let (mut driver, start) = Driver::start(
            store_in(&scratch, 1_700_000_000).started_at(Some(written - Duration::from_secs(60))),
            &mut backends,
        );
        assert!(matches!(start, Start::Blocked(_)), "{start:?}");
        assert!(driver.unreadable());
        assert!(
            driver
                .write(&mut backends, &MockBackend::control_id(), Duty::new(60.0))
                .is_err()
        );
        assert_eq!(
            std::fs::read(scratch.store_path()).expect("still there"),
            b"{ not json"
        );

        // An earlier boot's.
        let mut backends = simulator();
        let (mut driver, start) = Driver::start(
            store_in(&scratch, 1_700_000_000).started_at(Some(written + Duration::from_secs(60))),
            &mut backends,
        );
        let Start::DamagedSetAside {
            problem,
            kept: Some(kept),
        } = &start
        else {
            panic!("{start:?}");
        };
        assert!(problem.contains("cannot be read"), "{problem}");
        assert!(!driver.path().exists());
        assert_eq!(std::fs::read(kept).expect("set aside"), b"{ not json");
        assert!(!driver.unreadable());
        driver
            .write(&mut backends, &MockBackend::control_id(), Duty::new(60.0))
            .expect("write");
    }

    /// In a store that may not write, a damaged file from before the boot is
    /// left where it is, and the run is held for its folder, not for an
    /// unreadable file (ADR-0239, ADR-0222).
    #[test]
    fn a_damaged_file_from_before_the_boot_stays_in_a_store_that_only_reads() {
        let scratch = Scratch::new();
        store_in(&scratch, 1_700_000_000)
            .save(&sample())
            .expect("save");
        std::fs::write(scratch.store_path(), b"{ not json").expect("damage it");

        let mut backends = simulator();
        let (driver, start) = Driver::start(
            store_in(&scratch, 1_700_000_000)
                .started_at(Some(SystemTime::now() + Duration::from_secs(60)))
                .only_reading(),
            &mut backends,
        );
        assert!(matches!(start, Start::LeftDamaged { .. }), "{start:?}");
        assert!(!driver.unreadable());
        assert_eq!(
            std::fs::read(scratch.store_path()).expect("still there"),
            b"{ not json"
        );
    }

    /// ADR-0260: a saved state of this boot in folders that are not the
    /// service's is a start of its own - nothing adopted, so nothing to hand
    /// back, and the run held for its folder rather than for an unreadable file
    /// (no full speed of ADR-0223 offered for it).
    #[test]
    fn a_saved_state_in_folders_not_the_service_s_is_not_adopted() {
        let scratch = Scratch::new();
        store_in(&scratch, 1_700_000_000)
            .save(&sample())
            .expect("save");

        let mut backends = simulator();
        let (driver, start) = Driver::start(
            store_in(&scratch, 1_700_000_000).unbelieved(),
            &mut backends,
        );
        assert!(matches!(start, Start::LeftUnvouched), "{start:?}");
        assert!(!driver.unreadable());
        assert!(scratch.store_path().exists(), "left where it is");
    }

    #[test]
    fn a_second_stale_file_does_not_overwrite_the_first() {
        // Both come from the same second, which is what a restart loop looks
        // like. The first one was written closer to the state it describes, so
        // it is the one that must survive.
        let scratch = Scratch::new();
        store_in(&scratch, 1_600_000_000)
            .save(&sample())
            .expect("save");
        let first = store_in(&scratch, 1_700_000_000)
            .set_aside()
            .expect("set aside")
            .expect("a file was there");
        let bytes = std::fs::read(&first).expect("read");

        store_in(&scratch, 1_600_000_000)
            .save(&sample())
            .expect("save again");
        let second = store_in(&scratch, 1_700_000_000)
            .set_aside()
            .expect("set aside")
            .expect("a file was there");

        assert_ne!(first, second, "the second one needs a name of its own");
        assert_eq!(
            std::fs::read(&first).expect("read"),
            bytes,
            "the first one must still be there"
        );
    }

    #[test]
    fn setting_aside_nothing_is_not_a_failure() {
        let scratch = Scratch::new();
        assert_eq!(
            store_in(&scratch, 1_700_000_000)
                .set_aside()
                .expect("no file is not an error"),
            None
        );
    }

    #[test]
    fn a_run_that_cannot_read_the_file_writes_nothing() {
        // The decision that matters more than any other in this module: an
        // unreadable file does not mean "nothing was written".
        let scratch = Scratch::new();
        let store = store_in(&scratch, 1_700_000_000);
        store.save(&sample()).expect("save");
        std::fs::write(store.path(), b"{ not json").expect("damage it");

        let mut backends = simulator();
        let (mut driver, start) = Driver::start(store_in(&scratch, 1_700_000_000), &mut backends);
        assert!(matches!(start, Start::Blocked(_)), "{start:?}");

        let error = driver
            .write(&mut backends, &MockBackend::control_id(), Duty::new(60.0))
            .expect_err("a blocked run writes nothing");
        assert!(matches!(error, DriveError::Blocked(_)), "{error}");
        assert!(last_duty(&mut backends).is_none());

        // Handing back stays allowed: that direction never needs permission.
        driver
            .restore(&mut backends, &MockBackend::control_id())
            .expect("restore");
    }

    #[test]
    fn handing_a_control_back_takes_it_out_of_the_file() {
        let scratch = Scratch::new();
        let mut backends = simulator();
        let (mut driver, _) = Driver::start(store_in(&scratch, 1_700_000_000), &mut backends);
        let control = MockBackend::control_id();

        driver
            .write(&mut backends, &control, Duty::new(60.0))
            .expect("write");
        assert!(driver.path().exists());

        driver.restore(&mut backends, &control).expect("restore");
        assert!(
            !driver.path().exists(),
            "nothing is driven any more, so nothing may say so"
        );
    }

    #[test]
    fn a_byte_that_does_not_fit_is_refused() {
        // 0x1FF is not a byte. A file that says it is has been tampered with
        // or produced by something else, and either way is not the service's.
        let scratch = Scratch::new();
        let store = store_in(&scratch, 1_700_000_000);
        store.save(&sample()).expect("save");
        let text = std::fs::read_to_string(store.path()).expect("read");
        std::fs::write(store.path(), text.replace("=0x9E", "=0x19E")).expect("widen it");

        assert!(matches!(store.load(), Err(StoreError::Malformed { .. })));
    }
}
