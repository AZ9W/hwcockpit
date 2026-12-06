// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What of the sensors page's tree was opened and folded by hand (ADR-0194:
//! "what is open is kept for the user in `ui.json`, beside the favourites, and
//! outlasts the window").
//!
//! The favourites' store over again (`marks.rs`), and for its reasons: kept
//! in `ui.json` (`sensor_tree`), read as the window opens, written whole
//! after every change through the frame's choices to store
//! (`Keep::SensorTree`). What the lists mean is `tree.rs`'s. A search does
//! not come here: it opens the tree without changing what is kept.

use super::tree::Folds;

/// What was opened and folded by hand, as it stands (`FoldStore`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct FoldStore {
    /// Replaced whole.
    pub(crate) folds: Folds,
}

impl FoldStore {
    /// What `ui.json` keeps; nothing kept is the tree as it is first drawn.
    pub(crate) fn restored(stored: Option<Folds>) -> Self {
        Self {
            folds: stored.unwrap_or_default(),
        }
    }

    /// Takes the folds as they now are (`change`); says what is to be
    /// stored, where anything changed.
    pub(crate) fn change(&mut self, next: Folds) -> Option<Folds> {
        if next == self.folds {
            return None;
        }
        self.folds = next.clone();
        Some(next)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tree::with_fold;
    use super::*;

    #[test]
    fn a_change_is_taken_and_stored_whole_and_no_change_writes_nothing() {
        let mut store = FoldStore::restored(Some(Folds {
            open: vec!["kind:device:storage/0|temperature".to_owned()],
            folded: Vec::new(),
        }));
        let next = with_fold(&store.folds, "device:cpu/0", false);
        let stored = store.change(next.clone()).expect("a change");
        assert_eq!(stored.open, ["kind:device:storage/0|temperature"]);
        assert_eq!(stored.folded, ["device:cpu/0"]);
        assert_eq!(store.change(next), None);
        assert_eq!(FoldStore::restored(None).folds, Folds::default());
    }
}
