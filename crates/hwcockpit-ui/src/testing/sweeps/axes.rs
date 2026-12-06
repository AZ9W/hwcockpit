// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The value axes of the hours' charts and the network page at its
//! narrowest: every value axis on the five pages with charts fits its
//! numbers in the room its axis has, and a wireless connection's rows keep
//! inside their card in the narrowest window.
//!
//! A chart is a box the page cuts its drawing off at, inside `main`; its
//! value axis the numbers painted in it within the axis' width of its left
//! edge (`AXIS_WIDE` in `charts/plot.rs`), each measured by its line box: the
//! labels the chart painted, not the ones it was handed.

use egui::Rect;
use egui::accesskit::Role;

use super::super::{Opening, Window};
use super::{grounds, in_main, sideways};
use crate::charts::plot::{AXIS_GAP, AXIS_WIDE, TICK_LONG};
use crate::mock::address::{Address, WifiWord};

/// The room a number of the value axis has: the axis less the tick and the
/// gap (`AXIS_ROOM`, 39 px).
const AXIS_ROOM: f32 = AXIS_WIDE - TICK_LONG - AXIS_GAP;

/// Whether a text is a number as the axes write one: "1.500", "0,5", "-2".
fn a_number(text: &str) -> bool {
    !text.is_empty()
        && text.chars().any(|letter| letter.is_ascii_digit())
        && text
            .chars()
            .all(|letter| letter.is_ascii_digit() || matches!(letter, '.' | ',' | '-' | '−'))
}

/// Every chart's value axis on the page, by its box: its numbers, each
/// with its width.
fn axes_of(window: &Window) -> Vec<(Rect, Vec<(String, f32)>)> {
    let main = window.find(Role::Main, "").rect;
    let mut axes: Vec<(Rect, Vec<(String, f32)>)> = Vec::new();
    for each in window.drawn() {
        let Some(text) = each.text.as_deref() else {
            continue;
        };
        if !in_main(&each, main)
            || (each.clip.width() - main.width()).abs() < 1.0
            || !a_number(text)
            || each.boxed.max.x > each.clip.min.x + AXIS_WIDE
        {
            continue;
        }
        let tick = (text.to_owned(), each.boxed.width());
        match axes.iter_mut().find(|(clip, _)| *clip == each.clip) {
            Some((_, ticks)) => ticks.push(tick),
            None => axes.push((each.clip, vec![tick])),
        }
    }
    axes
}

/// "every value axis on <page> fits its numbers", for the five pages with an
/// hour's charts: at least one axis, each of two numbers or more, none wider
/// than the room its axis has.
#[test]
fn every_value_axis_fits_its_numbers_on_five_pages() {
    for at in [
        "overview",
        "hardware/cpu",
        "hardware/gpu/0",
        "hardware/memory",
        "hardware/network",
    ] {
        let mut window = Opening::default().page(at).size(1240.0, 2400.0).open();
        let _ = window.answer_from_mock();
        window.run(2);
        let axes = axes_of(&window);
        assert!(!axes.is_empty(), "{at}: no value axis was labelled");
        for (chart, ticks) in &axes {
            assert!(ticks.len() >= 2, "{at}: {chart:?} {ticks:?}");
            for (tick, width) in ticks {
                assert!(
                    *width <= AXIS_ROOM,
                    "{at}: {tick:?} is {width:.1} wide, wider than its axis' {AXIS_ROOM}"
                );
            }
        }
    }
}

/// "nothing scrolls sideways at the narrowest window", for a wireless
/// connection with its standard and with it withheld
/// (`--mock-wifi=connected`, `withheld`): at 760 by 760 the signal's row with
/// its hour, nothing scrolling sideways, and every row inside the card
/// "WLAN".
#[test]
fn nothing_scrolls_sideways_at_the_narrowest_window_with_a_wireless_connection() {
    for wifi in [WifiWord::Connected, WifiWord::Withheld] {
        let mut window = Opening::default()
            .address(Address {
                wifi,
                ..Address::PLAIN
            })
            .page("hardware/network")
            .size(1240.0, 2400.0)
            .open();
        let _ = window.answer_from_mock();
        window.resize(760.0, 2400.0);
        // The card "WLAN": the ground under its name, the page telling no
        // region of it; its rows what is told inside it.
        let name = window.find(Role::Label, "WLAN").rect;
        let card = grounds(&window, true)
            .into_iter()
            .filter(|ground| ground.contains(name.center()))
            .min_by(|a, b| a.area().total_cmp(&b.area()))
            .unwrap_or_else(|| panic!("{wifi:?}: the card"));
        let held: Vec<_> = window
            .under(Role::Main, "")
            .into_iter()
            .filter(|each| card.contains(each.rect.center()))
            .collect();
        assert!(
            held.iter().any(|each| each.role == Role::Slider),
            "{wifi:?}: the signal's hour"
        );
        assert_eq!(sideways(&window), Vec::<String>::new(), "{wifi:?}");
        for each in &held {
            assert!(
                each.rect.min.x >= card.min.x && each.rect.max.x <= card.max.x,
                "{wifi:?}: {each:?} in {card:?}"
            );
        }
    }
}
