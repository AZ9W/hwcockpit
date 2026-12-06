// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The search field, the tree's two buttons, the kind switches, the
//! grouping and the switch of the hidden sensors over the sensor list
//! (F-050, ADR-0194): the second row of the card's head (`page-layout.md`, 1).
//!
//! A row that wraps, 8 px between its lines and 12 px between its parts, each
//! part in the middle of its line, 4 px under the head's first row. The
//! search field asks for 220 px and takes what its line leaves; a row of
//! choices wider than the card wraps in itself.
//!
//! - **The search field** with its cross (`components/search_field.rs`).
//! - **"Alle aufklappen" and "Alle zuklappen"**, while the tree is the
//!   grouping, 6 px apart; while a search or a kind holds the tree
//!   open they wait in the faint ink and say why.
//! - **The kinds**, one choice of every kind the machine reports and "alle
//!   Arten" (`Choice`: a second press on the chosen kind changes nothing).
//! - **The grouping**, the question in the faint ink at `size::SMALL` before
//!   its answers, 6 px apart.
//! - **The hidden sensors shown again**, while this machine has one: the
//!   tick box with the count, and the mark that explains what hiding does.

use egui::{Id, Rect, Ui, pos2, vec2};

use super::Event;
use super::list::Grouping;
use crate::components::{choice, explain, row_button, search_field, tick};
use crate::look::{Palette, SPACE, size};
use crate::shell::State;
use crate::shell::text::{Face, Text, line_height};

/// What the tools are drawn from.
pub(crate) struct Tools<'a> {
    /// Every kind the machine reports, in the order offered.
    pub(crate) kinds: &'a [String],
    pub(crate) only_kind: Option<&'a str>,
    pub(crate) grouping: Grouping,
    pub(crate) hidden_count: usize,
    pub(crate) hidden_too: bool,
    /// Whether a search or a kind holds the tree open.
    pub(crate) held: bool,
}

/// The parts of the row, in the document's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Search,
    Folds,
    Kinds,
    Grouping,
    HiddenToo,
}

/// The width the search field asks for before its line shares out.
const SEARCH_BASIS: f32 = 220.0;

/// The parts laid in lines of `width`: each with its box. The search field
/// grows into what its line leaves; a part wider than the row is held to
/// it.
fn laid(parts: &[(Part, f32, f32)], width: f32, at: egui::Pos2) -> (Vec<(Part, Rect)>, f32) {
    let gap_x = SPACE[5];
    let gap_y = SPACE[3];
    let mut lines: Vec<Vec<(Part, f32, f32)>> = Vec::new();
    let mut used = 0.0;
    for &(part, wide, tall) in parts {
        let wide = wide.min(width);
        match lines.last_mut() {
            Some(line) if used + gap_x + wide <= width + 0.01 => {
                line.push((part, wide, tall));
                used += gap_x + wide;
            }
            _ => {
                lines.push(vec![(part, wide, tall)]);
                used = wide;
            }
        }
    }
    let mut boxes = Vec::new();
    let mut y = at.y;
    for (index, line) in lines.iter().enumerate() {
        let taken: f32 = line.iter().map(|(_, wide, _)| wide).sum::<f32>()
            + gap_x * f32::from(u16::try_from(line.len().saturating_sub(1)).unwrap_or(0));
        let spare = (width - taken).max(0.0);
        let tall = line.iter().map(|(_, _, tall)| *tall).fold(0.0, f32::max);
        let mut x = at.x;
        for &(part, wide, part_tall) in line {
            let wide = if part == Part::Search {
                wide + spare
            } else {
                wide
            };
            boxes.push((
                part,
                Rect::from_min_size(pos2(x, y + (tall - part_tall) / 2.0), vec2(wide, part_tall)),
            ));
            x += wide + gap_x;
        }
        y += tall;
        if index + 1 < lines.len() {
            y += gap_y;
        }
    }
    (boxes, y - at.y)
}

/// The words of the kind switches: every kind, after "alle Arten".
fn kind_labels(kinds: &[String], state: &State) -> Vec<String> {
    let words = &*state.speech;
    std::iter::once(words.sensors_all_kinds().to_owned())
        .chain(kinds.iter().map(|kind| words.kind_label(kind).to_owned()))
        .collect()
}

/// The answers of the grouping.
fn grouping_labels(state: &State) -> Vec<String> {
    Grouping::ALL
        .iter()
        .map(|grouping| state.speech.sensors_grouping(grouping.word()).to_owned())
        .collect()
}

/// Each part with the width it asks for and how tall it stands.
fn parts(ui: &Ui, width: f32, tools: &Tools<'_>, state: &State) -> Vec<(Part, f32, f32)> {
    let painter = ui.painter();
    let words = &*state.speech;
    let mut parts = vec![(Part::Search, SEARCH_BASIS, search_field::height())];
    if tools.grouping == Grouping::Tree {
        let wide = row_button::width(painter, words.sensors_open_all())
            + SPACE[2]
            + row_button::width(painter, words.sensors_fold_all());
        parts.push((Part::Folds, wide, row_button::height()));
    }
    let kinds = kind_labels(tools.kinds, state);
    let (_, single) = choice::placed(painter, pos2(0.0, 0.0), f32::INFINITY, &kinds);
    let (_, held) = choice::placed(painter, pos2(0.0, 0.0), width, &kinds);
    parts.push((
        Part::Kinds,
        single.width(),
        if single.width() > width {
            held.height()
        } else {
            single.height()
        },
    ));
    let says = Text::new(
        painter,
        words.sensors_group(),
        Face::Body,
        size::SMALL,
        0.0,
        palette_less(),
    );
    let (_, answers) = choice::placed(
        painter,
        pos2(0.0, 0.0),
        f32::INFINITY,
        &grouping_labels(state),
    );
    parts.push((
        Part::Grouping,
        says.width() + SPACE[2] + answers.width(),
        answers.height(),
    ));
    if tools.hidden_count > 0 {
        let wide = tick::width(painter, &words.sensors_hidden_too(tools.hidden_count))
            + SPACE[2]
            + explain::glyph(size::BODY);
        parts.push((
            Part::HiddenToo,
            wide,
            tick::height().max(explain::glyph(size::BODY)),
        ));
    }
    parts
}

/// A colour for text that is only measured.
fn palette_less() -> egui::Color32 {
    egui::Color32::PLACEHOLDER
}

/// Draws the tools from `at`, `width` wide; says how tall they came out.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the tools' place, the search's text, what they offer, and the frame's state; the parts in the document's order"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    at: egui::Pos2,
    width: f32,
    typed: &mut String,
    tools: &Tools<'_>,
    palette: &Palette,
    state: &mut State,
    events: &mut Vec<Event>,
) -> f32 {
    let (boxes, height) = laid(&parts(ui, width, tools, state), width, at);
    let speech = state.speech;
    let words = &*speech;
    for (part, rect) in boxes {
        match part {
            Part::Search => {
                let searched = search_field::show(
                    ui,
                    id.with("search"),
                    rect,
                    typed,
                    words.sensors_search(),
                    words.sensors_search_clear(),
                    palette,
                    state,
                );
                if searched.changed {
                    events.push(Event::Query(typed.clone()));
                }
            }
            Part::Folds => {
                let says = tools.held.then(|| words.sensors_folds_held());
                let open = row_button::show(
                    ui,
                    id.with("open all"),
                    rect.min,
                    words.sensors_open_all(),
                    tools.held,
                    says,
                    palette,
                    state,
                );
                let second = rect.min.x
                    + row_button::width(ui.painter(), words.sensors_open_all())
                    + SPACE[2];
                let fold = row_button::show(
                    ui,
                    id.with("fold all"),
                    pos2(second, rect.min.y),
                    words.sensors_fold_all(),
                    tools.held,
                    says,
                    palette,
                    state,
                );
                if crate::shell::focus::activated(ui, &open, false) && !tools.held {
                    events.push(Event::FoldAll(true));
                }
                if crate::shell::focus::activated(ui, &fold, false) && !tools.held {
                    events.push(Event::FoldAll(false));
                }
            }
            Part::Kinds => {
                let labels = kind_labels(tools.kinds, state);
                let chosen = tools
                    .only_kind
                    .and_then(|only| tools.kinds.iter().position(|kind| kind == only))
                    .map_or(0, |at| at + 1);
                let (picked, _) = choice::show_within(
                    ui,
                    id.with("kinds"),
                    rect.min,
                    rect.width(),
                    &labels,
                    chosen,
                    palette,
                    &mut state.focus,
                );
                // Named by what it chooses (`SENSORS_KIND`), where no
                // question stands before it.
                choice::name(ui, id.with("kinds"), words.sensors_kind());
                if let Some(picked) = picked
                    && picked != chosen
                {
                    events.push(Event::Kind(
                        picked
                            .checked_sub(1)
                            .and_then(|at| tools.kinds.get(at))
                            .cloned(),
                    ));
                }
            }
            Part::Grouping => {
                let painter = ui.painter();
                let says = Text::new(
                    painter,
                    words.sensors_group(),
                    Face::Body,
                    size::SMALL,
                    0.0,
                    palette.ink_faint,
                );
                let line = line_height(size::SMALL);
                says.paint_in_line(
                    painter,
                    pos2(rect.min.x, rect.center().y - line / 2.0),
                    line,
                );
                let labels = grouping_labels(state);
                let chosen = Grouping::ALL
                    .iter()
                    .position(|grouping| *grouping == tools.grouping)
                    .unwrap_or(0);
                let from = rect.min.x + says.width() + SPACE[2];
                let (picked, _) = choice::show_within(
                    ui,
                    id.with("grouping"),
                    pos2(from, rect.min.y),
                    rect.max.x - from,
                    &labels,
                    chosen,
                    palette,
                    &mut state.focus,
                );
                if let Some(picked) = picked
                    && picked != chosen
                    && let Some(grouping) = Grouping::ALL.get(picked)
                {
                    events.push(Event::Grouping(*grouping));
                }
            }
            Part::HiddenToo => {
                let mut on = tools.hidden_too;
                let said = words.sensors_hidden_too(tools.hidden_count);
                let top = rect.center().y - tick::height() / 2.0;
                tick::show(
                    ui,
                    id.with("hidden too"),
                    pos2(rect.min.x, top),
                    &said,
                    &mut on,
                    palette,
                    state,
                );
                if on != tools.hidden_too {
                    events.push(Event::HiddenToo(on));
                }
                let glyph = explain::glyph(size::BODY);
                let x = rect.min.x + tick::width(ui.painter(), &said) + SPACE[2];
                explain::show(
                    ui,
                    id.with("hidden why"),
                    pos2(x, rect.center().y - glyph / 2.0),
                    size::BODY,
                    &explain::Says::about(
                        &*state.speech,
                        state.speech.sensors_hidden_why(),
                        state.speech.sensors_show_hidden(),
                    ),
                    palette,
                    &mut state.focus,
                );
            }
        }
    }
    height
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Measured in the mock on 2026-10-30 at 1240 by 760: the search field
    /// and the tree's buttons on the first line, the field growing to
    /// 725.59 px; the kinds on the second, the grouping on the third.
    #[test]
    fn the_parts_wrap_into_lines_and_the_field_takes_what_its_line_leaves() {
        let parts = [
            (Part::Search, SEARCH_BASIS, 30.297),
            (Part::Folds, 209.41, 25.39),
            (Part::Kinds, 803.70, 25.39),
            (Part::Grouping, 290.08, 25.39),
        ];
        let (boxes, height) = laid(&parts, 947.0, pos2(247.0, 139.98));
        let at = |part: Part| {
            boxes
                .iter()
                .find(|(each, _)| *each == part)
                .map(|(_, rect)| *rect)
                .expect("laid")
        };
        assert!((at(Part::Search).width() - 725.59).abs() < 0.01);
        assert!((at(Part::Folds).min.x - 984.59).abs() < 0.01);
        assert!((at(Part::Folds).min.y - 142.44).abs() < 0.01);
        assert!((at(Part::Kinds).min.y - 178.28).abs() < 0.01);
        assert!((at(Part::Grouping).min.y - 211.67).abs() < 0.01);
        assert!((height - 97.08).abs() < 0.01);
    }
}
