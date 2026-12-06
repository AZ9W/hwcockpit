// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The card "Konfiguration sichern" of the settings page: export, import and
//! the copies the service keeps (F-041, ADR-0023, ADR-0069) -
//! three rows of a plain command (`action.rs`). The card decides only whether its buttons may be
//! pressed, and says why not: an export reads what the service holds, an
//! import changes it and takes "Bedienen", the saved copies are listed by
//! the service and take "Verwalten".
//!
//! What a row starts lives elsewhere - the file work in the window's
//! transfer (`transfer.rs`), the list of copies in its store
//! (`backups.rs`) -, so the command palette starts exactly the same thing.
//! While an export or an import holds the window, every row says so
//! (`transfer.busy`) but the one waiting.
//!
//! The export and the import open Windows' own save and open dialogs first
//! (`files.rs`, through `control::Host`); a dialog closed without a choice
//! ends the press there, without a word.

use egui::{Id, Ui};

use super::action::{self, Action};
use crate::look::Palette;
use crate::shell::State;
use crate::words::Words;

/// Why each row cannot be used right now, in the order the reasons
/// matter.
pub(super) fn refusals(
    connected: bool,
    can_operate: bool,
    can_manage: bool,
    words: &dyn Words,
) -> [Option<&str>; 3] {
    [
        (!connected).then(|| words.export_needs_service()),
        if !connected {
            Some(words.import_needs_service())
        } else if !can_operate {
            Some(words.import_needs_operate())
        } else {
            None
        },
        if !connected {
            Some(words.backups_needs_service())
        } else if !can_manage {
            Some(words.needs_manage_backups())
        } else {
            None
        },
    ]
}

/// Draws the card's three rows from `top` - under its head -, `width` wide;
/// says where they end.
#[expect(
    clippy::too_many_arguments,
    reason = "the card's place, the rights and the frame's state"
)]
pub(super) fn rows(
    ui: &Ui,
    id: Id,
    left: f32,
    top: f32,
    width: f32,
    connected: bool,
    can_operate: bool,
    can_manage: bool,
    palette: &Palette,
    state: &mut State,
) -> f32 {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let [export, import, backups] = refusals(connected, can_operate, can_manage, words);
    let busy = state.transfer.busy();
    let rows = [
        (
            words.export_label(),
            words.export_why(),
            words.export_button(),
            export,
            state.transfer.exporting,
        ),
        (
            words.import_label(),
            words.import_why(),
            words.import_button(),
            import,
            state.transfer.picking,
        ),
        // Nothing waits on this row: the dialog it opens reads the list
        // itself and says so.
        (
            words.backups_earlier(),
            words.backups_earlier_why(),
            words.backups_earlier_button(),
            backups,
            false,
        ),
    ];
    let mut y = top;
    for (index, (label, why, button, refused, waiting)) in rows.into_iter().enumerate() {
        let shown = action::show(
            ui,
            id.with(index),
            left,
            y,
            width,
            index == 0,
            &Action {
                label,
                why,
                note: None,
                more: 0.0,
                elevated: false,
                button,
                running: None,
                refused,
                waiting,
                transfer_busy: busy,
            },
            palette,
            state,
        );
        // Guarded here: the button is refused and not switched off, which
        // leaves its press alive.
        if shown.pressed && refused.is_none() {
            match index {
                0 => state.transfer.export(&mut state.requests),
                1 => {
                    let covered = state.covered();
                    state.transfer.import(covered, &mut state.requests);
                }
                _ => {
                    if !state.transfer.busy() {
                        state.backups.show(&mut state.requests);
                    }
                }
            }
        }
        y += shown.height;
    }
    y
}

#[cfg(test)]
mod tests {
    //! The saved copies on the settings page, and the refusals of the export and the import.

    use super::*;
    use crate::words::Speech;

    #[test]
    fn each_row_names_the_missing_service_before_the_missing_right() {
        let words = Speech::default();
        assert_eq!(
            refusals(false, true, true, &*words),
            [
                Some(words.export_needs_service()),
                Some(words.import_needs_service()),
                Some(words.backups_needs_service()),
            ]
        );
        assert_eq!(
            refusals(true, false, false, &*words),
            [
                None,
                Some(words.import_needs_operate()),
                Some(words.needs_manage_backups()),
            ]
        );
        assert_eq!(refusals(true, true, true, &*words), [None, None, None]);
    }
}
