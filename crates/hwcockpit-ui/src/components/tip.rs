// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! An explanation that can be reached with the keyboard.
//!
//! The words a tip hangs off are drawn by whoever draws them - with the
//! dotted line under them that says an explanation is there (`dotted` and
//! `tip_line` in `shell`) - and hand their response here with the sentence;
//! this keeps when the tip is open and draws its panel. One tip at a time,
//! for the whole window ([`Tips`], kept by the frame's state).
//!
//! **When it opens.** After the pointer has rested on the words for 150 ms,
//! at once where another tip closed less than 300 ms
//! before - so reading along a row costs one wait and
//! not six -, and at once when the keyboard comes to the words. Not on the
//! focus a press gives them: a press closes a tip and opens none.
//!
//! **When it closes.** When the pointer has left the words and the panel -
//! the panel may be entered, so a long sentence can be read at the edge of
//! the window without it running away - for a tip the pointer opened; when
//! the words lose the keyboard, for one the keyboard opened; on Escape; on a
//! press; and when the words are no longer drawn.
//!
//! **Where it stands.** Over the words where there is room, under them where
//! there is not, moved along to stay in the window, 6 px off with a barb of
//! 11 by 5 pointing at them, and put on whole pixels. The panel is the
//! window's frame - an edge of `line` round `bg_panel` - with a shadow of
//! its own, and a
//! sentence in it breaks at 300 px.
//!
//! `full`, what an ellipsis swallowed, is [`Tips::show_full`]: the same
//! timing, its panel's words set as the row they came from was - in the
//! mono face at `size::SMALL` - and broken anywhere.
//!
//! `value`, the reading of a graphical mark that has no room for a label -
//! a core's bar, a lane of a band, the throttling point's line - is
//! [`Tips::show_value`]: open at once under the pointer and gone the moment
//! it leaves, the panel not to be entered, no stop for Tab, one line in the
//! mono face at `size::SMALL` with no barb, padded 3 and 7.
//!
//! `title`, the plain caption of a mark - the start duty's caption and the
//! label of what runs now on the curve's plot, the calibration's marks, a
//! curve's name cut short in the list -, is [`Tips::show_title`]: drawn in
//! the window's own panel, without a barb, under the pointer once it has
//! rested there for half a second, and gone as soon as it leaves or
//! presses; never for the keyboard.
//!
//! Not here: the description a screen reader is told, with the window's
//! accessibility tree.

use egui::{
    Color32, Id, Key, Order, Pos2, Rect, Response, Shape, Stroke, StrokeKind, Ui, pos2, vec2,
};

use crate::look::{self, Palette, size};
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::shell::{radius, shadow};

/// How long the pointer rests before a tip opens, in seconds.
const DELAY: f64 = 0.15;

/// How long after one tip closed the next opens at once.
const SKIP: f64 = 0.3;

/// How long the pointer rests before a `title` opens, and how far under the
/// pointer its panel stands - below the arrow the pointer is drawn as.
const TITLE_DELAY: f64 = 0.5;
const TITLE_BELOW: f32 = 20.0;

/// The gap between the words and the panel, and the barb's
/// size, which is added to the gap; the barb keeps 9 px from the panel's corners.
const OFFSET: f32 = 6.0;
const BARB_WIDTH: f32 = 11.0;
const BARB_HEIGHT: f32 = 5.0;
const BARB_PADDING: f32 = 9.0;

/// The widest a sentence's panel is, the border and the padding inside it.
const MAX_WIDTH: f32 = 300.0;

/// The panel's padding - 5 px above, 9 px beside, 6 px below - and its
/// edge.
const PAD_TOP: f32 = 5.0;
const PAD_SIDE: f32 = 9.0;
const PAD_BOTTOM: f32 = look::SPACE[2];
const EDGE: f32 = 1.0;

/// A reading's panel's padding.
const VALUE_PAD_TOP: f32 = 3.0;
const VALUE_PAD_SIDE: f32 = 7.0;

/// The panel's own shadow, not `shadow_pop`: its second layer's
/// geometry differs from the shared shadow's, so only its colours turn with
/// the theme.
const SHADOW_DARK: [look::Shadow; 2] = [
    look::Shadow {
        x: 0,
        y: 1,
        blur: 2,
        spread: 0,
        colour: [0, 0, 0, 128],
    },
    look::Shadow {
        x: 0,
        y: 12,
        blur: 28,
        spread: -18,
        colour: [0, 0, 0, 230],
    },
];
const SHADOW_LIGHT: [look::Shadow; 2] = [
    look::Shadow {
        x: 0,
        y: 1,
        blur: 2,
        spread: 0,
        colour: [16, 24, 32, 20],
    },
    look::Shadow {
        x: 0,
        y: 12,
        blur: 28,
        spread: -18,
        colour: [16, 24, 32, 89],
    },
];

/// Which side of the words a tip prefers; it moves if there is no room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    Top,
    Right,
    /// Under the words where there is room, over them where there is not
    /// (`side="bottom"`).
    Bottom,
}

/// Where a panel came to stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Placed {
    Above,
    Below,
    Right,
}

/// What opened the tip that is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum By {
    Pointer,
    Keyboard,
}

/// The window's one tip at a time, kept from frame to frame.
#[derive(Debug, Default)]
pub(crate) struct Tips {
    /// The words whose tip is open, and what opened it.
    open: Option<(Id, By)>,
    /// The words the pointer rests on, and since when.
    resting: Option<(Id, f64)>,
    /// When the last tip closed.
    closed_at: Option<f64>,
    /// The panel drawn last, for a pointer that has gone into it.
    panel: Option<(Id, Rect)>,
    /// Words pressed or closed with Escape, which open nothing until the
    /// pointer and the keyboard have left them.
    quiet: Option<Id>,
    /// Whether the open tip's words were drawn this frame.
    seen: bool,
    /// Where the pointer stood as the open `title` opened.
    title_at: Option<Pos2>,
    /// The words the keyboard was on when they were last drawn: the frame
    /// moves the keyboard after the words of the frame are drawn
    /// (`Focus::end`), so egui's `gained_focus` is over before they see it,
    /// and the words that have it now and did not then are where it came.
    keyboard_on: Option<Id>,
}

impl Tips {
    /// Before the frame's words are drawn.
    pub(crate) fn begin(&mut self) {
        self.seen = false;
    }

    /// After them: a tip whose words were not drawn this frame closes.
    pub(crate) fn end(&mut self, ui: &Ui) {
        if self.open.is_some() && !self.seen {
            self.close(ui.input(|input| input.time));
        }
    }

    fn close(&mut self, now: f64) {
        if self.open.take().is_some() {
            self.closed_at = Some(now);
        }
        self.panel = None;
    }

    /// Whether the tip of these words is open.
    pub(crate) fn is_open(&self, id: Id) -> bool {
        self.open.is_some_and(|(open, _)| open == id)
    }

    /// The words of `response`, with what their tip says - nothing where
    /// there is nothing to say, which closes a tip that was open (`says`,
    /// `idle`) - on the side it prefers. `keyboard` is whether the last thing
    /// done was a key (`Focus::visible`), which is what tells a focus the
    /// keyboard brought from one a press gave.
    pub(crate) fn show(
        &mut self,
        ui: &Ui,
        response: &Response,
        says: Option<&str>,
        side: Side,
        palette: &Palette,
        keyboard: bool,
    ) {
        self.show_kind(ui, response, says, side, palette, keyboard, false, None);
    }

    /// The words of `response` cut short by an ellipsis, with the whole of
    /// them in the tip - nothing where nothing was cut (`full`, `idle`).
    pub(crate) fn show_full(
        &mut self,
        ui: &Ui,
        response: &Response,
        says: Option<&str>,
        palette: &Palette,
        keyboard: bool,
    ) {
        self.show_kind(ui, response, says, Side::Top, palette, keyboard, true, None);
    }

    /// The words of `response` inside a grid that keeps the keyboard to
    /// itself and walks it with the arrows (the sensors' tree): `here` is
    /// whether the grid's keyboard is on them, which opens their tip as the
    /// keyboard coming to them does.
    pub(crate) fn show_here(
        &mut self,
        ui: &Ui,
        response: &Response,
        says: Option<&str>,
        palette: &Palette,
        here: bool,
    ) {
        self.show_kind(
            ui,
            response,
            says,
            Side::Top,
            palette,
            true,
            false,
            Some(here),
        );
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "the two kinds' arguments, and which kind"
    )]
    fn show_kind(
        &mut self,
        ui: &Ui,
        response: &Response,
        says: Option<&str>,
        side: Side,
        palette: &Palette,
        keyboard: bool,
        full: bool,
        here: Option<bool>,
    ) {
        let id = response.id;
        let (now, pointer, pressed, escape) = ui.input(|input| {
            (
                input.time,
                input.pointer.hover_pos(),
                input.pointer.any_pressed(),
                input.key_pressed(Key::Escape),
            )
        });
        let open = self.is_open(id);
        if open {
            self.seen = true;
        }
        // Words inside a grid that keeps the keyboard to itself are told
        // whether its keyboard is on them, as a cell's roving focus is.
        let focused = here.unwrap_or_else(|| response.has_focus());
        let keyboard = keyboard || here.is_some();
        let came = focused && self.keyboard_on != Some(id);
        if focused {
            self.keyboard_on = Some(id);
        } else if self.keyboard_on == Some(id) {
            self.keyboard_on = None;
        }
        let Some(says) = says.filter(|says| !says.is_empty()) else {
            if open {
                self.close(now);
            }
            return;
        };
        let hovered = response.hovered();
        let in_panel = self
            .panel
            .is_some_and(|(of, panel)| of == id && pointer.is_some_and(|at| panel.contains(at)));
        if self.quiet == Some(id) && !hovered && !focused {
            self.quiet = None;
        }
        if (hovered && pressed) || (open && escape) {
            self.quiet = Some(id);
            if open {
                self.close(now);
            }
            return;
        }
        if self.quiet == Some(id) {
            return;
        }
        if open {
            let by = self.open.map_or(By::Pointer, |(_, by)| by);
            let holds = match by {
                By::Pointer => hovered || in_panel || (focused && keyboard),
                By::Keyboard => focused || hovered || in_panel,
            };
            if !holds {
                self.close(now);
                return;
            }
        } else if focused && keyboard && (came || response.gained_focus()) {
            self.open = Some((id, By::Keyboard));
        } else if hovered {
            let since = match self.resting {
                Some((resting, since)) if resting == id => since,
                _ => {
                    self.resting = Some((id, now));
                    now
                }
            };
            let skip = self.closed_at.is_some_and(|closed| now - closed < SKIP);
            if skip || now - since >= DELAY {
                self.open = Some((id, By::Pointer));
            } else {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(
                        DELAY - (now - since),
                    ));
            }
        }
        if !hovered && self.resting.is_some_and(|(resting, _)| resting == id) {
            self.resting = None;
        }
        if self.is_open(id) {
            self.seen = true;
            let panel = paint(ui, response.rect, says, side, palette, full);
            self.panel = Some((id, panel));
        }
    }
}

impl Tips {
    /// The reading of the mark under `response` (`kind="value"`): open while
    /// the pointer is on the mark and not a moment longer, and never for the
    /// keyboard - the mark is no stop.
    pub(crate) fn show_value(
        &mut self,
        ui: &Ui,
        response: &Response,
        says: &str,
        palette: &Palette,
    ) {
        let id = response.id;
        let now = ui.input(|input| input.time);
        let open = self.is_open(id);
        if response.hovered() && !says.is_empty() {
            if !open {
                self.close(now);
                self.open = Some((id, By::Pointer));
            }
            self.seen = true;
            let panel = paint_value(ui, response.rect, says, palette);
            self.panel = Some((id, panel));
        } else if open {
            self.close(now);
        }
    }
}

impl Tips {
    /// What the `title` of the thing under `response` says (`<title>`,
    /// `title`): open once the pointer has rested on it for
    /// [`TITLE_DELAY`], under the pointer, and closed when it leaves or
    /// presses; nothing where there is nothing to say.
    pub(crate) fn show_title(
        &mut self,
        ui: &Ui,
        response: &Response,
        says: Option<&str>,
        palette: &Palette,
    ) {
        let id = response.id;
        let (now, pointer, pressed) = ui.input(|input| {
            (
                input.time,
                input.pointer.hover_pos(),
                input.pointer.any_pressed(),
            )
        });
        let open = self.is_open(id);
        let says = says.filter(|says| !says.is_empty());
        let (Some(says), true, Some(at)) = (says, response.hovered(), pointer) else {
            if open {
                self.close(now);
            }
            if self.resting.is_some_and(|(resting, _)| resting == id) {
                self.resting = None;
            }
            if self.quiet == Some(id) {
                self.quiet = None;
            }
            return;
        };
        if pressed || self.quiet == Some(id) {
            self.quiet = Some(id);
            if open {
                self.close(now);
            }
            return;
        }
        if !open {
            let since = match self.resting {
                Some((resting, since)) if resting == id => since,
                _ => {
                    self.resting = Some((id, now));
                    now
                }
            };
            if now - since < TITLE_DELAY {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(
                        TITLE_DELAY - (now - since),
                    ));
                return;
            }
            self.close(now);
            self.open = Some((id, By::Pointer));
            // Where the pointer stood as it opened: a system tooltip does
            // not follow the pointer about.
            self.title_at = Some(at);
        }
        self.seen = true;
        let at = self.title_at.unwrap_or(at);
        let panel = paint_title(ui, at, says, palette);
        self.panel = Some((id, panel));
    }
}

/// The panel of a `title`: the hint's panel without a barb, its left edge
/// at the pointer and its top under it, moved to stay in the window - over
/// the pointer where there is no room under it.
fn paint_title(ui: &Ui, at: Pos2, says: &str, palette: &Palette) -> Rect {
    let screen = ui.ctx().content_rect();
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        Order::Tooltip,
        Id::NULL.with("hwcockpit tip"),
    ));
    let room = MAX_WIDTH - 2.0 * (PAD_SIDE + EDGE);
    let lines = wrapped(
        &painter,
        says,
        Face::Body,
        size::TEXT,
        palette.ink,
        room,
        0.0,
    );
    let widest = lines.iter().map(Text::width).fold(0.0, f32::max);
    let inner = if lines.len() > 1 {
        room
    } else {
        widest.min(room)
    };
    let line = line_height(size::TEXT);
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let height = PAD_TOP + PAD_BOTTOM + 2.0 * EDGE + line * lines.len() as f32;
    let width = inner + 2.0 * (PAD_SIDE + EDGE);
    let x =
        at.x.clamp(screen.min.x, (screen.max.x - width).max(screen.min.x));
    let below = at.y + TITLE_BELOW;
    let y = if below + height <= screen.max.y {
        below
    } else {
        (at.y - OFFSET - height).max(screen.min.y)
    };
    let panel = Rect::from_min_size(pos2(x.round(), y.round()), vec2(width, height));
    // No shadow in a contrast theme, which draws in Windows' colours alone.
    let theme = if palette.forced.is_some() {
        &palette.shadow_pop
    } else if palette.is_dark() {
        &SHADOW_DARK
    } else {
        &SHADOW_LIGHT
    };
    shadow(&painter, panel, look::RADIUS, theme);
    painter.rect_filled(panel, radius(look::RADIUS), palette.bg_panel);
    painter.rect_stroke(
        panel,
        radius(look::RADIUS),
        Stroke::new(EDGE, palette.line),
        StrokeKind::Inside,
    );
    let mut top = panel.min.y + EDGE + PAD_TOP;
    for text in &lines {
        text.paint_in_line(&painter, pos2(panel.min.x + EDGE + PAD_SIDE, top), line);
        top += line;
    }
    panel
}

/// The panel of a reading: one line, no barb, over the mark where there is
/// room and under it where there is not, kept in the window.
fn paint_value(ui: &Ui, trigger: Rect, says: &str, palette: &Palette) -> Rect {
    let screen = ui.ctx().content_rect();
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        Order::Tooltip,
        Id::NULL.with("hwcockpit tip"),
    ));
    let text = Text::new(&painter, says, Face::Mono, size::SMALL, 0.0, palette.ink);
    let line = line_height(size::SMALL);
    let width = text.width() + 2.0 * (VALUE_PAD_SIDE + EDGE);
    let height = line + 2.0 * (VALUE_PAD_TOP + EDGE);
    let x = (trigger.center().x - width / 2.0)
        .clamp(screen.min.x, (screen.max.x - width).max(screen.min.x));
    let above = trigger.min.y - OFFSET - height;
    let y = if above >= screen.min.y || trigger.max.y + OFFSET + height > screen.max.y {
        above
    } else {
        trigger.max.y + OFFSET
    };
    let panel = Rect::from_min_size(pos2(x.round(), y.round()), vec2(width, height));
    // No shadow in a contrast theme, which draws in Windows' colours alone.
    let theme = if palette.forced.is_some() {
        &palette.shadow_pop
    } else if palette.is_dark() {
        &SHADOW_DARK
    } else {
        &SHADOW_LIGHT
    };
    shadow(&painter, panel, look::RADIUS, theme);
    painter.rect_filled(panel, radius(look::RADIUS), palette.bg_panel);
    painter.rect_stroke(
        panel,
        radius(look::RADIUS),
        Stroke::new(EDGE, palette.line),
        StrokeKind::Inside,
    );
    text.paint_in_line(
        &painter,
        pos2(
            panel.min.x + EDGE + VALUE_PAD_SIDE,
            panel.min.y + EDGE + VALUE_PAD_TOP,
        ),
        line,
    );
    panel
}

/// Draws the panel for words at `trigger`, and says where it stands.
#[expect(
    clippy::too_many_lines,
    reason = "the panel's lines, its place and its barb, in the order they are drawn"
)]
fn paint(ui: &Ui, trigger: Rect, says: &str, side: Side, palette: &Palette, full: bool) -> Rect {
    let screen = ui.ctx().content_rect();
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        Order::Tooltip,
        Id::NULL.with("hwcockpit tip"),
    ));
    let room = MAX_WIDTH - 2.0 * (PAD_SIDE + EDGE);
    let (lines, type_size) = if full {
        (anywhere(&painter, says, palette.ink, room), size::SMALL)
    } else {
        (
            wrapped(
                &painter,
                says,
                Face::Body,
                size::TEXT,
                palette.ink,
                room,
                0.0,
            ),
            size::TEXT,
        )
    };
    let widest = lines.iter().map(Text::width).fold(0.0, f32::max);
    // As wide as its words where they fit on a line, as wide as it may be
    // where they break (shrink to fit).
    let inner = if lines.len() > 1 {
        room
    } else {
        widest.min(room)
    };
    let line = line_height(type_size);
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let height = PAD_TOP + PAD_BOTTOM + 2.0 * EDGE + line * lines.len() as f32;
    let width = inner + 2.0 * (PAD_SIDE + EDGE);
    let gap = OFFSET + BARB_HEIGHT;

    // The side first, flipped where the window has no room for it, then
    // moved along to stay in the window.
    let along_x = || {
        (trigger.center().x - width / 2.0)
            .clamp(screen.min.x, (screen.max.x - width).max(screen.min.x))
    };
    let (placed, at) = match side {
        Side::Top => {
            let above = trigger.min.y - gap - height;
            if above >= screen.min.y || trigger.max.y + gap + height > screen.max.y {
                (Placed::Above, pos2(along_x(), above))
            } else {
                (Placed::Below, pos2(along_x(), trigger.max.y + gap))
            }
        }
        Side::Right => {
            let y = (trigger.center().y - height / 2.0)
                .clamp(screen.min.y, (screen.max.y - height).max(screen.min.y));
            (Placed::Right, pos2(trigger.max.x + gap, y))
        }
        Side::Bottom => {
            let below = trigger.max.y + gap;
            let above = trigger.min.y - gap - height;
            if below + height <= screen.max.y || above < screen.min.y {
                (Placed::Below, pos2(along_x(), below))
            } else {
                (Placed::Above, pos2(along_x(), above))
            }
        }
    };
    let panel = Rect::from_min_size(pos2(at.x.round(), at.y.round()), vec2(width, height));

    // No shadow in a contrast theme, which draws in Windows' colours alone.
    let theme = if palette.forced.is_some() {
        &palette.shadow_pop
    } else if palette.is_dark() {
        &SHADOW_DARK
    } else {
        &SHADOW_LIGHT
    };
    shadow(&painter, panel, look::RADIUS, theme);
    painter.rect_filled(panel, radius(look::RADIUS), palette.bg_panel);
    painter.rect_stroke(
        panel,
        radius(look::RADIUS),
        Stroke::new(EDGE, palette.line),
        StrokeKind::Inside,
    );
    let left = panel.min.x + EDGE + PAD_SIDE;
    let mut top = panel.min.y + EDGE + PAD_TOP;
    for text in &lines {
        text.paint_in_line(&painter, pos2(left, top), line);
        top += line;
    }

    // The barb, in the panel's own colour, over the pixel of edge it covers.
    let barb: [Pos2; 3] = match placed {
        Placed::Above => {
            let x = barb_along(trigger.center().x, panel.min.x, panel.max.x);
            let y = panel.max.y - EDGE;
            [
                pos2(x - BARB_WIDTH / 2.0, y),
                pos2(x + BARB_WIDTH / 2.0, y),
                pos2(x, y + BARB_HEIGHT),
            ]
        }
        Placed::Below => {
            let x = barb_along(trigger.center().x, panel.min.x, panel.max.x);
            let y = panel.min.y + EDGE;
            [
                pos2(x + BARB_WIDTH / 2.0, y),
                pos2(x - BARB_WIDTH / 2.0, y),
                pos2(x, y - BARB_HEIGHT),
            ]
        }
        Placed::Right => {
            let y = barb_along(trigger.center().y, panel.min.y, panel.max.y);
            let x = panel.min.x + EDGE;
            [
                pos2(x, y - BARB_WIDTH / 2.0),
                pos2(x, y + BARB_WIDTH / 2.0),
                pos2(x - BARB_HEIGHT, y),
            ]
        }
    };
    painter.add(Shape::convex_polygon(
        barb.to_vec(),
        palette.bg_panel,
        Stroke::new(0.0, Color32::TRANSPARENT),
    ));
    panel
}

/// A name broken anywhere, letter by letter, where a word is longer than
/// its line: in the mono face at `size::SMALL`.
fn anywhere(painter: &egui::Painter, says: &str, ink: Color32, room: f32) -> Vec<Text> {
    let measure = |line: &str| Text::new(painter, line, Face::Mono, size::SMALL, 0.0, ink);
    let mut lines = Vec::new();
    let mut line = String::new();
    for letter in says.chars() {
        let candidate = format!("{line}{letter}");
        if line.is_empty() || measure(&candidate).width() <= room + 0.01 {
            line = candidate;
        } else {
            lines.push(measure(&line));
            line = letter.to_string();
        }
    }
    lines.push(measure(&line));
    lines
}

/// Where along the panel's edge the barb points: at the words' middle, kept
/// [`BARB_PADDING`] from the corners.
fn barb_along(centre: f32, from: f32, to: f32) -> f32 {
    let least = from + BARB_PADDING + BARB_WIDTH / 2.0;
    let most = to - BARB_PADDING - BARB_WIDTH / 2.0;
    if least > most {
        f32::midpoint(from, to)
    } else {
        centre.clamp(least, most)
    }
}

#[cfg(test)]
mod tests {
    use egui::{Context, Event, Modifiers, PointerButton, RawInput, Sense};

    use super::*;

    /// One frame with the pointer at `at`, the words at 100, 100, and their
    /// tip; says whether it is open afterwards.
    fn frame(
        ctx: &Context,
        tips: &mut Tips,
        time: f64,
        events: Vec<Event>,
        says: Option<&str>,
    ) -> bool {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
            time: Some(time),
            events,
            ..RawInput::default()
        };
        let mut open = false;
        let mut output = ctx.run_ui(input, |ui| {
            tips.begin();
            let rect = Rect::from_min_size(pos2(100.0, 100.0), vec2(60.0, 18.0));
            let response = ui.interact(rect, ui.scope_id().with("words"), Sense::click());
            tips.show(ui, &response, says, Side::Top, &look::DARK, false);
            open = tips.is_open(response.id);
            tips.end(ui);
        });
        output.textures_delta.clear();
        open
    }

    fn moved(x: f32, y: f32) -> Vec<Event> {
        vec![Event::PointerMoved(pos2(x, y))]
    }

    #[test]
    fn a_tip_opens_after_the_pointer_rested_and_closes_when_it_left() {
        let ctx = Context::default();
        let mut tips = Tips::default();
        // The words are found under the pointer from the second frame on,
        // and the tip waits 150 ms from there.
        assert!(!frame(
            &ctx,
            &mut tips,
            0.0,
            moved(120.0, 105.0),
            Some("Satz")
        ));
        assert!(!frame(&ctx, &mut tips, 0.1, Vec::new(), Some("Satz")));
        assert!(!frame(&ctx, &mut tips, 0.2, Vec::new(), Some("Satz")));
        assert!(frame(&ctx, &mut tips, 0.3, Vec::new(), Some("Satz")));
        // Into the panel, over the words: it stays.
        assert!(frame(
            &ctx,
            &mut tips,
            0.4,
            moved(130.0, 80.0),
            Some("Satz")
        ));
        assert!(!frame(
            &ctx,
            &mut tips,
            0.5,
            moved(500.0, 500.0),
            Some("Satz")
        ));
        // Back within the grace of 300 ms: open as soon as it is found.
        frame(&ctx, &mut tips, 0.6, moved(120.0, 105.0), Some("Satz"));
        assert!(frame(&ctx, &mut tips, 0.7, Vec::new(), Some("Satz")));
    }

    #[test]
    fn nothing_to_say_opens_nothing_and_escape_and_a_press_close() {
        let ctx = Context::default();
        let mut tips = Tips::default();
        frame(&ctx, &mut tips, 0.0, moved(120.0, 105.0), None);
        assert!(!frame(&ctx, &mut tips, 1.0, Vec::new(), None));
        assert!(!frame(&ctx, &mut tips, 2.0, Vec::new(), Some("Satz")));
        assert!(frame(&ctx, &mut tips, 2.2, Vec::new(), Some("Satz")));
        let escape = vec![Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }];
        assert!(!frame(&ctx, &mut tips, 2.3, escape, Some("Satz")));
        assert!(
            !frame(&ctx, &mut tips, 3.0, Vec::new(), Some("Satz")),
            "quiet until left"
        );
        frame(&ctx, &mut tips, 3.1, moved(500.0, 500.0), Some("Satz"));
        frame(&ctx, &mut tips, 3.2, moved(120.0, 105.0), Some("Satz"));
        frame(&ctx, &mut tips, 3.3, Vec::new(), Some("Satz"));
        assert!(frame(&ctx, &mut tips, 3.5, Vec::new(), Some("Satz")));
        let press = vec![Event::PointerButton {
            pos: pos2(120.0, 105.0),
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }];
        assert!(!frame(&ctx, &mut tips, 3.6, press, Some("Satz")));
    }

    /// One frame of a `title` on a mark at 100, 100 with the pointer moved
    /// by `events`; says whether it is open afterwards.
    fn title(ctx: &Context, tips: &mut Tips, time: f64, events: Vec<Event>) -> bool {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))),
            time: Some(time),
            events,
            ..RawInput::default()
        };
        let mut open = false;
        let mut output = ctx.run_ui(input, |ui| {
            tips.begin();
            let rect = Rect::from_min_size(pos2(100.0, 100.0), vec2(60.0, 18.0));
            let response = ui.interact(rect, ui.scope_id().with("mark"), Sense::hover());
            tips.show_title(ui, &response, Some("40 % · 900 rpm"), &look::DARK);
            open = tips.is_open(response.id);
            tips.end(ui);
        });
        output.textures_delta.clear();
        open
    }

    /// A `title` opens after the pointer rested half a second, and goes as
    /// soon as it leaves.
    #[test]
    fn a_title_opens_after_half_a_second_and_goes_with_the_pointer() {
        let ctx = Context::default();
        let mut tips = Tips::default();
        assert!(!title(&ctx, &mut tips, 0.0, moved(120.0, 105.0)));
        assert!(!title(&ctx, &mut tips, 0.1, Vec::new()));
        assert!(!title(&ctx, &mut tips, 0.4, Vec::new()));
        assert!(title(&ctx, &mut tips, 0.7, Vec::new()));
        assert!(!title(&ctx, &mut tips, 0.8, moved(500.0, 500.0)));
    }

    #[test]
    fn the_barb_keeps_its_padding_from_the_corners() {
        assert!((barb_along(150.0, 100.0, 400.0) - 150.0).abs() < 1e-6);
        assert!((barb_along(90.0, 100.0, 400.0) - 114.5).abs() < 1e-6);
        assert!((barb_along(500.0, 100.0, 400.0) - 385.5).abs() < 1e-6);
    }
}
