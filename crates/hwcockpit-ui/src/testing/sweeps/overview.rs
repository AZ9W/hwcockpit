// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The overview's band, its hardware's cards and two of its cards' figures:
//! the band's four parts side by side from 900 points of the page and under
//! one another below, a part with nothing to say leaving no room behind, the
//! emergency a tag beside the band's name with one red bar on the page
//! (ADR-0132, ADR-0136, ADR-0139); the hardware's cards in equal parts, one,
//! two, three or four to a row, the cards of a row one height and none
//! stretched further than a card may be, and the memory's card in its three
//! forms (`pages/overview.rs`, `pages/overview/state.rs`,
//! `pages/overview/memory.rs`); a drive's ring inside its card (ADR-0149),
//! and its life and activity beside its rows or under them;
//! the loop's cards across its part (ADR-0165, ADR-0169); the engines'
//! bars and the interfaces' rates standing still while their readings
//! change; and the battery as the band's fifth part, second after the
//! warmest reading, with no card of its own (ADR-0276, its eight points).
//!
//! What a probe has to find - a part of the band, a card of the hardware's
//! row, the room it was stretched by under its last child, the memory's ring,
//! its parts and its programs, a drive's second column - the drawing code
//! notes where it laid it
//! (`pages::overview::noted`); what a person sees - the red bars, the tag and
//! the mark behind it, a figure cut short, the ring of a drive, the bars of
//! the engines, the halves of an interface's line - is read off what the
//! frame painted ([`Window::drawn`]). The page is the column `main` gives it
//! (`column_of`): each case asks for the width it names and fails there
//! if the side bar or the gutter has changed.

use egui::Rect;
use egui::accesskit::Role;

use super::super::{Drawn, Opening, Window};
use super::{column_of, main_of, sideways};
use crate::mock::address::{
    Address, BatteryWord, DriveWord, GraphicsWord, MachineWord, OutputsWord, Scenario, WifiWord,
};
use crate::pages::overview::noted::{Card, Memory};

/// How far two edges may be apart and still be one edge (`SAME`).
const SAME: f32 = 0.5;

/// The most room a hardware card may leave empty under what it says
/// (`EMPTY`), and the same in a row of cards under 322 points wide
/// (`EMPTY_IN_A_NARROW_ROW`).
const EMPTY: f32 = 90.0;
const EMPTY_IN_A_NARROW_ROW: f32 = 110.0;

/// Where the parts stand beside a smaller ring (`SMALL_RING_FROM`).
const SMALL_RING_FROM: f32 = 283.0;

/// A window, and the page it leaves beside the side bar (`Size`).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Size {
    width: f32,
    height: f32,
    page: f32,
}

const fn size(width: f32, height: f32, page: f32) -> Size {
    Size {
        width,
        height,
        page,
    }
}

/// As the window opens (`OPENS`), a wide window and the one the decision
/// was taken in (`WIDE`, `WIDEST`), the page every page was held to until
/// ADR-0135 (`DRAWN`) and the page at its limit (`LIMIT`).
const OPENS: Size = size(1240.0, 760.0, 977.0);
const WIDE: Size = size(1600.0, 900.0, 1337.0);
const WIDEST: Size = size(1730.0, 900.0, 1467.0);
const DRAWN: Size = size(1443.0, 900.0, 1180.0);
const LIMIT: Size = size(1865.0, 1100.0, 1600.0);

/// The three forms of the memory's card.
const PROGRAMS_BESIDE: &str = "the programs beside the ring, its parts under it";
const PARTS_BESIDE: &str = "the parts beside the ring, the programs under both";
const STACKED: &str = "ring, parts and programs under one another";

/// One card of the hardware's row: its name, where it stands and the room
/// it was stretched by under what it says.
#[derive(Debug, Clone)]
struct Hardware {
    name: String,
    rect: Rect,
    empty: f32,
    memory: bool,
}

/// What one look at the overview found (`Standing`).
#[derive(Debug, Clone)]
struct Standing {
    /// The page's column.
    grid: Rect,
    band: Rect,
    head: Rect,
    /// The band's name, as a screen reader is told it.
    name: Rect,
    /// The emergency's tag in the head, and the glyph of the mark behind
    /// it.
    tag: Option<Rect>,
    mark: Option<Rect>,
    /// Everything painted in the page with an edge in the colour of alarm
    /// at least half as wide as the page: a red bar.
    bars: Vec<Rect>,
    parts: Vec<(&'static str, Rect)>,
    cards: Vec<Hardware>,
    /// The texts of the hardware's cards cut short.
    cut: Vec<String>,
    /// Whether the cycle is written whole on its line; `None` where it is
    /// not drawn.
    cycle: Option<bool>,
    memory: Option<Memory>,
    /// How many names in the memory's list are cut short.
    clipped: usize,
    /// Where the hour's charts begin.
    hour: Option<f32>,
}

/// The name a card is headed by: the page its head leads to, "Seite
/// „Prozessor“ öffnen", as the card's heading says it.
fn heading_in(window: &Window, rect: Rect) -> String {
    window
        .find_all(Role::Link)
        .into_iter()
        .filter(|link| rect.contains(link.rect.center()))
        .min_by(|a, b| a.rect.min.y.total_cmp(&b.rect.min.y))
        .and_then(|link| {
            let (_, named) = link.name.split_once('„')?;
            let (named, _) = named.split_once('“')?;
            Some(named.to_owned())
        })
        .unwrap_or_else(|| "a card".to_owned())
}

/// The texts painted inside a box.
fn texts_in(drawn: &[Drawn], rect: Rect) -> Vec<&Drawn> {
    drawn
        .iter()
        .filter(|each| {
            each.text
                .as_deref()
                .is_some_and(|text| !text.trim().is_empty())
                && rect.contains(each.rect.center())
        })
        .collect()
}

/// The cycle: the reading named "Regelzyklus", and whether its figure under
/// it is written whole on its line; `None` where the band names no cycle.
fn cycle_in(drawn: &[Drawn], band: Rect) -> Option<bool> {
    let texts = texts_in(drawn, band);
    let named = texts
        .iter()
        .find(|each| each.text.as_deref() == Some("REGELZYKLUS"))?;
    Some(texts.iter().any(|each| {
        (each.origin.x - named.origin.x).abs() <= 1.0
            && each.rect.min.y > named.rect.max.y - SAME
            && each.rect.min.y - named.rect.max.y < 10.0
            && each
                .text
                .as_deref()
                .is_some_and(|text| text.ends_with("je Zyklus"))
    }))
}

/// Where everything stands.
fn standing(window: &Window) -> Standing {
    let noted = window.overview();
    let band = noted.band.clone().expect("the overview draws its band");
    let drawn = window.drawn();
    let main = main_of(window);
    let grid = column_of(main);
    let palette = window.state.palette();
    let speech = window.state.speech;
    let name = window.find(Role::Label, speech.system_state()).rect;
    let edged: Vec<&Drawn> = drawn
        .iter()
        .filter(|each| each.edge == Some(palette.bad) && main.contains(each.rect.center()))
        .collect();
    let bars = edged
        .iter()
        .filter(|each| each.rect.width() >= grid.width() / 2.0)
        .map(|each| each.rect)
        .collect();
    let tag = edged
        .iter()
        .find(|each| {
            each.rect.width() < grid.width() / 2.0 && band.head.contains(each.rect.center())
        })
        .map(|each| each.rect);
    // A glyph after the name: the one before it is the card's own
    // (`pages/overview/head.rs`).
    let mark = drawn
        .iter()
        .filter(|each| {
            each.picture
                && band.head.contains(each.rect.center())
                && each.rect.min.x >= name.max.x - SAME
                && tag.is_none_or(|tag| each.rect.min.x >= tag.max.x - SAME)
        })
        .min_by(|a, b| a.rect.min.x.total_cmp(&b.rect.min.x))
        .map(|each| each.rect);
    let cards: Vec<Hardware> = noted
        .cards
        .iter()
        .filter(|card| {
            card.which == "Processor"
                || card.which == "Memory"
                || card.which.starts_with("Graphics")
        })
        .map(|card: &Card| Hardware {
            name: heading_in(window, card.rect),
            rect: card.rect,
            empty: card.rect.height() - card.own,
            memory: card.which == "Memory",
        })
        .collect();
    // A small reading cut short (`.hardware .metrics .k, .v`): what is cut
    // under a card's head, whose name and aside are no reading.
    let links = window.find_all(Role::Link);
    let cut = cards
        .iter()
        .flat_map(|card| {
            let head = links
                .iter()
                .filter(|link| card.rect.contains(link.rect.center()))
                .map(|link| link.rect.max.y)
                .reduce(f32::min)
                .unwrap_or(card.rect.min.y);
            texts_in(&drawn, card.rect)
                .into_iter()
                .filter(move |each| each.rect.min.y > head + 20.0)
        })
        .filter_map(|each| each.text.clone())
        .filter(|text| text.ends_with('…'))
        .collect();
    let cycle = cycle_in(&drawn, band.rect);
    let memory = noted.memory.clone();
    let clipped = memory.as_ref().map_or(0, |memory| {
        texts_in(&drawn, memory.parts)
            .iter()
            .filter(|each| each.text.as_deref().is_some_and(|text| text.ends_with('…')))
            .count()
    });
    Standing {
        grid,
        band: band.rect,
        head: band.head,
        name,
        tag,
        mark,
        bars,
        parts: band.parts,
        cards,
        cut,
        cycle,
        memory,
        clipped,
        hour: window.state.overview.hour_at.map(|hour| hour.min.y),
    }
}

/// The overview on the made-up service switched as `address` says,
/// `seconds` in, opened as the window opens and made `size` (`at`): the
/// drives, the interfaces and the programs answered, and the page the
/// width the case names.
fn at(address: Address, seconds: u64, size: Size) -> (Window, Standing) {
    let mut window = Opening::default()
        .address(address)
        .seconds(seconds)
        .page("overview")
        .open();
    let _ = window.answer_from_mock();
    window.run(2);
    let _ = window.answer_from_mock();
    resized(&mut window, size);
    let found = standing(&window);
    (window, found)
}

/// The window made `size`, and its page the width the case names.
fn resized(window: &mut Window, size: Size) -> Standing {
    window.resize(size.width, size.height);
    let page = column_of(main_of(window)).width();
    assert!(
        (page - size.page).abs() <= SAME,
        "the page in a window of {}: {page}, not {}",
        size.width,
        size.page
    );
    standing(window)
}

/// The made-up service in a scenario.
fn scenario(scenario: Scenario) -> Address {
    Address {
        scenario,
        ..Address::PLAIN
    }
}

/// The made-up service on another machine.
fn machine(machine: MachineWord) -> Address {
    Address {
        machine,
        ..Address::PLAIN
    }
}

/// The parts the band draws, in the order they stand (`named`).
fn named(found: &Standing) -> Vec<&'static str> {
    found.parts.iter().map(|(what, _)| *what).collect()
}

/// What is wrong with parts that should stand side by side, filling the
/// band.
fn not_side_by_side(found: &Standing) -> Vec<String> {
    let mut wrong = Vec::new();
    let (Some((_, first)), Some((_, last))) = (found.parts.first(), found.parts.last()) else {
        return vec!["the band has no parts".to_owned()];
    };
    for (what, part) in &found.parts {
        if (part.min.y - first.min.y).abs() > SAME || (part.max.y - first.max.y).abs() > SAME {
            wrong.push(format!("{what} stands at {part:?}, not in the row"));
        }
    }
    if (first.min.x - (found.band.min.x + 1.0)).abs() > SAME {
        wrong.push(format!("the first begins at {:.1}", first.min.x));
    }
    if (last.max.x - (found.band.max.x - 1.0)).abs() > SAME {
        wrong.push(format!("the last ends at {:.1}", last.max.x));
    }
    for pair in found.parts.windows(2) {
        let between = pair[1].1.min.x - pair[0].1.max.x;
        if !(-SAME..=1.0 + SAME).contains(&between) {
            wrong.push(format!(
                "{between:.1} between {} and {}",
                pair[0].0, pair[1].0
            ));
        }
    }
    wrong
}

/// What is wrong with parts that should stand under one another
/// (`not_under_one_another`).
fn not_under_one_another(found: &Standing) -> Vec<String> {
    let mut wrong = Vec::new();
    for (at, (what, part)) in found.parts.iter().enumerate() {
        if (part.min.x - (found.band.min.x + 1.0)).abs() > SAME
            || (part.max.x - (found.band.max.x - 1.0)).abs() > SAME
        {
            wrong.push(format!("{what} is {:.1} wide", part.width()));
        }
        if at > 0 && part.min.y < found.parts[at - 1].1.max.y - SAME {
            wrong.push(format!("{what} begins before the part over it ends"));
        }
    }
    wrong
}

/// The cards row by row.
fn rows_of(cards: &[Hardware]) -> Vec<Vec<Hardware>> {
    let mut rows: Vec<Vec<Hardware>> = Vec::new();
    for card in cards {
        match rows
            .iter_mut()
            .find(|row| (row[0].rect.min.y - card.rect.min.y).abs() <= SAME)
        {
            Some(row) => row.push(card.clone()),
            None => rows.push(vec![card.clone()]),
        }
    }
    rows
}

/// How many cards stand in each row.
fn counts(found: &Standing) -> Vec<usize> {
    rows_of(&found.cards).iter().map(Vec::len).collect()
}

/// What is wrong with the hardware's cards, given how many stand abreast
/// (`not_in_equal_parts`).
fn not_in_equal_parts(found: &Standing, abreast: usize) -> Vec<String> {
    let mut wrong = Vec::new();
    let rows = rows_of(&found.cards);
    let gap = match rows.first().map(Vec::as_slice) {
        Some([first, second, ..]) => second.rect.min.x - first.rect.max.x,
        _ => 0.0,
    };
    #[expect(clippy::cast_precision_loss, reason = "a handful of cards")]
    let share = (found.grid.width() - gap * (abreast - 1) as f32) / abreast as f32;
    for card in &found.cards {
        if (card.rect.width() - share).abs() > SAME {
            wrong.push(format!(
                "{} is {:.1} wide, a share is {share:.1}",
                card.name,
                card.rect.width()
            ));
        }
    }
    for (at, row) in rows.iter().enumerate() {
        let most = if at + 1 < rows.len() {
            abreast
        } else {
            found.cards.len() - abreast * (rows.len() - 1)
        };
        if row.len() != most {
            wrong.push(format!("row {} holds {}, not {most}", at + 1, row.len()));
        }
        let lead = &row[0];
        if (lead.rect.min.x - found.grid.min.x).abs() > SAME {
            wrong.push(format!("row {} begins at {:.1}", at + 1, lead.rect.min.x));
        }
        for card in row {
            if (card.rect.height() - lead.rect.height()).abs() > SAME {
                wrong.push(format!(
                    "{} is another height than {}",
                    card.name, lead.name
                ));
            }
        }
        if row.len() == abreast
            && let Some(end) = row.last()
            && (end.rect.max.x - found.grid.max.x).abs() > SAME
        {
            wrong.push(format!("row {} ends at {:.1}", at + 1, end.rect.max.x));
        }
    }
    wrong
}

/// The cards that leave more room empty than a card may.
fn too_empty(cards: &[Hardware], most: f32) -> Vec<String> {
    cards
        .iter()
        .filter(|card| card.empty > most)
        .map(|card| format!("{}: {:.1} empty", card.name, card.empty))
        .collect()
}

/// The form the memory's card has to have at a width inside its frame
/// (`decided_form`), and the sizes of its ring and figure.
fn decided_form(width: f32) -> &'static str {
    if width >= 350.0 {
        PROGRAMS_BESIDE
    } else if width >= SMALL_RING_FROM {
        PARTS_BESIDE
    } else {
        STACKED
    }
}

fn decided_dial(width: f32) -> (f32, f32) {
    if (SMALL_RING_FROM..320.0).contains(&width) {
        (96.0, 17.0)
    } else {
        (132.0, 26.0)
    }
}

/// Whether the memory's ring stands beside the list of its parts
/// (`ring_beside`).
fn ring_beside(memory: &Memory) -> bool {
    memory.dial.max.x <= memory.parts.min.x + SAME
        && memory.parts.min.y < memory.dial.max.y
        && memory.parts.max.y > memory.dial.min.y
}

/// The form the memory's card is drawn in, by where its boxes stand
/// (`memory_form`).
fn memory_form(found: &Standing) -> String {
    let memory = found
        .memory
        .as_ref()
        .expect("the memory's card draws its ring");
    let parts_beside = ring_beside(memory);
    let parts_under = memory.parts.min.y >= memory.dial.max.y - SAME;
    let programs_beside = memory.programs.min.x >= memory.ringside.max.x - SAME
        && (memory.programs.min.y - memory.ringside.min.y).abs() <= SAME;
    let programs_under = memory.programs.min.y >= memory.ringside.max.y - SAME;
    match (parts_beside, parts_under, programs_beside, programs_under) {
        (_, true, true, _) => PROGRAMS_BESIDE.to_owned(),
        (true, _, _, true) => PARTS_BESIDE.to_owned(),
        (_, true, _, true) => STACKED.to_owned(),
        _ => format!("none: {memory:?}"),
    }
}

/// The memory's form, held to the one its width decides, its ring and
/// figure to their sizes, and no name of its list cut short.
fn memory_as_decided(found: &Standing, form: &str, said: &str) {
    let memory = found
        .memory
        .as_ref()
        .expect("the memory's card draws its ring");
    assert_eq!(memory_form(found), form, "{said}: the memory's card");
    assert_eq!(
        memory_form(found),
        decided_form(memory.width),
        "{said}: the memory's card at {:.1}",
        memory.width
    );
    assert_eq!(
        (memory.ring, memory.figure),
        decided_dial(memory.width),
        "{said}"
    );
    assert_eq!(found.clipped, 0, "{said}: names cut short in the list");
}

/// The cards that leave more room empty than a card may, as decided on
/// 2026-10-15: a row whose memory's card shows its programs under the ring
/// has that card set its height.
fn empty_as_decided(found: &Standing, most: f32) -> Vec<String> {
    let mut wrong = Vec::new();
    for row in rows_of(&found.cards) {
        let memory = row.iter().find(|card| card.memory);
        let form = memory.map(|_| memory_form(found));
        match (memory, form.as_deref()) {
            (None, _) | (_, Some(PROGRAMS_BESIDE)) => wrong.extend(too_empty(&row, most)),
            (Some(memory), form) => {
                if memory.empty > SAME {
                    wrong.push(format!(
                        "{}: {:.1} empty with its programs under the ring",
                        memory.name, memory.empty
                    ));
                }
                if form != Some(PARTS_BESIDE) && form != Some(STACKED) {
                    wrong.push(format!("{}: {form:?}", memory.name));
                }
            }
        }
    }
    wrong
}

/// What is wrong with the emergency in the band, or with a band that should
/// say none.
fn emergency_not_as_decided(found: &Standing, emergency: bool) -> Vec<String> {
    let mut wrong = Vec::new();
    if !emergency {
        if !found.bars.is_empty() {
            wrong.push(format!(
                "{} red bars without an emergency",
                found.bars.len()
            ));
        }
        if found.tag.is_some() || found.mark.is_some() {
            wrong.push("a tag or a mark in the band's head without an emergency".to_owned());
        }
        return wrong;
    }
    if found.bars.len() != 1 {
        wrong.push(format!(
            "{} red bars on the page, not one",
            found.bars.len()
        ));
    }
    if let Some(bar) = found.bars.first() {
        if (bar.min.x - found.grid.min.x).abs() > SAME
            || (bar.max.x - found.grid.max.x).abs() > SAME
        {
            wrong.push(format!("the band over the page is {:.1} wide", bar.width()));
        }
        if bar.max.y > found.band.min.y {
            wrong.push("the band over the page reaches into the state's band".to_owned());
        }
    }
    let (Some(tag), Some(mark)) = (found.tag, found.mark) else {
        wrong.push(format!(
            "the head: tag {:?}, mark {:?}",
            found.tag, found.mark
        ));
        return wrong;
    };
    if tag.min.y < found.head.min.y || tag.max.y > found.head.max.y {
        wrong.push(format!("the tag stands at {tag:?}, outside the head"));
    }
    let overlap = |a: Rect, b: Rect| a.max.y.min(b.max.y) - a.min.y.max(b.min.y);
    if overlap(tag, found.name) < tag.height() / 2.0 {
        wrong.push("the tag does not stand on the line of the band's name".to_owned());
    }
    let behind_name = tag.min.x - found.name.max.x;
    if !(4.0..=16.0).contains(&behind_name) {
        wrong.push(format!("the tag begins {behind_name:.1} behind the name"));
    }
    if tag.width() >= 100.0 {
        wrong.push(format!("the tag is {:.1} wide: a bar", tag.width()));
    }
    let behind_tag = mark.min.x - tag.max.x;
    if !(0.0..=8.0).contains(&behind_tag) {
        wrong.push(format!(
            "the mark's glyph begins {behind_tag:.1} behind the tag"
        ));
    }
    if overlap(mark, tag) < mark.height() / 2.0 {
        wrong.push("the mark does not stand on the tag's line".to_owned());
    }
    wrong
}

/// The states the band is asked in, each with the parts it draws and
/// whether it is an emergency (`STATES`).
const STATES: [(&str, Scenario, &[&str], bool); 4] = [
    (
        "on an ordinary day",
        Scenario::Normal,
        &["warmest", "loop", "running"],
        false,
    ),
    (
        "with alarms waiting",
        Scenario::Limited,
        &["warmest", "alarms", "loop", "running"],
        false,
    ),
    (
        "in an emergency",
        Scenario::Emergency,
        &["warmest", "alarms", "loop", "running"],
        true,
    ),
    (
        "with the rule holding and nothing to move",
        Scenario::Throttling,
        &["warmest", "loop", "running"],
        false,
    ),
];

/// "the band and the hardware's cards <state>, at <size>": one window per
/// state, made each of the three sizes.
fn the_band_and_the_cards(state: usize) {
    let (name, chosen, parts, emergency) = STATES[state];
    let (mut window, _) = at(scenario(chosen), 5, OPENS);
    for size in [OPENS, WIDE, WIDEST] {
        let found = resized(&mut window, size);
        let said = format!("{name} at {} by {}", size.width, size.height);
        // The band: as wide as the page, and the first thing in it.
        assert!(
            (found.band.min.x - found.grid.min.x).abs() <= SAME,
            "{said}"
        );
        assert!(
            (found.band.max.x - found.grid.max.x).abs() <= SAME,
            "{said}"
        );
        // Its parts: the ones this state has something to say for, side by
        // side and filling the band, directly under the head.
        assert_eq!(named(&found), parts, "{said}");
        assert_eq!(not_side_by_side(&found), Vec::<String>::new(), "{said}");
        assert_eq!(
            emergency_not_as_decided(&found, emergency),
            Vec::<String>::new(),
            "{said}: the emergency in the band"
        );
        let first = found
            .parts
            .iter()
            .map(|(_, part)| part.min.y)
            .fold(f32::INFINITY, f32::min);
        assert!((first - found.head.max.y).abs() <= SAME, "{said}");
        assert_eq!(found.cycle, Some(true), "{said}: the cycle on one line");
        // The hardware's cards: under the band, three in equal parts in one
        // row, none stretched further than a card may be.
        let names: Vec<&str> = found.cards.iter().map(|card| card.name.as_str()).collect();
        assert_eq!(names, ["Prozessor", "Grafik", "Arbeitsspeicher"], "{said}");
        assert!(
            found
                .cards
                .iter()
                .all(|card| card.rect.min.y > found.band.max.y),
            "{said}"
        );
        assert_eq!(
            not_in_equal_parts(&found, 3),
            Vec::<String>::new(),
            "{said}"
        );
        assert_eq!(counts(&found), [3], "{said}");
        assert_eq!(
            empty_as_decided(&found, EMPTY),
            Vec::<String>::new(),
            "{said}"
        );
        assert_eq!(
            found.cut,
            Vec::<String>::new(),
            "{said}: readings cut short"
        );
        // The memory's card: the parts beside a smaller ring at the size the
        // window opens in, the programs beside the ring at the wider two.
        let form = if size == OPENS {
            PARTS_BESIDE
        } else {
            PROGRAMS_BESIDE
        };
        memory_as_decided(&found, form, &said);
        let memory = found.memory.as_ref().expect("the memory's card");
        let card = found.cards.last().expect("the memory's card");
        assert!(memory.parts.max.x <= card.rect.max.x - 6.0, "{said}");
        assert!(sideways(&window).is_empty(), "{said}");
    }
}

#[test]
fn the_band_and_the_hardware_s_cards_on_an_ordinary_day_at_three_sizes() {
    the_band_and_the_cards(0);
}

#[test]
fn the_band_and_the_hardware_s_cards_with_alarms_waiting_at_three_sizes() {
    the_band_and_the_cards(1);
}

#[test]
fn the_band_and_the_hardware_s_cards_in_an_emergency_at_three_sizes() {
    the_band_and_the_cards(2);
}

#[test]
fn the_band_and_the_hardware_s_cards_with_the_rule_holding_and_nothing_to_move_at_three_sizes() {
    the_band_and_the_cards(3);
}

/// "at the window's start size the memory's parts stand beside a smaller
/// ring, and its card is lower for it": 315.7 inside its frame, the ring of
/// 96 and its figure of 17 points, the memory's card setting its row's
/// height at 415.2, the processor's 77.3 - its brand under its name since
/// the glyph before the name (2026-11-21) - and the adapter's 100.1 empty.
/// The bound, with "14,6 GiB" in the list's first row: the card's width
/// cannot be set from outside; a quarter of the page is the card on a
/// machine with two adapters, 283 inside its frame at 1176 points of page,
/// 282.5 at 1174 and 284 at 1180, so the bound is asked there. "In
/// Verwendung" is 73.3 points wide, so at 283 it is cut by 0.9 and whole
/// from 284.
#[test]
fn at_the_window_s_start_size_the_memory_s_parts_stand_beside_a_smaller_ring() {
    let used = [("memory/0/data/used", Some(14.6 * 1024.0 * 1024.0 * 1024.0))];
    // Beside or not, and how many rows of the list are cut short or have
    // their figure past the list's edge.
    let two_digits = |window: &Window| -> (bool, usize, usize) {
        let found = standing(window);
        let memory = found.memory.as_ref().expect("the memory's card");
        let drawn = window.drawn();
        let texts = texts_in(&drawn, memory.parts.expand(1.0));
        assert!(
            texts
                .iter()
                .any(|each| each.text.as_deref() == Some("14,6 GiB")),
            "{texts:#?}"
        );
        let cut = texts
            .iter()
            .filter(|each| each.text.as_deref().is_some_and(|text| text.ends_with('…')))
            .count();
        let over = texts
            .iter()
            .filter(|each| each.boxed.max.x > memory.parts.max.x + SAME)
            .count();
        (ring_beside(memory), cut, over)
    };
    let (mut window, found) = at(Address::PLAIN, 5, OPENS);
    let memory = found.memory.as_ref().expect("the memory's card");
    assert!((memory.width - 315.7).abs() <= 0.1, "{memory:?}");
    memory_as_decided(&found, PARTS_BESIDE, "at 1240");
    assert_eq!((memory.ring, memory.figure), (96.0, 17.0));
    let [processor, adapter, card] = found.cards.as_slice() else {
        panic!("three cards: {:?}", found.cards);
    };
    assert!(card.empty <= SAME, "{card:?}");
    assert!((card.rect.height() - 415.2).abs() <= 1.0, "{card:?}");
    assert!((processor.empty - 77.3).abs() <= 1.0, "{processor:?}");
    assert!((adapter.empty - 100.1).abs() <= 1.0, "{adapter:?}");
    read(&mut window, &used);
    assert_eq!(two_digits(&window), (true, 0, 0), "at the start size");
    let (mut window, _) = at(
        machine(MachineWord::TwoAdapters),
        5,
        size(1439.0, 900.0, 1176.0),
    );
    read(&mut window, &used);
    let width = standing(&window).memory.map(|memory| memory.width);
    assert!(
        width.is_some_and(|width| (width - SMALL_RING_FROM).abs() <= 0.01),
        "{width:?}"
    );
    assert_eq!(two_digits(&window), (true, 1, 0), "at the bound");
    let _ = resized(&mut window, size(1443.0, 900.0, 1180.0));
    assert_eq!(two_digits(&window), (true, 0, 0), "a point past the bound");
    let _ = resized(&mut window, size(1437.0, 900.0, 1174.0));
    assert_eq!(two_digits(&window), (false, 0, 0), "under the bound");
}

/// "the band is as high in an emergency as with the same alarm without
/// one", at 1240 by 760 and 760 by 760: the alarm the made-up emergency
/// holds written into the status of an ordinary day (`SAME_ALARM`, which
/// no switch reaches), and the head, the band and every part the same box.
#[test]
fn the_band_is_as_high_in_an_emergency_as_with_the_same_alarm_without_one() {
    let (mut urgent_window, _) = at(scenario(Scenario::Emergency), 5, OPENS);
    let alarms = urgent_window
        .model
        .status
        .as_ref()
        .map(|status| status.alarms.clone())
        .expect("the emergency's status");
    assert!(
        alarms.iter().any(|alarm| alarm.code == "emergency"),
        "{alarms:?}"
    );
    let (mut window, _) = at(Address::PLAIN, 5, OPENS);
    if let Some(status) = window.model.status.as_mut() {
        status.alarms.clone_from(&alarms);
    }
    for size in [OPENS, size(760.0, 760.0, 657.0)] {
        let urgent = resized(&mut urgent_window, size);
        assert_eq!(
            emergency_not_as_decided(&urgent, true),
            Vec::<String>::new()
        );
        assert_eq!(named(&urgent), ["warmest", "alarms", "loop", "running"]);
        let calm = resized(&mut window, size);
        assert_eq!(emergency_not_as_decided(&calm, false), Vec::<String>::new());
        assert_eq!(named(&calm), named(&urgent), "{size:?}");
        assert!(
            (urgent.head.height() - calm.head.height()).abs() <= SAME,
            "the heads at {size:?}"
        );
        assert!(
            (urgent.band.height() - calm.band.height()).abs() <= SAME,
            "the bands at {size:?}"
        );
        for ((what, part), (_, same)) in urgent.parts.iter().zip(&calm.parts) {
            assert!(
                (part.width() - same.width()).abs() <= SAME,
                "{what} at {size:?}"
            );
            assert!(
                (part.height() - same.height()).abs() <= SAME,
                "{what} at {size:?}"
            );
        }
    }
}

/// "what the state has to say does not set the height of the hardware's
/// cards": at a page of 1180, an ordinary day against the machine of the
/// decision (`--mock-machine=boardless`), two bands of different heights
/// and the three cards as high and as empty in both.
#[test]
fn what_the_state_has_to_say_does_not_set_the_height_of_the_hardware_s_cards() {
    let (_, ordinary) = at(Address::PLAIN, 5, DRAWN);
    let (_, loud) = at(machine(MachineWord::Boardless), 5, DRAWN);
    assert_eq!(named(&loud), ["warmest", "alarms", "loop", "running"]);
    assert_eq!(not_side_by_side(&loud), Vec::<String>::new());
    assert!((loud.band.height() - ordinary.band.height()).abs() > SAME);
    for (card, was) in loud.cards.iter().zip(&ordinary.cards) {
        assert!(
            (card.rect.height() - was.rect.height()).abs() <= SAME,
            "{card:?} {was:?}"
        );
        assert!((card.empty - was.empty).abs() <= SAME, "{card:?} {was:?}");
    }
    assert_eq!(too_empty(&loud.cards, EMPTY), Vec::<String>::new());
    assert_eq!(loud.cycle, Some(true));
}

/// "a part with nothing to say leaves no column, and the others share its
/// room", at 1600 by 900: four parts with alarms waiting, two without the
/// service, three on an ordinary day, the loop then as wide as the alarms'
/// part and its own and the line between.
#[test]
fn a_part_with_nothing_to_say_leaves_no_column_and_the_others_share_its_room() {
    let (_, limited) = at(scenario(Scenario::Limited), 5, WIDE);
    assert_eq!(named(&limited), ["warmest", "alarms", "loop", "running"]);
    let width = |found: &Standing, what: &str| {
        found
            .parts
            .iter()
            .find(|(each, _)| *each == what)
            .map_or(f32::NAN, |(_, part)| part.width())
    };
    let (_, silent) = at(scenario(Scenario::Offline), 10, WIDE);
    assert_eq!(named(&silent), ["loop", "running"]);
    assert_eq!(not_side_by_side(&silent), Vec::<String>::new());
    assert_eq!(silent.cycle, None);
    let (_, ordinary) = at(Address::PLAIN, 5, WIDE);
    assert_eq!(named(&ordinary), ["warmest", "loop", "running"]);
    let wider = width(&ordinary, "loop");
    let shared = width(&limited, "alarms") + width(&limited, "loop") + 1.0;
    assert!((wider - shared).abs() <= 0.5, "{wider} against {shared}");
}

/// "the band's parts stand under one another below 900 px of the page, and
/// side by side from there": at 899 and 900 points of the page.
#[test]
fn the_band_s_parts_stand_under_one_another_below_900_of_the_page() {
    let (mut window, narrow) = at(scenario(Scenario::Limited), 5, size(1002.0, 760.0, 899.0));
    assert_eq!(named(&narrow), ["warmest", "alarms", "loop", "running"]);
    assert_eq!(not_under_one_another(&narrow), Vec::<String>::new());
    assert_ne!(not_side_by_side(&narrow), Vec::<String>::new());
    assert_eq!(narrow.cycle, Some(true));
    let wide = resized(&mut window, size(1003.0, 760.0, 900.0));
    assert_eq!(not_side_by_side(&wide), Vec::<String>::new());
    assert_ne!(not_under_one_another(&wide), Vec::<String>::new());
    assert_eq!(wide.cycle, Some(true));
    // Since ADR-0241 the loop's part holds four cards here, the two outputs
    // in trouble before the two held: side by side it is narrower than two
    // of them and stands them one under another, under one another it is
    // the page's width and stands them abreast - so the row is the taller
    // band now (790.72 against 632.23 on 2026-11-13), where it was the
    // shorter with the two held cards alone.
    assert!(wide.band.height() > narrow.band.height() + 60.0);
}

/// "a narrow window: the parts under one another and the emergency a tag in
/// the head over them", at 900 by 760 and 760 by 760.
#[test]
fn a_narrow_window_the_parts_under_one_another_and_the_emergency_a_tag() {
    let (mut window, _) = at(scenario(Scenario::Emergency), 5, OPENS);
    for narrow in [size(900.0, 760.0, 797.0), size(760.0, 760.0, 657.0)] {
        let found = resized(&mut window, narrow);
        let said = format!("{narrow:?}");
        assert!(
            (found.band.min.x - found.grid.min.x).abs() <= SAME,
            "{said}"
        );
        assert!(
            (found.band.max.x - found.grid.max.x).abs() <= SAME,
            "{said}"
        );
        assert_eq!(named(&found), ["warmest", "alarms", "loop", "running"]);
        assert_eq!(
            not_under_one_another(&found),
            Vec::<String>::new(),
            "{said}"
        );
        assert_eq!(
            emergency_not_as_decided(&found, true),
            Vec::<String>::new(),
            "{said}"
        );
        assert!(
            (found.parts[0].1.min.y - found.head.max.y).abs() <= SAME,
            "{said}"
        );
        assert_eq!(found.cycle, Some(true), "{said}");
        let abreast = if narrow.page >= 700.0 { 2 } else { 1 };
        assert_eq!(
            not_in_equal_parts(&found, abreast),
            Vec::<String>::new(),
            "{said}"
        );
        assert_eq!(
            too_empty(&found.cards, EMPTY),
            Vec::<String>::new(),
            "{said}"
        );
    }
}

/// "the hardware's three cards go two to a row at 700 px of the page and
/// all abreast at 900": one to a row at 699; at each width of the sweep the
/// count, nothing cut, the memory's form by its width and no card stretched
/// further than its row allows; what the processor's card needs of itself,
/// 337.9 under 1028 points of page and 318.0 from there, where its brand
/// fits beside its name and the glyph before it (968 before the glyph,
/// 2026-11-21); a third of a
/// thousand 325.3 with the ring beside its parts, a third of 900 292 with
/// the smaller ring, and half of 899 past 350.
#[test]
fn the_hardware_s_three_cards_go_two_to_a_row_at_700_and_all_abreast_at_900() {
    let (mut window, one) = at(Address::PLAIN, 5, size(802.0, 760.0, 699.0));
    assert_eq!(not_in_equal_parts(&one, 1), Vec::<String>::new());
    assert_eq!(counts(&one), [1, 1, 1]);
    for (width, page, abreast, rows, form) in [
        (803.0, 700.0, 2, &[2, 1][..], PARTS_BESIDE),
        (1002.0, 899.0, 2, &[2, 1][..], PROGRAMS_BESIDE),
        (1003.0, 900.0, 3, &[3][..], PARTS_BESIDE),
        (1070.0, 967.0, 3, &[3][..], PARTS_BESIDE),
        (1071.0, 968.0, 3, &[3][..], PARTS_BESIDE),
        (1092.0, 989.0, 3, &[3][..], PARTS_BESIDE),
        (1093.0, 990.0, 3, &[3][..], PARTS_BESIDE),
        (1103.0, 1000.0, 3, &[3][..], PARTS_BESIDE),
        (1130.0, 1027.0, 3, &[3][..], PARTS_BESIDE),
        (1131.0, 1028.0, 3, &[3][..], PARTS_BESIDE),
    ] {
        let found = resized(&mut window, size(width, 760.0, page));
        let said = format!("at {page} of the page");
        assert_eq!(
            not_in_equal_parts(&found, abreast),
            Vec::<String>::new(),
            "{said}"
        );
        assert_eq!(counts(&found), rows, "{said}");
        assert_eq!(found.cut, Vec::<String>::new(), "{said}");
        memory_as_decided(&found, form, &said);
        let narrow_third = abreast == 3 && page < 990.0;
        let most = if narrow_third {
            EMPTY_IN_A_NARROW_ROW
        } else {
            EMPTY
        };
        assert_eq!(
            empty_as_decided(&found, most),
            Vec::<String>::new(),
            "{said}"
        );
        let processor = &found.cards[0];
        let needs = processor.rect.height() - processor.empty;
        if abreast == 3 {
            let expected = if page < 1028.0 { 337.9 } else { 318.0 };
            assert!(
                (needs - expected).abs() <= 1.0,
                "{said}: the processor's card {needs:.1}"
            );
        }
        if (page - 1000.0).abs() < 0.5 {
            let memory = found.cards.last().expect("the memory's card");
            assert!((memory.rect.width() - 325.3).abs() <= 0.1, "{said}");
        }
    }
    let narrow = resized(&mut window, size(1003.0, 760.0, 900.0));
    assert!((narrow.cards[0].rect.width() - 292.0).abs() <= 0.1);
    let memory = narrow.memory.as_ref().expect("the memory's card");
    assert!(ring_beside(memory));
    assert_eq!((memory.ring, memory.figure), (96.0, 17.0));
    let half = resized(&mut window, size(1002.0, 760.0, 899.0));
    let memory = half.memory.as_ref().expect("the memory's card");
    assert!(memory.width >= 350.0, "{memory:?}");
    assert!(!ring_beside(memory));
    assert_eq!(memory_form(&half), PROGRAMS_BESIDE);
}

/// "four hardware cards keep two to a row until 1100 px of the page, where
/// nothing in them is cut or broken", in an emergency with the graphics of
/// the processor: two and two at 1099, four abreast of 266 at 1100 with
/// nothing cut short, the memory's card stacked and setting its row. The
/// four forced abreast at narrower pages from outside, the reason for the
/// number, has no counterpart here: nothing lays the row out but the rule.
#[test]
fn four_hardware_cards_keep_two_to_a_row_until_1100_of_the_page() {
    let address = Address {
        scenario: Scenario::Emergency,
        graphics: GraphicsWord::Integrated,
        ..Address::PLAIN
    };
    let (mut window, found) = at(address, 5, size(1362.0, 760.0, 1099.0));
    let names: Vec<&str> = found.cards.iter().map(|card| card.name.as_str()).collect();
    assert_eq!(
        names,
        ["Prozessor", "Grafik 1", "Grafik 2", "Arbeitsspeicher"]
    );
    assert_eq!(not_in_equal_parts(&found, 2), Vec::<String>::new());
    assert_eq!(counts(&found), [2, 2]);
    assert_eq!(found.cut, Vec::<String>::new());
    let abreast = resized(&mut window, size(1363.0, 760.0, 1100.0));
    assert_eq!(not_in_equal_parts(&abreast, 4), Vec::<String>::new());
    assert_eq!(counts(&abreast), [4]);
    assert!((abreast.cards[0].rect.width() - 266.0).abs() <= 0.1);
    assert_eq!(
        abreast.cut,
        Vec::<String>::new(),
        "readings cut short in a card of 266"
    );
    assert_eq!(abreast.clipped, 0);
    assert_eq!(
        empty_as_decided(&abreast, EMPTY_IN_A_NARROW_ROW),
        Vec::<String>::new()
    );
    let memory = abreast.memory.as_ref().expect("the memory's card");
    assert!(!ring_beside(memory));
    assert_eq!(memory_form(&abreast), STACKED);
}

/// "two graphics adapters: four cards in equal parts, and the memory's ring
/// beside its parts at either size" (`--mock-machine=two-adapters`): at a
/// page of 1180 a quarter of 286 with the smaller ring beside the parts, at
/// 1337 a quarter of 325.3 with the ring of 132, and two rows of two at the
/// size the window opens in.
#[test]
fn two_graphics_adapters_four_cards_in_equal_parts_and_the_ring_beside_its_parts() {
    let (mut window, found) = at(machine(MachineWord::TwoAdapters), 5, DRAWN);
    let names: Vec<&str> = found.cards.iter().map(|card| card.name.as_str()).collect();
    assert_eq!(
        names,
        ["Prozessor", "Grafik 1", "Grafik 2", "Arbeitsspeicher"]
    );
    assert_eq!(not_in_equal_parts(&found, 4), Vec::<String>::new());
    assert_eq!(counts(&found), [4]);
    assert!((found.cards[3].rect.width() - 286.0).abs() <= 0.5);
    let memory = found.memory.as_ref().expect("the memory's card");
    assert!(memory.width >= SMALL_RING_FROM, "{memory:?}");
    assert!(ring_beside(memory));
    assert_eq!((memory.ring, memory.figure), (96.0, 17.0));
    assert_eq!(memory_form(&found), PARTS_BESIDE);
    assert_eq!(found.clipped, 0);
    let wide = resized(&mut window, WIDE);
    assert_eq!(not_in_equal_parts(&wide, 4), Vec::<String>::new());
    assert!((wide.cards[3].rect.width() - 325.3).abs() <= 0.5);
    let memory = wide.memory.as_ref().expect("the memory's card");
    assert!(ring_beside(memory));
    assert_eq!((memory.ring, memory.figure), (132.0, 26.0));
    assert_eq!(memory_form(&wide), PARTS_BESIDE);
    assert_eq!(wide.clipped, 0);
    let opens = resized(&mut window, OPENS);
    assert_eq!(not_in_equal_parts(&opens, 2), Vec::<String>::new());
    assert_eq!(counts(&opens), [2, 2]);
}

/// "three graphics adapters: the fifth card starts a second row and keeps
/// its share" (`--mock-machine=three-adapters`), and the hour under it.
#[test]
fn three_graphics_adapters_the_fifth_card_starts_a_second_row_and_keeps_its_share() {
    let (_, found) = at(machine(MachineWord::ThreeAdapters), 5, WIDE);
    assert_eq!(found.cards.len(), 5);
    assert_eq!(counts(&found), [4, 1]);
    assert_eq!(not_in_equal_parts(&found, 4), Vec::<String>::new());
    let bottom = found
        .cards
        .iter()
        .map(|card| card.rect.max.y)
        .fold(f32::NEG_INFINITY, f32::max);
    assert!(
        found.hour.is_some_and(|hour| hour > bottom),
        "{:?}",
        found.hour
    );
}

/// "twelve columns at the limit: the page grows to 1600 px in the grid it
/// has, and three cards share the row in thirds": at 1865 by 1100 the band
/// across the page, its parts side by side, three cards of 525.3 and the
/// hour under them; at 3440 by 1300 the same page of 1600. The grid's
/// twelve tracks are no box here: the cards' shares are what they decide.
#[test]
fn at_the_limit_the_page_grows_to_1600_and_three_cards_share_the_row_in_thirds() {
    let (mut window, _) = at(Address::PLAIN, 5, WIDE);
    let wide = resized(&mut window, LIMIT);
    assert!((wide.band.min.x - wide.grid.min.x).abs() <= SAME);
    assert!((wide.band.max.x - wide.grid.max.x).abs() <= SAME);
    assert_eq!(not_side_by_side(&wide), Vec::<String>::new());
    assert_eq!(not_in_equal_parts(&wide, 3), Vec::<String>::new());
    assert_eq!(counts(&wide), [3]);
    assert!((wide.cards[0].rect.width() - 525.3).abs() <= 0.1);
    assert_eq!(too_empty(&wide.cards, EMPTY), Vec::<String>::new());
    let bottom = wide
        .cards
        .iter()
        .map(|card| card.rect.max.y)
        .fold(f32::NEG_INFINITY, f32::max);
    assert!(wide.hour.is_some_and(|hour| hour > bottom));
    let widest = resized(&mut window, size(3440.0, 1300.0, 1600.0));
    assert_eq!(not_in_equal_parts(&widest, 3), Vec::<String>::new());
}

/// The card of a drive on the overview, by the name in its head.
fn drive_card(window: &Window, model: &str) -> Rect {
    window
        .overview()
        .cards
        .iter()
        .filter(|card| card.which.starts_with("Drive"))
        .map(|card| card.rect)
        .find(|rect| {
            texts_in(&window.drawn(), *rect).iter().any(|each| {
                each.text
                    .as_deref()
                    .is_some_and(|text| text.contains(model))
            })
        })
        .unwrap_or_else(|| panic!("no card of {model}"))
}

/// The second column of the drive's card `card` - its life and its
/// activity -, where it has one, and whether it stands beside the ring.
fn second_of(window: &Window, card: Rect) -> Option<(Rect, bool)> {
    window
        .overview()
        .seconds
        .iter()
        .find(|second| card.contains(second.rect.center()))
        .map(|second| (second.rect, second.beside))
}

/// What of a drive's card stands outside it, which texts on one line lie on
/// each other or are cut short, the ring's box - its arcs taken together,
/// what the second column draws left out - and the box of the rows that
/// begin with `rows`.
fn inside_of(window: &Window, card: Rect, rows: &[&str]) -> (Vec<String>, Option<Rect>, Rect) {
    let drawn = window.drawn();
    let second = second_of(window, card).map_or(Rect::NOTHING, |(rect, _)| rect);
    let mut wrong = Vec::new();
    let inside: Vec<&Drawn> = drawn
        .iter()
        .filter(|each| {
            card.contains(each.rect.center())
                && each.rect.is_positive()
                && each.rect.width() <= card.width() + 1.0
                && each.rect.height() <= card.height() + 1.0
        })
        .collect();
    for each in &inside {
        if !card.expand(SAME).contains_rect(each.rect) {
            wrong.push(format!(
                "{:?} at {:?} outside the card",
                each.text, each.rect
            ));
        }
    }
    let texts: Vec<&&Drawn> = inside.iter().filter(|each| each.text.is_some()).collect();
    for (at, one) in texts.iter().enumerate() {
        if one.text.as_deref().is_some_and(|text| text.ends_with('…')) {
            wrong.push(format!("{:?} cut short", one.text));
        }
        for other in &texts[at + 1..] {
            if one.rect.intersects(other.rect.shrink(SAME))
                && (one.rect.center().y - other.rect.center().y).abs() < 4.0
            {
                wrong.push(format!("{:?} on {:?}", one.text, other.text));
            }
        }
    }
    let ring = inside
        .iter()
        .filter(|each| {
            each.text.is_none()
                && each.fill.is_none()
                && each.rect.width() > 20.0
                && each.rect.height() > 20.0
                && !second.contains(each.rect.center())
        })
        .map(|each| each.rect)
        .reduce(Rect::union);
    let listed = texts
        .iter()
        .filter(|each| {
            each.text
                .as_deref()
                .is_some_and(|text| rows.iter().any(|row| text.starts_with(row)))
        })
        .map(|each| each.rect)
        .reduce(Rect::union)
        .unwrap_or(Rect::NOTHING);
    (wrong, ring, listed)
}

/// "a drive's card says how full the drive is, as a ring that stays inside
/// the card", at the size the window opens in and in a narrow window: the
/// ring of 132 beside its rows or over them - beside where the card is half
/// the page -, nothing outside the card, no row's name and figure on each
/// other; the card reader without a medium with no card at all (asked for
/// on 2026-11-21).
#[test]
fn a_drive_s_card_says_how_full_the_drive_is_as_a_ring_inside_the_card() {
    let (mut window, _) = at(Address::PLAIN, 5, OPENS);
    for (width, height, beside) in [(1240.0, 760.0, true), (760.0, 900.0, false)] {
        window.resize(width, height);
        let said = format!("at {width}");
        let two = drive_card(&window, "Samsung SSD");
        let (wrong, ring, rows) = inside_of(
            &window,
            two,
            &["C:", "D:", "Frei", "Ohne Laufwerk", "Gesamt"],
        );
        assert_eq!(wrong, Vec::<String>::new(), "{said}");
        let ring = ring.unwrap_or_else(|| panic!("{said}: the first drive's ring"));
        assert!((ring.width() - 132.0).abs() <= 1.0, "{said}: {ring:?}");
        let by = rows.min.x >= ring.max.x && rows.min.y < ring.max.y;
        let over = rows.min.y >= ring.max.y;
        assert!(by || over, "{said}: {ring:?} {rows:?}");
        if beside {
            assert!(by, "{said}: the ring is not beside its rows");
        }
        let one = drive_card(&window, "WDC WD30");
        let (wrong, ring, _) = inside_of(&window, one, &[]);
        assert_eq!(wrong, Vec::<String>::new(), "{said}");
        assert!(ring.is_some(), "{said}");
        let texts: Vec<String> = texts_in(&window.drawn(), one)
            .iter()
            .filter_map(|each| each.text.clone())
            .collect();
        assert!(
            texts
                .iter()
                .any(|text| text.to_lowercase() == "laufwerk e:"),
            "{texts:?}"
        );
        // The card reader without a medium has no card (asked for on
        // 2026-11-21): two drives' cards, and "kein Medium" nowhere.
        let drives = window
            .overview()
            .cards
            .iter()
            .filter(|card| card.which.starts_with("Drive"))
            .count();
        assert_eq!(drives, 2, "{said}");
        let texts = words_in(&window, Rect::EVERYTHING);
        assert!(
            texts
                .iter()
                .all(|text| text.trim() != "kein Medium" && !text.contains("Generic STORAGE")),
            "{said}: {texts:?}"
        );
    }
}

/// The texts drawn in a box.
fn words_in(window: &Window, rect: Rect) -> Vec<String> {
    texts_in(&window.drawn(), rect)
        .iter()
        .filter_map(|each| each.text.clone())
        .collect()
}

/// "a second column beside the ring and its rows where the card is wide
/// enough for both, under them where it is not" (asked for on 2026-11-21):
/// in a window of 1780 by 900 - tiles of 752.5 - the NVMe drive's life and
/// activity beside its rows, as the window opens and in a narrow window
/// under them; at every size nothing outside the card and no text on
/// another, the ring 132 wide, the hard disk's activity and no life; and a
/// USB stick's card its ring, its rows and its activity - no temperature,
/// no life.
#[test]
fn a_drive_s_card_puts_its_life_and_activity_beside_its_rows_where_there_is_room() {
    let (mut window, _) = at(Address::PLAIN, 5, OPENS);
    for (width, height, beside) in [
        (1780.0, 900.0, true),
        (1240.0, 760.0, false),
        (810.0, 900.0, false),
    ] {
        window.resize(width, height);
        let said = format!("at {width}");
        let card = drive_card(&window, "Samsung SSD");
        let (wrong, ring, rows) = inside_of(
            &window,
            card,
            &["C:", "D:", "Frei", "Ohne Laufwerk", "Gesamt", "Temperatur"],
        );
        assert_eq!(wrong, Vec::<String>::new(), "{said}");
        let ring = ring.unwrap_or_else(|| panic!("{said}: the first drive's ring"));
        assert!((ring.width() - 132.0).abs() <= 1.0, "{said}: {ring:?}");
        let (second, standing) =
            second_of(&window, card).unwrap_or_else(|| panic!("{said}: no second column"));
        assert_eq!(standing, beside, "{said}");
        assert!(card.contains_rect(second), "{said}: {second:?} {card:?}");
        if beside {
            assert!(
                second.min.x > rows.max.x && second.min.y < ring.max.y,
                "{said}: {second:?} {rows:?} {ring:?}"
            );
        } else {
            assert!(
                second.min.y > rows.max.y.max(ring.max.y),
                "{said}: {second:?} {rows:?} {ring:?}"
            );
        }
        let texts = words_in(&window, second);
        for text in ["LEBENSDAUER", "AKTIVITÄT"] {
            assert!(texts.iter().any(|each| each == text), "{said}: {texts:?}");
        }
        let disk = drive_card(&window, "WDC WD30");
        let (wrong, ring, _) = inside_of(&window, disk, &[]);
        assert_eq!(wrong, Vec::<String>::new(), "{said}");
        assert!(ring.is_some(), "{said}");
        let texts = words_in(&window, disk);
        assert!(texts.iter().any(|each| each == "AKTIVITÄT"), "{texts:?}");
        assert!(!texts.iter().any(|each| each == "LEBENSDAUER"), "{texts:?}");
    }
    let stick = Address {
        drive: DriveWord::Stick,
        ..Address::PLAIN
    };
    let (window, _) = at(stick, 5, OPENS);
    let card = drive_card(&window, "USB DISK");
    let (wrong, ring, _) = inside_of(&window, card, &[]);
    assert_eq!(wrong, Vec::<String>::new());
    assert!(ring.is_some(), "the stick's ring");
    let texts = words_in(&window, card);
    for text in ["LAUFWERK F:", "Belegt", "Gesamt", "AKTIVITÄT", "Lesen"] {
        assert!(texts.iter().any(|each| each == text), "{text}: {texts:?}");
    }
    for text in ["Temperatur", "LEBENSDAUER", "kein Medium"] {
        assert!(
            !texts.iter().any(|each| each.trim() == text),
            "{text}: {texts:?}"
        );
    }
}

/// One of the loop's cards: its name for a screen reader and its box.
fn outputs_of(window: &Window) -> (Rect, Vec<(String, Rect)>) {
    let speech = window.state.speech;
    let list = window.find(Role::List, speech.regulation_outputs()).rect;
    let cards = window
        .under(Role::List, speech.regulation_outputs())
        .into_iter()
        .filter(|each| each.role == Role::Button && each.name.ends_with(" öffnen"))
        .map(|each| (each.name, each.rect))
        .collect();
    (list, cards)
}

/// "the loop's part draws a card per output it holds, side by side across
/// it and wrapping inside it", at 1240 by 760, 1745 by 900 and 760 by 760:
/// as many cards as the header's light says the loop holds, each at least
/// 184 wide and its hour drawn where it is 350 wide or more and in no
/// narrower card, the first row as wide as the part, a second card beside
/// the first wherever two have room, nothing painted past a card's edge,
/// the curve a card follows never cut past reading and the dot only where
/// its words stand beside the name, and every row's figures on one foot.
/// The band's list is the made-up service's; no outputs are put into it
/// from outside.
#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the probes of the loop's cards, in one walk"
)]
fn the_loop_s_part_draws_a_card_per_output_it_holds_side_by_side_and_wrapping() {
    let (mut window, _) = at(Address::PLAIN, 5, OPENS);
    for (width, height, page) in [
        (1240.0, 760.0, 977.0),
        (1745.0, 900.0, 1482.0),
        (760.0, 760.0, 657.0),
    ] {
        let found = resized(&mut window, size(width, height, page));
        let said = format!("at {width} by {height}");
        let drawn = window.drawn();
        // The light in the header: "4 von 5 geregelt".
        let held = drawn
            .iter()
            .filter_map(|each| each.text.as_deref())
            .find_map(|text| {
                let (count, rest) = text.split_once(" von ")?;
                rest.ends_with("geregelt")
                    .then(|| count.parse::<usize>().ok())?
            })
            .unwrap_or_else(|| panic!("{said}: the header's light"));
        let (list, cards) = outputs_of(&window);
        assert_eq!(cards.len(), held, "{said}");
        let part = found
            .parts
            .iter()
            .find(|(what, _)| *what == "loop")
            .map(|(_, part)| *part)
            .expect("the loop's part");
        assert!(part.contains_rect(list), "{said}: the list in its part");
        let gap = crate::look::SPACE[3];
        let top = cards[0].1.min.y;
        let first: Vec<&(String, Rect)> = cards
            .iter()
            .filter(|(_, rect)| (rect.min.y - top).abs() <= SAME)
            .collect();
        #[expect(clippy::cast_precision_loss, reason = "a handful of cards")]
        let across = first.iter().map(|(_, rect)| rect.width()).sum::<f32>()
            + (first.len() - 1) as f32 * gap;
        assert!(
            (across - list.width()).abs() <= 1.0,
            "{said}: the first row {across:.1} of {:.1}",
            list.width()
        );
        if list.width() >= 2.0 * 184.0 + gap {
            assert!(
                (cards[1].1.min.y - top).abs() <= SAME,
                "{said}: the second beside the first"
            );
        }
        let mut feet: Vec<(f32, f32)> = Vec::new();
        for (name, card) in &cards {
            let inside: Vec<&Drawn> = drawn
                .iter()
                .filter(|each| {
                    card.contains(each.rect.center())
                        && each.rect.is_positive()
                        && each.rect.width() <= card.width() + 1.0
                        && each.rect.height() <= card.height() + 1.0
                })
                .collect();
            assert!(
                card.width() >= 184.0 - SAME,
                "{said}, {name}: {:.1} wide",
                card.width()
            );
            for each in &inside {
                assert!(
                    card.expand(SAME).contains_rect(each.rect),
                    "{said}, {name}: {:?} past the card's edge",
                    each.text
                );
            }
            // The hour: what is painted in the card's right half that is
            // no text, the card's own edge apart.
            let hour = inside
                .iter()
                .filter(|each| {
                    each.text.is_none()
                        && each.rect.min.x > card.center().x
                        && each.rect.height() > 4.0
                        && each.rect.width() < card.width() - 2.0
                })
                .map(|each| each.rect)
                .reduce(Rect::union);
            if card.width() >= 350.0 + SAME {
                assert!(
                    hour.is_some_and(|hour| hour.width() >= 120.0 - SAME),
                    "{said}, {name}: {hour:?}"
                );
            }
            if card.width() < 350.0 - SAME {
                assert_eq!(hour, None, "{said}, {name}: an hour in a narrow card");
            }
            // The curve: "folgt" whole, and two letters' room of its name.
            let texts = texts_in(&drawn, *card);
            let follows = texts
                .iter()
                .find(|each| each.text.as_deref() == Some("folgt"));
            if let Some(follows) = follows {
                let link = texts
                    .iter()
                    .filter(|each| {
                        (each.rect.center().y - follows.rect.center().y).abs() < 3.0
                            && each.rect.min.x > follows.rect.max.x
                    })
                    .min_by(|a, b| a.rect.min.x.total_cmp(&b.rect.min.x))
                    .unwrap_or_else(|| panic!("{said}, {name}: the curve's name"));
                assert!(
                    link.boxed.width() >= 2.0 * crate::look::size::NOTE - SAME
                        || !link.text.as_deref().is_some_and(|text| text.ends_with('…')),
                    "{said}, {name}: the curve's name {:?}",
                    link.text
                );
                let dot = texts.iter().any(|each| each.text.as_deref() == Some("·"));
                let under = follows.rect.min.y > texts[0].rect.max.y;
                assert_ne!(dot, under, "{said}, {name}: the dot");
            }
            let duty = texts
                .iter()
                .filter(|each| {
                    each.text
                        .as_deref()
                        .is_some_and(|text| text.ends_with('%') || text == "–")
                })
                .map(|each| each.rect.max.y)
                .fold(f32::NEG_INFINITY, f32::max);
            feet.push((card.min.y, duty));
        }
        for (top, foot) in &feet {
            for (other_top, other_foot) in &feet {
                if (top - other_top).abs() <= SAME {
                    assert!(
                        (foot - other_foot).abs() <= SAME,
                        "{said}: the figures of a row"
                    );
                }
            }
        }
    }
}

// The engines on a unit's card and the rates on the interfaces' card, the
// readings chosen and written into the model.

/// Readings written into the model by sensor, and a frame that draws them.
fn read(window: &mut Window, readings: &[(&str, Option<f64>)]) {
    for (id, value) in readings {
        let at = window
            .model
            .sensors
            .iter()
            .position(|sensor| sensor.id == *id)
            .unwrap_or_else(|| panic!("no {id} in the layout"));
        window.model.now[at] = *value;
    }
    window.run(2);
}

/// The overview with the graphics of the processor (`opened`).
fn integrated() -> Window {
    let (window, _) = at(
        Address {
            graphics: GraphicsWord::Integrated,
            ..Address::PLAIN
        },
        5,
        OPENS,
    );
    window
}

/// The card of the unit in the processor: the first of the adapters'.
fn unit_card(window: &Window) -> Rect {
    window
        .overview()
        .cards
        .iter()
        .find(|card| card.which == "Graphics(0)")
        .map(|card| card.rect)
        .expect("the unit's card")
}

/// One engine's row: its name, its bar's track and its figure.
#[derive(Debug, Clone)]
struct Engine {
    name: Rect,
    bar: Rect,
    figure: Rect,
    clipped: bool,
}

/// The engines on the unit's card: each row's track - a field of
/// `bg_sunken` 4 points high -, the name left of it and the figure right
/// of it on its line.
fn engines_of(window: &Window) -> Vec<Engine> {
    let card = unit_card(window);
    let drawn = window.drawn();
    let sunken = window.state.palette().bg_sunken;
    let texts = texts_in(&drawn, card);
    let mut rows: Vec<Engine> = drawn
        .iter()
        .filter(|each| {
            each.fill == Some(sunken)
                && card.contains(each.rect.center())
                && (each.rect.height() - 4.0).abs() <= 1.0
        })
        .filter_map(|track| {
            let line = |each: &&&Drawn| (each.rect.center().y - track.rect.center().y).abs() < 6.0;
            let name = texts
                .iter()
                .filter(line)
                .filter(|each| each.rect.max.x <= track.rect.min.x)
                .max_by(|a, b| a.rect.max.x.total_cmp(&b.rect.max.x))?;
            let figure = texts
                .iter()
                .filter(line)
                .find(|each| each.rect.min.x >= track.rect.max.x)?;
            Some(Engine {
                name: name.rect,
                bar: track.rect,
                figure: figure.boxed,
                clipped: name.text.as_deref().is_some_and(|text| text.ends_with('…')),
            })
        })
        .collect();
    rows.sort_by(|a, b| a.bar.min.y.total_cmp(&b.bar.min.y));
    rows
}

/// The four engines the card lists (`ENGINES`).
const ENGINES: [&str; 4] = [
    "gpu/intel/0/load/3d",
    "gpu/intel/0/load/node-1",
    "gpu/intel/0/load/video-decode",
    "gpu/intel/0/load/video-decode-2",
];

/// The engines read these loads.
fn engines_read(window: &mut Window, loads: [f64; 4]) -> Vec<Engine> {
    let readings: Vec<(&str, Option<f64>)> = ENGINES
        .iter()
        .zip(loads)
        .map(|(id, load)| (*id, Some(load)))
        .collect();
    read(window, &readings);
    engines_of(window)
}

/// "the narrowest a unit's card is drawn abreast: the bars still end where
/// they ended, and what the room costs": four cards abreast at 1100 of the
/// page, the unit's 266 wide; every engine under ten and then one at
/// "100,0 %", and no bar begins or ends elsewhere, none under its 24
/// points, none under its figure, no name cut short.
#[test]
fn the_narrowest_a_unit_s_card_is_drawn_abreast_the_bars_still_end_where_they_ended() {
    let mut window = integrated();
    let _ = resized(&mut window, size(1363.0, 760.0, 1100.0));
    assert!((unit_card(&window).width() - 266.0).abs() <= 0.1);
    let low = engines_read(&mut window, [7.2, 0.0, 3.1, 0.4]);
    let full = engines_read(&mut window, [100.0, 0.0, 3.1, 0.4]);
    assert_eq!(low.len(), 4, "{low:#?}");
    assert_eq!(full.len(), 4, "{full:#?}");
    for (was, row) in low.iter().zip(&full) {
        assert!(
            (row.bar.max.x - was.bar.max.x).abs() <= SAME,
            "{row:?} {was:?}"
        );
        assert!(
            (row.bar.min.x - was.bar.min.x).abs() <= SAME,
            "{row:?} {was:?}"
        );
        assert!(row.bar.width() >= 24.0 - SAME, "{row:?}");
        assert!(
            row.bar.max.x < full[0].figure.min.x,
            "{row:?}: on its figure"
        );
        assert!(!row.clipped, "{row:?}: its name cut short");
        assert!(row.name.max.x <= row.bar.min.x, "{row:?}");
    }
}

/// "what else a unit's card reads moves nothing: the headline, and the
/// readings at its foot": the load from 7,2 to 100,0, the power and the
/// memory from their shortest to their longest, and the headline's figure
/// and both readings at the foot begin and end where they did.
#[test]
fn what_else_a_unit_s_card_reads_moves_nothing() {
    let mut window = integrated();
    let foot = |window: &Window, figures: [&str; 2]| -> Vec<Rect> {
        let drawn = window.drawn();
        let texts = texts_in(&drawn, unit_card(window));
        figures
            .iter()
            .map(|figure| {
                texts
                    .iter()
                    .find(|each| each.text.as_deref() == Some(*figure))
                    .unwrap_or_else(|| panic!("no {figure}"))
                    .boxed
            })
            .collect()
    };
    let headline = |window: &Window, figure: &str| -> f32 {
        let drawn = window.drawn();
        texts_in(&drawn, unit_card(window))
            .iter()
            .find(|each| each.text.as_deref() == Some(figure))
            .unwrap_or_else(|| panic!("no {figure}"))
            .boxed
            .min
            .x
    };
    let mib = 1024.0 * 1024.0;
    read(
        &mut window,
        &[
            ("gpu/intel/0/load/total", Some(7.2)),
            ("gpu/intel/0/power/gt", Some(0.4)),
            ("gpu/intel/0/data/dedicated-used", Some(99.0 * mib)),
        ],
    );
    let began = headline(&window, "7,2");
    let low = foot(&window, ["0,4 W", "99 MiB"]);
    read(
        &mut window,
        &[
            ("gpu/intel/0/load/total", Some(100.0)),
            ("gpu/intel/0/power/gt", Some(112.5)),
            ("gpu/intel/0/data/dedicated-used", Some(1024.0 * mib - 1.0)),
        ],
    );
    assert!((headline(&window, "100,0") - began).abs() <= SAME);
    let high = foot(&window, ["112,5 W", "1.024 MiB"]);
    // A track of equal width per reading, each a name over its figure: the
    // figure begins where its track does, whatever it says.
    for (was, now) in low.iter().zip(&high) {
        assert!((now.min.x - was.min.x).abs() <= SAME, "{was:?} {now:?}");
    }
}

/// One half of an interface's line: the word before the figure, and the
/// figure.
#[derive(Debug, Clone, Copy)]
struct Half {
    word: Rect,
    figure: Rect,
}

/// The interfaces' card.
fn network_card(window: &Window) -> Rect {
    window
        .overview()
        .cards
        .iter()
        .find(|card| card.which == "Network")
        .map(|card| card.rect)
        .expect("the interfaces' card")
}

/// Every line of the interfaces' card: "Empfangen" and "Gesendet", each
/// with the figure after it.
fn lines_of(window: &Window) -> Vec<(Half, Half)> {
    let card = network_card(window);
    let drawn = window.drawn();
    let texts = texts_in(&drawn, card);
    let half = |word: &&Drawn| -> Half {
        let figure = texts
            .iter()
            .filter(|each| {
                (each.rect.center().y - word.rect.center().y).abs() < 4.0
                    && each.rect.min.x > word.rect.max.x
            })
            .min_by(|a, b| a.rect.min.x.total_cmp(&b.rect.min.x))
            .map_or(Rect::NOTHING, |each| each.boxed);
        Half {
            word: word.boxed,
            figure,
        }
    };
    let into: Vec<Half> = texts
        .iter()
        .filter(|each| each.text.as_deref() == Some("Empfangen"))
        .map(half)
        .collect();
    let out: Vec<Half> = texts
        .iter()
        .filter(|each| each.text.as_deref() == Some("Gesendet"))
        .map(half)
        .collect();
    into.into_iter().zip(out).collect()
}

/// Whether the two halves of a line stand side by side.
fn side_by_side(line: &(Half, Half)) -> bool {
    (line.1.word.min.y - line.0.word.min.y).abs() <= SAME && line.1.word.min.x > line.0.figure.min.x
}

/// The overview with the graphics of the processor and the wireless
/// interface connected: two lines on the network card.
fn integrated_on_air() -> Window {
    let (window, _) = at(
        Address {
            graphics: GraphicsWord::Integrated,
            wifi: WifiWord::Connected,
            ..Address::PLAIN
        },
        5,
        OPENS,
    );
    window
}

/// "the two halves of a line fit or part by the card's width alone", at 700
/// points of the page, in a window of 760 and in one of 380:
/// the wired line's received rate walked from five kibibytes through every
/// length and unit, both lines laid out the same way at every reading -
/// the wireless one connected and reading nothing now, its rates dashes -,
/// "Gesendet" where it began, every half inside the card and, under one
/// another, the second half where the first begins and under it.
#[test]
fn the_two_halves_of_a_line_fit_or_part_by_the_card_s_width_alone() {
    let kib = 1024.0;
    let mib = kib * 1024.0;
    let gib = mib * 1024.0;
    let mut window = integrated_on_air();
    for narrow in [
        size(803.0, 760.0, 700.0),
        size(760.0, 760.0, 657.0),
        size(380.0, 760.0, 277.0),
    ] {
        let _ = resized(&mut window, narrow);
        let said = format!("at {} of the page", narrow.page);
        let rates = |window: &mut Window, into: f64| {
            read(
                window,
                &[
                    ("network/0/throughput/in", Some(into)),
                    ("network/0/throughput/out", Some(3.0 * kib)),
                    ("network/1/throughput/in", None),
                    ("network/1/throughput/out", None),
                ],
            );
            lines_of(window)
        };
        let low = rates(&mut window, 5.0 * kib);
        assert_eq!(low.len(), 2, "{said}: {low:?}");
        let beside = side_by_side(&low[0]);
        let card = network_card(&window);
        for into in [
            105.0 * kib,
            1023.0 * kib,
            64.0,
            2.4 * mib,
            117.3 * mib,
            gib - 1.0,
            1.2 * gib,
            5.0 * kib,
        ] {
            let lines = rates(&mut window, into);
            let at = format!("{said}, receiving {into}");
            assert!(
                lines.iter().all(|line| side_by_side(line) == beside),
                "{at}"
            );
            assert!(
                (lines[0].1.word.min.x - low[0].1.word.min.x).abs() <= SAME,
                "{at}: \"Gesendet\" moved"
            );
            for line in &lines {
                for half in [line.0, line.1] {
                    assert!(half.figure.is_positive(), "{at}: {half:?}");
                    assert!(
                        half.figure.max.x <= card.max.x - 12.0 + SAME,
                        "{at}: {half:?} runs out of the card"
                    );
                    assert!(
                        half.word.min.x >= card.min.x + 12.0 - SAME,
                        "{at}: {half:?}"
                    );
                }
                if side_by_side(line) {
                    assert!(line.0.figure.max.x < line.1.word.min.x, "{at}: {line:?}");
                } else {
                    assert!(
                        (line.1.word.min.x - line.0.word.min.x).abs() <= SAME,
                        "{at}: {line:?}"
                    );
                    assert!(
                        line.1.word.min.y >= line.0.word.max.y - SAME,
                        "{at}: {line:?}"
                    );
                }
            }
        }
        assert!(
            sideways(&window).is_empty(),
            "{said}: {:#?}",
            sideways(&window)
        );
    }
}

/// What of the network card stands outside it, and which texts on one line
/// lie on each other or are cut short (`inside_of` without a ring).
fn network_wrong(window: &Window) -> Vec<String> {
    inside_of(window, network_card(window), &[]).0
}

/// The hours on the network card, each by its interface, its box and
/// whether it stands beside its line.
fn hours_of(window: &Window) -> Vec<(String, Rect, bool)> {
    window
        .overview()
        .hours
        .iter()
        .map(|hour| (hour.interface.clone(), hour.rect, hour.beside))
        .collect()
}

/// "the last hour of both directions in a second column beside the
/// interface's name and rates where the card is wide enough, under them
/// where it is not, as the drive card does" (asked for on 2026-11-22): with
/// the wireless interface connected, in a window of 1780 by 900 - tiles of
/// 752.5 - both hours beside their lines, in the window as it opens and in
/// a narrow one under them; at every size the hour inside the card, its
/// heading and its time said, the wireless line's standard, channel and
/// signal, nothing outside the card and no text on another.
#[test]
fn the_network_card_puts_each_hour_beside_its_line_where_there_is_room() {
    let (mut window, _) = at(
        Address {
            wifi: WifiWord::Connected,
            ..Address::PLAIN
        },
        5,
        OPENS,
    );
    for (width, height, beside) in [
        (1780.0, 900.0, true),
        (1240.0, 760.0, false),
        (810.0, 900.0, false),
    ] {
        window.resize(width, height);
        let said = format!("at {width}");
        let card = network_card(&window);
        assert_eq!(network_wrong(&window), Vec::<String>::new(), "{said}");
        let hours = hours_of(&window);
        assert_eq!(
            hours
                .iter()
                .map(|(key, ..)| key.as_str())
                .collect::<Vec<_>>(),
            ["network/0", "network/1"],
            "{said}"
        );
        let texts = words_in(&window, card);
        for (key, hour, standing) in &hours {
            assert_eq!(*standing, beside, "{said}: {key}");
            assert!(card.contains_rect(*hour), "{said}: {key} {hour:?} {card:?}");
            let inside = words_in(&window, *hour);
            for text in ["LETZTE STUNDE", "vor 60 min", "jetzt"] {
                assert!(
                    inside.iter().any(|each| each == text),
                    "{said}: {key} {inside:?}"
                );
            }
        }
        for text in [
            "Wi-Fi 6 oder 6E",
            "Kanal 116",
            "574 / 480 Mbit/s",
            "1.000 Mbit/s",
        ] {
            assert!(
                texts.iter().any(|each| each == text),
                "{said}: {text} {texts:?}"
            );
        }
        assert!(
            texts
                .iter()
                .any(|each| each.starts_with("Signal ") && each.ends_with(" dBm")),
            "{said}: {texts:?}"
        );
        assert!(
            !texts.iter().any(|each| each.starts_with("Nicht verbunden")),
            "{said}: {texts:?}"
        );
    }
}

/// "Interfaces nothing is plugged into are gathered in one line at the
/// foot of the card" (decided on 2026-11-22), in the window as it opens:
/// the made-up machine's wireless interface not connected is named in the
/// card's last line, in the faint ink, and has no line of dashes and no
/// hour; the wired one keeps its line and its hour.
#[test]
fn the_network_card_names_the_interface_nothing_is_plugged_into_in_its_last_line() {
    let (window, _) = at(Address::PLAIN, 5, OPENS);
    assert_eq!(network_wrong(&window), Vec::<String>::new());
    let card = network_card(&window);
    let drawn = window.drawn();
    let texts = texts_in(&drawn, card);
    let foot = texts
        .iter()
        .find(|each| each.text.as_deref() == Some("Nicht verbunden: WLAN"))
        .unwrap_or_else(|| panic!("no foot line in {:?}", words_in(&window, card)));
    let lowest = texts
        .iter()
        .map(|each| each.rect.max.y)
        .fold(f32::NEG_INFINITY, f32::max);
    assert!((foot.rect.max.y - lowest).abs() <= SAME, "{foot:?}");
    let words = words_in(&window, card);
    assert_eq!(words.iter().filter(|each| *each == "Empfangen").count(), 1);
    assert_eq!(
        words.iter().filter(|each| each.contains("WLAN")).count(),
        1,
        "{words:?}"
    );
    let hours = hours_of(&window);
    assert_eq!(
        hours
            .iter()
            .map(|(key, ..)| key.as_str())
            .collect::<Vec<_>>(),
        ["network/0"]
    );
}

// The battery in the band (ADR-0276).

/// The made-up machine with `battery` (`--mock-battery=`), on an ordinary
/// day.
fn with(battery: BatteryWord) -> Address {
    Address {
        battery,
        ..Address::PLAIN
    }
}

/// The part named `what`, where the band laid one.
fn part(found: &Standing, what: &str) -> Option<Rect> {
    found
        .parts
        .iter()
        .find(|(each, _)| *each == what)
        .map(|(_, rect)| *rect)
}

/// The battery's part.
fn battery_part(found: &Standing) -> Rect {
    part(found, "battery").unwrap_or_else(|| panic!("no battery's part in {:?}", named(found)))
}

/// The bar in a box (`bar_in`): the track, `TRACK` high as the page's bar
/// is, and the share of it filled in the palette's first step, each by its
/// box, where there is one.
fn bar_in(window: &Window, rect: Rect) -> Option<(Rect, Option<Rect>)> {
    let drawn = window.drawn();
    let palette = window.state.palette();
    let flat = |each: &&Drawn| {
        each.text.is_none()
            && (each.rect.height() - crate::pages::network::parts::TRACK).abs() <= SAME
            && rect.contains(each.rect.center())
    };
    let track = drawn
        .iter()
        .filter(flat)
        .filter(|each| each.fill == Some(palette.line))
        .map(|each| each.rect)
        .next()?;
    let filled = drawn
        .iter()
        .filter(flat)
        .filter(|each| each.fill == Some(palette.series[0]))
        .map(|each| each.rect)
        .next();
    Some((track, filled))
}

/// The charge level the made-up machine reads now for the battery at
/// `prefix`, as the band writes it: its figure, without the unit.
fn level_said(window: &Window, prefix: &str) -> (f64, String) {
    let level = crate::pages::overview::figures::Lookup::of(&window.model)
        .now(Some(&format!("{prefix}/level/charge")))
        .expect("the battery reads its level");
    (level, window.state.speech.reading(Some(level), "level"))
}

/// Where the battery's part stands in the row (ADR-0277): `Some(true)`
/// beside the warmest reading - the next column, as high as the row -,
/// `Some(false)` under it - in its column and at its width, a line between
/// the two -, `None` anywhere else.
fn battery_beside(found: &Standing) -> Option<bool> {
    let warmest = part(found, "warmest")?;
    let battery = part(found, "battery")?;
    let beside = (battery.min.y - warmest.min.y).abs() <= SAME
        && (battery.max.y - warmest.max.y).abs() <= SAME
        && (battery.min.x - (warmest.max.x + 1.0)).abs() <= SAME;
    let under = (battery.min.x - warmest.min.x).abs() <= SAME
        && (battery.width() - warmest.width()).abs() <= SAME
        && (battery.min.y - (warmest.max.y + 1.0)).abs() <= SAME;
    if beside {
        Some(true)
    } else if under {
        Some(false)
    } else {
        None
    }
}

/// The band's row with the warmest reading's column taken as one part
/// where the battery's stands under it, for the probes of a row.
fn as_a_row(found: &Standing) -> Standing {
    let mut row = found.clone();
    if battery_beside(found) == Some(false) {
        let battery = battery_part(found);
        row.parts.retain(|(what, _)| *what != "battery");
        for (what, rect) in &mut row.parts {
            if *what == "warmest" {
                *rect = rect.union(battery);
            }
        }
    }
    row
}

/// How many columns the loop's cards stand in: the cards of its first row.
fn loop_columns(window: &Window) -> usize {
    let (_, cards) = outputs_of(window);
    let top = cards
        .iter()
        .map(|(_, card)| card.min.y)
        .fold(f32::INFINITY, f32::min);
    cards
        .iter()
        .filter(|(_, card)| (card.min.y - top).abs() <= SAME)
        .count()
}

/// ADR-0276, as ADR-0277 leaves them: the battery's part right after the
/// warmest reading and before the alarms, the loop and the profile, beside it
/// or under it; no part on a desktop, the band as it is. At the size the window
/// opens in, a wide one and the page at its limit, with alarms waiting and
/// without: the parts in their order and the row filling the band; and without
/// a battery no part and no "AKKU" in the band.
#[test]
fn the_battery_follows_the_warmest_reading_and_a_desktop_has_none() {
    for (address, parts) in [
        (
            with(BatteryWord::Notebook),
            &["warmest", "battery", "loop", "running"][..],
        ),
        (
            Address {
                scenario: Scenario::Limited,
                ..with(BatteryWord::Notebook)
            },
            &["warmest", "battery", "alarms", "loop", "running"][..],
        ),
        (with(BatteryWord::None), &["warmest", "loop", "running"][..]),
    ] {
        let (mut window, _) = at(address, 5, OPENS);
        for size in [OPENS, WIDE, LIMIT] {
            let found = resized(&mut window, size);
            let said = format!("{:?} at {}", address.battery, size.width);
            assert_eq!(named(&found), parts, "{said}");
            assert_eq!(
                not_side_by_side(&as_a_row(&found)),
                Vec::<String>::new(),
                "{said}"
            );
            assert_eq!(
                battery_beside(&found).is_some(),
                address.battery != BatteryWord::None,
                "{said}"
            );
            let caps = words_in(&window, found.band);
            assert_eq!(
                caps.iter().any(|text| text == "AKKU"),
                address.battery != BatteryWord::None,
                "{said}: {caps:?}"
            );
            assert!(sideways(&window).is_empty(), "{said}");
        }
    }
}

/// ADR-0276: "the charge level large, a bar of it under the figure, the state
/// in words, "Kritisch" where Windows says so, the time left only while it
/// discharges and Windows knows one. The rate, the wear and the cycles stay on
/// the page." On mains and charging, unplugged, and nearly empty and critical:
/// what is written in the part, in its order, the figure at the big readings'
/// size, and the bar under it, as wide as the part less its padding and filled
/// by the level.
#[test]
fn the_battery_s_part_says_its_level_with_a_bar_its_state_and_its_time_left_only_while_discharging()
{
    for (battery, doing, left) in [
        (BatteryWord::Notebook, "Lädt", false),
        (BatteryWord::Discharging, "Entlädt", true),
        (BatteryWord::Critical, "Entlädt · Kritisch", true),
    ] {
        let (window, found) = at(with(battery), 5, OPENS);
        let said = format!("{battery:?}");
        let rect = battery_part(&found);
        let (level, figure) = level_said(&window, "battery/0");
        let texts = words_in(&window, rect);
        let mut expected = vec!["AKKU".to_owned(), figure.clone(), "%".to_owned()];
        expected.push(doing.to_owned());
        assert_eq!(texts.get(..4), Some(&expected[..]), "{said}");
        assert_eq!(texts.len(), if left { 5 } else { 4 }, "{said}: {texts:?}");
        if left {
            assert!(
                texts.last().is_some_and(|text| text.starts_with("noch ")),
                "{said}: {texts:?}"
            );
        }
        // Nothing of what the page says beyond it.
        assert!(
            texts
                .iter()
                .all(|text| !text.contains(" mit ") && !text.contains("Wh")),
            "{said}: {texts:?}"
        );
        let drawn = window.drawn();
        let big = texts_in(&drawn, rect)
            .into_iter()
            .find(|each| each.text.as_deref() == Some(figure.as_str()))
            .expect("the figure");
        assert!((big.size - crate::look::size::BIG).abs() < 0.01, "{said}");
        let (track, filled) = bar_in(&window, rect).expect("a bar");
        assert!(
            track.min.y > big.rect.max.y,
            "{said}: the bar under the figure"
        );
        assert!(
            (track.width() - (rect.width() - 24.0)).abs() <= SAME,
            "{said}: {track:?} in {rect:?}"
        );
        #[expect(clippy::cast_possible_truncation, reason = "a share of a bar")]
        let share = (level / 100.0) as f32;
        let filled = filled.expect("the share filled");
        assert!(
            (filled.width() - track.width() * share).abs() <= 1.0,
            "{said}: {filled:?} of {track:?} at {level}"
        );
    }
}

/// ADR-0276: "one line each in the same part - "Akku 1 78,9 %", "Akku 2 64,0 %" -
/// each with its state; the large figure only where there is one battery."
/// Two batteries, the notebook's charging and a second on mains: under "AKKU"
/// each battery's name and level on a line, its state under it; nothing at the
/// big readings' size and no bar.
#[test]
fn several_batteries_stand_a_line_each_with_their_state_and_no_large_figure() {
    let (window, found) = at(with(BatteryWord::Two), 5, OPENS);
    let rect = battery_part(&found);
    let (_, first) = level_said(&window, "battery/0");
    let (_, second) = level_said(&window, "battery/1");
    assert_eq!(
        words_in(&window, rect),
        [
            "AKKU".to_owned(),
            "Akku 1".to_owned(),
            format!("{first} %"),
            "Lädt".to_owned(),
            "Akku 2".to_owned(),
            format!("{second} %"),
            "Netzbetrieb, lädt nicht".to_owned(),
        ]
    );
    let drawn = window.drawn();
    let texts = texts_in(&drawn, rect);
    // Each name and its level on one line, the level at the line's end.
    for (name, level) in [("Akku 1", &first), ("Akku 2", &second)] {
        let find = |words: &str| {
            texts
                .iter()
                .find(|each| each.text.as_deref() == Some(words))
                .map_or_else(|| panic!("{words}"), |each| each.rect)
        };
        let (name, level) = (find(name), find(&format!("{level} %")));
        assert!(
            (name.center().y - level.center().y).abs() <= 1.0,
            "{name:?} {level:?}"
        );
        assert!(
            level.max.x <= rect.max.x - 12.0 + SAME,
            "{level:?} in {rect:?}"
        );
    }
    assert!(
        texts
            .iter()
            .all(|each| each.size < crate::look::size::BIG - 0.01),
        "{texts:?}"
    );
    assert_eq!(bar_in(&window, rect), None);
}

/// ADR-0276: "the part's label "AKKU" leads to the page "Akku", as the card's
/// name did" - told to a screen reader as a link named "Seite „Akku“ öffnen",
/// the one such link on the page, standing on the label; pressed by the
/// pointer, and reached by the keyboard and pressed with Enter, it opens the
/// page.
#[test]
fn the_label_akku_leads_to_the_battery_s_page_by_the_pointer_and_the_keyboard() {
    let speech = window_speech();
    let name = speech.open_page(speech.battery());
    for keyboard in [false, true] {
        let (mut window, found) = at(with(BatteryWord::Notebook), 5, OPENS);
        let rect = battery_part(&found);
        let links: Vec<_> = window
            .find_all(Role::Link)
            .into_iter()
            .filter(|link| link.name == name)
            .collect();
        let [link] = links.as_slice() else {
            panic!("{links:#?}");
        };
        assert!(rect.contains_rect(link.rect), "{link:?} in {rect:?}");
        let label = texts_in(&window.drawn(), rect)
            .into_iter()
            .find(|each| each.text.as_deref() == Some("AKKU"))
            .map(|each| each.rect)
            .expect("the label");
        assert!(
            link.rect.expand(1.0).contains_rect(label),
            "{link:?} {label:?}"
        );
        if keyboard {
            for _ in 0..120 {
                if window
                    .focused()
                    .is_some_and(|focused| focused.role == Role::Link && focused.name == name)
                {
                    break;
                }
                window.key(egui::Key::Tab);
            }
            assert!(
                window.focused().is_some_and(|focused| focused.name == name),
                "Tab never reached the label"
            );
            window.key(egui::Key::Enter);
        } else {
            window.press_at(link.rect.center());
        }
        assert_eq!(
            window.state.route.page(),
            crate::shell::route::Page::Battery,
            "by the keyboard: {keyboard}"
        );
    }
}

/// The catalogue the tests' window speaks: German, as it opens.
fn window_speech() -> crate::words::Speech {
    crate::words::Speech::new(crate::words::locale::Locale::restore(
        Some("de"),
        None,
        crate::testing::DISPLAY,
    ))
}

/// ADR-0276: "a narrow page (below 900 px, where the band's parts stand under
/// one another): the battery's part under the warmest reading". At 899 points
/// of page, unplugged: the parts under one another, the battery's directly
/// under the warmest reading's and as wide as the band, its bar no wider than
/// in the row; at 900 in the row again, where with the four outputs held it
/// stands under the warmest reading in its column (ADR-0277).
#[test]
fn on_a_narrow_page_the_battery_s_part_stands_under_the_warmest_reading() {
    let (mut window, narrow) = at(
        with(BatteryWord::Discharging),
        5,
        size(1002.0, 760.0, 899.0),
    );
    assert_eq!(named(&narrow), ["warmest", "battery", "loop", "running"]);
    assert_eq!(not_under_one_another(&narrow), Vec::<String>::new());
    let warmest = part(&narrow, "warmest").expect("the warmest reading's part");
    let battery = battery_part(&narrow);
    assert!(
        (battery.min.y - warmest.max.y).abs() <= SAME,
        "{warmest:?} {battery:?}"
    );
    let (track, _) = bar_in(&window, battery).expect("a bar");
    assert!(track.width() <= 180.0 - 24.0 + SAME, "{track:?}");
    assert!(
        texts_in(&window.drawn(), battery).iter().any(|each| each
            .text
            .as_deref()
            .is_some_and(|text| text.starts_with("noch "))),
        "the time left under the warmest reading as well"
    );
    let wide = resized(&mut window, size(1003.0, 760.0, 900.0));
    assert_eq!(named(&wide), ["warmest", "battery", "loop", "running"]);
    assert_eq!(not_side_by_side(&as_a_row(&wide)), Vec::<String>::new());
    assert_eq!(battery_beside(&wide), Some(false));
}

/// ADR-0276: "the battery's card goes from the hardware cards; the cards left
/// share their row by ADR-0132's rules." With the notebook's battery the
/// overview's cards are the ones of a desktop - the hardware's three in equal
/// parts in one row, the drives and the interfaces under the hour - and the
/// only way to the battery's page on it is the band's label.
#[test]
fn the_battery_has_no_card_and_the_cards_left_share_their_rows_as_before() {
    let whiches = |window: &Window| -> Vec<String> {
        window
            .overview()
            .cards
            .iter()
            .map(|card| card.which.clone())
            .collect()
    };
    let (desktop, _) = at(with(BatteryWord::None), 5, OPENS);
    let (window, found) = at(with(BatteryWord::Two), 5, OPENS);
    let cards = whiches(&window);
    assert_eq!(cards, whiches(&desktop));
    assert!(
        cards.iter().all(|card| !card.starts_with("Battery")),
        "{cards:?}"
    );
    assert_eq!(not_in_equal_parts(&found, 3), Vec::<String>::new());
    assert_eq!(counts(&found), [3]);
    let speech = window_speech();
    let name = speech.open_page(speech.battery());
    let links: Vec<Rect> = window
        .find_all(Role::Link)
        .into_iter()
        .filter(|link| link.name == name)
        .map(|link| link.rect)
        .collect();
    assert_eq!(links.len(), 1, "{links:?}");
    assert!(links.iter().all(|link| found.band.contains_rect(*link)));
}

/// ADR-0276: "as narrow as the warmest reading's part, which its content fits;
/// the loop's part keeps the rest", where ADR-0277 puts it beside the warmest
/// reading. At the size the window opens in, a wide one and the page at its
/// limit, for one battery and for two: the battery's part as wide as the
/// warmest reading's in either place; beside it the loop's narrower than on a
/// desktop by that and the line between, under it the loop's as wide as on a
/// desktop; nothing else moved; and a notebook without outputs, whose loop says
/// one sentence.
#[test]
fn the_battery_s_part_is_as_narrow_as_the_warmest_reading_s_and_the_loop_keeps_the_rest() {
    let width = |found: &Standing, what: &str| part(found, what).map_or(f32::NAN, |r| r.width());
    for (address, desktop) in [
        (with(BatteryWord::Notebook), with(BatteryWord::None)),
        (with(BatteryWord::Two), with(BatteryWord::None)),
        (
            Address {
                outputs: OutputsWord::None,
                ..with(BatteryWord::Discharging)
            },
            Address {
                outputs: OutputsWord::None,
                ..with(BatteryWord::None)
            },
        ),
    ] {
        let (mut window, _) = at(address, 5, OPENS);
        let (mut plain, _) = at(desktop, 5, OPENS);
        for size in [OPENS, WIDE, LIMIT] {
            let found = resized(&mut window, size);
            let without = resized(&mut plain, size);
            let said = format!("{:?} at {}", address.battery, size.width);
            let battery = width(&found, "battery");
            assert!(
                (battery - width(&found, "warmest")).abs() <= SAME,
                "{said}: {battery}"
            );
            let taken = match battery_beside(&found) {
                Some(true) => battery + 1.0,
                Some(false) => 0.0,
                None => panic!("{said}: the battery's part at {:?}", found.parts),
            };
            assert!(
                (width(&found, "loop") + taken - width(&without, "loop")).abs() <= SAME,
                "{said}"
            );
            for what in ["warmest", "running"] {
                assert!(
                    (width(&found, what) - width(&without, what)).abs() <= SAME,
                    "{said}: {what}"
                );
            }
            // Its content fits: nothing written in it reaches its padding.
            let rect = battery_part(&found);
            for text in texts_in(&window.drawn(), rect) {
                assert!(
                    text.boxed.max.x <= rect.max.x - 12.0 + SAME,
                    "{said}: {text:?}"
                );
            }
        }
    }
}

// Beside the warmest reading or under it (ADR-0277).

/// Nothing written in a part runs into its padding at the far end: each
/// text of the band's parts inside its part, 12 points in from its right
/// edge - the battery's and the warmest reading's pad themselves as far.
fn run_past(window: &Window, found: &Standing) -> Vec<String> {
    let drawn = window.drawn();
    found
        .parts
        .iter()
        .flat_map(|(what, rect)| {
            texts_in(&drawn, *rect)
                .into_iter()
                .filter(|text| text.boxed.max.x > rect.max.x - 12.0 + SAME)
                .map(move |text| format!("{what}: {:?} to {:.1}", text.text, text.boxed.max.x))
        })
        .collect()
}

/// ADR-0277: "beside while, with the battery's part, the loop's part keeps
/// as many columns of its cards as it has without it, and every part of the
/// band keeps its least width" - on the notebook without outputs, whose
/// loop's part is a sentence, the battery stands beside the warmest reading
/// at 900 px of page, at the size the window opens in, a wide one and the
/// page at its limit, the row filling the band and nothing past its part.
#[test]
fn a_notebook_without_outputs_keeps_the_battery_beside_the_warmest_reading() {
    let (mut window, _) = at(
        Address {
            outputs: OutputsWord::None,
            ..with(BatteryWord::Discharging)
        },
        5,
        OPENS,
    );
    for size in [size(1003.0, 760.0, 900.0), OPENS, WIDE, LIMIT] {
        let found = resized(&mut window, size);
        let said = format!("at {} of the page", size.page);
        assert_eq!(
            named(&found),
            ["warmest", "battery", "loop", "running"],
            "{said}"
        );
        assert_eq!(battery_beside(&found), Some(true), "{said}");
        assert_eq!(not_side_by_side(&found), Vec::<String>::new(), "{said}");
        assert_eq!(run_past(&window, &found), Vec::<String>::new(), "{said}");
    }
}

/// ADR-0277: "under the warmest reading otherwise, in its column and at its
/// width, with the band's line between the two". The made-up machine with
/// the notebook's battery and its four outputs held, at 1240 by 760: beside
/// the warmest reading the loop's cards would stand one to a row, so the
/// battery stands under it; the loop keeps its two columns and its width,
/// and the band the height it has without a battery, as the warmest
/// reading's column is not the row's tallest.
#[test]
fn with_four_outputs_the_battery_stands_under_the_warmest_reading_and_the_band_keeps_its_height() {
    let (desktop, without) = at(with(BatteryWord::None), 5, OPENS);
    let (window, found) = at(with(BatteryWord::Notebook), 5, OPENS);
    assert_eq!(named(&found), ["warmest", "battery", "loop", "running"]);
    assert_eq!(battery_beside(&found), Some(false));
    let warmest = part(&found, "warmest").expect("the warmest reading's part");
    let battery = battery_part(&found);
    let row = as_a_row(&found);
    assert_eq!(not_side_by_side(&row), Vec::<String>::new());
    // The column's foot is the row's: the battery's part reaches down to it.
    let loop_part = part(&found, "loop").expect("the loop's part");
    assert!(
        (battery.max.y - loop_part.max.y).abs() <= SAME,
        "{battery:?}"
    );
    assert!(warmest.max.y < loop_part.max.y - 60.0, "{warmest:?}");
    let loop_without = part(&without, "loop").expect("the loop's part");
    assert!(
        (loop_part.width() - loop_without.width()).abs() <= SAME,
        "{loop_part:?} {loop_without:?}"
    );
    assert_eq!(loop_columns(&desktop), 2);
    assert_eq!(loop_columns(&window), 2);
    assert!(
        (found.band.height() - without.band.height()).abs() <= SAME,
        "{} against {}",
        found.band.height(),
        without.band.height()
    );
    assert_eq!(run_past(&window, &found), Vec::<String>::new());
    // The band's line between the two: the last fill painted over the
    // pixel between them is `line_soft`, the parts' grounds leaving it.
    let palette = window.state.palette();
    let between = egui::pos2(warmest.center().x, warmest.max.y + 0.5);
    let top = window
        .drawn()
        .into_iter()
        .rfind(|each| each.fill.is_some() && each.rect.contains(between))
        .and_then(|each| each.fill);
    assert_eq!(
        top,
        Some(palette.line_soft),
        "the line under the warmest reading"
    );
}

/// ADR-0277, "the band from 900 to 912 px fits": at 900 px of page with
/// alarms waiting and the notebook's battery, five parts would not keep
/// their least widths beside one another, so the battery stands under the
/// warmest reading and nothing runs past its part - the cycle's figure
/// inside the profile's part, which keeps the width it has without a
/// battery.
#[test]
fn at_900_with_alarms_waiting_the_battery_stands_under_and_nothing_runs_past_its_part() {
    let page = size(1003.0, 760.0, 900.0);
    let (_, without) = at(
        Address {
            scenario: Scenario::Limited,
            ..with(BatteryWord::None)
        },
        5,
        page,
    );
    let (window, found) = at(
        Address {
            scenario: Scenario::Limited,
            ..with(BatteryWord::Notebook)
        },
        5,
        page,
    );
    assert_eq!(
        named(&found),
        ["warmest", "battery", "alarms", "loop", "running"]
    );
    assert_eq!(battery_beside(&found), Some(false));
    assert_eq!(not_side_by_side(&as_a_row(&found)), Vec::<String>::new());
    let running = part(&found, "running").expect("the profile's part");
    let running_without = part(&without, "running").expect("the profile's part");
    assert!(
        (running.width() - running_without.width()).abs() <= SAME,
        "{running:?} {running_without:?}"
    );
    let cycle = texts_in(&window.drawn(), running)
        .into_iter()
        .find(|each| {
            each.text
                .as_deref()
                .is_some_and(|text| text.ends_with("je Zyklus"))
        })
        .map(|each| each.boxed)
        .expect("the cycle's figure");
    assert!(
        cycle.max.x <= running.max.x - 12.0 + SAME,
        "{cycle:?} in {running:?}"
    );
    assert_eq!(run_past(&window, &found), Vec::<String>::new());
    assert_eq!(sideways(&window), Vec::<String>::new());
}

/// ADR-0277: beside the warmest reading where both fit - the made-up
/// machine with the notebook's battery and its four outputs, on the page at
/// its limit (1600 px), where the loop's cards stand four to a row with the
/// battery's part beside the warmest reading as without it.
#[test]
fn where_both_fit_the_battery_stands_beside_the_warmest_reading() {
    let (desktop, without) = at(with(BatteryWord::None), 5, LIMIT);
    let (window, found) = at(with(BatteryWord::Notebook), 5, LIMIT);
    assert_eq!(named(&found), ["warmest", "battery", "loop", "running"]);
    assert_eq!(battery_beside(&found), Some(true));
    assert_eq!(not_side_by_side(&found), Vec::<String>::new());
    assert_eq!(loop_columns(&desktop), 4);
    assert_eq!(loop_columns(&window), 4);
    let battery = battery_part(&found).width();
    let loop_with = part(&found, "loop").map_or(f32::NAN, |rect| rect.width());
    let loop_without = part(&without, "loop").map_or(f32::NAN, |rect| rect.width());
    assert!(
        (loop_with + battery + 1.0 - loop_without).abs() <= SAME,
        "{loop_with} {battery} {loop_without}"
    );
    assert_eq!(run_past(&window, &found), Vec::<String>::new());
}
