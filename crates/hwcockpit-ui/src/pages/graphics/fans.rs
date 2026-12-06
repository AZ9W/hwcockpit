// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The coolers of a graphics card, as a group of its page (ADR-0041,
//! ADR-0134, ADR-0188).
//!
//! The service offers a card's coolers as controls, so the group shows what
//! a control carries - the lowest level the card accepts, whether standing
//! still is its own decision, the tachometer it names - and claims no level
//! it does not have: the first row says "nicht gelesen" with the reason over
//! the list, until a profile drives a proven cooler and the frame carries
//! its duty. A cooler whose card measures no speed (the passively cooled
//! GT 1030, decided on 2026-10-19) calls its floor the lowest level the
//! driver reports, and says under its rows that whether a fan is fitted
//! cannot be told from here. Its rows flow into columns ([`lookup`]).
//!
//! **"Schreiben nachweisen"** stands under the rows of a cooler that waits
//! for its proof (`proof_opens_writing`, ADR-0188), the outputs' page's
//! button: switched off with its reason where the
//! session may not operate or the bench is held, "Ansehen" while this
//! cooler is proven, and a press opens the proof's dialog
//! (`dialogs/proof.rs`).
//!
//! Measured on 2026-10-31: a row of 32.30 px,
//! 33.13 with a figure that has a sentence and 33.30 with words that have
//! one; the line under the rows and the button 8 and 6 under them.

use egui::{Color32, Id, Painter, Rect, Ui, pos2};
use hwcockpit_ipc::ControlInfo;

use super::group::{self, Detail, Frame, PICTURE_GAP, SIDE, note_line};
use super::unit::{Look, proof_opens_writing, without_gpu};
use crate::components::explain;
use crate::components::minor::Minor;
use crate::look::{Palette, SPACE, size};
use crate::pages::sensors::glyphs;
use crate::shell::State;
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::words::Words;

/// The rows' columns: at least 240 px, 18 apart.
const LOOKUP_LEAST: f32 = 240.0;
const LOOKUP_GAP: f32 = 18.0;

/// The margin over the line under the rows and over the button
/// (6 px), beside the picture's gap.
const AFTER_ROWS: f32 = SPACE[2];

/// What the group is drawn from.
pub(super) struct Coolers<'a> {
    pub(super) listed: &'a [&'a ControlInfo],
    /// What the frame says each is driven at, by its place.
    pub(super) duties: Vec<Option<f64>>,
    /// Whether this session may drive a fan, for the proof's button.
    pub(super) can_operate: bool,
}

/// The group's frame: the chip in the colour of the speed's field, and the
/// reason the first row is a gap where one is.
pub(super) fn frame<'a>(
    coolers: &Coolers<'_>,
    tone: Option<Color32>,
    words: &'a dyn Words,
) -> Frame<'a> {
    Frame {
        name: words.fans(),
        // The card's fans: the speed's glyph.
        glyph: glyphs::of_kind("speed"),
        tone,
        unit: None,
        count: None,
        range: None,
        note: coolers
            .duties
            .iter()
            .any(Option::is_none)
            .then(|| words.cooler_duty_why().to_owned()),
    }
}

/// One cooler's rows, four of them.
fn details(
    painter: &Painter,
    cooler: &ControlInfo,
    duty: Option<f64>,
    look: &Look<'_>,
    palette: &Palette,
    words: &dyn Words,
) -> Vec<Detail> {
    let measured = cooler.tachometer.is_some();
    let percent = words.unit("load", None);
    let first = match duty {
        None => Detail::words(painter, words.control_duty(), words.not_read(), palette),
        Some(duty) => Detail::figure(
            painter,
            words.control_duty(),
            &words.reading(Some(duty), "load"),
            palette,
        )
        .with_unit(painter, &percent, palette),
    };
    let mut floor = Detail::figure(
        painter,
        if measured {
            words.control_min()
        } else {
            words.cooler_floor_reported()
        },
        &words.reading(Some(f64::from(cooler.min_duty)), "load"),
        palette,
    )
    .with_unit(painter, &percent, palette);
    floor.why = Some(words.cooler_floor_why(f64::from(cooler.min_duty)));
    let (said, why) = words.cooler_standing(
        cooler.supports_zero,
        cooler.stopping_needs_release,
        measured,
    );
    let mut standing = Detail::words(painter, words.standing(), said, palette);
    standing.why = Some(why.to_owned());
    let mut tacho = match &cooler.tachometer {
        None => {
            let mut none = Detail::words(
                painter,
                words.cooler_tacho(),
                words.cooler_no_tacho(),
                palette,
            );
            none.why = Some(words.cooler_no_tacho_why().to_owned());
            none
        }
        Some(tachometer) => Detail::words(
            painter,
            words.cooler_tacho(),
            &look.sensor_name(tachometer),
            palette,
        ),
    };
    if cooler.tachometer.is_some() {
        tacho.why = Some(words.cooler_tacho_why().to_owned());
    }
    vec![first, floor, standing, tacho]
}

/// How many columns the rows flow into in `width`, and how wide each is.
fn lookup(width: f32) -> (usize, f32) {
    let least = LOOKUP_LEAST.min(width);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a handful of columns"
    )]
    let count = (((width + LOOKUP_GAP) / (least + LOOKUP_GAP)).floor() as usize).max(1);
    #[expect(clippy::cast_precision_loss, reason = "a handful of columns")]
    let wide = (width - (count as f32 - 1.0) * LOOKUP_GAP) / count as f32;
    (count, wide)
}

/// The rows' height, row by row of the columns they flow into.
fn rows_height(painter: &Painter, rows: &[Detail], width: f32) -> f32 {
    let (count, wide) = lookup(width);
    rows.chunks(count)
        .map(|line| {
            line.iter()
                .map(|row| row.height(painter, wide, false))
                .fold(0.0, f32::max)
        })
        .sum()
}

/// The line under the rows of a cooler the card measures no speed of.
fn unmeasured(painter: &Painter, width: f32, palette: &Palette, words: &dyn Words) -> Vec<Text> {
    wrapped(
        painter,
        words.cooler_unmeasured(),
        Face::Body,
        size::SMALL,
        palette.ink_faint,
        width,
        0.0,
    )
}

/// The parts of the picture, cooler by cooler, with their heights.
enum Part {
    Which(Text),
    Rows(Vec<Detail>),
    Unmeasured(Vec<Text>),
    Prove(usize),
}

fn parts_of(
    painter: &Painter,
    width: f32,
    coolers: &Coolers<'_>,
    look: &Look<'_>,
    palette: &Palette,
    words: &dyn Words,
) -> Vec<Part> {
    let mut parts = Vec::new();
    for (index, cooler) in coolers.listed.iter().enumerate() {
        if coolers.listed.len() > 1 {
            parts.push(Part::Which(Text::new(
                painter,
                &without_gpu(&cooler.name),
                Face::Body,
                size::BODY,
                0.0,
                palette.ink_dim,
            )));
        }
        let duty = coolers.duties.get(index).copied().flatten();
        parts.push(Part::Rows(details(
            painter, cooler, duty, look, palette, words,
        )));
        if cooler.tachometer.is_none() {
            parts.push(Part::Unmeasured(unmeasured(painter, width, palette, words)));
        }
        if proof_opens_writing(cooler) {
            parts.push(Part::Prove(index));
        }
    }
    parts
}

fn part_height(painter: &Painter, part: &Part, width: f32) -> f32 {
    match part {
        Part::Which(_) => line_height(size::BODY),
        Part::Rows(rows) => rows_height(painter, rows, width),
        #[expect(clippy::cast_precision_loss, reason = "a line or two")]
        Part::Unmeasured(lines) => AFTER_ROWS + lines.len() as f32 * note_line(),
        Part::Prove(_) => AFTER_ROWS + Minor::height(),
    }
}

/// How tall the picture comes out at a group's width.
pub(super) fn height(
    painter: &Painter,
    width: f32,
    coolers: &Coolers<'_>,
    look: &Look<'_>,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let inner = group::inner(width);
    let parts = parts_of(painter, inner, coolers, look, palette, words);
    let heights: f32 = parts
        .iter()
        .map(|part| part_height(painter, part, inner))
        .sum();
    heights + crate::shell::gaps(parts.len(), PICTURE_GAP)
}

/// Draws the picture from `top` in a group `rect` wide.
#[expect(
    clippy::too_many_arguments,
    reason = "the picture's place, its coolers and the frame's state"
)]
#[expect(clippy::too_many_lines, reason = "the picture's parts in their order")]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    rect: Rect,
    top: f32,
    coolers: &Coolers<'_>,
    look: &Look<'_>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) {
    let painter = ui.painter();
    let inner = group::inner(rect.width());
    let left = rect.min.x + SIDE;
    let mut y = top;
    for (number, part) in parts_of(painter, inner, coolers, look, palette, words)
        .iter()
        .enumerate()
    {
        if number > 0 {
            y += PICTURE_GAP;
        }
        match part {
            Part::Which(text) => {
                text.paint_in_line(painter, pos2(left, y), line_height(size::BODY));
            }
            Part::Rows(rows) => {
                let (count, wide) = lookup(inner);
                let mut at = y;
                for (line, chunk) in rows.chunks(count).enumerate() {
                    let tall = chunk
                        .iter()
                        .map(|row| row.height(painter, wide, false))
                        .fold(0.0, f32::max);
                    for (column, row) in chunk.iter().enumerate() {
                        #[expect(clippy::cast_precision_loss, reason = "a handful of columns")]
                        let x = left + column as f32 * (wide + LOOKUP_GAP);
                        row.show(
                            ui,
                            id.with(("row", number, line, column)),
                            x,
                            at,
                            wide,
                            false,
                            palette,
                            state,
                        );
                    }
                    at += tall;
                }
            }
            Part::Unmeasured(lines) => {
                let mut at = y + AFTER_ROWS;
                for text in lines {
                    text.paint_in_line(painter, pos2(left, at), note_line());
                    at += note_line();
                }
            }
            Part::Prove(index) => {
                // The button the outputs' page has:
                // what it is held by, and while this cooler is proven what
                // runs and "Ansehen"; a press opens the proof's dialog.
                let Some(cooler) = coolers.listed.get(*index) else {
                    continue;
                };
                let at = pos2(left, y + AFTER_ROWS);
                let proving = state.proofs.busy()
                    && state
                        .proofs
                        .run
                        .as_ref()
                        .is_some_and(|run| run.control == cooler.id);
                if proving {
                    let text = Text::new(
                        painter,
                        words.proof_running(),
                        Face::Body,
                        size::NOTE,
                        0.0,
                        palette.accent,
                    );
                    text.paint_in_line(
                        painter,
                        pos2(
                            at.x,
                            at.y + (Minor::height() - line_height(size::NOTE)) / 2.0,
                        ),
                        line_height(size::NOTE),
                    );
                    let watch = Minor::new(painter, words.watch(), palette);
                    if watch.show(
                        ui,
                        id.with(("watch", *index)),
                        pos2(at.x + text.width() + SPACE[4], at.y),
                        true,
                        palette,
                        state,
                    ) {
                        state.proofs.show(&cooler.id);
                    }
                } else {
                    let hold = if !coolers.can_operate {
                        Some(words.needs_operate_proof())
                    } else if state.calibrations.busy() || state.identifications.busy() {
                        Some(words.another_running())
                    } else if state.proofs.busy_elsewhere(&cooler.id) {
                        Some(words.proof_holds_bench())
                    } else {
                        None
                    };
                    let button = Minor::new(painter, words.prove(), palette);
                    if button.show(
                        ui,
                        id.with(("prove", *index)),
                        at,
                        hold.is_none(),
                        palette,
                        state,
                    ) {
                        state.proofs.show(&cooler.id);
                    }
                    if let Some(hold) = hold {
                        let glyph = explain::glyph(size::SMALL);
                        explain::show(
                            ui,
                            id.with(("prove-why", *index)),
                            pos2(
                                at.x + button.width() + SPACE[4],
                                at.y + (Minor::height() - glyph) / 2.0,
                            ),
                            size::SMALL,
                            &explain::Says::about(words, hold, words.prove()),
                            palette,
                            &mut state.focus,
                        );
                    }
                }
            }
        }
        y += part_height(painter, part, inner);
    }
}

#[cfg(test)]
mod tests {
    //! What the rows of a cooler are called
    //! and what stands against them, with a speed sensor and without one.

    use serde_json::json;

    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn cooler(index: usize, tachometer: Option<&str>) -> ControlInfo {
        let mut control = json!({
            "id": format!("gpu/nvidia/0/cooler/{index}"),
            "name": format!("GPU Fan {}", index + 1),
            "min_duty": 30, "supports_zero": false, "stopping_needs_release": true,
            "writable": false,
        });
        if let Some(tachometer) = tachometer {
            control["tachometer"] = json!(tachometer);
        }
        serde_json::from_value(control).unwrap_or_else(|error| panic!("{error}"))
    }

    /// What the rows are called and what stands against them, and how many
    /// lines under them say the card measures no speed.
    fn read(coolers: &[ControlInfo]) -> (Vec<String>, Vec<String>, usize, Vec<String>) {
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let words: &dyn Words = &*speech;
        let sensors: Vec<hwcockpit_ipc::SensorInfo> = vec![
            serde_json::from_value(
                json!({ "id": "gpu/nvidia/0/fan/0", "kind": "speed", "name": "GPU Fan" }),
            )
            .unwrap_or_else(|error| panic!("{error}")),
        ];
        let values = vec![Some(1200.0)];
        let look = Look::of(&sensors, &values);
        let ctx = crate::charts::testing::context();
        let mut said = (Vec::new(), Vec::new(), 0, Vec::new());
        let _ = crate::charts::testing::frame(&ctx, 0.0, Vec::new(), |ui| {
            let painter = ui.painter();
            let refs: Vec<&ControlInfo> = coolers.iter().collect();
            let group = Coolers {
                duties: vec![None; refs.len()],
                listed: &refs,
                can_operate: true,
            };
            for part in parts_of(painter, 459.0, &group, &look, &crate::look::DARK, words) {
                match part {
                    Part::Rows(rows) => {
                        for row in rows {
                            said.0.push(row.name.text().to_owned());
                            said.1.push(row.value.text().to_owned());
                        }
                    }
                    Part::Unmeasured(_) => said.2 += 1,
                    Part::Which(text) => said.3.push(text.text().to_owned()),
                    Part::Prove(_) => {}
                }
            }
            said.3.push(frame(&group, None, words).name.to_owned());
        });
        said
    }

    #[test]
    fn a_cooler_whose_card_measures_its_speed_is_worded_as_it_was() {
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let words: &dyn Words = &*speech;
        let (names, values, unmeasured, heads) = read(&[cooler(0, Some("gpu/nvidia/0/fan/0"))]);
        assert_eq!(heads, [words.fans()]);
        assert_eq!(
            names,
            [
                words.control_duty(),
                words.control_min(),
                words.standing(),
                words.cooler_tacho()
            ]
        );
        assert_eq!(values[3], "Fan");
        assert!(
            !names
                .iter()
                .any(|name| name == words.cooler_floor_reported())
        );
        assert_eq!(unmeasured, 0);
    }

    #[test]
    fn a_cooler_whose_card_measures_no_speed_is_shown_and_says_so_under_its_rows() {
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let words: &dyn Words = &*speech;
        let (names, values, unmeasured, _) = read(&[cooler(0, None)]);
        assert_eq!(names.len(), 4);
        assert!(values[1].contains("30,0"));
        assert_eq!(values[3], words.cooler_no_tacho());
        assert_eq!(
            names,
            [
                words.control_duty(),
                words.cooler_floor_reported(),
                words.standing(),
                words.cooler_tacho()
            ]
        );
        assert_eq!(unmeasured, 1);
        let (_, _, two, heads) = read(&[cooler(0, None), cooler(1, None)]);
        assert_eq!(two, 2);
        // Named only where there is more than one.
        assert_eq!(heads, ["Fan 1", "Fan 2", words.fans()]);
        let (mixed, _, one, _) = read(&[cooler(0, Some("gpu/nvidia/0/fan/0")), cooler(1, None)]);
        assert_eq!(one, 1);
        assert_eq!(
            mixed,
            [
                words.control_duty(),
                words.control_min(),
                words.standing(),
                words.cooler_tacho(),
                words.control_duty(),
                words.cooler_floor_reported(),
                words.standing(),
                words.cooler_tacho(),
            ]
        );
    }
}
