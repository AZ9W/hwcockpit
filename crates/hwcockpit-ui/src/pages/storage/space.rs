// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How full a drive is, on its card on the drives' page (F-034, ADR-0149).
//!
//! The overview's form, decided on 2026-10-14: the ring of the whole drive
//! with the share in use in its middle, and the rows that name its parts
//! beside it - over it, in a place narrower than 360 px. The dial and the
//! rows are the overview card's (`pages/overview/drives.rs`, `Dial`,
//! `Parts`), drawn here without the card's padding; what is this file's
//! own is the width at which
//! the ring goes beside its rows and the measure the rows are held to, 320
//! px. Nothing here computes anything: what it draws is `space_of`'s
//! (`space.rs`), as on the overview.
//!
//! Measured on 2026-10-31: in 372.39 px the
//! ring of 132 beside rows of 216.39, 24 px apart, each in the middle of the
//! other's height; 151.22 px in all.

use egui::{Painter, Ui, pos2};

use crate::look::{Palette, SPACE};
use crate::pages::overview::drives::{Dial, Parts};
use crate::space::Space;
use crate::words::Words;

/// From this width the ring stands beside its rows.
const BESIDE_FROM: f32 = 360.0;

/// The rows' measure: 320 px at most.
const ROWS_MOST: f32 = 320.0;

/// The gap between the ring and its rows: a row's worth under it, 24 px
/// beside it.
const UNDER_GAP: f32 = SPACE[4];
const BESIDE_GAP: f32 = 2.0 * SPACE[5];

/// The block laid out at a width.
struct Laid {
    dial: Option<Dial>,
    parts: Parts,
    beside: bool,
    parts_width: f32,
    height: f32,
}

fn lay(painter: &Painter, width: f32, space: &Space, palette: &Palette, words: &dyn Words) -> Laid {
    let ringed = !space.ring.is_empty();
    let dial = ringed.then(|| Dial::new(painter, space, palette, words));
    let parts = Parts::new(painter, space, palette);
    let beside = ringed && width >= BESIDE_FROM;
    let dial_width = dial.as_ref().map_or(0.0, Dial::bare_width);
    let dial_height = dial.as_ref().map_or(0.0, Dial::bare_height);
    let parts_width = if beside {
        (width - dial_width - BESIDE_GAP).min(ROWS_MOST)
    } else {
        width.min(ROWS_MOST)
    };
    let height = if beside {
        dial_height.max(parts.height())
    } else if dial.is_some() {
        dial_height + UNDER_GAP + parts.height()
    } else {
        parts.height()
    };
    Laid {
        dial,
        parts,
        beside,
        parts_width,
        height,
    }
}

/// Draws the block from `x` and `top`, `width` wide; says how tall it came
/// out.
pub(super) fn show(
    ui: &Ui,
    x: f32,
    top: f32,
    width: f32,
    space: &Space,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let painter = ui.painter();
    let laid = lay(painter, width, space, palette, words);
    let parts_height = laid.parts.height();
    match &laid.dial {
        Some(dial) if laid.beside => {
            let dial_width = dial.bare_width();
            dial.paint_bare(
                painter,
                pos2(x, top + (laid.height - dial.bare_height()) / 2.0),
                dial_width,
                space,
                palette,
            );
            laid.parts.paint(
                ui,
                pos2(
                    x + dial_width + BESIDE_GAP,
                    top + (laid.height - parts_height) / 2.0,
                ),
                laid.parts_width,
                palette,
            );
        }
        Some(dial) => {
            dial.paint_bare(painter, pos2(x, top), width, space, palette);
            laid.parts.paint(
                ui,
                pos2(x, top + dial.bare_height() + UNDER_GAP),
                laid.parts_width,
                palette,
            );
        }
        None => {
            laid.parts
                .paint(ui, pos2(x, top), laid.parts_width, palette);
        }
    }
    laid.height
}

#[cfg(test)]
mod tests {
    //! The rows in the order of the arcs with
    //! the whole under a line, the one-letter form, and the rows alone
    //! where there is no whole to divide - on what `space_of` answers, as
    //! the band is handed it.

    use hwcockpit_ipc::{DriveInfo, DriveVolume};

    use crate::look::DARK;
    use crate::space::{Swatch, space_of};
    use crate::words::Speech;
    use crate::words::locale::Locale;

    const GIB: u64 = 1024 * 1024 * 1024;

    fn letter(name: &str, total: u64, free: u64) -> DriveVolume {
        DriveVolume {
            letter: name.to_owned(),
            total: Some(total * GIB),
            free: Some(free * GIB),
        }
    }

    fn rows(
        size: Option<u64>,
        volumes: Vec<DriveVolume>,
    ) -> (Vec<(String, String)>, usize, Option<String>) {
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let drive = DriveInfo {
            prefix: "storage/0".to_owned(),
            bytes: size.map(|size| size * GIB),
            volumes,
            ..DriveInfo::default()
        };
        let space = space_of(&drive, &DARK, &*speech).expect("a band");
        (
            space
                .rows
                .iter()
                .map(|row| (row.name.clone(), row.figure.clone()))
                .collect(),
            space.ring.len(),
            (!space.ring.is_empty()).then(|| space.label.clone()),
        )
    }

    fn said(rows: &[(&str, &str)]) -> Vec<(String, String)> {
        rows.iter()
            .map(|(name, figure)| ((*name).to_owned(), (*figure).to_owned()))
            .collect()
    }

    #[test]
    fn two_letters_name_every_arc_in_the_arcs_order_with_the_whole_under_a_line() {
        let (named, arcs, label) =
            rows(Some(500), vec![letter("C", 250, 50), letter("D", 200, 150)]);
        assert_eq!(
            named,
            said(&[
                ("C:", "200,0 von 250,0 GiB"),
                ("D:", "50,0 von 200,0 GiB"),
                ("Frei", "200,0 GiB"),
                ("Ohne Laufwerk", "50,0 GiB"),
                ("Gesamt", "500,0 GiB"),
            ])
        );
        assert_eq!(arcs, 4);
        assert_eq!(label.as_deref(), Some("Belegung"));
    }

    #[test]
    fn one_letter_is_the_same_band_with_one_part_the_letter_over_the_ring() {
        let (named, arcs, label) = rows(Some(500), vec![letter("E", 500, 125)]);
        assert_eq!(label.as_deref(), Some("Laufwerk E:"));
        assert_eq!(
            named,
            said(&[
                ("Belegt", "375,0 GiB"),
                ("Frei", "125,0 GiB"),
                ("Gesamt", "500,0 GiB")
            ])
        );
        assert_eq!(arcs, 2);
    }

    #[test]
    fn with_no_whole_to_divide_the_rows_stand_alone() {
        let silent = DriveVolume {
            letter: "E".to_owned(),
            total: None,
            free: None,
        };
        let (named, arcs, label) = rows(None, vec![letter("C", 250, 50), silent]);
        assert_eq!((arcs, label), (0, None));
        assert_eq!(
            named,
            said(&[
                ("C:", "200,0 von 250,0 GiB"),
                ("E:", "–"),
                ("Frei", "50,0 GiB")
            ])
        );
        // A letter that gave no figures, beside a whole: a dash and no arc.
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let drive = DriveInfo {
            prefix: "storage/0".to_owned(),
            bytes: Some(500 * GIB),
            volumes: vec![
                letter("C", 250, 50),
                DriveVolume {
                    letter: "F".to_owned(),
                    total: None,
                    free: None,
                },
            ],
            ..DriveInfo::default()
        };
        let space = space_of(&drive, &DARK, &*speech).expect("a band");
        assert_eq!(space.rows[1].figure, "–");
        assert_eq!(space.rows[1].tone, None);
        assert_eq!(space.ring.len(), 3);
        assert_eq!(space.rows[2].mark, Some(Swatch::Free));
    }
}
