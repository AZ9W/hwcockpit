// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The graphics page's groups and fields (ADR-0161), measured: the groups
//! abreast in equal parts or under one another, their heads and first rows
//! level, nothing written on the card standing on its frame, at six sizes for
//! the graphics in a processor (`--mock-graphics=integrated`) and for a card
//! read through NVAPI alone (`--mock-machine=unmatched`), and at two for the
//! card on the bus; and the bars of a group standing still while its parts
//! read (`pages/graphics.rs`).
//!
//! The card and its groups are the regions a screen reader is told of by
//! their headings. A group's head ends at the hairline painted across the
//! group under its name; its sentence is the lines painted under that which
//! stand alone on their line, its first row the first line with a name and a
//! figure on it. A field's hour is the slider a screen reader is told of over
//! it, its figure the largest text painted over that. The readings a case
//! chooses are written into the model the window draws, which the made-up
//! service does not read again until the clock is put on.

use egui::Rect;
use egui::accesskit::Role;

use super::super::{Opening, Widget, Window};
use super::{narrow_text, sideways};
use crate::mock::address::{Address, GraphicsWord, MachineWord};

/// How far two edges of groups may be apart and still be one (`SAME`).
const SAME: f32 = 1.0;

/// How far from the card's frame a line of text has to stand (`LEAST`).
const LEAST: f32 = 6.0;

/// How far a bar may stand from where it stood and not have moved (`STILL`).
const STILL: f32 = 0.5;

/// The sizes asked (`SIZES`), each with how many groups of the graphics in
/// a processor stand abreast, row by row.
const SIZES: [(f32, f32, &[usize]); 6] = [
    (1240.0, 760.0, &[2]),
    (1600.0, 900.0, &[2]),
    (1730.0, 900.0, &[2]),
    (900.0, 760.0, &[2]),
    (760.0, 760.0, &[2]),
    (560.0, 760.0, &[1, 1]),
];

/// The unit's card, by its name.
const INTEGRATED: &str = "Intel(R) HD Graphics 4000";
const CARD: &str = "NVIDIA GeForce GTX 1660 SUPER";

/// One group as it stands.
#[derive(Debug, Clone)]
struct Group {
    name: String,
    rect: Rect,
    /// Where its head ends: the hairline under its name.
    head: f32,
    /// Its sentence's lines, where it has one.
    sentence: Option<Rect>,
    /// Its first row's line.
    first: Option<Rect>,
}

/// The card's groups, in the order read (`standing`).
fn groups_of(window: &Window, card: &str) -> Vec<Group> {
    let drawn = window.drawn();
    let told = window.under(Role::Region, card);
    told.iter()
        .filter(|each| each.role == Role::Region)
        .map(|region| {
            let heading = told
                .iter()
                .find(|each| each.role == Role::Heading && region.rect.contains(each.rect.center()))
                .map_or(region.rect, |heading| heading.rect);
            let head = drawn
                .iter()
                .filter(|each| {
                    each.text.is_none()
                        && each.rect.height() <= 1.5
                        && (each.rect.width() - region.rect.width()).abs() <= 1.0
                        && each.rect.min.y > heading.max.y
                        && region.rect.contains(each.rect.center())
                })
                .map(|each| each.rect.max.y)
                .reduce(f32::min)
                .unwrap_or(heading.max.y);
            // The lines under the head, each the texts painted on it.
            let mut lines: Vec<Vec<Rect>> = Vec::new();
            for each in &drawn {
                if each
                    .text
                    .as_deref()
                    .is_none_or(|text| text.trim().is_empty())
                    || !region.rect.contains(each.rect.center())
                    || each.rect.min.y < head
                {
                    continue;
                }
                match lines
                    .iter_mut()
                    .find(|line| (line[0].center().y - each.rect.center().y).abs() < 4.0)
                {
                    Some(line) => line.push(each.boxed),
                    None => lines.push(vec![each.boxed]),
                }
            }
            lines.sort_by(|a, b| a[0].min.y.total_cmp(&b[0].min.y));
            let union = |line: &Vec<Rect>| {
                line.iter()
                    .copied()
                    .reduce(Rect::union)
                    .unwrap_or(Rect::NOTHING)
            };
            let first_at = lines.iter().position(|line| line.len() >= 2);
            let sentence = lines[..first_at.unwrap_or(lines.len())]
                .iter()
                .map(union)
                .reduce(Rect::union);
            Group {
                name: region.name.clone(),
                rect: region.rect,
                head,
                sentence,
                first: first_at.map(|at| union(&lines[at])),
            }
        })
        .collect()
}

/// The groups that stand abreast: those whose tops are one line.
fn abreast(groups: &[Group]) -> Vec<Vec<Group>> {
    let mut rows: Vec<Vec<Group>> = Vec::new();
    for one in groups {
        match rows
            .iter_mut()
            .find(|row| (row[0].rect.min.y - one.rect.min.y).abs() <= SAME)
        {
            Some(row) => row.push(one.clone()),
            None => rows.push(vec![one.clone()]),
        }
    }
    rows
}

/// The greatest difference among some numbers.
fn spread(of: impl Iterator<Item = f32>) -> f32 {
    let all: Vec<f32> = of.collect();
    all.iter().copied().fold(f32::NEG_INFINITY, f32::max)
        - all.iter().copied().fold(f32::INFINITY, f32::min)
}

/// Every line written on the card that stands closer than `least` to its
/// left or right frame, and every group wider than the card (`leaving`):
/// what a chart draws, cut off at its own box, left out.
fn leaving(window: &Window, card: &str, least: f32) -> (usize, Vec<String>) {
    let frame = window.find(Role::Region, card).rect;
    let main = window.find(Role::Main, "").rect;
    let mut out = Vec::new();
    let mut lines = 0;
    for each in window.drawn() {
        let Some(text) = each.text.as_deref() else {
            continue;
        };
        if text.trim().is_empty()
            || !frame.contains(each.rect.center())
            || (each.clip.width() - main.width()).abs() > 1.0
            || each.rect.width() < 2.0
        {
            continue;
        }
        lines += 1;
        for (side, room) in [
            ("left", each.rect.min.x - frame.min.x),
            ("right", frame.max.x - each.rect.max.x),
        ] {
            if room < least {
                out.push(format!("{text:?} {room:.1} from the {side}"));
            }
        }
    }
    for group in window
        .under(Role::Region, card)
        .iter()
        .filter(|each| each.role == Role::Region)
    {
        if group.rect.min.x < frame.min.x - 1.0 || group.rect.max.x > frame.max.x + 1.0 {
            out.push(format!("{} wider than the card", group.name));
        }
    }
    (lines, out)
}

/// The page of a unit at a size, opened as the window opens and made that
/// size then.
fn opened(address: Address, width: f32, height: f32) -> Window {
    let mut window = Opening::default()
        .address(address)
        .page("hardware/gpu/0")
        .size(1240.0, height)
        .open();
    let _ = window.answer_from_mock();
    window.resize(width, height);
    window
}

/// Every probe of the sized cases at one size: how many groups stand
/// abreast row by row, the groups' names, each row in equal parts with its
/// heads and first rows level and as wide as the card, a group's head,
/// sentence and first row one under the other, nothing on the frame,
/// nothing scrolling sideways, and every wrapped sentence filling its room.
fn groups_stand(window: &Window, card: &str, rows: &[usize], wanted: &[&str], named: &str) {
    let groups = groups_of(window, card);
    let found = abreast(&groups);
    let counts: Vec<usize> = found.iter().map(Vec::len).collect();
    assert_eq!(counts, rows, "{named}: {groups:#?}");
    let order: Vec<&str> = groups.iter().map(|group| group.name.as_str()).collect();
    assert_eq!(order, wanted, "{named}");
    let frame = window.find(Role::Region, card).rect;
    for row in &found {
        assert!(
            spread(row.iter().map(|one| one.rect.width())) <= SAME,
            "{named}: unequal parts"
        );
        assert!(
            spread(row.iter().map(|one| one.head)) <= SAME,
            "{named}: the heads end apart"
        );
        assert!(
            spread(
                row.iter()
                    .map(|one| one.first.map_or(0.0, |first| first.min.y))
            ) <= SAME,
            "{named}: the first rows begin apart {row:#?}"
        );
        let width = row[row.len() - 1].rect.max.x - row[0].rect.min.x;
        assert!((width - frame.width()).abs() <= 3.0, "{named}: {width}");
    }
    for one in &groups {
        if let Some(sentence) = one.sentence {
            assert!(sentence.min.y >= one.head, "{named}: {one:?}");
        }
        let first = one.first.unwrap_or_else(|| panic!("{named}: {one:?}"));
        assert!(
            first.min.y >= one.sentence.map_or(one.head, |sentence| sentence.max.y),
            "{named}: {one:?}"
        );
    }
    let (lines, out) = leaving(window, card, LEAST);
    assert!(lines > 20, "{named}: {lines} lines");
    assert_eq!(out, Vec::<String>::new(), "{named}");
    assert_eq!(sideways(window), Vec::<String>::new(), "{named}");
    assert_eq!(narrow_text(window).narrow, Vec::<String>::new(), "{named}");
}

/// "the graphics in a processor at <size>: the groups stand abreast / under
/// one another, and nothing leaves the card", at the six sizes.
#[test]
fn the_graphics_in_a_processor_lays_its_groups_out_at_six_sizes() {
    let address = Address {
        graphics: GraphicsWord::Integrated,
        ..Address::PLAIN
    };
    let mut window = opened(address, 1240.0, 2400.0);
    for (width, _, rows) in SIZES {
        window.resize(width, 2400.0);
        groups_stand(
            &window,
            INTEGRATED,
            rows,
            &["Auslastung", "Speicher"],
            &format!("integrated at {width}"),
        );
    }
}

/// "a card read through NVAPI alone ... at <size>: its one group is as wide
/// as the card, and nothing leaves the card", at the six sizes
/// (`--mock-machine=unmatched`).
#[test]
fn a_card_read_through_nvapi_alone_lays_its_group_out_at_six_sizes() {
    let address = Address {
        machine: MachineWord::Unmatched,
        ..Address::PLAIN
    };
    let mut window = opened(address, 1240.0, 2400.0);
    for (width, _, _) in SIZES {
        window.resize(width, 2400.0);
        groups_stand(
            &window,
            CARD,
            &[1],
            &["Lüfter"],
            &format!("unmatched at {width}"),
        );
    }
}

/// A field's hour and its figure: the slider told over the hour, and the
/// largest text painted over it in its column.
fn fields_of(window: &Window, card: &str) -> Vec<(String, Rect, Rect)> {
    let frame = window.find(Role::Region, card).rect;
    let drawn = window.drawn();
    window
        .find_all(Role::Slider)
        .into_iter()
        .filter(|slider| frame.contains(slider.rect.center()))
        .filter(|slider| slider.name == "Messwerte im Diagramm ablesen")
        .filter_map(|slider: Widget| {
            // A field's hour describes itself by the field's name; the
            // chart's own describes its keys.
            let (named, _) = slider.description.as_deref()?.split_once(" im Verlauf")?;
            let named = named.to_owned();
            let figure = drawn
                .iter()
                .filter(|each| {
                    each.text.is_some()
                        && each.rect.max.y <= slider.rect.max.y
                        && each.rect.min.y >= slider.rect.min.y - 80.0
                        && each.rect.center().x >= slider.rect.min.x - 60.0
                        && each.rect.center().x <= slider.rect.max.x
                })
                .max_by(|a, b| a.rect.height().total_cmp(&b.rect.height()))?
                .rect;
            Some((named, slider.rect, figure))
        })
        .collect()
}

/// "a card on the bus, matched to its adapter, at <size>": the four fields on
/// one line, each hour under its figure; the four groups four abreast at 1600
/// and two and two at 760; the card's own memory first with a bar; nothing on
/// the frame; and one chart, opened on the temperature, with a switch between
/// the four fields.
#[test]
fn a_card_on_the_bus_lays_its_fields_and_groups_out_at_two_sizes() {
    let mut window = opened(Address::PLAIN, 1240.0, 2400.0);
    for (width, rows) in [(1600.0, &[4][..]), (760.0, &[2, 2][..])] {
        window.resize(width, 2400.0);
        let named = format!("the card at {width}");
        let fields = fields_of(&window, CARD);
        let order: Vec<&str> = fields.iter().map(|(name, ..)| name.as_str()).collect();
        assert_eq!(
            order,
            ["Temperatur", "Drehzahl", "Auslastung", "Takt"],
            "{named}"
        );
        for (name, hour, figure) in &fields {
            assert!(
                hour.min.y >= figure.max.y,
                "{named}: {name} {hour:?} {figure:?}"
            );
        }
        assert!(spread(fields.iter().map(|(_, hour, _)| hour.min.y)) <= SAME);
        let groups = groups_of(&window, CARD);
        let counts: Vec<usize> = abreast(&groups).iter().map(Vec::len).collect();
        assert_eq!(counts, rows, "{named}");
        let order: Vec<&str> = groups.iter().map(|group| group.name.as_str()).collect();
        assert_eq!(
            order,
            [
                "Auslastung",
                "Speicher",
                "Lüfter",
                "Weitere Sensoren dieser Einheit"
            ],
            "{named}"
        );
        let frame = window.find(Role::Region, CARD).rect;
        for row in abreast(&groups) {
            assert!(spread(row.iter().map(|one| one.rect.width())) <= SAME);
            assert!(spread(row.iter().map(|one| one.head)) <= SAME);
            let width = row[row.len() - 1].rect.max.x - row[0].rect.min.x;
            assert!((width - frame.width()).abs() <= 3.0, "{named}: {width}");
        }
        let memory = groups[1].rect;
        let own = window
            .drawn()
            .into_iter()
            .filter(|each| each.text.is_some() && memory.contains(each.rect.center()))
            .find(|each| each.text.as_deref() == Some("Eigener Speicher"))
            .unwrap_or_else(|| panic!("{named}: the card's own memory"));
        assert!(
            groups[1]
                .first
                .is_some_and(|first| first.contains(own.rect.center())),
            "{named}: the card's own memory first"
        );
        let (lines, out) = leaving(&window, CARD, LEAST);
        assert!(lines > 20, "{named}");
        assert_eq!(out, Vec::<String>::new(), "{named}");
        assert_eq!(sideways(&window), Vec::<String>::new(), "{named}");
        assert_eq!(narrow_text(&window).narrow, Vec::<String>::new(), "{named}");
        let radios: Vec<Widget> = window
            .under(Role::RadioGroup, "Messwert im Verlauf")
            .into_iter()
            .filter(|each| each.role == Role::RadioButton)
            .collect();
        let switch: Vec<&str> = radios.iter().map(|radio| radio.name.as_str()).collect();
        assert_eq!(switch, ["Temperatur", "Drehzahl", "Auslastung", "Takt"]);
        assert_eq!(radios[0].toggled, Some(egui::accesskit::Toggled::True));
    }
}

/// "a card read through NVAPI alone: its temperature and the speed of its fan
/// as fields, its coolers, and one chart with a switch between the two", as
/// far as it asks where things stand: two fields on one line, each hour under
/// its figure, the temperature's at the card's left and the speed's at its
/// right; one group, its coolers', naming no speed among its facts; and the
/// chart's switch between the two fields, opened on the temperature. Its
/// colours are the pictures' and `pages/graphics/unit.rs`'s; the foot's
/// entries `pages/graphics.rs`'s.
#[test]
fn a_card_read_through_nvapi_alone_has_two_fields_its_coolers_and_one_chart() {
    let window = opened(
        Address {
            machine: MachineWord::Unmatched,
            ..Address::PLAIN
        },
        1240.0,
        2400.0,
    );
    let frame = window.find(Role::Region, CARD).rect;
    let fields = fields_of(&window, CARD);
    let order: Vec<&str> = fields.iter().map(|(name, ..)| name.as_str()).collect();
    assert_eq!(order, ["Temperatur", "Drehzahl"]);
    for (name, hour, figure) in &fields {
        assert!(hour.min.y >= figure.max.y, "{name} {hour:?} {figure:?}");
    }
    let (_, warmth, _) = &fields[0];
    let (_, speed, _) = &fields[1];
    assert!((warmth.min.y - speed.min.y).abs() <= SAME);
    assert!(warmth.center().x < frame.center().x && speed.center().x > frame.center().x);
    assert!(
        (frame.max.x - speed.max.x) <= frame.width() * 0.05,
        "{speed:?}"
    );
    let groups = groups_of(&window, CARD);
    let order: Vec<&str> = groups.iter().map(|group| group.name.as_str()).collect();
    assert_eq!(order, ["Lüfter"]);
    let coolers = groups[0].rect;
    let said: Vec<String> = window
        .drawn()
        .into_iter()
        .filter(|each| coolers.contains(each.rect.center()))
        .filter_map(|each| each.text)
        .collect();
    for fact in [
        "Ansteuerung",
        "Hardware-Minimum",
        "Stillstand",
        "Drehzahlsensor",
    ] {
        assert!(said.iter().any(|text| text == fact), "{fact} in {said:?}");
    }
    assert!(!said.iter().any(|text| text.contains("rpm")), "{said:?}");
    let radios: Vec<Widget> = window
        .under(Role::RadioGroup, "Messwert im Verlauf")
        .into_iter()
        .filter(|each| each.role == Role::RadioButton)
        .collect();
    let switch: Vec<&str> = radios.iter().map(|radio| radio.name.as_str()).collect();
    assert_eq!(switch, ["Temperatur", "Drehzahl"]);
    assert_eq!(radios[0].toggled, Some(egui::accesskit::Toggled::True));
}

/// The processor's graphics with its readings a case's to choose.
fn chosen() -> Window {
    opened(
        Address {
            graphics: GraphicsWord::Integrated,
            ..Address::PLAIN
        },
        1240.0,
        2400.0,
    )
}

/// Readings written into the model by sensor, and a frame that draws them.
fn read(window: &mut Window, readings: &[(&str, f64)]) {
    for (id, value) in readings {
        let at = window
            .model
            .sensors
            .iter()
            .position(|sensor| sensor.id == *id)
            .unwrap_or_else(|| panic!("no {id} in the layout"));
        window.model.now[at] = Some(*value);
    }
    window.run(2);
}

/// A row of a group: its name, the right edge of its figure and where what
/// stands behind it begins - the bar's track, or the hour in words.
fn rows_of(window: &Window, group: &str, names: &[&str]) -> Vec<(String, String, f32, f32)> {
    let region = window.find(Role::Region, group).rect;
    let drawn = window.drawn();
    let ground = window.state.palette().bg_sunken;
    names
        .iter()
        .map(|name| {
            let label = drawn
                .iter()
                .find(|each| {
                    each.text.as_deref() == Some(*name) && region.contains(each.rect.center())
                })
                .unwrap_or_else(|| panic!("the row {name}"))
                .rect;
            let on: Vec<_> = drawn
                .iter()
                .filter(|each| {
                    region.contains(each.rect.center())
                        && (each.rect.center().y - label.center().y).abs() < 5.0
                        && each.rect.min.x > label.max.x
                })
                .collect();
            let behind = on
                .iter()
                .filter(|each| {
                    each.fill == Some(ground)
                        || each
                            .text
                            .as_deref()
                            .is_some_and(|text| text.starts_with("letzte Stunde"))
                })
                .map(|each| each.rect.min.x)
                .reduce(f32::min)
                .unwrap_or_else(|| panic!("{name}: what stands behind its figure"));
            let figure: Vec<_> = on
                .iter()
                .filter(|each| each.text.is_some() && each.rect.max.x < behind)
                .collect();
            let said = figure
                .iter()
                .filter_map(|each| each.text.clone())
                .collect::<Vec<_>>()
                .join(" ");
            let ends = figure
                .iter()
                .map(|each| each.boxed.max.x)
                .fold(f32::NEG_INFINITY, f32::max);
            ((*name).to_owned(), said, ends, behind)
        })
        .collect()
}

/// Their loads' sensors (`ENGINE_LOADS`).
const ENGINE_LOADS: [&str; 4] = [
    "gpu/intel/0/load/3d",
    "gpu/intel/0/load/video-decode",
    "gpu/intel/0/load/video-processing",
    "gpu/intel/0/load/copy",
];

/// The engines that work in the mock's hour, in their order (`WORKING`).
const WORKING: [&str; 4] = ["3D", "Video Decode", "Video Processing", "Copy"];

/// "the engines' bars begin where they began, whatever the engines read": the
/// four engines reading 7,2 to 9,9 and then 12,0, 38,1, 100,0 and back, every
/// bar and every figure where it stood, each figure before its bar.
#[test]
fn the_engines_bars_begin_where_they_began_whatever_the_engines_read() {
    let mut window = chosen();
    let engines = |first: f64| {
        [
            (ENGINE_LOADS[0], first),
            (ENGINE_LOADS[1], 3.1),
            (ENGINE_LOADS[2], 0.4),
            (ENGINE_LOADS[3], 9.9),
        ]
    };
    read(&mut window, &engines(7.2));
    let low = rows_of(&window, "Auslastung", &WORKING);
    let figures: Vec<&str> = low.iter().map(|(_, said, ..)| said.as_str()).collect();
    assert_eq!(figures, ["7,2", "3,1", "0,4", "9,9"]);
    assert!(
        spread(low.iter().map(|(.., behind)| *behind)) <= STILL,
        "{low:?}"
    );
    for (first, said) in [
        (12.0, "12,0"),
        (38.1, "38,1"),
        (100.0, "100,0"),
        (7.2, "7,2"),
    ] {
        read(&mut window, &engines(first));
        let now = rows_of(&window, "Auslastung", &WORKING);
        assert_eq!(now[0].1, said);
        for (row, before) in now.iter().zip(&low) {
            assert!(
                (row.3 - before.3).abs() <= STILL,
                "{row:?} moved from {before:?}"
            );
            assert!(
                (row.2 - before.2).abs() <= STILL,
                "{row:?}: its figure moved"
            );
            assert!(row.2 < row.3, "{row:?}: its figure lies on its bar");
        }
    }
}

/// What Windows leaves the unit, and the unit's own.
const SHARED_USED: &str = "gpu/intel/0/data/shared-used";
const DEDICATED_USED: &str = "gpu/intel/0/data/dedicated-used";

/// The memory group's two rows.
const MEMORY_ROWS: [&str; 2] = ["Geteilter Speicher", "Eigener Speicher"];

/// One mebibyte.
const MIB: f64 = 1024.0 * 1024.0;

/// "the memory's bar begins where it began, whatever the amounts read": two
/// digits, three, four with their point and the last mebibyte under the
/// gibibyte, and the bar and the hour in words behind the figures where they
/// began, each figure before them.
#[test]
fn the_memory_s_bar_begins_where_it_began_whatever_the_amounts_read() {
    let mut window = chosen();
    read(
        &mut window,
        &[(SHARED_USED, 99.0 * MIB), (DEDICATED_USED, 99.0 * MIB)],
    );
    let low = rows_of(&window, "Speicher", &MEMORY_ROWS);
    assert_eq!(low[0].1, "99 MiB", "{low:?}");
    assert!(
        spread(low.iter().map(|(.., behind)| *behind)) <= STILL,
        "{low:?}"
    );
    for (shared, own, said) in [
        (100.0 * MIB, 99.0 * MIB, ["100 MiB", "99 MiB"]),
        (99.0 * MIB, 121.0 * MIB, ["99 MiB", "121 MiB"]),
        (1000.0 * MIB, 99.0 * MIB, ["1.000 MiB", "99 MiB"]),
        (1024.0 * MIB - 1.0, 99.0 * MIB, ["1.024 MiB", "99 MiB"]),
        (2048.0 * MIB, 99.0 * MIB, ["2,0 GiB", "99 MiB"]),
    ] {
        read(&mut window, &[(SHARED_USED, shared), (DEDICATED_USED, own)]);
        let now = rows_of(&window, "Speicher", &MEMORY_ROWS);
        let amounts: Vec<&str> = now.iter().map(|(_, said, ..)| said.as_str()).collect();
        assert_eq!(amounts, said);
        for (row, before) in now.iter().zip(&low) {
            assert!(
                (row.3 - before.3).abs() <= STILL,
                "{row:?} moved from {before:?}"
            );
            assert!(
                row.2 < row.3,
                "{row:?}: its amount lies on what stands behind it"
            );
        }
    }
}

/// "what the memory's column still follows is the unit behind a figure, by
/// the difference of two words": both rows in gibibytes move the column by
/// less than four points.
#[test]
fn what_the_memory_s_column_still_follows_is_the_unit_behind_a_figure() {
    let mut window = chosen();
    read(
        &mut window,
        &[(SHARED_USED, 2048.0 * MIB), (DEDICATED_USED, 99.0 * MIB)],
    );
    let mixed = rows_of(&window, "Speicher", &MEMORY_ROWS);
    read(
        &mut window,
        &[(SHARED_USED, 2048.0 * MIB), (DEDICATED_USED, 2048.0 * MIB)],
    );
    let both = rows_of(&window, "Speicher", &MEMORY_ROWS);
    assert_eq!(both[1].1, "2,0 GiB", "{both:?}");
    assert!((both[0].3 - mixed[0].3).abs() < 4.0, "{mixed:?} {both:?}");
}
