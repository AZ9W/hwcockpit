// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How a curve behaves between two readings: the
//! band it is regulated within, and whether the band is skipped past either
//! end - for a graph and a linear curve, the two kinds that have one.
//!
//! The band is a slider from nought to twenty kelvin - thirty-six degrees
//! Fahrenheit -, as far as the configuration allows (`MAX_HYSTERESIS` in
//! `hwcockpit-config`), a step a degree of the unit shown, its figure beside
//! its name; it is written while the thumb moves, the figure being
//! its only read-out, so that a drag is a run of curves. In °F the band is
//! stored in fractions of a kelvin and reads back as set (ADR-0115,
//! [`band_at`]). The box under it says whether the band is skipped at the
//! ends (F-018).

use egui::{Id, Rect, Ui, pos2, vec2};
use hwcockpit_config::Hysteresis;

use super::form::{self, Column, HINT_GAP};
use super::parameters::{Ctx, f32_of};
use crate::components::{range, tick};
use crate::shell::State;
use crate::words::locale::{Digits, Locale};

/// The widest band the slider offers, in kelvin (`WIDEST`): the widest the
/// configuration allows, so that no band a file holds stands beyond the
/// slider's end.
const WIDEST: f64 = hwcockpit_config::MAX_HYSTERESIS as f64;

/// The slider stands this far under the name's line (6 px), 2 px in from the
/// field's left (a range's own margin), and the hint under it 25.3 px under
/// its top, as measured.
const SLIDER_GAP: f32 = 6.0;
const SLIDER_INSET: f32 = 2.0;
const SLIDER_TO_HINT: f32 = 25.3;

/// The band a slider at `shown` - in the unit shown - stands for, in
/// kelvin.
pub(crate) fn band_at(shown: f64, locale: &Locale) -> f64 {
    locale.from_shown_delta(shown)
}

/// Draws the section from `top`; says where it ends, and the band changed
/// in this frame, if it was.
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    column: Column,
    top: f32,
    hysteresis: Hysteresis,
    ctx: &Ctx<'_>,
    state: &mut State,
) -> (f32, Option<Hysteresis>) {
    let words = ctx.words;
    let palette = ctx.palette;
    let locale = ctx.locale;
    let (left, width) = (column.inner_left(), column.inner_width());
    let mut changed = None;
    let y = top;

    // The band.
    let line = column.field(ui, y, false, palette);
    form::name(ui, words.hysteresis(), left, line, palette);
    let shown = locale.to_field_delta(f64::from(hysteresis.celsius));
    form::plain_figure(
        ui,
        left + width,
        line,
        &locale.figure(shown, Digits::default()),
        locale.delta_symbol(),
        palette,
    );
    let slider_top = line + form::body_line() + SLIDER_GAP;
    let slider = Rect::from_min_size(
        pos2(left + SLIDER_INSET, slider_top),
        vec2(width, range::HEIGHT),
    );
    if let Some(next) = range::show(
        ui,
        id.with("band"),
        slider,
        shown,
        0.0,
        locale.to_field_delta(WIDEST),
        1.0,
        palette,
        &mut state.focus,
    ) {
        changed = Some(Hysteresis {
            celsius: f32_of(band_at(next, &locale)),
            ..hysteresis
        });
    }
    // Named by its label, not by the unit beside it.
    crate::components::number_field::name(ui, id.with("band"), words.hysteresis());
    let mut y = slider_top + SLIDER_TO_HINT;
    y += form::hint(
        ui,
        &words.hysteresis_why(f64::from(hysteresis.celsius)),
        left,
        width,
        y,
        palette.ink_faint,
    );
    let y = y + form::FIELD_Y;

    // Whether it is skipped at the ends.
    let line = column.field(ui, y, true, palette);
    let mut on = hysteresis.ignore_at_limits;
    if tick::check(
        ui,
        id.with("ends"),
        pos2(left, line),
        words.ignore_at_limits(),
        &mut on,
        true,
        palette,
        state,
    ) {
        changed = Some(Hysteresis {
            ignore_at_limits: on,
            ..changed.unwrap_or(hysteresis)
        });
    }
    let mut y = line + form::body_line() + HINT_GAP;
    y += form::hint(
        ui,
        words.ignore_at_limits_why(),
        left,
        width,
        y,
        palette.ink_faint,
    );
    (y + form::FIELD_Y, changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The hysteresis in °F: a
    /// band in kelvin is shown × 9/5 without the offset, one set in °F is
    /// stored as kelvin and reads back as set.
    #[test]
    fn the_band_is_shown_and_stored_in_the_unit_chosen() {
        let fahrenheit = Locale::restore(Some("de"), Some("fahrenheit"), "de-DE");
        assert!((fahrenheit.to_field_delta(5.0) - 9.0).abs() < 1e-9);
        let stored = f32_of(band_at(5.0, &fahrenheit));
        assert!((f64::from(stored) - 2.777_778).abs() < 1e-5);
        assert!((fahrenheit.to_field_delta(f64::from(stored)) - 5.0).abs() < 1e-9);
        assert!((fahrenheit.to_field_delta(WIDEST) - 36.0).abs() < 1e-9);
        // The slider's end is stored as the configuration's widest band,
        // in either unit.
        let widest = f32_of(band_at(fahrenheit.to_field_delta(WIDEST), &fahrenheit));
        assert!((widest - hwcockpit_config::MAX_HYSTERESIS).abs() < 1e-4);
        let celsius = Locale::restore(Some("de"), None, "de-DE");
        assert!((band_at(4.0, &celsius) - 4.0).abs() < 1e-9);
    }

    /// The hysteresis in °F:
    /// "writes nothing while the slider is only looked at" - 3 K, 5.4 °F,
    /// off the slider's whole steps -, on the section mounted alone.
    #[test]
    fn writes_nothing_while_the_slider_is_only_looked_at() {
        use crate::pages::curve_editor::parameters::mounted::{COLUMN, Panel};
        let hysteresis = Hysteresis {
            celsius: 3.0,
            ignore_at_limits: false,
        };
        let mut draw =
            move |ui: &Ui, ctx: &Ctx<'_>, state: &mut State, said: &mut Vec<Hysteresis>| {
                let (_, changed) = show(
                    ui,
                    Id::NULL.with("hysteresis"),
                    COLUMN,
                    20.0,
                    hysteresis,
                    ctx,
                    state,
                );
                said.extend(changed);
            };
        let fahrenheit = Locale::restore(Some("de"), Some("fahrenheit"), "de-DE");
        let mut panel = Panel::open(fahrenheit, &mut draw);
        let band = panel.speech().hysteresis();
        assert_eq!(panel.control(band).role, egui::Role::Slider);
        panel.look_at(band, &mut draw);
        assert_eq!(panel.asked, Vec::<Hysteresis>::new());
    }
}
