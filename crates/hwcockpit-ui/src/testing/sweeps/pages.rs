// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The boxes of single pages: the connection panel's button and failure
//! inside it, the service's page and its cards, the driver's button in its
//! warning's row, the memory's modules in their column, the quiet state's
//! name at the narrowest window, and the info page and its list of builds.
//!
//! A card is the region a screen reader is told of by its heading, or - where
//! a page tells none, the connection panel and the overview's band - the
//! smallest ground of `bg_panel` under what is asked. A page that reaches
//! below the window is opened taller, at the width asked: egui lays a page
//! out from its width alone, and a card scrolled out of the window is no node
//! in the tree a screen reader is given.

use std::time::Instant;

use egui::Rect;
use egui::accesskit::Role;

use super::super::{Opening, Widget, Window};
use super::{CARD_PAD, SNAPPED, grounds, narrow_text, sideways};
use crate::bridge::FailureCode;
use crate::mock::address::{Address, CliWord, DriverWord, Scenario, ServiceWord, StartWord};

/// How far two edges may be apart and still be one edge.
const SAME: f32 = 0.5;

/// How tall the window is opened where a page reaches below its start size.
const TALL: f32 = 3200.0;

/// The box of the region a screen reader is told of by this name.
fn region(window: &Window, name: &str) -> Rect {
    window.find(Role::Region, name).rect
}

/// The smallest ground of `bg_panel` under a box's middle.
fn ground_under(window: &Window, rect: Rect) -> Rect {
    grounds(window, false)
        .into_iter()
        .filter(|ground| ground.contains(rect.center()))
        .min_by(|a, b| a.area().total_cmp(&b.area()))
        .unwrap_or_else(|| panic!("a card under {rect:?}"))
}

/// Whether `inner` lies within `outer`, to half a point.
fn within(inner: Rect, outer: Rect) -> bool {
    outer.expand(SAME).contains_rect(inner)
}

/// The window on a page, opened at the size the window opens in and made
/// `width` wide then; `height` tall.
fn opened(at: &str, address: Address, seconds: u64, width: f32, height: f32) -> Window {
    let mut window = Opening::default()
        .address(address)
        .seconds(seconds)
        .page(at)
        .size(1240.0, height)
        .open();
    let _ = window.answer_from_mock();
    window.resize(width, height);
    let _ = window.answer_from_mock();
    window.run(2);
    window
}

// The connection panel

/// The panel's button: the one the sentence about Windows
/// describes.
fn start_button(window: &Window) -> Widget {
    window
        .find_all(Role::Button)
        .into_iter()
        .find(|button| {
            button.description.as_deref().is_some_and(|said| {
                said.starts_with("Windows fragt dafür nach Administratorrechten.")
            })
        })
        .unwrap_or_else(|| panic!("the panel's button"))
}

/// The window ten seconds in, its service gone, the made-up Windows
/// answering a start as `start` says.
fn without_service(start: StartWord, width: f32) -> Window {
    opened(
        "overview",
        Address {
            scenario: Scenario::Offline,
            start,
            ..Address::PLAIN
        },
        10,
        width,
        760.0,
    )
}

/// "the button stands in the panel and nothing scrolls sideways" at 1240 and
/// 760: the button, the ways by hand under it, and the button inside the
/// panel.
#[test]
fn the_button_stands_in_the_panel_and_nothing_scrolls_sideways() {
    for width in [1240.0, 760.0] {
        let window = without_service(StartWord::Ok, width);
        let button = start_button(&window);
        assert_eq!(button.name, "Dienst starten", "{width}");
        assert!(!button.disabled, "{width}");
        assert!(
            window
                .texts()
                .iter()
                .any(|text| text.starts_with("Oder von Hand: Windows-Dienste › HardwareCockpit")),
            "{width}"
        );
        assert!(window.try_find(Role::Button, "Befehl kopieren").is_some());
        let panel = ground_under(&window, button.rect);
        assert!(
            within(button.rect, panel),
            "{width}: {button:?} in {panel:?}"
        );
        assert_eq!(sideways(&window), Vec::<String>::new(), "{width}");
    }
}

/// "a failure that takes three lines stays inside the panel" at 1240 and 760:
/// the longest sentence the panel says, inside it.
#[test]
fn a_failure_that_takes_three_lines_stays_inside_the_panel() {
    for width in [1240.0, 760.0] {
        let mut window = without_service(StartWord::Failed, width);
        let at = start_button(&window).rect.center();
        window.press_at(at);
        window.answer_start(Err(FailureCode::ElevatedFailed), Instant::now());
        let said = window
            .find_all(Role::Status)
            .into_iter()
            .find(|status| {
                status
                    .name
                    .starts_with("Der Dienst ließ sich nicht starten.")
            })
            .unwrap_or_else(|| panic!("{width}: the failure"));
        let panel = ground_under(&window, start_button(&window).rect);
        assert!(within(said.rect, panel), "{width}: {said:?} in {panel:?}");
        assert_eq!(sideways(&window), Vec::<String>::new(), "{width}");
    }
}

// The service's page

/// The service page's four cards, in the order decided.
const SERVICE_CARDS: [&str; 4] = ["Betrieb", "Regelung", "Logs", "Zuletzt"];

/// "the page fits the window and lays its cards out" at 1240 by 760 and 760
/// by 520: the band over the four cards, as wide as the page, the sentence
/// about Windows asking under them; at 1240 two side by side twice, at 760
/// one under the other.
#[test]
fn the_service_s_page_fits_the_window_and_lays_its_cards_out() {
    for width in [1240.0, 760.0] {
        let named = format!("at {width}");
        let window = opened("system/service", Address::PLAIN, 5, width, TALL);
        assert_eq!(sideways(&window), Vec::<String>::new(), "{named}");
        let band = region(&window, "So steht der Dienst");
        let cards: Vec<Rect> = SERVICE_CARDS
            .iter()
            .map(|name| region(&window, name))
            .collect();
        let [operation, regulation, logging, recent] = cards[..] else {
            panic!("{named}: four cards");
        };
        // The page is the band's width: the band is as wide as it.
        for card in &cards {
            assert!(card.min.y >= band.max.y, "{named}: {card:?}");
            assert!(card.min.x >= band.min.x - SAME && card.max.x <= band.max.x + SAME);
        }
        let elevation = window
            .drawn()
            .into_iter()
            .find(|each| {
                each.text
                    .as_deref()
                    .is_some_and(|text| text.starts_with("Starten, Beenden, Neustart, Starttyp"))
            })
            .unwrap_or_else(|| panic!("{named}: the sentence about Windows asking"));
        let bottom = cards.iter().map(|card| card.max.y).fold(0.0, f32::max);
        assert!(elevation.rect.min.y >= bottom, "{named}: {elevation:?}");
        if width > 1000.0 {
            assert!(regulation.min.x > operation.max.x, "{named}");
            assert!(
                (regulation.min.y - operation.min.y).abs() <= SAME,
                "{named}"
            );
            assert!(
                (regulation.max.y - operation.max.y).abs() <= SAME,
                "{named}"
            );
            assert!(
                (regulation.width() - operation.width()).abs() <= SAME,
                "{named}"
            );
            assert!((logging.min.x - operation.min.x).abs() <= SAME, "{named}");
            assert!((recent.min.x - regulation.min.x).abs() <= SAME, "{named}");
            assert!(logging.min.y > operation.max.y, "{named}");
            assert!((recent.min.y - logging.min.y).abs() <= SAME, "{named}");
            assert!((recent.max.y - logging.max.y).abs() <= SAME, "{named}");
            assert!(
                band.width() < 1000.0 && band.width() >= 760.0,
                "{named}: {band:?}"
            );
        } else {
            for card in &cards {
                assert!((card.min.x - band.min.x).abs() <= SAME, "{named}: {card:?}");
                assert!((card.max.x - band.max.x).abs() <= SAME, "{named}: {card:?}");
            }
            assert!(regulation.min.y > operation.max.y, "{named}");
            assert!(logging.min.y > regulation.max.y, "{named}");
            assert!(recent.min.y > logging.max.y, "{named}");
            assert!(band.width() < 760.0, "{named}: {band:?}");
        }
    }
}

/// "the two columns come from the page's own width": at 900 the side bar is
/// folded by the width, the page some 810 points, and that is two columns
/// (`TWO_COLUMNS` in `pages/service.rs`).
#[test]
fn the_service_s_two_columns_come_from_the_page_s_own_width() {
    let window = opened("system/service", Address::PLAIN, 5, 900.0, TALL);
    let band = region(&window, "So steht der Dienst");
    let operation = region(&window, "Betrieb");
    let regulation = region(&window, "Regelung");
    assert!(band.width() >= 760.0, "{band:?}");
    assert!((regulation.min.y - operation.min.y).abs() <= SAME);
    assert!(regulation.min.x > operation.max.x);
    assert_eq!(sideways(&window), Vec::<String>::new());
}

/// The two pages' thresholds the cases above stand on either side of: two
/// columns from 760 points of page (`TWO_COLUMNS` in `pages/service.rs`
/// and `pages/info.rs`) - 977 at 1240, 657 at 760 by 520, 797 at 900 with
/// the side bar folded.
#[test]
fn the_service_and_info_pages_go_two_columns_from_760_points_of_page() {
    assert!((crate::pages::service::TWO_COLUMNS - 760.0).abs() < f32::EPSILON);
    assert!((crate::pages::info::TWO_COLUMNS - 760.0).abs() < f32::EPSILON);
}

/// "the side bar shows every entry at the size the window opens in, the
/// last by scrolling": on the service's page at 1240 by 760 the fifteen
/// entries, each at least 24 points high (WCAG 2.2, 2.5.8).
///
/// **Fourteen of them fit and the fifteenth does not** - the wireless page
/// of ADR-0278 is the one that filled the bar, and measured on 2026-11-22
/// the last entry then ended at 704.6 where the fold button begins at
/// 695.0. The bar scrolls for it, as it has since there were enough
/// entries to need it (`the_button_stays_at_the_foot_when_the_entries_do
/// _not_fit` in `shell/sidebar.rs`), and the button keeps its place. The
/// same machine with a battery and the processor's graphics beside the
/// card has sixteen and scrolled for the last two before this page
/// existed, which is why the bar scrolls at all.
#[test]
fn the_side_bar_shows_every_entry_at_the_size_the_window_opens_in_the_last_by_scrolling() {
    let window = opened("system/service", Address::PLAIN, 5, 1240.0, 760.0);
    let links: Vec<Widget> = window
        .under(Role::Navigation, "Hauptnavigation")
        .into_iter()
        .filter(|each| each.role == Role::Link)
        .collect();
    assert_eq!(links.len(), 15, "{links:#?}");
    let foot = window
        .find_all(Role::Button)
        .into_iter()
        .find(|button| button.name.starts_with("Seitenleiste einklappen"))
        .unwrap_or_else(|| panic!("the fold button"))
        .rect;
    for link in &links {
        assert!(link.rect.height() >= 24.0, "{link:?}");
    }
    // The fourteenth ends above the button; the fifteenth does not, and is
    // reached by scrolling, which leaves the button where it stands.
    let before_last = links[links.len() - 2].rect;
    assert!(before_last.max.y <= foot.min.y + SAME, "{before_last:?}");
    let last = links[links.len() - 1].clone();
    assert!(last.rect.max.y > foot.min.y, "{last:?} over {foot:?}");

    let mut window = window;
    let side = window.under(Role::Navigation, "Hauptnavigation")[0].rect;
    window.wheel(side.center(), egui::vec2(0.0, -2000.0));
    window.run(4);
    let end = window.find(Role::Link, &last.name).rect;
    let button = window
        .find_all(Role::Button)
        .into_iter()
        .find(|button| button.name.starts_with("Seitenleiste einklappen"))
        .unwrap_or_else(|| panic!("the fold button"))
        .rect;
    assert_eq!(button, foot, "the button does not scroll with them");
    assert!(end.max.y <= button.min.y + SAME, "{end:?} over {button:?}");
}

// The driver's button

/// "the button stands in the warning's row and nothing scrolls sideways" at
/// 1240 and 760 under `--mock-driver=outdated`: the warning with its
/// versions, the button and what Windows will do; the button from where its
/// warning begins and inside the band's part it stands in, which paints a
/// ground of its own. The row's own box (`li`) is no box here.
#[test]
fn the_button_stands_in_the_warning_s_row_and_nothing_scrolls_sideways() {
    for width in [1240.0, 760.0] {
        let window = opened(
            "overview",
            Address {
                driver: DriverWord::Outdated,
                ..Address::PLAIN
            },
            5,
            width,
            TALL,
        );
        let drawn = window.drawn();
        let text = |starts: &str| {
            drawn
                .iter()
                .find(|each| {
                    each.text
                        .as_deref()
                        .is_some_and(|text| text.starts_with(starts))
                })
                .unwrap_or_else(|| panic!("{width}: {starts:?} painted"))
                .rect
        };
        let warning = text("Der Kerneltreiber ist zu alt");
        let _ = text("Installiert ist 2.1.0.0, genutzt wird ab 2.2.0.0.");
        let _ = text("Windows fragt dafür nach Administratorrechten.");
        let button = window.find(Role::Button, "Treiber erneuern").rect;
        // The part the warning stands in paints a ground of its own.
        let part = ground_under(&window, warning);
        assert!(button.min.x >= warning.min.x - SAME, "{width}: {button:?}");
        assert!(within(button, part), "{width}: {button:?} in {part:?}");
        assert_eq!(sideways(&window), Vec::<String>::new(), "{width}");
    }
}

// The memory's modules

/// "the mock's sticks in one line and its empty sockets in another" at 1240
/// and 760: under "Bestückung" the sticks' line - count, kind, standard,
/// speed and part number - and the empty sockets', inside the card's left
/// column, which is the whole card below 1000 points of page
/// (`pages/memory.rs`), under the promise's bar.
#[test]
fn the_sticks_in_one_line_and_the_empty_sockets_in_another() {
    for width in [1240.0, 760.0] {
        let window = opened("hardware/memory", Address::PLAIN, 5, width, TALL);
        let told = window.under(Role::Main, "");
        let head = told
            .iter()
            .find(|each| each.name == "BESTÜCKUNG")
            .unwrap_or_else(|| panic!("{width}: the block's head"))
            .rect;
        // The count, the tip's trigger, named by itself alone; the rest of
        // its line after it.
        let sticks = told
            .iter()
            .find(|each| each.role == Role::Button && each.name == "2 × 8 GiB")
            .unwrap_or_else(|| panic!("{width}: the sticks' line"));
        let rest = told
            .iter()
            .find(|each| {
                each.role == Role::Label
                    && each.name.starts_with(" · DIMM-Modul")
                    && (each.rect.center().y - sticks.rect.center().y).abs() < 4.0
            })
            .unwrap_or_else(|| panic!("{width}: the sticks' line goes on"));
        for part in ["DDR3", "1600 MT/s", "Kingston KHX1600C10D3/8G"] {
            assert!(rest.name.contains(part), "{width}: {part} in {rest:?}");
        }
        let empty = window.find(Role::Button, "2 Steckplätze frei").rect;
        assert!(empty.min.y >= sticks.rect.max.y - SAME, "{width}");
        let card = ground_under(&window, head);
        let column = Rect::from_min_max(
            egui::pos2(card.min.x + CARD_PAD, card.min.y),
            egui::pos2(card.max.x - CARD_PAD, card.max.y),
        );
        for line in [sticks.rect, rest.rect, empty] {
            assert!(
                line.min.x >= column.min.x - SAME && line.max.x <= column.max.x + SNAPPED,
                "{width}: {line:?} in {column:?}"
            );
        }
        let promise = told
            .iter()
            .filter(|each| each.name == "ZUGESICHERT" && each.rect.max.y < head.min.y)
            .map(|each| each.rect.max.y)
            .fold(0.0, f32::max);
        assert!(head.min.y >= promise, "{width}: {head:?} under {promise}");
        assert_eq!(sideways(&window), Vec::<String>::new(), "{width}");
    }
}

// The quiet state's name

/// "the quiet state's name stands whole in the head and in the service's row
/// at the narrowest window": under `--mock-scenario=throttling` at 760, the
/// processor page's tag painted whole and inside its card, nothing scrolling
/// sideways; and the service's card "Regelung" saying the state and that
/// there is nothing to move.
#[test]
fn the_quiet_state_s_name_stands_whole_at_the_narrowest_window() {
    let mut window = opened(
        "hardware/cpu",
        Address {
            scenario: Scenario::Throttling,
            ..Address::PLAIN
        },
        5,
        760.0,
        760.0,
    );
    let tag = window
        .drawn()
        .into_iter()
        .find(|each| each.text.as_deref() == Some("Prozessor an der Notfallschwelle"))
        .unwrap_or_else(|| panic!("the tag"));
    assert!(within(tag.rect, tag.clip), "cut off: {tag:?}");
    let card = ground_under(&window, tag.rect);
    assert!(within(tag.rect, card), "{tag:?} in {card:?}");
    assert_eq!(sideways(&window), Vec::<String>::new());
    window.press(Role::Link, "Dienst");
    let _ = window.answer_from_mock();
    window.resize(760.0, TALL);
    let regulation = region(&window, "Regelung");
    let said: String = window
        .drawn()
        .into_iter()
        .filter(|each| each.text.is_some() && regulation.contains(each.rect.center()))
        .filter_map(|each| each.text)
        .collect::<Vec<_>>()
        .join(" ");
    let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        said.contains(
            "bereit – Prozessor an der Notfallschwelle, auf diesem Rechner nichts zu bewegen"
        ),
        "{said}"
    );
    assert_eq!(sideways(&window), Vec::<String>::new());
}

// The info page

/// The info page's cards under the band.
const INFO_CARDS: [&str; 7] = [
    "Komponenten",
    "Verbindung zum Dienst",
    "Dateien",
    "Windows",
    "Was die Notfallregeln überwachen",
    "Was HardwareCockpit mit der Hardware tun kann",
    "Lizenzen",
];

/// The heads of the list of builds' columns, as painted (in capitals).
const HEADS: [&str; 6] = [
    "KOMPONENTE",
    "VERSION",
    "COMMIT",
    "STAND VOM",
    "ARBEITSSPEICHER",
    "ABGLEICH",
];

/// The width of the list from which it is a table (`TABLE_FROM`).
const TABLE_FROM: f32 = 730.0;

/// What is asked of the list of builds: whether its heads are drawn, where
/// its columns begin, its width, and what is cut off by its box or stands
/// outside it.
#[derive(Debug)]
struct Listed {
    heads: Vec<Rect>,
    width: f32,
    lines: usize,
    cut: Vec<String>,
    outside: Vec<String>,
}

fn listed(window: &Window) -> Listed {
    let card = region(window, "Komponenten");
    let inside = Rect::from_min_max(
        egui::pos2(card.min.x + CARD_PAD, card.min.y),
        egui::pos2(card.max.x - CARD_PAD, card.max.y),
    );
    let labels: Vec<Widget> = window
        .under(Role::Region, "Komponenten")
        .into_iter()
        .filter(|each| each.role == Role::Label)
        .collect();
    let heads = HEADS
        .iter()
        .filter_map(|head| {
            labels
                .iter()
                .find(|label| label.name == *head && label.rect.min.y < card.min.y + 70.0)
                .map(|label| label.rect)
        })
        .collect();
    let mut cut = Vec::new();
    for each in window.drawn() {
        if let Some(text) = each.text.as_deref()
            && card.contains(each.rect.center())
            && !within(each.rect, each.clip)
        {
            cut.push(text.to_owned());
        }
    }
    let outside = labels
        .iter()
        .filter(|label| !within(label.rect, inside.expand(SNAPPED - SAME)))
        .map(|label| label.name.clone())
        .collect();
    Listed {
        heads,
        width: inside.width(),
        lines: labels.len(),
        cut,
        outside,
    }
}

/// "the page fits the window and lays its cards out" at 1240 by 760 and 760
/// by 520: the band, the list, the pair, "Windows", what the emergency rules
/// watch (NF-014), the notice to be read again (ADR-0286) and the licences
/// in that order; the band, the list, "Windows", what the rules watch, the
/// notice and the licences as wide as the page,
/// the pair abreast at 1240 and one under the other at 760; the list a table
/// of six columns at 1240 and rows of name and value at 760, whole and inside
/// its card; the licences' sentence beside a post's facts at 1240 and under
/// them at 760.
#[test]
fn the_info_page_fits_the_window_and_lays_its_cards_out() {
    for width in [1240.0, 760.0] {
        let named = format!("at {width}");
        let window = opened("system/info", Address::PLAIN, 5, width, TALL);
        assert_eq!(sideways(&window), Vec::<String>::new(), "{named}");
        let headings: Vec<String> = window
            .under(Role::Main, "")
            .into_iter()
            .filter(|each| each.role == Role::Heading && each.level == Some(2))
            .map(|each| each.name)
            .collect();
        assert_eq!(headings, INFO_CARDS, "{named}");
        let band = region(&window, "HardwareCockpit");
        let [parts, link, places, windows, watched, notice, licences] =
            INFO_CARDS.map(|name| region(&window, name));
        let content = band;
        for wide in [parts, licences, windows, watched, notice] {
            assert!(
                (wide.min.x - content.min.x).abs() <= SAME,
                "{named}: {wide:?}"
            );
            assert!(
                (wide.max.x - content.max.x).abs() <= SAME,
                "{named}: {wide:?}"
            );
        }
        assert!(parts.min.y >= band.max.y, "{named}");
        assert!(link.min.y >= parts.max.y, "{named}");
        assert!(windows.min.y >= link.max.y.max(places.max.y), "{named}");
        assert!(watched.min.y >= windows.max.y, "{named}");
        assert!(notice.min.y >= watched.max.y, "{named}");
        assert!(licences.min.y >= notice.max.y, "{named}");
        let list = listed(&window);
        assert!(list.lines > 20, "{named}: {list:?}");
        assert_eq!(list.cut, Vec::<String>::new(), "{named}");
        assert_eq!(list.outside, Vec::<String>::new(), "{named}");
        let drawn = window.drawn();
        let painted = |said: &str| {
            drawn
                .iter()
                .find(|each| {
                    each.text
                        .as_deref()
                        .is_some_and(|text| text.starts_with(said))
                })
                .unwrap_or_else(|| panic!("{named}: {said:?}"))
                .rect
        };
        let kind = painted("mit HardwareCockpit ausgeliefert");
        let note = painted("Aus offiziellen Veröffentlichungen");
        if width > 1000.0 {
            assert!((link.min.x - content.min.x).abs() <= SAME, "{named}");
            assert!((places.max.x - content.max.x).abs() <= SAME, "{named}");
            assert!(places.min.x > link.max.x, "{named}");
            assert!((places.min.y - link.min.y).abs() <= SAME, "{named}");
            assert!((places.max.y - link.max.y).abs() <= SAME, "{named}");
            assert!((places.width() - link.width()).abs() <= SAME, "{named}");
            assert!(
                content.width() < 1000.0 && content.width() >= 760.0,
                "{named}"
            );
            assert_eq!(list.heads.len(), 6, "{named}: {list:?}");
            assert!(
                list.heads
                    .windows(2)
                    .all(|pair| pair[1].min.x >= pair[0].max.x)
            );
            let checked = parts.max.x - CARD_PAD - list.heads[5].min.x;
            assert!(checked >= 220.0, "{named}: the last column {checked}");
            assert!(list.width >= TABLE_FROM, "{named}: {list:?}");
            assert!(note.min.x > kind.max.x, "{named}");
            assert!((note.min.y - kind.min.y).abs() < 4.0, "{named}");
        } else {
            for card in [link, places] {
                assert!((card.min.x - content.min.x).abs() <= SAME, "{named}");
                assert!((card.max.x - content.max.x).abs() <= SAME, "{named}");
            }
            assert!(places.min.y > link.max.y, "{named}");
            assert!(content.width() < 760.0, "{named}");
            assert!(list.width < TABLE_FROM, "{named}: {list:?}");
            assert!(list.heads.is_empty(), "{named}: {list:?}");
            assert_eq!(caps_of(&window, "Dienst"), CAPS, "{named}");
            assert!(note.min.y >= kind.max.y, "{named}");
        }
    }
}

/// The heads a row carries in front of its values where the list is rows
/// of name and value.
const CAPS: [&str; 5] = [
    "VERSION",
    "COMMIT",
    "STAND VOM",
    "ARBEITSSPEICHER",
    "ABGLEICH",
];

/// The heads painted in front of a row's values, from its name to the next
/// row's.
fn caps_of(window: &Window, row: &str) -> Vec<String> {
    let labels: Vec<Widget> = window
        .under(Role::Region, "Komponenten")
        .into_iter()
        .filter(|each| each.role == Role::Label)
        .collect();
    let from = labels
        .iter()
        .position(|label| label.name == row)
        .unwrap_or_else(|| panic!("the row {row}"));
    let left = labels[from].rect.min.x;
    labels[from + 1..]
        .iter()
        .take_while(|label| {
            (label.rect.min.x - left).abs() > SAME || CAPS.contains(&label.name.as_str())
        })
        .filter(|label| CAPS.contains(&label.name.as_str()))
        .map(|label| label.name.clone())
        .collect()
}

/// "the two columns come from the page's own width": at 900 the side bar
/// folded by the width, the page some 810, the pair abreast (`TWO_COLUMNS` in
/// `pages/info.rs`).
#[test]
fn the_info_page_s_two_columns_come_from_the_page_s_own_width() {
    let window = opened("system/info", Address::PLAIN, 5, 900.0, TALL);
    let link = region(&window, "Verbindung zum Dienst");
    let places = region(&window, "Dateien");
    assert!(region(&window, "HardwareCockpit").width() >= 760.0);
    assert!((places.min.y - link.min.y).abs() <= SAME);
    assert!(places.min.x > link.max.x);
    assert_eq!(sideways(&window), Vec::<String>::new());
}

/// "narrower than the table needs, the list of builds is rows of name and
/// value", at 560: the list under 730, its heads not drawn, the service's
/// values each behind its head and under its name, nothing cut off or outside
/// the card.
#[test]
fn narrower_than_the_table_needs_the_list_of_builds_is_rows() {
    let window = opened("system/info", Address::PLAIN, 5, 560.0, TALL);
    let list = listed(&window);
    assert!(list.width < TABLE_FROM, "{list:?}");
    assert!(list.heads.is_empty(), "{list:?}");
    assert_eq!(caps_of(&window, "Dienst"), CAPS);
    let labels = window.under(Role::Region, "Komponenten");
    let name = labels
        .iter()
        .find(|label| label.name == "Dienst")
        .unwrap_or_else(|| panic!("the service's row"))
        .rect;
    let first = labels
        .iter()
        .find(|label| label.name == "0.1.0" && label.rect.min.y > name.min.y)
        .unwrap_or_else(|| panic!("the service's version"))
        .rect;
    assert!(first.min.y >= name.max.y, "{first:?} under {name:?}");
    assert!(
        labels.iter().any(|label| label.name == "abc1234"),
        "the commit"
    );
    assert_eq!(list.cut, Vec::<String>::new());
    assert_eq!(list.outside, Vec::<String>::new());
    assert_eq!(sideways(&window), Vec::<String>::new());
}

/// "no sentence on the page is held narrower than the card or cell it stands
/// in", under `--mock-service=older` and `--mock-cli=missing`: every
/// paragraph that wraps fills its room ([`narrow_text`]).
#[test]
fn no_sentence_on_the_info_page_is_held_narrower_than_its_room() {
    let window = opened(
        "system/info",
        Address {
            service: ServiceWord::Older,
            cli: CliWord::Missing,
            ..Address::PLAIN
        },
        5,
        1240.0,
        TALL,
    );
    let found = narrow_text(&window);
    assert!(found.wrapped > 3, "{found:?}");
    assert_eq!(found.narrow, Vec::<String>::new());
}

/// "what each program holds in memory stands in its row" at 1240 by 760 and
/// 760 by 520: a figure beside the window and the service - the two running
/// processes this window has; the words behind the dash of the command line
/// and the driver; nothing in the rows of no program; in the table the
/// figures ending on one edge and the words behind a dash beginning at the
/// column's head and fitting its column, in rows the figure beginning where
/// the row's other values do.
#[test]
fn what_each_program_holds_in_memory_stands_in_its_row() {
    for width in [1240.0, 760.0] {
        let named = format!("at {width}");
        let window = opened("system/info", Address::PLAIN, 5, width, TALL);
        let labels: Vec<Widget> = window
            .under(Role::Region, "Komponenten")
            .into_iter()
            .filter(|each| each.role == Role::Label)
            .collect();
        // A row's values: what is told after its name and before the next
        // name, or before the sentences under the list, which begin with
        // the one that says which figure the memory is.
        let after = |row: &str, pick: &dyn Fn(&Widget) -> bool| -> Option<Widget> {
            let from = labels.iter().position(|label| label.name == row)?;
            labels[from + 1..]
                .iter()
                .take_while(|label| {
                    !INFO_ROWS.contains(&label.name.as_str())
                        && !label
                            .name
                            .starts_with("Arbeitsspeicher ist, was ein Prozess")
                })
                .find(|label| pick(label))
                .cloned()
        };
        let amount = |label: &Widget| label.name.ends_with(" MiB");
        let amounts: Vec<Rect> = ["Fenster", "Dienst"]
            .iter()
            .map(|row| {
                after(row, &amount)
                    .unwrap_or_else(|| panic!("{named}: {row}'s figure"))
                    .rect
            })
            .collect();
        let cli = after("Kommandozeile", &|label| label.name.starts_with("– "))
            .unwrap_or_else(|| panic!("{named}: the command line's dash"));
        assert_eq!(cli.name, "– läuft nur bei Aufruf", "{named}");
        let driver = after("Treiber PawnIO", &|label| label.name.starts_with("– "))
            .unwrap_or_else(|| panic!("{named}: the driver's dash"));
        assert_eq!(driver.name, "– im Kernel", "{named}");
        for row in ["Protokollversion", "Modul IntelMSR", "Konfigurationsschema"] {
            assert!(
                after(row, &|label| amount(label) || label.name.contains('–')).is_none(),
                "{named}: {row}"
            );
        }
        assert_eq!(listed(&window).cut, Vec::<String>::new(), "{named}");
        assert_eq!(listed(&window).outside, Vec::<String>::new(), "{named}");
        assert_eq!(sideways(&window), Vec::<String>::new(), "{named}");
        if width > 1000.0 {
            let heads = listed(&window).heads;
            assert_eq!(heads.len(), 6, "{named}");
            let (head, next) = (heads[4], heads[5]);
            for rect in &amounts {
                assert!((rect.max.x - amounts[0].max.x).abs() <= SAME, "{named}");
                assert!(
                    rect.min.x >= head.min.x - SAME,
                    "{named}: {rect:?} {head:?}"
                );
            }
            assert!((cli.rect.min.x - head.min.x).abs() <= SAME, "{named}");
            assert!(cli.rect.max.x <= next.min.x, "{named}: {cli:?}");
        } else {
            let version = after("Fenster", &|label| label.name == "0.1.0")
                .unwrap_or_else(|| panic!("{named}: the window's version"))
                .rect;
            for rect in &amounts {
                assert!(
                    (rect.min.x - version.min.x).abs() <= SAME,
                    "{named}: {rect:?}"
                );
            }
            assert!(
                after("Fenster", &|label| label.name == "ARBEITSSPEICHER").is_some(),
                "{named}"
            );
        }
    }
}

/// The rows of the list of builds, by their names.
const INFO_ROWS: [&str; 7] = [
    "Fenster",
    "Dienst",
    "Kommandozeile",
    "Protokollversion",
    "Treiber PawnIO",
    "Modul IntelMSR",
    "Konfigurationsschema",
];
