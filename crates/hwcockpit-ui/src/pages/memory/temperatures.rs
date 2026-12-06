// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The modules' temperatures over the SMBus (ADR-0180): the rows of the
//! block "Temperatur der Module" and the block that draws them under what
//! the memory is fitted with.
//!
//! - **One row per module that answered on the bus**, by its place there -
//!   never matched to the firmware's socket names, which stand in
//!   "Bestückung" beside it.
//! - **A module that is read** shows its sensor's reading in the current
//!   frame, in the unit chosen; a gap with its reason where the frame has
//!   none (ADR-0026), its last value with "Stand" where it is stale
//!   (ADR-0117).
//! - **A module that is not read** says "Temperatur nicht lesbar", and why as
//!   a sentence under the row: every reason is something only a write would
//!   change.
//! - **A bus that was not scanned** is one row with the reason alone.
//! - **Nothing to say is no block.**

use egui::{Id, Ui};
use hwcockpit_ipc::ModuleTemperatures;

use super::rows::{self, Figure, Row};
use crate::look::{Palette, SPACE, size};
use crate::pages::overview::figures::Lookup;
use crate::quality::last_of;
use crate::shell::State;
use crate::shell::text::{Face, Text};
use crate::words::Words;
use crate::words::locale::Places;

/// One row of the block (`TemperatureRow`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TemperatureRow {
    /// Unique in the block: `slot-2`, or `scan` for a bus not scanned.
    pub(super) key: String,
    /// "Modul auf Platz 2", or "Temperatur nicht lesbar" for the whole bus.
    pub(super) label: String,
    /// The label's tip: the place's address, and why it is not a socket.
    pub(super) tip: Option<String>,
    /// The sensor whose reading stands in the row, where the module is read.
    pub(super) sensor: Option<String>,
    /// Why there is no reading, as a sentence, where there is none.
    pub(super) reason: Option<String>,
}

/// The block's rows, or nothing where there is nothing to say.
pub(super) fn module_temperature_rows_of(
    temperatures: Option<&ModuleTemperatures>,
    words: &dyn Words,
) -> Option<Vec<TemperatureRow>> {
    let temperatures = temperatures?;
    if let Some(reason) = &temperatures.reason {
        return Some(vec![TemperatureRow {
            key: "scan".to_owned(),
            label: words.module_temp_unreadable().to_owned(),
            tip: None,
            sensor: None,
            reason: Some(words.module_temp_reason(reason).to_owned()),
        }]);
    }
    let mut modules = temperatures.modules.clone();
    if modules.is_empty() {
        return None;
    }
    modules.sort_by_key(|module| module.slot);
    Some(
        modules
            .iter()
            .map(|module| TemperatureRow {
                key: format!("slot-{}", module.slot),
                label: words.module_on_bus(module.slot),
                tip: Some(words.module_on_bus_why(module.slot)),
                sensor: module.sensor.clone(),
                reason: module.sensor.is_none().then(|| {
                    words
                        .module_temp_reason(module.reason.as_deref().unwrap_or("no_sensor"))
                        .to_owned()
                }),
            })
            .collect(),
    )
}

/// Draws the block from `top` across `width`: its head, and its
/// rows 4 px under it. Says how tall it came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the block's place, what it says and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    left: f32,
    width: f32,
    top: f32,
    rows: &[TemperatureRow],
    look: &Lookup<'_>,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let mut y =
        top + rows::head(
            ui,
            id.with("head"),
            left,
            width,
            top,
            words.module_temps_head(),
            (words.module_temps_source(), words.module_temps_source_why()),
            palette,
            state,
        ) + SPACE[1];
    let painter = ui.painter();
    let drawn: Vec<Row<'_>> = rows
        .iter()
        .map(|row| {
            let name = Text::new(
                painter,
                &row.label,
                Face::Body,
                size::TEXT,
                0.0,
                palette.ink_dim,
            );
            let mut gap = row.reason.clone();
            let mut unread = None;
            let figure = row.sensor.as_deref().map(|sensor| {
                let value = look.now(Some(sensor));
                let quality = value
                    .is_none()
                    .then(|| look.quality(Some(sensor)))
                    .flatten();
                let shown = value.or_else(|| last_of(quality));
                let said = shown.map_or_else(
                    || words.reading(None, "temperature"),
                    |shown| {
                        words.locale().temperature(
                            shown,
                            Places {
                                places: 1,
                                fixed: true,
                            },
                        )
                    },
                );
                if shown.is_none() {
                    gap = Some(words.memory_no_reading().to_owned());
                }
                Figure::new(
                    painter,
                    &said,
                    value,
                    quality,
                    shown.is_some(),
                    now,
                    palette,
                    words,
                )
            });
            // The bus's own row says this as its label already.
            if row.sensor.is_none() && row.key != "scan" {
                unread = Some(Text::new(
                    painter,
                    words.module_temp_unreadable(),
                    Face::Body,
                    size::TEXT,
                    0.0,
                    palette.ink_faint,
                ));
            }
            Row {
                name,
                why: row.tip.as_deref(),
                trust: None,
                figure,
                unread,
                gap,
            }
        })
        .collect();
    y += rows::show_rows(ui, id.with("rows"), left, width, y, &drawn, palette, state);
    y - top
}

#[cfg(test)]
mod tests {
    //! A row per module by its place on the bus, a
    //! reason where a module is not read, one row for a bus not scanned, no
    //! block where there is nothing to say - and a sentence of its own for
    //! every code the service sends, in both catalogues.

    use hwcockpit_ipc::ModuleTemperature;

    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn german() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    fn english() -> Speech {
        Speech::new(Locale::restore(Some("en"), None, "en-GB"))
    }

    /// The codes a module is not read for.
    const MODULE_REASONS: [&str; 4] = [
        "no_sensor",
        "sensor_disabled",
        "registers_hidden",
        "two_byte_addressing",
    ];

    /// The codes the whole bus is not scanned for.
    const SCAN_REASONS: [&str; 6] = [
        "no_driver",
        "no_controller",
        "bus_busy",
        "bus_refused",
        "no_lock",
        "other_port",
    ];

    /// The made-up machine: two DDR4 sensors, one DDR5 hub that hides its
    /// registers.
    fn scanned() -> ModuleTemperatures {
        let module = |slot: u8, sensor: Option<&str>, reason: Option<&str>| ModuleTemperature {
            slot,
            device: sensor.map(|_| "jc42".to_owned()),
            sensor: sensor.map(str::to_owned),
            reason: reason.map(str::to_owned),
        };
        ModuleTemperatures {
            controller: Some("i801".to_owned()),
            reason: None,
            modules: vec![
                module(2, Some("memory/dimm-2/temp/module"), None),
                module(0, Some("memory/dimm-0/temp/module"), None),
                module(3, None, Some("registers_hidden")),
            ],
        }
    }

    #[test]
    fn a_row_per_module_by_its_place_on_the_bus_in_order() {
        let speech = german();
        let words: &dyn Words = &*speech;
        let rows = module_temperature_rows_of(Some(&scanned()), words).expect("a block");
        let keys: Vec<&str> = rows.iter().map(|row| row.key.as_str()).collect();
        assert_eq!(keys, ["slot-0", "slot-2", "slot-3"]);
        assert_eq!(
            rows[0],
            TemperatureRow {
                key: "slot-0".to_owned(),
                label: words.module_on_bus(0),
                tip: Some(words.module_on_bus_why(0)),
                sensor: Some("memory/dimm-0/temp/module".to_owned()),
                reason: None,
            }
        );
        assert_eq!(rows[0].label, "Modul auf Platz 0");
        // Why a module is not read.
        assert_eq!(rows[2].sensor, None);
        assert_eq!(
            rows[2].reason.as_deref(),
            Some(words.module_temp_reason("registers_hidden"))
        );
    }

    #[test]
    fn one_row_with_the_reason_where_the_bus_was_not_scanned() {
        let speech = german();
        let words: &dyn Words = &*speech;
        let rows = module_temperature_rows_of(
            Some(&ModuleTemperatures {
                controller: Some("piix4".to_owned()),
                reason: Some("bus_busy".to_owned()),
                modules: Vec::new(),
            }),
            words,
        );
        assert_eq!(
            rows,
            Some(vec![TemperatureRow {
                key: "scan".to_owned(),
                label: words.module_temp_unreadable().to_owned(),
                tip: None,
                sensor: None,
                reason: Some(words.module_temp_reason("bus_busy").to_owned()),
            }])
        );
        assert_eq!(words.module_temp_unreadable(), "Temperatur nicht lesbar");
    }

    #[test]
    fn no_block_where_there_is_nothing_to_say() {
        let speech = german();
        let words: &dyn Words = &*speech;
        // A service older than ADR-0180, or soldered memory: nothing sent.
        assert_eq!(module_temperature_rows_of(None, words), None);
        // A scan where no module answered.
        assert_eq!(
            module_temperature_rows_of(
                Some(&ModuleTemperatures {
                    controller: Some("i801".to_owned()),
                    ..ModuleTemperatures::default()
                }),
                words
            ),
            None
        );
    }

    #[test]
    fn the_tip_names_the_place_s_spd_address() {
        assert!(german().module_on_bus_why(2).contains("52h"));
        assert!(english().module_on_bus_why(7).contains("57h"));
    }

    #[test]
    fn every_reason_has_a_sentence_of_its_own_in_both_languages() {
        for speech in [german(), english()] {
            let codes: Vec<&str> = MODULE_REASONS
                .iter()
                .chain(&SCAN_REASONS)
                .copied()
                .collect();
            let said: Vec<&str> = codes
                .iter()
                .map(|code| speech.module_temp_reason(code))
                .collect();
            for (code, sentence) in codes.iter().zip(&said) {
                assert!(
                    !sentence
                        .chars()
                        .all(|letter| letter.is_ascii_lowercase() || letter == '_'),
                    "{code}"
                );
            }
            let mut unique = said.clone();
            unique.sort_unstable();
            unique.dedup();
            assert_eq!(unique.len(), said.len());
        }
    }

    #[test]
    fn each_module_s_reason_says_only_a_write_would_change_it() {
        for code in ["sensor_disabled", "registers_hidden", "two_byte_addressing"] {
            assert!(
                german().module_temp_reason(code).contains("Schreibzugriff"),
                "{code}"
            );
            assert!(
                english().module_temp_reason(code).contains("write"),
                "{code}"
            );
        }
    }

    #[test]
    fn a_code_this_build_does_not_know_is_shown_as_it_came() {
        assert_eq!(
            german().module_temp_reason("something_new"),
            "something_new"
        );
        assert_eq!(
            english().module_temp_reason("something_new"),
            "something_new"
        );
    }
}
