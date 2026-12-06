// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The glyphs before the cards' names (asked for on 2026-11-21), on the
//! tests' window against the made-up service: every card of the overview,
//! and the cards of the six hardware pages - a device's own card with the
//! side bar's glyph of its page, a group of one kind of reading with the
//! kind's glyph as the sensors page draws it, and the cards about neither
//! with the glyph chosen for each. That the setup's offer carries none is
//! held with the offer's cases (`pages/overview/pressed.rs`).
//!
//! Every glyph is held to the look of the hour's charts' - `GLYPH` on a side
//! in `ink_dim`, `GLYPH_GAP` before the name, its middle on the name's line
//! (`pages/overview/head.rs`) - and to telling a screen reader nothing: no
//! node inside its box, and the name's own node, its link or its heading,
//! on the name's words alone and named by them.

use egui::Rect;
use egui::accesskit::Role;

use crate::mock::address::{Address, BatteryWord, CpuWord};
use crate::pages::overview::head::{GLYPH, GLYPH_GAP};
use crate::shell::icons::Icon;
use crate::shell::route::Page;
use crate::testing::{Opening, Widget, Window};
use crate::words::Speech;
use crate::words::locale::Locale;

fn speech() -> Speech {
    Speech::new(Locale::restore(Some("de"), None, crate::testing::DISPLAY))
}

/// The made-up machine with the notebook's battery, so that every page of
/// the hardware has its cards.
fn with_battery() -> Address {
    Address {
        battery: BatteryWord::Notebook,
        ..Address::PLAIN
    }
}

/// A page of the made-up machine, tall enough for every card of it, every
/// question it asks answered.
fn a_page(page: &str, address: Address) -> Window {
    let mut window = Opening::default()
        .address(address)
        .page(page)
        .size(1240.0, 3200.0)
        .open();
    let _ = window.answer_from_mock();
    window
}

/// Where the page's cards stand: `main` under the page's title, which
/// carries the side bar's glyph of its own and on some pages the very words
/// a card is named by.
fn the_cards(window: &Window) -> Rect {
    let main = window.find(Role::Main, "").rect;
    let title = window
        .find_all(Role::Heading)
        .into_iter()
        .filter(|heading| heading.level == Some(1) && main.contains_rect(heading.rect))
        .map(|heading| heading.rect.max.y)
        .next();
    title.map_or(main, |bottom| {
        Rect::from_min_max(egui::pos2(main.min.x, bottom), main.max)
    })
}

/// What the glyph before a card's name holds to - the name found by what
/// its node is told, its words or its link's name (`Window::glyph_before`):
/// the glyph, its side, its tint, the gap to the name, its middle on the
/// name's line, and nothing of it told to a screen reader - no node inside
/// its box, and no link, heading or text reaching into it.
fn holds_its_glyph(window: &Window, name: &str, icon: Icon) {
    let (painted, rect, tint, text) = window
        .glyph_before(name, the_cards(window))
        .unwrap_or_else(|| panic!("no glyph before {name}"));
    assert_eq!(painted, icon, "{name}");
    assert_eq!(rect.size(), egui::vec2(GLYPH, GLYPH), "{name}");
    assert_eq!(tint, window.state.palette().ink_dim, "{name}");
    // The name after the glyph and its gap, give or take the whole pixel
    // the glyph is put on.
    let gap = text.min.x - rect.max.x;
    assert!(
        (GLYPH_GAP - 1.0..=GLYPH_GAP + 1.0).contains(&gap),
        "{name}: {gap}"
    );
    // On the middle of the name's line, give or take the half pixel the
    // glyph is put on and the part of a pixel a line of text's letters'
    // box keeps above the middle of its line box (`baseline_in`).
    let off = (rect.center().y - text.center().y).abs();
    assert!(off <= 1.25, "{name}: {off}");
    let told: Vec<Widget> = window
        .widgets()
        .into_iter()
        .filter(|widget| {
            rect.expand(0.5).contains_rect(widget.rect)
                || matches!(widget.role, Role::Link | Role::Heading | Role::Label)
                    && widget.rect.intersects(rect.shrink(1.0))
        })
        .collect();
    assert!(told.is_empty(), "{name}: {told:#?}");
}

/// "Every card title on the overview page gets a glyph before its title":
/// the system state the overview's own, each piece of hardware the side
/// bar's glyph of its page - every drive's card; the card reader without a
/// medium has none there since 2026-11-21 (`carded` in
/// `pages/overview/drives.rs`), its card on the drives' page carries it
/// (below) -; each card's name is told as it was, a link to its page named
/// "… öffnen". The battery has no card on the overview since ADR-0276: its
/// part of the band is labelled as the warmest reading's, without a glyph.
#[test]
fn every_card_of_the_overview_carries_its_glyph_before_its_name() {
    let speech = speech();
    let window = a_page("overview", with_battery());
    holds_its_glyph(&window, speech.system_state(), Icon::Overview);
    let cards = [
        (speech.processor().to_owned(), Icon::Processor),
        (speech.graphics_label(0, 1), Icon::Graphics),
        (speech.main_memory().to_owned(), Icon::Memory),
        // The made-up machine's drives (`mock/inventory.rs`, `mock/drive.rs`).
        ("Samsung SSD 970 EVO Plus 500GB".to_owned(), Icon::Drives),
        ("WDC WD30EFRX-68EUZN0".to_owned(), Icon::Drives),
        (speech.network().to_owned(), Icon::Network),
    ];
    // Each name a link to its page, told as before.
    for (name, icon) in &cards {
        holds_its_glyph(&window, &speech.open_page(name), *icon);
    }
    // The hour's charts keep the glyph they had, in the look the cards took.
    let hour = speech
        .with_unit(
            &speech.history_title("temperature"),
            &speech.unit("temperature", None),
        )
        .to_uppercase();
    holds_its_glyph(&window, &hour, Icon::Temperature);
}

/// The processor's page: its own card the processor's glyph, each group
/// of the cores its kind's, after the group's chip; the programs' card the
/// load's; a heading named by each name as before.
#[test]
fn the_processor_s_cards_carry_the_device_s_glyph_and_the_kinds() {
    let speech = speech();
    let window = a_page("hardware/cpu", Address::PLAIN);
    let brand = "Intel(R) Core(TM) i7-3770K CPU @ 3.50GHz";
    holds_its_glyph(&window, brand, Page::Processor.glyph());
    assert_eq!(window.find(Role::Heading, brand).level, Some(2));
    for (name, icon) in [
        (speech.cpu_temperature(), Icon::Temperature),
        (speech.cpu_clock(), Icon::Clock),
        (speech.cpu_load(), Icon::Load),
    ] {
        holds_its_glyph(&window, name, icon);
        assert_eq!(window.find(Role::Heading, name).level, Some(4), "{name}");
    }
    holds_its_glyph(&window, speech.busy_head(), Icon::Load);
}

/// The chiplets' card on AMD: a card of temperatures.
#[test]
fn the_chiplets_card_carries_the_temperature_s_glyph() {
    let speech = speech();
    let window = a_page(
        "hardware/cpu",
        Address {
            cpu: CpuWord::Amd,
            ..Address::PLAIN
        },
    );
    holds_its_glyph(&window, speech.cpu_chiplets(), Icon::Temperature);
}

/// The graphics unit's page: its own card the graphics' glyph; the
/// engines' load, the memory's amounts and the card's fans their kinds';
/// the other sensors the sensors page's.
#[test]
fn the_graphics_unit_s_cards_carry_the_device_s_glyph_and_the_kinds() {
    let speech = speech();
    let window = a_page("hardware/gpu/0", Address::PLAIN);
    let name = "NVIDIA GeForce GTX 1660 SUPER";
    holds_its_glyph(&window, name, Page::Graphics(0).glyph());
    assert_eq!(window.find(Role::Heading, name).level, Some(2));
    for (name, icon) in [
        (speech.graphics_load(), Icon::Load),
        (speech.memory(), Icon::Data),
        (speech.fans(), Icon::Speed),
        (speech.graphics_more_sensors(), Icon::Sensor),
    ] {
        holds_its_glyph(&window, name, icon);
        assert_eq!(window.find(Role::Heading, name).level, Some(3), "{name}");
    }
}

/// The memory's page: its one card the memory's glyph.
#[test]
fn the_memory_s_card_carries_the_memory_s_glyph() {
    let speech = speech();
    let window = a_page("hardware/memory", Address::PLAIN);
    holds_its_glyph(&window, speech.main_memory(), Icon::Memory);
}

/// The drives' page: every drive's card the drives' glyph, the card
/// reader's without a medium as well.
#[test]
fn every_drive_s_card_carries_the_drives_glyph() {
    let window = a_page("hardware/drives", Address::PLAIN);
    for name in [
        "Samsung SSD 970 EVO Plus 500GB",
        "WDC WD30EFRX-68EUZN0",
        "Generic STORAGE DEVICE",
    ] {
        holds_its_glyph(&window, name, Icon::Drives);
        assert_eq!(window.find(Role::Heading, name).level, Some(2), "{name}");
    }
}

/// The network's page: every interface's card the network's glyph, the
/// one nothing is plugged into as well.
#[test]
fn every_interface_s_card_carries_the_network_s_glyph() {
    let window = a_page("hardware/network", Address::PLAIN);
    for name in ["Ethernet", "WLAN"] {
        holds_its_glyph(&window, name, Icon::Network);
    }
}

/// The battery's page: its card the battery's glyph.
#[test]
fn the_battery_s_card_carries_the_battery_s_glyph() {
    let speech = speech();
    let window = a_page("hardware/battery", with_battery());
    holds_its_glyph(&window, speech.battery(), Icon::Battery);
}
