// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the memory is fitted with, as the firmware names it (ADR-0154): the
//! lines of the block "Bestückung" and the block that draws them in the page's left
//! column.
//!
//! - **Entries that are alike share one line** - "8 × 2 GiB · LPDDR5 ·
//!   7467 MT/s · Samsung K3KL8L80CM-MGCT" - by `alike_of`
//!   (`memory_modules.rs`), and their places, in the firmware's own words,
//!   are the tip on the count that stands first in the line.
//! - **Empty sockets are one line**, "2 Steckplätze frei", the places in the
//!   tip: a size of nought is the firmware's word for an empty socket.
//! - **The form in words where the firmware gives one**, and no guess from a
//!   place called "DIMM_A1"; **the configured speed beside the rated one**
//!   where they differ.
//! - **Missing stays missing** (ADR-0026): a field the firmware left empty is
//!   left out of the line, and no entries at all is no block.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{Id, Ui, pos2};
use hwcockpit_ipc::MemoryModule;

use super::rows;
use crate::components::hint;
use crate::look::{Palette, SPACE, size};
use crate::memory_modules::{alike_of, maker_and_part};
use crate::shell::State;
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::words::Words;

/// One line of the block (`ModuleLine`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ModuleLine {
    /// The line in parts, the first the count and size the tip hangs on.
    pub(super) parts: Vec<String>,
    /// Where the entries sit, as the firmware names them; nothing where it
    /// names none.
    pub(super) places: Option<String>,
    /// The line of the empty sockets, quieter than what is fitted.
    pub(super) free: bool,
}

/// The block: the lines of what is fitted, and the one line of empty
/// sockets (`Fitted`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Fitted {
    pub(super) lines: Vec<ModuleLine>,
    pub(super) empty: Option<ModuleLine>,
}

impl Fitted {
    /// The lines in the order they stand: what is fitted, then what is free.
    fn all(&self) -> impl Iterator<Item = &ModuleLine> {
        self.lines.iter().chain(&self.empty)
    }
}

/// The places of some entries, for a tip; nothing where none is named.
fn places_of(modules: &[&MemoryModule], words: &dyn Words) -> Option<String> {
    if modules
        .iter()
        .all(|module| module.place.is_none() && module.bank.is_none())
    {
        return None;
    }
    let places: Vec<String> = modules
        .iter()
        .map(|module| words.module_place(module.place.as_deref(), module.bank.as_deref()))
        .collect();
    Some(words.module_places(&places))
}

/// The parts of a line for `count` entries alike to `module`.
fn parts_of(module: &MemoryModule, count: usize, words: &dyn Words) -> Vec<String> {
    #[expect(clippy::cast_precision_loss, reason = "a module's bytes")]
    let size = module.bytes.map_or_else(
        || words.module_size_unknown().to_owned(),
        |bytes| words.module_size(bytes as f64),
    );
    [
        words.module_count(count, &size),
        module
            .form
            .as_deref()
            .map_or_else(String::new, |form| words.module_form(form).to_owned()),
        module.kind.clone().unwrap_or_default(),
        words.module_speed(module.speed, module.configured),
        maker_and_part(module, words),
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect()
}

/// The block's lines, or nothing where there is no block: a service older
/// than ADR-0154, or firmware that names no memory device.
pub(super) fn fitted_of(modules: &[MemoryModule], words: &dyn Words) -> Option<Fitted> {
    if modules.is_empty() {
        return None;
    }
    let empty: Vec<&MemoryModule> = modules
        .iter()
        .filter(|module| module.bytes == Some(0))
        .collect();
    let lines = alike_of(modules)
        .iter()
        .filter_map(|alike| {
            let first = alike.first()?;
            Some(ModuleLine {
                parts: parts_of(first, alike.len(), words),
                places: places_of(alike, words),
                free: false,
            })
        })
        .collect();
    Some(Fitted {
        lines,
        empty: (!empty.is_empty()).then(|| ModuleLine {
            parts: vec![words.modules_free(empty.len())],
            places: places_of(&empty, words),
            free: true,
        }),
    })
}

/// Draws the block from `top` across `width`: its head, and its
/// lines 4 px under it and apart - the count in the ink with its tip,
/// the rest after it in the dimmer ink, broken where the column ends; the
/// empty sockets in the faint ink. Says how tall it came out.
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
    fitted: &Fitted,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let mut y = top
        + rows::head(
            ui,
            id.with("head"),
            left,
            width,
            top,
            words.modules_head(),
            (words.modules_source(), words.modules_source_why()),
            palette,
            state,
        );
    let painter = ui.painter();
    let line = line_height(size::TEXT);
    for (index, module) in fitted.all().enumerate() {
        y += SPACE[1];
        let (lead_ink, rest_ink) = if module.free {
            (palette.ink_faint, palette.ink_faint)
        } else {
            (palette.ink, palette.ink_dim)
        };
        let first = module.parts.first().map_or("", String::as_str);
        let lead = Text::new(painter, first, Face::Body, size::TEXT, 0.0, lead_ink);
        let baseline = y + lead.baseline_in(line);
        hint::show(
            ui,
            id.with(("line", index)),
            &lead,
            left,
            baseline,
            line,
            module.places.as_deref(),
            palette,
            state,
        );
        let mut lines = 1.0;
        if module.parts.len() > 1 {
            let rest = format!(" · {}", module.parts[1..].join(" · "));
            let broken = wrapped(
                painter,
                &rest,
                Face::Body,
                size::TEXT,
                rest_ink,
                width,
                lead.width(),
            );
            for (at, text) in broken.iter().enumerate() {
                #[expect(clippy::cast_precision_loss, reason = "a line or two")]
                let row = y + at as f32 * line;
                let x = if at == 0 { left + lead.width() } else { left };
                text.paint_in_line(painter, pos2(x, row), line);
            }
            #[expect(clippy::cast_precision_loss, reason = "a line or two")]
            let count = broken.len().max(1) as f32;
            lines = count;
        }
        // The count's dotted line reaches a pixel under its line.
        y += lines * line + if module.places.is_some() { 1.0 } else { 0.0 };
    }
    y - top
}

#[cfg(test)]
mod tests {
    //! The notebook, whose firmware names eight alike
    //! devices of memory on the board, and a desktop board with sticks in
    //! two of four sockets, as the made-up machine's.

    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    const GIB: u64 = 1024 * 1024 * 1024;

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    /// The notebook's eight: two controllers, four channels each, all alike.
    fn notebook() -> Vec<MemoryModule> {
        let mut all = Vec::new();
        for controller in 0..2 {
            for (bank, channel) in ["A", "B", "C", "D"].iter().enumerate() {
                all.push(MemoryModule {
                    place: Some(format!("Controller{controller}-Channel{channel}")),
                    bank: Some(format!("BANK {bank}")),
                    bytes: Some(2 * GIB),
                    form: Some("row_of_chips".to_owned()),
                    kind: Some("LPDDR5".to_owned()),
                    speed: Some(7467),
                    configured: Some(7467),
                    maker: Some("Samsung".to_owned()),
                    part: Some("K3KL8L80CM-MGCT".to_owned()),
                    ..MemoryModule::default()
                });
            }
        }
        all
    }

    /// A stick of the made-up board.
    fn stick() -> MemoryModule {
        MemoryModule {
            bytes: Some(8 * GIB),
            form: Some("dimm".to_owned()),
            kind: Some("DDR3".to_owned()),
            speed: Some(1600),
            configured: Some(1600),
            maker: Some("Kingston".to_owned()),
            part: Some("KHX1600C10D3/8G".to_owned()),
            ..MemoryModule::default()
        }
    }

    fn at(place: &str, bank: &str, module: MemoryModule) -> MemoryModule {
        MemoryModule {
            place: Some(place.to_owned()),
            bank: Some(bank.to_owned()),
            ..module
        }
    }

    fn socket(place: &str, bank: &str) -> MemoryModule {
        MemoryModule {
            place: Some(place.to_owned()),
            bank: Some(bank.to_owned()),
            bytes: Some(0),
            form: Some("dimm".to_owned()),
            ..MemoryModule::default()
        }
    }

    /// The made-up board: two sticks, two empty sockets.
    fn desktop() -> Vec<MemoryModule> {
        vec![
            at("DIMM_A1", "BANK0", stick()),
            socket("DIMM_A2", "BANK1"),
            at("DIMM_B1", "BANK2", stick()),
            socket("DIMM_B2", "BANK3"),
        ]
    }

    #[test]
    fn the_notebook_s_eight_alike_devices_are_one_line_the_places_in_the_tip() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let board = notebook();
        let fitted = fitted_of(&board, words).expect("a block");
        assert_eq!(fitted.lines.len(), 1);
        let line = &fitted.lines[0];
        assert_eq!(
            line.parts,
            [
                "8 × 2 GiB".to_owned(),
                words.module_form("row_of_chips").to_owned(),
                "LPDDR5".to_owned(),
                words.module_speed(Some(7467), Some(7467)),
                "Samsung K3KL8L80CM-MGCT".to_owned(),
            ]
        );
        // Once: rated and configured agree.
        assert_eq!(words.module_speed(Some(7467), Some(7467)), "7467 MT/s");
        let places = line.places.as_deref().unwrap_or_default();
        assert!(places.contains("Controller0-ChannelA (BANK 0)"));
        assert!(places.contains("Controller1-ChannelD (BANK 3)"));
        assert!(places.starts_with("Laut Firmware: "));
        assert_eq!(fitted.empty, None);
    }

    #[test]
    fn the_desktop_s_two_sticks_are_one_line_and_its_two_empty_sockets_another() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let fitted = fitted_of(&desktop(), words).expect("a block");
        let parts: Vec<Vec<String>> = fitted.lines.iter().map(|line| line.parts.clone()).collect();
        assert_eq!(
            parts,
            [[
                "2 × 8 GiB",
                words.module_form("dimm"),
                "DDR3",
                "1600 MT/s",
                "Kingston KHX1600C10D3/8G"
            ]
            .map(str::to_owned)
            .to_vec()]
        );
        assert_eq!(
            fitted.lines[0].places.as_deref(),
            Some("Laut Firmware: DIMM_A1 (BANK0), DIMM_B1 (BANK2)")
        );
        let empty = fitted.empty.expect("the empty sockets");
        assert_eq!(empty.parts, ["2 Steckplätze frei"]);
        assert_eq!(
            empty.places.as_deref(),
            Some("Laut Firmware: DIMM_A2 (BANK1), DIMM_B2 (BANK3)")
        );
        assert_eq!(words.modules_free(1), "1 Steckplatz frei");
    }

    #[test]
    fn entries_that_differ_are_lines_of_their_own_in_the_firmware_s_order() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let board = [
            MemoryModule {
                place: Some("DIMM_A1".to_owned()),
                ..stick()
            },
            MemoryModule {
                place: Some("DIMM_A2".to_owned()),
                bytes: Some(16 * GIB),
                part: Some("KF432C16BB/16".to_owned()),
                ..stick()
            },
            MemoryModule {
                place: Some("DIMM_B1".to_owned()),
                ..stick()
            },
        ];
        let fitted = fitted_of(&board, words).expect("a block");
        let firsts: Vec<&str> = fitted
            .lines
            .iter()
            .map(|line| line.parts[0].as_str())
            .collect();
        assert_eq!(firsts, ["2 × 8 GiB", "16 GiB"]);
        assert_eq!(
            fitted.lines[1].parts.last().map(String::as_str),
            Some("Kingston KF432C16BB/16")
        );
    }

    #[test]
    fn a_maker_from_the_part_number_is_said_so_and_none_is_named_where_there_is_none() {
        // The Ryzen machine's table: two Corsair sticks whose maker the
        // firmware writes as "Unknown"; the service names the maker by the
        // part number.
        let speech = speech();
        let words: &dyn Words = &*speech;
        let corsair = MemoryModule {
            kind: Some("DDR4".to_owned()),
            speed: Some(3200),
            configured: Some(3200),
            maker: Some("Corsair".to_owned()),
            maker_from_part: true,
            part: Some("CMK16GX4M2B3200C16".to_owned()),
            ..stick()
        };
        let empty = |bank: &str| MemoryModule {
            place: Some("DIMM 0".to_owned()),
            bank: Some(bank.to_owned()),
            bytes: Some(0),
            ..MemoryModule::default()
        };
        let board = [
            empty("P0 CHANNEL A"),
            at("DIMM 1", "P0 CHANNEL A", corsair.clone()),
            empty("P0 CHANNEL B"),
            at("DIMM 1", "P0 CHANNEL B", corsair.clone()),
        ];
        let fitted = fitted_of(&board, words).expect("a block");
        assert_eq!(
            fitted.lines[0].parts,
            [
                "2 × 8 GiB",
                words.module_form("dimm"),
                "DDR4",
                "3200 MT/s",
                "Corsair (laut Teilenummer) CMK16GX4M2B3200C16"
            ]
        );
        // Without a maker, the part number alone - no "Unknown", no dash.
        let nameless = MemoryModule {
            maker: None,
            maker_from_part: false,
            ..corsair
        };
        let fitted = fitted_of(&[nameless], words).expect("a block");
        assert_eq!(
            fitted.lines[0].parts.last().map(String::as_str),
            Some("CMK16GX4M2B3200C16")
        );
    }

    #[test]
    fn both_speeds_are_said_where_the_configured_one_differs() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let fitted = fitted_of(
            &[MemoryModule {
                kind: Some("DDR5".to_owned()),
                speed: Some(4800),
                configured: Some(4000),
                ..stick()
            }],
            words,
        )
        .expect("a block");
        assert!(
            fitted.lines[0]
                .parts
                .contains(&words.module_speed(Some(4800), Some(4000)))
        );
        assert_eq!(
            words.module_speed(Some(4800), Some(4000)),
            "4800 MT/s, eingestellt 4000"
        );
    }

    #[test]
    fn a_size_it_does_not_know_is_said_and_every_empty_field_left_out() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let fitted = fitted_of(
            &[MemoryModule {
                place: Some("DIMM_A1".to_owned()),
                ..MemoryModule::default()
            }],
            words,
        )
        .expect("a block");
        assert_eq!(fitted.lines[0].parts, [words.module_size_unknown()]);
    }

    #[test]
    fn no_form_is_named_where_the_firmware_gives_none() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let formless = MemoryModule {
            form: None,
            ..notebook().remove(0)
        };
        let fitted = fitted_of(&[formless], words).expect("a block");
        assert_eq!(
            fitted.lines[0].parts,
            ["2 GiB", "LPDDR5", "7467 MT/s", "Samsung K3KL8L80CM-MGCT"]
        );
    }

    #[test]
    fn there_is_no_tip_where_the_firmware_names_no_place() {
        let speech = speech();
        let fitted = fitted_of(&[stick()], &*speech).expect("a block");
        assert_eq!(fitted.lines[0].places, None);
    }

    #[test]
    fn there_is_no_block_where_there_are_no_entries() {
        let speech = speech();
        assert_eq!(fitted_of(&[], &*speech), None);
    }

    /// It says the same on the memory page's line: the made-up AMD's modules
    /// (`--mock-cpu=amd`), in English.
    #[cfg(feature = "mock")]
    #[test]
    fn says_where_the_maker_came_from_on_the_line_in_english() {
        use crate::mock::address::{Address, CpuWord};
        let english = Speech::new(Locale::restore(Some("en"), None, "de-DE"));
        let address = Address {
            cpu: CpuWord::Amd,
            ..Address::PLAIN
        };
        let modules = crate::mock::model_at(crate::testing::INSTANT, 5, 0, address, &*english)
            .and_then(|model| model.info)
            .map_or_else(
                || panic!("the made-up AMD's description"),
                |info| info.memory_modules,
            );
        let fitted = fitted_of(&modules, &*english).expect("a block");
        assert_eq!(
            fitted.lines[0].parts.last().map(String::as_str),
            Some("Corsair (from the part number) CMK16GX4M2B3200C16")
        );
    }
}

/// The places stand in the tip of the count, for the pointer and the
/// keyboard, on the tests' window:
/// the made-up machine's two sticks and its two empty sockets, each count a
/// stop with the firmware's places behind it.
#[cfg(test)]
#[cfg(feature = "mock")]
mod in_the_window {
    use egui::accesskit::Role;
    use egui::{Key, pos2};
    use egui_kittest::kittest::Queryable;

    use crate::testing::{Opening, starting};

    const STICKS: &str = "Laut Firmware: DIMM_A1 (BANK0), DIMM_B1 (BANK2)";
    const FREE: &str = "Laut Firmware: DIMM_A2 (BANK1), DIMM_B2 (BANK3)";

    #[test]
    fn the_places_stand_in_the_tip_of_the_count_for_the_pointer_and_the_keyboard() {
        let mut window = Opening::default()
            .page("hardware/memory")
            .size(1240.0, 1600.0)
            .open();
        window.answer_from_mock();
        let painted = |window: &crate::testing::Window| window.texts().join(" ");
        // The count with its tip, named by the count alone - the trigger
        // round `line.parts[0]` - and not by the rest of its line.
        let sticks = window
            .get(starting(Role::Button, "2 × 8 GiB"))
            .rect()
            .center();
        let _ = window.find(Role::Button, "2 × 8 GiB");
        window.hover(sticks);
        window.run(8);
        assert!(painted(&window).contains(STICKS), "{}", painted(&window));
        window.hover(pos2(5.0, 5.0));
        window.run(10);
        assert!(!painted(&window).contains(STICKS));
        // The keyboard: on the first count, and Tab to the second.
        window.get(starting(Role::Button, "2 × 8 GiB")).focus();
        window.step();
        window.key(Key::Tab);
        window.run(8);
        let on = window
            .focused()
            .map(|widget| widget.name)
            .unwrap_or_default();
        assert_eq!(on, "2 Steckplätze frei");
        assert!(painted(&window).contains(FREE), "{}", painted(&window));
        window.key(Key::Escape);
        window.run(2);
        assert!(!painted(&window).contains(FREE));
    }
}
