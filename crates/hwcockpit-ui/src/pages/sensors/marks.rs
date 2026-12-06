// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which sensors are favourites and which are hidden from the sensors' list.
//!
//! A preference of the window and not a setting of the page: kept in
//! `ui.json` (`sensor_favourites`, `sensor_hidden`; `preferences.rs`) and not
//! in the page's address, where the search and the grouping live - a list
//! of hidden sensors that travelled in an address would hide them on another
//! machine.
//!
//! **By identifier**, stable across starts. A name this machine does not
//! report marks nothing and stays in the list; the page counts and draws by
//! the rows it has (`hidden_among` in `list.rs`).
//!
//! The window reads `ui.json` as it opens (`State::from_preferences`), so
//! the lists are there before the page is, and a press writes both lists
//! whole at once, through the frame's choices to store
//! (`Keep::SensorMarks`).

use std::collections::BTreeSet;

use super::list::ids_of;
use crate::preferences::SensorMarks;

/// A list with one identifier put in, or taken out if it was there
/// (`toggled`): at the end, so that the list reads in the order things were
/// marked - "the last one I hid" is its last line.
pub(crate) fn toggled(ids: &[String], id: &str) -> Vec<String> {
    if ids.iter().any(|each| each == id) {
        ids.iter().filter(|each| *each != id).cloned().collect()
    } else {
        let mut next = ids.to_vec();
        next.push(id.to_owned());
        next
    }
}

/// The favourites and the hidden sensors of the window (`Marks`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Marks {
    /// The favourites, in the order they were marked.
    pub(crate) favourites: Vec<String>,
    /// The hidden sensors, in the order they were hidden.
    pub(crate) hidden: Vec<String>,
}

impl Marks {
    /// The marks as `ui.json` keeps them.
    pub(crate) fn restored(stored: SensorMarks) -> Self {
        Self {
            favourites: stored.favourites,
            hidden: stored.hidden,
        }
    }

    /// The favourites as the table asks for them: is this one marked?
    pub(crate) fn favourite_set(&self) -> BTreeSet<String> {
        ids_of(&self.favourites)
    }

    /// The hidden sensors, likewise.
    pub(crate) fn hidden_set(&self) -> BTreeSet<String> {
        ids_of(&self.hidden)
    }

    /// Marks a sensor as a favourite, or takes the mark off again; says
    /// both lists as they are to be stored.
    pub(crate) fn toggle_favourite(&mut self, id: &str) -> SensorMarks {
        self.favourites = toggled(&self.favourites, id);
        self.stored()
    }

    /// Hides a sensor from the list, or brings it back; says both lists.
    pub(crate) fn toggle_hidden(&mut self, id: &str) -> SensorMarks {
        self.hidden = toggled(&self.hidden, id);
        self.stored()
    }

    /// Both lists whole, as a write sends them.
    fn stored(&self) -> SensorMarks {
        SensorMarks {
            favourites: self.favourites.clone(),
            hidden: self.hidden.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| (*id).to_owned()).collect()
    }

    #[test]
    fn an_identifier_goes_in_at_the_end_and_out_again() {
        assert_eq!(toggled(&owned(&["a", "b"]), "c"), owned(&["a", "b", "c"]));
        assert_eq!(toggled(&owned(&["a", "b", "c"]), "b"), owned(&["a", "c"]));
        // The list it was handed stays as it was.
        let list = owned(&["a"]);
        let _ = toggled(&list, "b");
        assert_eq!(list, owned(&["a"]));
    }

    #[test]
    fn a_press_writes_both_lists_whole() {
        let mut marks = Marks::restored(SensorMarks {
            favourites: owned(&["cpu/0/temp/package"]),
            hidden: owned(&["storage/9/temp/composite"]),
        });
        let written = marks.toggle_favourite("lpc/nct6779d/fan/1");
        assert_eq!(
            written.favourites,
            owned(&["cpu/0/temp/package", "lpc/nct6779d/fan/1"])
        );
        // A name this machine does not report is kept.
        assert_eq!(written.hidden, owned(&["storage/9/temp/composite"]));
        let written = marks.toggle_hidden("lpc/nct6779d/fan/1");
        assert_eq!(
            written.hidden,
            owned(&["storage/9/temp/composite", "lpc/nct6779d/fan/1"])
        );
        // A favourite that is hidden is both.
        assert!(marks.favourite_set().contains("lpc/nct6779d/fan/1"));
        assert!(marks.hidden_set().contains("lpc/nct6779d/fan/1"));
    }
}
