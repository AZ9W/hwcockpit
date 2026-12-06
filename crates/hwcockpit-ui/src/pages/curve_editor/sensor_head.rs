// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The bar over a custom sensor on the workbench (ADR-0022): its name -
//! its identifier where it has none -, the mark that says it is one of the
//! user's own, the switch of its kind as one choice with what each kind does
//! behind its button, and at the far end of the name's line undo and redo,
//! which step through the same draft as over a curve. The parts stand as
//! in the curve's bar (`curve_head::laid`, decided on 2026-11-21): a name
//! too long for what undo and redo leave it is cut with "…", its whole in
//! the system's tip, as a card cuts a curve's name.
//!
//! The workbench of a custom sensor places this bar where `bench` places the
//! curve's, over the sensor's two columns (`custom_sensor_form.rs`).

use egui::{Id, Pos2, Rect, Sense, Ui, pos2, vec2};

use super::curve_head::{Parts, laid};
use crate::components::bar_button::{self, BarButton};
use crate::components::choice;
use crate::components::clipped::Clipped;
use crate::components::tag::Tag;
use crate::components::tip::Side;
use crate::custom::CUSTOM_TYPES;
use crate::look::{self, Palette, size};
use crate::shell::State;
use crate::shell::text::{Face, Text, line_height};
use crate::words::Words;

/// What the bar asks of the editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Asked {
    Kind(&'static str),
    Undo,
    Redo,
}

/// What the bar is handed.
pub(crate) struct Head<'a> {
    pub(crate) id: &'a str,
    pub(crate) name: &'a str,
    pub(crate) kind: &'a str,
    pub(crate) undo: Option<&'a str>,
    pub(crate) redo: Option<&'a str>,
}

/// What the heading says: the name, else the identifier.
pub(crate) fn heading<'a>(head: &Head<'a>) -> &'a str {
    if head.name.is_empty() {
        head.id
    } else {
        head.name
    }
}

/// Draws the bar at `place`'s top across its width; says how tall it came
/// out and what was asked.
#[expect(
    clippy::too_many_lines,
    reason = "the bar's four parts in the document's order"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    place: Rect,
    head: &Head<'_>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> (f32, Option<Asked>) {
    let painter = ui.painter();
    let ground = crate::components::panel::ground(ui);
    let (pad_y, pad_x, gap) = (look::SPACE[3], look::SPACE[5], look::SPACE[4]);
    let left = place.min.x + 1.0 + pad_x;
    let room = place.width() - 2.0 * (pad_x + 1.0);
    let name = Text::new(
        painter,
        heading(head),
        Face::Semibold,
        size::BODY,
        0.0,
        palette.ink,
    );
    let tag = Tag::plain(painter, words.custom_tag(), palette);
    let labels: Vec<String> = CUSTOM_TYPES
        .iter()
        .map(|kind| words.custom_type(kind).to_owned())
        .collect();
    let hints: Vec<&str> = CUSTOM_TYPES
        .iter()
        .map(|kind| words.custom_type_hint(kind))
        .collect();
    let (_, natural) = choice::placed(painter, Pos2::ZERO, f32::INFINITY, &labels);
    let undo_width = bar_button::width(painter, words.undo());
    let redo_width = bar_button::width(painter, words.redo());
    let history_gap = look::SPACE[2];
    // The tag keeps close to the name, 4 px less than the gap.
    let places = laid(
        pos2(left, place.min.y + 1.0 + pad_y),
        room,
        gap,
        &Parts {
            name: (name.width(), line_height(size::BODY)),
            close: &[(tag.width() - look::SPACE[1], tag.height())],
            rest: &[(natural.width().min(room), natural.height())],
            history: (undo_width + history_gap + redo_width, bar_button::height()),
        },
    );
    let height = places.height;
    let mut asked = None;
    // Cut short where undo and redo leave it less than its whole, its whole
    // as its `title`, as a card's name (`curve_cards.rs`).
    let named = Clipped::new(
        painter,
        heading(head),
        Face::Semibold,
        size::BODY,
        0.0,
        palette.ink,
        places.name.width(),
    );
    let line = line_height(size::BODY);
    named.text.paint_in_line(painter, places.name.min, line);
    let name_box = Rect::from_min_size(places.name.min, vec2(named.width(), line));
    // Said by the page's heading, which is named after it (`heading_of` in
    // `curve_editor.rs`).
    crate::shell::access::hidden(ui, name_box);
    if named.cut {
        let hovered = ui.interact(name_box, id.with("name"), Sense::hover());
        state
            .tips
            .show_title(ui, &hovered, Some(&named.whole), palette);
    }
    let tag_at = places
        .close
        .first()
        .map_or(places.name.min, |close| close.min);
    tag.paint(painter, pos2(tag_at.x - look::SPACE[1], tag_at.y));
    let chosen = CUSTOM_TYPES
        .iter()
        .position(|kind| *kind == head.kind)
        .unwrap_or(0);
    let kinds = places.rest.first().copied().unwrap_or(Rect::NOTHING);
    let (picked, _) = choice::show_hinted(
        ui,
        id.with("kind"),
        kinds.min,
        kinds.width(),
        &labels,
        &hints,
        chosen,
        palette,
        state,
    );
    if let Some(picked) = picked
        && let Some(kind) = CUSTOM_TYPES.get(picked)
        && *kind != head.kind
    {
        asked = Some(Asked::Kind(kind));
    }
    let start = places.history.min;
    let (undone, undo) = BarButton {
        word: words.undo(),
        primary: false,
        off: head.undo.is_none(),
        behind: palette.bg_panel,
    }
    .show(ui, id.with("undo"), start, palette, &mut state.focus);
    let (redone, redo) = BarButton {
        word: words.redo(),
        primary: false,
        off: head.redo.is_none(),
        behind: palette.bg_panel,
    }
    .show(
        ui,
        id.with("redo"),
        pos2(start.x + undo_width + history_gap, start.y),
        palette,
        &mut state.focus,
    );
    let keyboard = state.focus.visible(undo.has_focus() || redo.has_focus());
    let undo_says = words.undo_tip(head.undo);
    let redo_says = words.redo_tip(head.redo);
    state
        .tips
        .show(ui, &undo, Some(&undo_says), Side::Top, palette, keyboard);
    state
        .tips
        .show(ui, &redo, Some(&redo_says), Side::Top, palette, keyboard);
    if undone {
        asked = Some(Asked::Undo);
    } else if redone {
        asked = Some(Asked::Redo);
    }
    let total = height + 2.0 * (pad_y + 1.0);
    crate::components::panel::frame(
        ui,
        ground,
        Rect::from_min_size(place.min, vec2(place.width(), total)),
        palette,
    );
    (total, asked)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    /// A sensor without a name is headed by its identifier; the bar is drawn
    /// with its three kinds, each with what it does behind it.
    #[test]
    fn the_bar_names_the_sensor_and_offers_its_kinds() {
        let unnamed = Head {
            id: "custom/0",
            name: "",
            kind: "mix",
            undo: None,
            redo: None,
        };
        assert_eq!(heading(&unnamed), "custom/0");
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        for kind in CUSTOM_TYPES {
            assert!(!speech.custom_type_hint(kind).is_empty(), "{kind}");
        }
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut state = State::default();
            let (height, asked) = show(
                ui,
                Id::NULL.with("head"),
                Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 0.0)),
                &unnamed,
                &look::DARK,
                &*speech,
                &mut state,
            );
            assert!(height > 30.0, "{height}");
            assert_eq!(asked, None);
        });
        output.textures_delta.clear();
    }
}
