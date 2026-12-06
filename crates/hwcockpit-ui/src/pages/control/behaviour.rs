// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How an output follows its curve: the block "Verhalten" of an opened row
//! (ADR-0108, F-005).
//!
//! Rise and fall as a ramp on or off with the seconds for the full range,
//! offset, minimum and hold time typed in; start and stop shown as the
//! engine applies them, and "Messwerte übernehmen" where the calibration
//! measured others (ADR-0113). It writes nothing itself: every change goes
//! to the view as a [`Tuned`], which stores it and asks whether it may stay
//! (ADR-0038). A value nobody touched is never written back.
//!
//! **A number is taken when its field is done** - Enter, or the keyboard leaving it
//! (`components/number_field.rs`), without a spinner's steps, which the window's number field
//! does not draw (so no pause is needed where there are no steps).

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{Id, Pos2, Rect, Stroke, StrokeKind, Ui, pos2, vec2};
use hwcockpit_config::MAX_CONTROL_HOLD_S;

use super::calibrate::mark;
use crate::components::field;
use crate::components::minor::Minor;
use crate::components::number_field::{self, Spin, shown, typed_number};
use crate::components::select::{self, Select};
use crate::look::{self, Palette, size};
use crate::outputs::{
    Behaviour, OFFSET_HIGHEST, OFFSET_LOWEST, RAMP_LONGEST_S, RAMP_SHORTEST_S, RAMP_START_S, Tuned,
    typed_percent, typed_ramp,
};
use crate::shell::State;
use crate::shell::access::Told;
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::shell::{radius, snapped};
use crate::words::Words;

/// A row's label column (at least 6.5 em at `size::TEXT`), the select's
/// box and the field's (5.5 em wide), as measured: 81 by 26 and 66 by
/// 25.39.
const NAME_WIDTH: f32 = 6.5 * size::TEXT;
const SELECT: egui::Vec2 = vec2(81.0, 26.0);
const INPUT_WIDTH: f32 = 5.5 * size::TEXT;

/// The field's height: a line of `size::TEXT`, 3 px of padding and the edge.
fn input_height() -> f32 {
    line_height(size::TEXT) + 2.0 * (3.0 + 1.0)
}

/// A hint's line (`size::CAPS`, line height 1.5).
fn hint_line() -> f32 {
    (size::CAPS * 1.5 * 64.0).floor() / 64.0
}

/// Draws the block from `at` across `width`; says how tall it came out and
/// the change somebody made, if one was.
#[expect(
    clippy::too_many_lines,
    reason = "the block's rows in the order they stand"
)]
#[expect(
    clippy::too_many_arguments,
    reason = "the block, its place and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    at: Pos2,
    width: f32,
    behaviour: &Behaviour,
    open: bool,
    locked: Option<&str>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> (f32, Option<Tuned>) {
    let painter = ui.painter().clone();
    let left = at.x;
    let mut y = at.y;
    let mut tuned = None;
    // The heading, and one mark for the block while it is locked.
    let heading = super::hour::heading(ui, left, y, words.control_behaviour(), palette);
    if let Some(locked) = locked {
        let wide = Text::new(
            &painter,
            &words.control_behaviour().to_uppercase(),
            Face::Semibold,
            size::SMALL,
            0.06 * size::SMALL,
            palette.ink_faint,
        )
        .width();
        let glyph = crate::components::explain::glyph(size::BODY);
        crate::components::explain::show_end(
            ui,
            id.with("locked"),
            pos2(left + wide + look::SPACE[2], y + (heading - glyph) / 2.0),
            size::BODY,
            &crate::components::explain::Says::about(words, locked, words.control_behaviour()),
            palette,
            &mut state.focus,
        );
    }
    y += heading + look::SPACE[1];
    let gap = look::SPACE[1];
    let name = |y: f32, said: &str, row: f32| {
        let line = line_height(size::TEXT);
        Text::new(&painter, said, Face::Body, size::TEXT, 0.0, palette.ink_dim).paint_in_line(
            &painter,
            pos2(left, y + (row - line) / 2.0),
            line,
        );
    };
    let hint = |y: &mut f32, said: &str| {
        for text in wrapped(
            &painter,
            said,
            Face::Body,
            size::CAPS,
            palette.ink_faint,
            width,
            0.0,
        ) {
            text.paint_in_line(&painter, pos2(left, *y), hint_line());
            *y += hint_line();
        }
        *y += look::SPACE[1];
    };
    let field_x = left + NAME_WIDTH + look::SPACE[3];
    // The two ramps.
    for (rise, label, seconds) in [
        (true, words.control_rise(), behaviour.rise),
        (false, words.control_fall(), behaviour.fall),
    ] {
        y += gap;
        let row = SELECT.y;
        name(y, label, row);
        let names = [words.ramp_off().to_owned(), words.ramp_limited().to_owned()];
        let key = if rise { "rise" } else { "fall" };
        if let Some(picked) = select::show_kept(
            ui,
            id.with((key, "select")),
            Rect::from_min_size(pos2(field_x, y), SELECT),
            &Select {
                names: &names,
                chosen: usize::from(seconds.is_some()),
                enabled: open,
                groups: &[],
            },
            palette,
            &mut state.focus,
        ) {
            let make = |seconds| {
                if rise {
                    Tuned::Rise(seconds)
                } else {
                    Tuned::Fall(seconds)
                }
            };
            match (picked == 1, seconds) {
                (true, None) => tuned = Some(make(Some(RAMP_START_S))),
                (false, Some(_)) => tuned = Some(make(None)),
                _ => {}
            }
        }
        if let Some(current) = seconds {
            let mut x = field_x + SELECT.x + look::SPACE[3];
            let small = |said: &str, x: f32, ink| {
                let text = Text::new(&painter, said, Face::Body, size::TEXT, 0.0, ink);
                let line = line_height(size::TEXT);
                text.paint_in_line(&painter, pos2(x, y + (row - line) / 2.0), line);
                text.width()
            };
            x += small(words.ramp_in(), x, palette.ink_dim) + look::SPACE[2];
            let input = Rect::from_min_size(
                pos2(x, y + (row - input_height()) / 2.0),
                vec2(INPUT_WIDTH, input_height()),
            );
            let seconds_id = id.with((key, "seconds"));
            if let Some(typed) = number(
                ui,
                seconds_id,
                input,
                &shown_of(current),
                Spin::ANY.within(Some(RAMP_SHORTEST_S), Some(RAMP_LONGEST_S)),
                open,
                palette,
                state,
            ) && let Some(typed) = typed_number(&typed)
                && !same((typed * 10.0).round() / 10.0, current)
            {
                let next = typed_ramp(typed);
                if !same(next, current) {
                    tuned = Some(if rise {
                        Tuned::Rise(Some(next))
                    } else {
                        Tuned::Fall(Some(next))
                    });
                }
            }
            // Named by the ramp's name and the word before it, not by "in"
            // alone.
            number_field::name(ui, seconds_id, &format!("{label} {}", words.ramp_in()));
            x += INPUT_WIDTH + look::SPACE[2];
            unit(&painter, words.ramp_span(rise), x, y, row, palette);
        }
        y += row + gap;
        hint(
            &mut y,
            &words.ramp_why(rise, seconds, RAMP_SHORTEST_S, RAMP_LONGEST_S),
        );
    }
    // The offset and the minimum.
    for (what, label, value, low, high, why) in [
        (
            "offset",
            words.control_offset(),
            behaviour.offset,
            OFFSET_LOWEST,
            OFFSET_HIGHEST,
            words.offset_why().to_owned(),
        ),
        (
            "minimum",
            words.control_minimum(),
            behaviour.minimum,
            behaviour.minimum_lowest,
            behaviour.minimum_highest,
            words.minimum_why(
                behaviour.pump,
                behaviour.minimum_highest,
                behaviour.minimum_cap,
            ),
        ),
    ] {
        y += gap;
        let row = input_height();
        name(y, label, row);
        let input = Rect::from_min_size(pos2(field_x, y), vec2(INPUT_WIDTH, row));
        if let Some(typed) = number(
            ui,
            id.with(what),
            input,
            &shown_of(value),
            Spin::by(1.0).within(Some(low), Some(high)),
            open,
            palette,
            state,
        ) && let Some(typed) = typed_number(&typed)
        {
            let percent = typed_percent(typed, low, high);
            if !same(percent, value) {
                tuned = Some(if what == "offset" {
                    Tuned::Offset(percent)
                } else {
                    Tuned::Minimum(percent)
                });
            }
        }
        unit(
            &painter,
            words.si_percent(),
            field_x + INPUT_WIDTH + look::SPACE[2],
            y,
            row,
            palette,
        );
        y += row + gap;
        hint(&mut y, &why);
    }
    // The hold time, its default shown where the file sets none.
    y += gap;
    let row = input_height();
    name(y, words.control_hold(), row);
    let hold_id = id.with("hold");
    let input = Rect::from_min_size(pos2(field_x, y), vec2(INPUT_WIDTH, row));
    let showing = behaviour.hold.map_or_else(String::new, shown_of);
    let hold_spin = Spin::by(1.0).within(Some(0.0), Some(f64::from(MAX_CONTROL_HOLD_S)));
    if let Some(typed) = number(
        ui, hold_id, input, &showing, hold_spin, open, palette, state,
    ) {
        let current = behaviour.hold;
        if typed.trim().is_empty() {
            if current.is_some() {
                tuned = Some(Tuned::Hold(None));
            }
        } else if let Some(number) = typed_number(&typed) {
            let seconds = number.round().clamp(0.0, f64::from(MAX_CONTROL_HOLD_S));
            if current.is_none_or(|current| !same(seconds, current)) {
                tuned = Some(Tuned::Hold(Some(seconds)));
            }
        }
    }
    let default = f64::from(hwcockpit_config::CONTROL_HOLD_S);
    if behaviour.hold.is_none() && !number_field::typing(ui, hold_id) {
        // The placeholder, the default's figure, in the faint ink;
        // `GrayText` in a contrast theme, as `components/text_field.rs`
        // draws one.
        let text = Text::new(
            &painter,
            &shown_of(default),
            Face::Mono,
            size::TEXT,
            0.0,
            palette.secondary(palette.ink_faint),
        );
        let line = line_height(size::TEXT);
        text.paint_in_line(
            &painter,
            pos2(
                input.min.x + 1.0 + look::SPACE[2],
                input.center().y - line / 2.0,
            ),
            line,
        );
        // And to a screen reader, as the field's placeholder, where it would
        // otherwise be an empty spin button.
        if ui.ctx().has_accesskit_node(hold_id) {
            ui.ctx().accesskit_node_builder(hold_id, |node| {
                node.set_placeholder(shown_of(default));
            });
        }
    }
    let mut x = field_x + INPUT_WIDTH + look::SPACE[2];
    x += unit(&painter, words.rule_seconds(), x, y, row, palette) + look::SPACE[2];
    if behaviour.hold.is_none() {
        unit(&painter, &words.hold_default(default), x, y, row, palette);
    }
    y += row + gap;
    hint(
        &mut y,
        &words.control_hold_why(
            behaviour.hold.unwrap_or(default),
            f64::from(MAX_CONTROL_HOLD_S),
        ),
    );
    // Start and stop, shown and not typed in.
    y += gap;
    let missing = if behaviour.calibrated {
        words.not_taken_over()
    } else {
        words.not_measured()
    };
    let start = behaviour
        .start
        .map(|duty| words.measured_duty(duty.percent, duty.measured));
    let stop = behaviour
        .stop
        .map(|duty| words.measured_duty(duty.percent, duty.measured));
    let values = [start, stop];
    let lines: Vec<Vec<Text>> = values
        .iter()
        .map(|value| {
            value.as_ref().map_or_else(Vec::new, |value| {
                field::text_lines(&painter, value, width, palette)
            })
        })
        .collect();
    let heights: Vec<f32> = values
        .iter()
        .zip(&lines)
        .map(|(value, lines)| {
            if value.is_some() {
                field::text_height(lines, Some(words.start_stop_why()))
            } else {
                line_height(size::BODY)
            }
        })
        .collect();
    let laid = field::lay(left, y, width, &heights);
    field::paint(
        ui,
        &laid,
        &[words.control_start(), words.control_stop()],
        palette,
    );
    for (index, (value, lines)) in values.iter().zip(&lines).enumerate() {
        let place = laid.values[index];
        if value.is_some() {
            field::show_text(
                ui,
                id.with(("field", index)),
                lines,
                place,
                laid.wide,
                Some(words.start_stop_why()),
                palette,
                state,
            );
        } else {
            let text = Text::new(
                &painter,
                missing,
                Face::Body,
                size::TEXT,
                0.0,
                palette.ink_faint,
            );
            text.paint_on_baseline(
                &painter,
                place.x,
                place.y
                    + Text::new(&painter, "0", Face::Mono, size::BODY, 0.0, palette.ink)
                        .baseline_in(line_height(size::BODY)),
            );
        }
    }
    y += laid.height;
    // The measurement that does not act yet.
    if let Some((start, stop)) = behaviour.offer {
        y += gap + look::SPACE[2];
        let take = Minor::new(&painter, words.measured_take(), palette);
        if take.show(ui, id.with("take"), pos2(left, y), open, palette, state) {
            tuned = Some(Tuned::Measured { start, stop });
        }
        y += Minor::height() + gap;
        hint(&mut y, &words.measured_offer(start, stop));
    }
    let _ = mark;
    (y - at.y, tuned)
}

/// Whether two numbers of a field are the same number (both rounded to a
/// tenth or a whole).
fn same(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

/// A number as a field shows it (`String(n)`).
fn shown_of(value: f64) -> String {
    #[expect(clippy::cast_possible_truncation, reason = "a duty or a time")]
    let value = value as f32;
    shown(value)
}

/// A unit after a field, in the middle of its row; says how wide it is.
fn unit(painter: &egui::Painter, said: &str, x: f32, y: f32, row: f32, palette: &Palette) -> f32 {
    let text = Text::new(
        painter,
        said,
        Face::Body,
        size::SMALL,
        0.0,
        palette.ink_faint,
    );
    let line = line_height(size::SMALL);
    text.paint_in_line(painter, pos2(x, y + (row - line) / 2.0), line);
    text.width()
}

/// A number field stepped as `spin` says, or its picture switched off
/// (`disabled`, at 45 %); says what was typed when the field is done.
#[expect(
    clippy::too_many_arguments,
    reason = "the field's place, its number and steps, and the frame's state"
)]
fn number(
    ui: &Ui,
    id: Id,
    rect: Rect,
    showing: &str,
    spin: Spin,
    open: bool,
    palette: &Palette,
    state: &mut State,
) -> Option<String> {
    if open {
        return number_field::show_typed(ui, id, rect, showing, spin, palette, &mut state.focus);
    }
    let painter = ui.painter();
    let fade = |colour: egui::Color32| colour.gamma_multiply(0.45);
    let boxed = snapped(ui, rect);
    painter.rect_filled(boxed, radius(4.0), fade(palette.bg_sunken));
    painter.rect_stroke(
        boxed,
        radius(4.0),
        Stroke::new(1.0, fade(palette.line_strong)),
        StrokeKind::Inside,
    );
    let line = line_height(size::TEXT);
    Text::new(
        painter,
        showing,
        Face::Mono,
        size::TEXT,
        0.0,
        fade(palette.ink),
    )
    .paint_in_line(
        painter,
        pos2(
            rect.min.x + 1.0 + look::SPACE[2],
            rect.center().y - line / 2.0,
        ),
        line,
    );
    let response = ui
        .interact(rect, id, egui::Sense::hover())
        .on_hover_cursor(egui::CursorIcon::NotAllowed);
    // A field switched off: a spin button switched off, its number and its
    // bounds said, labelled by the text before it as an open one is.
    Told::new(egui::Role::SpinButton)
        .value(showing)
        .disabled(true)
        .on(ui, &response);
    number_field::told(ui, id, typed_number(showing), spin);
    None
}
