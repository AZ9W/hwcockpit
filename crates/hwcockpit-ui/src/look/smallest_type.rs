// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The smallest type in the window, and what holds each piece of it down.
//!
//! The ladder has a bottom rung, [`size::CAPS`], 10.5 points (ADR-0072).
//! The axis unit of the two plots stands on it - a unit set smaller than
//! the figure it belongs to makes a footnote of what is being counted -
//! and above the drawing rather than beside the topmost figure, where the
//! curve's stood until 2026-10-07. Everything still below the rung is in
//! [`ALLOWED`] with the reason that keeps it there, and a size added below
//! it anywhere else fails here until a reason is written down.
//!
//! The test reads this crate's sources for the sizes text is laid out at: the
//! argument after a [`Face`](crate::shell::text::Face), and that of
//! `look::body`, `look::mono` and `look::semibold`, where it is a figure, a
//! step of [`size`] or a constant of the crate. A size worked out at the
//! moment - a step times the plot's scale - is not read.

use std::collections::BTreeMap;

use super::size;

/// The sizes below the rung that have a reason, per file in the order
/// they are laid out there, and the reason.
const ALLOWED: [(&str, &[f32], &str); 4] = [
    (
        "charts/chart.rs",
        &[10.0],
        "The labels of the moments on a chart's time axis, 10 px.",
    ),
    (
        "pages/curve_editor/point_table.rs",
        &[10.0, 10.0],
        "The column headings, in spaced capitals, and their \
         measure. Nothing forces this one down; it is the size it has always \
         been, left alone by decision on 2026-10-07 while the unit moved.",
    ),
    (
        "pages/overview/processor.rs",
        &[9.0, 9.0],
        "A core's number is set across a bar as wide as a lane, and the \
         scale's mark is an overlay whose pads would touch - both measured \
         there.",
    ),
    (
        "pages/processor/band.rs",
        &[9.0],
        "The scale's mark in the band, whose pads leave a pixel of air at \
         this size; the digits inside a lane are painted by the overview's \
         `lane_number` and counted there.",
    ),
];

/// Every source file of the crate but the pictures and the tests' window,
/// by its path under `src`, without its tests and its whitespace.
fn sources() -> BTreeMap<String, String> {
    fn walk(at: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(at).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, found);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                found.push(path);
            }
        }
    }
    let here = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src"));
    let mut files = Vec::new();
    walk(here, &mut files);
    files
        .into_iter()
        .filter_map(|path| {
            let name = path
                .strip_prefix(here)
                .ok()?
                .to_string_lossy()
                .replace('\\', "/");
            let text = std::fs::read_to_string(&path).ok()?;
            let code = crate::sources::without_tests(&text);
            Some((name, code.split_whitespace().collect()))
        })
        .filter(|(name, _): &(String, String)| {
            !["pictures.rs", "testing.rs"].contains(&name.as_str()) && !name.starts_with("look/")
        })
        .collect()
}

/// The constants of type `f32` a source declares, by name.
fn constants(source: &str) -> BTreeMap<String, f32> {
    source
        .split("const")
        .skip(1)
        .filter_map(|after| {
            let (name, rest) = after.split_once(":f32=")?;
            let (value, _) = rest.split_once(';')?;
            let value = value.trim_end_matches("_f32").parse().ok()?;
            Some((name.to_owned(), value))
        })
        .collect()
}

/// The size of type an expression stands for, where it is a figure, a step
/// of the ladder or a constant.
fn resolved(
    expression: &str,
    own: &BTreeMap<String, f32>,
    crate_wide: &BTreeMap<String, f32>,
) -> Option<f32> {
    if let Ok(figure) = expression.trim_end_matches("_f32").parse() {
        return Some(figure);
    }
    let step = expression
        .trim_start_matches("look::")
        .strip_prefix("size::");
    if let Some(step) = step {
        return [
            ("CAPS", size::CAPS),
            ("SMALL", size::SMALL),
            ("NOTE", size::NOTE),
            ("TEXT", size::TEXT),
            ("DETAIL", size::DETAIL),
            ("BODY", size::BODY),
            ("HEAD", size::HEAD),
            ("GLYPH", size::GLYPH),
            ("GAUGE", size::GAUGE),
            ("BIG", size::BIG),
        ]
        .into_iter()
        .find_map(|(name, value)| (name == step).then_some(value));
    }
    own.get(expression)
        .or_else(|| crate_wide.get(expression))
        .copied()
}

/// The sizes text is laid out at in one source, in its order: the argument
/// after a face, and that of the helpers that make a font.
fn sizes_in(source: &str) -> Vec<String> {
    let mut found: Vec<(usize, String)> = Vec::new();
    let argument =
        |rest: &str| -> String { rest.split([',', ')']).next().unwrap_or_default().to_owned() };
    for (at, _) in source.match_indices("Face::") {
        let rest = source.get(at + "Face::".len()..).unwrap_or_default();
        let Some((face, after)) = rest.split_once(',') else {
            continue;
        };
        if face.chars().all(char::is_alphanumeric) {
            found.push((at, argument(after)));
        }
    }
    for helper in ["look::mono(", "look::body(", "look::semibold("] {
        for (at, _) in source.match_indices(helper) {
            found.push((
                at,
                argument(source.get(at + helper.len()..).unwrap_or_default()),
            ));
        }
    }
    found.sort_by_key(|(at, _)| *at);
    found.into_iter().map(|(_, size)| size).collect()
}

#[test]
fn the_ladder_has_a_bottom_rung_to_measure_against() {
    let ladder = [
        size::CAPS,
        size::SMALL,
        size::NOTE,
        size::TEXT,
        size::DETAIL,
        size::BODY,
    ];
    // The rung is the lowest of the steps, and the steps climb from it.
    assert!(
        ladder.windows(2).all(|pair| pair[0] < pair[1]),
        "{ladder:?}"
    );
    assert!(ladder.iter().all(|step| *step >= size::CAPS));
}

/// Compared whole rather than file by file, so that a 9 in a file that is
/// not in the list fails just as loudly as a third one in a file that is.
#[test]
fn every_size_below_the_rung_has_a_reason() {
    let sources = sources();
    let crate_wide: BTreeMap<String, f32> = sources
        .values()
        .flat_map(|source| constants(source))
        .collect();
    let mut below: BTreeMap<String, Vec<f32>> = BTreeMap::new();
    for (file, source) in &sources {
        let own = constants(source);
        for expression in sizes_in(source) {
            if let Some(size) = resolved(&expression, &own, &crate_wide)
                && size < size::CAPS
            {
                below.entry(file.clone()).or_default().push(size);
            }
        }
    }
    let allowed: BTreeMap<String, Vec<f32>> = ALLOWED
        .iter()
        .map(|(file, sizes, _)| ((*file).to_owned(), sizes.to_vec()))
        .collect();
    assert_eq!(
        below, allowed,
        "a size below size::CAPS needs an entry in ALLOWED saying what holds it there"
    );
}

/// The unit of each plot's axes is set on the rung: the curve's at its
/// captions' size, which is the rung's, and the calibration's at the rung
/// times the plot's scale.
#[test]
fn the_axis_unit_of_each_plot_stands_on_the_rung() {
    let sources = sources();
    let curve = &sources["pages/curve_editor/curve_plot.rs"];
    assert!(curve.contains("letunit_text=frame.text(&painter,unit,NOTE_SIZE,"));
    assert_eq!(
        constants(curve).get("NOTE_SIZE").copied(),
        Some(size::CAPS),
        "the curve's captions are a copy of the rung, and follow it"
    );
    let calibration = &sources["components/calibration_plot.rs"];
    assert!(calibration.contains("letcaps=size::CAPS*scale;"));
    assert!(calibration.contains("Text::new(painter,text,Face::Mono,caps,"));
    assert!(calibration.contains("tick(words.si_rpm(),"));
}

/// Above the surface, and not in the column of the topmost figure: the
/// unit and the axis's figures are set at the same x with the same anchor,
/// so a unit placed at `TOP + n` stands on the figure of the top grid line.
#[test]
fn the_axis_unit_of_each_plot_stands_off_the_topmost_figure() {
    let sources = sources();
    let curve = &sources["pages/curve_editor/curve_plot.rs"];
    let placed: Vec<&str> = curve
        .match_indices("frame.put(&painter,&unit_text,")
        .filter_map(|(at, _)| curve.get(at..))
        .collect();
    assert_eq!(placed.len(), 1, "one unit placed against TOP");
    assert!(placed[0].starts_with("frame.put(&painter,&unit_text,LEFT-9.0,TOP-"));
    let calibration = &sources["components/calibration_plot.rs"];
    assert!(calibration.contains("tick(words.si_rpm(),at.x+(LEFT-8.0)*scale,surface+(TOP-"));
}
