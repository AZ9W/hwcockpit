// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The sections of a curve's settings, folded open and shut (ADR-0275):
//! what was the right column stands in the editor under the graph and the
//! table of points, each section with a band that is the button folding it.
//!
//! **The band** ([`band`]) is a section's band as before - a line of `line`
//! over it where it follows a section, `bg_sunken`, the heading in a section
//! heading's capitals, a line of `line_soft` under it - with a chevron before
//! the heading: to the right while the section is shut, down while it is
//! open, turned over `DUR` with `EASE_OUT` and at once where Windows asks for
//! no animation. The band is the button: a press anywhere on it, or Enter or
//! Space with the keyboard on it, folds the section; the heading and the
//! chevron in the full ink under the pointer; in a contrast theme, where
//! the band's ground is the page's, an edge in the theme's ink round the
//! button keeps its box. Where the band carries a
//! control of its own - the "+" of "Lüfter dieser Kurve" - the button
//! leaves its room at the right end free.
//!
//! **What is open** ([`Folds`]) is kept per section and not per curve, with
//! the window's state for as long as the program runs - another curve on the
//! workbench, another page and a window closed to the tray keep it; a restart
//! does not. "Lüfter dieser Kurve" and the section of the curve's own kind
//! start open: the place to work on fans (ADR-0193), and the one
//! where every kind but the graph is set. Source, behaviour, limits and the
//! operating point start shut, so that the editor under the graph stays
//! short.
//!
//! To a screen reader (`shell/access.rs`) each band is a button named by
//! its heading, saying whether its section is open.

use egui::{CursorIcon, Id, Rect, Sense, Ui, pos2, vec2};

use super::form::Column;
use crate::look::{self, Palette, size};
use crate::shell::access::Told;
use crate::shell::focus::{Focus, Ring, activated};
use crate::shell::snapped;
use crate::shell::text::{Face, Text, line_height};

/// The chevron's box before the heading (8 px), and the gap after it
/// (6 px).
const CHEVRON: f32 = 8.0;
const CHEVRON_GAP: f32 = look::SPACE[2];

/// A section of a curve's settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Section {
    /// "Lüfter dieser Kurve".
    Fans,
    /// The section of the curve's own kind.
    Kind,
    /// "Quelle".
    Source,
    /// "Verhalten".
    Behaviour,
    /// "Grenzen".
    Limits,
    /// "Jetzt", the operating point.
    Now,
}

/// Which sections are open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one switch per section, as the editor names them"
)]
pub(crate) struct Folds {
    fans: bool,
    kind: bool,
    source: bool,
    behaviour: bool,
    limits: bool,
    now: bool,
}

impl Default for Folds {
    /// "Lüfter dieser Kurve" and the kind's section open, the others shut.
    fn default() -> Self {
        Self {
            fans: true,
            kind: true,
            source: false,
            behaviour: false,
            limits: false,
            now: false,
        }
    }
}

impl Folds {
    /// Whether a section is open.
    pub(crate) fn open(self, section: Section) -> bool {
        match section {
            Section::Fans => self.fans,
            Section::Kind => self.kind,
            Section::Source => self.source,
            Section::Behaviour => self.behaviour,
            Section::Limits => self.limits,
            Section::Now => self.now,
        }
    }

    /// Every section open, as the pictures and the sweeps open them.
    #[cfg(test)]
    #[cfg(feature = "mock")]
    pub(crate) fn every_open() -> Self {
        Self {
            fans: true,
            kind: true,
            source: true,
            behaviour: true,
            limits: true,
            now: true,
        }
    }

    /// A section folded the other way.
    pub(crate) fn flip(&mut self, section: Section) {
        let open = match section {
            Section::Fans => &mut self.fans,
            Section::Kind => &mut self.kind,
            Section::Source => &mut self.source,
            Section::Behaviour => &mut self.behaviour,
            Section::Limits => &mut self.limits,
            Section::Now => &mut self.now,
        };
        *open = !*open;
    }
}

/// A band as it was drawn: where it ends - its line under it included -,
/// its box without the line over it, and whether it was pressed.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Band {
    pub(crate) bottom: f32,
    pub(crate) rect: Rect,
    pub(crate) pressed: bool,
}

/// A section's band across `column` from `top` as the button that folds
/// it: `heading`, a line over it where `over`, the chevron as `open` says,
/// and `kept` px at the right end left to a control of the band's own.
#[expect(
    clippy::too_many_arguments,
    reason = "the band's place, its words, its state and the frame's keyboard"
)]
pub(crate) fn band(
    ui: &Ui,
    id: Id,
    column: Column,
    top: f32,
    (heading, over): (&str, bool),
    open: bool,
    kept: f32,
    palette: &Palette,
    focus: &mut Focus,
) -> Band {
    let painter = ui.painter();
    let mut top = top;
    if over {
        painter.rect_filled(
            snapped(
                ui,
                Rect::from_min_size(pos2(column.left, top), vec2(column.width, 1.0)),
            ),
            0.0,
            palette.line,
        );
        top += 1.0;
    }
    let line = line_height(size::TEXT);
    let bottom = top + 2.0 * look::SPACE[3] + line;
    crate::components::panel::head(ui, None, column.left, column.width, top, bottom, palette);
    let rect = Rect::from_min_max(
        pos2(column.left, top),
        pos2(column.left + column.width, bottom),
    );
    let button = Rect::from_min_max(rect.min, pos2(rect.max.x - kept, rect.max.y));
    let response = ui
        .interact(button, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    focus.stop(ui, &response, Ring::inside(button));
    Told::button(heading).expanded(open).on(ui, &response);
    // A button keeps its box in a contrast theme, where the band's ground
    // is the page's: an edge in the theme's ink round it.
    if palette.forced.is_some() {
        painter.rect_stroke(
            snapped(ui, button),
            0.0,
            egui::Stroke::new(1.0, palette.line),
            egui::StrokeKind::Inside,
        );
    }
    let hot = response.hovered();
    let ink = if hot { palette.ink } else { palette.ink_dim };

    // The chevron: to the right while shut, down while open, turned as the
    // control cards' chevrons turn.
    let left = column.left + look::SPACE[5];
    let middle = f32::midpoint(top, bottom);
    let closed = [
        pos2(left + 1.5, middle - 4.0),
        pos2(left + 6.5, middle),
        pos2(left + 1.5, middle + 4.0),
    ];
    let turned = [
        pos2(left, middle - 2.5),
        pos2(left + CHEVRON, middle - 2.5),
        pos2(left + CHEVRON / 2.0, middle + 2.5),
    ];
    let share = look::turned(
        ui.ctx(),
        id.with("chevron"),
        open,
        look::DUR,
        look::ease_out,
    );
    let points = look::turning(&closed, &turned, pos2(left + CHEVRON / 2.0, middle), share);
    painter.add(egui::Shape::convex_polygon(points, ink, egui::Stroke::NONE));

    Text::new(
        painter,
        &heading.to_uppercase(),
        Face::Semibold,
        size::TEXT,
        0.08 * size::TEXT,
        ink,
    )
    .paint_in_line(
        painter,
        pos2(left + CHEVRON + CHEVRON_GAP, top + look::SPACE[3]),
        line,
    );
    Band {
        bottom: bottom + 1.0,
        rect,
        pressed: activated(ui, &response, false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "Lüfter dieser Kurve" and the kind's section start open, the other
    /// four shut; each folds on its own.
    #[test]
    fn the_fans_and_the_kind_start_open_and_each_section_folds_alone() {
        let mut folds = Folds::default();
        let all = [
            Section::Fans,
            Section::Kind,
            Section::Source,
            Section::Behaviour,
            Section::Limits,
            Section::Now,
        ];
        assert_eq!(
            all.map(|section| folds.open(section)),
            [true, true, false, false, false, false]
        );
        folds.flip(Section::Limits);
        folds.flip(Section::Fans);
        assert_eq!(
            all.map(|section| folds.open(section)),
            [false, true, false, false, true, false]
        );
    }

    /// The band is as tall as a section's band was - 34.39 px with its
    /// line under it, and a line more over it where it follows a section -
    /// and its button leaves the room kept at its right end.
    #[test]
    fn the_band_is_as_tall_as_a_section_s_band_and_leaves_its_room() {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut focus = Focus::default();
            let column = Column {
                left: 0.0,
                width: 300.0,
            };
            let first = band(
                ui,
                Id::NULL.with("first"),
                column,
                0.0,
                ("Lüfter dieser Kurve", false),
                true,
                look::TARGET,
                &look::DARK,
                &mut focus,
            );
            let next = band(
                ui,
                Id::NULL.with("next"),
                column,
                100.0,
                ("Grenzen", true),
                false,
                0.0,
                &look::DARK,
                &mut focus,
            );
            let was = super::super::curve_now::band(
                ui,
                Rect::from_min_size(pos2(0.0, 100.0), vec2(300.0, 0.0)),
                "Grenzen",
                true,
                &look::DARK,
            );
            assert!((first.bottom - 34.39).abs() < 0.01, "{}", first.bottom);
            assert!((next.bottom - was).abs() < 0.01, "{} {was}", next.bottom);
            assert!((first.rect.width() - 300.0).abs() < 0.01);
            assert!(!first.pressed && !next.pressed);
        });
        output.textures_delta.clear();
    }
}
