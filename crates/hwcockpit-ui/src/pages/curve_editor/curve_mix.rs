// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The panel of a mix curve: which function combines its
//! inputs, and which curves those inputs are, in order (F-012). No unit
//! switch: a mix reads its inputs, which carry their own.
//!
//! - **The inputs** are a row each: the curve's name - its identifier where
//!   the draft has no such curve any more, so that a refusal naming it stays
//!   readable -, up and down as arrows with their tips, and "Entfernen",
//!   never switched off. The order is part of the meaning for a difference,
//!   so an input moves a place at a time ([`moved`]).
//! - **Adding one** is two steps: the select chooses, "Hinzufügen" takes the
//!   chosen curve in and puts the select back to its dash. Itself and the
//!   curves already taken are not offered ([`addable`]); at eight inputs the
//!   select and the button are off, and the mark beside them and the hint under
//!   them say why (ADR-0051).
//! - Under the list: that the order counts, for a difference; that fewer
//!   than two inputs are refused, in the colour of something unfinished.

use egui::{Id, Rect, Ui, pos2, vec2};
use hwcockpit_config::{CurveDef, MixOperation};

use super::form::{self, CONTROL_LINE, Column, HINT_GAP, LINE_GAP};
use super::parameters::{Asked, Ctx};
use crate::components::clipped::Clipped;
use crate::components::explain;
use crate::components::minor::Minor;
use crate::components::select::{self, Select};
use crate::curves::MAX_MIX_INPUTS;
use crate::look::{self, size};
use crate::shell::State;
use crate::shell::text::Face;

/// Every operation a mix can be built from, in the select's order
/// (`OPERATIONS`).
pub(crate) const OPERATIONS: [(MixOperation, &str); 5] = [
    (MixOperation::Max, "max"),
    (MixOperation::Min, "min"),
    (MixOperation::Average, "average"),
    (MixOperation::Sum, "sum"),
    (MixOperation::Subtract, "subtract"),
];

/// The mix with another operation.
pub(crate) fn with_operation(curve: &CurveDef, next: MixOperation) -> Option<CurveDef> {
    let mut changed = curve.clone();
    let CurveDef::Mix { operation, .. } = &mut changed else {
        return None;
    };
    *operation = next;
    Some(changed)
}

/// The mix with another list of inputs.
pub(crate) fn with_inputs(curve: &CurveDef, next: Vec<String>) -> Option<CurveDef> {
    let mut changed = curve.clone();
    let CurveDef::Mix { curves, .. } = &mut changed else {
        return None;
    };
    *curves = next;
    Some(changed)
}

/// What an input is called, or its identifier where nothing answers to
/// it.
pub(crate) fn input_name(id: &str, all: &[&CurveDef]) -> String {
    all.iter()
        .find(|each| each.id() == id)
        .map_or_else(|| id.to_owned(), |each| each.name().to_owned())
}

/// The curves the mix could still take in (`addable`): itself and its
/// inputs left out.
pub(crate) fn addable<'a>(curve: &CurveDef, all: &[&'a CurveDef]) -> Vec<&'a CurveDef> {
    let CurveDef::Mix { id, curves, .. } = curve else {
        return Vec::new();
    };
    all.iter()
        .copied()
        .filter(|each| each.id() != id && !curves.iter().any(|input| input == each.id()))
        .collect()
}

/// Whether the mix has as many inputs as the service takes (`full`).
pub(crate) fn full(curve: &CurveDef) -> bool {
    matches!(curve, CurveDef::Mix { curves, .. } if curves.len() >= MAX_MIX_INPUTS)
}

/// The inputs with one swapped with its neighbour; nothing
/// for a move off either end.
pub(crate) fn moved(inputs: &[String], index: usize, up: bool) -> Option<Vec<String>> {
    let other = if up { index.checked_sub(1)? } else { index + 1 };
    if index >= inputs.len() || other >= inputs.len() {
        return None;
    }
    let mut next = inputs.to_vec();
    next.swap(index, other);
    Some(next)
}

/// The mix with the chosen curve taken in: nothing where
/// nothing is chosen, the mix is full, or the choice is no longer on offer.
pub(crate) fn added(curve: &CurveDef, all: &[&CurveDef], chosen: &str) -> Option<CurveDef> {
    let CurveDef::Mix { curves, .. } = curve else {
        return None;
    };
    if chosen.is_empty()
        || full(curve)
        || !addable(curve, all).iter().any(|each| each.id() == chosen)
    {
        return None;
    }
    let mut next = curves.clone();
    next.push(chosen.to_owned());
    with_inputs(curve, next)
}

/// Draws the panel from `top`; says where it ends.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the panel's rows in the document's order"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    column: Column,
    top: f32,
    curve: &CurveDef,
    all: &[&CurveDef],
    ctx: &Ctx<'_>,
    state: &mut State,
    asked: &mut Vec<Asked>,
) -> f32 {
    let CurveDef::Mix {
        operation, curves, ..
    } = curve
    else {
        return top;
    };
    let words = ctx.words;
    let palette = ctx.palette;
    let (left, width) = (column.inner_left(), column.inner_width());
    let right = left + width;
    let painter = ui.painter();
    let y = top;

    // The function.
    let line = column.field(ui, y, false, palette);
    form::name(ui, words.mix_function(), left, line + 1.85, palette);
    let names: Vec<String> = OPERATIONS
        .iter()
        .map(|(_, word)| words.mix_operation(word).to_owned())
        .collect();
    let chosen = OPERATIONS
        .iter()
        .position(|(each, _)| each == operation)
        .unwrap_or(0);
    let wide = select::width(painter, &names, 0.6 * width);
    let rect = Rect::from_min_size(pos2(right - wide, line), vec2(wide, select::HEIGHT));
    if let Some(picked) = select::show_kept(
        ui,
        id.with("operation"),
        rect,
        &Select {
            names: &names,
            chosen,
            enabled: true,
            groups: &[],
        },
        palette,
        &mut state.focus,
    ) && picked != chosen
        && let Some((next, _)) = OPERATIONS.get(picked)
        && let Some(next) = with_operation(curve, *next)
    {
        asked.push(Asked::Curve(next));
    }
    let y = line + CONTROL_LINE + form::FIELD_Y;

    // The inputs.
    let mut line = column.field(ui, y, true, palette);
    let label = crate::shell::text::Text::new(
        painter,
        words.mix_inputs(),
        Face::Body,
        size::BODY,
        0.0,
        palette.ink_dim,
    );
    label.paint_in_line(painter, pos2(left, line), form::body_line());
    line += form::body_line() + LINE_GAP;
    let gap = look::SPACE[2];
    for (index, input) in curves.iter().enumerate() {
        if index > 0 {
            line += LINE_GAP;
        }
        let name = input_name(input, all);
        // Named with what they move or take away.
        let up = Minor::new(painter, "↑", palette)
            .mono(painter, palette)
            .says(words.move_up())
            .named(&format!("{}: {name}", words.move_up()));
        let down = Minor::new(painter, "↓", palette)
            .mono(painter, palette)
            .says(words.move_down())
            .named(&format!("{}: {name}", words.move_down()));
        let remove = Minor::new(painter, words.remove(), palette)
            .hot_edged(palette.bad)
            .named(&format!("{}: {name}", words.remove()));
        let remove_x = right - remove.width();
        let down_x = remove_x - gap - down.width();
        let up_x = down_x - gap - up.width();
        let room = up_x - look::SPACE[4] - left;
        let cut = Clipped::new(
            painter,
            &name,
            Face::Body,
            size::BODY,
            0.0,
            palette.ink_dim,
            room,
        );
        let body = form::body_line();
        let top = line + (CONTROL_LINE - body) / 2.0;
        cut.show(
            ui,
            id.with(("name", index)),
            left,
            top + cut.text.baseline_in(body),
            body,
            palette,
            state,
        );
        if up.show(
            ui,
            id.with(("up", index)),
            pos2(up_x, line),
            index > 0,
            palette,
            state,
        ) && let Some(next) = moved(curves, index, true)
            && let Some(next) = with_inputs(curve, next)
        {
            asked.push(Asked::Curve(next));
        }
        if down.show(
            ui,
            id.with(("down", index)),
            pos2(down_x, line),
            index + 1 < curves.len(),
            palette,
            state,
        ) && let Some(next) = moved(curves, index, false)
            && let Some(next) = with_inputs(curve, next)
        {
            asked.push(Asked::Curve(next));
        }
        if remove.show(
            ui,
            id.with(("remove", index)),
            pos2(remove_x, line),
            true,
            palette,
            state,
        ) {
            let next = curves
                .iter()
                .enumerate()
                .filter(|(at, _)| *at != index)
                .map(|(_, each)| each.clone())
                .collect();
            if let Some(next) = with_inputs(curve, next) {
                asked.push(Asked::Curve(next));
            }
        }
        line += CONTROL_LINE;
    }

    // One more: the select chooses, the button acts.
    line += LINE_GAP;
    let is_full = full(curve);
    form::name(ui, words.add_input(), left, line + 1.85, palette);
    // Kept with the window's state beside the page's, not in egui's memory, so
    // that it outlasts a window closed to the tray (ADR-0226) - and the frame,
    // which the page draws with its own state taken out of the window's; only
    // while the curve still offers it.
    let offered = addable(curve, all);
    let mut chosen: String = state
        .curve_picks
        .mix_inputs
        .get(curve.id())
        .filter(|chosen| offered.iter().any(|each| each.id() == chosen.as_str()))
        .cloned()
        .unwrap_or_default();
    let add = Minor::new(painter, words.add_word(), palette);
    let mut end = right;
    if is_full {
        let glyph = explain::glyph(size::BODY);
        explain::show_end(
            ui,
            id.with("full"),
            pos2(end - glyph, line + (CONTROL_LINE - glyph) / 2.0),
            size::BODY,
            &explain::Says::plain(words, words.too_many_inputs()),
            palette,
            &mut state.focus,
        );
        end -= glyph + look::SPACE[4];
    }
    let add_x = end - add.width();
    let mut names = vec!["–".to_owned()];
    names.extend(offered.iter().map(|each| each.name().to_owned()));
    let at = offered
        .iter()
        .position(|each| each.id() == chosen)
        .map_or(0, |at| at + 1);
    let wide = select::width(painter, &names, 0.6 * width);
    let rect = Rect::from_min_size(
        pos2(add_x - look::SPACE[4] - wide, line),
        vec2(wide, select::HEIGHT),
    );
    if let Some(picked) = select::show_kept(
        ui,
        id.with("add"),
        rect,
        &Select {
            names: &names,
            chosen: at,
            enabled: !is_full,
            groups: &[],
        },
        palette,
        &mut state.focus,
    ) {
        chosen = picked
            .checked_sub(1)
            .and_then(|at| offered.get(at))
            .map_or_else(String::new, |each| each.id().to_owned());
    }
    if add.show(
        ui,
        id.with("take"),
        pos2(add_x, line),
        !is_full && !chosen.is_empty(),
        palette,
        state,
    ) {
        if let Some(next) = added(curve, all, &chosen) {
            asked.push(Asked::Curve(next));
        }
        chosen.clear();
    }
    if chosen.is_empty() {
        state.curve_picks.mix_inputs.remove(curve.id());
    } else {
        state
            .curve_picks
            .mix_inputs
            .insert(curve.id().to_owned(), chosen);
    }
    line += CONTROL_LINE;

    // What is true of the list.
    if *operation == MixOperation::Subtract {
        line += HINT_GAP;
        line += form::hint(
            ui,
            words.order_matters(),
            left,
            width,
            line,
            palette.ink_faint,
        );
    }
    if curves.len() < 2 {
        line += HINT_GAP;
        line += form::hint(ui, words.too_few_inputs(), left, width, line, palette.warn);
    } else if is_full {
        line += HINT_GAP;
        line += form::hint(
            ui,
            words.too_many_inputs(),
            left,
            width,
            line,
            palette.ink_faint,
        );
    }
    line + form::FIELD_Y
}

#[cfg(test)]
mod tests {
    use super::*;

    fn curve(json: serde_json::Value) -> CurveDef {
        serde_json::from_value(json).expect("a curve")
    }

    fn mix(inputs: &[&str]) -> CurveDef {
        curve(serde_json::json!({
            "type": "mix", "id": "m1", "name": "Beides", "profile": "p1",
            "operation": "max", "curves": inputs
        }))
    }

    fn others() -> Vec<CurveDef> {
        vec![
            curve(
                serde_json::json!({ "type": "mix", "id": "a", "name": "Prozessor",
                "profile": "p1", "operation": "max", "curves": [] }),
            ),
            curve(
                serde_json::json!({ "type": "mix", "id": "b", "name": "Grafik",
                "profile": "p1", "operation": "max", "curves": [] }),
            ),
        ]
    }

    /// A curve is taken in only once it is
    /// chosen and the button pressed, itself and the inputs not offered.
    #[test]
    fn an_input_is_taken_in_by_the_button_and_not_by_the_choice() {
        let mine = mix(&["a"]);
        let rest = others();
        let all: Vec<&CurveDef> = std::iter::once(&mine).chain(rest.iter()).collect();
        let offered: Vec<&str> = addable(&mine, &all).iter().map(|each| each.id()).collect();
        assert_eq!(offered, ["b"]);
        assert_eq!(added(&mine, &all, ""), None);
        assert_eq!(added(&mine, &all, "a"), None);
        let next = added(&mine, &all, "b").expect("taken in");
        let CurveDef::Mix { curves, .. } = next else {
            panic!("a mix");
        };
        assert_eq!(curves, ["a", "b"]);
    }

    /// At eight inputs nothing more is taken in.
    #[test]
    fn a_full_mix_takes_nothing_more() {
        let names: Vec<String> = (0..8).map(|at| format!("c{at}")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let mine = mix(&refs);
        assert!(full(&mine));
        let rest = others();
        let all: Vec<&CurveDef> = std::iter::once(&mine).chain(rest.iter()).collect();
        assert_eq!(added(&mine, &all, "b"), None);
    }

    /// An input moves a place at a time and never off either end; one the
    /// draft no longer has is named by its identifier.
    #[test]
    fn inputs_move_a_place_at_a_time() {
        let inputs = vec!["a".to_owned(), "b".to_owned(), "c".to_owned()];
        assert_eq!(moved(&inputs, 0, true), None);
        assert_eq!(moved(&inputs, 2, false), None);
        assert_eq!(
            moved(&inputs, 1, true),
            Some(vec!["b".to_owned(), "a".to_owned(), "c".to_owned()])
        );
        let rest = others();
        let all: Vec<&CurveDef> = rest.iter().collect();
        assert_eq!(input_name("a", &all), "Prozessor");
        assert_eq!(input_name("gone", &all), "gone");
        let next = with_operation(&mix(&["a"]), MixOperation::Subtract).expect("changed");
        assert_eq!(
            serde_json::to_value(&next).expect("json")["operation"],
            serde_json::json!("subtract")
        );
    }

    /// The select and the button, on the panel mounted alone (`a_panel`): a
    /// mix of "Prozessor",
    /// in a draft that holds "Grafik" as well.
    mod mounted {
        use egui::Role;

        use super::*;
        use crate::pages::curve_editor::parameters::mounted::{COLUMN, Draw, Mounted, Panel};
        use crate::words::locale::Locale;

        fn a_panel() -> Mounted<Asked> {
            let curve = mix(&["a"]);
            let all: Vec<CurveDef> = std::iter::once(curve.clone()).chain(others()).collect();
            let mut draw: Box<Draw<'static, _>> = Box::new(
                move |ui: &Ui, ctx: &Ctx<'_>, state: &mut State, asked: &mut Vec<Asked>| {
                    let refs: Vec<&CurveDef> = all.iter().collect();
                    show(
                        ui,
                        Id::NULL.with("mix"),
                        COLUMN,
                        20.0,
                        &curve,
                        &refs,
                        ctx,
                        state,
                        asked,
                    );
                },
            );
            let panel = Panel::open(Locale::restore(Some("de"), None, "de-DE"), &mut draw);
            (panel, draw)
        }

        /// The select that chooses what to add: the box whose value is the
        /// dash while nothing is chosen.
        fn the_select(panel: &Panel<Asked>) -> String {
            panel
                .every()
                .into_iter()
                .rfind(|said| said.role == Role::ComboBox)
                .and_then(|said| said.value)
                .unwrap_or_default()
        }

        /// "Grafik" picked in it: the box pressed open, the option pressed.
        fn pick(panel: &mut Panel<Asked>, draw: &mut Draw<'_, Asked>, name: &str) {
            let select = panel
                .every()
                .into_iter()
                .rfind(|said| said.role == Role::ComboBox)
                .expect("the select");
            panel.press_at(select.rect.center(), draw);
            let option = panel
                .every()
                .into_iter()
                .find(|said| said.role == Role::ListBoxOption && said.name == name)
                .unwrap_or_else(|| panic!("no option {name} in {:#?}", panel.every()));
            panel.press_at(option.rect.center(), draw);
        }

        #[test]
        fn takes_nothing_in_when_an_option_is_chosen() {
            let (mut panel, mut draw) = a_panel();
            pick(&mut panel, &mut draw, "Grafik");
            assert_eq!(the_select(&panel), "Grafik");
            assert_eq!(panel.asked.len(), 0);
        }

        #[test]
        fn offers_the_button_only_once_something_is_chosen() {
            let (mut panel, mut draw) = a_panel();
            let add = panel.speech().add_word();
            assert!(panel.control(add).disabled);
            pick(&mut panel, &mut draw, "Grafik");
            assert!(!panel.control(add).disabled);
        }

        #[test]
        fn goes_back_to_nothing_chosen_after_adding() {
            let (mut panel, mut draw) = a_panel();
            pick(&mut panel, &mut draw, "Grafik");
            let add = panel.speech().add_word();
            panel.press(add, &mut draw);
            let taken: Vec<Vec<String>> = panel
                .asked
                .iter()
                .filter_map(|asked| match asked {
                    Asked::Curve(CurveDef::Mix { curves, .. }) => Some(curves.clone()),
                    _ => None,
                })
                .collect();
            assert_eq!(taken, [["a", "b"]]);
            assert_eq!(the_select(&panel), "–");
        }
    }
}
