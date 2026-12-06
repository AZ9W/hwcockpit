// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The sensors page's cases that ask the drawn page, on the tests' window
//! against the made-up service:
//! the three kinds of nothing, the button that takes the filters back, a
//! stale and a missing value, the dimmed page, the marks of a row, the
//! hidden that match, the palette's way to a row, the lines of what is not
//! read - the USB devices, the embedded controller and the notebook's fans
//! switched off -, the pick that stays let go of, the kind switches by their
//! name, the hour of the picked sensor, and the glyphs before the groups'
//! names.
//!
//! The page opens on its flat table (`group=none`) where a case reads rows,
//! or on `group=kind`, a flat grouping as well;
//! the made-up board is the test machine's NCT6779D.

use egui::Color32;
use egui::accesskit::Role;
use hwcockpit_ipc::{ValueQuality, ValueState};
use serde_json::json;

use super::glyphs;
use crate::mock::address::{Address, EcWord, NotebookWord, UsbWord};
use crate::shell::icons::Icon;
use crate::shell::route::Page;
use crate::testing::{Opening, Widget, Window};
use crate::words::Speech;
use crate::words::locale::Locale;

/// The board's first temperature, "SYSTIN".
const SYSTIN: &str = "lpc/nct6779d/temp/1";

fn speech() -> Speech {
    Speech::new(Locale::restore(Some("de"), None, crate::testing::DISPLAY))
}

/// The page at this address (`sensors?group=none`), tall enough for the
/// table and the picked sensor's column under it.
fn a_sensors_page(address: Address, at: &str) -> Window {
    let mut window = Opening::default()
        .address(address)
        .page(at)
        .size(1240.0, 2600.0)
        .open();
    let _ = window.answer_from_mock();
    window
}

fn flat() -> Window {
    a_sensors_page(Address::PLAIN, "sensors?group=none")
}

/// Every text painted, one after the other.
fn joined(window: &Window) -> String {
    window.texts().join(" ")
}

/// What the picked sensor's column says: every text painted under its
/// heading.
fn detail(window: &Window) -> String {
    let speech = speech();
    let top = window
        .painted()
        .into_iter()
        .find(|(text, _)| text == speech.sensor_detail())
        .map_or(f32::INFINITY, |(_, rect)| rect.min.y);
    window
        .painted()
        .into_iter()
        .filter(|(_, rect)| rect.min.y >= top - 0.5)
        .map(|(text, _)| text)
        .collect::<Vec<_>>()
        .join(" ")
}

/// The texts painted on a row's line: its box from left to right.
fn row_texts(window: &Window, name: &str) -> String {
    let row = window.find(Role::Button, name).rect;
    let mut on: Vec<(String, egui::Rect)> = window
        .painted()
        .into_iter()
        .filter(|(_, rect)| rect.center().y > row.min.y && rect.center().y < row.max.y)
        .collect();
    on.sort_by(|a, b| a.1.min.x.total_cmp(&b.1.min.x));
    on.into_iter()
        .map(|(text, _)| text)
        .collect::<Vec<_>>()
        .join(" ")
}

/// The place of a sensor in the layout.
fn place(window: &Window, id: &str) -> usize {
    window
        .model
        .sensors
        .iter()
        .position(|sensor| sensor.id == id)
        .unwrap_or_else(|| panic!("no {id} in the layout"))
}

/// The frame made to say `state` of the sensor at `id`, its value gone.
fn spoil(window: &mut Window, id: &str, state: ValueState, last: Option<f64>, since: Option<u64>) {
    let at = place(window, id);
    if let Some(value) = window.model.now.get_mut(at) {
        *value = None;
    }
    window.model.qualities.insert(
        at,
        ValueQuality {
            index: at,
            state,
            last,
            since,
        },
    );
}

/// The settings an address of the page carries (`sensors?q=fan&group=none`),
/// a `%20` a space.
fn params(address: &str) -> Vec<(String, String)> {
    address
        .split_once('?')
        .map_or("", |(_, search)| search)
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            (name.to_owned(), value.replace("%20", " "))
        })
        .collect()
}

/// The page's settings made those of `address`, kept as the page keeps
/// them (`Route::keep`), whatever page is on screen.
fn keep_at(window: &mut Window, address: &str) {
    let pairs = params(address);
    let pairs: Vec<(&str, &str)> = pairs
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    window.state.route.keep(Page::Sensors, &pairs);
}

/// The page's address made this one, as a press or the address bar
/// would, and drawn.
fn go(window: &mut Window, address: &str) {
    keep_at(window, address);
    window.run(3);
}

// The three kinds of nothing.

/// The page without sensors: the layout and every reading gone.
fn without_sensors(window: &mut Window) {
    window.model.sensors.clear();
    window.model.now.clear();
    window.model.layout = None;
    window.run(2);
}

#[test]
fn says_it_is_loading_until_the_window_knows_anything() {
    let speech = speech();
    let mut window = flat();
    window.model.connection = None;
    without_sensors(&mut window);
    let said = joined(&window);
    assert!(said.contains(speech.loading()), "{said}");
    assert!(!said.contains(speech.no_layout()));
    assert!(!said.contains(speech.no_layout_offline()));
}

#[test]
fn says_the_service_reported_no_hardware_where_it_is_connected() {
    let speech = speech();
    let mut window = flat();
    without_sensors(&mut window);
    let said = joined(&window);
    assert!(said.contains(speech.no_layout()), "{said}");
    assert!(!said.contains(speech.no_layout_offline()));
}

#[test]
fn says_there_is_no_service_where_there_is_none() {
    let speech = speech();
    let mut window = flat();
    window.model.connected = false;
    without_sensors(&mut window);
    let said = joined(&window);
    assert!(said.contains(speech.no_layout_offline()), "{said}");
    assert!(!said.contains(speech.no_layout()));
}

/// "takes back the search and the kind but leaves the grouping": the
/// grouping takes no row away, so the button does not reset it.
#[test]
fn takes_back_the_search_and_the_kind_but_leaves_the_grouping() {
    let speech = speech();
    let mut window = a_sensors_page(Address::PLAIN, "sensors?q=nothing%20like%20it&group=none");
    assert!(window.try_find(Role::Button, "SYSTIN").is_none());
    window.press(Role::Button, speech.sensors_reset());
    assert_eq!(window.state.route.address(), "#/sensors?group=none");
    assert!(window.try_find(Role::Button, "SYSTIN").is_some());
}

// A stale and a missing value (ADR-0117).

/// "draws a stale value as its last one, with the moment it was valid":
/// the last value with "Stand" beside it, the missing one a dash said as
/// "fehlt", and the detail's sentence.
#[test]
fn draws_a_stale_value_as_its_last_one_with_the_moment_it_was_valid() {
    let speech = speech();
    let mut window = flat();
    let since = window.model.clock.now_ms() - 5000;
    spoil(
        &mut window,
        SYSTIN,
        ValueState::Stale,
        Some(47.5),
        Some(since),
    );
    spoil(
        &mut window,
        "lpc/nct6779d/fan/1",
        ValueState::Missing,
        None,
        None,
    );
    window.run(2);
    let stand = speech.value_as_of(&speech.moment(since));
    let row = row_texts(&window, "SYSTIN");
    assert!(row.contains("47,5"), "{row}");
    assert!(row.contains(&stand), "{row}");
    let silent = row_texts(&window, "Fan 2");
    assert!(silent.contains('–'), "{silent}");
    let dash = window.find(Role::Button, "–");
    assert_eq!(
        dash.description.as_deref(),
        Some(speech.value_missing_why(None).as_str())
    );
    // The detail says it in a sentence where there is room for one.
    window.press(Role::Button, "SYSTIN");
    let said = detail(&window);
    assert!(said.contains("47,5"), "{said}");
    assert!(said.contains("zuletzt gültig um"), "{said}");
}

/// "puts the sentence of a stale or missing value where a pointer can reach
/// it", and "says the sentence of a stale or missing value to the
/// keyboard": the stale value's "Stand" tag and the missing value's dash
/// are triggers of their own, each described by its sentence, and the row
/// of a valid reading has none - its press still picks it.
#[test]
fn hangs_the_sentence_of_a_stale_or_missing_value_on_a_trigger_of_its_own() {
    let speech = speech();
    let mut window = flat();
    let since = window.model.clock.now_ms() - 5000;
    spoil(
        &mut window,
        SYSTIN,
        ValueState::Stale,
        Some(47.5),
        Some(since),
    );
    spoil(
        &mut window,
        "lpc/nct6779d/fan/1",
        ValueState::Missing,
        None,
        None,
    );
    window.run(2);
    let stand = speech.value_as_of(&speech.moment(since));
    let tag = window.find(Role::Button, &stand);
    let said = tag.description.clone().unwrap_or_default();
    assert!(said.contains("zuletzt gültig um"), "{said}");
    let row = window.find(Role::Button, "SYSTIN").rect;
    assert!(row.contains_rect(tag.rect), "{tag:?}");
    let dash = window.find(Role::Button, "–");
    assert_eq!(
        dash.description.as_deref(),
        Some(speech.value_missing_why(None).as_str())
    );
    // A valid row has no trigger of its own: its one stop is the pick.
    let valid = window.find(Role::Button, "Fan 3").rect;
    let triggers: Vec<Widget> = window
        .find_all(Role::Button)
        .into_iter()
        .filter(|button| valid.contains_rect(button.rect) && button.description.is_some())
        .collect();
    assert_eq!(triggers, []);
    window.press(Role::Button, "Fan 3");
    assert!(detail(&window).contains("lpc/nct6779d/fan/2"));
}

/// "dims the cards while there is no connection": what is on screen is
/// what the service said last, in the dimmer ink.
#[test]
fn dims_the_cards_while_there_is_no_connection() {
    let mut window = flat();
    let ground = window.state.ground_palette();
    let ink = |window: &Window| window.colours_in(window.find(Role::Button, "SYSTIN").rect);
    assert!(ink(&window).contains(&ground.ink));
    window.model.connected = false;
    window.run(2);
    assert!(window.try_find(Role::Button, "SYSTIN").is_some());
    assert!(ink(&window).contains(&ground.ink_dim));
    assert!(!ink(&window).contains(&ground.ink));
}

// The marks of a row.

/// "gives every row a star and an eye, as buttons with a name", either
/// side of the row's own button.
#[test]
fn gives_every_row_a_star_and_an_eye_as_buttons_with_a_name() {
    let speech = speech();
    let window = flat();
    for name in ["SYSTIN", "CPU Package", "Fan 1"] {
        let row = window.find(Role::Button, name).rect;
        let star = window.find(Role::Button, &speech.favourite_mark(name)).rect;
        let eye = window.find(Role::Button, &speech.sensor_hide(name)).rect;
        assert!(star.max.x <= row.min.x + 0.5, "{name}");
        assert!(eye.min.x >= row.min.x, "{name}");
        assert!(star.center().y > row.min.y && star.center().y < row.max.y);
        assert!(eye.center().y > row.min.y && eye.center().y < row.max.y);
    }
}

/// "keeps the whole row the way to pick it, with both marks beside that":
/// a press on the row picks it, a press on a mark does not.
#[test]
fn keeps_the_whole_row_the_way_to_pick_it_with_both_marks_beside_that() {
    let speech = speech();
    let mut window = flat();
    window.press(Role::Button, &speech.favourite_mark("CPUTIN"));
    assert!(detail(&window).contains(speech.sensor_pick()));
    let _ = window.answer_from_mock();
    window.press(Role::Button, "CPUTIN");
    assert!(!detail(&window).contains(speech.sensor_pick()));
    assert!(detail(&window).contains("lpc/nct6779d/temp/2"));
}

/// "lets go of the picked sensor when it is hidden", and keeps it while the
/// hidden ones are shown.
#[test]
fn lets_go_of_the_picked_sensor_when_it_is_hidden() {
    let speech = speech();
    let mut window = flat();
    window.press(Role::Button, "SYSTIN");
    assert!(detail(&window).contains(SYSTIN));
    window.press(Role::Button, &speech.sensor_hide("SYSTIN"));
    let _ = window.answer_from_mock();
    assert!(window.state.sensors.picked.is_none());
    assert!(detail(&window).contains(speech.sensor_pick()));
}

/// "says that what matches is hidden, and shows it at a click": a search
/// that finds a hidden sensor alone says so, and the button shows it.
#[test]
fn says_that_what_matches_is_hidden_and_shows_it_at_a_click() {
    let speech = speech();
    let mut window = flat();
    window.press(Role::Button, &speech.sensor_hide("SYSTIN"));
    let _ = window.answer_from_mock();
    go(&mut window, "sensors?q=systin&group=none");
    let said = joined(&window);
    assert!(said.contains(speech.sensors_all_hidden()), "{said}");
    assert!(window.try_find(Role::Button, "SYSTIN").is_none());
    window.press(Role::Button, speech.sensors_show_hidden());
    assert!(window.state.sensors.hidden_too);
    assert!(window.try_find(Role::Button, "SYSTIN").is_some());
}

/// "still says nothing matches where nothing does".
#[test]
fn still_says_nothing_matches_where_nothing_does() {
    let speech = speech();
    let window = a_sensors_page(Address::PLAIN, "sensors?q=nothing%20like%20it&group=none");
    let said = joined(&window);
    assert!(said.contains(speech.sensors_none_found()), "{said}");
    assert!(!said.contains(speech.sensors_all_hidden()));
    assert!(
        window
            .try_find(Role::Button, speech.sensors_reset())
            .is_some()
    );
    assert!(
        window
            .try_find(Role::Button, speech.sensors_show_hidden())
            .is_none()
    );
}

// A sensor the palette asks for.

/// "is handed to the page at once where one stands".
#[test]
fn a_sensor_asked_for_is_handed_to_the_page_at_once_where_one_stands() {
    let mut window = a_sensors_page(Address::PLAIN, "sensors?q=fan&group=none");
    assert!(window.try_find(Role::Button, "SYSTIN").is_none());
    window.state.sensors.seek(SYSTIN);
    window.run(3);
    assert!(window.try_find(Role::Button, "SYSTIN").is_some());
}

/// "waits for the page where none stands yet", and "shows it on a page that
/// was not there when it was asked for": asked for on the overview, it is
/// shown where the page then opens on a search that would hide it.
#[test]
fn a_sensor_asked_for_waits_for_the_page_where_none_stands_yet() {
    let mut window = Opening::default().size(1240.0, 2600.0).open();
    keep_at(&mut window, "sensors?q=fan&group=none");
    window.run(2);
    window.state.sensors.seek(SYSTIN);
    window.run(2);
    assert!(window.state.go(Page::Sensors));
    window.run(3);
    assert!(window.try_find(Role::Button, "SYSTIN").is_some());
}

/// "is handed over once and not again to the next page": the page left and
/// opened again, nobody asked for anything since.
#[test]
fn a_sensor_asked_for_is_handed_over_once_and_not_again_to_the_next_page() {
    let mut window = flat();
    window.state.sensors.seek(SYSTIN);
    window.run(3);
    assert!(window.state.sensors.reveal.is_none());
    assert!(window.state.go(Page::Overview));
    window.run(2);
    assert!(window.state.go(Page::Sensors));
    window.run(2);
    assert!(window.state.sensors.reveal.is_none());
    go(&mut window, "sensors?q=fan&group=none");
    assert!(window.try_find(Role::Button, "SYSTIN").is_none());
}

/// "is the last one asked for where two were, before a page stood".
#[test]
fn a_sensor_asked_for_is_the_last_one_where_two_were_before_a_page_stood() {
    let speech = speech();
    // CPUTIN hidden: had its wish been handed over, the hidden ones would
    // be shown.
    let mut window = flat();
    window.press(Role::Button, &speech.sensor_hide("CPUTIN"));
    let _ = window.answer_from_mock();
    assert!(window.state.go(Page::Overview));
    window.run(2);
    window.state.sensors.seek("lpc/nct6779d/temp/2");
    window.state.sensors.seek(SYSTIN);
    assert!(window.state.go(Page::Sensors));
    window.run(3);
    assert!(window.try_find(Role::Button, "SYSTIN").is_some());
    assert!(!window.state.sensors.hidden_too);
    assert!(window.try_find(Role::Button, "CPUTIN").is_none());
}

/// "is forgotten with the window": a window opened anew has nobody's wish.
#[test]
fn a_sensor_asked_for_is_forgotten_with_the_window() {
    let mut window = flat();
    go(&mut window, "sensors?q=fan&group=none");
    window.state.sensors.seek(SYSTIN);
    let anew = a_sensors_page(Address::PLAIN, "sensors?q=fan&group=none");
    assert!(anew.try_find(Role::Button, "SYSTIN").is_none());
}

/// "takes off a kind that is another one, and keeps a search that finds
/// it".
#[test]
fn a_sensor_asked_for_takes_off_a_kind_that_is_another_one_and_keeps_a_search_that_finds_it() {
    let mut window = a_sensors_page(Address::PLAIN, "sensors?q=sys&kind=speed&group=none");
    window.state.sensors.seek(SYSTIN);
    window.run(3);
    assert_eq!(window.state.route.address(), "#/sensors?q=sys&group=none");
    assert!(window.try_find(Role::Button, "SYSTIN").is_some());
}

// What is not read.

/// The USB devices' lines and the switched-off notes under the table.
fn unread(window: &Window) -> Vec<String> {
    let speech = speech();
    let said = joined(window);
    [
        speech.usb_unread("NZXT GRID+ V3", "not_read"),
        speech.ec_off_note().to_owned(),
        speech.af_off_note().to_owned(),
    ]
    .into_iter()
    .filter(|line| said.contains(line.as_str()))
    .collect()
}

fn usb() -> Address {
    Address {
        usb: UsbWord::Cooler,
        ..Address::PLAIN
    }
}

fn ec_off() -> Address {
    Address {
        ec: EcWord::Asus,
        ..Address::PLAIN
    }
}

fn fans_off() -> Address {
    Address {
        notebook: NotebookWord::AsusUnlisted,
        ..Address::PLAIN
    }
}

/// The USB devices' lines: "stands where the service reports no sensor at
/// all".
#[test]
fn the_usb_lines_stand_where_the_service_reports_no_sensor_at_all() {
    let speech = speech();
    let mut window = a_sensors_page(usb(), "sensors?q=nothing%20like%20it&group=none");
    without_sensors(&mut window);
    assert!(joined(&window).contains(speech.no_layout()));
    assert_eq!(
        unread(&window),
        [speech.usb_unread("NZXT GRID+ V3", "not_read")]
    );
}

/// The embedded controller switched off: "is said once, under the table,
/// on a listed board while the switch is off".
#[test]
fn the_ec_switched_off_is_said_once_under_the_table_on_a_listed_board() {
    let speech = speech();
    let window = a_sensors_page(ec_off(), "sensors?group=none");
    let said = joined(&window);
    assert_eq!(said.matches(speech.ec_off_note()).count(), 1, "{said}");
    // Under the table: after its last row.
    let note = window
        .painted()
        .into_iter()
        .find(|(text, _)| text.len() > 10 && speech.ec_off_note().starts_with(text.as_str()))
        .map_or_else(|| panic!("the note"), |(_, rect)| rect);
    let rows = window.find_all(Role::Button);
    let last = rows
        .iter()
        .filter(|row| row.name.ends_with(&speech.sensor_hide("")))
        .map(|row| row.rect.max.y)
        .fold(0.0, f32::max);
    assert!(note.min.y > last, "{note:?} {last}");
}

/// "is not said where the EC is read, nor where it stopped or has no
/// driver, nor on a board without a map".
#[test]
fn the_ec_is_not_said_where_it_is_read_stopped_without_a_driver_or_unlisted() {
    let speech = speech();
    for ec in [
        json!({ "listed": true, "model": "ROG_CROSSHAIR_VIII_HERO", "prefix": "ec/asus", "state": "reading" }),
        json!({ "listed": true, "model": "ROG_CROSSHAIR_VIII_HERO", "prefix": "ec/asus", "state": "stopped" }),
        json!({ "listed": true, "model": "ROG_CROSSHAIR_VIII_HERO", "prefix": "ec/asus", "state": "no_driver" }),
        json!({ "listed": false, "state": "unlisted" }),
    ] {
        let mut window = a_sensors_page(ec_off(), "sensors?group=none");
        if let Some(info) = window.model.info.as_mut() {
            info.embedded_controller =
                Some(serde_json::from_value(ec.clone()).unwrap_or_else(|error| panic!("{error}")));
        }
        window.run(2);
        assert!(!joined(&window).contains(speech.ec_off_note()), "{ec}");
    }
}

/// "is not said by a service that says nothing of the EC".
#[test]
fn the_ec_is_not_said_by_a_service_that_says_nothing_of_it() {
    let speech = speech();
    let mut window = a_sensors_page(ec_off(), "sensors?group=none");
    if let Some(info) = window.model.info.as_mut() {
        info.embedded_controller = None;
    }
    window.run(2);
    assert!(!joined(&window).contains(speech.ec_off_note()));
}

/// "stays under a kind, and under a search that finds something or
/// nothing".
#[test]
fn the_ec_switched_off_stays_under_a_kind_and_under_a_search() {
    let speech = speech();
    let mut window = a_sensors_page(ec_off(), "sensors?kind=temperature&group=none");
    assert!(joined(&window).contains(speech.ec_off_note()));
    go(&mut window, "sensors?q=systin&kind=temperature&group=none");
    assert!(window.try_find(Role::Button, "SYSTIN").is_some());
    assert!(joined(&window).contains(speech.ec_off_note()));
    go(&mut window, "sensors?q=vrm&kind=temperature&group=none");
    let said = joined(&window);
    assert!(said.contains(speech.sensors_none_found()), "{said}");
    assert!(said.contains(speech.ec_off_note()));
}

/// "follows the USB devices' lines in one block, and stays where a kind
/// takes them".
#[test]
fn the_ec_switched_off_follows_the_usb_lines_and_stays_where_a_kind_takes_them() {
    let speech = speech();
    let both = Address {
        usb: UsbWord::Cooler,
        ec: EcWord::Asus,
        ..Address::PLAIN
    };
    let mut window = a_sensors_page(both, "sensors?group=none");
    assert_eq!(
        unread(&window),
        [
            speech.usb_unread("NZXT GRID+ V3", "not_read"),
            speech.ec_off_note().to_owned()
        ]
    );
    go(&mut window, "sensors?kind=temperature&group=none");
    assert_eq!(unread(&window), [speech.ec_off_note().to_owned()]);
}

/// "stands where the service reports no sensor at all".
#[test]
fn the_ec_switched_off_stands_where_the_service_reports_no_sensor_at_all() {
    let speech = speech();
    let mut window = a_sensors_page(ec_off(), "sensors?group=none");
    without_sensors(&mut window);
    let said = joined(&window);
    assert!(said.contains(speech.no_layout()), "{said}");
    assert!(said.contains(speech.ec_off_note()), "{said}");
}

/// The notebook's fans switched off: "is said once, under the table, on a
/// model not listed while the switch is off".
#[test]
fn the_fans_switched_off_are_said_once_on_a_model_not_listed() {
    let speech = speech();
    let window = a_sensors_page(fans_off(), "sensors?group=none");
    let said = joined(&window);
    assert_eq!(said.matches(speech.af_off_note()).count(), 1, "{said}");
}

/// "is not said where the fans are read, stopped, listed, or without the
/// interface".
#[test]
fn the_fans_are_not_said_where_read_stopped_listed_or_without_the_interface() {
    let speech = speech();
    for fans in [
        json!({ "maker": "ASUSTeK COMPUTER INC.", "listed": false, "state": "reading" }),
        json!({ "maker": "ASUSTeK COMPUTER INC.", "listed": false, "state": "stopped", "reason": "no_answer" }),
        json!({ "maker": "ASUSTeK COMPUTER INC.", "listed": true, "state": "off" }),
        json!({ "listed": false, "state": "no_interface" }),
        json!({ "listed": false, "state": "unlisted" }),
    ] {
        let mut window = a_sensors_page(fans_off(), "sensors?group=none");
        if let Some(info) = window.model.info.as_mut() {
            info.notebook_fans = Some(
                serde_json::from_value(fans.clone()).unwrap_or_else(|error| panic!("{error}")),
            );
        }
        window.run(2);
        assert!(!joined(&window).contains(speech.af_off_note()), "{fans}");
    }
}

/// "stays under a kind and under a search that finds nothing".
#[test]
fn the_fans_switched_off_stay_under_a_kind_and_under_a_search_that_finds_nothing() {
    let speech = speech();
    let mut window = a_sensors_page(fans_off(), "sensors?kind=temperature&group=none");
    assert!(joined(&window).contains(speech.af_off_note()));
    go(
        &mut window,
        "sensors?q=nothing%20like%20it&kind=temperature&group=none",
    );
    assert!(joined(&window).contains(speech.af_off_note()));
}

/// "follows the embedded controller's line in its block, in its
/// treatment".
#[test]
fn the_fans_switched_off_follow_the_ec_s_line_in_its_block() {
    let speech = speech();
    let both = Address {
        ec: EcWord::Asus,
        notebook: NotebookWord::AsusUnlisted,
        ..Address::PLAIN
    };
    let window = a_sensors_page(both, "sensors?group=none");
    assert_eq!(
        unread(&window),
        [
            speech.ec_off_note().to_owned(),
            speech.af_off_note().to_owned()
        ]
    );
    let at = |said: &str| {
        window
            .painted()
            .into_iter()
            .find(|(text, _)| text.len() > 10 && said.starts_with(text.as_str()))
            .map_or(f32::NAN, |(_, rect)| rect.min.y)
    };
    assert!(at(speech.ec_off_note()) < at(speech.af_off_note()));
}

// The pick that stays let go of.

fn picked(window: &mut Window) {
    window.press(Role::Button, "SYSTIN");
    let _ = window.answer_from_mock();
    assert!(detail(window).contains(SYSTIN));
}

/// "lets go of it when a kind takes its row away, and not back when the
/// kind goes".
#[test]
fn lets_go_of_the_pick_when_a_kind_takes_its_row_away_and_not_back_when_the_kind_goes() {
    let speech = speech();
    let mut window = flat();
    picked(&mut window);
    go(&mut window, "sensors?kind=speed&group=none");
    assert!(detail(&window).contains(speech.sensor_pick()));
    go(&mut window, "sensors?group=none");
    assert!(window.try_find(Role::Button, "SYSTIN").is_some());
    assert!(detail(&window).contains(speech.sensor_pick()));
}

/// "lets go of it when the search no longer finds it, and not back when the
/// field is emptied".
#[test]
fn lets_go_of_the_pick_when_the_search_no_longer_finds_it_and_not_back() {
    let speech = speech();
    let mut window = flat();
    picked(&mut window);
    go(&mut window, "sensors?q=fan&group=none");
    assert!(detail(&window).contains(speech.sensor_pick()));
    go(&mut window, "sensors?group=none");
    assert!(window.try_find(Role::Button, "SYSTIN").is_some());
    assert!(detail(&window).contains(speech.sensor_pick()));
}

/// "keeps it through another flat grouping, and lets go of it where the
/// tree folds its row away".
#[test]
fn keeps_the_pick_through_another_flat_grouping_and_lets_go_where_the_tree_folds_it_away() {
    let speech = speech();
    let mut window = flat();
    picked(&mut window);
    go(&mut window, "sensors?group=device");
    go(&mut window, "sensors?group=none");
    assert!(detail(&window).contains(SYSTIN));
    go(&mut window, "sensors");
    assert!(detail(&window).contains(speech.sensor_pick()));
    go(&mut window, "sensors?group=kind");
    assert!(detail(&window).contains(speech.sensor_pick()));
}

/// The row of kind switches is a group named by what it chooses
/// (`SENSORS_KIND`), which the cases press it by.
#[test]
fn the_kind_switches_are_named_by_what_they_choose() {
    let speech = speech();
    let window = flat();
    let kinds = window.under(Role::RadioGroup, speech.sensors_kind());
    assert!(
        kinds
            .iter()
            .any(|radio| radio.name == speech.kind_label("temperature")),
        "{kinds:?}"
    );
}

// The hour of the picked sensor.

/// The page with SYSTIN picked, the service answering its hour with
/// readings from `from` to `to` (milliseconds) and the minutes in
/// `minutes`, each `(start, [mean, low, high])`.
fn holding(from: u64, to: u64, minutes: &[(u64, [f64; 3])]) -> Window {
    let mut window = flat();
    window.press(Role::Button, "SYSTIN");
    let t: Vec<u64> = (from..=to).step_by(1000).collect();
    for request in window.asked() {
        if request.method != "sensors.history" {
            continue;
        }
        let ids: Vec<String> = request.params["ids"]
            .as_array()
            .map(|ids| {
                ids.iter()
                    .filter_map(|id| id.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        let series: Vec<serde_json::Value> = ids
            .iter()
            .map(|id| {
                let mut one =
                    json!({ "id": id, "values": t.iter().map(|_| 40.0).collect::<Vec<_>>() });
                if !minutes.is_empty() {
                    one["coarse"] = json!(
                        minutes
                            .iter()
                            .map(|(_, three)| three.to_vec())
                            .collect::<Vec<_>>()
                    );
                }
                one
            })
            .collect();
        let mut answer = json!({ "t": t, "series": series });
        if !minutes.is_empty() {
            answer["minutes"] = json!(minutes.iter().map(|(start, _)| *start).collect::<Vec<_>>());
        }
        window.answer(request.reply, &Ok(answer));
    }
    let _ = window.answer_from_mock();
    window.run(2);
    window
}

/// "is named by the moment it begins at, under a service that holds three
/// minutes".
#[test]
fn the_hour_of_the_pick_is_named_by_the_moment_it_begins_at_under_three_minutes() {
    let speech = speech();
    let end = flat().model.clock.now_ms() / 1000 * 1000;
    let start = end - 177_000;
    let window = holding(start, end, &[]);
    let said = detail(&window);
    assert!(said.contains(&speech.sensor_hour_since(start)), "{said}");
    assert!(said.contains(&speech.sensor_over_since(start)), "{said}");
}

/// "is the last hour where the service holds one".
#[test]
fn the_hour_of_the_pick_is_the_last_hour_where_the_service_holds_one() {
    let speech = speech();
    let end = flat().model.clock.now_ms() / 1000 * 1000;
    let window = holding(end - 3_599_000, end, &[]);
    let said = detail(&window);
    assert!(said.contains(&speech.chart_window(60)), "{said}");
    assert!(said.contains(speech.sensor_over_hour()), "{said}");
}

/// "is the hour where the service keeps minutes before twenty minutes of
/// readings": the detail is of the hour, its highest the peak 32 minutes
/// back.
#[test]
fn the_hour_of_the_pick_is_the_hour_where_minutes_stand_before_twenty_of_readings() {
    let speech = speech();
    let end = flat().model.clock.now_ms() / 60_000 * 60_000;
    let minutes: Vec<(u64, [f64; 3])> = (21..=180)
        .rev()
        .map(|back| {
            let start = end - back * 60_000;
            let three = if back == 32 {
                [41.0, 38.0, 75.0]
            } else {
                [40.0, 38.0, 42.0]
            };
            (start, three)
        })
        .collect();
    let window = holding(end - 20 * 60_000, end, &minutes);
    let said = detail(&window);
    assert!(said.contains(&speech.chart_window(60)), "{said}");
    assert!(said.contains(speech.sensor_over_hour()), "{said}");
    assert!(said.contains("75,0"), "{said}");
}

// The tree.

/// The tree's row of a device or a kind, or a sensor's: where its name is
/// painted, the `nth` of that name.
fn group_row(window: &Window, name: &str, nth: usize) -> egui::Pos2 {
    window
        .find_all(Role::Label)
        .into_iter()
        .filter(|label| label.name == name)
        .nth(nth)
        .map_or_else(
            || panic!("no group {name} #{nth}"),
            |label| label.rect.center(),
        )
}

/// The lines of the tree, in the order they are read: the names of its
/// devices and kinds, and the sensors' rows.
fn tree_lines(window: &Window) -> Vec<String> {
    window
        .under(Role::Main, "")
        .into_iter()
        .filter(|node| {
            node.role == Role::Label
                || (node.role == Role::Button
                    && window
                        .model
                        .sensors
                        .iter()
                        .any(|sensor| sensor.name == node.name))
        })
        .map(|node| node.name)
        .collect()
}

/// The tree with the processor's temperatures opened and "CPU Package"
/// picked.
fn picked_in_the_tree() -> Window {
    let speech = speech();
    let mut window = a_sensors_page(Address::PLAIN, "sensors");
    let kind = speech.kind_label("temperature").to_uppercase();
    // The processor's temperatures, the second kind of that name.
    let at = group_row(&window, &kind, 1);
    window.press_at(at);
    window.press(Role::Button, "CPU Package");
    let _ = window.answer_from_mock();
    assert!(
        detail(&window).contains("cpu/0/temp/package"),
        "{}",
        detail(&window)
    );
    window
}

/// "lets go of it when its device is folded, and not back when the device
/// opens again".
#[test]
fn the_tree_lets_go_of_the_pick_when_its_device_is_folded_and_not_back() {
    let speech = speech();
    let mut window = picked_in_the_tree();
    let cpu = group_row(&window, "Intel(R) Core(TM) i7-3770K CPU @ 3.50GHz", 0);
    window.press_at(cpu);
    assert!(detail(&window).contains(speech.sensor_pick()));
    window.press_at(cpu);
    assert!(window.try_find(Role::Button, "CPU Package").is_some());
    assert!(detail(&window).contains(speech.sensor_pick()));
}

/// "lets go of it when a search finds others only, and not back when the
/// field is emptied".
#[test]
fn the_tree_lets_go_of_the_pick_when_a_search_finds_others_only_and_not_back() {
    let speech = speech();
    let mut window = picked_in_the_tree();
    go(&mut window, "sensors?q=fan");
    assert!(detail(&window).contains(speech.sensor_pick()));
    go(&mut window, "sensors");
    assert!(window.try_find(Role::Button, "CPU Package").is_some());
    assert!(detail(&window).contains(speech.sensor_pick()));
}

/// "opens the way to every match of a search ... without changing what is
/// kept": nothing folds while the search stands, the two buttons say why
/// and do nothing, and with the field emptied the tree is as it was, with
/// nothing written.
#[test]
fn the_tree_folds_nothing_while_a_search_stands_and_writes_nothing() {
    let speech = speech();
    let mut window = a_sensors_page(Address::PLAIN, "sensors");
    let before = tree_lines(&window);
    let _ = window.state.take_kept();
    go(&mut window, "sensors?q=fan");
    let found = tree_lines(&window);
    assert!(found.contains(&"Fan 1".to_owned()), "{found:?}");
    // Both refused, why in their description.
    for word in [speech.sensors_open_all(), speech.sensors_fold_all()] {
        let button = window.find(Role::Button, word);
        assert!(button.disabled, "{button:?}");
        assert_eq!(
            button.description.as_deref(),
            Some(speech.sensors_folds_held()),
            "{button:?}"
        );
    }
    window.press(Role::Button, speech.sensors_fold_all());
    assert_eq!(tree_lines(&window), found);
    go(&mut window, "sensors");
    assert_eq!(tree_lines(&window), before);
    assert!(
        window
            .state
            .take_kept()
            .iter()
            .all(|keep| !matches!(keep, crate::shell::state::Keep::SensorTree(_))),
    );
}

// The glyphs before the groups' names (asked for on 2026-11-21).

/// The glyph painted before the `nth` label of this name, the label's box
/// with it: the nearest picture left of the name whose middle stands on the
/// name's line.
fn glyph_before(
    window: &Window,
    name: &str,
    nth: usize,
) -> (Icon, egui::Rect, Color32, egui::Rect) {
    let label = window
        .find_all(Role::Label)
        .into_iter()
        .filter(|label| label.name == name)
        .nth(nth)
        .unwrap_or_else(|| panic!("no label {name} #{nth}"))
        .rect;
    window
        .glyphs()
        .into_iter()
        .filter(|(_, rect, _)| {
            rect.max.x <= label.min.x && (label.min.y..=label.max.y).contains(&rect.center().y)
        })
        .max_by(|a, b| a.1.max.x.total_cmp(&b.1.max.x))
        .map_or_else(
            || panic!("no glyph before {name} #{nth}"),
            |(icon, rect, tint)| (icon, rect, tint, label),
        )
}

/// What a glyph before a group's name holds to: its glyph, its side, its
/// tint, the gap to the name, and nothing of it told to a screen reader -
/// no node inside its box.
fn holds_its_glyph(
    window: &Window,
    name: &str,
    nth: usize,
    (icon, side, tint): (Icon, f32, Color32),
) {
    let (painted, rect, colour, label) = glyph_before(window, name, nth);
    assert_eq!(painted, icon, "{name}");
    assert_eq!(rect.size(), egui::vec2(side, side), "{name}");
    assert_eq!(colour, tint, "{name}");
    // The name after the glyph and its gap, give or take the letters' own
    // bearing and the whole pixel the glyph is put on.
    let gap = label.min.x - rect.max.x;
    assert!(
        (glyphs::GAP - 1.0..=glyphs::GAP + 1.5).contains(&gap),
        "{name}: {gap}"
    );
    let told: Vec<Widget> = window
        .widgets()
        .into_iter()
        .filter(|widget| rect.expand(0.5).contains_rect(widget.rect))
        .collect();
    assert!(told.is_empty(), "{name}: {told:#?}");
}

/// "Device nodes get the device's glyph before the name, the same glyph the
/// side bar uses ... tinted with the accent ... about 16 px"; "kind group
/// nodes get the kind's glyph ... about 14 px ... the muted colour the
/// label uses"; the group's name for a screen reader stays its words.
#[test]
fn the_tree_draws_a_device_s_glyph_and_a_kind_s_before_their_names() {
    let speech = speech();
    let window = a_sensors_page(Address::PLAIN, "sensors");
    let palette = window.state.palette();
    let cpu = "Intel(R) Core(TM) i7-3770K CPU @ 3.50GHz";
    holds_its_glyph(
        &window,
        cpu,
        0,
        (Icon::Processor, glyphs::DEVICE, palette.accent),
    );
    holds_its_glyph(
        &window,
        "NCT6779D",
        0,
        (Icon::Board, glyphs::DEVICE, palette.accent),
    );
    let temperature = speech.kind_label("temperature").to_uppercase();
    holds_its_glyph(
        &window,
        &temperature,
        0,
        (Icon::Temperature, glyphs::KIND, palette.ink_dim),
    );
    holds_its_glyph(
        &window,
        &speech.kind_label("voltage").to_uppercase(),
        0,
        (Icon::Voltage, glyphs::KIND, palette.ink_dim),
    );
    // Named as before: the device's name and its count, no word more.
    let named = format!("{cpu} {}", speech.sensors_in_kind(19));
    assert!(
        window.try_find(Role::RowHeader, &named).is_some(),
        "{:#?}",
        window.find_all(Role::RowHeader)
    );
}

/// "Wherever a device group or a kind group is drawn ... it carries its
/// glyph": the blocks by kind and by device; without groups nothing in the
/// table is a group's glyph.
#[test]
fn the_flat_groupings_draw_the_glyph_of_their_kind_or_device_and_none_without_groups() {
    let speech = speech();
    let window = a_sensors_page(Address::PLAIN, "sensors?group=kind");
    let palette = window.state.palette();
    holds_its_glyph(
        &window,
        &speech.kind_label("speed").to_uppercase(),
        0,
        (Icon::Speed, glyphs::KIND, palette.ink_dim),
    );
    let window = a_sensors_page(Address::PLAIN, "sensors?group=device");
    holds_its_glyph(
        &window,
        "NCT6779D",
        0,
        (Icon::Board, glyphs::DEVICE, palette.accent),
    );
    holds_its_glyph(
        &window,
        "NVIDIA GEFORCE GTX 1660 SUPER",
        0,
        (Icon::Graphics, glyphs::DEVICE, palette.accent),
    );
    let window = flat();
    let table = window.find(Role::Table, speech.sensors_page()).rect;
    // Every glyph a group of this machine could carry.
    let of_a_group = |icon: Icon| {
        super::list::ORDER
            .iter()
            .any(|kind| glyphs::of_kind(kind) == Some(icon))
            || window
                .model
                .sensors
                .iter()
                .any(|sensor| glyphs::of_device(&sensor.id) == Some(icon))
    };
    let groups: Vec<Icon> = window
        .glyphs()
        .into_iter()
        .filter(|(icon, rect, _)| table.contains_rect(*rect) && of_a_group(*icon))
        .map(|(icon, _, _)| icon)
        .collect();
    assert_eq!(groups, [], "the table without groups");
}

/// "The favourites' group gets the star (the outline) before its name, at
/// the size and colour of the level it stands on" (decided on 2026-11-21):
/// a device's 16 px in the accent; the favourite's own row keeps the filled
/// star of its mark.
#[test]
fn the_favourites_group_draws_the_outlined_star_before_its_name() {
    let speech = speech();
    let mut window = a_sensors_page(Address::PLAIN, "sensors");
    let _ = window.state.sensors.marks.toggle_favourite(SYSTIN);
    window.run(2);
    let palette = window.state.palette();
    holds_its_glyph(
        &window,
        speech.sensors_favourites(),
        0,
        (glyphs::FAVOURITES, glyphs::DEVICE, palette.accent),
    );
    assert_eq!(glyphs::FAVOURITES, Icon::Star);
    let (_, star, _, _) = glyph_before(&window, speech.sensors_favourites(), 0);
    let marked: Vec<(Icon, egui::Rect)> = window
        .glyphs()
        .into_iter()
        .filter(|(icon, _, _)| *icon == Icon::Starred)
        .map(|(icon, rect, _)| (icon, rect))
        .collect();
    assert!(!marked.is_empty(), "the favourite's row keeps its mark");
    assert!(
        marked.iter().all(|(_, rect)| rect.max.x <= star.min.x),
        "the row's mark stands in the star's column, left of the group's star"
    );
}

/// "Current and flow get a glyph each: a plug for the kind `current`, a drop
/// for the kind `flow`", and "a chip on the board gets a glyph of its own: a
/// board" (decided on 2026-11-21), on the made-up machine that has them: the
/// SMU's currents of the Ryzen (`--mock-cpu=amd`, its table switched on)
/// and the water flow of the embedded controller, switched on.
#[test]
fn the_current_and_the_flow_draw_the_plug_and_the_drop_and_a_board_s_chip_the_board() {
    use crate::mock::Step;
    use crate::mock::address::{CpuWord, RightsWord};
    let speech = speech();
    let mut window = Opening {
        steps: &[
            Step::Switch("smu_table"),
            Step::Switch("embedded_controller"),
        ],
        ..Opening::default()
    }
    .address(Address {
        cpu: CpuWord::Amd,
        ec: EcWord::Asus,
        rights: RightsWord::Manage,
        ..Address::PLAIN
    })
    .page("sensors")
    .size(1240.0, 2600.0)
    .open();
    let _ = window.answer_from_mock();
    let palette = window.state.palette();
    holds_its_glyph(
        &window,
        &speech.kind_label("current").to_uppercase(),
        0,
        (Icon::Plug, glyphs::KIND, palette.ink_dim),
    );
    holds_its_glyph(
        &window,
        &speech.kind_label("flow").to_uppercase(),
        0,
        (Icon::Drop, glyphs::KIND, palette.ink_dim),
    );
    holds_its_glyph(
        &window,
        speech.embedded_controller(),
        0,
        (Icon::Board, glyphs::DEVICE, palette.accent),
    );
    holds_its_glyph(
        &window,
        "NCT6779D",
        0,
        (Icon::Board, glyphs::DEVICE, palette.accent),
    );
    // The side bar keeps the sensors page's chip outline.
    let bar = window.find(Role::Navigation, "Hauptnavigation").rect;
    assert!(
        window
            .glyphs()
            .iter()
            .any(|(icon, rect, _)| *icon == Icon::Sensor && bar.contains_rect(*rect)),
        "the side bar's glyph of the sensors page"
    );
}

/// "In the tree, a kind's sensors stand flush under the kind's name ...
/// each sensor's name begins at the same x as the kind's name" (decided on
/// 2026-11-21), measured from the drawn texts with the tree open all the
/// way: every kind's name at one x, and every sensor's name drawn in the
/// tree at it.
#[test]
fn in_the_tree_a_kind_s_sensors_begin_where_the_kind_s_name_begins() {
    let speech = speech();
    let mut window = a_sensors_page(Address::PLAIN, "sensors");
    window.press(Role::Button, speech.sensors_open_all());
    window.run(2);
    let tree = window.find(Role::TreeGrid, speech.sensors_page()).rect;
    let kinds: Vec<String> = super::list::ORDER
        .iter()
        .map(|kind| speech.kind_label(kind).to_uppercase())
        .collect();
    let names: Vec<String> = window
        .model
        .sensors
        .iter()
        .map(|sensor| sensor.name.clone())
        .collect();
    let drawn: Vec<(String, f32)> = window
        .drawn()
        .into_iter()
        .filter(|each| tree.contains_rect(each.rect))
        .filter_map(|each| Some((each.text?, each.boxed.min.x)))
        .collect();
    let kind_lefts: Vec<f32> = drawn
        .iter()
        .filter(|(text, _)| kinds.contains(text))
        .map(|(_, left)| *left)
        .collect();
    let sensors: Vec<&(String, f32)> = drawn
        .iter()
        .filter(|(text, _)| names.contains(text) && !kinds.contains(text))
        .collect();
    let kind_left = *kind_lefts.first().unwrap_or(&f32::NAN);
    assert!(kind_lefts.len() > 10, "{kind_lefts:?}");
    assert!(
        kind_lefts
            .iter()
            .all(|left| (left - kind_left).abs() < 0.01),
        "{kind_lefts:?}"
    );
    assert!(sensors.len() > 20, "{sensors:?}");
    for (name, left) in sensors {
        assert!(
            (left - kind_left).abs() <= 0.5,
            "{name} begins at {left}, the kinds' names at {kind_left}"
        );
    }
}

/// "The favourites' sensors stand flush under 'Favoriten'" (decided on
/// 2026-11-21, as a kind's under the kind's name): two favourites, each
/// name beginning where the group's name begins.
#[test]
fn in_the_tree_the_favourites_begin_where_the_favourites_name_begins() {
    let speech = speech();
    let mut window = a_sensors_page(Address::PLAIN, "sensors");
    let _ = window.state.sensors.marks.toggle_favourite(SYSTIN);
    let _ = window
        .state
        .sensors
        .marks
        .toggle_favourite("lpc/nct6779d/temp/2");
    window.run(2);
    let marked = window.state.sensors.marks.favourite_set();
    let favourites: Vec<String> = window
        .model
        .sensors
        .iter()
        .filter(|sensor| marked.contains(&sensor.id))
        .map(|sensor| sensor.name.clone())
        .collect();
    assert_eq!(favourites.len(), 2, "{favourites:?}");
    let tree = window.find(Role::TreeGrid, speech.sensors_page()).rect;
    let drawn: Vec<(String, egui::Rect)> = window
        .drawn()
        .into_iter()
        .filter(|each| tree.contains_rect(each.rect))
        .filter_map(|each| Some((each.text?, each.boxed)))
        .collect();
    let group = drawn
        .iter()
        .find(|(text, _)| text == speech.sensors_favourites())
        .map(|(_, rect)| *rect)
        .expect("the favourites' name");
    // The favourites stand first, right under their group: the first line
    // of each favourite's name under the group's line.
    for name in &favourites {
        let left = drawn
            .iter()
            .filter(|(text, rect)| text == name && rect.min.y > group.max.y)
            .map(|(_, rect)| rect.min.x)
            .reduce(f32::min)
            .unwrap_or(f32::NAN);
        assert!(
            (left - group.min.x).abs() <= 0.5,
            "{name} begins at {left}, \"Favoriten\" at {}",
            group.min.x
        );
    }
}

// Where the keyboard goes after a press on a mark.

/// The keyboard put on a control by AccessKit's focus, as a screen reader
/// or `focus()` puts it there.
fn focus(window: &mut Window, role: Role, name: &str) {
    use egui_kittest::kittest::Queryable;
    window.get_by_role_and_label(role, name).focus();
    window.step();
    assert_eq!(
        window.focused().map(|widget| widget.name),
        Some(name.to_owned())
    );
}

/// The names of the table's rows, in their order.
fn order(window: &Window) -> Vec<String> {
    window
        .find_all(Role::Button)
        .into_iter()
        .filter(|button| {
            window
                .model
                .sensors
                .iter()
                .any(|sensor| sensor.name == button.name)
        })
        .map(|button| button.name)
        .collect()
}

/// The eyes of the table's rows, in their order.
fn eyes(window: &Window) -> Vec<String> {
    let speech = speech();
    order(window)
        .iter()
        .map(|name| speech.sensor_hide(name))
        .collect()
}

/// "keeps the keyboard on the star of a row that has moved": Enter on the
/// star, the row to the head of its group, the keyboard still on its star.
#[test]
fn keeps_the_keyboard_on_the_star_of_a_row_that_has_moved() {
    let speech = speech();
    let mut window = a_sensors_page(Address::PLAIN, "sensors?kind=temperature&group=none");
    focus(&mut window, Role::Button, &speech.favourite_mark("SYSTIN"));
    window.key(egui::Key::Enter);
    let _ = window.answer_from_mock();
    window.run(2);
    let rows = order(&window);
    assert_eq!(rows.first().map(String::as_str), Some("SYSTIN"), "{rows:?}");
    assert_eq!(
        window.focused().map(|widget| widget.name),
        Some(speech.favourite_unmark("SYSTIN"))
    );
}

/// "moves the keyboard to the next row's eye when a row is hidden", and to
/// the one before it where the last row went.
#[test]
fn moves_the_keyboard_to_the_next_row_s_eye_when_a_row_is_hidden() {
    let speech = speech();
    let mut window = a_sensors_page(Address::PLAIN, "sensors?kind=temperature&group=none");
    let before = eyes(&window);
    let at = before
        .iter()
        .position(|eye| *eye == speech.sensor_hide("CPUTIN"))
        .unwrap_or_else(|| panic!("{before:?}"));
    focus(&mut window, Role::Button, &before[at]);
    window.key(egui::Key::Enter);
    let _ = window.answer_from_mock();
    window.run(2);
    assert_eq!(
        window.focused().map(|widget| widget.name),
        Some(before[at + 1].clone())
    );
    // The last row of the table: the one before it.
    let now = eyes(&window);
    let last = now.len() - 1;
    focus(&mut window, Role::Button, &now[last]);
    window.key(egui::Key::Enter);
    let _ = window.answer_from_mock();
    window.run(2);
    assert_eq!(
        window.focused().map(|widget| widget.name),
        Some(now[last - 1].clone())
    );
}

/// "moves the keyboard to the way back when the last row is hidden".
#[test]
fn moves_the_keyboard_to_the_way_back_when_the_last_row_is_hidden() {
    let speech = speech();
    let mut window = a_sensors_page(Address::PLAIN, "sensors?q=systin&group=none");
    focus(&mut window, Role::Button, &speech.sensor_hide("SYSTIN"));
    window.key(egui::Key::Enter);
    let _ = window.answer_from_mock();
    window.run(2);
    assert!(joined(&window).contains(speech.sensors_all_hidden()));
    assert_eq!(
        window.focused().map(|widget| widget.name),
        Some(speech.sensors_show_hidden().to_owned())
    );
}

/// "has the sensor out of the list again when the page is opened anew":
/// showing the hidden ones for a sensor the palette asked for was a look at
/// the list and goes with the page; the mark stays.
#[test]
fn a_hidden_sensor_asked_for_is_out_of_the_list_again_when_the_page_is_opened_anew() {
    let speech = speech();
    let mut window = flat();
    window.press(Role::Button, &speech.sensor_hide("CPUTIN"));
    let _ = window.answer_from_mock();
    assert!(window.try_find(Role::Button, "CPUTIN").is_none());
    window.state.sensors.seek("lpc/nct6779d/temp/2");
    window.run(3);
    assert!(window.state.sensors.hidden_too);
    assert!(window.try_find(Role::Button, "CPUTIN").is_some());
    assert!(window.state.go(Page::Overview));
    window.run(2);
    assert!(window.state.go(Page::Sensors));
    window.run(3);
    assert!(!window.state.sensors.hidden_too);
    assert!(window.try_find(Role::Button, "CPUTIN").is_none());
    assert_eq!(
        window.state.sensors.marks.hidden,
        ["lpc/nct6779d/temp/2".to_owned()]
    );
}

/// "is one stop of the Tab key, wherever the arrows leave it": Tab reaches
/// the tree grid once, the arrows walk its lines, Tab leaves it from
/// wherever they left the keyboard, and Shift+Tab comes back to that same
/// line.
#[test]
fn the_tree_is_one_stop_of_the_tab_key_wherever_the_arrows_leave_it() {
    let speech = speech();
    let mut window = a_sensors_page(Address::PLAIN, "sensors");
    focus(
        &mut window,
        Role::RadioButton,
        speech.sensors_grouping("none"),
    );
    let grid = |window: &Window| {
        window
            .focused()
            .is_some_and(|widget| widget.role == Role::TreeGrid)
    };
    window.key(egui::Key::Tab);
    assert!(grid(&window), "{:?}", window.focused());
    let start = window.state.sensors.cursor.clone();
    for _ in 0..3 {
        window.key(egui::Key::ArrowDown);
    }
    let walked = window.state.sensors.cursor.clone();
    assert_ne!(walked.row, start.row);
    assert!(grid(&window));
    // One stop: the next Tab leaves the tree, wherever its line is.
    window.key(egui::Key::Tab);
    assert!(!grid(&window), "{:?}", window.focused());
    window.key_with(egui::Modifiers::SHIFT, egui::Key::Tab);
    assert!(grid(&window), "{:?}", window.focused());
    assert_eq!(window.state.sensors.cursor.row, walked.row);
}

/// A stale and a missing value, on the made-up service with trouble
/// (`--mock-scenario=limited`): SYSTIN went stale 95 s before the window
/// opened and the hard disk answers nothing. The flat table grouped by
/// kind, where every row stands at once; the tree for its arrows. A tip is
/// read off what is painted - its sentence is the trigger's description as
/// well, which a screen reader is told without it.
mod in_the_window {
    use egui::Key;
    use egui::accesskit::Role;

    use super::{SYSTIN, a_sensors_page, focus, place};
    use crate::mock::address::{Address, Scenario};
    use crate::testing::{Opening, Widget, Window};

    /// The instant thirty seconds past midnight on the window's clock, on
    /// 2026-10-13: the one stretch of the day in which the stale reading is
    /// yesterday's (`JUST_PAST_MIDNIGHT`).
    const JUST_PAST_MIDNIGHT: &str = "2026-10-12T22:00:30Z";

    fn limited() -> Address {
        Address {
            scenario: Scenario::Limited,
            ..Address::PLAIN
        }
    }

    /// The stale value's tag: the button "Stand …" on SYSTIN's line.
    fn tag(window: &Window) -> Widget {
        let row = window.find(Role::Button, "SYSTIN").rect;
        window
            .find_all(Role::Button)
            .into_iter()
            .find(|button| {
                button.name.starts_with("Stand ")
                    && button.rect.center().y > row.min.y
                    && button.rect.center().y < row.max.y
            })
            .unwrap_or_else(|| panic!("the tag on SYSTIN's line: {:#?}", window.spoken()))
    }

    /// Everything painted, one text after the other.
    fn painted(window: &Window) -> String {
        window.texts().join(" ")
    }

    /// The pointer rested on a point until a tip opens (150 ms, `DELAY` in
    /// `tip.rs`).
    fn rest(window: &mut Window, at: egui::Pos2) {
        window.hover(at);
        window.run(8);
    }

    /// "hovering the tag opens the stale value's sentence": since when the
    /// value was valid, and that the last one is shown.
    #[test]
    fn hovering_the_tag_opens_the_stale_value_s_sentence() {
        let mut window = a_sensors_page(limited(), "sensors?group=kind");
        assert!(!painted(&window).contains("Veralteter Wert"));
        let at = tag(&window).rect.center();
        rest(&mut window, at);
        let said = painted(&window);
        assert!(
            said.contains("Veralteter Wert, zuletzt gültig um"),
            "{said}"
        );
        assert!(said.contains("Gezeigt wird der letzte"), "{said}");
        let described = tag(&window).description.unwrap_or_default();
        assert!(described.starts_with("Veralteter Wert"), "{described}");
    }

    /// "the keyboard reaches the tag, opens the sentence and closes it with
    /// Escape": from the sensor's name one Tab is the tag; its sentence
    /// opens, and Escape closes it with the keyboard left on the tag.
    #[test]
    fn the_keyboard_reaches_the_tag_opens_the_sentence_and_closes_it_with_escape() {
        let mut window = a_sensors_page(limited(), "sensors?group=kind");
        focus(&mut window, Role::Button, "SYSTIN");
        window.key(Key::Tab);
        window.run(8);
        assert!(tag(&window).focused, "{:?}", window.focused());
        assert!(painted(&window).contains("Veralteter Wert"));
        window.key(Key::Escape);
        window.run(2);
        assert!(!painted(&window).contains("Veralteter Wert"));
        assert!(tag(&window).focused, "{:?}", window.focused());
    }

    /// "a missing value is a dash that says the value is missing": for a
    /// screen reader the word follows the dash, and the pointer opens its
    /// sentence.
    #[test]
    fn a_missing_value_is_a_dash_that_says_the_value_is_missing() {
        let mut window = a_sensors_page(limited(), "sensors?group=kind");
        let row = window.find(Role::Button, "Drive 1 Temperature").rect;
        let dash = window
            .find_all(Role::Button)
            .into_iter()
            .find(|button| button.name == "–" && row.y_range().contains(button.rect.center().y))
            .unwrap_or_else(|| panic!("the dash on the drive's line"));
        let told: String = window
            .widgets()
            .into_iter()
            .filter(|node| row.y_range().contains(node.rect.center().y))
            .map(|node| node.name)
            .collect::<Vec<_>>()
            .join(" ");
        assert!(told.contains("fehlt"), "{told}");
        rest(&mut window, dash.rect.center());
        assert!(
            painted(&window).contains("Kein Messwert"),
            "{}",
            painted(&window)
        );
    }

    /// "a valid value adds no tab stop to its row": from the sensor's name
    /// one Tab goes past the value to the row's last button.
    #[test]
    fn a_valid_value_adds_no_tab_stop_to_its_row() {
        let mut window = a_sensors_page(limited(), "sensors?group=kind");
        focus(&mut window, Role::Button, "CPUTIN");
        window.key(Key::Tab);
        assert_eq!(
            window.focused().map(|on| on.name),
            Some("CPUTIN ausblenden".to_owned())
        );
    }

    /// "a value that went stale before midnight says the day as well": the
    /// tag and its sentence half a minute into the next day.
    #[test]
    fn a_value_that_went_stale_before_midnight_says_the_day_as_well() {
        // The instant is just past midnight in summer time two hours ahead of
        // UTC; read there on every machine, a CI's in UTC included.
        let _zone = crate::words::locale::pin_zone(2 * 3_600_000);
        let mut window = Opening {
            instant: JUST_PAST_MIDNIGHT,
            ..Opening::default()
        }
        .address(limited())
        .page("sensors?group=kind")
        .size(1240.0, 2600.0)
        .open();
        window.answer_from_mock();
        let name = tag(&window).name;
        assert!(name.starts_with("Stand 12.10., 23:58:5"), "{name}");
        let at = tag(&window).rect.center();
        rest(&mut window, at);
        let said = painted(&window);
        assert!(
            said.contains("Veralteter Wert, zuletzt gültig um 12.10., 23:58:5"),
            "{said}"
        );
    }

    /// "A stale value's sentence is reached by the
    /// arrows inside its line": every group open, the keyboard on SYSTIN's
    /// line, and three presses of the right arrow - the star, the name, the
    /// tag - open the sentence.
    #[test]
    fn a_stale_value_s_sentence_is_reached_by_the_arrows_inside_its_line() {
        let mut window = a_sensors_page(limited(), "sensors");
        window.press(Role::Button, "Alle aufklappen");
        focus(&mut window, Role::RadioButton, "keine");
        window.key(Key::Tab);
        // SYSTIN's line, by its place in the layout (`tree.rs`'s keys).
        let systin = format!("#{}", place(&window, SYSTIN));
        let on_it = |window: &Window| {
            let on = &window.state.sensors.cursor.row;
            on.starts_with("sensor:") && on.ends_with(&systin)
        };
        for _ in 0..80 {
            if on_it(&window) {
                break;
            }
            window.key(Key::ArrowDown);
        }
        assert!(
            on_it(&window),
            "{:?} {:?}",
            window.state.sensors.cursor,
            window.focused()
        );
        let line = window.state.sensors.cursor.row.clone();
        for _ in 0..3 {
            window.key(Key::ArrowRight);
        }
        window.run(8);
        assert_eq!(window.state.sensors.cursor.row, line);
        assert_eq!(window.state.sensors.cursor.stop, Some(2));
        assert!(
            painted(&window).contains("Veralteter Wert"),
            "{}",
            painted(&window)
        );
    }
}
