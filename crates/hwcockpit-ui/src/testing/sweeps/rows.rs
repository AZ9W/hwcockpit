// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The rows of a settings card, as measured on the settings page and the
//! service's, and on the emergency rule's card: beside its words a control
//! ends at the row's right edge, under them it begins where the words do, and
//! a list is 300 points wide (`components/settings_row.rs`); and the settings
//! page's cards in one column below 1384 points of page and in two from
//! there, read left column first (`pages/settings.rs`).
//!
//! A row is what `settings_row::paint` drew, which says where its words and
//! its control's column stand (`settings_row::rows`). Its control is what a
//! person presses in that column - every list, button, tick box
//! and field a screen reader is told of there - and, for a field, the unit
//! painted after its number on the control's line. A card is the
//! region a screen reader is told of by its heading (`card_region`).
//!
//! Each case is opened once at a width and made taller than its rows: egui
//! lays a page out from its width alone, and a row scrolled out of the
//! window is no node in the tree a screen reader is given.

use egui::accesskit::Role;
use egui::{Rect, pos2};

use super::super::{Drawn, Opening, Window};
use super::sideways;
use crate::mock::address::{Address, RightsWord, Scenario};

/// How far two edges may be apart and still be one edge.
const SAME: f32 = 0.5;

/// The width of a list, beside the words and under them.
const LIST: f32 = crate::components::settings_row::CONTROL;

/// The least a field's unit is wide, in em of its type.
const UNIT_LEAST: f32 = 1.4;

/// How tall the window is opened: taller than every page of these cases.
const TALL: f32 = 4000.0;

/// One row of a settings card as the tests' window drew it.
#[derive(Debug, Clone)]
struct Measured {
    /// The setting, by its name.
    name: String,
    /// What the control is made of: a list `list`, a button `button`, a
    /// tick box or a field `field`.
    made: String,
    /// Whether the control stands under the words rather than beside them.
    under: bool,
    /// The right edge of the row's content box.
    right: f32,
    /// Where the words begin: the painted name's line.
    words: f32,
    /// Where the control begins and where it ends.
    from: f32,
    to: f32,
}

/// What a control of this role is, or none for a role that is no control of
/// a row.
fn element(role: Role) -> Option<&'static str> {
    match role {
        Role::ComboBox => Some("list"),
        Role::Button | Role::RadioButton => Some("button"),
        Role::CheckBox | Role::SpinButton | Role::TextInput => Some("field"),
        _ => None,
    }
}

/// The box a person sees of a control told by `role` at `rect`: for a field,
/// the frame painted round the text a screen reader is told of - the smallest
/// filled rectangle round its middle, no more than its padding and border
/// wider -; for anything else its own box.
fn framed(drawn: &[Drawn], role: Role, rect: Rect) -> Rect {
    if !matches!(role, Role::SpinButton | Role::TextInput) {
        return rect;
    }
    drawn
        .iter()
        .filter(|each| {
            each.text.is_none()
                && each.fill.is_some_and(|fill| fill.a() > 0)
                && each.rect.contains(rect.center())
                && each.rect.width() < rect.width() + 40.0
        })
        .map(|each| each.rect)
        .min_by(|a, b| a.area().total_cmp(&b.area()))
        .unwrap_or(rect)
}

/// Every settings row the last frame drew in `main`, in the order drawn,
/// with the edges the two rules are about.
fn rows_of(window: &Window) -> Vec<Measured> {
    let main = window.find(Role::Main, "").rect;
    let widgets = window.under(Role::Main, "");
    let drawn = window.drawn();
    let mut rows = Vec::new();
    for row in window.rows() {
        if !main.contains(row.words.min) {
            continue;
        }
        let column = row.column.expand(SAME);
        let parts: Vec<(&'static str, Rect)> = widgets
            .iter()
            .filter(|widget| column.contains(widget.rect.center()))
            .filter_map(|widget| {
                element(widget.role).map(|made| (made, framed(&drawn, widget.role, widget.rect)))
            })
            .collect();
        if parts.is_empty() {
            continue;
        }
        // The unit after a field's number, on the control's line: its box at
        // least 1.4 em of the small size from where its line begins, whatever
        // its ink.
        let units = drawn
            .iter()
            .filter(|each| {
                each.text
                    .as_deref()
                    .is_some_and(|text| !text.trim().is_empty())
                    && column.contains(each.rect.center())
                    && each.rect.center().y >= row.control.min.y
                    && each.rect.center().y <= row.control.max.y
                    && !parts
                        .iter()
                        .any(|(_, part)| part.contains(each.rect.center()))
            })
            .map(|each| {
                Rect::from_min_max(
                    pos2(each.origin.x, each.rect.min.y),
                    pos2(
                        each.rect
                            .max
                            .x
                            .max(each.origin.x + UNIT_LEAST * crate::look::size::SMALL),
                        each.rect.max.y,
                    ),
                )
            });
        let boxes: Vec<Rect> = parts.iter().map(|(_, rect)| *rect).chain(units).collect();
        let words = drawn
            .iter()
            .find(|each| {
                each.text.as_deref() == Some(row.label.as_str())
                    && (each.origin.y - row.words.min.y).abs() <= 1.0
            })
            .map_or_else(
                || panic!("the name {:?} painted", row.label),
                |each| each.origin.x,
            );
        rows.push(Measured {
            name: row.label.clone(),
            made: parts
                .iter()
                .map(|(made, _)| *made)
                .collect::<Vec<_>>()
                .join(" "),
            under: parts
                .iter()
                .map(|(_, rect)| rect.min.y)
                .fold(f32::INFINITY, f32::min)
                >= row.words.max.y - SAME,
            right: row.right,
            words,
            from: boxes
                .iter()
                .map(|rect| rect.min.x)
                .fold(f32::INFINITY, f32::min),
            to: boxes
                .iter()
                .map(|rect| rect.max.x)
                .fold(f32::NEG_INFINITY, f32::max),
        });
    }
    rows
}

/// The rows beside their words whose control does not end where the row
/// does.
fn short_of_the_edge(rows: &[Measured]) -> Vec<String> {
    rows.iter()
        .filter(|row| !row.under && (row.right - row.to).abs() > SAME)
        .map(|row| {
            format!(
                "{}: ends at {:.1}, the row at {:.1}",
                row.name, row.to, row.right
            )
        })
        .collect()
}

/// The rows under their words whose control does not begin where the words
/// do.
fn off_the_words(rows: &[Measured]) -> Vec<String> {
    rows.iter()
        .filter(|row| row.under && (row.from - row.words).abs() > SAME)
        .map(|row| {
            format!(
                "{}: begins at {:.1}, the words at {:.1}",
                row.name, row.from, row.words
            )
        })
        .collect()
}

/// The rows with a list whose control is not as wide as a list is
/// (`not_a_list_wide`).
fn not_a_list_wide(rows: &[Measured]) -> Vec<String> {
    rows.iter()
        .filter(|row| row.made.split(' ').any(|part| part == "list"))
        .filter(|row| (row.to - row.from - LIST).abs() > SAME)
        .map(|row| format!("{}: {:.1} wide", row.name, row.to - row.from))
        .collect()
}

/// The rows each page draws, each with what its control is made of: the
/// settings page in a window without the right to manage and with nothing
/// set, and the service's page.
const SETTINGS_ROWS: [&str; 14] = [
    "Thema: button button button",
    "Sprache: list",
    "Zoom: list",
    "Temperatur in: button button",
    "Mit Windows starten: field",
    "Schwellen: button button",
    "Bei einem Notfall oder einem dringenden Alarm: field",
    "Wenn der Dienst nicht erreichbar ist: field",
    "Export: button",
    "Import: button",
    "Frühere Stände wiederherstellen: button",
    "Bericht erzeugen: button",
    "Ausführlicher Bericht: button",
    "Diagnosepaket erstellen: button",
];

const SERVICE_ROWS: [&str; 3] = [
    "Starttyp: list",
    "Protokollstufe: list button",
    "Windows-Ereignisprotokoll: list button",
];

/// The window on a page at a width, tall enough for every row, its
/// questions answered.
fn opened(at: &str, scenario: Scenario, width: f32) -> Window {
    let mut window = Opening::default()
        .address(Address {
            scenario,
            ..Address::PLAIN
        })
        .seconds(if scenario == Scenario::Offline { 8 } else { 5 })
        .page(at)
        .size(width, TALL)
        .open();
    let _ = window.answer_from_mock();
    window.run(2);
    window
}

/// "<page>: every control ends at the row's right edge, beside the words" and
/// "... begins where the words do, under them", at one size, the window made
/// that size as a person drags it: every row of the page and none that nobody
/// looked at, each standing the way `under` says, and each by its rule.
fn rows_stand(window: &mut Window, at: &str, scenario: Scenario, width: f32, under: bool) {
    window.resize(width, TALL);
    let rows = rows_of(window);
    let named = format!("{at} ({scenario:?}) at {width}");
    let expected: &[&str] = if at == "settings" {
        &SETTINGS_ROWS
    } else {
        &SERVICE_ROWS
    };
    let made: Vec<String> = rows
        .iter()
        .map(|row| format!("{}: {}", row.name, row.made))
        .collect();
    assert_eq!(made, expected, "{named}");
    let stacked: Vec<&str> = rows
        .iter()
        .filter(|row| row.under != under)
        .map(|row| row.name.as_str())
        .collect();
    assert_eq!(stacked, Vec::<&str>::new(), "{named}: rows not {under}");
    assert_eq!(short_of_the_edge(&rows), Vec::<String>::new(), "{named}");
    assert_eq!(off_the_words(&rows), Vec::<String>::new(), "{named}");
    assert_eq!(not_a_list_wide(&rows), Vec::<String>::new(), "{named}");
}

/// The sizes asked, each with whether the settings page's rows
/// and the service's stand under their words at it.
const SIZES: [(f32, bool, bool); 5] = [
    (1240.0, false, true),
    (1600.0, false, true),
    (1850.0, false, false),
    (800.0, false, false),
    (760.0, true, true),
];

#[test]
fn the_settings_page_s_rows_stand_by_their_rule_at_every_size() {
    let mut window = opened("settings", Scenario::Normal, SIZES[0].0);
    for (width, settings, _) in SIZES {
        rows_stand(&mut window, "settings", Scenario::Normal, width, settings);
    }
}

#[test]
fn the_settings_page_s_rows_without_the_service_stand_by_their_rule_at_every_size() {
    // Every command of the page refused, each with its reason under its
    // button: a column as wide as that sentence and not as the button.
    let mut window = opened("settings", Scenario::Offline, SIZES[0].0);
    for (width, settings, _) in SIZES {
        rows_stand(&mut window, "settings", Scenario::Offline, width, settings);
    }
}

#[test]
fn the_service_s_page_s_rows_stand_by_their_rule_at_every_size() {
    let mut window = opened("system/service", Scenario::Normal, SIZES[0].0);
    for (width, _, service) in SIZES {
        rows_stand(
            &mut window,
            "system/service",
            Scenario::Normal,
            width,
            service,
        );
    }
}

#[test]
fn the_service_s_page_s_rows_without_the_service_stand_by_their_rule_at_every_size() {
    // Both lists of "Logs" refused.
    let mut window = opened("system/service", Scenario::Offline, SIZES[0].0);
    for (width, _, service) in SIZES {
        rows_stand(
            &mut window,
            "system/service",
            Scenario::Offline,
            width,
            service,
        );
    }
}

/// A row of buttons wider than its column wraps inside it and stays in its
/// row. No row is that wide, so the theme's three buttons are laid out in
/// 120 points as `choice::placed` lays every row of buttons out: more than
/// one line, and no button outside the 120.
#[test]
fn a_row_of_buttons_wider_than_its_column_wraps_inside_it() {
    let window = opened("settings", Scenario::Normal, 1240.0);
    let painter = egui::Painter::new(
        window.ctx().clone(),
        egui::LayerId::background(),
        Rect::EVERYTHING,
    );
    let themes = ["System", "Hell", "Dunkel"].map(str::to_owned);
    let (_, whole) =
        crate::components::choice::placed(&painter, pos2(0.0, 0.0), f32::INFINITY, &themes);
    assert!(whole.width() > 120.0, "{whole:?}");
    let at = pos2(500.0, 100.0);
    let (boxes, group) = crate::components::choice::placed(&painter, at, 120.0, &themes);
    assert_eq!(boxes.len(), 3);
    let mut lines: Vec<f32> = boxes.iter().map(|rect| rect.min.y.round()).collect();
    lines.dedup();
    assert!(lines.len() > 1, "{boxes:?}");
    assert!(group.width() <= 120.0 + SAME, "{group:?}");
    for rect in &boxes {
        assert!(rect.min.x >= at.x - SAME && rect.max.x <= at.x + 120.0 + SAME);
    }
}

/// The cards of the settings page, by their headings, in the order they
/// are read. The programs that deliver sensors of their own (ADR-0214) are
/// a card of the left column as well, under the approved accounts.
const CARDS: [&str; 7] = [
    "Fenster",
    "Notfallregel",
    "Freigegebene Konten",
    "Programme mit eigenen Sensoren",
    "Benachrichtigungen",
    "Konfiguration sichern",
    "Hardware-Bericht",
];

/// How many of them stand in the left column.
const LEFT: usize = 4;

/// The settings page's cards, by their regions, in the order read.
fn cards_of(window: &Window) -> Vec<(String, Rect)> {
    window
        .under(Role::Main, "")
        .into_iter()
        .filter(|each| each.role == Role::Region && CARDS.contains(&each.name.as_str()))
        .map(|each| (each.name, each.rect))
        .collect()
}

/// The page's own box: from the left edge of its first card to the right
/// edge of the rightmost.
fn page_of(cards: &[(String, Rect)]) -> (f32, f32) {
    cards.iter().fold(
        (f32::INFINITY, f32::NEG_INFINITY),
        |(left, right), (_, rect)| (left.min(rect.min.x), right.max(rect.max.x)),
    )
}

/// The cards in the left half and those in the right, each from the top
/// down.
fn columns_of(cards: &[(String, Rect)]) -> (Vec<String>, Vec<String>) {
    let (left, right) = page_of(cards);
    let middle = f32::midpoint(left, right);
    let down = |pick: &dyn Fn(&Rect) -> bool| {
        let mut picked: Vec<&(String, Rect)> =
            cards.iter().filter(|(_, rect)| pick(rect)).collect();
        picked.sort_by(|a, b| a.1.min.y.total_cmp(&b.1.min.y));
        picked
            .into_iter()
            .map(|(name, _)| name.clone())
            .collect::<Vec<_>>()
    };
    (
        down(&|rect| rect.max.x <= middle),
        down(&|rect| rect.min.x >= middle),
    )
}

#[test]
fn the_settings_page_s_two_columns_begin_at_1384_points_of_page() {
    // `TWO_COLUMNS` in `pages/settings.rs`, the sum of: a row's
    // 656 - the words' 24 em, the gap and the column -, its padding of 28,
    // the card's border of 2, twice, and the gap of 12.
    assert!((crate::pages::settings::TWO_COLUMNS - 1384.0).abs() < 0.01);
}

/// "the settings stand in one column a pixel below 1384 px of the page, and
/// in two from there": at 1646 points the page is 1383, every card as wide as
/// it, one under the other; at 1647 it is 1384, two columns of 686 with the
/// gap of 12 between them, both beginning at one height, and every row beside
/// its words, six on the left and eight on the right.
#[test]
fn the_settings_stand_in_one_column_a_point_below_1384_of_page_and_in_two_from_there() {
    let mut window = opened("settings", Scenario::Normal, 1646.0);
    let one = cards_of(&window);
    let order: Vec<&str> = one.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(order, CARDS);
    let (left, right) = page_of(&one);
    assert!((right - left - 1383.0).abs() <= SAME, "{left} to {right}");
    for (name, rect) in &one {
        assert!((rect.width() - 1383.0).abs() <= SAME, "{name} {rect:?}");
        assert!((rect.min.x - left).abs() <= SAME, "{name} {rect:?}");
    }
    assert!(one.windows(2).all(|pair| pair[0].1.max.y < pair[1].1.min.y));
    let rows = rows_of(&window);
    assert!(rows.iter().all(|row| !row.under), "{rows:#?}");
    assert_eq!(short_of_the_edge(&rows), Vec::<String>::new());

    window.resize(1647.0, TALL);
    let two = cards_of(&window);
    let (left, right) = page_of(&two);
    assert!((right - left - 1384.0).abs() <= SAME, "{left} to {right}");
    let (on_the_left, on_the_right) = columns_of(&two);
    assert_eq!(on_the_left, CARDS[..LEFT]);
    assert_eq!(on_the_right, CARDS[LEFT..]);
    for (name, rect) in &two {
        assert!((rect.width() - 686.0).abs() <= SAME, "{name} {rect:?}");
    }
    let first = two[0].1;
    let second = two[LEFT].1;
    assert!((first.min.x - left).abs() <= SAME);
    assert!((second.max.x - right).abs() <= SAME);
    assert!((second.min.x - first.max.x - 12.0).abs() <= SAME);
    assert!((second.min.y - first.min.y).abs() <= SAME);
    let rows = rows_of(&window);
    let made: Vec<String> = rows
        .iter()
        .map(|row| format!("{}: {}", row.name, row.made))
        .collect();
    assert_eq!(made, SETTINGS_ROWS);
    assert!(rows.iter().all(|row| !row.under), "{rows:#?}");
    assert_eq!(short_of_the_edge(&rows), Vec::<String>::new());
    assert_eq!(not_a_list_wide(&rows), Vec::<String>::new());
    let middle = f32::midpoint(left, right);
    assert_eq!(rows.iter().filter(|row| row.right <= middle).count(), 6);
    assert_eq!(rows.iter().filter(|row| row.right > middle).count(), 8);
}

/// The stops that come, in the order read, before one that stands further up
/// or further left: read by columns, and within a half from the top down; two
/// stops on one line from left to right.
fn against_the_reading(window: &Window, cards: &[(String, Rect)]) -> (usize, Vec<String>) {
    let (left, right) = page_of(cards);
    let middle = f32::midpoint(left, right);
    let within = |rect: Rect| cards.iter().any(|(_, card)| card.contains(rect.center()));
    let stops: Vec<(String, Rect)> = window
        .under(Role::Main, "")
        .into_iter()
        .filter(|each| element(each.role).is_some() && within(each.rect))
        .map(|each| (each.name, each.rect))
        .collect();
    let place = |rect: Rect| {
        (
            u8::from(rect.min.x >= middle),
            rect.min.y.round(),
            rect.min.x.round(),
        )
    };
    let wrong = stops
        .windows(2)
        .filter_map(|pair| {
            let (was, now) = (place(pair[0].1), place(pair[1].1));
            let ordered = if was.0 == now.0 {
                if (was.1 - now.1).abs() <= 12.0 {
                    was.2 <= now.2
                } else {
                    was.1 < now.1
                }
            } else {
                was.0 < now.0
            };
            (!ordered).then(|| format!("{:?} comes after {:?}", pair[1].0, pair[0].0))
        })
        .collect();
    (stops.len(), wrong)
}

/// "wide, the settings stand in two columns of <card> px and are read left
/// column first", at one size: the columns, every card `card` wide, the order
/// read the order seen, the line that says where the service's settings went
/// in the right column between the notifications and the backup, and every
/// row `row` from its words to its edge, beside them.
fn wide(width: f32, page: f32, card: f32, row: f32) {
    let window = opened("settings", Scenario::Normal, width);
    let cards = cards_of(&window);
    let (left, right) = page_of(&cards);
    assert!((right - left - page).abs() <= SAME, "{left} to {right}");
    let (on_the_left, on_the_right) = columns_of(&cards);
    assert_eq!(on_the_left, CARDS[..LEFT]);
    assert_eq!(on_the_right, CARDS[LEFT..]);
    let order: Vec<&str> = cards.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(order, CARDS);
    for (name, rect) in &cards {
        assert!((rect.width() - card).abs() <= SAME, "{name} {rect:?}");
    }
    let (stops, wrong) = against_the_reading(&window, &cards);
    assert!(stops >= 13, "{stops} stops");
    assert_eq!(wrong, Vec::<String>::new());
    // The line, its words and its button: in the right column, from its
    // left edge and not past its right one, under the notifications and
    // over the backup. Its box is its words' and its button's; the
    // paragraph's box, as wide as the column, is no box here.
    let notifications = cards[LEFT].1;
    let backup = cards[LEFT + 1].1;
    let moved = window.find(
        Role::Label,
        "Protokollstufe, Windows-Ereignisprotokoll und das Beenden des Dienstes stehen jetzt unter System › Dienst.",
    );
    let button = window
        .under(Role::Main, "")
        .into_iter()
        .find(|each| {
            each.role == Role::Button
                && each.name == "Dienst"
                && (each.rect.center().y - moved.rect.center().y).abs() < 10.0
        })
        .unwrap_or_else(|| panic!("the line's button"));
    assert!((moved.rect.min.x - notifications.min.x).abs() <= SAME);
    assert!(button.rect.max.x <= notifications.max.x + SAME);
    assert!(moved.rect.min.y >= notifications.max.y);
    assert!(button.rect.max.y <= backup.min.y);
    let rows = rows_of(&window);
    assert!(rows.iter().all(|each| !each.under), "{rows:#?}");
    assert_eq!(short_of_the_edge(&rows), Vec::<String>::new());
    assert_eq!(not_a_list_wide(&rows), Vec::<String>::new());
    for each in &rows {
        assert!(
            (each.right - each.words - row).abs() < 0.5,
            "{}: {:.2}",
            each.name,
            each.right - each.words
        );
    }
}

#[test]
fn wide_the_settings_stand_in_two_columns_of_787_5_and_are_read_left_column_first_at_1850() {
    wide(1850.0, 1587.0, 787.5, 757.5);
}

#[test]
fn wide_the_settings_stand_in_two_columns_of_794_and_are_read_left_column_first_at_3440() {
    wide(3440.0, 1600.0, 794.0, 764.0);
}

/// "the card stands in the page's layout at <size>, with own values chosen":
/// in a window with the right to manage (`--mock-rights=manage`), "Eigene
/// Werte" chosen; nothing scrolls sideways, the card's four rows by the
/// page's rule for them - each inside its row -, the card under the window's
/// card and as wide, the notifications to the right of both in two columns
/// and under them in one, and the button that stores at the right edge beside
/// the rows' controls, at the left one where they stand under their words.
fn the_rule_s_card_stands(window: &mut Window, width: f32, columns: usize, under: bool) {
    window.resize(width, TALL);
    let window = &*window;
    let named = format!("at {width}");
    assert_eq!(sideways(window), Vec::<String>::new(), "{named}");
    let cards = cards_of(window);
    let order: Vec<&str> = cards.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(order, CARDS, "{named}");
    let (own, rule, notices) = (cards[0].1, cards[1].1, cards[LEFT].1);
    assert!((rule.min.x - own.min.x).abs() <= SAME, "{named}");
    assert!((rule.max.x - own.max.x).abs() <= SAME, "{named}");
    assert!(rule.min.y > own.max.y, "{named}");
    if columns == 2 {
        assert!((notices.min.y - own.min.y).abs() <= SAME, "{named}");
        assert!(notices.min.x > own.max.x, "{named}");
    } else {
        assert!(notices.min.y > rule.max.y, "{named}");
        assert!((notices.min.x - own.min.x).abs() <= SAME, "{named}");
    }
    let rows: Vec<Measured> = rows_of(window)
        .into_iter()
        .filter(|row| rule.contains(pos2(row.words, rule.center().y)) && row.right < rule.max.x)
        .filter(|row| {
            ["Schwellen", "Eintritt", "Austritt", "Haltezeit"].contains(&row.name.as_str())
        })
        .collect();
    let order: Vec<&str> = rows.iter().map(|row| row.name.as_str()).collect();
    assert_eq!(
        order,
        ["Schwellen", "Eintritt", "Austritt", "Haltezeit"],
        "{named}"
    );
    for row in &rows {
        assert_eq!(row.under, under, "{named}: {row:?}");
        if under {
            assert!((row.from - row.words).abs() <= SAME, "{named}: {row:?}");
        } else {
            assert!((row.right - row.to).abs() <= SAME, "{named}: {row:?}");
        }
        assert!(row.to <= row.right + SAME, "{named}: {row:?}");
    }
    // The foot's content box: the card's, less its border and its padding.
    let save = window
        .under(Role::Region, "Notfallregel")
        .into_iter()
        .find(|each| each.role == Role::Button && each.name == "Speichern")
        .unwrap_or_else(|| panic!("{named}: the button that stores"));
    let (inside_left, inside_right) = (rule.min.x + 1.0 + 14.0, rule.max.x - 1.0 - 14.0);
    if under {
        assert!(
            (save.rect.min.x - inside_left).abs() <= SAME,
            "{named}: {save:?}"
        );
    } else {
        assert!(
            (save.rect.max.x - inside_right).abs() <= SAME,
            "{named}: {save:?}"
        );
    }
}

#[test]
fn the_rule_s_card_stands_in_the_page_s_layout_with_own_values_chosen_at_every_size() {
    let mut window = Opening::default()
        .address(Address {
            rights: RightsWord::Manage,
            ..Address::PLAIN
        })
        .page("settings")
        .size(1240.0, TALL)
        .open();
    let _ = window.answer_from_mock();
    window.press(Role::RadioButton, "Eigene Werte");
    let _ = window.answer_from_mock();
    window.run(2);
    for (width, columns, under) in [
        (1240.0, 1, false),
        (1600.0, 1, false),
        (1850.0, 2, false),
        (800.0, 1, false),
        (760.0, 1, true),
    ] {
        the_rule_s_card_stands(&mut window, width, columns, under);
    }
}
