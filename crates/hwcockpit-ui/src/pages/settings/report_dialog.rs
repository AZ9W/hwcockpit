// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A text to be read before it is saved: the hardware report (ADR-0043), the
//! detailed report (ADR-0187) or the diagnostic bundle (ADR-0017), in the
//! frame of the window's dialogs (`dialogs/shell.rs`).
//!
//! **Part of the card**: the detailed report's text is shown here and
//! nowhere else - the card puts what the run brought into this dialog the
//! moment the settings page is open - so the run could not be read without
//! it.
//!
//! **What it is**: a plain dialog, not an alert - it asks nothing, it shows.
//! 880 px wide; the heading; what the text carries, in the colour of caution
//! with the warning's glyph; the text as it will stand in the file -
//! unbroken, in the mono face at `size::TEXT` with a line of 1.45, on
//! `bg_sunken` in an edge of `line` with a corner of 4, padded
//! 10 px - 62 % of the window high, at most 44 and at least 8 times the
//! root's em, the
//! part that scrolls; and at the foot "Speichern unter …" and "Schließen" at
//! the right end. The parts stand the shell's 10 px apart. Escape, a
//! press beside it and "Schließen" let it go; the page owns the text, so it
//! says it was let go and the page drops it.
//!
//! **The text scrolls** under the wheel, sideways with Shift, and by the
//! arrow keys, Page Up and Down, Home and End while it has the keyboard,
//! which it takes as the dialog opens: the report is here to be read. It is
//! no stop of Tab's: Tab goes on from it to the buttons
//! and round them, inside the dialog (the shell's trap), and the keyboard
//! goes back to the button that opened it as it closes.
//!
//! **Its scroll bars** are the window's (`shell/scroll.rs`): one at the
//! right inside the edge where the text is longer than its box, one at the
//! foot where a line is wider; each is dragged and its track paged as in
//! every box. The text is cut short of their strips while they show, so
//! that no line runs under a bar - which bars show is known from the text's
//! length and its longest line before it is drawn.
//!
//! **"Speichern unter …"** says it was pressed, and the card writes the
//! text through Windows' save dialog (`save`,
//! `report.rs`); while that dialog is up the button says "Wartet auf
//! die Auswahl …" and waits, keeping the keyboard. This dialog stays open
//! afterwards: whoever saved the file may want to go on reading it.
//!
//! To a screen reader (`shell/access.rs`) the dialog is described by what the
//! text carries, and the text is a document named by the heading.

use egui::{CornerRadius, Id, Key, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use crate::dialogs::shell::{self, Action, Spec};
use crate::look::{Palette, SPACE, size};
use crate::shell::focus::{Focus, Ring};
use crate::shell::icons::{self, Icon};
use crate::shell::scroll::{self, Axis};
use crate::shell::snapped;
use crate::shell::text::{Face, Text, line_height, wrapped};

/// How wide the dialog is.
const WIDTH: f32 = 880.0;

/// The gap between its parts (10 px).
const GAP: f32 = shell::GAP;

/// The text's padding, its corner, its line and the root's em, which the
/// text's box is counted in.
const TEXT_PAD: f32 = SPACE[4];
const TEXT_CORNER: u8 = 4;
const TEXT_LINE: f32 = 1.45;
const REM: f32 = 16.0;

/// What the dialog shows, and its words.
pub(super) struct Shown<'a> {
    pub(super) heading: &'a str,
    pub(super) privacy: &'a str,
    pub(super) text: &'a str,
    pub(super) save: &'a str,
    pub(super) close: &'a str,
    /// Whether Windows' save dialog is up, waiting for a place to put the
    /// file (`saving`): the save button waits, keeping the keyboard, and
    /// says so.
    pub(super) saving: bool,
}

/// What the dialog keeps while it is open: how far the text is scrolled.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(super) struct Scroll {
    pub(super) x: f32,
    pub(super) y: f32,
}

/// What came of a frame of the dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Answer {
    /// Let go: the button, Escape, a press beside it.
    Close,
    /// "Speichern unter …" pressed.
    Save,
}

/// How tall the text's box stands in a window `screen_height` high: 62 % of
/// it, at most 44 and at least 8 root ems, before the frame's height may
/// squeeze it.
pub(super) fn text_height(screen_height: f32) -> f32 {
    (0.62 * screen_height).clamp(8.0 * REM, 44.0 * REM)
}

/// Draws the dialog over the window; says what was pressed.
#[expect(
    clippy::too_many_lines,
    reason = "the dialog's parts in the document's order"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    shown: &Shown<'_>,
    scroll: &mut Scroll,
    palette: &Palette,
    focus: &mut Focus,
) -> Option<Answer> {
    let screen = ui.ctx().content_rect();
    let (_, inner) = shell::widths(screen, WIDTH);
    let measure = ui.painter().clone();
    let head_line = line_height(size::HEAD);
    let text_line = line_height(size::TEXT);
    let glyph = size::TEXT;
    let space = Text::new(
        &measure,
        " ",
        Face::Body,
        size::TEXT,
        0.0,
        egui::Color32::PLACEHOLDER,
    )
    .width();
    let privacy = wrapped(
        &measure,
        shown.privacy,
        Face::Body,
        size::TEXT,
        palette.warn,
        inner,
        glyph + space,
    );
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let fixed =
        head_line + GAP + text_line * privacy.len() as f32 + GAP + GAP + shell::action_height();
    // The text gives way where the window is short, down to its floor.
    let text_box = text_height(screen.height())
        .min(shell::most_content(screen) - fixed)
        .max(8.0 * REM);
    let dialog = shell::open(
        ui,
        id,
        Spec {
            width: WIDTH,
            alert: false,
            fractional: false,
        },
        fixed + text_box,
        palette,
        focus,
    );
    let sheet = &dialog.sheet;
    let painter = dialog.painter.clone();
    let left = dialog.inner.min.x;
    let mut y = dialog.heading(shown.heading, palette);
    dialog.describe(shown.privacy);
    // What the text carries: the glyph on the first line's baseline, an em
    // of the type, a space after it.
    for (index, line) in privacy.iter().enumerate() {
        let x = if index == 0 {
            left + glyph + space
        } else {
            left
        };
        if index == 0 {
            icons::paint(
                sheet,
                Icon::Warning,
                Rect::from_min_size(
                    pos2(left, y + (text_line - glyph) / 2.0),
                    vec2(glyph, glyph),
                ),
                palette.warn,
            );
        }
        line.paint_in_line(&painter, pos2(x, y), text_line);
        y += text_line;
    }
    y += GAP;

    // The text, as it came: unbroken lines in the mono face, scrolled. It
    // takes the keyboard as the dialog opens (`arrive`).
    let area = Rect::from_min_size(pos2(left, y), vec2(inner, text_box));
    let boxed = snapped(sheet, area);
    painter.rect_filled(boxed, CornerRadius::same(TEXT_CORNER), palette.bg_sunken);
    let text_id = id.with("text");
    let region = sheet.interact(area, text_id, Sense::click());
    focus.trap_land(text_id);
    focus.trap_held(sheet, &region, Ring::around(area, f32::from(TEXT_CORNER)));
    // The report's text, read line by line inside it.
    crate::shell::access::Told::new(egui::Role::Document)
        .named(shown.heading)
        .container()
        .keeps_texts()
        .on(sheet, &region);

    let line = (size::TEXT * TEXT_LINE).max(line_height(size::TEXT));
    let lines: Vec<&str> = shown.text.lines().collect();
    #[expect(clippy::cast_precision_loss, reason = "a report of hundreds of lines")]
    let content_height = lines.len() as f32 * line + 2.0 * TEXT_PAD;
    let longest = lines
        .iter()
        .map(|text| Text::new(&painter, text, Face::Mono, size::TEXT, 0.0, palette.ink).width())
        .fold(0.0_f32, f32::max);
    let content_width = longest + 2.0 * TEXT_PAD;
    let viewport = area.shrink(1.0);
    // The bars that show, each taking its strip from the text's box - and
    // the one across can make the one down show, and the other way round.
    let mut down = scroll::scrolls(content_height, viewport.height());
    let across = scroll::scrolls(
        content_width,
        viewport.width() - if down { scroll::ROOM } else { 0.0 },
    );
    down = down || (across && scroll::scrolls(content_height, viewport.height() - scroll::ROOM));
    let text_view = Rect::from_min_max(
        viewport.min,
        pos2(
            viewport.max.x - if down { scroll::ROOM } else { 0.0 },
            viewport.max.y - if across { scroll::ROOM } else { 0.0 },
        ),
    );
    let reach_y = scroll::most(content_height, text_view.height());
    let reach_x = scroll::most(content_width, text_view.width());
    if sheet.rect_contains_pointer(area) {
        let (delta, shift) =
            sheet.input(|input| (input.smooth_scroll_delta, input.modifiers.shift));
        if shift && delta.x == 0.0 {
            scroll.x -= delta.y;
        } else {
            scroll.x -= delta.x;
            scroll.y -= delta.y;
        }
    }
    if region.has_focus() {
        let page = text_view.height() - line;
        sheet.input(|input| {
            for (key, dx, dy) in [
                (Key::ArrowDown, 0.0, line),
                (Key::ArrowUp, 0.0, -line),
                (Key::ArrowRight, 3.0 * line, 0.0),
                (Key::ArrowLeft, -3.0 * line, 0.0),
                (Key::PageDown, 0.0, page),
                (Key::PageUp, 0.0, -page),
            ] {
                if input.key_pressed(key) {
                    scroll.x += dx;
                    scroll.y += dy;
                }
            }
            if input.key_pressed(Key::Home) {
                scroll.y = 0.0;
            }
            if input.key_pressed(Key::End) {
                scroll.y = reach_y;
            }
        });
    }
    scroll.x = scroll.x.clamp(0.0, reach_x);
    scroll.y = scroll.y.clamp(0.0, reach_y);
    let clipped = painter.with_clip_rect(text_view.intersect(painter.clip_rect()));
    let first = ((scroll.y - TEXT_PAD) / line).floor().max(0.0);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a line's index, never below nought"
    )]
    let first = first as usize;
    for (index, text) in lines.iter().enumerate().skip(first) {
        #[expect(clippy::cast_precision_loss, reason = "a report of hundreds of lines")]
        let top = viewport.min.y + TEXT_PAD + index as f32 * line - scroll.y;
        if top > text_view.max.y {
            break;
        }
        Text::new(&clipped, text, Face::Mono, size::TEXT, 0.0, palette.ink).paint_in_line(
            &clipped,
            pos2(viewport.min.x + TEXT_PAD - scroll.x, top),
            line,
        );
    }
    let clip = viewport.intersect(sheet.clip_rect());
    scroll.y = scroll::bar(
        sheet,
        &scroll::Bar {
            id: text_id.with("down"),
            layer: sheet.layer_id(),
            strip: scroll::strip(
                Rect::from_min_max(viewport.min, pos2(viewport.max.x, text_view.max.y)),
                Axis::Down,
            ),
            clip,
            axis: Axis::Down,
            length: text_view.height(),
            most: reach_y,
        },
        scroll.y,
        palette,
    );
    scroll.x = scroll::bar(
        sheet,
        &scroll::Bar {
            id: text_id.with("across"),
            layer: sheet.layer_id(),
            strip: scroll::strip(
                Rect::from_min_max(viewport.min, pos2(text_view.max.x, viewport.max.y)),
                Axis::Across,
            ),
            clip,
            axis: Axis::Across,
            length: text_view.width(),
            most: reach_x,
        },
        scroll.x,
        palette,
    );
    painter.rect_stroke(
        boxed,
        CornerRadius::same(TEXT_CORNER),
        Stroke::new(1.0, palette.line),
        StrokeKind::Inside,
    );
    y += text_box + GAP;

    // The foot, at its right end: the accented save, then the plain close.
    let pressed = dialog.foot(
        y,
        &[
            (
                id.with("save"),
                Action::primary(shown.save).refusing(shown.saving, shown.saving),
            ),
            (id.with("close"), Action::plain(shown.close)),
        ],
        palette,
        focus,
    );
    match pressed {
        Some(0) => Some(Answer::Save),
        Some(_) => Some(Answer::Close),
        None if dialog.let_go(focus) => Some(Answer::Close),
        None => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 62 % of the window, at most 44 root ems and no lower than 8.
    #[test]
    fn the_text_is_most_of_the_window_high_and_never_a_slit() {
        assert!((text_height(760.0) - 471.2).abs() < 0.01);
        assert!((text_height(1500.0) - 704.0).abs() < 0.01);
        assert!((text_height(150.0) - 128.0).abs() < 0.01);
    }
}
