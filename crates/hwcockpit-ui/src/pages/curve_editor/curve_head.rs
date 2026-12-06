// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The bar over a curve on the workbench, with undo and redo at its far end
//! (ADR-0122).
//!
//! The curve's name is the workbench's heading and the field it is changed in
//! at once - weighted like a heading, framed only under the pointer and while
//! typed into; what is typed stays the field's until Enter or the keyboard
//! leaving it, and Escape drops it. Then the kinds, as one choice, and the two
//! buttons that step through the one draft the page edits, each named in its
//! tip with what the step did. The two buttons stand at the far end of the
//! name's line, the kinds after the name where all fits on one line and under
//! it where not (decided on 2026-11-21, [`laid`]): the bar takes two lines in
//! the editor of 574 px the window opens with, where it took three. A name too
//! long for its field is cut with "…" while it is not typed into, its whole in
//! the system's tip, as a card cuts a curve's name.
//!
//! Each kind says what it does in its tip. The field's tip stands under it.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{
    Color32, CursorIcon, Id, Key, Pos2, Rect, Stroke, StrokeKind, TextEdit, Ui, pos2, vec2,
};

use super::plotting::KINDS;
use crate::components::bar_button::{self, BarButton};
use crate::components::choice;
use crate::components::clipped::Clipped;
use crate::components::tip::Side;
use crate::curves::steps::Step;
use crate::look::{self, Palette, size};
use crate::shell::State;
use crate::shell::focus::Ring;
use crate::shell::text::{Face, Text, line_height};
use crate::shell::{radius, snapped};
use crate::words::Words;

/// The bar's padding and the gap between its parts: 8 px above and below,
/// 12 px beside, 10 px between.
const PAD_Y: f32 = look::SPACE[3];
const PAD_X: f32 = look::SPACE[5];
const GAP: f32 = look::SPACE[4];

/// The name's field: 24 characters of its semibold 14 px wide at most,
/// padded 2 px above and below and 6 px beside, its edge transparent at rest
/// (measured 186.53 by 26.30).
const NAME_WIDTH: f32 = 186.53;
const NAME_PAD_Y: f32 = look::SPACE[0];
const NAME_PAD_X: f32 = look::SPACE[2];

/// Undo and redo, 6 px apart.
const HISTORY_GAP: f32 = look::SPACE[2];

/// The least room a name keeps beside undo and redo on its line before the
/// two go on a line of their own under the rest, as the row wrapped before
/// (96 px, about a dozen letters of its type).
const NAME_LEAST: f32 = 96.0;

/// What the bar asks of the editor.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Asked {
    Rename(String),
    Kind(&'static str),
    Undo,
    Redo,
}

/// What the bar is handed: the curve's name and kind, and the stack's two
/// ends.
pub(crate) struct Head<'a> {
    pub(crate) id: &'a str,
    pub(crate) name: &'a str,
    pub(crate) kind: &'a str,
    /// What the next undo takes back and the next redo does again, where there
    /// is a step each way.
    pub(crate) undo: Option<&'a Step>,
    pub(crate) redo: Option<&'a Step>,
}

/// What a step did, in words (`said`).
fn said(step: Option<&Step>, words: &dyn Words) -> Option<String> {
    step.map(|step| words.step_said(step.what.word(), step.name.as_deref()))
}

/// The name as it is being typed, and the curve it is typed into.
#[derive(Debug, Default)]
pub(crate) struct HeadState {
    typed: Option<(String, String)>,
}

/// The name's field of the bar drawn under `id`: the one the page puts the
/// keyboard into after making or renaming a curve.
pub(crate) fn name_field(id: Id) -> Id {
    id.with("name")
}

/// Where the parts of a wrapping row stand, each in the middle of its line:
/// each a width and a height, the second shrinking
/// to the line's room. A line is as tall as its tallest part, rounded up to
/// a whole point, so that the bar's edge, snapped to a pixel, stands as far
/// from its last line in the bar over a curve as in the one over a custom
/// sensor, however their lines wrap (ADR-0122; since ADR-0275 the two bars
/// are as wide). Says each part's box and the row's height.
pub(crate) fn flow(at: Pos2, room: f32, gap: f32, parts: &[(f32, f32)]) -> (Vec<Rect>, f32) {
    let mut lines: Vec<Vec<usize>> = Vec::new();
    let mut used = 0.0;
    for (index, (width, _)) in parts.iter().enumerate() {
        match lines.last_mut() {
            Some(line) if used + gap + width <= room + 0.01 => {
                used += gap + width;
                line.push(index);
            }
            _ => {
                lines.push(vec![index]);
                used = *width;
            }
        }
    }
    let mut boxes = vec![Rect::NOTHING; parts.len()];
    let mut y = at.y;
    for (number, line) in lines.iter().enumerate() {
        let tall = line
            .iter()
            .map(|index| parts[*index].1)
            .fold(0.0f32, f32::max)
            .ceil();
        let mut x = at.x;
        for index in line {
            let (width, height) = parts[*index];
            let width = width.min(room);
            boxes[*index] =
                Rect::from_min_size(pos2(x, y + (tall - height) / 2.0), vec2(width, height));
            x += width + gap;
        }
        y += tall;
        if number + 1 < lines.len() {
            y += gap;
        }
    }
    (boxes, y - at.y)
}

/// The parts of a bar over the workbench, each a width and a height.
pub(crate) struct Parts<'a> {
    /// The name, as wide as it is drawn whole.
    pub(crate) name: (f32, f32),
    /// What keeps to the name's line after it: a custom sensor's tag.
    pub(crate) close: &'a [(f32, f32)],
    /// What follows: the kinds.
    pub(crate) rest: &'a [(f32, f32)],
    /// Undo and redo, together.
    pub(crate) history: (f32, f32),
}

/// Where the parts of a bar stand ([`laid`]), and how tall the bar's rows
/// came out.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Laid {
    /// The name's box: as wide as it may be drawn, which may be less than
    /// whole.
    pub(crate) name: Rect,
    pub(crate) close: Vec<Rect>,
    pub(crate) rest: Vec<Rect>,
    /// Undo and redo, at the far end of their line.
    pub(crate) history: Rect,
    pub(crate) height: f32,
}

/// Where the parts of the bar over a curve or over a custom sensor stand
/// across `room` from `at` (decided on 2026-11-21): undo and redo at the far
/// end of the name's line, the name and what keeps close to it at its
/// start, the rest after them where all fits on the one line and on lines
/// of their own under it where not, wrapping as a row of parts does
/// ([`flow`]). The name gives up room to undo and redo, down to
/// [`NAME_LEAST`] - or its whole width where that is less -, and is cut
/// short there; where even that does not fit, the row wraps as it did
/// before, undo and redo at the far end of the last line.
pub(crate) fn laid(at: Pos2, room: f32, gap: f32, parts: &Parts<'_>) -> Laid {
    let close_width: f32 = parts.close.iter().map(|(width, _)| gap + width).sum();
    let rest_width: f32 = parts.rest.iter().map(|(width, _)| gap + width).sum();
    let pair = gap + parts.history.0;
    let name_room = room - close_width - pair;
    // The parts in their order, the name as wide as `name` says.
    let row = |name: f32, rest: bool| {
        let mut row = vec![(name, parts.name.1)];
        row.extend_from_slice(parts.close);
        if rest {
            row.extend_from_slice(parts.rest);
        }
        row.push(parts.history);
        row
    };
    let (boxes, rest_below, height) =
        if parts.name.0 + close_width + rest_width + pair <= room + 0.01 {
            // One line, the pair at its far end.
            let (boxes, height) = flow(at, f32::INFINITY, gap, &row(parts.name.0, true));
            (boxes, None, height)
        } else if name_room + 0.01 >= NAME_LEAST.min(parts.name.0) {
            // The name's line with the pair at its end, the rest under it.
            let (boxes, first) = flow(
                at,
                f32::INFINITY,
                gap,
                &row(parts.name.0.min(name_room), false),
            );
            let (below, more) = if parts.rest.is_empty() {
                (Vec::new(), 0.0)
            } else {
                let (below, more) = flow(pos2(at.x, at.y + first + gap), room, gap, parts.rest);
                (below, gap + more)
            };
            (boxes, Some(below), first + more)
        } else {
            // Too narrow for both on one line: the row as it wraps.
            let (boxes, height) = flow(at, room, gap, &row(parts.name.0.min(room), true));
            (boxes, None, height)
        };
    let close_count = parts.close.len();
    let name = boxes.first().copied().unwrap_or(Rect::NOTHING);
    let close = boxes
        .get(1..=close_count)
        .map_or_else(Vec::new, <[Rect]>::to_vec);
    let rest = rest_below.unwrap_or_else(|| {
        boxes
            .get(1 + close_count..boxes.len().saturating_sub(1))
            .map_or_else(Vec::new, <[Rect]>::to_vec)
    });
    let history = boxes.last().copied().unwrap_or(Rect::NOTHING);
    Laid {
        name,
        close,
        rest,
        history: Rect::from_min_size(
            pos2(at.x + room - parts.history.0, history.min.y),
            history.size(),
        ),
        height,
    }
}

/// Draws the bar at `place`'s top across its width; says how tall it came
/// out and what was asked.
#[expect(
    clippy::too_many_lines,
    clippy::too_many_arguments,
    reason = "the bar's three parts, its state and the frame's"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    place: Rect,
    head: &Head<'_>,
    kept: &mut HeadState,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> (f32, Option<Asked>) {
    let painter = ui.painter();
    let ground = crate::components::panel::ground(ui);
    let left = place.min.x + 1.0 + PAD_X;
    let room = place.width() - 2.0 * (PAD_X + 1.0);
    let labels: Vec<String> = KINDS
        .iter()
        .map(|kind| words.curve_kind(kind).to_owned())
        .collect();
    let (_, natural) = choice::placed(painter, Pos2::ZERO, f32::INFINITY, &labels);
    let field_height = line_height(size::BODY) + 2.0 * (NAME_PAD_Y + 1.0);
    let undo_width = bar_button::width(painter, words.undo());
    let redo_width = bar_button::width(painter, words.redo());
    let history_width = undo_width + HISTORY_GAP + redo_width;
    // The choice is as tall as it wraps within what the line leaves it.
    let choice_width = natural.width().min(room);
    let (_, wrapped) = choice::placed(painter, Pos2::ZERO, choice_width, &labels);
    let places = laid(
        pos2(left, place.min.y + 1.0 + PAD_Y),
        room,
        GAP,
        &Parts {
            name: (NAME_WIDTH, field_height),
            close: &[],
            rest: &[(choice_width, wrapped.height())],
            history: (history_width, bar_button::height()),
        },
    );
    let height = places.height;
    let mut asked = None;

    // The name's field.
    let field = places.name;
    let field_id = name_field(id);
    let focused = ui.ctx().memory(|memory| memory.has_focus(field_id));
    let hovered = ui.rect_contains_pointer(field);
    // In a contrast theme the field's edge, `transparent` otherwise, is
    // forced to `CanvasText` and stands all the time (measured on
    // 2026-11-02).
    if focused || hovered || palette.forced.is_some() {
        let boxed = snapped(ui, field);
        painter.rect_filled(boxed, radius(4.0), palette.bg_sunken);
        painter.rect_stroke(
            boxed,
            radius(4.0),
            Stroke::new(
                1.0,
                if focused {
                    palette.accent
                } else {
                    palette.line
                },
            ),
            StrokeKind::Inside,
        );
    }
    let mut text = match &kept.typed {
        Some((curve, typed)) if curve == head.id => typed.clone(),
        _ => head.name.to_owned(),
    };
    let line = line_height(size::BODY);
    let measure = Text::new(painter, "Ag", Face::Semibold, size::BODY, 0.0, palette.ink);
    let baseline = field.min.y + 1.0 + NAME_PAD_Y + measure.baseline_in(line);
    let inner = Rect::from_min_max(
        pos2(
            field.min.x + 1.0 + NAME_PAD_X,
            baseline - measure.galley_baseline(),
        ),
        pos2(field.max.x - 1.0 - NAME_PAD_X, field.max.y - 1.0),
    );
    // A name longer than the field cut with "…" while it is not typed into,
    // as a card cuts it (`Clipped`); the field's own text, which scrolls,
    // while it is.
    let clipped = (!focused)
        .then(|| {
            Clipped::new(
                painter,
                &text,
                Face::Semibold,
                size::BODY,
                0.0,
                palette.ink,
                inner.width(),
            )
        })
        .filter(|clipped| clipped.cut);
    let mut child = crate::shell::child(ui, inner, inner.intersect(ui.clip_rect()));
    let response = child.add(
        TextEdit::singleline(&mut text)
            .id(field_id)
            .font(look::semibold(size::BODY))
            .text_color(if clipped.is_some() {
                Color32::TRANSPARENT
            } else {
                palette.ink
            })
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .char_limit(crate::curves::MAX_CURVE_NAME)
            .desired_width(inner.width()),
    );
    if let Some(clipped) = &clipped {
        clipped
            .text
            .paint_on_baseline(painter, inner.min.x, baseline);
        // Read as the field's value, whole, and not as a text of its own.
        crate::shell::access::hidden(ui, field);
    }
    let response = response.on_hover_cursor(CursorIcon::Text);
    // Put in place with the rest of the page, where the field stands, and
    // not left under the tree's root beside every landmark.
    crate::shell::access::field(&child, &response);
    let typing = state.focus.stop(ui, &response, Ring::around(field, 4.0));
    // Named `CURVE_NAME`: it looks like a heading and is a field.
    crate::components::number_field::name(ui, field_id, state.speech.curve_name());

    // What the field is, said as it is reached: it looks like a heading. A
    // name cut short has its whole as its `title` instead, as a card's
    // has.
    if let Some(clipped) = &clipped {
        state
            .tips
            .show_title(ui, &response, Some(&clipped.whole), palette);
    } else {
        let keyboard = state.focus.visible(typing);
        state.tips.show(
            ui,
            &response,
            Some(words.rename_curve()),
            Side::Bottom,
            palette,
            keyboard,
        );
    }
    if response.changed() {
        kept.typed = Some((head.id.to_owned(), text.clone()));
    }
    let (enter, escape) = ui.input(|input| {
        (
            input.key_pressed(Key::Enter),
            input.key_pressed(Key::Escape),
        )
    });
    if response.has_focus() && escape {
        kept.typed = None;
    }
    if response.lost_focus() || (response.has_focus() && enter) {
        if let Some((curve, typed)) = kept.typed.take()
            && curve == head.id
        {
            asked = Some(Asked::Rename(typed));
        }
        if enter {
            ui.ctx()
                .memory_mut(|memory| memory.surrender_focus(field_id));
        }
    }

    // The kinds, as one choice.
    let chosen = KINDS
        .iter()
        .position(|kind| *kind == head.kind)
        .unwrap_or(0);
    // Each kind says what it does before it is chosen.
    let hints: Vec<&str> = KINDS
        .iter()
        .map(|kind| words.curve_kind_hint(kind))
        .collect();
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
        && let Some(kind) = KINDS.get(picked)
        && *kind != head.kind
    {
        asked = Some(Asked::Kind(kind));
    }

    // Undo and redo, at the far end of the name's line.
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
        pos2(start.x + undo_width + HISTORY_GAP, start.y),
        palette,
        &mut state.focus,
    );
    // Each names in its tip the keys that do the same and what the step did,
    // which may be in a curve that is not open.
    let keyboard = state.focus.visible(undo.has_focus() || redo.has_focus());
    let undo_says = words.undo_tip(said(head.undo, words).as_deref());
    let redo_says = words.redo_tip(said(head.redo, words).as_deref());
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

    let total = height + 2.0 * (PAD_Y + 1.0);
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

    /// The bar at 413 px: the name on its own line, the kinds under it
    /// wrapped in two, undo and redo under them, each line rounded up to a
    /// whole point - 148 px with the padding and the edge, 146.47 as
    /// measured before the rounding.
    #[test]
    fn the_bar_wraps_as_the_toolbar_does() {
        let (places, height) = flow(
            pos2(0.0, 0.0),
            387.0,
            GAP,
            &[(186.53, 26.30), (387.0, 54.78), (180.19, 27.39)],
        );
        // Each part in the middle of its line: the kinds 0.11 px down in
        // theirs of 55, undo and redo 0.305 px down in theirs of 28.
        assert!((places[1].min.y - (27.0 + GAP + 0.11)).abs() < 1e-3);
        assert!((places[2].min.y - (27.0 + GAP + 55.0 + GAP + 0.305)).abs() < 1e-3);
        assert!((height + 2.0 * (PAD_Y + 1.0) - 148.0).abs() < 1e-2);
    }

    /// The bar over a curve's parts: the name's field, the kinds as wide as
    /// they are on one line, undo and redo.
    const NAME: (f32, f32) = (NAME_WIDTH, 26.30);
    const KINDS: (f32, f32) = (420.0, 27.39);
    const HISTORY: (f32, f32) = (180.19, 27.39);

    fn curve_bar(room: f32) -> Laid {
        laid(
            pos2(0.0, 0.0),
            room,
            GAP,
            &Parts {
                name: NAME,
                close: &[],
                rest: &[KINDS],
                history: HISTORY,
            },
        )
    }

    /// In the editor of 574 px the window opens with - 548 px of room -
    /// undo and redo stand at the far end of the name's line and the kinds
    /// under it: two lines, where the row wrapped into three; where all
    /// fits, one line with the pair at its end (decided on 2026-11-21).
    #[test]
    fn undo_and_redo_stand_at_the_end_of_the_name_s_line() {
        let bar = curve_bar(548.0);
        assert!((bar.history.max.x - 548.0).abs() < 1e-3, "{bar:?}");
        assert!((bar.history.center().y - bar.name.center().y).abs() < 1e-3);
        assert!((bar.name.width() - NAME_WIDTH).abs() < 1e-3);
        let kinds = bar.rest.first().copied().expect("the kinds");
        assert!(kinds.min.y > bar.history.max.y && kinds.min.x == 0.0);
        // Two lines of 28 and the gap between them.
        assert!((bar.height - (28.0 + GAP + 28.0)).abs() < 1e-3, "{bar:?}");

        let wide = curve_bar(900.0);
        assert!((wide.height - 28.0).abs() < 1e-3, "{wide:?}");
        assert!((wide.history.max.x - 900.0).abs() < 1e-3);
        let kinds = wide.rest.first().copied().expect("the kinds");
        assert!(kinds.min.x > wide.name.max.x && kinds.max.x < wide.history.min.x);
    }

    /// The name gives up room to undo and redo, down to 96 px, and is cut
    /// short there; in less room the row wraps as it did before, undo and
    /// redo at the far end of the last line.
    #[test]
    fn the_name_gives_up_room_to_undo_and_redo_down_to_its_least() {
        let narrow = curve_bar(300.0);
        let pair_left = 300.0 - HISTORY.0;
        assert!((narrow.name.width() - (pair_left - GAP)).abs() < 1e-3);
        assert!(narrow.name.max.x < narrow.history.min.x);
        assert!((narrow.history.center().y - narrow.name.center().y).abs() < 1e-3);

        let least = curve_bar(NAME_LEAST + GAP + HISTORY.0 - 1.0);
        let kinds = least.rest.first().copied().expect("the kinds");
        assert!(least.history.min.y > kinds.max.y, "{least:?}");
        assert!((least.history.max.x - (NAME_LEAST + GAP + HISTORY.0 - 1.0)).abs() < 1e-3);
    }

    /// Over a custom sensor the tag keeps to the name's line after it, with
    /// undo and redo at its end; a long name is cut short before the tag and
    /// the pair, a short one stands whole.
    #[test]
    fn a_custom_sensor_s_name_keeps_its_tag_and_gives_way_to_undo_and_redo() {
        let bar = |name: f32| {
            laid(
                pos2(0.0, 0.0),
                548.0,
                GAP,
                &Parts {
                    name: (name, 20.3),
                    close: &[(52.0, 19.4)],
                    rest: &[(250.0, 27.39)],
                    history: HISTORY,
                },
            )
        };
        let short = bar(90.0);
        assert!((short.name.width() - 90.0).abs() < 1e-3);
        let tag = short.close.first().copied().expect("the tag");
        assert!((tag.min.x - (90.0 + GAP)).abs() < 1e-3);
        assert!((short.history.center().y - tag.center().y).abs() < 1e-3);
        assert!(
            short
                .rest
                .first()
                .is_some_and(|kinds| kinds.min.y > tag.max.y)
        );

        let long = bar(600.0);
        let tag = long.close.first().copied().expect("the tag");
        assert!(long.name.width() < 600.0);
        assert!(
            (tag.max.x + GAP - long.history.min.x).abs() < 1e-3,
            "{long:?}"
        );
    }

    /// Undo and redo in the bar over a curve
    /// and in the one over a custom sensor, on the tests' window with the
    /// file's graph "Leise" and its time average "CPU gemittelt" stored.
    #[cfg(feature = "mock")]
    mod in_the_window {
        use egui::accesskit::Role;
        use serde_json::json;

        use crate::contents::tests::a_profile;
        use crate::pages::curve_editor::on_the_page::{a_graph, an_editor};
        use crate::testing::{Opening, Window};

        fn an_editor_on_the_curve() -> Window {
            let mut window = an_editor(
                Opening::default(),
                json!({
                    "curves": [a_graph("c1", "Leise", 50.0, "temp/0")],
                    "sensors": { "custom": [{
                        "type": "time_average", "id": "custom/mittel",
                        "name": "CPU gemittelt", "sensor": "temp/0", "window_s": 10
                    }] },
                    "profiles": [a_profile("p1", json!({}), "Alltag")],
                    "active_profile": "p1",
                }),
            );
            window
                .state
                .curve_editor
                .curves
                .choose(Some("c1".to_owned()));
            window.run(2);
            window
        }

        /// Whether the bar's button of this name is off.
        fn off(window: &Window, named: &str) -> bool {
            window.find(Role::Button, named).disabled
        }

        fn name(window: &Window) -> Option<String> {
            window
                .state
                .curve_editor
                .curves
                .curve()
                .map(|curve| curve.name().to_owned())
        }

        fn rename(window: &mut Window) {
            let now = window.state.now;
            window
                .state
                .curve_editor
                .curves
                .rename("c1", "Ganz leise", now);
            window.run(2);
        }

        #[test]
        fn offers_neither_while_nothing_was_done() {
            let window = an_editor_on_the_curve();
            let speech = window.state.speech;
            assert!(off(&window, speech.undo()));
            assert!(off(&window, speech.redo()));
        }

        #[test]
        fn offers_undo_after_a_change_and_redo_once_it_was_taken_back() {
            let mut window = an_editor_on_the_curve();
            let speech = window.state.speech;
            rename(&mut window);
            assert!(!off(&window, speech.undo()));
            assert!(off(&window, speech.redo()));

            window.press(Role::Button, speech.undo());
            assert_eq!(name(&window).as_deref(), Some("Leise"));
            assert!(off(&window, speech.undo()));
            assert!(!off(&window, speech.redo()));

            window.press(Role::Button, speech.redo());
            assert_eq!(name(&window).as_deref(), Some("Ganz leise"));
            assert!(!off(&window, speech.undo()));
            assert!(off(&window, speech.redo()));
        }

        /// The painted lines that end with "…" on the line of the bar's
        /// undo - not the header's search, nor a card's name.
        fn cut(window: &Window) -> Vec<(String, egui::Rect)> {
            let undo = window.find(Role::Button, window.state.speech.undo()).rect;
            window
                .painted()
                .into_iter()
                .filter(|(text, rect)| {
                    text.ends_with('…') && (rect.min.y..=rect.max.y).contains(&undo.center().y)
                })
                .collect()
        }

        /// In the editor of 574 px the window opens with, undo and redo
        /// stand on the name's line, at its far end, and the kinds under
        /// it: the bar takes two lines (decided on 2026-11-21).
        #[test]
        fn undo_and_redo_stand_on_the_name_s_line_at_the_opening_size() {
            let window = an_editor_on_the_curve();
            let speech = window.state.speech;
            let field = window.find(Role::TextInput, speech.curve_name()).rect;
            let undo = window.find(Role::Button, speech.undo()).rect;
            let redo = window.find(Role::Button, speech.redo()).rect;
            let graph = window
                .find(Role::RadioButton, speech.curve_kind("graph"))
                .rect;
            assert!(
                (field.min.y..=field.max.y).contains(&undo.center().y),
                "{field:?} {undo:?}"
            );
            assert!(undo.min.x > field.max.x && redo.min.x > undo.max.x);
            assert!(graph.min.y > field.max.y && graph.min.y > undo.max.y);
            assert_eq!(cut(&window), [], "a short name stands whole");
        }

        /// A name longer than its field is cut with "…" before undo and
        /// redo while it is not typed into, its whole the field's value and
        /// in the tip the pointer opens (decided on 2026-11-21).
        #[test]
        fn a_long_name_is_cut_before_undo_and_redo_with_its_whole_in_the_tip() {
            const LONG: &str = "Gehäuse vorn unten links Mitte";
            let mut window = an_editor_on_the_curve();
            let now = window.state.now;
            window.state.curve_editor.curves.rename("c1", LONG, now);
            window.run(2);
            let speech = window.state.speech;
            let field = window.find(Role::TextInput, speech.curve_name());
            assert_eq!(field.value.as_deref(), Some(LONG));
            let undo = window.find(Role::Button, speech.undo()).rect;
            let cut = cut(&window);
            let [(shown, rect)] = cut.as_slice() else {
                panic!("one name cut: {cut:?}");
            };
            assert!(LONG.starts_with(shown.trim_end_matches('…')), "{shown}");
            assert!(rect.max.x <= field.rect.max.x && rect.max.x < undo.min.x);
            let whole = |window: &Window| {
                window
                    .painted()
                    .iter()
                    .filter(|(text, _)| text == LONG)
                    .count()
            };
            let before = whole(&window);
            window.hover(field.rect.center());
            let until = window.time() + 0.7;
            window.leap_to(until);
            window.run(1);
            assert_eq!(whole(&window), before + 1, "the tip says it whole");
        }

        /// Over a custom sensor the same: a long name is cut with "…"
        /// before undo and redo, on their line.
        #[test]
        fn a_custom_sensor_s_long_name_is_cut_before_undo_and_redo() {
            const LONG: &str =
                "Mittelwert aus dem Prozessor und der Grafikkarte über zehn Sekunden";
            let mut window = an_editor(
                Opening::default(),
                json!({
                    "curves": [a_graph("c1", "Leise", 50.0, "temp/0")],
                    "sensors": { "custom": [{
                        "type": "time_average", "id": "custom/mittel",
                        "name": LONG, "sensor": "temp/0", "window_s": 10
                    }] },
                    "profiles": [a_profile("p1", json!({}), "Alltag")],
                    "active_profile": "p1",
                }),
            );
            window
                .state
                .curve_editor
                .curves
                .choose_sensor(Some("custom/mittel".to_owned()));
            window.run(2);
            let speech = window.state.speech;
            let undo = window.find(Role::Button, speech.undo()).rect;
            let cut = cut(&window);
            let [(shown, rect)] = cut.as_slice() else {
                panic!("the name cut on undo's line: {cut:?} {undo:?}");
            };
            assert!(LONG.starts_with(shown.trim_end_matches('…')), "{shown}");
            assert!(rect.max.x < undo.min.x, "{shown} {rect:?} {undo:?}");
        }

        /// Taken back over the sensor, done again over the curve: one bar at a
        /// time stands in the window, the one over what is on the workbench,
        /// and the undo goes to the curve it changes.
        #[test]
        fn step_through_the_one_document_from_either_bar() {
            let mut window = an_editor_on_the_curve();
            let speech = window.state.speech;
            rename(&mut window);
            window
                .state
                .curve_editor
                .curves
                .choose_sensor(Some("custom/mittel".to_owned()));
            window.run(2);
            assert_eq!(window.state.curve_editor.curves.curve(), None);

            window.press(Role::Button, speech.undo());
            assert_eq!(name(&window).as_deref(), Some("Leise"));
            assert!(!off(&window, speech.redo()));

            window.press(Role::Button, speech.redo());
            assert_eq!(name(&window).as_deref(), Some("Ganz leise"));
            window
                .state
                .curve_editor
                .curves
                .choose_sensor(Some("custom/mittel".to_owned()));
            window.run(2);
            assert!(window.state.curve_editor.curves.custom_sensor().is_some());
            assert!(!off(&window, speech.undo()));
        }
    }
}
