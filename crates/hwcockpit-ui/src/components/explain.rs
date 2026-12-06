// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A long explanation, on a click and at leisure.
//!
//! **The mark**: a glyph 1.15 of the type it stands in, in the faintest ink
//! and the second under the pointer and while its sheet stands, inside a box
//! of `look::TARGET` that takes no room in its row: its margin takes back
//! what the box reaches past the glyph, half the difference to an em on
//! either side. A stop for Tab.
//!
//! **The sheet** (ADR-0051): a press or Enter on the mark opens it
//! under the mark, 6 px away, lined up with the mark's start or its end,
//! flipped above where the window has no room under it and moved along to
//! stay in the window, on whole pixels. 360 px wide, at most the window
//! less 32 px, padded 9 px above, 11 px beside and 10 px below inside an
//! edge of `line` with the window's corner, on `bg_panel` with
//! `shadow_pop`, the sentence in `ink_dim` at `size::TEXT`. It stays until
//! it is dismissed - a press beside it, Escape, the mark again - with
//! neither pointer nor focus on it; one at a time. While it stands it holds
//! the keyboard, which it has nothing to walk to, and Escape gives it back
//! to the mark (`Focus::sheet`).
//!
//! No taller than 380 px and half the window: a longer sentence scrolls in
//! the sheet under the wheel (`scroll.rs`). Its words can be selected with
//! a drag and taken elsewhere with Ctrl+C (egui's label selection,
//! `Text::paint_selectable`); the keyboard stays on the sheet meanwhile.
//!
//! To a screen reader (`shell/access.rs`) the mark is a button and its sheet
//! a dialog, both named after the mark's topic - the heading, label or
//! button it stands beside - where the call site hands one in
//! (`Words::explanation_of`), so that twenty-five marks are not
//! twenty-five buttons of one name; else `EXPLANATION_OPEN` and
//! `EXPLANATION` ([`Says`]).

use egui::{CursorIcon, Id, Order, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::look::{self, Palette, size};
use crate::shell::access::Told;
use crate::shell::focus::{Focus, Ring};
use crate::shell::icons::{self, Icon};
use crate::shell::scroll::{self, Axis, Scroller};
use crate::shell::text::{Face, line_height, wrapped};
use crate::shell::{layer, radius, shadow};
use crate::words::Words;

/// The sheet's widest, and how far it keeps from the window's sides.
const SHEET_WIDTH: f32 = 360.0;
const SHEET_MARGIN: f32 = 16.0;

/// Its padding (9 px above, 11 px beside, 10 px below), its edge and its
/// distance from the mark.
const PAD_TOP: f32 = 9.0;
const PAD_SIDE: f32 = 11.0;
const PAD_BOTTOM: f32 = look::SPACE[4];
const EDGE: f32 = 1.0;
const OFFSET: f32 = 6.0;

/// The tallest it stands before it scrolls, and the share of the window's
/// height it keeps to.
const MOST_HEIGHT: f32 = 380.0;
const MOST_SHARE: f32 = 0.5;

/// What a mark says, and what it and its sheet are named, in the window's
/// words.
#[derive(Debug, Clone)]
pub(crate) struct Says<'a> {
    sentence: &'a str,
    name: String,
    sheet: String,
}

impl<'a> Says<'a> {
    /// A mark with no word at hand for what it explains: `EXPLANATION_OPEN`,
    /// its sheet `EXPLANATION` (`topic` left out).
    pub(crate) fn plain(words: &dyn Words, says: &'a str) -> Self {
        Self {
            sentence: says,
            name: words.explanation_open().to_owned(),
            sheet: words.explanation().to_owned(),
        }
    }

    /// A mark beside `topic`, it and its sheet named after it.
    pub(crate) fn about(words: &dyn Words, says: &'a str, topic: &str) -> Self {
        let name = words.explanation_of(topic);
        Self {
            sentence: says,
            sheet: name.clone(),
            name,
        }
    }
}

/// Which end of the mark the sheet lines up with (`align`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Align {
    #[default]
    Start,
    End,
}

/// The mark's glyph in type of `size`: 1.15 em of it, in sixty-fourths of
/// a pixel - 13.797 at 12 px, 16.094 at 14, as measured.
pub(crate) fn glyph(size: f32) -> f32 {
    (size * 1.15 * 64.0).floor() / 64.0
}

/// How far the mark's box reaches past its glyph on either side.
fn margin(size: f32) -> f32 {
    ((look::TARGET - glyph(size)) / 2.0).max(0.0)
}

/// Draws the mark of type `size` whose glyph's laid box begins at `at` -
/// the place it takes in its row -, and its sheet with `says` while it
/// stands, lined up with the mark's start; says the box the pointer finds.
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    at: Pos2,
    size: f32,
    says: &Says<'_>,
    palette: &Palette,
    focus: &mut Focus,
) -> Rect {
    show_aligned(ui, id, at, size, says, Align::Start, palette, focus)
}

/// The same, the sheet lined up with the mark's end (`align="end"`).
pub(crate) fn show_end(
    ui: &Ui,
    id: Id,
    at: Pos2,
    size: f32,
    says: &Says<'_>,
    palette: &Palette,
    focus: &mut Focus,
) -> Rect {
    show_aligned(ui, id, at, size, says, Align::End, palette, focus)
}

/// The same in a warning's banner, whose rule `.banner.warn .icon` gives
/// the mark's glyph the banner's colour, under the pointer as well.
#[expect(
    clippy::too_many_arguments,
    reason = "the mark, its sentence, its colour and the frame's keyboard"
)]
pub(crate) fn show_coloured(
    ui: &Ui,
    id: Id,
    at: Pos2,
    size: f32,
    says: &Says<'_>,
    colour: egui::Color32,
    palette: &Palette,
    focus: &mut Focus,
) -> Rect {
    mark(
        ui,
        id,
        at,
        size,
        says,
        Align::Start,
        Some(colour),
        palette,
        focus,
    )
}

/// The mark and its sheet.
#[expect(
    clippy::too_many_arguments,
    reason = "the mark, its sentence, and the frame's keyboard"
)]
fn show_aligned(
    ui: &Ui,
    id: Id,
    at: Pos2,
    size: f32,
    says: &Says<'_>,
    align: Align,
    palette: &Palette,
    focus: &mut Focus,
) -> Rect {
    mark(ui, id, at, size, says, align, None, palette, focus)
}

/// The mark, its glyph in `colour` where a rule gives it one, and its
/// sheet.
#[expect(
    clippy::too_many_arguments,
    reason = "the mark, its sentence, its colour and the frame's keyboard"
)]
fn mark(
    ui: &Ui,
    id: Id,
    at: Pos2,
    size: f32,
    says: &Says<'_>,
    align: Align,
    colour: Option<egui::Color32>,
    palette: &Palette,
    focus: &mut Focus,
) -> Rect {
    let glyph = glyph(size);
    let margin = margin(size);
    let rect = Rect::from_min_size(
        pos2(at.x - margin, at.y - margin),
        vec2(glyph + 2.0 * margin, glyph + 2.0 * margin),
    );
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    focus.stop(ui, &response, Ring::around(rect, 0.0));
    // Named after its topic, its glyph hidden; the sheet a dialog it opens.
    Told::button(&says.name)
        .expanded(focus.sheet(id))
        .popup(egui::accesskit::HasPopup::Dialog)
        .on(ui, &response);
    // A picture's sheet, opened by the mark that says it.
    if focus.sheet_wanted.as_deref() == Some(says.sentence) {
        focus.sheet_wanted = None;
        focus.open_sheet(ui, id);
    }
    let mut open = focus.sheet(id);
    if crate::shell::focus::activated(ui, &response, false) {
        if open {
            focus.close_sheet(ui, true);
            open = false;
        } else {
            focus.open_sheet(ui, id);
            open = true;
        }
    }
    let inset = (rect.width() - glyph) / 2.0;
    icons::paint(
        ui,
        Icon::Info,
        Rect::from_min_size(rect.min + vec2(inset, inset), vec2(glyph, glyph)),
        match colour {
            Some(colour) => colour,
            None if response.hovered() || open => palette.ink_dim,
            None => palette.ink_faint,
        },
    );
    if open {
        // Ringed where the keys led there.
        let ringed = focus.visible(true);
        let sheet = sheet(ui, id, rect, says, align, palette, ringed, focus);
        // Dismissed by Escape, the keyboard back on the mark; by a press
        // beside it and beside the mark, which goes on to what it was on.
        let beside = ui.input(|input| {
            input.pointer.primary_pressed()
                && input
                    .pointer
                    .interact_pos()
                    .is_some_and(|at| !sheet.contains(at) && !rect.contains(at))
        });
        if focus.escaped() {
            focus.close_sheet(ui, true);
        } else if beside {
            focus.close_sheet(ui, false);
        } else {
            // Nothing in it to walk to: Tab stays.
            let _ = focus.take_step();
        }
    }
    rect
}

/// Where the sheet of a mark at `mark` stands in a window `screen`, `size`
/// as it is: under the mark where it fits, else above it where
/// that fits better, along it inside the window, on whole pixels.
pub(crate) fn placed(screen: Rect, mark: Rect, size: egui::Vec2, align: Align) -> Rect {
    let below = mark.max.y + OFFSET;
    let above = mark.min.y - OFFSET - size.y;
    let top = if below + size.y <= screen.max.y || above < screen.min.y {
        below
    } else {
        above
    };
    let left = match align {
        Align::Start => mark.min.x,
        Align::End => mark.max.x - size.x,
    }
    .clamp(screen.min.x, (screen.max.x - size.x).max(screen.min.x));
    Rect::from_min_size(pos2(left.round(), top.round()), size)
}

/// Draws the sheet over the window, ringed where the keyboard reached it,
/// and says where it stands.
#[expect(
    clippy::too_many_arguments,
    reason = "the mark, its sentence, how it stands and the frame's keyboard"
)]
fn sheet(
    ui: &Ui,
    id: Id,
    mark: Rect,
    says: &Says<'_>,
    align: Align,
    palette: &Palette,
    ringed: bool,
    focus: &mut Focus,
) -> Rect {
    let screen = ui.ctx().content_rect();
    let width = SHEET_WIDTH.min(screen.width() - 2.0 * SHEET_MARGIN);
    let measure = ui.painter().clone();
    let lines = wrapped(
        &measure,
        says.sentence,
        Face::Body,
        size::TEXT,
        palette.ink_dim,
        width - 2.0 * (PAD_SIDE + EDGE),
        0.0,
    );
    let line = line_height(size::TEXT);
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let whole = PAD_TOP + PAD_BOTTOM + 2.0 * EDGE + line * lines.len() as f32;
    let height = whole.min((MOST_SHARE * screen.height()).min(MOST_HEIGHT));
    let rect = placed(screen, mark, vec2(width, height), align);
    let sheet = layer(ui, "explain sheet", Order::Foreground, rect);
    // The pointer finds the sheet and nothing under it.
    let ground = sheet.interact(rect, id.with("sheet"), Sense::click());
    crate::shell::access::ground(&ground);
    // A dialog named as its mark is, its sentence read inside it.
    Told::new(egui::Role::Dialog)
        .named(&says.sheet)
        .layer(&sheet);
    let painter = sheet.painter();
    shadow(painter, rect, look::RADIUS, &palette.shadow_pop);
    painter.rect_filled(rect, radius(look::RADIUS), palette.bg_panel);
    painter.rect_stroke(
        rect,
        radius(look::RADIUS),
        Stroke::new(EDGE, palette.line),
        StrokeKind::Inside,
    );
    // What it says scrolls inside its edge, its padding with it.
    let view = rect.shrink(EDGE);
    let scroller = Scroller::kept(
        &sheet,
        id.with("sheet scrolled"),
        view,
        whole - 2.0 * EDGE,
        Axis::Down,
        focus,
    );
    let words = scroll::inside(&sheet, id.with("sheet words"), view);
    let mut top = view.min.y + PAD_TOP - scroller.offset();
    for (index, text) in lines.iter().enumerate() {
        let at = pos2(view.min.x + PAD_SIDE, top);
        let response = words
            .interact(
                Rect::from_min_size(at, vec2(text.width(), line)),
                id.with(("sheet line", index)),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(CursorIcon::Text);
        // A line of the sentence, read as text and not as a control.
        Told::new(egui::Role::Label)
            .value(text.text())
            .on(&words, &response);
        text.paint_selectable(&words, &response, at, line);
        top += line;
    }
    let _ = scroller.end(&words, palette, focus);
    if ringed {
        // The focus ring: 2 px of the accent, 2 px outside the edge - on
        // the sheet's layer, past the clip of its box.
        ui.ctx().layer_painter(sheet.layer_id()).rect_stroke(
            rect.expand(2.0),
            radius(look::RADIUS + 2.0),
            Stroke::new(2.0, palette.focus()),
            StrokeKind::Outside,
        );
    }
    rect
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Under the mark, lined up with its start or its end; above it where
    /// the window has no room under it; inside the window along it.
    #[test]
    fn the_sheet_stands_under_its_mark_flipped_and_moved_where_the_window_ends() {
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1240.0, 760.0));
        let mark = Rect::from_min_size(pos2(400.0, 300.0), vec2(24.0, 24.0));
        let size = vec2(360.0, 62.0);
        assert_eq!(
            placed(screen, mark, size, Align::Start),
            Rect::from_min_size(pos2(400.0, 330.0), size)
        );
        assert_eq!(
            placed(screen, mark, size, Align::End).min,
            pos2(64.0, 330.0)
        );
        let low = mark.translate(vec2(0.0, 420.0));
        assert_eq!(placed(screen, low, size, Align::Start).min.y, 652.0);
        let right = mark.translate(vec2(800.0, 0.0));
        assert_eq!(placed(screen, right, size, Align::Start).min.x, 880.0);
    }
}
