// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A menu behind a button (ADR-0051), as the tabs of the curve editor and
//! its list of curves draw it: its frame, its groups, its rules, its entries
//! and why an entry cannot be used.
//!
//! **The frame**: under its button, 4 px away, lined up with the button's
//! start or its end ([`Align`]), flipped above where the window has no room
//! under it and moved along to stay in the window, on whole pixels; as wide
//! as the caller says, at most the window less 32 px; padded 4 px inside an
//! edge of `line` with the window's corner, on `bg_panel` with
//! `shadow_pop`, its parts 2 px apart. Where it has a most height it
//! scrolls under the wheel and cuts what stands beyond its edge - and the
//! rule between its parts is shrunk to nothing then (measured 0 px high in
//! the list's "+"). Where it is taller than that, it shows the window's
//! scroll bar inside its edge at the right (`shell/scroll.rs`): its entries
//! are laid out narrower by what the padding leaves the bar short of, and
//! the thumb drags and the track pages as in every box.
//!
//! **An entry**: 5 px above and below, 8 px beside, its word at
//! `size::TEXT` and under it, 1 px apart, a second line at `size::NOTE` in
//! the faintest ink - what a template does, or why the entry cannot be used
//! now. One that cannot is not switched off (ADR-0051): it is reached by the
//! arrow keys, drawn in the faintest ink, and choosing it keeps the menu
//! open and does nothing. The entry under the pointer or the keys is on
//! `bg_row_hot` with the corner of 4, and ringed where the keys led there.
//! A group's heading stands in the small semibold faint type, 4 px over it
//! and 8 px in.
//!
//! **The keyboard**: Enter, Space and the down arrow on the
//! button open it with its first entry highlighted, a press opens it with
//! none; the arrows go round the entries, Home and End to the first and the
//! last, a letter to the next entry whose word begins with what was typed
//! within a second; Enter and Space choose; Escape closes it and leaves the
//! keyboard on the button, Tab closes it and goes on from the button. A
//! press beside it closes it as well. The button keeps the keyboard while
//! the menu stands, so its ring goes to the entry highlighted while the
//! menu stands ([`trigger_ring`]).

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{
    CursorIcon, Id, Key, Order, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

use crate::look::{self, Palette, size};
use crate::shell::access::Told;
use crate::shell::focus::{Focus, Ring};
use crate::shell::scroll;
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::shell::{layer, radius, shadow};

/// How far the menu stands from its button.
const OFFSET: f32 = 4.0;

/// How far the menu keeps from the window's sides.
const MARGIN: f32 = 16.0;

/// The frame's padding (4 px), its edge, and the gap between its parts
/// (2 px).
const PAD: f32 = look::SPACE[1];
const EDGE: f32 = 1.0;
const GAP: f32 = look::SPACE[0];

/// An entry's padding (5 px above and below, 8 px beside), the gap between
/// its two lines
/// (1 px) and its corner.
const ITEM_Y: f32 = 5.0;
const ITEM_X: f32 = look::SPACE[3];
const ITEM_GAP: f32 = 1.0;
const ITEM_CORNER: f32 = 4.0;

/// A heading's padding above it (4 px; 8 px beside it, as an entry's), and
/// the rule's margin above and below (2 px).
const HEADING_TOP: f32 = look::SPACE[1];
const RULE_MARGIN: f32 = look::SPACE[0];

/// How large the tick of the entry chosen is.
const TICK: f32 = 14.0;

/// How long a run of typed letters is one word.
const TYPEAHEAD_S: f64 = 1.0;

/// Which end of its button a menu lines up with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Align {
    Start,
    End,
}

/// One part of a menu.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Part {
    /// A group's heading.
    Heading(String),
    /// An entry: its word, the line under it, and whether it cannot be used
    /// now - then the line says why. One of a choice says whether it is the
    /// one chosen (`checked`): ticked at its far end, and told as a radio
    /// item of the menu; any other entry carries none.
    Entry {
        label: String,
        note: Option<String>,
        refused: bool,
        checked: Option<bool>,
    },
    /// The line between two parts (`DropdownMenu.Separator`).
    Rule,
    /// The start of a group whose parts stand without the menu's gap
    /// between them (`DropdownMenu.Group`, a block inside the column); the
    /// next `Close` ends it.
    Group,
    Close,
}

impl Part {
    /// An entry that can be used, with an optional line under it.
    pub(crate) fn entry(label: &str, note: Option<String>) -> Self {
        Self::Entry {
            label: label.to_owned(),
            note,
            refused: false,
            checked: None,
        }
    }

    /// One entry of a choice, ticked where it is the one chosen (ADR-0293:
    /// the spans of a chart).
    pub(crate) fn choice(label: &str, chosen: bool) -> Self {
        Self::Entry {
            label: label.to_owned(),
            note: None,
            refused: false,
            checked: Some(chosen),
        }
    }

    /// An entry that can be used now, or cannot and says why.
    pub(crate) fn refusable(label: &str, reason: Option<&str>) -> Self {
        Self::Entry {
            label: label.to_owned(),
            note: reason.map(str::to_owned),
            refused: reason.is_some(),
            checked: None,
        }
    }
}

/// How a menu stands: its width (at most the window less 32 px), the
/// end of its button it lines up with, and its most height where it has
/// one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Spec {
    pub(crate) width: f32,
    pub(crate) align: Align,
    pub(crate) most: Option<f32>,
}

/// What a menu keeps while it stands.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Menu {
    /// The entry highlighted, by its place among the entries.
    pub(crate) highlighted: Option<usize>,
    /// How far its content is scrolled.
    scrolled: f32,
    /// The letters typed, and when the last was.
    typed: String,
    typed_at: f64,
}

impl Menu {
    /// A menu opened by a press: nothing highlighted.
    pub(crate) fn pressed() -> Self {
        Self::default()
    }

    /// A menu opened by the keys: its first entry highlighted.
    pub(crate) fn keyed() -> Self {
        Self {
            highlighted: Some(0),
            ..Self::default()
        }
    }

    /// The arrow keys, Home and End over `count` entries: round from the last
    /// to the first; from nothing, the first or the last.
    pub(crate) fn step(&mut self, key: Key, count: usize) {
        if count == 0 {
            return;
        }
        let last = count - 1;
        self.highlighted = Some(match (key, self.highlighted) {
            (Key::ArrowDown, Some(at)) => (at + 1) % count,
            (Key::ArrowUp, Some(at)) => (at + last) % count,
            (Key::Home | Key::PageUp | Key::ArrowDown, _) => 0,
            (Key::End | Key::PageDown | Key::ArrowUp, _) => last,
            (_, Some(at)) => at,
            (_, None) => return,
        });
    }

    /// A letter typed: the next entry whose word
    /// begins with what was typed in the last second, from the one after the
    /// highlighted for a first letter and from the highlighted for more.
    pub(crate) fn typed(&mut self, letter: &str, labels: &[&str], now: f64) {
        if now - self.typed_at > TYPEAHEAD_S {
            self.typed.clear();
        }
        self.typed_at = now;
        self.typed.push_str(&letter.to_lowercase());
        let count = labels.len();
        if count == 0 {
            return;
        }
        let from = match self.highlighted {
            Some(at) if self.typed.chars().count() > 1 => at,
            Some(at) => at + 1,
            None => 0,
        };
        let found = (0..count)
            .map(|step| (from + step) % count)
            .find(|at| labels[*at].to_lowercase().starts_with(&self.typed));
        if let Some(found) = found {
            self.highlighted = Some(found);
        }
    }
}

/// How a press or a key on a menu's button opened its menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Opening {
    /// A press on the button: open, or closed again where it stood.
    Pressed,
    /// Enter, Space or the down arrow on the button while it is shut.
    Keyed,
}

/// Whether the button `response` opened or closed its menu this frame: it
/// toggles on the press itself, and opens on the keys only while
/// it is shut - while it stands, Enter and Space are the entry's.
pub(crate) fn opening(ui: &Ui, response: &Response, open: bool) -> Option<Opening> {
    let pressed = response.is_pointer_button_down_on()
        && ui.input(|input| input.pointer.button_pressed(egui::PointerButton::Primary));
    if pressed {
        return Some(Opening::Pressed);
    }
    let keyed = !open
        && response.has_focus()
        && ui.input(|input| {
            input.key_pressed(Key::Enter)
                || input.key_pressed(Key::Space)
                || input.key_pressed(Key::ArrowDown)
        });
    keyed.then_some(Opening::Keyed)
}

/// The ring a menu's button gets: none while its menu stands, as the
/// keyboard is on the entry then.
pub(crate) fn trigger_ring(open: bool, ring: Ring) -> Ring {
    if open { Ring::own() } else { ring }
}

/// Where a menu of `size` stands for a button at `button` in a window
/// `screen`: under it, [`OFFSET`] away, lined up as `align` says, flipped
/// and shifted, rounded to whole device pixels.
pub(crate) fn placed(screen: Rect, button: Rect, size: egui::Vec2, align: Align) -> Rect {
    let below = button.max.y + OFFSET;
    let above = button.min.y - OFFSET - size.y;
    let top = if below + size.y <= screen.max.y || above < screen.min.y {
        below
    } else {
        above
    };
    let left = match align {
        Align::Start => button.min.x,
        Align::End => button.max.x - size.x,
    }
    .clamp(screen.min.x, (screen.max.x - size.x).max(screen.min.x));
    Rect::from_min_size(pos2(left.round(), top.round()), size)
}

/// One part laid out: its box from the content's top, and its lines.
struct Laid {
    top: f32,
    height: f32,
    lines: Vec<Text>,
    notes: Vec<Text>,
}

/// What came of a frame of a menu.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Shown {
    /// The entry chosen, by its place among the entries; never one that
    /// cannot be used.
    pub(crate) chosen: Option<usize>,
    /// The menu closed this frame - chosen, Escape, Tab or a press beside.
    pub(crate) closed: bool,
}

/// Draws the menu of the button at `button`, whose response is `trigger`,
/// over the window; does what the keys and the pointer ask of it.
#[expect(
    clippy::too_many_lines,
    clippy::too_many_arguments,
    reason = "the frame, its parts, the keys and the pointer in one, as the menu is one"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    button: Rect,
    trigger: &Response,
    parts: &[Part],
    spec: Spec,
    menu: &mut Menu,
    palette: &Palette,
    focus: &mut Focus,
) -> Shown {
    let screen = ui.ctx().content_rect();
    let width = spec.width.min(screen.width() - 2.0 * MARGIN);
    let inner = width - 2.0 * (PAD + EDGE);
    let text_width = inner - 2.0 * ITEM_X;
    let measure = ui.painter().clone();
    let line = line_height(size::TEXT);
    let note_line = line_height(size::NOTE);
    let heading_line = line_height(size::SMALL);

    // The parts laid out from the content's top, inside the padding, their
    // words broken at `text_width`; and how tall they come out.
    let shrunk = spec.most.is_some();
    let lay_out = |text_width: f32| {
        let mut laid: Vec<Option<Laid>> = Vec::with_capacity(parts.len());
        let mut y = 0.0;
        let mut first = true;
        let mut grouped = false;
        for part in parts {
            // The menu's gap between its parts; a group's parts stand one
            // block after another inside it.
            let gap = |y: &mut f32, first: &mut bool| {
                if !*first {
                    *y += GAP;
                }
                *first = false;
            };
            match part {
                Part::Group => {
                    gap(&mut y, &mut first);
                    grouped = true;
                    laid.push(None);
                }
                Part::Close => {
                    grouped = false;
                    laid.push(None);
                }
                Part::Heading(words) => {
                    if !grouped {
                        gap(&mut y, &mut first);
                    }
                    let lines = vec![Text::new(
                        &measure,
                        words,
                        Face::Semibold,
                        size::SMALL,
                        0.0,
                        palette.ink_faint,
                    )];
                    let height = HEADING_TOP + heading_line;
                    laid.push(Some(Laid {
                        top: y,
                        height,
                        lines,
                        notes: Vec::new(),
                    }));
                    y += height;
                }
                Part::Rule => {
                    gap(&mut y, &mut first);
                    let height = if shrunk { 0.0 } else { 1.0 };
                    y += RULE_MARGIN;
                    laid.push(Some(Laid {
                        top: y,
                        height,
                        lines: Vec::new(),
                        notes: Vec::new(),
                    }));
                    y += height + RULE_MARGIN;
                }
                Part::Entry {
                    label,
                    note,
                    refused,
                    ..
                } => {
                    if !grouped {
                        gap(&mut y, &mut first);
                    }
                    let ink = if *refused {
                        palette.ink_faint
                    } else {
                        palette.ink
                    };
                    let lines = wrapped(
                        &measure,
                        label,
                        Face::Body,
                        size::TEXT,
                        ink,
                        text_width,
                        0.0,
                    );
                    let notes = note.as_deref().map_or_else(Vec::new, |note| {
                        wrapped(
                            &measure,
                            note,
                            Face::Body,
                            size::NOTE,
                            palette.ink_faint,
                            text_width,
                            0.0,
                        )
                    });
                    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
                    let height = 2.0 * ITEM_Y
                        + line * lines.len().max(1) as f32
                        + if notes.is_empty() {
                            0.0
                        } else {
                            ITEM_GAP + note_line * notes.len() as f32
                        };
                    laid.push(Some(Laid {
                        top: y,
                        height,
                        lines,
                        notes,
                    }));
                    y += height;
                }
            }
        }
        (laid, y)
    };
    let (laid, content) = lay_out(text_width);
    let whole = content + 2.0 * (PAD + EDGE);
    let height = spec.most.map_or(whole, |most| whole.min(most));
    // Where it scrolls, its entries give the scroll bar what the 4 px of
    // padding leave it short of at the right, and are laid out again at
    // that width (`shell/scroll.rs`): known from their heights before
    // anything is drawn, the entries narrower only taller.
    let room = scroll::reserved(whole - 2.0 * EDGE, height - 2.0 * EDGE, PAD);
    let (laid, content) = if room > 0.0 {
        lay_out(text_width - room)
    } else {
        (laid, content)
    };
    let entries_width = inner - room;
    let whole = content + 2.0 * (PAD + EDGE);
    let rect = placed(screen, button, vec2(width, height), spec.align);
    let overflow = (whole - height).max(0.0);

    let entries: Vec<(usize, &Part)> = parts
        .iter()
        .enumerate()
        .filter(|(_, part)| matches!(part, Part::Entry { .. }))
        .collect();
    let labels: Vec<&str> = entries
        .iter()
        .map(|(_, part)| match part {
            Part::Entry { label, .. } => label.as_str(),
            _ => "",
        })
        .collect();

    // The keys, while the button holds the keyboard.
    let mut shown = Shown::default();
    let mut keyed = false;
    if trigger.has_focus() {
        let (keys, letters, escape, tab, choose) = ui.input(|input| {
            let mut keys = Vec::new();
            let mut letters = Vec::new();
            for event in &input.events {
                match event {
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } if modifiers.is_none()
                        && matches!(
                            key,
                            Key::ArrowDown
                                | Key::ArrowUp
                                | Key::Home
                                | Key::End
                                | Key::PageUp
                                | Key::PageDown
                        ) =>
                    {
                        keys.push(*key);
                    }
                    egui::Event::Text(text) if text.trim().chars().count() == 1 => {
                        letters.push(text.clone());
                    }
                    _ => {}
                }
            }
            (
                keys,
                letters,
                input.key_pressed(Key::Escape),
                input.key_pressed(Key::Tab),
                input.key_pressed(Key::Enter) || input.key_pressed(Key::Space),
            )
        });
        let now = ui.input(|input| input.time);
        for key in keys {
            menu.step(key, entries.len());
            keyed = true;
        }
        for letter in letters {
            menu.typed(&letter, &labels, now);
            keyed = true;
        }
        if choose
            && let Some(at) = menu.highlighted
            && let Some((_, Part::Entry { refused, .. })) = entries.get(at)
            && !refused
        {
            shown.chosen = Some(at);
        }
        if escape || tab {
            shown.closed = true;
        }
    } else if !trigger.hovered() {
        // The keyboard went elsewhere: the menu with it.
        shown.closed = !ui.ctx().memory(|memory| memory.has_focus(trigger.id))
            && ui.ctx().memory(egui::Memory::focused).is_some();
    }

    // Scrolled by the wheel over it, and to the entry the keys reached.
    let (wheel, over) = ui.input(|input| {
        (
            input.smooth_scroll_delta.y,
            input
                .pointer
                .hover_pos()
                .is_some_and(|at| rect.contains(at)),
        )
    });
    if over && overflow > 0.0 {
        menu.scrolled -= wheel;
    }
    if keyed
        && let Some(at) = menu.highlighted
        && let Some((index, _)) = entries.get(at)
        && let Some(Some(part)) = laid.get(*index)
    {
        let shown_height = height - 2.0 * EDGE;
        let top = PAD + part.top;
        let bottom = top + part.height;
        if top < menu.scrolled {
            menu.scrolled = top;
        } else if bottom > menu.scrolled + shown_height {
            menu.scrolled = bottom - shown_height;
        }
    }
    menu.scrolled = menu.scrolled.clamp(0.0, overflow);

    // The frame.
    let sheet = layer(ui, &format!("menu {id:?}"), Order::Foreground, rect);
    let painter = sheet.painter().clone();
    shadow(&painter, rect, look::RADIUS, &palette.shadow_pop);
    painter.rect_filled(rect, radius(look::RADIUS), palette.bg_panel);
    // A menu, its entries menu items; the frame is no control.
    Told::new(egui::Role::Menu).layer(&sheet);
    let frame = sheet.interact(rect, id.with("frame"), Sense::click());
    crate::shell::access::ground(&frame);
    let clip = rect.shrink(EDGE);
    let painter = painter.with_clip_rect(clip);
    let origin = pos2(
        rect.min.x + EDGE + PAD,
        rect.min.y + EDGE + PAD - menu.scrolled,
    );
    let ringed = focus.visible(trigger.has_focus());
    let mut hovered_any = false;
    let mut entry_at = 0;
    for (part, laid) in parts.iter().zip(&laid) {
        let Some(laid) = laid else {
            continue;
        };
        let top = origin.y + laid.top;
        match part {
            Part::Heading(_) => {
                for text in &laid.lines {
                    text.paint_in_line(
                        &painter,
                        pos2(origin.x + ITEM_X, top + HEADING_TOP),
                        heading_line,
                    );
                }
            }
            Part::Rule => {
                if laid.height > 0.0 {
                    painter.rect_filled(
                        Rect::from_min_size(pos2(origin.x, top), vec2(entries_width, laid.height)),
                        0.0,
                        palette.line_soft,
                    );
                }
            }
            Part::Entry {
                refused, checked, ..
            } => {
                let index = entry_at;
                entry_at += 1;
                let item =
                    Rect::from_min_size(pos2(origin.x, top), vec2(entries_width, laid.height));
                let response = sheet
                    .interact(
                        item.intersect(clip),
                        id.with(("entry", index)),
                        Sense::click(),
                    )
                    .on_hover_cursor(if *refused {
                        CursorIcon::NotAllowed
                    } else {
                        CursorIcon::PointingHand
                    });
                if response.hovered() {
                    hovered_any = true;
                    let moved = ui.input(|input| input.pointer.delta() != egui::Vec2::ZERO);
                    if moved || menu.highlighted.is_none() {
                        menu.highlighted = Some(index);
                    }
                }
                if response.clicked() && !refused {
                    shown.chosen = Some(index);
                }
                // Named by its words, the note under them its description;
                // a refused one told as switched off.
                let words = laid
                    .lines
                    .iter()
                    .map(Text::text)
                    .collect::<Vec<_>>()
                    .join(" ");
                let note = laid
                    .notes
                    .iter()
                    .map(Text::text)
                    .collect::<Vec<_>>()
                    .join(" ");
                let told = match checked {
                    Some(on) => Told::new(egui::Role::MenuItemRadio).checked(*on),
                    None => Told::new(egui::Role::MenuItem),
                };
                told.named(&words)
                    .described(&note)
                    .disabled(*refused)
                    .on(&sheet, &response);
                if menu.highlighted == Some(index) {
                    painter.rect_filled(item, radius(ITEM_CORNER), palette.bg_row_hot);
                    if ringed {
                        sheet
                            .ctx()
                            .layer_painter(sheet.layer_id())
                            .with_clip_rect(clip.expand(PAD))
                            .rect_stroke(
                                item.expand(2.0),
                                radius(ITEM_CORNER + 2.0),
                                Stroke::new(2.0, palette.accent),
                                StrokeKind::Outside,
                            );
                    }
                }
                let mut y = top + ITEM_Y;
                // The one chosen of a choice: a tick at the far end of its
                // first line, in the accent.
                if *checked == Some(true) {
                    crate::shell::icons::paint(
                        &sheet,
                        crate::shell::icons::Icon::Check,
                        Rect::from_center_size(
                            pos2(item.max.x - ITEM_X - TICK / 2.0, y + line / 2.0),
                            vec2(TICK, TICK),
                        ),
                        palette.accent,
                    );
                }
                for text in &laid.lines {
                    text.paint_in_line(&painter, pos2(origin.x + ITEM_X, y), line);
                    y += line;
                }
                if !laid.notes.is_empty() {
                    y += ITEM_GAP;
                    for text in &laid.notes {
                        text.paint_in_line(&painter, pos2(origin.x + ITEM_X, y), note_line);
                        y += note_line;
                    }
                }
            }
            Part::Group | Part::Close => {}
        }
    }
    // Leaving the entries with the pointer leaves none highlighted, unless
    // the keys are at work.
    let moved = ui.input(|input| input.pointer.delta() != egui::Vec2::ZERO);
    if !hovered_any && moved && !focus.visible(true) {
        menu.highlighted = None;
    }
    // The scroll bar inside the edge, where the menu scrolls.
    menu.scrolled = scroll::bar(
        &sheet,
        &scroll::Bar {
            id: id.with("bar"),
            layer: sheet.layer_id(),
            strip: scroll::strip(clip, scroll::Axis::Down),
            clip,
            axis: scroll::Axis::Down,
            length: clip.height(),
            most: overflow,
        },
        menu.scrolled,
        palette,
    );
    sheet.painter().rect_stroke(
        rect,
        radius(look::RADIUS),
        Stroke::new(EDGE, palette.line),
        StrokeKind::Inside,
    );
    // A press beside the menu and its button closes it, and goes on to what
    // it was on.
    let beside = ui.input(|input| {
        input.pointer.any_pressed()
            && input
                .pointer
                .interact_pos()
                .is_some_and(|at: Pos2| !rect.contains(at) && !button.contains(at))
    });
    if beside || shown.chosen.is_some() {
        shown.closed = true;
    }
    // The keyboard stays on the button while the entries are walked with the
    // arrows: the highlighted one is its active descendant, which a screen
    // reader reads as the focus has moved to it.
    let highlighted = menu.highlighted;
    ui.ctx().accesskit_node_builder(trigger.id, |node| {
        node.set_has_popup(egui::accesskit::HasPopup::Menu);
        node.set_expanded(true);
        if let Some(at) = highlighted {
            node.set_active_descendant(id.with(("entry", at)).accesskit_id());
        }
    });
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Under its button lined up with its start or its end, 4 px away;
    /// above it where the window has no room under it; inside the window.
    #[test]
    fn a_menu_stands_under_its_button_flipped_and_moved_where_the_window_ends() {
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1240.0, 760.0));
        // The first tab's "⋯" and the first row's, as measured in the mock.
        let tab = Rect::from_min_size(pos2(294.42, 71.53), vec2(24.0, 24.0));
        assert_eq!(
            placed(screen, tab, vec2(280.0, 160.91), Align::Start).min,
            pos2(294.0, 100.0)
        );
        let row = Rect::from_min_size(pos2(433.0, 153.08), vec2(24.0, 24.0));
        assert_eq!(
            placed(screen, row, vec2(300.0, 125.56), Align::End).min,
            pos2(157.0, 181.0)
        );
        let low = Rect::from_min_size(pos2(433.0, 700.0), vec2(24.0, 24.0));
        assert_eq!(
            placed(screen, low, vec2(300.0, 125.56), Align::End).min.y,
            570.0
        );
        let right = Rect::from_min_size(pos2(1200.0, 100.0), vec2(24.0, 24.0));
        assert_eq!(
            placed(screen, right, vec2(280.0, 100.0), Align::Start)
                .min
                .x,
            960.0
        );
    }

    /// The arrows go round, Home and End to the ends, a letter to the next
    /// entry of its word, more letters within a second to the entry that
    /// begins with them.
    #[test]
    fn the_keys_walk_the_entries() {
        let mut menu = Menu::pressed();
        menu.step(Key::ArrowUp, 4);
        assert_eq!(menu.highlighted, Some(3));
        menu.step(Key::ArrowDown, 4);
        assert_eq!(menu.highlighted, Some(0));
        menu.step(Key::End, 4);
        assert_eq!(menu.highlighted, Some(3));
        menu.step(Key::Home, 4);
        assert_eq!(menu.highlighted, Some(0));
        let mut menu = Menu::keyed();
        assert_eq!(menu.highlighted, Some(0));
        let labels = [
            "Umbenennen",
            "Duplizieren",
            "In anderes Profil kopieren …",
            "Löschen …",
        ];
        menu.typed("l", &labels, 1.0);
        assert_eq!(menu.highlighted, Some(3));
        menu.typed("d", &labels, 3.0);
        assert_eq!(menu.highlighted, Some(1));
        menu.typed("i", &labels, 5.0);
        menu.typed("n", &labels, 5.2);
        assert_eq!(menu.highlighted, Some(2));
    }
}
