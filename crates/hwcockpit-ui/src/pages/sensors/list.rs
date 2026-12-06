// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Searching, sorting and grouping the list of every reading, under another
//! name - a module called `sensors` inside `sensors` would say the page
//! twice.
//!
//! A search, a kind, a column and a direction go in, and rows in an order
//! come out; nothing of it needs a window, and all of it has edge cases the
//! tests below hold - a sensor without a reading is not a small number, and
//! names stay ascending inside a group however the groups are turned round.
//!
//! The readings themselves are not in here: every function that needs one is
//! handed the frame's values, in the layout's order.

use std::cmp::Ordering;
use std::collections::BTreeSet;

use hwcockpit_ipc::{SensorInfo, SystemInfo};

use super::glyphs;
use crate::devices::Naming;
use crate::extremes::Extent;
use crate::pages::overview::figures::is_custom;
use crate::shell::icons::Icon;
use crate::shell::palette::{fold, parse};
use crate::words::Words;

/// One row of the table: a sensor, and the place it has in the layout
/// (`Row`). The place is what connects a name to a reading, and what tells
/// two rows apart where a device reports one identifier twice.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Row<'a> {
    pub(crate) sensor: &'a SensorInfo,
    pub(crate) at: usize,
}

/// The row somebody picked: its place, and the sensor that stood there
/// (`Pick`) - neither alone survives a new enumeration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Pick {
    pub(crate) at: usize,
    pub(crate) id: String,
}

/// The columns the table can be sorted by (`Column`, ADR-0194).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Column {
    Name,
    Kind,
    Value,
    Low,
    High,
}

impl Column {
    /// How wide the column is held, in the table's `em` (`ROOM`, decided on
    /// 2026-10-24); the name takes what is left. A held width is a least
    /// width as well.
    pub(crate) fn room(self) -> Option<f32> {
        match self {
            Self::Name => None,
            Self::Kind => Some(8.0),
            Self::Value => Some(13.0),
            Self::Low | Self::High => Some(8.5),
        }
    }

    /// Whether it holds a number, set to the right in the mono face.
    pub(crate) fn numeric(self) -> bool {
        matches!(self, Self::Value | Self::Low | Self::High)
    }
}

/// How the rows are gathered (`Grouping`): the tree of device, kind and
/// sensor (ADR-0194), by kind, by device, or not at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Grouping {
    Tree,
    Kind,
    Device,
    None,
}

impl Grouping {
    /// Every grouping, in the order the tools offer them; the first is the
    /// default.
    pub(crate) const ALL: [Self; 4] = [Self::Tree, Self::Kind, Self::Device, Self::None];

    /// Its word in the address and the catalogue.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Tree => "tree",
            Self::Kind => "kind",
            Self::Device => "device",
            Self::None => "none",
        }
    }

    /// The grouping an address names, or the tree: an
    /// address typed by hand is a way onto the page, not an error.
    pub(crate) fn of(value: Option<&str>) -> Self {
        Self::ALL
            .into_iter()
            .find(|grouping| Some(grouping.word()) == value)
            .unwrap_or(Self::Tree)
    }
}

/// A run of rows drawn together, under a heading where the table is grouped
/// (`Block`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Block<'a> {
    pub(crate) key: String,
    pub(crate) title: Option<String>,
    pub(crate) detail: Option<String>,
    /// The glyph before its name: its device's or its kind's (`glyphs.rs`).
    pub(crate) glyph: Option<Icon>,
    pub(crate) rows: Vec<Row<'a>>,
}

/// The heading of a block, without its rows.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Head {
    pub(crate) key: String,
    pub(crate) title: Option<String>,
    pub(crate) detail: Option<String>,
    /// The glyph before its name: its device's or its kind's (`glyphs.rs`).
    pub(crate) glyph: Option<Icon>,
}

/// How a letter sorts at the collator's first strength: spaces and
/// punctuation before figures, figures before letters, letters without case
/// or accent.
fn class_of(letter: char) -> u8 {
    if letter.is_alphabetic() {
        2
    } else {
        u8::from(letter.is_ascii_digit())
    }
}

/// How names, identifiers and sources are put in order (`NAMES`): as the
/// window's language orders words - case and accents count for nothing, and a run of
/// figures is counted rather than spelled, so `fan/2` stands before
/// `fan/10`. Written out here for the letters a sensor's name is made of:
/// the Latin alphabet with its accents, figures, spaces and punctuation.
pub(crate) fn compare_names(a: &str, b: &str) -> Ordering {
    let (a, b) = (fold(a), fold(b));
    let (mut left, mut right) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (left.peek().copied(), right.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let run = |letters: &mut std::iter::Peekable<std::str::Chars<'_>>| {
                    let mut digits = String::new();
                    while let Some(digit) = letters.peek().copied().filter(char::is_ascii_digit) {
                        digits.push(digit);
                        letters.next();
                    }
                    digits.trim_start_matches('0').to_owned()
                };
                let (x, y) = (run(&mut left), run(&mut right));
                let by = x.len().cmp(&y.len()).then_with(|| x.cmp(&y));
                if by != Ordering::Equal {
                    return by;
                }
            }
            (Some(x), Some(y)) => {
                let by = class_of(x).cmp(&class_of(y)).then_with(|| x.cmp(&y));
                if by != Ordering::Equal {
                    return by;
                }
                left.next();
                right.next();
            }
        }
    }
}

/// The order the kinds are listed in (`ORDER`):
/// temperatures first, then the speeds that answer them, then the rest.
pub(crate) const ORDER: [&str; 15] = [
    "temperature",
    "speed",
    "load",
    "voltage",
    "power",
    "clock",
    "throughput",
    "data",
    "signal",
    "current",
    "flow",
    "level",
    "energy",
    "duration",
    "count",
];

/// Where a kind stands in the list; one this build has no word for goes
/// last.
pub(crate) fn kind_rank(kind: &str) -> usize {
    ORDER
        .iter()
        .position(|known| *known == kind)
        .unwrap_or(ORDER.len())
}

/// A reading of the current frame as a number, for sorting: nothing
/// measured, and a `NaN`, is none (`measured`).
pub(crate) fn measured(values: &[Option<f64>], at: usize) -> Option<f64> {
    values
        .get(at)
        .copied()
        .flatten()
        .filter(|value| value.is_finite())
}

/// Every sensor of a layout's list, in the order the service enumerated them.
pub(crate) fn rows_of(sensors: &[SensorInfo]) -> Vec<Row<'_>> {
    sensors
        .iter()
        .enumerate()
        .map(|(at, sensor)| Row { sensor, at })
        .collect()
}

/// The kinds a machine actually reports, in the order the list has them:
/// only these get a button.
pub(crate) fn kinds_of(rows: &[Row<'_>], words: &dyn Words) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for row in rows {
        if !seen.contains(&row.sensor.kind) {
            seen.push(row.sensor.kind.clone());
        }
    }
    seen.sort_by(|a, b| {
        kind_rank(a)
            .cmp(&kind_rank(b))
            .then_with(|| compare_names(words.kind_label(a), words.kind_label(b)))
    });
    seen
}

/// What is left of the list after the search and the kind (`found`): every
/// word typed has to be found, without case or accents and in any order, in
/// the sensor's name, its identifier, the word for its kind, or the name of
/// its device. A device's name finds nothing where nothing names the
/// devices.
pub(crate) fn found<'a>(
    rows: &[Row<'a>],
    query: &str,
    only_kind: Option<&str>,
    device: Option<&Naming<'_>>,
    words: &dyn Words,
) -> Vec<Row<'a>> {
    let terms = parse(query).terms;
    rows.iter()
        .filter(|row| {
            if only_kind.is_some_and(|kind| row.sensor.kind != kind) {
                return false;
            }
            if terms.is_empty() {
                return true;
            }
            let named = device.map(|device| device.of(&row.sensor.id));
            let haystack = fold(
                &[
                    row.sensor.name.as_str(),
                    row.sensor.id.as_str(),
                    words.kind_label(&row.sensor.kind),
                    named.as_ref().map_or("", |named| named.title.as_str()),
                    named
                        .as_ref()
                        .and_then(|named| named.detail.as_deref())
                        .unwrap_or(""),
                ]
                .join(" "),
            );
            terms.iter().all(|term| haystack.contains(term.as_str()))
        })
        .copied()
        .collect()
}

/// A piece of a name as the tree draws it: marked where the search found it
/// (`Segment`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Segment {
    pub(crate) text: String,
    pub(crate) hit: bool,
}

/// A name taken apart where the words of a search are found in it
/// (ADR-0194): found as `found` finds them, each
/// character folded on its own so that a mark covers whole characters of the
/// name as written; where two words overlap, the marks run together.
pub(crate) fn segments_of(text: &str, query: &str) -> Vec<Segment> {
    let terms = parse(query).terms;
    if terms.is_empty() || text.is_empty() {
        return vec![Segment {
            text: text.to_owned(),
            hit: false,
        }];
    }
    let letters: Vec<char> = text.chars().collect();
    // The folded text as characters, and for each the letter it came from.
    let mut folded: Vec<char> = Vec::new();
    let mut from: Vec<usize> = Vec::new();
    for (at, letter) in letters.iter().enumerate() {
        for piece in fold(&letter.to_string()).chars() {
            folded.push(piece);
            from.push(at);
        }
    }
    let mut hit = vec![false; letters.len()];
    for term in &terms {
        let term: Vec<char> = term.chars().collect();
        if term.is_empty() || term.len() > folded.len() {
            continue;
        }
        for start in 0..=folded.len() - term.len() {
            if folded.get(start..start + term.len()) == Some(term.as_slice()) {
                let first = from.get(start).copied().unwrap_or(0);
                let last = from.get(start + term.len() - 1).copied().unwrap_or(first);
                for marked in hit.iter_mut().take(last + 1).skip(first) {
                    *marked = true;
                }
            }
        }
    }
    let mut segments: Vec<Segment> = Vec::new();
    for (letter, marked) in letters.into_iter().zip(hit) {
        match segments.last_mut() {
            Some(last) if last.hit == marked => last.text.push(letter),
            _ => segments.push(Segment {
                text: letter.to_string(),
                hit: marked,
            }),
        }
    }
    segments
}

/// A list of identifiers as the set the functions below ask.
pub(crate) fn ids_of(ids: &[String]) -> BTreeSet<String> {
    ids.iter().cloned().collect()
}

/// The rows the list draws: what the search and the kind left, without the
/// sensors somebody hid - or with them, while they are shown again
/// (`unhidden`). By identifier: both rows of a device that reports
/// one twice go together.
pub(crate) fn unhidden<'a>(
    rows: &[Row<'a>],
    hidden: &BTreeSet<String>,
    shown_too: bool,
) -> Vec<Row<'a>> {
    if shown_too || hidden.is_empty() {
        return rows.to_vec();
    }
    rows.iter()
        .filter(|row| !hidden.contains(&row.sensor.id))
        .copied()
        .collect()
}

/// How many of these rows are hidden - of the rows, not of the stored list.
pub(crate) fn hidden_among(rows: &[Row<'_>], hidden: &BTreeSet<String>) -> usize {
    if hidden.is_empty() {
        return 0;
    }
    rows.iter()
        .filter(|row| hidden.contains(&row.sensor.id))
        .count()
}

/// The blocks with the favourites of each standing first, inside the
/// grouping and not over it; each half keeps the
/// order of the column in force.
pub(crate) fn favourites_first<'a>(
    blocks: &[Block<'a>],
    favourites: &BTreeSet<String>,
) -> Vec<Block<'a>> {
    if favourites.is_empty() {
        return blocks.to_vec();
    }
    blocks
        .iter()
        .map(|block| {
            let (mut first, rest): (Vec<Row<'a>>, Vec<Row<'a>>) = block
                .rows
                .iter()
                .partition(|row| favourites.contains(&row.sensor.id));
            first.extend(rest);
            Block {
                rows: first,
                ..block.clone()
            }
        })
        .collect()
}

/// The lowest and the highest of the hour of the sensor at a place
/// (`Extents`).
pub(crate) type Extents<'e> = &'e dyn Fn(usize) -> Option<Extent>;

/// The tie-breaker under every column: the name, and then the place.
pub(crate) fn by_name(a: &Row<'_>, b: &Row<'_>) -> Ordering {
    compare_names(&a.sensor.name, &b.sensor.name).then(a.at.cmp(&b.at))
}

/// Two numbers that may be missing, in the order of a column: nothing
/// measured stays at the end either way (`numbers`).
fn numbers(x: Option<f64>, y: Option<f64>, ascending: bool, a: &Row<'_>, b: &Row<'_>) -> Ordering {
    match (x, y) {
        (None, None) => by_name(a, b),
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(x), Some(y)) => {
            let by = x.partial_cmp(&y).unwrap_or(Ordering::Equal);
            let by = if ascending { by } else { by.reverse() };
            by.then_with(|| by_name(a, b))
        }
    }
}

/// How two rows compare under the column in force (`order`): the direction
/// applies to the column itself, so names stay ascending inside a group
/// however the groups are turned round.
pub(crate) fn order(
    a: &Row<'_>,
    b: &Row<'_>,
    column: Column,
    ascending: bool,
    values: &[Option<f64>],
    extents: Extents<'_>,
    words: &dyn Words,
) -> Ordering {
    let turned = |by: Ordering| if ascending { by } else { by.reverse() };
    match column {
        Column::Value => numbers(
            measured(values, a.at),
            measured(values, b.at),
            ascending,
            a,
            b,
        ),
        Column::Low => numbers(
            extents(a.at).map(|extent| extent.low),
            extents(b.at).map(|extent| extent.low),
            ascending,
            a,
            b,
        ),
        Column::High => numbers(
            extents(a.at).map(|extent| extent.high),
            extents(b.at).map(|extent| extent.high),
            ascending,
            a,
            b,
        ),
        Column::Kind => turned(
            kind_rank(&a.sensor.kind)
                .cmp(&kind_rank(&b.sensor.kind))
                .then_with(|| {
                    compare_names(
                        words.kind_label(&a.sensor.kind),
                        words.kind_label(&b.sensor.kind),
                    )
                }),
        )
        .then_with(|| by_name(a, b)),
        Column::Name => turned(by_name(a, b)),
    }
}

/// The rows in the order in force, or as they came where no column is
/// (`sorted`).
pub(crate) fn sorted<'a>(
    rows: &[Row<'a>],
    column: Option<Column>,
    ascending: bool,
    values: &[Option<f64>],
    extents: Extents<'_>,
    words: &dyn Words,
) -> Vec<Row<'a>> {
    let mut rows = rows.to_vec();
    if let Some(column) = column {
        rows.sort_by(|a, b| order(a, b, column, ascending, values, extents, words));
    }
    rows
}

/// The device a sensor belongs to, as a heading: the custom
/// sensors are one group of their own.
pub(crate) fn device_head(sensor: &SensorInfo, device: &Naming<'_>, words: &dyn Words) -> Head {
    if is_custom(&sensor.id) {
        return Head {
            key: glyphs::CUSTOM.to_owned(),
            title: Some(words.custom_sensors().to_owned()),
            detail: None,
            glyph: glyphs::of_device(glyphs::CUSTOM),
        };
    }
    let named = device.of(&sensor.id);
    Head {
        key: format!("device:{}", named.prefix),
        glyph: glyphs::of_device(&named.prefix),
        title: Some(named.title),
        detail: named.detail,
    }
}

/// The heading a row is drawn under, by kind or by device.
fn head_of(sensor: &SensorInfo, by_kind: bool, device: &Naming<'_>, words: &dyn Words) -> Head {
    if by_kind {
        return Head {
            key: format!("kind:{}", sensor.kind),
            title: Some(words.kind_label(&sensor.kind).to_owned()),
            detail: None,
            glyph: glyphs::of_kind(&sensor.kind),
        };
    }
    device_head(sensor, device, words)
}

/// The rows as they are drawn: in blocks under a heading, or in one unnamed
/// run. The rows come in sorted, and every block keeps them in
/// that order. By kind in the order of the kind switches - turned round
/// while the kind is the column in force, descending; by device in the order
/// the enumeration first names each, the custom sensors last.
pub(crate) fn blocks_of<'a>(
    rows: &[Row<'a>],
    grouping: Grouping,
    column: Column,
    ascending: bool,
    device: &Naming<'_>,
    words: &dyn Words,
) -> Vec<Block<'a>> {
    if matches!(grouping, Grouping::None | Grouping::Tree) {
        return vec![Block {
            key: "all".to_owned(),
            title: None,
            detail: None,
            glyph: None,
            rows: rows.to_vec(),
        }];
    }
    let by_kind = grouping == Grouping::Kind;
    // Each block with where it stands: its first place, its kind, whether
    // it is the custom sensors'.
    let mut blocks: Vec<(Block<'a>, usize, String, bool)> = Vec::new();
    for row in rows {
        let head = head_of(row.sensor, by_kind, device, words);
        if let Some((block, first, _, _)) = blocks
            .iter_mut()
            .find(|(block, _, _, _)| block.key == head.key)
        {
            block.rows.push(*row);
            *first = (*first).min(row.at);
            continue;
        }
        let custom = head.key == glyphs::CUSTOM;
        blocks.push((
            Block {
                key: head.key,
                title: head.title,
                detail: head.detail,
                glyph: head.glyph,
                rows: vec![*row],
            },
            row.at,
            row.sensor.kind.clone(),
            custom,
        ));
    }
    let turned = by_kind && column == Column::Kind && !ascending;
    blocks.sort_by(
        |(_, x_first, x_kind, x_custom), (_, y_first, y_kind, y_custom)| {
            if by_kind {
                let by = kind_rank(x_kind).cmp(&kind_rank(y_kind)).then_with(|| {
                    compare_names(words.kind_label(x_kind), words.kind_label(y_kind))
                });
                if turned { by.reverse() } else { by }
            } else {
                x_custom.cmp(y_custom).then(x_first.cmp(y_first))
            }
        },
    );
    blocks.into_iter().map(|(block, _, _, _)| block).collect()
}

/// A USB device the service knows and does not read, as the page stands it
/// (`Unread`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Unread {
    pub(crate) key: String,
    pub(crate) line: String,
    pub(crate) why: &'static str,
}

/// The USB devices the service knows by vendor and product and does not
/// read (ADR-0182): one line each, in the order the
/// service lists them.
pub(crate) fn unread_devices(info: Option<&SystemInfo>, words: &dyn Words) -> Vec<Unread> {
    let Some(info) = info else {
        return Vec::new();
    };
    info.usb
        .iter()
        .enumerate()
        .filter_map(|(at, device)| {
            let absent = device
                .absent
                .as_deref()
                .filter(|absent| !absent.is_empty())?;
            Some(Unread {
                key: format!("{}:{}:{at}", device.vendor_id, device.product_id),
                line: words.usb_unread(&device.name, absent),
                why: words.usb_unread_why(absent),
            })
        })
        .collect()
}

/// The lines the page draws under the table, after the search and the kind:
/// none under a kind - a device that gives no reading has
/// no kind -, and those the search finds in the line as it stands.
pub(crate) fn unread_found(lines: &[Unread], query: &str, only_kind: Option<&str>) -> Vec<Unread> {
    if only_kind.is_some() {
        return Vec::new();
    }
    let terms = parse(query).terms;
    lines
        .iter()
        .filter(|line| {
            let haystack = fold(&line.line);
            terms.iter().all(|term| haystack.contains(term.as_str()))
        })
        .cloned()
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::json;

    use super::*;
    use crate::devices::KnownNames;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    pub(crate) fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    /// A sensor as the service lists it.
    pub(crate) fn sensor(id: &str, kind: &str, name: &str) -> SensorInfo {
        serde_json::from_value(json!({ "id": id, "kind": kind, "name": name })).expect("a sensor")
    }

    /// A list in the order a service would enumerate it.
    pub(crate) fn list(sensors: &[(&str, &str, &str)]) -> Vec<SensorInfo> {
        sensors
            .iter()
            .map(|(id, kind, name)| sensor(id, kind, name))
            .collect()
    }

    pub(crate) fn info(value: &serde_json::Value) -> SystemInfo {
        let mut base = json!({
            "service": "0.1.0", "protocol": 1, "driver": { "usable": true },
            "chips": [], "warnings": [],
        });
        if let (Some(base), Some(extra)) = (base.as_object_mut(), value.as_object()) {
            base.extend(extra.clone());
        }
        serde_json::from_value(base).expect("a description")
    }

    fn none(_: usize) -> Option<Extent> {
        None
    }

    /// The signal is listed after the interfaces' two other kinds and before
    /// the drives', and the USB devices' kinds after the signal and before
    /// the drives' kinds.
    #[test]
    fn the_signal_current_and_flow_stand_after_the_interfaces_and_before_the_drives() {
        assert_eq!(kind_rank("signal"), kind_rank("data") + 1);
        assert!(kind_rank("signal") < kind_rank("duration"));
        assert_eq!(kind_rank("current"), kind_rank("signal") + 1);
        assert_eq!(kind_rank("flow"), kind_rank("current") + 1);
        assert!(kind_rank("flow") < kind_rank("duration"));
    }

    /// The battery's kinds are listed after the flow and before the drives'
    /// kinds (ADR-0186).
    #[test]
    fn the_battery_s_kinds_stand_after_the_flow_and_before_the_drives() {
        assert_eq!(kind_rank("level"), kind_rank("flow") + 1);
        assert_eq!(kind_rank("energy"), kind_rank("level") + 1);
        assert!(kind_rank("energy") < kind_rank("duration"));
    }

    fn names(rows: &[Row<'_>]) -> Vec<String> {
        rows.iter().map(|row| row.sensor.name.clone()).collect()
    }

    fn search() -> Vec<SensorInfo> {
        list(&[
            ("lpc/nct6798d/temp/0", "temperature", "CPU"),
            ("lpc/nct6798d/fan/0", "speed", "Gehäuse hinten"),
            ("gpu/0/temp/0", "temperature", "Grafik"),
        ])
    }

    #[test]
    fn found_is_everything_while_nothing_is_asked_for() {
        let speech = speech();
        let sensors = search();
        let rows = rows_of(&sensors);
        assert_eq!(found(&rows, "", None, None, &*speech).len(), 3);
    }

    #[test]
    fn found_reads_the_name_and_the_identifier_in_either_case() {
        let speech = speech();
        let sensors = search();
        let rows = rows_of(&sensors);
        assert_eq!(names(&found(&rows, "cpu", None, None, &*speech)), ["CPU"]);
        assert_eq!(
            names(&found(&rows, "GPU/0", None, None, &*speech)),
            ["Grafik"]
        );
        // A pasted line carries its blanks.
        assert_eq!(found(&rows, "  grafik  ", None, None, &*speech).len(), 1);
    }

    #[test]
    fn found_narrows_to_one_kind_and_to_the_kind_and_the_search_together() {
        let speech = speech();
        let sensors = search();
        let rows = rows_of(&sensors);
        assert_eq!(
            found(&rows, "", Some("temperature"), None, &*speech).len(),
            2
        );
        assert_eq!(
            found(&rows, "cpu", Some("temperature"), None, &*speech).len(),
            1
        );
        assert_eq!(found(&rows, "cpu", Some("speed"), None, &*speech).len(), 0);
    }

    /// The palette's search.
    #[test]
    fn found_wants_every_word_in_any_order_past_accents_and_case() {
        let speech = speech();
        let sensors = search();
        let rows = rows_of(&sensors);
        let named = |query: &str| names(&found(&rows, query, None, None, &*speech));
        assert_eq!(named("temp cpu"), ["CPU"]);
        assert_eq!(named("nct6798d temp"), ["CPU"]);
        assert_eq!(named("cpu fan"), Vec::<String>::new());
        assert_eq!(found(&rows, "GEHAUSE", None, None, &*speech).len(), 1);
        // "Drehzahl" is what the kind column says for a speed.
        assert_eq!(named("drehzahl"), ["Gehäuse hinten"]);
    }

    #[test]
    fn found_finds_a_device_by_its_name_where_the_devices_are_named() {
        let speech = speech();
        let sensors = search();
        let rows = rows_of(&sensors);
        let info = info(&json!({
            "chips": [{ "prefix": "lpc/nct6798d", "model": "Nuvoton NCT6798D", "writable": true, "trust": "read-verified" }],
        }));
        let device = Naming::new(Some(&info), KnownNames::default(), &*speech);
        assert_eq!(
            found(&rows, "nuvoton", None, Some(&device), &*speech).len(),
            2
        );
        assert_eq!(found(&rows, "nuvoton", None, None, &*speech).len(), 0);
    }

    #[test]
    fn the_kinds_stand_in_the_order_of_the_list_each_once_an_unknown_one_last() {
        let speech = speech();
        let sensors = list(&[
            ("a/load/0", "load", ""),
            ("a/fan/0", "speed", ""),
            ("a/temp/0", "temperature", ""),
            ("a/temp/1", "temperature", ""),
        ]);
        assert_eq!(
            kinds_of(&rows_of(&sensors), &*speech),
            ["temperature", "speed", "load"]
        );
        let sensors = list(&[("a/x/0", "flux", ""), ("a/temp/0", "temperature", "")]);
        assert_eq!(
            kinds_of(&rows_of(&sensors), &*speech),
            ["temperature", "flux"]
        );
    }

    #[test]
    fn the_numbers_in_a_name_are_counted_rather_than_spelled() {
        let speech = speech();
        let sensors = list(&[
            ("lpc/fan/10", "speed", "Fan 10"),
            ("lpc/fan/2", "speed", "Fan 2"),
        ]);
        let rows = sorted(
            &rows_of(&sensors),
            Some(Column::Name),
            true,
            &[],
            &none,
            &*speech,
        );
        assert_eq!(names(&rows), ["Fan 2", "Fan 10"]);
    }

    #[test]
    fn the_rows_stay_as_the_service_gave_them_where_no_column_is_in_force() {
        let speech = speech();
        let sensors = list(&[("a/b/2", "speed", "Zulu"), ("a/b/1", "speed", "Alfa")]);
        let rows = sorted(&rows_of(&sensors), None, true, &[], &none, &*speech);
        assert_eq!(names(&rows), ["Zulu", "Alfa"]);
    }

    #[test]
    fn the_lowest_and_the_highest_sort_a_sensor_without_them_last_both_ways() {
        let speech = speech();
        let sensors = list(&[
            ("a/temp/0", "temperature", "mittel"),
            ("a/temp/1", "temperature", "ohne"),
            ("a/temp/2", "temperature", "kalt"),
        ]);
        let extents = |at: usize| match at {
            0 => Some(Extent {
                low: 30.0,
                high: 50.0,
            }),
            2 => Some(Extent {
                low: 20.0,
                high: 60.0,
            }),
            _ => None,
        };
        let rows = rows_of(&sensors);
        let order = |column, ascending| {
            names(&sorted(
                &rows,
                Some(column),
                ascending,
                &[],
                &extents,
                &*speech,
            ))
        };
        assert_eq!(order(Column::Low, true), ["kalt", "mittel", "ohne"]);
        assert_eq!(order(Column::Low, false), ["mittel", "kalt", "ohne"]);
        assert_eq!(order(Column::High, true), ["mittel", "kalt", "ohne"]);
        assert_eq!(order(Column::High, false), ["kalt", "mittel", "ohne"]);
    }

    #[test]
    fn a_sensor_without_a_reading_stays_at_the_end_of_the_value_column() {
        let speech = speech();
        let sensors = list(&[
            ("a/temp/0", "temperature", "kalt"),
            ("a/temp/1", "temperature", "still"),
            ("a/temp/2", "temperature", "warm"),
        ]);
        let values = [Some(30.0), None, Some(70.0)];
        let rows = rows_of(&sensors);
        let order = |ascending| {
            names(&sorted(
                &rows,
                Some(Column::Value),
                ascending,
                &values,
                &none,
                &*speech,
            ))
        };
        assert_eq!(order(true), ["kalt", "warm", "still"]);
        assert_eq!(order(false), ["warm", "kalt", "still"]);
    }

    #[test]
    fn a_reading_that_arrived_as_nan_is_no_reading() {
        let speech = speech();
        let values = [Some(f64::NAN), Some(30.0)];
        assert_eq!(measured(&values, 0), None);
        assert_eq!(measured(&values, 1), Some(30.0));
        let sensors = list(&[
            ("a/temp/0", "temperature", "wirr"),
            ("a/temp/1", "temperature", "kalt"),
        ]);
        let rows = sorted(
            &rows_of(&sensors),
            Some(Column::Value),
            true,
            &values,
            &none,
            &*speech,
        );
        assert_eq!(names(&rows), ["kalt", "wirr"]);
    }

    #[test]
    fn the_names_stay_ascending_inside_a_kind_however_the_kinds_are_turned() {
        let speech = speech();
        let sensors = list(&[
            ("a/fan/0", "speed", "Bravo"),
            ("a/temp/0", "temperature", "Zulu"),
            ("a/fan/1", "speed", "Alfa"),
            ("a/temp/1", "temperature", "Alfa"),
        ]);
        let rows = rows_of(&sensors);
        let order = |ascending| {
            names(&sorted(
                &rows,
                Some(Column::Kind),
                ascending,
                &[],
                &none,
                &*speech,
            ))
        };
        assert_eq!(order(true), ["Alfa", "Zulu", "Alfa", "Bravo"]);
        assert_eq!(order(false), ["Alfa", "Bravo", "Alfa", "Zulu"]);
    }

    #[test]
    fn two_rows_of_one_identifier_are_told_apart_by_their_place() {
        let speech = speech();
        let sensors = list(&[
            ("a/temp/0", "temperature", "gleich"),
            ("a/temp/0", "temperature", "gleich"),
        ]);
        let rows = sorted(
            &rows_of(&sensors),
            Some(Column::Name),
            true,
            &[],
            &none,
            &*speech,
        );
        assert_eq!(rows.iter().map(|row| row.at).collect::<Vec<_>>(), [0, 1]);
    }

    fn blocks_info() -> SystemInfo {
        info(&json!({
            "chips": [{ "prefix": "lpc/nct6798d", "model": "Nuvoton NCT6798D", "writable": true, "trust": "read-verified" }],
            "processor": {
                "vendor": "intel", "brand": "Intel Core i7", "family": 6, "model": 58,
                "sensor": "cpu/0/temp/package", "reading": "package",
                "module": { "name": "IntelMSR", "release": "PawnIO.Modules 0.2.3" },
            },
        }))
    }

    /// A board's two readings, the processor's, a custom one and a drive's.
    fn blocks_list() -> Vec<SensorInfo> {
        list(&[
            ("lpc/nct6798d/temp/0", "temperature", "SYSTIN"),
            ("lpc/nct6798d/fan/0", "speed", "Gehäuse"),
            ("cpu/0/temp/package", "temperature", "Package"),
            ("custom/avg", "temperature", "Mittel"),
            ("storage/0/temp/composite", "temperature", "SSD"),
        ])
    }

    fn titles(blocks: &[Block<'_>]) -> Vec<Option<String>> {
        blocks.iter().map(|block| block.title.clone()).collect()
    }

    fn some(words: &[&str]) -> Vec<Option<String>> {
        words.iter().map(|word| Some((*word).to_owned())).collect()
    }

    #[test]
    fn the_rows_gather_under_their_kind_in_the_order_of_the_switches_under_any_column() {
        let speech = speech();
        let info = blocks_info();
        let device = Naming::new(Some(&info), KnownNames::default(), &*speech);
        let sensors = blocks_list();
        let rows = rows_of(&sensors);
        let blocks = blocks_of(&rows, Grouping::Kind, Column::Name, true, &device, &*speech);
        assert_eq!(titles(&blocks), some(&["Temperatur", "Drehzahl"]));
        assert_eq!(
            blocks
                .iter()
                .map(|block| block.rows.len())
                .collect::<Vec<_>>(),
            [4, 1]
        );
        let ordered = sorted(&rows, Some(Column::Name), false, &[], &none, &*speech);
        let blocks = blocks_of(
            &ordered,
            Grouping::Kind,
            Column::Name,
            false,
            &device,
            &*speech,
        );
        assert_eq!(titles(&blocks), some(&["Temperatur", "Drehzahl"]));
        assert_eq!(
            names(&blocks[0].rows),
            ["SYSTIN", "SSD", "Package", "Mittel"]
        );
        let blocks = blocks_of(
            &rows,
            Grouping::Kind,
            Column::Kind,
            false,
            &device,
            &*speech,
        );
        assert_eq!(titles(&blocks), some(&["Drehzahl", "Temperatur"]));
    }

    #[test]
    fn the_rows_gather_under_their_device_in_the_layouts_order_custom_ones_last() {
        let speech = speech();
        let info = blocks_info();
        let device = Naming::new(Some(&info), KnownNames::default(), &*speech);
        let sensors = blocks_list();
        let rows = rows_of(&sensors);
        let ordered = sorted(&rows, Some(Column::Name), false, &[], &none, &*speech);
        let blocks = blocks_of(
            &ordered,
            Grouping::Device,
            Column::Name,
            false,
            &device,
            &*speech,
        );
        assert_eq!(
            titles(&blocks),
            some(&[
                "Nuvoton NCT6798D",
                "Intel Core i7",
                "Datenträger",
                "Eigene Sensoren"
            ])
        );
        assert_eq!(names(&blocks[0].rows), ["SYSTIN", "Gehäuse"]);
        // Known only by its class: its prefix beside it; a chip needs none.
        let blocks = blocks_of(
            &rows,
            Grouping::Device,
            Column::Name,
            true,
            &device,
            &*speech,
        );
        let drive = blocks
            .iter()
            .find(|block| block.title.as_deref() == Some("Datenträger"))
            .expect("the drive's block");
        assert_eq!(drive.detail.as_deref(), Some("storage/0"));
        assert_eq!(blocks[0].detail, None);
        // Every custom sensor in one group, not one apiece.
        let custom = list(&[
            ("custom/a", "temperature", "A"),
            ("custom/b", "temperature", "B"),
        ]);
        let blocks = blocks_of(
            &rows_of(&custom),
            Grouping::Device,
            Column::Name,
            true,
            &device,
            &*speech,
        );
        assert_eq!(titles(&blocks), some(&["Eigene Sensoren"]));
    }

    #[test]
    fn nothing_grouped_is_one_unnamed_run_and_nothing_is_nothing() {
        let speech = speech();
        let info = blocks_info();
        let device = Naming::new(Some(&info), KnownNames::default(), &*speech);
        let sensors = blocks_list();
        let rows = rows_of(&sensors);
        let blocks = blocks_of(&rows, Grouping::None, Column::Kind, true, &device, &*speech);
        assert_eq!(titles(&blocks), [None]);
        assert_eq!(blocks[0].rows.len(), 5);
        assert_eq!(
            blocks_of(&[], Grouping::Kind, Column::Kind, true, &device, &*speech),
            []
        );
        assert_eq!(
            blocks_of(&[], Grouping::Device, Column::Kind, true, &device, &*speech),
            []
        );
        let empty = blocks_of(&[], Grouping::None, Column::Kind, true, &device, &*speech);
        assert_eq!(empty.len(), 1);
        assert!(empty[0].rows.is_empty() && empty[0].key == "all");
    }

    /// A block by kind carries its kind's glyph, one by device its device's,
    /// the custom sensors' the curves' glyph, and the one unnamed run none
    /// (asked for on 2026-11-21, `glyphs.rs`).
    #[test]
    fn each_block_carries_the_glyph_of_its_kind_or_its_device() {
        let speech = speech();
        let info = blocks_info();
        let device = Naming::new(Some(&info), KnownNames::default(), &*speech);
        let sensors = blocks_list();
        let rows = rows_of(&sensors);
        let glyphs = |grouping| {
            blocks_of(&rows, grouping, Column::Name, true, &device, &*speech)
                .iter()
                .map(|block| block.glyph)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            glyphs(Grouping::Kind),
            [Some(Icon::Temperature), Some(Icon::Speed)]
        );
        assert_eq!(
            glyphs(Grouping::Device),
            [
                Some(Icon::Board),
                Some(Icon::Processor),
                Some(Icon::Drives),
                Some(Icon::Curves)
            ]
        );
        assert_eq!(glyphs(Grouping::None), [None]);
    }

    #[test]
    fn the_grouping_is_read_from_the_address_and_is_the_tree_for_anything_else() {
        assert_eq!(Grouping::of(Some("device")), Grouping::Device);
        assert_eq!(Grouping::of(Some("none")), Grouping::None);
        assert_eq!(Grouping::of(Some("kind")), Grouping::Kind);
        assert_eq!(Grouping::of(Some("tree")), Grouping::Tree);
        assert_eq!(Grouping::of(None), Grouping::Tree);
        assert_eq!(Grouping::of(Some("chip")), Grouping::Tree);
        assert_eq!(Grouping::of(Some("")), Grouping::Tree);
    }

    fn marked(text: &str, query: &str) -> String {
        segments_of(text, query)
            .into_iter()
            .map(|piece| {
                if piece.hit {
                    format!("[{}]", piece.text)
                } else {
                    piece.text
                }
            })
            .collect()
    }

    #[test]
    fn every_word_of_the_search_is_marked_without_case_or_accents() {
        assert_eq!(marked("Lüfter 2", "lufter"), "[Lüfter] 2");
        assert_eq!(marked("CPU Package", "package cpu"), "[CPU] [Package]");
        assert_eq!(marked("Temp 1 und Temp 2", "temp"), "[Temp] 1 und [Temp] 2");
    }

    #[test]
    fn overlapping_words_run_together_and_nothing_found_marks_nothing() {
        assert_eq!(marked("Gehäuse", "geh häu"), "[Gehäu]se");
        assert_eq!(marked("Gehäuse", ""), "Gehäuse");
        assert_eq!(marked("Gehäuse", "lpc"), "Gehäuse");
        assert_eq!(
            segments_of("Gehäuse", "lpc"),
            [Segment {
                text: "Gehäuse".to_owned(),
                hit: false
            }]
        );
    }

    #[test]
    fn a_composed_letter_stays_whole_where_only_its_folded_part_is_typed() {
        assert_eq!(marked("Café", "cafe"), "[Café]");
        assert_eq!(marked("Ärger", "a"), "[Ä]rger");
    }

    fn marks_list() -> Vec<SensorInfo> {
        list(&[
            ("lpc/nct6798d/temp/0", "temperature", "SYSTIN"),
            ("lpc/nct6798d/fan/0", "speed", "Gehäuse"),
            ("cpu/0/temp/package", "temperature", "Package"),
        ])
    }

    #[test]
    fn the_hidden_sensors_leave_the_list_and_nothing_else_until_shown_again() {
        let sensors = marks_list();
        let rows = rows_of(&sensors);
        let hidden = ids_of(&["lpc/nct6798d/fan/0".to_owned()]);
        assert_eq!(
            names(&unhidden(&rows, &hidden, false)),
            ["SYSTIN", "Package"]
        );
        assert_eq!(
            names(&unhidden(&rows, &hidden, true)),
            ["SYSTIN", "Gehäuse", "Package"]
        );
        assert_eq!(unhidden(&rows, &ids_of(&[]), false), rows);
        // A stored mark is a name, and a name cannot mean one of two rows.
        let twins = list(&[
            ("a/b", "speed", "Eins"),
            ("a/b", "speed", "Zwei"),
            ("c/d", "speed", ""),
        ]);
        assert_eq!(
            unhidden(&rows_of(&twins), &ids_of(&["a/b".to_owned()]), false).len(),
            1
        );
    }

    #[test]
    fn the_hidden_rows_of_this_machine_are_counted_not_the_names_stored() {
        let sensors = marks_list();
        let rows = rows_of(&sensors);
        let hidden = ids_of(&[
            "lpc/nct6798d/fan/0".to_owned(),
            "storage/9/temp/composite".to_owned(),
        ]);
        assert_eq!(hidden_among(&rows, &hidden), 1);
        assert_eq!(hidden_among(&rows, &ids_of(&[])), 0);
        assert_eq!(hidden_among(&[], &hidden), 0);
    }

    fn drawn(
        grouping: Grouping,
        favourites: &[&str],
        column: Column,
        ascending: bool,
    ) -> Vec<Vec<String>> {
        let speech = speech();
        let info = info(&json!({
            "chips": [{ "prefix": "lpc/nct6798d", "model": "Nuvoton NCT6798D", "writable": true, "trust": "read-verified" }],
        }));
        let device = Naming::new(Some(&info), KnownNames::default(), &*speech);
        let sensors = list(&[
            ("lpc/nct6798d/temp/0", "temperature", "AUXTIN"),
            ("lpc/nct6798d/temp/1", "temperature", "CPUTIN"),
            ("lpc/nct6798d/temp/2", "temperature", "SYSTIN"),
            ("lpc/nct6798d/fan/0", "speed", "Gehäuse hinten"),
            ("lpc/nct6798d/fan/1", "speed", "Gehäuse vorn"),
        ]);
        let values = [Some(30.0), Some(50.0), Some(40.0), Some(900.0), Some(700.0)];
        let rows = sorted(
            &rows_of(&sensors),
            Some(column),
            ascending,
            &values,
            &none,
            &*speech,
        );
        let blocks = blocks_of(&rows, grouping, column, ascending, &device, &*speech);
        let favourites: Vec<String> = favourites.iter().map(|id| (*id).to_owned()).collect();
        favourites_first(&blocks, &ids_of(&favourites))
            .iter()
            .map(|block| names(&block.rows))
            .collect()
    }

    #[test]
    fn a_favourite_stands_at_the_head_of_its_own_group() {
        assert_eq!(
            drawn(
                Grouping::Kind,
                &["lpc/nct6798d/temp/2", "lpc/nct6798d/fan/1"],
                Column::Name,
                true
            ),
            [
                vec!["SYSTIN", "AUXTIN", "CPUTIN"],
                vec!["Gehäuse vorn", "Gehäuse hinten"]
            ]
        );
        assert_eq!(
            drawn(
                Grouping::None,
                &["lpc/nct6798d/temp/2", "lpc/nct6798d/fan/1"],
                Column::Name,
                true
            ),
            [vec![
                "Gehäuse vorn",
                "SYSTIN",
                "AUXTIN",
                "CPUTIN",
                "Gehäuse hinten"
            ]]
        );
        // The column sorts on both sides of the line.
        assert_eq!(
            drawn(
                Grouping::Kind,
                &["lpc/nct6798d/temp/0", "lpc/nct6798d/temp/2"],
                Column::Value,
                false
            )[0],
            ["SYSTIN", "AUXTIN", "CPUTIN"]
        );
    }

    #[test]
    fn no_favourite_here_changes_nothing() {
        let plain = drawn(Grouping::Kind, &[], Column::Name, true);
        assert_eq!(
            plain,
            [
                vec!["AUXTIN", "CPUTIN", "SYSTIN"],
                vec!["Gehäuse hinten", "Gehäuse vorn"]
            ]
        );
        assert_eq!(
            drawn(
                Grouping::Kind,
                &["storage/9/temp/composite"],
                Column::Name,
                true
            ),
            plain
        );
    }

    fn usb(devices: &serde_json::Value) -> SystemInfo {
        info(&json!({ "usb": devices }))
    }

    #[test]
    fn a_device_known_and_not_read_is_said_not_read_and_one_held_held() {
        let speech = speech();
        let info = usb(&json!([
            { "name": "NZXT Kraken X", "prefix": "hid/kraken-x/0", "vendor_id": 7793, "product_id": 5902 },
            { "name": "NZXT GRID+ V3", "absent": "not_read", "vendor_id": 7793, "product_id": 5905 },
        ]));
        let lines = unread_devices(Some(&info), &*speech);
        assert_eq!(
            lines
                .iter()
                .map(|line| line.line.as_str())
                .collect::<Vec<_>>(),
            ["NZXT GRID+ V3 – wird von HardwareCockpit nicht gelesen"]
        );
        assert!(lines[0].why.contains("erkennt das Gerät"));
        let info = usb(
            &json!([{ "name": "Arctic Fan Controller", "absent": "held", "vendor_id": 14596, "product_id": 61441 }]),
        );
        assert_eq!(
            unread_devices(Some(&info), &*speech)[0].line,
            "Arctic Fan Controller – von einem anderen Programm belegt, wird von HardwareCockpit nicht gelesen"
        );
        let info =
            usb(&json!([{ "name": "Gerät", "absent": "busy", "vendor_id": 1, "product_id": 2 }]));
        assert_eq!(
            unread_devices(Some(&info), &*speech)[0].line,
            "Gerät – wird von HardwareCockpit nicht gelesen"
        );
        assert_eq!(unread_devices(Some(&usb(&json!([]))), &*speech), []);
        assert_eq!(unread_devices(None, &*speech), []);
    }

    #[test]
    fn the_lines_under_the_table_follow_its_search_and_go_under_a_kind() {
        let lines = [
            Unread { key: "a".to_owned(), line: "NZXT GRID+ V3 – wird von HardwareCockpit nicht gelesen".to_owned(), why: "" },
            Unread {
                key: "b".to_owned(),
                line: "Arctic Fan Controller – von einem anderen Programm belegt, wird von HardwareCockpit nicht gelesen".to_owned(),
                why: "",
            },
        ];
        let keys = |query: &str, kind: Option<&str>| {
            unread_found(&lines, query, kind)
                .into_iter()
                .map(|line| line.key)
                .collect::<Vec<_>>()
        };
        assert_eq!(keys("", None), ["a", "b"]);
        assert_eq!(keys("   ", None), ["a", "b"]);
        assert_eq!(keys("", Some("temperature")), Vec::<String>::new());
        assert_eq!(keys("grid", Some("fan")), Vec::<String>::new());
        assert_eq!(keys("grid nzxt", None), ["a"]);
        assert_eq!(keys("BELEGT arctic", None), ["b"]);
        assert_eq!(keys("hardwarecockpit", None), ["a", "b"]);
        assert_eq!(keys("grid arctic", None), Vec::<String>::new());
    }

    #[test]
    fn names_compare_without_case_or_accent_and_count_their_figures() {
        assert_eq!(compare_names("fan/2", "fan/10"), Ordering::Less);
        assert_eq!(compare_names("Gehäuse", "gehause"), Ordering::Equal);
        assert_eq!(compare_names("Alfa", "bravo"), Ordering::Less);
        assert_eq!(compare_names("Fan 02", "Fan 2"), Ordering::Equal);
    }
}
