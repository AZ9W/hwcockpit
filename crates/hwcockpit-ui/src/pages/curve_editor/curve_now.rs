// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The operating point, a section of a curve's settings for the
//! parameters to place (`parameters.rs`), and the band a section's heading
//! stands in.
//!
//! **The operating point**: under the band "Jetzt", which folds it
//! (`folds.rs`, ADR-0275), a field (padded 8 px and 12 px) with the point
//! in the mono face, or a dash with the mark that says why there is none.
//! The point's source, why there is none, and the tag "berechnet im
//! Fenster" are handed in by the parameters (`parameters.rs`).
//!
//! **A section's band** ([`band`]): a line of `line` over it, one of
//! `line_soft` under it, `bg_sunken` - drawn here for the sections of a
//! custom sensor's workbench (`custom_sensor_form.rs`); a curve's sections
//! have it as the button that folds them.
//!
//! The mark beside the dash opens its sheet (ADR-0051; `explain.rs`).

use egui::{CursorIcon, Id, Rect, Sense, Ui, pos2, vec2};

use crate::components::explain;
use crate::components::tag::Tag;
use crate::components::tip::Side;
use crate::look::{self, Palette, size};
use crate::shell::text::{Face, Text, line_height};
use crate::shell::{State, snapped};
use crate::words::Words;

/// A section's band: 8 px above and below and 12 px beside the heading,
/// set in a section heading's capitals, a line of `line_soft` under it, and
/// where `over` says so one of `line` over it. Says where the band ends.
pub(crate) fn band(ui: &Ui, place: Rect, heading: &str, over: bool, palette: &Palette) -> f32 {
    let painter = ui.painter();
    let mut top = place.min.y;
    if over {
        painter.rect_filled(
            snapped(ui, Rect::from_min_size(place.min, vec2(place.width(), 1.0))),
            0.0,
            palette.line,
        );
        top += 1.0;
    }
    let line = line_height(size::TEXT);
    let bottom = top + 2.0 * look::SPACE[3] + line;
    crate::components::panel::head(ui, None, place.min.x, place.width(), top, bottom, palette);
    Text::new(
        painter,
        &heading.to_uppercase(),
        Face::Semibold,
        size::TEXT,
        0.08 * size::TEXT,
        palette.ink_dim,
    )
    .paint_in_line(
        painter,
        pos2(place.min.x + look::SPACE[5], top + look::SPACE[3]),
        line,
    );
    bottom + 1.0
}

/// The paragraph of the dash where there is no point: its line box is the
/// mark's, 21.41 px, the dash 3.1 px under its top, as
/// measured.
const DASH_LINE: f32 = 21.41;
const DASH_TOP: f32 = 3.1;

/// The operating point under its band: the point now, with where it
/// came from behind it where `point_why` says, or the dash and the mark
/// that says why there is none; `computed` is
/// why the temperature was worked out in the window, where it was, said by
/// the tag beside it. Says how tall the field came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the section's point, what is said of it and the frame's state"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    place: Rect,
    now: Option<(f64, f64)>,
    si: &str,
    computed: Option<&str>,
    point_why: Option<&str>,
    why_no_point: &str,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    let top = place.min.y;
    let line = line_height(size::BODY);
    let left = place.min.x + look::SPACE[5];
    let mut y = top + look::SPACE[3];
    if let Some((celsius, percent)) = now {
        let point = Text::new(
            painter,
            &words.right_now(celsius, percent, si),
            Face::Mono,
            size::BODY,
            0.0,
            palette.ink,
        );
        point.paint_in_line(painter, pos2(left, y), line);
        // The paragraph is the trigger of where the number came from: no
        // mark of its own, the cursor of help.
        if let Some(why) = point_why {
            let rect = Rect::from_min_size(
                pos2(left, y),
                vec2(place.width() - 2.0 * look::SPACE[5], line),
            );
            let response = ui
                .interact(rect, id.with("point"), Sense::hover())
                .on_hover_cursor(CursorIcon::Help);
            let keyboard = state.focus.visible(true);
            state
                .tips
                .show(ui, &response, Some(why), Side::Top, palette, keyboard);
        }
        y += line;
        if let Some(note) = computed {
            y += look::SPACE[1];
            let tag = Tag::plain(painter, words.computed_here(), palette);
            tag.show(
                ui,
                id.with("computed"),
                pos2(left, y),
                Some(note),
                palette,
                state,
            );
            y += tag.height();
        }
    } else {
        let dash = Text::new(painter, "–", Face::Body, size::BODY, 0.0, palette.ink_faint);
        let (ascent, _) = crate::shell::text::letters(Face::Body, size::BODY);
        dash.paint_on_baseline(painter, left, y + DASH_TOP + ascent);
        let space = Text::new(painter, " ", Face::Body, size::BODY, 0.0, palette.ink_faint).width();
        // Why there is no point, in the sheet the mark opens.
        explain::show(
            ui,
            id.with("why"),
            pos2(left + dash.width() + space, y),
            size::BODY,
            &explain::Says::plain(words, why_no_point),
            palette,
            &mut state.focus,
        );
        y += DASH_LINE;
    }
    y + look::SPACE[3] - place.min.y
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    /// The section with a point is taller than the dash, by the tag of a
    /// temperature worked out in the window. The dash's field is 37.41 px,
    /// the point's 36.30, as measured.
    #[test]
    fn the_operating_point_is_drawn_with_and_without_a_point() {
        let ctx = egui::Context::default();
        let speech = Speech::new(Locale::restore(None, None, "de-DE"));
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut state = State::default();
            let place = Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 0.0));
            let palette = look::DARK;
            let with = show(
                ui,
                Id::NULL.with("with"),
                place,
                Some((45.0, 30.0)),
                "%",
                Some("worked out here"),
                None,
                "why",
                &palette,
                &*speech,
                &mut state,
            );
            let point = show(
                ui,
                Id::NULL.with("point"),
                place,
                Some((45.0, 30.0)),
                "%",
                None,
                Some("from the output"),
                "why",
                &palette,
                &*speech,
                &mut state,
            );
            let without = show(
                ui,
                Id::NULL.with("without"),
                place,
                None,
                "%",
                None,
                None,
                "why",
                &palette,
                &*speech,
                &mut state,
            );
            assert!(with > point, "{with} {point}");
            assert!((point - 36.30).abs() < 0.01, "{point}");
            assert!((without - 37.41).abs() < 0.01, "{without}");
            assert!(band(ui, place, "x", true, &palette) > 0.0);
        });
        output.textures_delta.clear();
    }
}
