// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The card of the two Windows notifications on the settings page
//! (ADR-0106).
//!
//! Like starting with Windows, the switches need neither the service nor a
//! right: they are a preference of the window, kept in `ui.json`
//! (`notify_emergency`, `notify_service_lost` in `preferences.rs`). The
//! window reads them with the rest of `ui.json` when it
//! starts (`State::notifications`) and writes both switches as a press
//! leaves them (`Keep::Notifications`), so the box shows the change at once
//! and nothing is read back; Windows' own settings - do not disturb,
//! notifications per program - apply on top, which the head says.
//!
//! The notifications themselves are the process's, sent also while the
//! window is closed (`notify.rs`, from `watch.rs`), which reads the switches
//! from `ui.json` again each time an occasion comes (`stored_switches`), so
//! a press here counts from the next occasion on. No reading of them can
//! fail on the page: the switches are read with the window's preferences,
//! which are there before the first frame.

use egui::{Id, Ui};

use super::tick::{self, Tick};
use crate::components::settings_row::{self, Hint, Shape, Words as RowWords};
use crate::look::Palette;
use crate::preferences::Notifications;
use crate::shell::State;
use crate::shell::state::Keep;
use crate::words::Words;

/// One of the two switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Which {
    Emergency,
    ServiceLost,
}

/// Both switches with one changed, the other as it stands.
pub(super) fn switched(notices: Notifications, which: Which, on: bool) -> Notifications {
    match which {
        Which::Emergency => Notifications {
            emergency: on,
            ..notices
        },
        Which::ServiceLost => Notifications {
            service_lost: on,
            ..notices
        },
    }
}

/// Draws the card's two rows from `top` - under its head -, `width` wide;
/// says where they end.
pub(super) fn rows(
    ui: &Ui,
    id: Id,
    left: f32,
    top: f32,
    width: f32,
    palette: &Palette,
    state: &mut State,
) -> f32 {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let mut y = top;
    for (index, (which, label, hint)) in [
        (
            Which::Emergency,
            words.notify_emergency(),
            words.notify_emergency_hint(),
        ),
        (
            Which::ServiceLost,
            words.notify_service_lost(),
            words.notify_service_lost_hint(),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let about = [Hint::of(hint)];
        let row = settings_row::lay_shaped(
            ui,
            left,
            y,
            width,
            index == 0,
            &RowWords {
                label,
                tag: None,
                about: &about,
                below: None,
                more: 0.0,
            },
            &[],
            Shape::Single {
                width: tick::SIDE,
                foot: false,
            },
            tick::SIDE,
            palette,
        );
        settings_row::paint(ui, &row, palette);
        let notices = state.notifications;
        let checked = match which {
            Which::Emergency => notices.emergency,
            Which::ServiceLost => notices.service_lost,
        };
        if let Some(on) = tick::show(
            ui,
            id.with(index),
            row.control.min,
            row.label_box(),
            Tick {
                checked,
                unknown: false,
                locked: false,
                busy: false,
            },
            palette,
            state,
        ) {
            let wanted = switched(notices, which, on);
            state.notifications = wanted;
            state.remember(Keep::Notifications(wanted));
        }
        y += row.height;
    }
    y
}

#[cfg(test)]
mod tests {
    //! The notifications on the settings page.

    use super::*;

    #[test]
    fn the_one_switched_is_written_and_the_other_as_it_stands() {
        let both = Notifications {
            emergency: true,
            service_lost: true,
        };
        assert_eq!(
            switched(both, Which::ServiceLost, false),
            Notifications {
                emergency: true,
                service_lost: false,
            }
        );
        assert_eq!(
            switched(both, Which::Emergency, false),
            Notifications {
                emergency: false,
                service_lost: true,
            }
        );
    }
}
