// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The processor page's groups of the cores and its fields, as measured: in
//! rows and in bands at four sizes, each group's head of two
//! lines as tall as every other, its range under its name, head, sentence and
//! first core one under the other, and abreast every line level; and the
//! chart of a field under its figure with the mean on the figure's line, at
//! four widths (`pages/processor/`). And a head with no range to state, the
//! small words of the fields on their panel in both themes, and the
//! throttling point on the temperature's scale as rows and as columns.
//!
//! A group is the region a screen reader is told of by its name; its head the
//! sunken band painted across its top, its first line the texts painted on
//! its name's line, its second the line that begins "letzte Stunde", its
//! sentence the lines painted under the head that stand alone on their line,
//! and its first core the first thing painted under the sentence. A field is
//! its hour, the slider told over it, with its name, its figure - the largest
//! text over the hour - and its mean, the "Ø" and the reading after it.

use egui::Rect;
use egui::accesskit::Role;

use super::super::{Drawn, Opening, Window};

/// The groups, in the page's order (`NAMES`).
const NAMES: [&str; 4] = ["Temperatur", "Takt", "Auslastung", "Spannung"];

/// How far two lines may be apart and still be one.
const SAME: f32 = 1.0;

/// How far an edge may stand from where it stood and still be the same
/// (`STILL`).
const STILL: f32 = 0.5;

/// What one group measures, part by part (`Laid`).
#[derive(Debug, Clone, Copy)]
struct Laid {
    group: Rect,
    head: Rect,
    who: Rect,
    range: Rect,
    sentence: Rect,
    first: Rect,
}

/// The texts painted on one line, taken together.
fn line_at(drawn: &[Drawn], within: Rect, y: f32) -> Rect {
    drawn
        .iter()
        .filter(|each| {
            each.text
                .as_deref()
                .is_some_and(|text| !text.trim().is_empty())
                && within.contains(each.rect.center())
                && (each.rect.center().y - y).abs() < 5.0
        })
        .map(|each| each.boxed)
        .reduce(Rect::union)
        .unwrap_or(Rect::NOTHING)
}

/// Where the parts of one group stand.
fn laid(window: &Window, name: &str) -> Laid {
    let group = window.find(Role::Region, name).rect;
    let drawn = window.drawn();
    let sunken = window.state.palette().bg_sunken;
    let head = drawn
        .iter()
        .find(|each| {
            each.fill == Some(sunken)
                && (each.rect.min.y - group.min.y).abs() <= SAME
                && (each.rect.min.x - group.min.x).abs() <= 2.0
                && (each.rect.width() - group.width()).abs() <= 2.0
        })
        .unwrap_or_else(|| panic!("{name}: its head"))
        .rect;
    let heading = window
        .under(Role::Region, name)
        .into_iter()
        .find(|each| each.role == Role::Heading)
        .unwrap_or_else(|| panic!("{name}: its name"))
        .rect;
    // The name's line, the swatch in front of it included.
    let swatch = drawn
        .iter()
        .filter(|each| {
            each.text.is_none()
                && each.fill.is_some_and(|fill| fill.a() > 0)
                && each.rect.width() <= 12.0
                && head.contains(each.rect.center())
                && (each.rect.center().y - heading.center().y).abs() < 5.0
        })
        .map(|each| each.rect)
        .reduce(Rect::union)
        .unwrap_or(Rect::NOTHING);
    let who = line_at(&drawn, head, heading.center().y).union(swatch);
    let range = drawn
        .iter()
        .find(|each| {
            each.text
                .as_deref()
                .is_some_and(|text| text.starts_with("letzte Stunde"))
                && head.contains(each.rect.center())
        })
        .map_or(Rect::NOTHING, |each| {
            line_at(&drawn, head, each.rect.center().y)
        });
    // Under the head: the sentence's lines, each one text alone at the
    // group's left, and then the first core.
    let below: Vec<&Drawn> = drawn
        .iter()
        .filter(|each| {
            group.contains(each.rect.center())
                && each.rect.min.y >= head.max.y
                && each.rect.width() < group.width() - 2.0
                && (each.text.is_some() || each.fill.is_some_and(|fill| fill.a() > 0))
        })
        .collect();
    let mut sentence = Rect::NOTHING;
    let mut first = Rect::NOTHING;
    let mut lines: Vec<&Drawn> = below.clone();
    lines.sort_by(|a, b| a.rect.min.y.total_cmp(&b.rect.min.y));
    for each in lines {
        let alone = each.text.is_some()
            && !below.iter().any(|other| {
                !std::ptr::eq(*other, each)
                    && (other.rect.center().y - each.rect.center().y).abs() < 5.0
            });
        if first == Rect::NOTHING
            && alone
            && (sentence == Rect::NOTHING || each.rect.min.y - sentence.max.y < 8.0)
        {
            sentence = sentence.union(each.boxed);
        } else if first == Rect::NOTHING
            && (each.text.is_some() || (each.rect.width() > 2.0 && each.rect.height() > 2.0))
        {
            first = each.boxed;
        }
    }
    Laid {
        group,
        head,
        who,
        range,
        sentence,
        first,
    }
}

/// The groups that stand abreast: those whose tops are one line.
fn abreast(groups: &[Laid]) -> Vec<Vec<Laid>> {
    let mut rows: Vec<Vec<Laid>> = Vec::new();
    for one in groups {
        match rows
            .iter_mut()
            .find(|row| (row[0].group.min.y - one.group.min.y).abs() <= SAME)
        {
            Some(row) => row.push(*one),
            None => rows.push(vec![*one]),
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

/// The order of the groups: how many stand abreast row by row; every head
/// as tall; the range under the first line and set in with it, inside the
/// head; head, sentence and first core one under the other; nothing wider
/// than its group; and abreast every line level.
fn in_order(window: &Window, columns: &[usize], named: &str) {
    let groups: Vec<Laid> = NAMES.iter().map(|name| laid(window, name)).collect();
    let counts: Vec<usize> = abreast(&groups).iter().map(Vec::len).collect();
    assert_eq!(counts, columns, "{named}");
    assert!(
        spread(groups.iter().map(|one| one.head.height())) <= SAME,
        "{named}: the heads' heights differ"
    );
    for (name, one) in NAMES.iter().zip(&groups) {
        let said = format!("{named}, {name}: {one:?}");
        assert!(one.range.min.y >= one.who.max.y, "{said}: the range");
        assert!(
            (one.range.min.x - one.who.min.x).abs() <= SAME,
            "{said}: set in"
        );
        assert!(
            one.range.max.y <= one.head.max.y,
            "{said}: the range leaves the head"
        );
        assert!(one.sentence.min.y >= one.head.max.y, "{said}: the sentence");
        assert!(
            one.first.min.y >= one.sentence.max.y,
            "{said}: the first core"
        );
        assert!(one.head.max.x <= one.group.max.x + SAME, "{said}");
        assert!(one.range.max.x <= one.head.max.x, "{said}");
    }
    for row in abreast(&groups) {
        assert!(
            spread(row.iter().map(|one| one.who.min.y)) <= SAME,
            "{named}"
        );
        assert!(
            spread(row.iter().map(|one| one.range.min.y)) <= SAME,
            "{named}"
        );
        assert!(
            spread(row.iter().map(|one| one.sentence.min.y)) <= SAME,
            "{named}"
        );
        assert!(
            spread(row.iter().map(|one| one.first.min.y)) <= SAME,
            "{named}: the first cores begin apart {row:#?}"
        );
    }
}

/// The sizes, and how many groups stand abreast in rows and in bands
/// (`SIZES`).
const SIZES: [(f32, &[usize]); 4] = [
    (1240.0, &[2, 2]),
    (1560.0, &[4]),
    (1900.0, &[4]),
    (560.0, &[1, 1, 1, 1]),
];

/// "as rows: two-line heads, and the first cores begin at one height" and "as
/// bands: two-line heads, and the bands begin at one height", at the four
/// sizes: the page opened as the window opens and made each size, the switch
/// turned to each shape.
#[test]
fn the_groups_of_the_cores_stand_in_order_as_rows_and_as_bands_at_four_sizes() {
    let mut window = Opening::default()
        .page("hardware/cpu")
        .size(1240.0, 2400.0)
        .open();
    let _ = window.answer_from_mock();
    for (width, columns) in SIZES {
        window.resize(width, 2400.0);
        for shape in ["Zeilen", "Säulen"] {
            window.press(Role::RadioButton, shape);
            window.run(2);
            assert_eq!(
                window.find(Role::RadioButton, shape).toggled,
                Some(egui::accesskit::Toggled::True)
            );
            in_order(&window, columns, &format!("{shape} at {width}"));
        }
    }
}

/// The head, its first line and the first core of each group, without
/// asking for a second line (`heads`). The line is the name's line box, as
/// a screen reader is told the heading: the box of the group's name.
fn heads(window: &Window) -> Vec<(Rect, Rect, Rect)> {
    NAMES
        .iter()
        .map(|name| {
            let one = laid(window, name);
            let line = window
                .under(Role::Region, name)
                .into_iter()
                .find(|each| each.role == Role::Heading)
                .map_or(one.who, |heading| heading.rect);
            (one.head, line, one.first)
        })
        .collect()
}

/// "a head with no range to state is as tall as its neighbours, and keeps its
/// padding alone", at 1900 as rows: the voltage's readings taken out of the
/// hour, as the first seconds of a service or a measurement nobody read this
/// hour leave it, and its head as tall as the three beside it, its name and
/// first core level with theirs; then all four without, one line, a line lower than before, as
/// much room under the line as over it with the head's border between.
#[test]
fn a_head_with_no_range_to_state_is_as_tall_as_its_neighbours_and_keeps_its_padding() {
    let mut window = Opening::default()
        .page("hardware/cpu")
        .size(1900.0, 2400.0)
        .open();
    let _ = window.answer_from_mock();
    window.press(Role::RadioButton, "Zeilen");
    window.run(2);
    in_order(&window, &[4], "with every range");
    let two_lines = laid(&window, NAMES[0]).head.height();
    // The sensors of a group, by the kind the group shows.
    let of = |window: &Window, kind: &str| -> Vec<String> {
        window
            .model
            .sensors
            .iter()
            .filter(|sensor| {
                sensor.id.starts_with("cpu/") && sensor.id.contains(&format!("/{kind}/"))
            })
            .map(|sensor| sensor.id.clone())
            .collect()
    };
    let voltage = of(&window, "volt");
    assert_ne!(voltage, Vec::<String>::new());
    window.model.record.silence(&voltage);
    window.run(2);
    let range = |window: &Window, name: &str| {
        let region = window.find(Role::Region, name).rect;
        window.drawn().iter().any(|each| {
            each.text
                .as_deref()
                .is_some_and(|text| text.starts_with("letzte Stunde"))
                && region.contains(each.rect.center())
        })
    };
    assert!(!range(&window, "Spannung"), "the voltage's range is gone");
    assert!(range(&window, "Temperatur"));
    let one = heads(&window);
    assert!(
        spread(one.iter().map(|(head, _, _)| head.height())) <= SAME,
        "{one:?}"
    );
    assert!((one[3].0.height() - two_lines).abs() <= SAME, "{one:?}");
    assert!(
        spread(one.iter().map(|(_, who, _)| who.min.y)) <= SAME,
        "{one:?}"
    );
    assert!(
        spread(one.iter().map(|(_, _, first)| first.min.y)) <= SAME,
        "{one:?}"
    );

    for kind in ["temp", "clock", "load"] {
        let ids = of(&window, kind);
        window.model.record.silence(&ids);
    }
    window.run(2);
    assert!(NAMES.iter().all(|name| !range(&window, name)));
    let none = heads(&window);
    assert!(
        spread(none.iter().map(|(head, _, _)| head.height())) <= SAME,
        "{none:?}"
    );
    for (head, who, _) in &none {
        assert!(
            head.height() < two_lines - 10.0,
            "{head:?} against {two_lines}"
        );
        let over = who.min.y - head.min.y;
        let under = head.max.y - who.max.y;
        assert!(
            (under - over - 1.0).abs() <= SAME,
            "the padding under the line, {under:.1}, is not the padding over it, {over:.1}"
        );
    }
    assert!(
        spread(none.iter().map(|(_, _, first)| first.min.y)) <= SAME,
        "{none:?}"
    );
}

/// "the name and the unit are painted on the panel: no drawing lies behind
/// them", in the light theme and the dark: each field's name and unit, the
/// four fields' eight words, and nothing painted in a word's box but the
/// field's ground and the word's own ink, and that ink 4.5 to 1 against the
/// ground at the least.
#[test]
fn the_name_and_the_unit_are_painted_on_the_panel_in_both_themes() {
    for dark in [false, true] {
        let mut window = Opening {
            dark,
            ..Opening::default()
        }
        .page("hardware/cpu")
        .open();
        let _ = window.answer_from_mock();
        window.run(2);
        let ground = window.state.palette().bg_panel;
        let drawn = window.drawn();
        let found = fields(&window);
        assert_eq!(found.len(), 4, "dark {dark}");
        let mut words = Vec::new();
        for one in &found {
            let column = Rect::from_min_max(
                egui::pos2(one.hour.min.x - 50.0, one.hour.min.y - 90.0),
                egui::pos2(one.hour.max.x + 1.0, one.hour.min.y),
            );
            let name = drawn
                .iter()
                .find(|each| {
                    each.text.as_deref() == Some(one.name.to_uppercase().as_str())
                        && column.contains(each.rect.center())
                })
                .unwrap_or_else(|| panic!("{}: its name", one.name));
            let unit = drawn
                .iter()
                .filter(|each| {
                    each.text.is_some()
                        && each.rect.min.x >= one.figure.max.x - 0.5
                        && each.rect.min.x - one.figure.max.x < 20.0
                        && each.rect.max.y <= one.figure.max.y + 1.0
                        && each.rect.min.y >= one.figure.min.y - 1.0
                })
                .min_by(|a, b| a.rect.min.x.total_cmp(&b.rect.min.x))
                .unwrap_or_else(|| panic!("{}: its unit", one.name));
            words.push((format!("{} name", one.name), name.rect));
            words.push((format!("{} unit", one.name), unit.rect));
        }
        for (what, word) in &words {
            let said = format!("dark {dark}, {what}");
            // Nothing but its ground under it: no shape that is no text
            // reaches into the word's box, the field's ground apart.
            // The field's ground under the word, and what is painted after
            // it: what was painted before lies under the ground.
            let after = drawn
                .iter()
                .rposition(|each| each.fill == Some(ground) && each.rect.contains_rect(*word))
                .unwrap_or_else(|| panic!("{said}: no ground under it"));
            for each in &drawn[after + 1..] {
                if each.text.is_none()
                    && each.fill != Some(ground)
                    && each.rect.is_positive()
                    && each.rect.intersects(word.shrink(0.5))
                    && each.fill.is_none_or(|fill| fill.a() > 0)
                {
                    panic!("{said}: {each:?} lies behind it");
                }
            }
            // The colours under the ground: the page's and the card's, which
            // the ground covers.
            let covered: Vec<egui::Color32> = drawn[..after]
                .iter()
                .filter(|each| each.rect.contains_rect(*word))
                .filter_map(|each| each.fill)
                .collect();
            for colour in window.colours_in(word.shrink(0.5)) {
                if colour == ground || covered.contains(&colour) {
                    continue;
                }
                let contrast = crate::look::contrast::contrast(colour, ground);
                assert!(
                    contrast >= 4.5,
                    "{said}: {colour:?} on {ground:?}, {contrast:.2}"
                );
            }
        }
    }
}

/// "at the emergency threshold no core's bar is full, and the throttling
/// point stands on the scale", under `--mock-scenario=throttling`: as rows,
/// every core past 92 °C, its bar as far along its track as its reading along
/// 30 to 110 °C and past the mark, the mark a pixel where a bar of 92 °C
/// would end, one line down the group whose pieces meet and end with the
/// rows, and its tip "Drosselpunkt 92 °C"; as columns, each as high as its
/// reading on the scale and under the mark, the line on the level of 92 °C
/// across the whole band, with the same tip.
#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the rows and then the columns, in one walk"
)]
fn at_the_emergency_threshold_no_bar_is_full_and_the_throttling_point_stands_on_the_scale() {
    const MARK_AT: f32 = 0.775;
    let along = |celsius: f32| (celsius - 30.0) / (110.0 - 30.0);
    let mut window = Opening::default()
        .address(crate::mock::address::Address {
            scenario: crate::mock::address::Scenario::Throttling,
            ..crate::mock::address::Address::PLAIN
        })
        .page("hardware/cpu")
        .size(1240.0, 2400.0)
        .open();
    let _ = window.answer_from_mock();
    window.press(Role::RadioButton, "Zeilen");
    window.run(2);
    let palette = window.state.palette();
    let region = window.find(Role::Region, "Temperatur").rect;
    let drawn = window.drawn();
    let inside: Vec<&Drawn> = drawn
        .iter()
        .filter(|each| region.contains(each.rect.center()))
        .collect();
    let mut tracks: Vec<Rect> = inside
        .iter()
        .filter(|each| {
            each.fill == Some(palette.bg_sunken) && (each.rect.height() - 6.0).abs() <= 1.0
        })
        .map(|each| each.rect)
        .collect();
    tracks.sort_by(|a, b| a.min.y.total_cmp(&b.min.y));
    assert_eq!(tracks.len(), 4, "{tracks:?}");
    let mut pieces: Vec<Rect> = inside
        .iter()
        .filter(|each| each.fill == Some(palette.ink_dim) && each.rect.width() <= 1.5)
        .map(|each| each.rect)
        .collect();
    pieces.sort_by(|a, b| a.min.y.total_cmp(&b.min.y));
    assert_eq!(pieces.len(), 4, "{pieces:?}");
    let tall = tracks[1].center().y - tracks[0].center().y;
    let mut readings = Vec::new();
    for (at, (bar, piece)) in tracks.iter().zip(&pieces).enumerate() {
        let figure = inside
            .iter()
            .filter(|each| {
                each.text.is_some()
                    && each.rect.max.x <= bar.min.x
                    && (each.rect.center().y - bar.center().y).abs() < 6.0
            })
            .max_by(|a, b| a.rect.max.x.total_cmp(&b.rect.max.x))
            .and_then(|each| each.text.as_deref())
            .unwrap_or_else(|| panic!("row {}: its figure", at + 1));
        let reading: f32 = figure
            .replace(',', ".")
            .parse()
            .unwrap_or_else(|_| panic!("row {}: no reading in {figure:?}", at + 1));
        assert!(reading > 92.0, "row {}: {reading}", at + 1);
        readings.push(reading);
        let fill = inside
            .iter()
            .filter(|each| {
                each.fill
                    .is_some_and(|fill| fill.a() == 255 && fill != palette.bg_sunken)
                    && (each.rect.min.x - bar.min.x).abs() <= 1.0
                    && (each.rect.center().y - bar.center().y).abs() <= 1.0
                    && each.rect.width() < bar.width() + 1.0
                    && each.rect.width() > 4.0
            })
            .map(|each| each.rect)
            .max_by(|a, b| a.width().total_cmp(&b.width()))
            .unwrap_or_else(|| panic!("row {}: its fill", at + 1));
        let mark = piece.center().x;
        assert!(
            (fill.max.x - bar.min.x - along(reading) * bar.width()).abs() <= 1.0,
            "row {}: {reading} is not at its share of the scale",
            at + 1
        );
        assert!(
            fill.max.x > mark,
            "row {}: the bar ends before the mark",
            at + 1
        );
        assert!(
            (mark - (bar.min.x + MARK_AT * bar.width())).abs() <= 1.0,
            "row {}: the mark",
            at + 1
        );
        assert!(
            (piece.width() - 1.0).abs() <= STILL,
            "row {}: {piece:?}",
            at + 1
        );
    }
    assert!(spread(pieces.iter().map(|piece| piece.center().x)) <= STILL);
    for pair in pieces.windows(2) {
        assert!((pair[1].min.y - pair[0].max.y).abs() <= STILL, "{pieces:?}");
    }
    let first_row = tracks[0].center().y - tall / 2.0;
    let last_row = tracks[3].center().y + tall / 2.0;
    assert!(pieces[0].min.y >= first_row - STILL, "{pieces:?}");
    assert!(pieces[3].max.y <= last_row + STILL, "{pieces:?}");
    // "Drosselpunkt 92 °C", as the catalogue writes it.
    let speech = window.state.speech;
    let said = format!("{} {}", speech.throttle_point(), speech.celsius(92.0));
    let tip = |window: &Window| window.texts().contains(&said);
    window.hover(pieces[0].center());
    window.run(30);
    assert!(tip(&window), "the line's tip as rows");
    window.hover(egui::pos2(0.0, 0.0));
    window.run(2);

    window.press(Role::RadioButton, "Säulen");
    window.run(2);
    let region = window.find(Role::Region, "Temperatur").rect;
    let drawn = window.drawn();
    let inside: Vec<&Drawn> = drawn
        .iter()
        .filter(|each| region.contains(each.rect.center()))
        .collect();
    let mut lanes: Vec<Rect> = inside
        .iter()
        .filter(|each| {
            each.fill == Some(palette.bg_sunken)
                && (each.rect.width() - 14.0).abs() <= 1.0
                && (each.rect.height() - 72.0).abs() <= 1.0
        })
        .map(|each| each.rect)
        .collect();
    lanes.sort_by(|a, b| a.min.x.total_cmp(&b.min.x));
    assert_eq!(lanes.len(), 4, "{lanes:?}");
    let scale = lanes
        .iter()
        .copied()
        .reduce(Rect::union)
        .unwrap_or(Rect::NOTHING);
    let level = scale.max.y - MARK_AT * scale.height();
    for (at, (lane, reading)) in lanes.iter().zip(&readings).enumerate() {
        let core = inside
            .iter()
            .filter(|each| {
                each.fill
                    .is_some_and(|fill| fill.a() == 255 && fill != palette.bg_sunken)
                    && (each.rect.center().x - lane.center().x).abs() <= 1.0
                    && (each.rect.max.y - lane.max.y).abs() <= 1.0
                    && each.rect.height() > 4.0
            })
            .map(|each| each.rect)
            .max_by(|a, b| a.height().total_cmp(&b.height()))
            .unwrap_or_else(|| panic!("column {}: its core", at + 1));
        assert!(
            (lane.max.y - core.min.y - along(*reading) * lane.height()).abs() <= 1.0,
            "column {}: {reading} is not at its share of the scale",
            at + 1
        );
        assert!(core.min.y < level, "column {} ends under the mark", at + 1);
    }
    let line = inside
        .iter()
        .find(|each| {
            each.fill == Some(palette.ink_dim)
                && each.rect.height() <= 1.5
                && each.rect.width() > 40.0
        })
        .map(|each| each.rect)
        .expect("the throttling point's line");
    assert!(
        (line.min.y - level).abs() <= 1.5,
        "{line:?} against {level}"
    );
    assert!(
        (line.min.x - scale.min.x).abs() <= STILL,
        "{line:?} {scale:?}"
    );
    assert!(
        (line.max.x - scale.max.x).abs() <= STILL,
        "{line:?} {scale:?}"
    );
    window.hover(line.center());
    window.run(30);
    assert!(tip(&window), "the line's tip as columns");
}

/// One field: its name, its hour, its figure and its mean.
#[derive(Debug)]
struct Field {
    name: String,
    hour: Rect,
    figure: Rect,
    facts: Rect,
}

/// The four fields over the groups (`fields`).
fn fields(window: &Window) -> Vec<Field> {
    let drawn = window.drawn();
    window
        .find_all(Role::Slider)
        .into_iter()
        .filter_map(|slider| {
            let (name, _) = slider.description.as_deref()?.split_once(" im Verlauf")?;
            let column = |each: &&Drawn| {
                each.text.is_some()
                    && each.rect.max.y <= slider.rect.min.y
                    && each.rect.min.y >= slider.rect.min.y - 70.0
                    && each.rect.min.x >= slider.rect.min.x - 50.0
                    && each.rect.max.x <= slider.rect.max.x + 1.0
            };
            let figure = drawn
                .iter()
                .filter(column)
                .max_by(|a, b| a.rect.height().total_cmp(&b.rect.height()))?
                .boxed;
            let mean = drawn
                .iter()
                .filter(column)
                .find(|each| each.text.as_deref() == Some("Ø"))?;
            let facts = line_at(
                &drawn,
                Rect::from_min_max(
                    egui::pos2(mean.rect.min.x - 1.0, mean.rect.min.y - 4.0),
                    egui::pos2(slider.rect.max.x + 1.0, mean.rect.max.y + 4.0),
                ),
                mean.rect.center().y,
            );
            Some(Field {
                name: name.to_owned(),
                hour: slider.rect,
                figure,
                facts,
            })
        })
        .collect()
}

/// "the chart of a field stands under its figure and the mean on the figure's
/// line", at 1900, 1240, 900 and 560: the four fields; the hour and the mean
/// apart, the mean over the chart and off the figure; beside it at the far
/// end of the line where there is room, and at 560 beside it or under it at
/// its start; the chart under the figure. The mean beside the figure is held
/// to the figure's line by its box.
#[test]
fn the_chart_of_a_field_stands_under_its_figure_at_four_widths() {
    let mut window = Opening::default()
        .page("hardware/cpu")
        .size(1240.0, 2400.0)
        .open();
    let _ = window.answer_from_mock();
    for (width, beside) in [
        (1900.0, Some(true)),
        (1240.0, Some(true)),
        (900.0, Some(true)),
        (560.0, None),
    ] {
        window.resize(width, 2400.0);
        let found = fields(&window);
        let names: Vec<&str> = found.iter().map(|one| one.name.as_str()).collect();
        assert_eq!(
            names,
            ["Temperatur", "Takt", "Auslastung", "Leistung"],
            "{width}"
        );
        for one in &found {
            let said = format!("{width}, {one:?}");
            assert!(
                !one.hour.intersects(one.facts),
                "{said}: the hour under its numbers"
            );
            assert!(
                one.facts.max.y <= one.hour.min.y + 0.5,
                "{said}: the mean over the chart"
            );
            assert!(
                !one.facts.intersects(one.figure),
                "{said}: the mean on the figure"
            );
            let on_the_line = one.facts.min.y < one.figure.max.y - 1.0;
            if let Some(beside) = beside {
                assert_eq!(on_the_line, beside, "{said}");
            }
            if on_the_line {
                assert!(
                    (one.facts.max.x - one.hour.max.x).abs() <= 1.0,
                    "{said}: the line's end"
                );
                assert!(one.facts.min.x > one.figure.max.x, "{said}");
            } else {
                assert!(one.facts.min.y >= one.figure.max.y - 1.0, "{said}");
                assert!(
                    (one.facts.min.x - one.figure.min.x).abs() <= 1.0,
                    "{said}: the start"
                );
            }
            assert!(
                !one.hour.intersects(one.figure),
                "{said}: the chart under its figure"
            );
            assert!(one.hour.min.y >= one.figure.max.y, "{said}");
        }
    }
}
