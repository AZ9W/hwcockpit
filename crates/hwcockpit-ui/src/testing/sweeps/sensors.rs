// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The sensors page's columns: the tree open all the way fits the page; the
//! columns of numbers stay where they are as rows come and go, each head on
//! the right edge of its figures; the value column stays where it is when the
//! page stops scrolling; the marks' columns keep their width; and the tag
//! beside a stale value does not push its number out of the column
//! (`pages/sensors/cells.rs`).
//!
//! A column is the head a screen reader is told of (`ColumnHeader`); its
//! word is the text painted in it, and a row's figure the number and unit
//! painted in the column's span on the row's line, the tag's words left
//! out - the box a person presses that stands beside the figure. A column is
//! measured from the window's right edge, which stands still in each case.

use egui::accesskit::Role;
use egui::{Rect, pos2};

use super::super::{Opening, Window};
use super::{narrow_text, sideways};
use crate::mock::address::{Address, Scenario};
use crate::pages::sensors::cells::{Columns, MARK};

/// How far two edges may be apart and still be one edge.
const SAME: f32 = 0.5;

/// The window on the sensors page at a size, its questions answered.
fn opened(at: &str, address: Address, width: f32, height: f32) -> Window {
    let mut window = Opening::default()
        .address(address)
        .page(at)
        .size(width, height)
        .open();
    let _ = window.answer_from_mock();
    window.run(2);
    window
}

/// The table's heads that sort, by their names, each with its box: not the
/// two narrow columns' heads, which are named for a screen reader alone
/// and draw nothing (`SENSORS_FAVOURITE`, `SENSORS_HIDING`).
fn heads(window: &Window) -> Vec<(String, Rect)> {
    window
        .find_all(Role::ColumnHeader)
        .into_iter()
        .filter(|head| head.rect.width() > MARK + SAME)
        .map(|head| (head.name, head.rect))
        .collect()
}

/// Where each head begins, left to right.
fn lefts(window: &Window) -> Vec<f32> {
    heads(window).iter().map(|(_, rect)| rect.min.x).collect()
}

/// The right edge of what is painted in a box: a head's word, a row's
/// figure - each text's line box -, the tag beside a stale value left out.
fn painted_right(window: &Window, within: Rect) -> Option<f32> {
    let tags: Vec<Rect> = window
        .find_all(Role::Button)
        .into_iter()
        .filter(|button| button.name.starts_with("Stand "))
        .map(|button| button.rect)
        .collect();
    window
        .drawn()
        .into_iter()
        .filter(|each| {
            each.text
                .as_deref()
                .is_some_and(|text| !text.trim().is_empty())
                && within.contains(each.rect.center())
                && !tags.iter().any(|tag| tag.contains(each.rect.center()))
        })
        .map(|each| each.boxed.max.x)
        .reduce(f32::max)
}

/// The right edge of a row's figure in the column of the head `head`.
fn figure_right(window: &Window, row: &str, head: Rect) -> f32 {
    let line = window.find(Role::Button, row).rect;
    let cell = Rect::from_min_max(pos2(head.min.x, line.min.y), pos2(head.max.x, line.max.y));
    painted_right(window, cell).unwrap_or_else(|| panic!("{row}: a figure under {head:?}"))
}

/// The numeric heads' words' right edges, and the figures' under them in
/// the first row of sensors.
fn heads_and_figures(window: &Window, first: &str) -> (Vec<f32>, Vec<f32>) {
    let numeric: Vec<(String, Rect)> = heads(window)
        .into_iter()
        .filter(|(name, _)| name == "Aktuell" || name.starts_with("Min") || name.starts_with("Max"))
        .collect();
    let words = numeric
        .iter()
        .map(|(name, rect)| painted_right(window, *rect).unwrap_or_else(|| panic!("{name}'s word")))
        .collect();
    let figures = numeric
        .iter()
        .map(|(_, rect)| figure_right(window, first, *rect))
        .collect();
    (words, figures)
}

/// The page turned back to its head with the wheel, and come to rest.
fn to_the_top(window: &mut Window) {
    let main = window.find(Role::Main, "").rect;
    window.wheel(main.center(), egui::vec2(0.0, 4000.0));
    window.run(20);
}

/// Whether two lists of edges are the same, to half a point each.
fn same(one: &[f32], other: &[f32]) -> bool {
    one.len() == other.len() && one.iter().zip(other).all(|(a, b)| (a - b).abs() <= SAME)
}

/// "the tree, open all the way, fits the page at <size>": nothing scrolls
/// sideways, and no paragraph that wraps is narrower than its room.
#[test]
fn the_tree_open_all_the_way_fits_the_page_at_760_and_1240() {
    let mut window = opened("sensors", Address::PLAIN, 1240.0, 3000.0);
    window.press(Role::Button, "Alle aufklappen");
    for width in [760.0, 1240.0] {
        window.resize(width, 3000.0);
        assert!(window.try_find(Role::Button, "CPUTIN").is_some(), "{width}");
        assert_eq!(sideways(&window), Vec::<String>::new(), "{width}");
        assert_eq!(narrow_text(&window).narrow, Vec::<String>::new(), "{width}");
    }
}

/// "the columns of numbers stay where they are as rows come and go", at one
/// width: the tree open all the way with each numeric head on its figures'
/// right edge, a device folded and opened, everything folded, a kind chosen -
/// the heads where they were -; the flat table by kind, its value and the
/// hour's two columns where the tree has them, and staying as other kinds are
/// chosen, its heads on its figures.
fn columns_stay(width: f32) {
    let mut window = opened("sensors", Address::PLAIN, 1240.0, 3000.0);
    window.resize(width, 3000.0);
    let named = format!("at {width}");
    window.press(Role::Button, "Alle aufklappen");
    let tree = lefts(&window);
    assert_eq!(tree.len(), 4, "{named}: {:?}", heads(&window));
    let (words, figures) = heads_and_figures(&window, "SYSTIN");
    assert_eq!(words.len(), 3, "{named}");
    assert!(same(&words, &figures), "{named}: {words:?} {figures:?}");
    // The board's line, found again before each press: the keyboard goes
    // to the tree at a press, and the page scrolls to keep the line it is
    // on in view.
    let board = |window: &Window| {
        let label = window
            .find_all(Role::Label)
            .into_iter()
            .find(|label| label.name.starts_with("NCT6779D"))
            .unwrap_or_else(|| panic!("{named}: the board's group"))
            .rect;
        window
            .find_all(Role::Row)
            .into_iter()
            .find(|row| row.rect.contains(label.center()))
            .unwrap_or_else(|| panic!("{named}: the board's line"))
            .rect
            .center()
    };
    let at = board(&window);
    window.press_at(at);
    assert!(window.try_find(Role::Button, "CPUTIN").is_none(), "{named}");
    assert!(same(&lefts(&window), &tree), "{named}: folded");
    // The scroll to the tree's keyboard comes to rest first.
    window.run(20);
    let at = board(&window);
    window.press_at(at);
    window.run(20);
    assert!(window.try_find(Role::Button, "CPUTIN").is_some(), "{named}");
    assert!(same(&lefts(&window), &tree), "{named}: opened");
    // The page scrolled to the tree's keyboard: back to its head, where
    // the buttons over the tree stand.
    to_the_top(&mut window);
    window.press(Role::Button, "Alle zuklappen");
    assert!(window.try_find(Role::Button, "CPUTIN").is_none(), "{named}");
    assert!(same(&lefts(&window), &tree), "{named}: all folded");
    window.press(Role::RadioButton, "Spannung");
    assert!(same(&lefts(&window), &tree), "{named}: a kind");
    // The flat table by kind (the grouping's "Art", the kinds' radio
    // buttons being "alle Arten" and the kinds' names).
    window.press(Role::RadioButton, "Art");
    let flat = lefts(&window);
    assert_eq!(flat.len(), 5, "{named}: {:?}", heads(&window));
    assert!(same(&flat[2..], &tree[1..]), "{named}: {flat:?} {tree:?}");
    window.press(Role::RadioButton, "Temperatur");
    assert!(same(&lefts(&window), &flat), "{named}: temperatures");
    window.press(Role::RadioButton, "Speicher");
    assert!(same(&lefts(&window), &flat), "{named}: memory");
    let first = window
        .find_all(Role::Button)
        .into_iter()
        .find(|button| {
            button.rect.min.y > heads(&window)[0].1.max.y
                && button.rect.width() > 300.0
                && !button.name.is_empty()
        })
        .unwrap_or_else(|| panic!("{named}: a row of the flat table"))
        .name;
    let (words, figures) = heads_and_figures(&window, &first);
    assert!(same(&words, &figures), "{named}: {words:?} {figures:?}");
}

#[test]
fn the_columns_of_numbers_stay_where_they_are_as_rows_come_and_go_at_760() {
    columns_stay(760.0);
}

#[test]
fn the_columns_of_numbers_stay_where_they_are_as_rows_come_and_go_at_1240() {
    columns_stay(1240.0);
}

/// Whether anything painted in the page reaches below `main`: the page
/// scrolls.
fn scrolls(window: &Window) -> bool {
    let main = window.find(Role::Main, "").rect;
    window.drawn().iter().any(|each| {
        each.rect.is_positive()
            && each.clip.max.y <= main.max.y + SAME
            && each.rect.min.y > main.max.y
    })
}

/// "the value column stays where it is on the screen when everything is
/// folded and the page stops scrolling", at 1240 by 760: open all the way the
/// page scrolls, folded it does not, and every head stands where it stood -
/// `main` keeps its scroll bar's room either way (`GUTTER` in `shell.rs`).
#[test]
fn the_value_column_stays_where_it_is_when_the_page_stops_scrolling() {
    let mut window = opened("sensors", Address::PLAIN, 1240.0, 760.0);
    window.press(Role::Button, "Alle aufklappen");
    assert!(scrolls(&window), "the tree open all the way scrolls");
    let open = lefts(&window);
    window.press(Role::Button, "Alle zuklappen");
    let main = window.find(Role::Main, "").rect;
    let below: Vec<String> = window
        .drawn()
        .iter()
        .filter(|each| {
            each.rect.is_positive()
                && each.clip.max.y <= main.max.y + SAME
                && each.rect.min.y > main.max.y
        })
        .map(|each| format!("{:?} {:?} {:?}", each.text, each.rect, each.clip))
        .collect();
    assert!(!scrolls(&window), "the tree folded does not: {below:#?}");
    assert!(same(&lefts(&window), &open), "{open:?}");
}

/// "the columns of the marks keep their width where the flat table is
/// narrow": at 760 in each grouping the first row's star and eye 30 points
/// wide; and for a table 510, 454 and 420 points wide, `Columns::of` gives
/// the marks' columns their 30, with the kind's column and without.
#[test]
#[expect(
    clippy::float_cmp_const,
    reason = "positions and sizes in whole or half points, which an f32 holds exactly; the test holds them exactly"
)]
fn the_columns_of_the_marks_keep_their_width_where_the_flat_table_is_narrow() {
    let mut window = opened("sensors", Address::PLAIN, 1240.0, 3000.0);
    window.resize(760.0, 3000.0);
    for grouping in ["Art", "Gerät", "keine"] {
        window.press(Role::RadioButton, grouping);
        let marks: Vec<f32> = window
            .find_all(Role::Button)
            .into_iter()
            .filter(|button| {
                button.name.ends_with(" als Favorit markieren")
                    || button.name.ends_with(" ausblenden")
            })
            .take(2)
            .map(|button| button.rect.width())
            .collect();
        assert_eq!(marks, [MARK, MARK], "{grouping} at 760");
    }
    for room in [510.0, 454.0, 420.0] {
        for kind in [true, false] {
            let columns = Columns::of(100.0, room, kind);
            assert_eq!(columns.name - columns.star, MARK, "{room} {kind}");
            assert_eq!(columns.right - columns.eye, MARK, "{room} {kind}");
        }
    }
    assert_eq!(MARK, 30.0);
}

/// "the tag beside a stale value does not push its number out of the column":
/// under `--mock-scenario=limited`, in the flat table, SYSTIN's figure beside
/// its tag ends where the figures of two valid rows and the missing one end.
#[test]
fn the_tag_beside_a_stale_value_does_not_push_its_number_out_of_the_column() {
    let window = opened(
        "sensors?group=none",
        Address {
            scenario: Scenario::Limited,
            ..Address::PLAIN
        },
        1240.0,
        3000.0,
    );
    let value = window.find(Role::ColumnHeader, "Aktuell").rect;
    assert!(
        window
            .find_all(Role::Button)
            .iter()
            .any(|button| button.name.starts_with("Stand ")),
        "the stale value's tag"
    );
    let edge = figure_right(&window, "SYSTIN", value);
    for row in ["CPUTIN", "AUXTIN0", "Drive 1 Temperature"] {
        let right = figure_right(&window, row, value);
        assert!((right - edge).abs() < SAME, "{row}: {right} against {edge}");
    }
}
