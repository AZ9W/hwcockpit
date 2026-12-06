// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The span a chart is drawn over, as a label in its head, and the list
//! that changes it (ADR-0293).
//!
//! **The label**: the span as `range_label` writes it - "5 min", "1 h" -
//! after the words that say what it chooses where there are any ("Kleine
//! Diagramme"), and a chevron after it; 3 px above and below its line, 8 px
//! beside, framed in `line` with the corner of 4 on `bg_row`; under the
//! pointer and while its list stands on `bg_row_hot` in the full ink. It is
//! one stop of the keyboard, and as high as a target for the pointer
//! ([`look::TARGET`]) however low it is drawn.
//!
//! **The list** is the menu behind a button (`menu.rs`, ADR-0051): a press
//! opens it, as Enter, Space and the down arrow do; the arrows go round the
//! spans on offer, each as a chart's head says it ("Letzte 5 Minuten"), the
//! one drawn ticked; Enter, Space or a press chooses and closes it; Escape
//! closes it and leaves the keyboard on the label, Tab closes it and goes
//! on. The list lines up with the label's far end.
//!
//! What is chosen is the caller's to keep (`State::choose_span`): this
//! says which span was chosen this frame, and keeps only whether its list
//! stands.

use egui::accesskit::HasPopup;
use egui::{CursorIcon, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use super::menu::{self, Align, Menu, Opening, Part, Spec};
use super::select::chevron;
use crate::look::{self, Palette, size};
use crate::shell::access::Told;
use crate::shell::focus::{Focus, Ring};
use crate::shell::text::{Face, Text, line_height};
use crate::shell::{radius, snapped};
use crate::words::Words;

/// The label's padding: 3 px above and below its line, 8 px beside; the
/// gap before the chevron and the chevron's room; its corner.
const PAD_Y: f32 = 3.0;
const PAD_X: f32 = look::SPACE[3];
const CHEVRON_GAP: f32 = look::SPACE[2];
const CHEVRON: f32 = 8.0;
const CORNER: f32 = 4.0;

/// How wide the list of spans is.
const LIST_WIDTH: f32 = 190.0;

/// One chart's label: what a screen reader calls it, the words before the
/// span where there are any, the spans on offer and the one drawn.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Label<'a> {
    /// The label's name, with the span drawn: "Zeitraum: Temperaturverlauf,
    /// 5 min".
    pub(crate) name: &'a str,
    /// The words before the span, where the span alone would not say what
    /// it chooses ("Kleine Diagramme").
    pub(crate) before: Option<&'a str>,
    /// The spans on offer, in minutes (`charts::spans::ranges_for`).
    pub(crate) offered: &'a [u32],
    /// The span drawn, in minutes.
    pub(crate) shown: u32,
}

/// How high the label is drawn: its line, 3 px above and below, its edge.
pub(crate) fn height() -> f32 {
    line_height(size::TEXT) + 2.0 * (PAD_Y + 1.0)
}

/// The words the label carries: the span, after its words where it has any.
fn words_of(label: &Label<'_>, words: &dyn Words) -> String {
    let span = words.range_label(label.shown);
    label
        .before
        .map_or_else(|| span.clone(), |before| format!("{before}: {span}"))
}

/// How wide the label is: its words, the chevron, the padding and the edge.
pub(crate) fn width(ui: &Ui, label: &Label<'_>, words: &dyn Words) -> f32 {
    let text = Text::new(
        ui.painter(),
        &words_of(label, words),
        Face::Body,
        size::TEXT,
        0.0,
        egui::Color32::PLACEHOLDER,
    );
    text.width() + CHEVRON_GAP + CHEVRON + 2.0 * (PAD_X + 1.0)
}

/// The label of the large chart kept under `key`, named `chart`, drawn so
/// that it ends at `end` on the middle `middle` of its line; a span chosen
/// at it is drawn from the next frame and kept (`State::choose_span`). Says
/// how wide it came out, for what stands before it.
#[expect(
    clippy::too_many_arguments,
    reason = "the label's place, its chart and the frame's state"
)]
pub(crate) fn show_for(
    ui: &Ui,
    id: Id,
    key: &'static str,
    chart: &str,
    end: f32,
    middle: f32,
    kept: Option<u32>,
    palette: &Palette,
    state: &mut crate::shell::State,
    words: &dyn Words,
) -> f32 {
    let offered = crate::charts::spans::ranges_for(kept);
    let shown = state.spans.shown(key, kept);
    let name = words.span_of(chart, shown);
    let label = Label {
        name: &name,
        before: None,
        offered: &offered,
        shown,
    };
    let wide = width(ui, &label, words);
    if let Some(minutes) = show(
        ui,
        id,
        pos2(end - wide, middle - height() / 2.0),
        &label,
        palette,
        &mut state.focus,
        words,
    ) {
        state.choose_span(key, minutes);
    }
    wide
}

/// The label of the small hours of a page, kept under `key`, ending at
/// `end` on the middle `middle` of its line ("Kleine Diagramme: 1 h"); a
/// span chosen at it is kept as [`show_for`] keeps one (ADR-0293, question
/// 2). Says how wide it came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the label's place, its key and the frame's state"
)]
pub(crate) fn show_small(
    ui: &Ui,
    id: Id,
    key: &'static str,
    end: f32,
    middle: f32,
    kept: Option<u32>,
    palette: &Palette,
    state: &mut crate::shell::State,
    words: &dyn Words,
) -> f32 {
    let offered = crate::charts::spans::ranges_for(kept);
    let shown = state.spans.shown(key, kept);
    let name = words.span_small_of(shown);
    let label = Label {
        name: &name,
        before: Some(words.span_small()),
        offered: &offered,
        shown,
    };
    let wide = width(ui, &label, words);
    if let Some(minutes) = show(
        ui,
        id,
        pos2(end - wide, middle - height() / 2.0),
        &label,
        palette,
        &mut state.focus,
        words,
    ) {
        state.choose_span(key, minutes);
    }
    wide
}

/// How high the row of a page's small hours' label is: the label and
/// 6 px above and below it, to the next whole pixel - what stands under
/// it keeps the pixels it stood on, only further down.
pub(crate) fn small_row_height() -> f32 {
    (height() + 2.0 * look::SPACE[2]).ceil()
}

/// The label of a page's small hours in a row of its own, at the far end
/// of `left` to `left + width` less `inset`, from `top`; says how tall the
/// row came out ([`small_row_height`]).
#[expect(
    clippy::too_many_arguments,
    reason = "the row's place, its key and the frame's state"
)]
pub(crate) fn small_row(
    ui: &Ui,
    id: Id,
    key: &'static str,
    left: f32,
    width: f32,
    inset: f32,
    top: f32,
    kept: Option<u32>,
    palette: &Palette,
    state: &mut crate::shell::State,
    words: &dyn Words,
) -> f32 {
    let row = small_row_height();
    show_small(
        ui,
        id,
        key,
        left + width - inset,
        top + row / 2.0,
        kept,
        palette,
        state,
        words,
    );
    row
}

/// Draws the label with its top left at `at`, and its list while it stands;
/// says the span chosen this frame, if one was.
#[expect(
    clippy::too_many_lines,
    reason = "the label, its keys and its list in one, as the menu's button is one"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    at: Pos2,
    label: &Label<'_>,
    palette: &Palette,
    focus: &mut Focus,
    words: &dyn Words,
) -> Option<u32> {
    let painter = ui.painter();
    let drawn = Rect::from_min_size(at, vec2(width(ui, label, words), height()));
    // A target of at least `TARGET` round the label, however low it is drawn.
    let target = Rect::from_center_size(
        drawn.center(),
        vec2(drawn.width(), drawn.height().max(look::TARGET)),
    );
    let menu_id = id.with("list");
    let mut open: Option<Menu> = ui.data(|data| data.get_temp(menu_id));
    let trigger = ui
        .interact(target, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    focus.stop(
        ui,
        &trigger,
        menu::trigger_ring(open.is_some(), Ring::around(drawn, CORNER)),
    );
    Told::button(label.name)
        .expanded(open.is_some())
        .popup(HasPopup::Menu)
        .on(ui, &trigger);
    // The key that opened the list is not the list's as well: drawn from
    // the next frame, it neither moves nor chooses with it.
    let mut opened = false;
    match menu::opening(ui, &trigger, open.is_some()) {
        Some(Opening::Pressed) if open.is_some() => open = None,
        Some(Opening::Pressed) => {
            open = Some(Menu::pressed());
            opened = true;
        }
        Some(Opening::Keyed) => {
            // The keys open it on the span drawn.
            let mut keyed = Menu::keyed();
            keyed.highlighted = label.offered.iter().position(|span| *span == label.shown);
            open = Some(keyed);
            opened = true;
        }
        None => {}
    }

    let hot = trigger.hovered() || open.is_some();
    let boxed = snapped(ui, drawn);
    painter.rect_filled(
        boxed,
        radius(CORNER),
        if hot {
            palette.bg_row_hot
        } else {
            palette.bg_row
        },
    );
    painter.rect_stroke(
        boxed,
        radius(CORNER),
        Stroke::new(1.0, palette.line),
        StrokeKind::Inside,
    );
    let ink = if hot { palette.ink } else { palette.ink_dim };
    let text = Text::new(
        painter,
        &words_of(label, words),
        Face::Body,
        size::TEXT,
        0.0,
        ink,
    );
    let line = line_height(size::TEXT);
    text.paint_in_line(
        painter,
        pos2(drawn.min.x + 1.0 + PAD_X, drawn.min.y + 1.0 + PAD_Y),
        line,
    );
    chevron(
        painter,
        pos2(drawn.max.x - 1.0 - PAD_X - CHEVRON / 2.0, drawn.center().y),
        ink,
    );

    let mut chosen = None;
    if !opened && let Some(menu_state) = open.as_mut() {
        let parts: Vec<Part> = label
            .offered
            .iter()
            .map(|span| Part::choice(&words.span_entry(*span), *span == label.shown))
            .collect();
        let shown = menu::show(
            ui,
            id.with("menu"),
            drawn,
            &trigger,
            &parts,
            Spec {
                width: LIST_WIDTH,
                align: Align::End,
                most: None,
            },
            menu_state,
            palette,
            focus,
        );
        chosen = shown
            .chosen
            .and_then(|index| label.offered.get(index).copied());
        if shown.closed || shown.chosen.is_some() {
            open = None;
        }
    }
    ui.data_mut(|data| {
        if let Some(menu_state) = open {
            data.insert_temp(menu_id, menu_state);
        } else {
            data.remove::<Menu>(menu_id);
        }
    });
    chosen.filter(|span| *span != label.shown)
}
