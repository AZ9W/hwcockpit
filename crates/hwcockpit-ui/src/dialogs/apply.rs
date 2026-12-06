// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The confirmation that waits.
//!
//! A modal question of two buttons over a scrim, in the window's one dialog
//! frame (`shell.rs`): the warning's glyph and the heading, the sentence
//! under it, and at the foot the quiet button and the accented one - or
//! three, a plain one between them ([`show_three`]), the dialog then as wide
//! as its foot needs and the foot in rows where the window is too narrow
//! for one. It waits for as long as it takes (ADR-0038); Escape does
//! what the quiet button does, and nothing here reverts anything - the
//! dialog says which button was pressed. A press beside it, on the scrim,
//! is no answer.
//!
//! The keyboard lands on the first button as it opens, the first control
//! of the dialog, stays inside while it
//! stands, and goes back to what held it afterwards - to the page's
//! heading where that is gone or refuses it by then, which
//! the shell's trap does.
//!
//! Drawn by the curve editor (the question after a stored document and the
//! question before storing, ADR-0039, and the questions before a profile or
//! a curve goes, ADR-0193) and the outputs' page. The other callers - the
//! import, closing the window with a draft - come with them.
//!
//! To a screen reader (`shell/access.rs`) the dialog is named by its heading
//! and described by its body.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{Id, Rect, Ui, pos2, vec2};

use super::shell::{self, Action, Spec};
use crate::look::{self, Palette, size};
use crate::shell::State;
use crate::shell::icons::{self, Icon};
use crate::shell::text::{Face, line_height, wrapped};

/// How wide the dialog is.
const WIDTH: f32 = 420.0;

/// The glyph's size and the gap after it (16 px, 8 px), and the room under
/// the head (8 px).
const GLYPH: f32 = 16.0;
const HEAD_GAP: f32 = look::SPACE[3];

/// The room over the foot (16 px).
const FOOT_ABOVE: f32 = look::SPACE[7];

/// What the dialog asks, and its two buttons.
pub(crate) struct Question<'a> {
    pub(crate) heading: &'a str,
    pub(crate) body: &'a str,
    /// The decision in favour, accented.
    pub(crate) confirm: &'a str,
    /// The decision against.
    pub(crate) cancel: &'a str,
}

/// Which button was pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Answer {
    Keep,
    Revert,
}

/// Which of three buttons was pressed ([`show_three`]): the accented one,
/// the plain one between, or the quiet one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Three {
    Confirm,
    Beside,
    Cancel,
}

/// Draws the dialog over the window; says which button was pressed, or
/// Escape, which is the quiet button.
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    question: &Question<'_>,
    palette: &Palette,
    state: &mut State,
) -> Option<Answer> {
    match ask(ui, id, question, None, palette, state)? {
        Three::Cancel => Some(Answer::Revert),
        Three::Confirm | Three::Beside => Some(Answer::Keep),
    }
}

/// The same with a third decision, `beside`, a plain button between the
/// quiet one and the accented one; says which of the three was pressed, or
/// Escape, which is the quiet button.
pub(crate) fn show_three(
    ui: &Ui,
    id: Id,
    question: &Question<'_>,
    beside: &str,
    palette: &Palette,
    state: &mut State,
) -> Option<Three> {
    ask(ui, id, question, Some(beside), palette, state)
}

/// The foot's buttons in rows that fit `inner`, in their order, each row
/// as many as fit after the one before: the index each row ends before.
fn rows_of(widths: &[f32], inner: f32) -> Vec<usize> {
    let mut ends = Vec::new();
    let mut taken = 0.0;
    for (index, width) in widths.iter().enumerate() {
        if taken > 0.0 && taken + shell::FOOT_GAP + width > inner {
            ends.push(index);
            taken = *width;
        } else if taken > 0.0 {
            taken += shell::FOOT_GAP + width;
        } else {
            taken = *width;
        }
    }
    ends.push(widths.len());
    ends
}

/// The dialog with two buttons, or with `beside` as a third.
fn ask(
    ui: &Ui,
    id: Id,
    question: &Question<'_>,
    beside: Option<&str>,
    palette: &Palette,
    state: &mut State,
) -> Option<Three> {
    let screen = ui.ctx().content_rect();
    let painter = ui.painter();
    // The quiet button, the plain one between where there is one, and the
    // accented one, in the order Tab reaches them.
    let mut actions = vec![(id.with("cancel"), Action::plain(question.cancel))];
    if let Some(beside) = beside {
        actions.push((id.with("beside"), Action::plain(beside)));
    }
    actions.push((id.with("confirm"), Action::primary(question.confirm)));
    let widths: Vec<f32> = actions
        .iter()
        .map(|(_, action)| shell::action_width(painter, action))
        .collect();
    let foot = widths.iter().sum::<f32>() + crate::shell::gaps(widths.len(), shell::FOOT_GAP);
    let width = WIDTH.max(shell::width_for(foot));
    let (_, inner) = shell::widths(screen, width);
    let rows = rows_of(&widths, inner);
    let head_line = line_height(size::HEAD);
    let body_line = line_height(size::BODY);
    let heading = wrapped(
        painter,
        question.heading,
        Face::Semibold,
        size::HEAD,
        palette.ink,
        inner - GLYPH - HEAD_GAP,
        0.0,
    );
    let body = wrapped(
        painter,
        question.body,
        Face::Body,
        size::BODY,
        palette.ink_dim,
        inner,
        0.0,
    );
    #[expect(clippy::cast_precision_loss, reason = "a few lines, a row or two")]
    let content = head_line * heading.len().max(1) as f32
        + HEAD_GAP
        + body_line * body.len() as f32
        + FOOT_ABOVE
        + shell::action_height() * rows.len() as f32
        + crate::shell::gaps(rows.len(), shell::FOOT_GAP);
    let dialog = shell::open(
        ui,
        id,
        Spec {
            width,
            alert: true,
            fractional: true,
        },
        content,
        palette,
        &mut state.focus,
    );
    let left = dialog.inner.min.x;
    let mut y = dialog.inner.min.y;
    // Named by its heading, described by its body.
    dialog.name(question.heading);
    dialog.describe(question.body);
    // The head: the glyph in the middle of the heading's first line.
    icons::paint(
        &dialog.sheet,
        Icon::Warning,
        Rect::from_min_size(
            pos2(left, y + (head_line - GLYPH) / 2.0),
            vec2(GLYPH, GLYPH),
        ),
        palette.warn,
    );
    for line in &heading {
        line.paint_in_line(&dialog.painter, pos2(left + GLYPH + HEAD_GAP, y), head_line);
        y += head_line;
    }
    y += HEAD_GAP;
    for line in &body {
        line.paint_in_line(&dialog.painter, pos2(left, y), body_line);
        y += body_line;
    }
    y += FOOT_ABOVE;
    // The foot, at its right end: the quiet button, then the accented one -
    // in rows where the window is too narrow for one.
    let mut pressed = None;
    let mut from = 0;
    for end in rows {
        if let Some(at) = dialog.foot(y, &actions[from..end], palette, &mut state.focus) {
            pressed = Some(from + at);
        }
        y += shell::action_height() + shell::FOOT_GAP;
        from = end;
    }
    let last = actions.len() - 1;
    match pressed {
        Some(0) => Some(Three::Cancel),
        Some(at) if at == last => Some(Three::Confirm),
        Some(_) => Some(Three::Beside),
        None if dialog.let_go(&state.focus) => Some(Three::Cancel),
        None => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "lays the foot in one row where it fits, and in rows in its order
    /// where it does not".
    #[test]
    fn the_foot_stands_in_one_row_where_it_fits_and_in_rows_where_not() {
        let gap = shell::FOOT_GAP;
        assert_eq!(rows_of(&[100.0, 150.0, 160.0], 410.0 + 2.0 * gap), [3]);
        assert_eq!(rows_of(&[100.0, 150.0, 160.0], 400.0), [2, 3]);
        assert_eq!(rows_of(&[100.0, 150.0, 160.0], 200.0), [1, 2, 3]);
        assert_eq!(rows_of(&[100.0, 150.0], 90.0), [1, 2]);
    }
}

/// The question on the window against the made-up service
/// (`testing.rs`): the question after a curve is stored, raised from the
/// curve editor's "Übernehmen" with the keyboard.
#[cfg(test)]
#[cfg(feature = "mock")]
mod in_the_window {
    use egui::Key;
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;

    use crate::testing::Opening;
    use crate::words::Speech;

    /// "is on the page's heading where what raised it has gone": once the
    /// draft is stored, the bar with "Übernehmen" goes with its changes, so
    /// the keyboard goes to the page's heading as the question closes
    /// (`shell/focus.rs`).
    #[test]
    fn the_keyboard_goes_to_the_heading_where_what_raised_it_has_gone() {
        let words = Speech::default();
        let mut window = Opening::default()
            .page("rules/profiles-and-curves")
            .size(1240.0, 1200.0)
            .open();
        window.answer_from_mock();
        window.press(Role::Button, "CPU");
        window
            .get_by_role_and_label(Role::Slider, "Stützpunkt 3 von 5")
            .focus();
        window.step();
        // A run of keys ends with a key that is not an arrow; the draft
        // takes it then.
        let point =
            |window: &crate::testing::Window| window.find(Role::Slider, "Stützpunkt 3 von 5").value;
        let before = point(&window);
        window.key(Key::ArrowUp);
        window.key(Key::Tab);
        window.run(2);
        assert_ne!(point(&window), before);
        assert!(!window.find(Role::Button, words.apply()).disabled);
        window
            .get_by_role_and_label(Role::Button, words.apply())
            .focus();
        window.step();
        window.key(Key::Enter);
        window.answer_from_mock();
        window.run(3);
        assert!(window.try_find(Role::Button, words.keep()).is_some());
        window
            .get_by_role_and_label(Role::Button, words.keep())
            .focus();
        window.step();
        window.key(Key::Enter);
        window.run(4);
        assert!(window.try_find(Role::Button, words.keep()).is_none());
        // Stored, the draft has no changes left: the bar with "Übernehmen"
        // is gone with them, or its button refuses a press.
        assert!(
            window
                .try_find(Role::Button, words.apply())
                .is_none_or(|apply| apply.disabled)
        );
        let at = window
            .focused()
            .unwrap_or_else(|| panic!("the keyboard somewhere: {:#?}", window.spoken()));
        assert_eq!((at.role, at.level), (Role::Heading, Some(1)), "{at:?}");
    }
}

/// The question on the window against the made-up
/// service (`testing.rs`): the question after a curve is applied, raised
/// from the keyboard - the third point of "CPU" moved up twice from the
/// keyboard and "Übernehmen" pressed -, its keyboard, its three ways out,
/// and the edit a take-back leaves one Ctrl+Y away (ADR-0242). Where the
/// question is not asked at all, a store heard nowhere yet, is held by the
/// curve editor's own cases (`pages/curve_editor.rs`). The outputs page's
/// three cases are held by
/// `a_change_of_behaviour_is_stored_asked_about_and_taken_back`
/// (`pages/control.rs`) and the shell's own focus tests.
#[cfg(test)]
#[cfg(feature = "mock")]
mod as_asked {
    use egui::accesskit::Role;
    use egui::{Key, Modifiers, pos2};
    use egui_kittest::kittest::Queryable;

    use crate::shell::route::Page;
    use crate::testing::{Opening, Widget, Window};

    const POINT: &str = "Stützpunkt 3 von 5";
    const STORED: &str = "62 °C, 38 Prozent";
    const MOVED: &str = "62 °C, 40 Prozent";
    const QUESTION: &str = "Kurve „CPU“ ist aktiv – behalten?";
    /// The question's role: an alert dialog.
    const QUESTIONED: Role = Role::AlertDialog;

    fn point(window: &Window) -> Option<String> {
        window.find(Role::Slider, POINT).value
    }

    /// The curve moved and applied, the question standing.
    fn applied() -> Window {
        let mut window = Opening::default()
            .page("rules/profiles-and-curves")
            .size(1240.0, 1200.0)
            .open();
        window.answer_from_mock();
        window.press(Role::Button, "CPU");
        assert_eq!(point(&window).as_deref(), Some(STORED));
        window.get_by_role_and_label(Role::Slider, POINT).focus();
        window.step();
        window.key(Key::ArrowUp);
        window.key(Key::ArrowUp);
        assert_eq!(point(&window).as_deref(), Some(MOVED));
        // A run of keys ends with a key that is not an arrow; the draft
        // takes it then.
        window.key(Key::Tab);
        window.run(2);
        window.press(Role::Button, window.state.speech.apply());
        window.answer_from_mock();
        window.run(3);
        assert!(window.try_find(QUESTIONED, QUESTION).is_some());
        window
    }

    /// Whether the keyboard is on something the question holds.
    fn inside(window: &Window) -> bool {
        let held = window.under(QUESTIONED, QUESTION);
        window.focused().is_some_and(|on| held.contains(&on))
    }

    /// Where the keyboard is once the question has gone: on the page's
    /// heading, the curve's name, and the next Tab stays in the page.
    fn landed(window: &mut Window) {
        let on = window
            .focused()
            .unwrap_or_else(|| panic!("the keyboard somewhere: {:#?}", window.spoken()));
        assert_eq!(
            (on.role, on.level, on.name.as_str()),
            (Role::Heading, Some(1), "CPU")
        );
        window.key(Key::Tab);
        let next = window
            .focused()
            .unwrap_or_else(|| panic!("Tab went somewhere"));
        assert_ne!(next.role, Role::Main);
        assert!(window.under(Role::Main, "").contains(&next), "{next:?}");
    }

    /// A take-back stored as the service stores it: the made-up service
    /// keeps nothing a page stored and would refuse the second store as a
    /// conflict, so it is answered here at the next revision, the bridge
    /// having read it back first (`serve_the_window` in `bridge.rs`).
    fn stored_by_hand(window: &mut Window) {
        for request in window.asked() {
            if request.method != "config.put" {
                window.state.requests.put_back(request);
                continue;
            }
            let base = request.params["base_revision"].as_u64().unwrap_or_default();
            let mut config: hwcockpit_config::Config =
                serde_json::from_value(request.params["config"].clone())
                    .unwrap_or_else(|refused| panic!("a configuration: {refused}"));
            config.revision = base + 1;
            crate::pages::curve_editor::on_the_page::stored(window, config);
            window.answer(
                request.reply,
                &Ok(serde_json::json!({ "revision": base + 1 })),
            );
        }
    }

    /// The question gone, the point standing at `value`, and no
    /// "Übernehmen" left to press.
    fn gone(window: &mut Window, value: &str) {
        stored_by_hand(window);
        window.answer_from_mock();
        window.run(4);
        assert!(window.try_find(QUESTIONED, QUESTION).is_none());
        assert_eq!(point(window).as_deref(), Some(value));
        let apply = window.state.speech.apply();
        assert!(
            window
                .try_find(Role::Button, apply)
                .is_none_or(|it| it.disabled)
        );
    }

    /// "the question after applying a curve is modal and lies over
    /// everything": nothing of the page lies over it, and a press beside
    /// it - in the window's corner, and on the side bar's "Übersicht" - is
    /// the backdrop's: the question stands, the page stays. The dialog is
    /// told with the scrim's box, the whole window, so a point in the
    /// window's corner belongs to the dialog.
    #[test]
    fn the_question_is_modal_and_lies_over_everything() {
        let mut window = applied();
        let dialog = window.find(QUESTIONED, QUESTION).rect;
        let (sampled, covered) = window.cover_of(dialog);
        assert!(sampled > 50, "{sampled}");
        assert_eq!(covered, []);
        let corner = pos2(12.0, window.size().y - 12.0);
        assert!(dialog.contains(corner), "{dialog:?}");
        window.press_at(corner);
        let overview = window.find(Role::Link, "Übersicht").rect;
        window.press_at(overview.center());
        assert!(window.try_find(QUESTIONED, QUESTION).is_some());
        assert_eq!(window.state.route.page(), Page::Curves);
        assert_eq!(point(&window).as_deref(), Some(MOVED));
    }

    /// "the question holds the keyboard until it is answered": it opens
    /// with the keyboard inside, Tab and Shift+Tab never leave it, and a
    /// link behind it cannot be given the keyboard.
    #[test]
    fn the_question_holds_the_keyboard_until_it_is_answered() {
        let mut window = applied();
        assert!(inside(&window), "{:?}", window.focused());
        for shift in [false, false, false, false, true, true, true] {
            let held = if shift {
                Modifiers::SHIFT
            } else {
                Modifiers::NONE
            };
            window.key_with(held, Key::Tab);
            assert!(inside(&window), "shift {shift}: {:?}", window.focused());
        }
        window
            .get_by_role_and_label(Role::Link, "Übersicht")
            .focus();
        window.step();
        let on: Option<Widget> = window.focused();
        assert!(
            on.as_ref().is_none_or(|on| on.name != "Übersicht"),
            "{on:?}"
        );
        assert!(window.try_find(QUESTIONED, QUESTION).is_some());
    }

    /// "Escape takes the change back, closes the question and leaves the
    /// focus on the page's heading".
    #[test]
    fn escape_takes_the_change_back_and_lands_on_the_heading() {
        let mut window = applied();
        window.key(Key::Escape);
        gone(&mut window, STORED);
        landed(&mut window);
    }

    /// "„Zurücknehmen“ takes the change back, closes the question and
    /// leaves the focus on the page's heading".
    #[test]
    fn zuruecknehmen_takes_the_change_back_and_lands_on_the_heading() {
        let mut window = applied();
        window.press(Role::Button, window.state.speech.take_back());
        gone(&mut window, STORED);
        landed(&mut window);
    }

    /// "„Zurücknehmen“ leaves the edit one step away" (ADR-0242): Ctrl+Y
    /// after the take-back brings the curve back as it was edited, as a
    /// draft with "Übernehmen" offered again - and storing it asks again.
    #[test]
    fn zuruecknehmen_leaves_the_edit_one_ctrl_y_away() {
        let mut window = applied();
        window.press(Role::Button, window.state.speech.take_back());
        gone(&mut window, STORED);
        window.ctrl(Key::Y);
        window.run(2);
        assert_eq!(point(&window).as_deref(), Some(MOVED));
        let apply = window.state.speech.apply();
        assert!(!window.find(Role::Button, apply).disabled);
        window.press(Role::Button, apply);
        stored_by_hand(&mut window);
        window.answer_from_mock();
        window.run(3);
        assert!(window.try_find(QUESTIONED, QUESTION).is_some());
    }

    /// "„Beibehalten“ lets the change stand, closes the question and leaves
    /// the focus on the page's heading".
    #[test]
    fn beibehalten_lets_the_change_stand_and_lands_on_the_heading() {
        let mut window = applied();
        window.press(Role::Button, window.state.speech.keep());
        gone(&mut window, MOVED);
        landed(&mut window);
    }
}
