// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The three switches that send the hardware or its firmware something for a
//! reading, one card each, built alike so that they read alike: the board's
//! embedded controller (ADR-0181), the processor's SMU table (ADR-0183) and
//! an ASUS notebook's fans (ADR-0185). Each stands only where the service
//! offers its switch (`offers` in `settings.rs`).
//!
//! **What a card shows**: the switch, a tick box like the page's others
//! (`tick.rs`), with what reading brings under its name; **what it costs,
//! always** - printed beside the switch whether it is on or off, it is what
//! the switch is about; and **what the service does now**, in a line of its
//! own after the risk, which can differ from what is stored - on, and
//! stopped - and then takes the colour of a setting that does not decide
//! right now (`Hint::overridden`). The SMU table's card says under it the
//! table's version and the two memory clocks of a check that failed. No
//! question before switching on: the risk already stands beside the box.
//!
//! **Changing it** goes as the page stores (`Settings::write`
//! with `Change::Switch`), said in a receipt. The service follows from its
//! next pass, and the bridge reads the description again after the store,
//! so the state line moves with it. It takes the right "Verwalten": without
//! it, without the service and before the configuration has been read, the
//! box is locked and the card says why at its foot (`locked`), across its
//! width, where a sentence under the box would squeeze the risk beside it.
//! A refusal for the right is said in the card's own sentence for it, the
//! words every save has naming "Bedienen".

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{Id, Rect, Ui, pos2, vec2};
use hwcockpit_ipc::SystemInfo;

use super::tick::{self, Tick};
use crate::bridge::{Failure, FailureCode};
use crate::components::settings_row::{self, Hint, Shape, Words as RowWords};
use crate::look::{Palette, SPACE};
use crate::shell::toasts::{ToastKind, Toasts};
use crate::shell::{State, snapped};
use crate::words::Words;

/// Which of the three switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Which {
    /// `general.embedded_controller`.
    Embedded,
    /// `general.smu_table`.
    Smu,
    /// `general.asus_firmware_fans`.
    NotebookFans,
}

impl Which {
    /// Its key in `general` of the configuration.
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::Embedded => "embedded_controller",
            Self::Smu => "smu_table",
            Self::NotebookFans => "asus_firmware_fans",
        }
    }

    /// The card's name.
    fn name(self, words: &dyn Words) -> &'static str {
        match self {
            Self::Embedded => words.embedded_controller(),
            Self::Smu => words.smu_heading(),
            Self::NotebookFans => words.af_heading(),
        }
    }

    /// Why it is locked without the right "Verwalten".
    fn needs_manage(self, words: &dyn Words) -> &'static str {
        match self {
            Self::Embedded => words.needs_manage_ec(),
            Self::Smu => words.needs_manage_smu(),
            Self::NotebookFans => words.needs_manage_af(),
        }
    }

    /// The receipt of a change.
    fn changed(self, on: bool, words: &dyn Words) -> &'static str {
        match self {
            Self::Embedded => words.ec_changed(on),
            Self::Smu => words.smu_changed(on),
            Self::NotebookFans => words.af_changed(on),
        }
    }

    /// The switch as stored.
    pub(super) fn stored(self, general: &hwcockpit_config::General) -> bool {
        match self {
            Self::Embedded => general.embedded_controller,
            Self::Smu => general.smu_table,
            Self::NotebookFans => general.asus_firmware_fans,
        }
    }
}

/// What the service says it does with the switch's source now, read from
/// `system.info` (`ec`, `smu`, `notebook_fans`).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Doing {
    pub(super) state: String,
    pub(super) reason: Option<String>,
    /// Whether the notebook's model is listed (the fans' card only).
    pub(super) listed: bool,
    /// The SMU table's version, and the two memory clocks of a check that
    /// failed, in megahertz (the SMU table's card only).
    pub(super) version: Option<u32>,
    pub(super) clocks: Option<(f64, f64)>,
}

impl Doing {
    /// What the service says of `which`, where it says anything.
    pub(super) fn of(info: &SystemInfo, which: Which) -> Option<Self> {
        let value = serde_json::to_value(info).ok()?;
        let said = match which {
            Which::Embedded => &value["embedded_controller"],
            Which::Smu => &value["processor"]["smu"],
            Which::NotebookFans => &value["notebook_fans"],
        };
        let state = said["state"].as_str()?.to_owned();
        Some(Self {
            state,
            reason: said["reason"].as_str().map(str::to_owned),
            listed: said["listed"] == serde_json::json!(true),
            version: said["version"]
                .as_u64()
                .and_then(|version| u32::try_from(version).ok()),
            clocks: said["found_mhz"]
                .as_f64()
                .zip(said["expected_mhz"].as_f64()),
        })
    }

    /// Whether what the service does is not what the switch says (`astray`):
    /// on, and without a driver or stopped - for the table also discarded or
    /// of a version nobody knows; for the fans stopped alone.
    pub(super) fn astray(&self, which: Which) -> bool {
        match which {
            Which::Embedded => matches!(self.state.as_str(), "no_driver" | "stopped"),
            Which::Smu => matches!(
                self.state.as_str(),
                "implausible" | "unknown_version" | "no_driver" | "stopped"
            ),
            Which::NotebookFans => self.state == "stopped",
        }
    }

    /// The state's sentence.
    pub(super) fn said(&self, which: Which, words: &dyn Words) -> String {
        let reason = self.reason.as_deref();
        match which {
            Which::Embedded => words.ec_state(&self.state, reason),
            Which::Smu => words.smu_state(&self.state, reason),
            Which::NotebookFans => words.af_state(&self.state, reason, self.listed),
        }
    }

    /// What stands under the state's sentence on the SMU table's card: the
    /// table's version once the SMU has been asked, and the two memory
    /// clocks of a check that failed, each written as the sensors page
    /// writes a clock (`details`).
    pub(super) fn details(&self, which: Which, words: &dyn Words) -> Option<String> {
        if which != Which::Smu {
            return None;
        }
        let megahertz = |value: f64| {
            format!(
                "{} {}",
                words.reading(Some(value), "clock"),
                words.unit("clock", Some(value))
            )
        };
        let mut parts = Vec::new();
        if let Some(version) = self.version {
            parts.push(words.smu_version(version));
        }
        if let Some((found, expected)) = self.clocks {
            parts.push(words.smu_memory_clock_check(&megahertz(found), &megahertz(expected)));
        }
        (!parts.is_empty()).then(|| parts.join(" · "))
    }
}

/// What one card keeps from frame to frame.
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct Card {
    /// The state a press asked for, while it is being stored: the box shows
    /// it until what is stored has been read back (`wanted`).
    pub(super) wanted: Option<bool>,
    /// Whether a change is on its way (`busy`).
    pub(super) busy: bool,
}

/// Why the box cannot be switched right now (`locked`), in the order the
/// reasons matter: no service, nothing read to switch from, no right.
pub(super) fn locked(
    which: Which,
    connected: bool,
    stored: Option<bool>,
    can_manage: bool,
    words: &dyn Words,
) -> Option<&'static str> {
    if !connected {
        Some(words.setting_needs_service())
    } else if stored.is_none() {
        Some(words.setting_not_read())
    } else if !can_manage {
        Some(which.needs_manage(words))
    } else {
        None
    }
}

impl Card {
    /// A change stored: said in its receipt; the box shows what is stored
    /// again.
    pub(super) fn stored(
        &mut self,
        which: Which,
        on: bool,
        toasts: &mut Toasts,
        now: f64,
        words: &dyn Words,
    ) {
        self.wanted = None;
        self.busy = false;
        toasts.show(ToastKind::Ok, which.changed(on, words), None, now);
    }

    /// A change refused: a refusal for the right in the card's own words,
    /// every other in the words every save has.
    pub(super) fn failed(
        &mut self,
        which: Which,
        failure: &Failure,
        toasts: &mut Toasts,
        now: f64,
        words: &dyn Words,
    ) {
        self.wanted = None;
        self.busy = false;
        let hint = if failure.code == FailureCode::Unauthorized {
            which.needs_manage(words).to_owned()
        } else {
            words.store_refusal(&failure.said(), "")
        };
        toasts.show(
            ToastKind::Crit,
            words.display_not_changed(),
            Some(&hint),
            now,
        );
    }
}

/// What the page knows for one card.
pub(super) struct Facts<'a> {
    pub(super) which: Which,
    pub(super) connected: bool,
    pub(super) can_manage: bool,
    /// The switch as stored; nothing until the configuration has been read.
    pub(super) stored: Option<bool>,
    pub(super) doing: &'a Doing,
}

/// Draws the card's body from `top` - under its head -, `width` wide; says
/// where it ends, and the state a press asked for.
#[expect(
    clippy::too_many_arguments,
    reason = "the card's place, what it knows and the frame's state"
)]
pub(super) fn body(
    ui: &Ui,
    id: Id,
    left: f32,
    top: f32,
    width: f32,
    card: &mut Card,
    facts: &Facts<'_>,
    palette: &Palette,
    state: &mut State,
) -> (f32, Option<bool>) {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let which = facts.which;
    let locked = locked(
        which,
        facts.connected,
        facts.stored,
        facts.can_manage,
        words,
    );
    let (what, risk, label) = match which {
        Which::Embedded => (words.ec_what(), words.ec_risk(), words.ec_switch()),
        Which::Smu => (words.smu_what(), words.smu_risk(), words.smu_switch()),
        Which::NotebookFans => (words.af_what(), words.af_risk(), words.af_switch()),
    };
    let astray = facts.doing.astray(which);
    let said = facts.doing.said(which, words);
    let details = facts.doing.details(which, words);
    let tone = |says| {
        if astray {
            Hint::overridden(says)
        } else {
            Hint::of(says)
        }
    };
    let mut about = vec![Hint::of(what), Hint::of(risk), tone(said.as_str())];
    if let Some(details) = details.as_deref() {
        about.push(tone(details));
    }
    let row = settings_row::lay_shaped(
        ui,
        left,
        top,
        width,
        true,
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
    let asked = tick::show(
        ui,
        id.with("switch"),
        row.control.min,
        row.label_box(),
        Tick {
            checked: card.wanted.unwrap_or(facts.stored == Some(true)),
            unknown: facts.stored.is_none(),
            locked: locked.is_some() || card.busy,
            busy: card.busy,
        },
        palette,
        state,
    );
    crate::shell::access::pointed(
        ui,
        id.with("switch"),
        false,
        &about
            .iter()
            .map(|hint| hint.says.to_owned())
            .chain(locked.map(str::to_owned))
            .collect::<Vec<_>>(),
    );
    let mut y = top + row.height;
    if let Some(locked) = locked {
        // Why it cannot be switched, parted from the row as a row is.
        ui.painter().rect_filled(
            snapped(ui, Rect::from_min_size(pos2(left, y), vec2(width, 1.0))),
            0.0,
            palette.line_soft,
        );
        y = settings_row::paint_sentences(
            ui,
            &[Hint::of(locked)],
            left + SPACE[6],
            y + 1.0 + SPACE[5],
            width - 2.0 * SPACE[6],
            palette,
        ) + SPACE[5];
    }
    let change = asked.filter(|_| locked.is_none() && !card.busy);
    if let Some(on) = change {
        card.wanted = Some(on);
        card.busy = true;
    }
    (y, change)
}

/// The card's name, for its head.
pub(super) fn name(which: Which, words: &dyn Words) -> &'static str {
    which.name(words)
}

#[cfg(test)]
mod tests {
    //! The embedded controller, the SMU table and the notebook's fans on the
    //! settings page; drawing and storing through the page are in `tests.rs`.

    use serde_json::json;

    use super::*;
    use crate::words::Speech;

    fn doing(said: &serde_json::Value) -> Doing {
        Doing {
            state: said["state"].as_str().unwrap_or_default().to_owned(),
            reason: said["reason"].as_str().map(str::to_owned),
            listed: said["listed"] == json!(true),
            version: said["version"]
                .as_u64()
                .and_then(|version| u32::try_from(version).ok()),
            clocks: said["found_mhz"]
                .as_f64()
                .zip(said["expected_mhz"].as_f64()),
        }
    }

    #[test]
    fn what_the_service_does_is_said_and_coloured_where_it_is_not_what_is_stored() {
        let words = Speech::default();
        let off = doing(&json!({ "state": "off" }));
        assert_eq!(
            off.said(Which::Embedded, &*words),
            "Aus – HardwareCockpit spricht den Embedded Controller nicht an."
        );
        assert!(!off.astray(Which::Embedded));
        let stopped = doing(&json!({ "state": "stopped", "reason": "bank_not_restored" }));
        assert!(stopped.astray(Which::Embedded));
        assert!(
            stopped
                .said(Which::Embedded, &*words)
                .starts_with("Angehalten: HardwareCockpit konnte die Registerbank")
        );
        // Every state of the table where the switch is on and the table is
        // not read is coloured.
        for state in ["implausible", "unknown_version", "no_driver", "stopped"] {
            assert!(
                doing(&json!({ "state": state })).astray(Which::Smu),
                "{state}"
            );
        }
        assert!(!doing(&json!({ "state": "reading" })).astray(Which::Smu));
        // The fans' card colours a stop alone.
        assert!(!doing(&json!({ "state": "no_driver" })).astray(Which::NotebookFans));
        let listed = doing(&json!({ "state": "stopped", "reason": "failed", "listed": true }));
        assert_eq!(
            listed.said(Which::NotebookFans, &*words),
            "Angehalten: Die Firmware hat die Abfrage mehrmals abgelehnt. HardwareCockpit fragt sie nicht mehr, bis der Dienst neu startet."
        );
    }

    /// "marks a discarded table as a setting that does not decide, with the
    /// two memory clocks", and "the table's version".
    #[test]
    fn the_table_s_version_and_the_clocks_of_a_failed_check_stand_under_its_state() {
        let words = Speech::default();
        let reading = doing(&json!({ "state": "reading", "version": 0x0024_0903 }));
        assert_eq!(
            reading.details(Which::Smu, &*words).as_deref(),
            Some("Version der Tabelle: 0x00240903")
        );
        let discarded = doing(&json!({
            "state": "implausible",
            "version": 0x0024_0903,
            "found_mhz": 1200.0,
            "expected_mhz": 1600.0,
        }));
        assert_eq!(
            discarded.details(Which::Smu, &*words).as_deref(),
            Some(
                "Version der Tabelle: 0x00240903 · Speichertakt in der Tabelle: 1.200 MHz, erwartet: 1.600 MHz"
            )
        );
        assert_eq!(discarded.details(Which::Embedded, &*words), None);
    }

    #[test]
    fn it_is_locked_without_the_service_before_the_reading_and_without_the_right() {
        let words = Speech::default();
        for which in [Which::Embedded, Which::Smu, Which::NotebookFans] {
            assert_eq!(
                locked(which, false, Some(false), true, &*words),
                Some(words.setting_needs_service())
            );
            assert_eq!(
                locked(which, true, None, true, &*words),
                Some(words.setting_not_read())
            );
            assert_eq!(
                locked(which, true, Some(false), false, &*words),
                Some(which.needs_manage(&*words))
            );
            assert_eq!(locked(which, true, Some(true), true, &*words), None);
        }
        let manage_how = "Das hat HardwareCockpit nur, wenn es als Administrator läuft: Beende es über das Symbol im Infobereich (Beenden) und starte es mit Rechtsklick › „Als Administrator ausführen“ neu.";
        assert_eq!(
            words.needs_manage_ec(),
            format!("Zum Umschalten fehlt das Recht „Verwalten“. {manage_how}")
        );
    }

    /// "says a refusal for the right in the card's own words, and shows what
    /// is stored".
    #[test]
    fn a_refusal_for_the_right_is_said_in_the_card_s_own_words() {
        let words = Speech::default();
        let mut card = Card {
            wanted: Some(true),
            busy: true,
        };
        let mut toasts = Toasts::default();
        card.failed(
            Which::Smu,
            &Failure::of(FailureCode::Unauthorized),
            &mut toasts,
            0.0,
            &*words,
        );
        assert_eq!(card.wanted, None);
        let said: Vec<_> = toasts.failures().cloned().collect();
        assert_eq!(said[0].title, words.display_not_changed());
        assert_eq!(said[0].hint.as_deref(), Some(words.needs_manage_smu()));
        card.stored(Which::Smu, true, &mut toasts, 0.0, &*words);
        let said: Vec<_> = toasts.receipts().cloned().collect();
        assert_eq!(said[0].title, "Die SMU-Tabelle wird jetzt gelesen.");
    }
}
