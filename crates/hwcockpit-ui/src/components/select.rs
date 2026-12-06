// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A list to choose from, as the curve editor's preview and the right
//! column's panels draw it alike - 2 px above and below, 6 px beside, an
//! edge of `line_strong` with a corner of 4 on `bg_sunken`, the chosen name
//! at `size::TEXT` in the full ink, cut where the box is narrower, and a
//! chevron at the right; the edge in the accent while it has the keyboard.
//!
//! A press, Enter or Space opens the list of names under the box, in a layer
//! of its own; a press on a name chooses it and closes the list, as Escape
//! and a press beside it close it. The box is as wide as its longest name,
//! the padding, the inset of the name and the chevron's room, at most what
//! its rule allows ([`width`]).
//!
//! A select whose names come in groups carries their headings,
//! each before the name it opens; a heading is drawn in the list in the
//! small faint type and takes no press.
//!
//! While the box is closed and has the keyboard, the arrow keys step
//! through the names and choose at once, as a closed list does on
//! Windows: down and right to the next name, up and left to the
//! one before, Home and End to the first and the last, without going round
//! ([`stepped`]).
//!
//! The list opens under the box, or over it where the window has more room
//! there, and no taller than the room it has: names beyond it scroll inside
//! the list (`placed_list`, `scroll.rs`).

use egui::{
    CornerRadius, CursorIcon, Id, Key, Order, Painter, Pos2, Rect, Sense, Shape, Stroke,
    StrokeKind, Ui, pos2, vec2,
};

use crate::look::{self, Palette, size};
use crate::shell::access::Told;
use crate::shell::focus::{Focus, Ring};
use crate::shell::scroll::{self, Axis, Scroller};
use crate::shell::text::{Face, Text, line_height};
use crate::shell::{layer, snapped};

/// The box's height, as measured.
pub(crate) const HEIGHT: f32 = 24.0;

/// The padding at either side (6 px), the name's inset further in
/// than the padding, the chevron's room at the right, as the profile switch
/// measured it.
const PAD: f32 = look::SPACE[2];
const INSET: f32 = 4.0;
const ARROW_ROOM: f32 = 16.19;

/// How wide the box stands with these names: the longest, the padding, the
/// name's inset and the chevron's room, at most `most`.
pub(crate) fn width(painter: &Painter, names: &[String], most: f32) -> f32 {
    let longest = names
        .iter()
        .map(|name| {
            Text::new(
                painter,
                name,
                Face::Body,
                size::TEXT,
                0.0,
                egui::Color32::PLACEHOLDER,
            )
            .width()
        })
        .fold(0.0f32, f32::max);
    (longest + 2.0 * (PAD + 1.0) + INSET + ARROW_ROOM).min(most)
}

/// A select, laid out: its names and which of them is chosen.
pub(crate) struct Select<'a> {
    pub(crate) names: &'a [String],
    pub(crate) chosen: usize,
    /// Switched off (`disabled`): drawn in the faint ink, taking no press
    /// and no focus.
    pub(crate) enabled: bool,
    /// The headings of the groups (`optgroup`), each by the place of the
    /// first name under it.
    pub(crate) groups: &'a [(usize, &'a str)],
}

/// How a box is drawn besides its names: the size of its type, and what it
/// stands on where a switched-off box is drawn at 45 % over it, as the
/// settings' lists are (the body's size, 4 px above and below, 6 px
/// beside).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Look {
    pub(crate) font: f32,
    pub(crate) behind: Option<egui::Color32>,
}

impl Look {
    /// The curve editor's: `size::TEXT`, switched off in the faint ink.
    pub(crate) const EDITOR: Self = Self {
        font: size::TEXT,
        behind: None,
    };
}

/// Where the context keeps the box that had the keyboard when a select
/// last drew one.
fn keyboard_id() -> Id {
    Id::NULL.with("select with the keyboard")
}

/// Whether a select's box has the keyboard: a field that swallows keys, as
/// a text field does, so that the curve editor leaves
/// Ctrl+Z to it. Asked of the box that had it when last drawn.
pub(crate) fn has_keyboard(ctx: &egui::Context) -> bool {
    ctx.data(|data| data.get_temp::<Id>(keyboard_id()))
        .is_some_and(|id| ctx.memory(|memory| memory.has_focus(id)))
}

/// A settings' list's height at the body's size, measured on 2026-10-31.
pub(crate) const SETTINGS_HEIGHT: f32 = 31.0;

/// Draws the box in `rect`, and its list while `open`; says which name was
/// chosen in this frame, if one was.
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    rect: Rect,
    select: &Select<'_>,
    open: &mut bool,
    palette: &Palette,
    focus: &mut Focus,
) -> Option<usize> {
    draw(
        ui,
        id,
        rect,
        select,
        open,
        palette,
        focus,
        Look::EDITOR,
        true,
    )
}

/// The same drawn as `look` says.
#[expect(clippy::too_many_lines, reason = "the box and its list in one")]
#[expect(
    clippy::too_many_arguments,
    reason = "the box, its names, its state, the keyboard and its look"
)]
fn draw(
    ui: &Ui,
    id: Id,
    rect: Rect,
    select: &Select<'_>,
    open: &mut bool,
    palette: &Palette,
    focus: &mut Focus,
    look_of: Look,
    accent: bool,
) -> Option<usize> {
    let painter = ui.painter();
    let off = !select.enabled && look_of.behind.is_some();
    let faded = |colour: egui::Color32| match look_of.behind {
        Some(behind) if off => look::mix_srgb(colour, 0.45, behind),
        _ => colour,
    };
    let response = ui
        .interact(
            rect,
            id,
            if select.enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        )
        .on_hover_cursor(CursorIcon::Default);
    let focused = select.enabled && focus.stop(ui, &response, Ring::around(rect, 4.0));
    if focused {
        ui.ctx()
            .data_mut(|data| data.insert_temp(keyboard_id(), id));
    }
    if select.enabled
        && (response.clicked()
            || (focused
                && ui
                    .input(|input| input.key_pressed(Key::Space) || input.key_pressed(Key::Enter))))
    {
        *open = !*open;
    }
    if !select.enabled {
        *open = false;
    }
    let mut chosen = None;
    if focused && !*open {
        chosen = ui
            .input(|input| {
                [
                    Key::ArrowDown,
                    Key::ArrowRight,
                    Key::ArrowUp,
                    Key::ArrowLeft,
                    Key::Home,
                    Key::End,
                ]
                .into_iter()
                .find(|key| input.key_pressed(*key))
            })
            .and_then(|key| stepped(key, select.chosen, select.names.len()));
    }
    let boxed = snapped(ui, rect);
    painter.rect_filled(boxed, CornerRadius::same(4), faded(palette.bg_sunken));
    painter.rect_stroke(
        boxed,
        CornerRadius::same(4),
        Stroke::new(
            1.0,
            faded(if focused && accent {
                palette.accent
            } else {
                palette.line_strong
            }),
        ),
        StrokeKind::Inside,
    );
    let ink = if select.enabled || off {
        faded(palette.ink)
    } else {
        palette.ink_faint
    };
    let line = line_height(look_of.font);
    let room = rect.width() - 2.0 * (PAD + 1.0) - INSET - ARROW_ROOM;
    let name = select
        .names
        .get(chosen.unwrap_or(select.chosen))
        .map_or("", String::as_str);
    // A combo box whose value is the chosen name, labelled by the text
    // before it (`access::label_fields`), its list a list box.
    Told::new(egui::Role::ComboBox)
        .value(name)
        .expanded(*open)
        .popup(egui::accesskit::HasPopup::Listbox)
        .disabled(!select.enabled)
        .on(ui, &response);
    let text = Text::new(painter, name, Face::Body, look_of.font, 0.0, ink);
    let start = pos2(rect.min.x + 1.0 + PAD + INSET, rect.center().y - line / 2.0);
    // Cut where it is longer than the box.
    let clip = Rect::from_min_size(pos2(start.x, rect.min.y), vec2(room, rect.height()));
    text.paint_in_line(
        &painter.with_clip_rect(clip.intersect(painter.clip_rect())),
        start,
        line,
    );
    chevron(painter, pos2(rect.max.x - 10.0, rect.center().y), ink);
    if !*open {
        return chosen;
    }
    // The list under the box, in a layer of its own.
    let row = line + 2.0 * look::SPACE[0];
    let widest = select
        .names
        .iter()
        .map(|name| Text::new(painter, name, Face::Body, look_of.font, 0.0, palette.ink).width())
        .fold(rect.width() - 2.0, |most, wide| {
            most.max(wide + 2.0 * look::SPACE[2])
        });
    #[expect(clippy::cast_precision_loss, reason = "a few names")]
    let whole = row * (select.names.len() + select.groups.len()) as f32 + 2.0;
    // Where the names scroll, the list is wider by the scroll bar's strip,
    // which the names leave free at its right (`scroll.rs`): known from the
    // room the window leaves before anything is drawn.
    let screen = ui.ctx().content_rect();
    let fits = placed_list(screen, rect, widest + 2.0, whole);
    let room = scroll::reserved(whole - 2.0, fits.height() - 2.0, 0.0);
    let list = placed_list(screen, rect, widest + 2.0 + room, whole);
    let mut sheet = layer(ui, &format!("select {id:?}"), Order::Foreground, list);
    {
        let frame = sheet.painter();
        frame.rect_filled(list, CornerRadius::same(4), palette.bg_panel);
        frame.rect_stroke(
            list,
            CornerRadius::same(4),
            Stroke::new(1.0, palette.line_strong),
            StrokeKind::Inside,
        );
    }
    // Where the window has less room than the names take, they scroll
    // inside the list's edge (`scroll.rs`).
    let view = list.shrink(1.0);
    let scroller = Scroller::kept(
        &sheet,
        id.with("list scrolled"),
        view,
        whole - 2.0,
        Axis::Down,
        focus,
    );
    sheet.set_clip_rect(view.intersect(sheet.clip_rect()));
    Told::new(egui::Role::ListBox).layer(&sheet);
    let sheet_painter = sheet.painter();
    let mut top = view.min.y - scroller.offset();
    for (index, name) in select.names.iter().enumerate() {
        for (_, heading) in select.groups.iter().filter(|(at, _)| *at == index) {
            Text::new(
                sheet_painter,
                heading,
                Face::Semibold,
                size::SMALL,
                0.0,
                palette.ink_faint,
            )
            .paint_in_line(
                sheet_painter,
                pos2(list.min.x + 1.0 + look::SPACE[1], top + look::SPACE[0]),
                line,
            );
            top += row;
        }
        let place = Rect::from_min_size(
            pos2(list.min.x + 1.0, top),
            vec2(list.width() - 2.0 - room, row),
        );
        let response = sheet.interact(place, id.with(("option", index)), Sense::click());
        Told::new(egui::Role::ListBoxOption)
            .named(name)
            .selected(index == select.chosen)
            .on(&sheet, &response);
        if response.hovered() || index == select.chosen {
            sheet_painter.rect_filled(place, CornerRadius::ZERO, palette.bg_row_hot);
        }
        Text::new(
            sheet_painter,
            name,
            Face::Body,
            look_of.font,
            0.0,
            palette.ink,
        )
        .paint_in_line(
            sheet_painter,
            pos2(place.min.x + look::SPACE[2], top + look::SPACE[0]),
            line,
        );
        if response.clicked() {
            chosen = Some(index);
        }
        top += row;
    }
    let _ = scroller.end(&sheet, palette, focus);
    let (escape, beside) = ui.input(|input| {
        (
            input.key_pressed(Key::Escape),
            input.pointer.any_pressed()
                && input
                    .pointer
                    .interact_pos()
                    .is_some_and(|at| !list.contains(at) && !rect.contains(at)),
        )
    });
    if chosen.is_some() || escape || beside {
        *open = false;
    }
    chosen
}

/// Where the list of a box at `rect` stands in a window `screen`, `width`
/// wide and `whole` tall as its names make it: under the box where they fit
/// there, else on the side with more room, no taller than that room - as
/// a list opens on Windows, inside the screen.
fn placed_list(screen: Rect, rect: Rect, width: f32, whole: f32) -> Rect {
    let under = (screen.max.y - rect.max.y - 1.0).max(0.0);
    let over = (rect.min.y - 1.0 - screen.min.y).max(0.0);
    if whole <= under || under >= over {
        Rect::from_min_size(
            pos2(rect.min.x, rect.max.y + 1.0),
            vec2(width, whole.min(under)),
        )
    } else {
        let height = whole.min(over);
        Rect::from_min_size(
            pos2(rect.min.x, rect.min.y - 1.0 - height),
            vec2(width, height),
        )
    }
}

/// The name a key chooses on a closed box with `count` names, `chosen`
/// chosen: the next or the one before, the first or the last; nothing where
/// it is already there or the key does nothing.
pub(crate) fn stepped(key: Key, chosen: usize, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    let next = match key {
        Key::ArrowDown | Key::ArrowRight => (chosen + 1).min(last),
        Key::ArrowUp | Key::ArrowLeft => chosen.saturating_sub(1).min(last),
        Key::Home => 0,
        Key::End => last,
        _ => return None,
    };
    (next != chosen).then_some(next)
}

/// Draws a select whose open state is kept by its id from frame to frame;
/// says which name was chosen in this frame.
pub(crate) fn show_kept(
    ui: &Ui,
    id: Id,
    rect: Rect,
    select: &Select<'_>,
    palette: &Palette,
    focus: &mut Focus,
) -> Option<usize> {
    let open_id = id.with("open");
    let mut open = ui
        .data(|data| data.get_temp::<bool>(open_id))
        .unwrap_or(false);
    let chosen = show(ui, id, rect, select, &mut open, palette, focus);
    ui.data_mut(|data| data.insert_temp(open_id, open));
    chosen
}

/// The same drawn as `look` says: a settings' list.
pub(crate) fn show_kept_as(
    ui: &Ui,
    id: Id,
    rect: Rect,
    select: &Select<'_>,
    palette: &Palette,
    focus: &mut Focus,
    look_of: Look,
) -> Option<usize> {
    let open_id = id.with("open");
    let mut open = ui
        .data(|data| data.get_temp::<bool>(open_id))
        .unwrap_or(false);
    let chosen = draw(
        ui, id, rect, select, &mut open, palette, focus, look_of, true,
    );
    ui.data_mut(|data| data.insert_temp(open_id, open));
    chosen
}

/// The same in a dialog of the bench, whose list keeps its edge while it
/// has the keyboard - the focus ring says it instead.
pub(crate) fn show_kept_quiet(
    ui: &Ui,
    id: Id,
    rect: Rect,
    select: &Select<'_>,
    palette: &Palette,
    focus: &mut Focus,
    look_of: Look,
) -> Option<usize> {
    let open_id = id.with("open");
    let mut open = ui
        .data(|data| data.get_temp::<bool>(open_id))
        .unwrap_or(false);
    let chosen = draw(
        ui, id, rect, select, &mut open, palette, focus, look_of, false,
    );
    ui.data_mut(|data| data.insert_temp(open_id, open));
    chosen
}

/// The chevron of a combo box, pointing down, its middle at `at`.
pub(crate) fn chevron(painter: &Painter, at: Pos2, colour: egui::Color32) {
    painter.add(Shape::line(
        vec![
            pos2(at.x - 4.0, at.y - 2.0),
            pos2(at.x, at.y + 2.0),
            pos2(at.x + 4.0, at.y - 2.0),
        ],
        Stroke::new(1.5, colour),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A closed list: the arrows step one name and stop at
    /// either end, Home and End go to the ends, other keys do nothing.
    #[test]
    fn the_list_opens_under_the_box_or_over_it_where_there_is_more_room() {
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1240.0, 400.0));
        let high = Rect::from_min_size(pos2(100.0, 50.0), vec2(200.0, 24.0));
        assert_eq!(
            placed_list(screen, high, 202.0, 120.0),
            Rect::from_min_size(pos2(100.0, 75.0), vec2(202.0, 120.0))
        );
        // Longer than the room under it, and more room over it: over it, as
        // tall as that room.
        let low = Rect::from_min_size(pos2(100.0, 300.0), vec2(200.0, 24.0));
        assert_eq!(
            placed_list(screen, low, 202.0, 500.0),
            Rect::from_min_size(pos2(100.0, 0.0), vec2(202.0, 299.0))
        );
        // More room under it: under it, cut to the window's foot.
        assert_eq!(placed_list(screen, high, 202.0, 500.0).max.y, 400.0);
    }

    #[test]
    fn the_arrows_step_through_the_names_of_a_closed_box() {
        assert_eq!(stepped(Key::ArrowDown, 0, 3), Some(1));
        assert_eq!(stepped(Key::ArrowRight, 1, 3), Some(2));
        assert_eq!(stepped(Key::ArrowDown, 2, 3), None);
        assert_eq!(stepped(Key::ArrowUp, 2, 3), Some(1));
        assert_eq!(stepped(Key::ArrowLeft, 0, 3), None);
        assert_eq!(stepped(Key::Home, 2, 3), Some(0));
        assert_eq!(stepped(Key::End, 0, 3), Some(2));
        assert_eq!(stepped(Key::End, 2, 3), None);
        assert_eq!(stepped(Key::Tab, 0, 3), None);
        assert_eq!(stepped(Key::ArrowDown, 0, 0), None);
    }
}
