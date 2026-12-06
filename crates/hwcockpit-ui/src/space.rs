// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How full a drive is (ADR-0149): `space_of`, for the drive's card on the
//! overview and, later, its page.
//!
//! A ring of the whole drive - what each letter has in use, what is free on
//! the letters, and what belongs to no letter - and the rows that name its
//! parts. What was not reported is not a nought and not an arc, and no arc
//! is drawn backwards: the amounts are snapped to the step they are said in
//! before they are divided, so that the parts the card prints add up to the
//! whole it states, and no letter holds more of the ring than is left of it.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::Color32;
use hwcockpit_ipc::DriveInfo;

use crate::charts::band::round_half_up;
use crate::charts::ring::{Slice, Standing};
use crate::look::{self, Palette};
use crate::words::Words;
use crate::words::shared::data_step;

/// What a row's swatch is besides its colour (`mark`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Swatch {
    /// The free part: the sunken field, with a hairline round it.
    Free,
    /// What belongs to no letter: a thin bar, as its arc is thin.
    Rest,
}

/// One row beside the ring (`SpaceRow`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SpaceRow {
    /// `letter-C`, `used`, `free`, `rest`, `total`.
    pub(crate) key: String,
    pub(crate) name: String,
    pub(crate) figure: String,
    /// The colour of the arc it names; none where it names none.
    pub(crate) tone: Option<Color32>,
    pub(crate) mark: Option<Swatch>,
    pub(crate) standing: Option<Standing>,
}

/// How full a drive is (`Space`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Space {
    /// Over the ring: "Belegung", or "Laufwerk C:" for a drive of one letter.
    pub(crate) label: String,
    /// The arcs; empty where there is no whole to divide.
    pub(crate) ring: Vec<Slice>,
    /// What is in use, in per cent of the drive.
    pub(crate) share: Option<f64>,
    pub(crate) rows: Vec<SpaceRow>,
}

/// A letter, its colour, and its total and free bytes where it said both.
type Letter = (String, Color32, Option<(f64, f64)>);

/// What a letter said of itself, and what it holds on the ring.
struct Part {
    letter: String,
    tone: Color32,
    total: Option<f64>,
    taken: Option<f64>,
    arc: f64,
}

/// An amount without its unit, "200,0" of "200,0 GiB" (`bare`).
fn bare(value: f64, like: f64, words: &dyn Words) -> String {
    let said = words.data_like(value, like);
    match said.rfind(' ') {
        Some(blank) => said.get(..blank).unwrap_or(&said).to_owned(),
        None => said,
    }
}

/// How full the drive is, where the service names the letters on it
/// (`space_of`); nothing where it names none.
#[expect(
    clippy::too_many_lines,
    reason = "the drive's space, its ring and its words, worked out in one place"
)]
pub(crate) fn space_of(drive: &DriveInfo, palette: &Palette, words: &dyn Words) -> Option<Space> {
    if drive.volumes.is_empty() {
        return None;
    }
    #[expect(clippy::cast_precision_loss, reason = "bytes of a drive")]
    let whole = drive
        .bytes
        .map(|bytes| bytes as f64)
        .filter(|size| *size > 0.0);
    let rest_tone = look::mix_oklab(palette.ink_faint, 0.45, palette.bg_panel);
    let letters: Vec<Letter> = drive
        .volumes
        .iter()
        .enumerate()
        .map(|(index, volume)| {
            #[expect(clippy::cast_precision_loss, reason = "bytes of a volume")]
            let amounts = match (volume.total, volume.free) {
                (Some(total), Some(free)) if total > 0 => Some((total as f64, free as f64)),
                _ => None,
            };
            (
                volume.letter.clone(),
                palette.series[index % look::SERIES.len()],
                amounts,
            )
        })
        .collect();
    let known = letters
        .iter()
        .filter(|(_, _, amounts)| amounts.is_some())
        .count();
    let like = whole.unwrap_or_else(|| {
        letters
            .iter()
            .filter_map(|(_, _, amounts)| amounts.map(|(total, _)| total))
            .fold(0.0, f64::max)
    });
    let step = data_step(like);
    let snap = |bytes: f64| round_half_up(bytes / step) * step;
    let drawn = whole.is_some() && known > 0;
    let mut room = whole.map_or(f64::INFINITY, snap);
    let mut free = 0.0;
    let mut used = 0.0;
    let parts: Vec<Part> = letters
        .iter()
        .map(|(letter, tone, amounts)| {
            let Some((total, free_of)) = amounts else {
                return Part {
                    letter: letter.clone(),
                    tone: *tone,
                    total: None,
                    taken: None,
                    arc: 0.0,
                };
            };
            let total = snap(*total);
            let taken = total.min((total - snap(*free_of)).max(0.0));
            let held = room.min(total);
            let arc = held.min(taken);
            room -= held;
            free += held - arc;
            used += arc;
            Part {
                letter: letter.clone(),
                tone: *tone,
                total: Some(total),
                taken: Some(taken),
                arc,
            }
        })
        .collect();
    let rest = if whole.is_some() { room.max(0.0) } else { 0.0 };
    let every = letters.len() == known;
    let alone = drawn && letters.len() == 1;
    let figure = |bytes: f64| words.data_like(bytes, like);
    let round = whole.map_or(0.0, snap);
    let rest_name = || {
        if every {
            words.drive_space_unlettered()
        } else {
            words.drive_space_unreported()
        }
        .to_owned()
    };

    let mut rows = Vec::new();
    if alone {
        rows.push(SpaceRow {
            key: "used".to_owned(),
            name: words.drive_space_used().to_owned(),
            figure: figure(used),
            tone: parts.first().map(|part| part.tone),
            mark: None,
            standing: None,
        });
    } else {
        for part in &parts {
            rows.push(SpaceRow {
                key: format!("letter-{}", part.letter),
                name: format!("{}:", part.letter),
                figure: match (part.total, part.taken) {
                    (Some(total), Some(taken)) => {
                        words.memory_used_of(&bare(taken, like, words), &figure(total))
                    }
                    _ => words.reading(None, "data"),
                },
                tone: (drawn && part.total.is_some()).then_some(part.tone),
                mark: None,
                standing: None,
            });
        }
    }
    if known > 0 {
        rows.push(SpaceRow {
            key: "free".to_owned(),
            name: words.drive_space_free().to_owned(),
            figure: figure(free),
            tone: drawn.then_some(palette.bg_sunken),
            mark: drawn.then_some(Swatch::Free),
            standing: drawn.then_some(Standing::Empty),
        });
    }
    if drawn && rest > 0.0 {
        rows.push(SpaceRow {
            key: "rest".to_owned(),
            name: rest_name(),
            figure: figure(rest),
            tone: Some(rest_tone),
            mark: Some(Swatch::Rest),
            standing: Some(Standing::Secondary),
        });
    }
    if whole.is_some() {
        rows.push(SpaceRow {
            key: "total".to_owned(),
            name: words.drive_space_total().to_owned(),
            figure: figure(round),
            tone: None,
            mark: None,
            standing: None,
        });
    }

    let mut ring = Vec::new();
    if drawn {
        let mut at = 0.0;
        let mut arc = |key: &'static str,
                       name: String,
                       tone: Color32,
                       amount: f64,
                       standing: Option<Standing>,
                       quiet: bool| {
            let share = if round > 0.0 {
                amount / round * 100.0
            } else {
                0.0
            };
            ring.push(Slice {
                key,
                name,
                tone,
                figure: figure(amount),
                share,
                from: at,
                why: None,
                quiet,
                standing,
            });
            at += share;
        };
        // A letter's arc is keyed `letter` and named by its letter: the
        // ring's keys are the program's own words, the letters the drive's.
        for part in &parts {
            if part.total.is_some() {
                arc(
                    "letter",
                    format!("{}:", part.letter),
                    part.tone,
                    part.arc,
                    None,
                    false,
                );
            }
        }
        arc(
            "free",
            words.drive_space_free().to_owned(),
            palette.bg_sunken,
            free,
            Some(Standing::Empty),
            false,
        );
        if rest > 0.0 {
            arc(
                "rest",
                rest_name(),
                rest_tone,
                rest,
                Some(Standing::Secondary),
                true,
            );
        }
    }
    let label = match letters.first() {
        Some((letter, _, _)) if alone => words.drive_space_on(letter),
        _ => words.drive_space().to_owned(),
    };
    Some(Space {
        label,
        ring,
        share: (drawn && round > 0.0).then(|| used / round * 100.0),
        rows,
    })
}

#[cfg(test)]
mod tests {
    //! The ring's arcs are told apart by their names.

    use hwcockpit_ipc::DriveVolume;

    use super::*;
    use crate::look::DARK;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a test's sizes"
    )]
    fn bytes(gib: f64) -> u64 {
        (gib * GIB).round() as u64
    }

    fn a_drive(size: Option<f64>, volumes: Vec<DriveVolume>) -> DriveInfo {
        DriveInfo {
            prefix: "storage/0".to_owned(),
            model: "A drive".to_owned(),
            bus: "nvme".to_owned(),
            bytes: size.map(bytes),
            volumes,
            ..DriveInfo::default()
        }
    }

    fn letter(name: &str, total: f64, free: f64) -> DriveVolume {
        DriveVolume {
            letter: name.to_owned(),
            total: Some(bytes(total)),
            free: Some(bytes(free)),
        }
    }

    fn nothing(name: &str) -> DriveVolume {
        DriveVolume {
            letter: name.to_owned(),
            total: None,
            free: None,
        }
    }

    fn space(drive: &DriveInfo) -> Option<Space> {
        space_of(drive, &DARK, &*speech())
    }

    fn arcs(drive: &DriveInfo) -> Vec<(String, f64)> {
        space(drive)
            .map(|space| space.ring)
            .unwrap_or_default()
            .into_iter()
            .map(|slice| (slice.name, (slice.share * 100.0).round() / 100.0))
            .collect()
    }

    fn rows(drive: &DriveInfo) -> Vec<(String, String)> {
        space(drive)
            .map(|space| space.rows)
            .unwrap_or_default()
            .into_iter()
            .map(|row| (row.name, row.figure))
            .collect()
    }

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(name, figure)| ((*name).to_owned(), (*figure).to_owned()))
            .collect()
    }

    #[test]
    fn says_nothing_of_a_drive_the_service_names_no_letter_for() {
        assert!(space(&a_drive(Some(500.0), Vec::new())).is_none());
    }

    #[test]
    fn draws_one_arc_per_letter_then_the_free_space_then_what_has_no_letter() {
        let drive = a_drive(
            Some(500.0),
            vec![letter("C", 250.0, 50.0), letter("D", 200.0, 150.0)],
        );
        assert_eq!(
            arcs(&drive),
            vec![
                ("C:".to_owned(), 40.0),
                ("D:".to_owned(), 10.0),
                ("Frei".to_owned(), 40.0),
                ("Ohne Laufwerk".to_owned(), 10.0)
            ]
        );
        let space = space(&drive).expect("a space");
        let from: Vec<f64> = space.ring.iter().map(|slice| slice.from.round()).collect();
        assert_eq!(from, vec![0.0, 40.0, 50.0, 90.0]);
        assert!((space.share.expect("a share") - 50.0).abs() < 1e-5);
        assert_eq!(
            space
                .ring
                .iter()
                .map(|slice| slice.quiet)
                .collect::<Vec<_>>(),
            vec![false, false, false, true]
        );
        assert_eq!(
            space
                .ring
                .iter()
                .map(|slice| slice.standing)
                .collect::<Vec<_>>(),
            vec![None, None, Some(Standing::Empty), Some(Standing::Secondary)]
        );
    }

    #[test]
    fn names_every_arc_in_a_row_and_the_drive_s_size_under_them() {
        let drive = a_drive(
            Some(500.0),
            vec![letter("C", 250.0, 50.0), letter("D", 200.0, 150.0)],
        );
        assert_eq!(
            rows(&drive),
            pairs(&[
                ("C:", "200,0 von 250,0 GiB"),
                ("D:", "50,0 von 200,0 GiB"),
                ("Frei", "200,0 GiB"),
                ("Ohne Laufwerk", "50,0 GiB"),
                ("Gesamt", "500,0 GiB"),
            ])
        );
        let space = space(&drive).expect("a space");
        assert_eq!(space.label, "Belegung");
        let mut tones: Vec<Option<Color32>> =
            space.ring.iter().map(|slice| Some(slice.tone)).collect();
        tones.push(None);
        assert_eq!(
            space.rows.iter().map(|row| row.tone).collect::<Vec<_>>(),
            tones
        );
        assert_eq!(
            space.rows.iter().map(|row| row.mark).collect::<Vec<_>>(),
            vec![None, None, Some(Swatch::Free), Some(Swatch::Rest), None]
        );
        // The swatches take the standing of the arcs they name.
        let mut standings: Vec<Option<Standing>> =
            space.ring.iter().map(|slice| slice.standing).collect();
        standings.push(None);
        assert_eq!(
            space
                .rows
                .iter()
                .map(|row| row.standing)
                .collect::<Vec<_>>(),
            standings
        );
    }

    #[test]
    fn says_one_letter_in_three_rows_with_the_letter_over_the_ring() {
        let drive = a_drive(Some(500.0), vec![letter("C", 500.0, 125.0)]);
        assert_eq!(space(&drive).expect("a space").label, "Laufwerk C:");
        assert_eq!(
            rows(&drive),
            pairs(&[
                ("Belegt", "375,0 GiB"),
                ("Frei", "125,0 GiB"),
                ("Gesamt", "500,0 GiB")
            ])
        );
        assert_eq!(
            arcs(&drive),
            vec![("C:".to_owned(), 75.0), ("Frei".to_owned(), 25.0)]
        );
        assert_eq!(
            rows(&a_drive(Some(500.0), vec![letter("C", 480.0, 80.0)])),
            pairs(&[
                ("Belegt", "400,0 GiB"),
                ("Frei", "80,0 GiB"),
                ("Ohne Laufwerk", "20,0 GiB"),
                ("Gesamt", "500,0 GiB"),
            ])
        );
    }

    #[test]
    fn gives_each_letter_a_colour_of_its_own_round_the_four_steps_of_the_palette() {
        let five = a_drive(
            Some(500.0),
            ["C", "D", "E", "F", "G"]
                .into_iter()
                .map(|name| letter(name, 90.0, 30.0))
                .collect(),
        );
        let tones: Vec<Color32> = space(&five)
            .expect("a space")
            .ring
            .iter()
            .take(5)
            .map(|slice| slice.tone)
            .collect();
        assert_eq!(
            tones,
            vec![
                look::SERIES[0],
                look::SERIES[1],
                look::SERIES[2],
                look::SERIES[3],
                look::SERIES[0]
            ]
        );
        // No letter in the colour of a warning, however full it is.
        let full = a_drive(Some(500.0), vec![letter("C", 500.0, 1.0)]);
        assert_eq!(
            space(&full)
                .expect("a space")
                .ring
                .first()
                .map(|slice| slice.tone),
            Some(look::SERIES[0])
        );
    }

    #[test]
    fn names_a_letter_that_gave_no_figures_and_gives_it_no_arc() {
        let drive = a_drive(Some(500.0), vec![letter("C", 250.0, 50.0), nothing("E")]);
        assert_eq!(
            arcs(&drive)
                .into_iter()
                .map(|(name, _)| name)
                .collect::<Vec<_>>(),
            vec!["C:", "Frei", "Ohne Angabe"]
        );
        assert_eq!(
            rows(&drive),
            pairs(&[
                ("C:", "200,0 von 250,0 GiB"),
                ("E:", "–"),
                ("Frei", "50,0 GiB"),
                ("Ohne Angabe", "250,0 GiB"),
                ("Gesamt", "500,0 GiB"),
            ])
        );
        assert_eq!(space(&drive).expect("a space").rows[1].tone, None);
        let half = DriveVolume {
            letter: "C".to_owned(),
            total: Some(bytes(250.0)),
            free: None,
        };
        assert_eq!(
            rows(&a_drive(Some(500.0), vec![half]))[0],
            ("C:".to_owned(), "–".to_owned())
        );
    }

    #[test]
    fn draws_no_ring_where_no_letter_gave_figures_or_without_the_size() {
        let unsaid =
            space(&a_drive(Some(500.0), vec![nothing("E"), nothing("F")])).expect("a space");
        assert_eq!(unsaid.ring, []);
        assert_eq!(unsaid.share, None);
        assert_eq!(
            unsaid
                .rows
                .iter()
                .map(|row| (row.name.as_str(), row.figure.as_str(), row.tone))
                .collect::<Vec<_>>(),
            vec![
                ("E:", "–", None),
                ("F:", "–", None),
                ("Gesamt", "500,0 GiB", None)
            ]
        );
        for size in [None, Some(0.0)] {
            let space = space(&a_drive(
                size,
                vec![letter("C", 250.0, 50.0), letter("D", 200.0, 150.0)],
            ))
            .expect("a space");
            assert_eq!(space.ring, []);
            assert_eq!(space.share, None);
            assert_eq!(
                space
                    .rows
                    .iter()
                    .map(|row| (row.name.as_str(), row.figure.as_str(), row.tone))
                    .collect::<Vec<_>>(),
                vec![
                    ("C:", "200,0 von 250,0 GiB", None),
                    ("D:", "50,0 von 200,0 GiB", None),
                    ("Frei", "200,0 GiB", None)
                ]
            );
        }
    }

    #[test]
    fn never_draws_an_arc_backwards() {
        let odd = space(&a_drive(Some(500.0), vec![letter("C", 250.0, 300.0)])).expect("a space");
        assert!(odd.ring.iter().all(|slice| slice.share >= 0.0));
        assert_eq!(
            (odd.rows[0].name.as_str(), odd.rows[0].figure.as_str()),
            ("Belegt", "0,0 GiB")
        );
        assert_eq!(odd.share, Some(0.0));
        let spanning = a_drive(
            Some(500.0),
            vec![letter("C", 400.0, 100.0), letter("D", 400.0, 100.0)],
        );
        let ring = space(&spanning).expect("a space").ring;
        assert!(ring.iter().all(|slice| slice.share >= 0.0));
        let last = ring.last().expect("an arc");
        assert!((last.from + last.share - 100.0).abs() < 1e-5);
        assert!(!ring.iter().any(|slice| slice.key == "rest"));
        assert!(
            space(&spanning)
                .and_then(|space| space.share)
                .expect("a share")
                <= 100.0
        );
        assert_eq!(
            rows(&spanning)[..2].to_vec(),
            pairs(&[("C:", "300,0 von 400,0 GiB"), ("D:", "300,0 von 400,0 GiB")])
        );
    }

    #[test]
    fn writes_parts_that_come_to_the_whole_and_in_the_drive_s_unit() {
        let drive = a_drive(
            Some(465.76),
            vec![letter("C", 250.04, 61.33), letter("D", 214.87, 133.64)],
        );
        let space = space(&drive).expect("a space");
        let tenths = |said: &str| -> i64 {
            let number: f64 = said
                .trim_end_matches(" GiB")
                .replace('.', "")
                .replace(',', ".")
                .parse()
                .expect("a figure");
            #[expect(clippy::cast_possible_truncation, reason = "a test's figures")]
            let tenths = (number * 10.0).round() as i64;
            tenths
        };
        let sum: i64 = space.ring.iter().map(|slice| tenths(&slice.figure)).sum();
        assert_eq!(sum, tenths(&space.rows.last().expect("a row").figure));
        let small = a_drive(
            Some(500.0),
            vec![letter("C", 0.5, 0.2), letter("D", 400.0, 100.0)],
        );
        assert_eq!(
            rows(&small)[0],
            ("C:".to_owned(), "0,3 von 0,5 GiB".to_owned())
        );
    }
}
