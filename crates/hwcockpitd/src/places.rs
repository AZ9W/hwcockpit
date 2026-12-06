// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which device holds which place, and the board they sit on, on disk
//! (ADR-0228).
//!
//! Windows and the vendor libraries number devices afresh at every enumeration,
//! so the service keeps each device's place against something that outlives a
//! restart (ADR-0033; ADR-0035). Until ADR-0228 that memory was a section of
//! the configuration, and every drive not seen before was a change of it - a
//! revision, a backup among the ten kept, and a conflict for an editor open at
//! that moment. It is device state, so it lives where the other device state
//! lives: `state\places.json` under the data directory, beside `restore.json`
//! and `proven.json`, written atomically, without revision and without backup.
//!
//! What is kept here travels with no export: a reinstalled machine finds its
//! devices anew, as on its first start. The board is kept with the places -
//! what the firmware names as the mainboard (ADR-0159) - so that a
//! configuration exported on another board is asked about before it drives
//! (`from_another_machine` in `crates/hwcockpitd/src/ipc/handlers/config.rs`).
//!
//! Shared: the start seeds the devices from it, the thread beside the loop
//! writes the places down (`crate::control::places`), and the protocol reads
//! the board and the places for an import's check and an export.

use std::path::PathBuf;
use std::sync::{Arc, PoisonError, RwLock};

use hwcockpit_config::{Board, Places};
use serde::{Deserialize, Serialize};
use tracing::warn;

/// The most this file is read of. A few hundred places are a few tens of
/// kilobytes; the limit is there so a damaged or hostile file cannot be read
/// into memory unbounded, as for the configuration (`security-model.md`,
/// 3.1).
const SIZE_LIMIT: u64 = 256 * 1024;

/// The file on disk.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct File {
    /// The places, by class, in the sections the configuration had them in
    /// before ADR-0228.
    #[serde(default)]
    places: Places,
    /// The board, where its firmware named one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    board: Option<Board>,
}

/// Why the places could not be written.
#[derive(Debug, thiserror::Error)]
pub(crate) enum PlacesError {
    /// The data directory was not made the service's own, so nothing is
    /// written there (ADR-0221).
    #[error("the places are not written: the data directory could not be made the service's own")]
    Unsecured,
    /// The file could not be written.
    #[error("{path}: {source}")]
    File {
        /// The file involved.
        path: String,
        /// What the operating system said.
        #[source]
        source: std::io::Error,
    },
}

/// The places kept on this machine, and its board.
#[derive(Debug, Clone, Default)]
pub(crate) struct KeptPlaces {
    /// Where they are kept; none in a run that keeps them in memory - a test,
    /// or a run without a data directory of its own.
    path: Option<PathBuf>,
    /// Whether the file may be written (ADR-0221).
    writable: bool,
    file: Arc<RwLock<File>>,
}

impl KeptPlaces {
    /// The places at their documented place, read once.
    ///
    /// In the `state` folder preparing made the service's own (`folders::own`,
    /// ADR-0221). Without one, a file there is read where the data directory
    /// and `state\` are the service's as well (ADR-0260) and the file passes
    /// the check of its owner, and nothing is written: the places hold for this
    /// run, and a device keeps the place it was given at the next start only if
    /// Windows numbers it the same way. In folders another account made,
    /// nothing is read: the devices are given their places afresh, as on a
    /// first start.
    pub(crate) fn open() -> Self {
        if let Some(own) = crate::folders::own() {
            return Self::at(own.state.join("places.json"));
        }
        match hwcockpit_platform::data_dir() {
            Ok(root)
                if hwcockpit_platform::folder::owned_by_the_service(&root)
                    && hwcockpit_platform::folder::owned_by_the_service(&root.join("state")) =>
            {
                Self {
                    writable: false,
                    ..Self::at(root.join("state").join("places.json"))
                }
            }
            Ok(_) => {
                warn!(
                    "the data directory is not the service's own - the places of the devices are not read from it and given afresh"
                );
                Self::default()
            }
            Err(problem) => {
                warn!(problem = %problem, "no data directory - the places of the devices are not kept");
                Self::default()
            }
        }
    }

    /// The places kept in this file. A file that cannot be read or believed,
    /// or holds places the check refuses, is said and taken as empty: the
    /// devices are given their places afresh, as on a first start, which is
    /// what a machine without the file gets as well.
    pub(crate) fn at(path: PathBuf) -> Self {
        let file = read(&path).unwrap_or_else(|problem| {
            warn!(
                path = %path.display(),
                problem = problem.as_str(),
                "the places of the devices cannot be read - they are given afresh"
            );
            File::default()
        });
        Self {
            path: Some(path),
            writable: true,
            file: Arc::new(RwLock::new(file)),
        }
    }

    /// The places kept in memory only, starting from these - what a test
    /// uses where no file is wanted.
    #[cfg(test)]
    pub(crate) fn holding(places: Places) -> Self {
        Self {
            path: None,
            writable: true,
            file: Arc::new(RwLock::new(File {
                places,
                board: None,
            })),
        }
    }

    /// The places, by class.
    pub(crate) fn places(&self) -> Places {
        self.file
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .places
            .clone()
    }

    /// The board, where its firmware named one when it was last kept.
    pub(crate) fn board(&self) -> Option<Board> {
        self.file
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .board
            .clone()
    }

    /// Keeps these places, where they differ from what is kept. Answers
    /// whether anything was written.
    ///
    /// # Errors
    ///
    /// When the file cannot be written; nothing is changed then.
    pub(crate) fn keep(&self, places: Places) -> Result<bool, PlacesError> {
        self.change(|file| file.places = places)
    }

    /// Keeps the board this run found, where it differs from the one kept
    /// (ADR-0228). A board whose firmware names nothing replaces nothing: it
    /// anchors nothing either way.
    ///
    /// # Errors
    ///
    /// When the file cannot be written; nothing is changed then.
    pub(crate) fn keep_board(&self, board: Board) -> Result<bool, PlacesError> {
        if !board.named() {
            return Ok(false);
        }
        self.change(|file| file.board = Some(board))
    }

    /// Holds these places for this run only, without writing them: where
    /// the places of an older configuration could not be written down, its
    /// devices still find them until the service stops.
    pub(crate) fn hold(&self, places: Places) {
        self.file
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .places = places;
    }

    /// Takes the places a configuration from before ADR-0228 held, where
    /// none are kept here yet: a machine that has kept them here once
    /// keeps what it kept, and an older file put back later does not move
    /// its devices.
    ///
    /// # Errors
    ///
    /// When the file cannot be written; nothing is changed then.
    pub(crate) fn adopt(&self, places: Places) -> Result<bool, PlacesError> {
        if !self.places().is_empty() {
            return Ok(false);
        }
        self.keep(places)
    }

    /// Changes the file on disk and then here, where the change changes
    /// anything.
    fn change(&self, how: impl FnOnce(&mut File)) -> Result<bool, PlacesError> {
        let mut file = self.file.write().unwrap_or_else(PoisonError::into_inner);
        let mut next = file.clone();
        how(&mut next);
        if next == *file {
            return Ok(false);
        }
        if let Some(path) = &self.path {
            if !self.writable {
                return Err(PlacesError::Unsecured);
            }
            write(path, &next)?;
        }
        *file = next;
        Ok(true)
    }
}

/// Reads the file: absent is empty; what cannot be believed, read or parsed,
/// and places the check refuses, are said by the caller.
fn read(path: &std::path::Path) -> Result<File, String> {
    let opened = hwcockpit_platform::folder::open_trusted(path)
        .map_err(|problem| format!("it cannot be checked: {problem}"))?;
    let file = match opened {
        hwcockpit_platform::folder::Opened::Trusted(file) => file,
        hwcockpit_platform::folder::Opened::Missing => return Ok(File::default()),
        hwcockpit_platform::folder::Opened::Untrusted(why) => {
            return Err(format!("it is not trusted: {why}"));
        }
    };
    let mut text = String::new();
    std::io::Read::read_to_string(&mut std::io::Read::take(&file, SIZE_LIMIT), &mut text)
        .map_err(|problem| problem.to_string())?;
    let read: File = serde_json::from_str(&text).map_err(|problem| problem.to_string())?;
    let issues = hwcockpit_config::check_places(&read.places);
    if hwcockpit_config::refused(&issues) {
        return Err(issues
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; "));
    }
    Ok(read)
}

/// Writes the file beside itself and renames it over, as every state file
/// of the service is written: a power cut halfway leaves the old file or the
/// new one, never half of either.
fn write(path: &std::path::Path, file: &File) -> Result<(), PlacesError> {
    let shown = || path.display().to_string();
    let bytes = serde_json::to_vec_pretty(file).map_err(|problem| PlacesError::File {
        path: shown(),
        source: std::io::Error::other(problem),
    })?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|source| PlacesError::File {
            path: parent.display().to_string(),
            source,
        })?;
    }
    let fresh = path.with_extension("json.new");
    crate::folders::write_fresh(&fresh, &bytes).map_err(|source| PlacesError::File {
        path: fresh.display().to_string(),
        source,
    })?;
    hwcockpit_platform::folder::replace_through(&fresh, path).map_err(|problem| PlacesError::File {
        path: shown(),
        source: std::io::Error::other(problem),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Scratch;
    use hwcockpit_config::Anchor;

    fn anchor(slot: u32, fingerprint: &str) -> Anchor {
        Anchor {
            slot,
            fingerprint: fingerprint.to_owned(),
        }
    }

    fn board(maker: &str, product: &str) -> Board {
        Board {
            maker: maker.to_owned(),
            product: product.to_owned(),
        }
    }

    /// What is kept is read back by the next start, and what is kept again
    /// unchanged is not written again.
    #[test]
    fn the_places_and_the_board_outlive_a_restart() {
        let scratch = Scratch::new();
        let path = scratch.path().join("state").join("places.json");
        let kept = KeptPlaces::at(path.clone());
        let places = Places {
            drives: vec![anchor(0, "a1b2c3d4e5f60718")],
            gpu_nvidia: vec![anchor(1, "0718a1b2c3d4e5f6")],
            ..Places::default()
        };
        assert!(kept.keep(places.clone()).expect("written"));
        assert!(!kept.keep(places.clone()).expect("nothing to write"));
        assert!(
            kept.keep_board(board("ASUSTeK COMPUTER INC.", "P8Z77-I DELUXE"))
                .expect("written")
        );

        let again = KeptPlaces::at(path);
        assert_eq!(again.places(), places);
        assert_eq!(
            again.board(),
            Some(board("ASUSTeK COMPUTER INC.", "P8Z77-I DELUXE"))
        );
    }

    /// A board whose firmware names nothing anchors nothing, and replaces no
    /// board that was named.
    #[test]
    fn a_board_without_a_name_is_not_kept() {
        let kept = KeptPlaces::holding(Places::default());
        assert!(
            !kept
                .keep_board(board("To be filled by O.E.M.", ""))
                .expect("ok")
        );
        assert_eq!(kept.board(), None);
    }

    /// The places of a configuration from before ADR-0228 are taken where
    /// none are kept yet, and not over places kept already.
    #[test]
    fn the_places_of_an_older_file_are_adopted_once() {
        let kept = KeptPlaces::holding(Places::default());
        let older = Places {
            drives: vec![anchor(0, "a1b2c3d4e5f60718")],
            ..Places::default()
        };
        assert!(kept.adopt(older.clone()).expect("adopted"));
        let other = Places {
            drives: vec![anchor(3, "0718a1b2c3d4e5f6")],
            ..Places::default()
        };
        assert!(!kept.adopt(other).expect("not adopted"));
        assert_eq!(kept.places(), older);
    }

    /// A file whose places give two drives one place, or that is not JSON,
    /// is said and taken as empty - the devices are given places afresh.
    #[test]
    fn a_file_that_cannot_be_used_gives_the_places_afresh() {
        let scratch = Scratch::new();
        let path = scratch.path().join("places.json");
        std::fs::write(
            &path,
            r#"{"places":{"drives":[{"slot":0,"fingerprint":"a1b2c3d4e5f60718"},{"slot":0,"fingerprint":"0718a1b2c3d4e5f6"}]}}"#,
        )
        .expect("written");
        assert!(KeptPlaces::at(path.clone()).places().is_empty());
        std::fs::write(&path, "{ not json").expect("written");
        assert!(KeptPlaces::at(path).places().is_empty());
    }

    /// A run whose data directory is not its own writes nothing (ADR-0221).
    #[test]
    fn a_store_that_may_not_write_refuses_and_keeps_what_it_had() {
        let scratch = Scratch::new();
        let kept = KeptPlaces {
            writable: false,
            ..KeptPlaces::at(scratch.path().join("places.json"))
        };
        let places = Places {
            drives: vec![anchor(0, "a1b2c3d4e5f60718")],
            ..Places::default()
        };
        assert!(matches!(kept.keep(places), Err(PlacesError::Unsecured)));
        assert!(kept.places().is_empty());
        assert!(!scratch.path().join("places.json").exists());
    }
}
