// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The names offered under a text field, as the setup's name field has
//! them (`FAN_NAME_SUGGESTIONS`).
//!
//! The list is the window's own list to choose from (`select.rs`) under the
//! field, as wide as it. What it offers and when: the whole list on a press
//! in the field
//! that has the keyboard and on the arrow down; while typing, the names a
//! word of which begins with what is typed ([`offered`]), and none where
//! none does. The arrows walk the list, Enter takes the name walked to, a
//! press takes the name under it; Escape closes the list, and so does the
//! keyboard leaving the field. A name taken is written into the field, as
//! if it had been typed.

use egui::{
    CornerRadius, CursorIcon, Id, Key, Order, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

use crate::look::{self, Palette};
use crate::shell::layer;
use crate::shell::text::{Face, Text, line_height};

/// The names of `all` that what is typed calls up: all of them for an empty
/// field, else those of which a word - after a space or a hyphen - begins
/// with it, whatever the case.
pub(crate) fn offered<'a>(all: &[&'a str], typed: &str) -> Vec<&'a str> {
    let typed = typed.trim().to_lowercase();
    if typed.is_empty() {
        return all.to_vec();
    }
    all.iter()
        .copied()
        .filter(|name| {
            let name = name.to_lowercase();
            name.starts_with(&typed)
                || name.match_indices([' ', '-']).any(|(at, _)| {
                    name.get(at + 1..)
                        .is_some_and(|rest| rest.starts_with(&typed))
                })
        })
        .collect()
}

/// What the list keeps from frame to frame: whether it stands, and the
/// name the arrows walked to.
#[derive(Debug, Clone, Copy, Default)]
struct Kept {
    open: bool,
    walked: Option<usize>,
}

/// The list under the field `id` at `field`, offering of `all` what `text`
/// calls up, at the field's type size; says whether a name was taken into
/// `text` in this frame. `changed` is whether a key changed the text.
#[expect(
    clippy::too_many_arguments,
    reason = "the field, its text, what it offers and its look"
)]
#[expect(clippy::too_many_lines, reason = "the keys, the list and the pick")]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    field: Rect,
    text: &mut String,
    all: &[&str],
    changed: bool,
    font: f32,
    palette: &Palette,
) -> bool {
    let kept_id = id.with("suggestions");
    let mut kept: Kept = ui.data(|data| data.get_temp(kept_id)).unwrap_or_default();
    let focused = ui.ctx().memory(|memory| memory.has_focus(id));
    let names = offered(all, text);
    let (pressed_in, down, up, enter, escape) = ui.input(|input| {
        (
            input.pointer.primary_clicked()
                && input
                    .pointer
                    .interact_pos()
                    .is_some_and(|at| field.contains(at)),
            input.key_pressed(Key::ArrowDown),
            input.key_pressed(Key::ArrowUp),
            input.key_pressed(Key::Enter),
            input.key_pressed(Key::Escape),
        )
    });
    if focused {
        if changed {
            kept.open = !names.is_empty();
            kept.walked = None;
        }
        if pressed_in {
            kept.open = true;
        }
        if down {
            kept.walked = if kept.open {
                Some(
                    kept.walked
                        .map_or(0, |at| (at + 1).min(names.len().saturating_sub(1))),
                )
            } else {
                None
            };
            kept.open = true;
        }
        if up && kept.open {
            kept.walked = kept.walked.and_then(|at| at.checked_sub(1));
        }
        if escape {
            kept.open = false;
        }
    }
    let mut taken = None;
    if kept.open && focused && enter {
        taken = kept.walked.and_then(|at| names.get(at)).copied();
    }
    let line = line_height(font);
    let row = line + 2.0 * look::SPACE[1];
    #[expect(clippy::cast_precision_loss, reason = "a few names")]
    let list = Rect::from_min_size(
        pos2(field.min.x, field.max.y + 1.0),
        vec2(field.width(), row * names.len() as f32 + 2.0),
    );
    // The press that takes a name leaves the field first; the list stands
    // while it is pressed on.
    let pressing_list = ui.input(|input| {
        input.pointer.any_down()
            && input
                .pointer
                .press_origin()
                .is_some_and(|at| list.contains(at))
    });
    if !focused && !pressing_list {
        kept.open = false;
    }
    if kept.open && !names.is_empty() && taken.is_none() {
        let sheet = layer(ui, &format!("suggestions {id:?}"), Order::Foreground, list);
        crate::shell::access::Told::new(egui::Role::ListBox).layer(&sheet);
        let painter = sheet.painter();
        painter.rect_filled(list, CornerRadius::same(4), palette.bg_panel);
        painter.rect_stroke(
            list,
            CornerRadius::same(4),
            Stroke::new(1.0, palette.line_strong),
            StrokeKind::Inside,
        );
        let mut top = list.min.y + 1.0;
        for (index, name) in names.iter().enumerate() {
            let place =
                Rect::from_min_size(pos2(list.min.x + 1.0, top), vec2(list.width() - 2.0, row));
            let response = sheet
                .interact(place, id.with(("suggestion", index)), Sense::click())
                .on_hover_cursor(CursorIcon::Default);
            // The `datalist`'s options, the walked one selected.
            crate::shell::access::Told::new(egui::Role::ListBoxOption)
                .named(name)
                .selected(kept.walked == Some(index))
                .on(&sheet, &response);
            if response.hovered() || kept.walked == Some(index) {
                painter.rect_filled(place, CornerRadius::ZERO, palette.bg_row_hot);
            }
            Text::new(painter, name, Face::Body, font, 0.0, palette.ink).paint_in_line(
                painter,
                pos2(place.min.x + look::SPACE[2], top + look::SPACE[1]),
                line,
            );
            if response.clicked() {
                taken = Some(*name);
            }
            top += row;
        }
    }
    let took = taken.is_some_and(|name| {
        let differs = *text != name;
        name.clone_into(text);
        differs
    });
    if taken.is_some() {
        kept.open = false;
        kept.walked = None;
        // Back in the field after a pick.
        ui.ctx().memory_mut(|memory| memory.request_focus(id));
    }
    ui.data_mut(|data| data.insert_temp(kept_id, kept));
    took
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All for an empty field; those a word of which begins with what is
    /// typed, whatever the case; none where none does.
    #[test]
    fn what_is_typed_calls_up_the_names_a_word_of_which_begins_with_it() {
        let all = [
            "CPU-Kühler",
            "Hecklüfter",
            "Gehäuse vorne",
            "Gehäuse oben",
            "Radiator",
            "Seitenteil",
        ];
        assert_eq!(offered(&all, ""), all);
        assert_eq!(offered(&all, "geh"), ["Gehäuse vorne", "Gehäuse oben"]);
        assert_eq!(offered(&all, "VORNE"), ["Gehäuse vorne"]);
        assert_eq!(offered(&all, "kühl"), ["CPU-Kühler"]);
        assert_eq!(offered(&all, "ühler"), Vec::<&str>::new());
        assert_eq!(offered(&all, "x"), Vec::<&str>::new());
    }
}
