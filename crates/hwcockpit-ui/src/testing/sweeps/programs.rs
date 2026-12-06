// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The programs that hold the most memory and use the processor most, as rows
//! (ADR-0153, ADR-0155), where they are to stand: five on the overview's
//! memory card, ten on the memory page, ten on the processor page after its
//! second ask, at four widths; the list 540 points wide at most at the start
//! of its place; and the memory card's three columns from 1400 points of card
//! (`components/program_list.rs`).
//!
//! A row is what `program_list::show_in` paints in the list's box under its
//! heading: the program's name at the list's left edge begins it, the words
//! painted after it are its figure and then its count, on its line or under
//! it - in the order `show_in` paints them -, and the two thin rectangles
//! under them its track, filled with `bg_sunken`, and the fill cut off at it.
//! A text's box is its line boxes ([`Drawn::boxed`]). The list is the node
//! a screen reader is told of by the heading that names it.
//!
//! The made-up service of the tests' window keeps nothing, so it answers
//! the processor page's second ask for its programs as a first, with the
//! sentence that it is measuring; that ask is answered as the running
//! made-up service answers it (`mock/programs.rs`, `busiest_at`).

use egui::accesskit::Role;
use egui::{Rect, pos2};

use super::super::{Drawn, Opening, Window};
use super::{CARD_PAD, SNAPPED, card_of, cards, sideways};

/// How far two edges may be apart and still be one edge.
const SAME: f32 = 0.5;

/// The lists' names: their headings (`PROGRAMS_HEAD`, `BUSY_HEAD`).
const HEAD: &str = "Programme mit dem meisten Speicher";
const BUSY: &str = "Programme mit der meisten Rechenzeit";

/// The windows asked at (`WIDTHS`).
const WIDTHS: [f32; 4] = [760.0, 1000.0, 1240.0, 1730.0];

/// From this width of the memory card the programs stand beside the ring
/// (`BESIDE_FROM`).
const BESIDE_FROM: f32 = 350.0;

/// How tall the window is opened: taller than every page of these cases.
const TALL: f32 = 2400.0;

/// One row, as painted: its box from the list's left edge to its right
/// (`li`), and its parts.
#[derive(Debug, Clone)]
struct Row {
    name: String,
    line: Rect,
    pname: Rect,
    count: Option<Rect>,
    figure: Rect,
    track: Option<Rect>,
    fill: Option<Rect>,
}

/// How far over its rows a list's heading and scale may stand: two lines
/// of caps and the gap under them.
const HEADING_ROOM: f32 = 48.0;

/// The list named `name` and its rows: the list's whole box - the heading
/// and the scale over the rows where the list draws them, both buttons, and
/// the rows, the list a screen reader is told.
fn rows_of(window: &Window, name: &str) -> (Rect, Vec<Row>) {
    let rows_box = window.find(Role::List, name).rect;
    // The rows begin under the heading and the scale, the buttons that
    // stand over them in their column.
    let heading: Vec<Rect> = window
        .find_all(Role::Button)
        .into_iter()
        .map(|each| each.rect)
        .filter(|rect| {
            rect.min.x >= rows_box.min.x - SAME
                && rect.max.x <= rows_box.max.x + SAME
                && rect.max.y <= rows_box.min.y + SAME
                && rect.min.y >= rows_box.min.y - HEADING_ROOM
        })
        .collect();
    let below = heading
        .iter()
        .map(|rect| rect.max.y)
        .fold(rows_box.min.y, f32::max);
    let list = heading
        .iter()
        .fold(rows_box, |list, rect| list.union(*rect));
    let ground = window.state.palette().bg_sunken;
    let mut rows: Vec<(String, Vec<Drawn>, Vec<Drawn>)> = Vec::new();
    for each in window.drawn() {
        if !list.expand(SAME).contains(each.rect.center()) || each.rect.center().y < below {
            continue;
        }
        if let Some(text) = &each.text {
            if text.trim().is_empty() {
                continue;
            }
            if (each.origin.x - list.min.x).abs() <= 1.0 {
                rows.push((text.clone(), vec![each], Vec::new()));
            } else if let Some(row) = rows.last_mut() {
                row.1.push(each);
            }
        } else if each.fill.is_some_and(|fill| fill.a() > 0)
            && each.rect.height() <= 4.0
            && let Some(row) = rows.last_mut()
        {
            row.2.push(each);
        }
    }
    let found = rows
        .into_iter()
        .map(|(name, texts, bars)| {
            let pname = texts[0].boxed;
            let others: Vec<Rect> = texts[1..].iter().map(|each| each.boxed).collect();
            let figure = *others.first().unwrap_or_else(|| panic!("{name}: a figure"));
            let count = others.get(1).copied();
            let track = bars
                .iter()
                .find(|each| each.fill == Some(ground))
                .map(|each| each.rect);
            let fill = bars
                .iter()
                .find(|each| each.fill != Some(ground))
                .map(|each| each.rect);
            let parts = std::iter::once(pname)
                .chain(others.iter().copied())
                .chain(track);
            let (top, bottom) = parts.fold((f32::INFINITY, f32::NEG_INFINITY), |(t, b), rect| {
                (t.min(rect.min.y), b.max(rect.max.y))
            });
            Row {
                name,
                line: Rect::from_min_max(pos2(list.min.x, top), pos2(list.max.x, bottom)),
                pname,
                count,
                figure,
                track,
                fill,
            }
        })
        .collect();
    (list, found)
}

/// What every list of rows has to hold, wherever it stands (`holds`).
fn holds(rows: &[Row], count: usize, named: &str) {
    assert_eq!(rows.len(), count, "{named}: {rows:#?}");
    let right = rows[0].figure.max.x;
    let tracks: Vec<Rect> = rows.iter().filter_map(|row| row.track).collect();
    for (at, row) in rows.iter().enumerate() {
        let said = format!("{named}, {}", row.name);
        // The name and the figure share a line, the name ending before it.
        assert!(row.pname.min.y < row.figure.max.y, "{said}: {row:?}");
        assert!(row.figure.min.y < row.pname.max.y, "{said}: {row:?}");
        assert!(
            row.pname.max.x <= row.figure.min.x + SAME,
            "{said}: {row:?}"
        );
        if let Some(count) = row.count {
            if count.min.y < row.figure.max.y - SAME {
                // One line: name, count, figure, from the left.
                assert!(row.pname.max.x <= count.min.x + SAME, "{said}: {row:?}");
                assert!(count.max.x <= row.figure.min.x + SAME, "{said}: {row:?}");
            } else {
                // Two lines: the count under the figure, beside the bar.
                assert!(count.max.x <= row.line.max.x + SAME, "{said}: {row:?}");
                if let Some(track) = row.track {
                    assert!(track.max.x <= count.min.x + SAME, "{said}: {row:?}");
                }
            }
        }
        // The figures in one column, on one right edge, at the row's end.
        assert!((row.figure.max.x - right).abs() < SAME, "{said}: {row:?}");
        assert!(row.figure.max.x <= row.line.max.x + SAME, "{said}: {row:?}");
        // The bar under the line, within the row, the fill within the bar.
        if let (Some(track), Some(fill)) = (row.track, row.fill) {
            assert!(track.min.y >= row.figure.max.y - SAME, "{said}: {row:?}");
            assert!(track.min.x >= row.line.min.x - SAME, "{said}: {row:?}");
            assert!(track.max.x <= row.line.max.x + SAME, "{said}: {row:?}");
            assert!(fill.max.x <= track.max.x + SAME, "{said}: {row:?}");
        }
        // Top to bottom in the order they came.
        if let Some(before) = at.checked_sub(1).map(|before| &rows[before]) {
            assert!(
                row.line.min.y >= before.line.max.y - SAME,
                "{said}: {row:?}"
            );
        }
    }
    // One scale: every track begins and ends where the first one does.
    for track in &tracks {
        assert!((track.min.x - tracks[0].min.x).abs() < SAME, "{named}");
        assert!((track.max.x - tracks[0].max.x).abs() < SAME, "{named}");
    }
}

/// The window on a page at a width, tall enough for every list, its
/// questions answered - and made the other widths each test asks after it,
/// as a person drags its edge - on the processor page its second ask for the
/// programs as well, five seconds after the first.
fn opened(at: &str, width: f32) -> Window {
    let mut window = Opening::default().page(at).size(width, TALL).open();
    let _ = window.answer_from_mock();
    window.run(2);
    if at == "hardware/cpu" {
        assert!(
            window
                .texts()
                .iter()
                .any(|text| text.starts_with("Wird gemessen")),
            "the first answer's sentence"
        );
        let later = window.time() + 6.0;
        window.pass_to(later);
        let _ = window.answer_from_mock_but(&|method, params, now| {
            (method == "processor.programs").then(|| {
                let limit = params["limit"]
                    .as_u64()
                    .and_then(|limit| u32::try_from(limit).ok())
                    .unwrap_or(0);
                Ok(crate::mock::programs::busiest_at(now, limit))
            })
        });
        window.run(2);
        assert!(
            !window
                .texts()
                .iter()
                .any(|text| text.starts_with("Wird gemessen")),
            "the second answer's rows"
        );
    }
    window
}

/// "five rows on the overview's memory card, in a window <width> px wide":
/// the rows, beside the ring from 350 points of the card and under it below,
/// the list on the memory's card alone, and nothing scrolling sideways.
#[test]
fn five_rows_on_the_overview_s_memory_card_at_four_widths() {
    let mut window = opened("overview", WIDTHS[0]);
    for width in WIDTHS {
        window.resize(width, TALL);
        let named = format!("the overview at {width}");
        let (list, rows) = rows_of(&window, HEAD);
        holds(&rows, 5, &named);
        let card = card_of(&cards(&window), list).unwrap_or_else(|| panic!("{named}: its card"));
        // The ring's column: what is told on the card from the ring's
        // caption on, outside the list.
        let told = window.under(Role::Main, "");
        let from = told
            .iter()
            .find(|each| each.name == "BELEGUNG" && card.contains(each.rect.center()))
            .unwrap_or_else(|| panic!("{named}: the ring's caption"))
            .rect
            .min
            .y;
        let ring = told
            .iter()
            .filter(|each| {
                card.contains(each.rect.center())
                    && each.rect.min.y >= from - SAME
                    && !list.contains(each.rect.center())
                    && each.role != Role::List
            })
            .fold(Rect::NOTHING, |ring, each| ring.union(each.rect));
        if card.width() - 2.0 * CARD_PAD >= BESIDE_FROM {
            assert!(
                list.min.x >= ring.max.x - SAME,
                "{named}: {list:?} {ring:?}"
            );
            assert!(
                (list.min.y - ring.min.y).abs() < SAME,
                "{named}: {list:?} {ring:?}"
            );
        } else {
            assert!(
                list.min.y >= ring.max.y - SAME,
                "{named}: {list:?} {ring:?}"
            );
        }
        assert_eq!(
            window
                .find_all(Role::List)
                .iter()
                .filter(|each| each.name == HEAD)
                .count(),
            1,
            "{named}"
        );
        assert_eq!(sideways(&window), Vec::<String>::new(), "{named}");
    }
}

/// "ten rows on the memory page" and "ten rows on the processor page after
/// the second ask", at four widths.
#[test]
fn ten_rows_on_the_memory_page_at_four_widths() {
    let mut window = opened("hardware/memory", WIDTHS[0]);
    for width in WIDTHS {
        window.resize(width, TALL);
        let named = format!("the memory page at {width}");
        holds(&rows_of(&window, HEAD).1, 10, &named);
        assert_eq!(sideways(&window), Vec::<String>::new(), "{named}");
    }
}

#[test]
fn ten_rows_on_the_processor_page_after_the_second_ask_at_four_widths() {
    let mut window = opened("hardware/cpu", WIDTHS[0]);
    for width in WIDTHS {
        window.resize(width, TALL);
        let named = format!("the processor page at {width}");
        holds(&rows_of(&window, BUSY).1, 10, &named);
        assert_eq!(sideways(&window), Vec::<String>::new(), "{named}");
    }
}

/// "the list on <page> is 540 px wide at most, at its place's start": on the
/// memory page at 1900, where the list stands in a column of its own that
/// ends at the card's content edge, and on the processor page at 1900 and
/// 1000, where it begins at its card's content edge.
#[test]
fn the_list_is_540_wide_at_most_at_its_place_s_start() {
    let mut processor = opened("hardware/cpu", 1900.0);
    for (at, name, width) in [
        ("hardware/memory", HEAD, 1900.0),
        ("hardware/cpu", BUSY, 1900.0),
        ("hardware/cpu", BUSY, 1000.0),
    ] {
        let memory;
        let window = if at == "hardware/memory" {
            memory = opened(at, width);
            &memory
        } else {
            processor.resize(width, TALL);
            &processor
        };
        let named = format!("{at} at {width}");
        let (list, rows) = rows_of(window, name);
        let card = card_of(&cards(window), list).unwrap_or_else(|| panic!("{named}: its card"));
        assert!(list.width() <= 540.0, "{named}: {list:?}");
        if at == "hardware/memory" {
            assert!(
                (list.max.x - (card.max.x - CARD_PAD)).abs() <= SNAPPED,
                "{named}: {list:?} in {card:?}"
            );
        } else {
            assert!(
                (list.min.x - (card.min.x + CARD_PAD)).abs() <= SNAPPED,
                "{named}: {list:?} in {card:?}"
            );
        }
        holds(&rows, 10, &named);
        assert_eq!(sideways(window), Vec::<String>::new(), "{named}");
    }
}

/// A group of the memory card's breakdown: from its caption to what is
/// told before the next caption or the list, its heading with it (`list`).
fn group_of(told: &[crate::testing::Widget], caption: &str, until: &[&str], list: Rect) -> Rect {
    let from = told
        .iter()
        .position(|each| each.role == Role::Label && each.name == caption)
        .unwrap_or_else(|| panic!("the group {caption}"));
    told[from..]
        .iter()
        .take_while(|each| {
            (each.name == caption || !until.contains(&each.name.as_str()))
                && each.role != Role::List
                && !list.contains(each.rect.center())
        })
        .fold(Rect::NOTHING, |group, each| group.union(each.rect))
}

/// "the memory card has three columns" at 1900 and 1665, and "keeps the
/// programs under the breakdown" at 1600 and 1240.
#[test]
fn the_memory_card_has_three_columns_from_1400_points_of_card() {
    let mut window = opened("hardware/memory", 1900.0);
    for (width, three) in [
        (1900.0, true),
        (1665.0, true),
        (1600.0, false),
        (1240.0, false),
    ] {
        window.resize(width, TALL);
        let named = format!("the memory page at {width}");
        let (list, rows) = rows_of(&window, HEAD);
        let card = card_of(&cards(&window), list).unwrap_or_else(|| panic!("{named}: its card"));
        let told: Vec<crate::testing::Widget> = window
            .under(Role::Main, "")
            .into_iter()
            .filter(|each| card.contains(each.rect.center()))
            .collect();
        let parts = group_of(&told, "AUFTEILUNG", &["ZUSICHERUNG"], list);
        let promise = group_of(&told, "ZUSICHERUNG", &[], list);
        // The state's column: the ring's caption to the breakdown's.
        let state = {
            let from = told
                .iter()
                .rposition(|each| each.role == Role::Label && each.name == "BELEGUNG")
                .unwrap_or_else(|| panic!("{named}: the ring"));
            told[from..]
                .iter()
                .take_while(|each| each.name != "AUFSCHLÜSSELUNG")
                .fold(Rect::NOTHING, |state, each| state.union(each.rect))
        };
        if three {
            assert!(card.width() >= 1400.0, "{named}: {card:?}");
            assert!(
                parts.min.x >= state.max.x - SAME,
                "{named}: {parts:?} {state:?}"
            );
            assert!(
                list.min.x >= parts.max.x.max(promise.max.x) - SAME,
                "{named}: {list:?} {parts:?} {promise:?}"
            );
            assert!(list.min.y < parts.max.y, "{named}: {list:?} {parts:?}");
            assert!(
                promise.min.y >= parts.max.y - SAME,
                "{named}: {parts:?} {promise:?}"
            );
            assert!((promise.min.x - parts.min.x).abs() < SAME, "{named}");
            assert!(
                (card.max.x - CARD_PAD - list.max.x).abs() <= SNAPPED,
                "{named}: {list:?} {card:?}"
            );
            assert!(list.width() <= 520.0 + SAME, "{named}: {list:?}");
        } else {
            assert!(card.width() < 1400.0, "{named}: {card:?}");
            assert!(
                promise.min.x >= parts.max.x - SAME,
                "{named}: {parts:?} {promise:?}"
            );
            assert!((promise.min.y - parts.min.y).abs() < SAME, "{named}");
            assert!(
                list.min.y >= parts.max.y.max(promise.max.y) - SAME,
                "{named}: {list:?} {parts:?} {promise:?}"
            );
        }
        holds(&rows, 10, &named);
        assert_eq!(sideways(&window), Vec::<String>::new(), "{named}");
    }
}
