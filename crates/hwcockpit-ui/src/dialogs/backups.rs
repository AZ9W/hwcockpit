// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The saved copies of the configuration, and the way back to one of them
//! (ADR-0069).
//!
//! A plain dialog of the shell (`shell.rs`), 520 px wide, and not an alert:
//! a list to look through, whose one thing with consequences is a button
//! that says in plain words what it does - so Escape and a press beside it
//! let it go. Under the heading what a restore does, then the
//! copies as radio buttons, each row the whole target - its date in the
//! mono face and what it holds beside it, a damaged copy faded and refused
//! with why -, a refusal of the list or of the restore under them in its
//! banner, and at the foot "Diesen Stand wiederherstellen", refused until a copy
//! is chosen, and "Schließen". The arrow keys move between the copies as
//! between any set of choices; the group is one stop of Tab's.
//!
//! After a restore the curve editor's question stands in its own words
//! (`apply.rs`): the copy is in force until somebody keeps it or takes it back -
//! Escape takes it back. Where the file that was there could not be read
//! there is no question but a receipt (`backups.rs`).
//!
//! Three ways lead into this list: the settings page, the palette, and
//! "Sicherung wiederherstellen" in the band over a configuration that could not
//! be read (`shell/sealed.rs`, ADR-0062).
//!
//! On a window shorter than the dialog the list and the refusal under it
//! give way alone, scrolled in their box, while the heading, the
//! sentence and the buttons stand (`shell::open_with_body`).
//!
//! To a screen reader (`shell/access.rs`) the copies are radios, each named
//! by what its row says, the dialog described by its sentence, and a
//! refusal an alert as it appears.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{CursorIcon, Id, Key, Rect, Sense, Ui, pos2, vec2};
use hwcockpit_ipc::BackupInfo;

use super::apply::{self, Answer, Question};
use super::said::{self, Details, Edge, Inline, Issues};
use super::shell::{self, Action, GAP, Spec};
use crate::bridge::FailureCode;
use crate::components::radio;
use crate::look::{Palette, SPACE, size};
use crate::model::Model;
use crate::shell::State;
use crate::shell::access::Told;
use crate::shell::focus::Ring;
use crate::shell::icons::Icon;
use crate::shell::text::{Face, Text, line_height};
use crate::words::Words;

/// How wide the dialog is.
const WIDTH: f32 = 520.0;

/// A copy's row: 5 px above and below, 8 px beside, 2 px from the next,
/// its radio with its margin, the date 10 px after the radio and what the
/// copy holds 10 px after the date. The row is laid out on the baseline of
/// its texts: measured on 2026-11-02, a row stands 31.39 high, its radio 8 px
/// under its top and its texts' baseline 21 px under it.
const ROW: f32 = 31.39;
const ROW_GAP: f32 = SPACE[0];
const ROW_X: f32 = SPACE[3];
const RADIO_TOP: f32 = 8.0;
const BASELINE: f32 = 21.0;
const ROW_GAP_X: f32 = SPACE[4];

/// What is said where the list would be, 12 px in on every side.
const EMPTY_PAD: f32 = SPACE[5];

/// Whether a copy can be put back: one without a revision is damaged as
/// well (`usable`).
fn usable(copy: &BackupInfo) -> bool {
    copy.revision.is_some()
}

/// What a copy holds, where the service counted it (`holds`): nothing where
/// it did not - a count of nought would be claimed of a copy nobody has
/// counted.
fn holds(copy: &BackupInfo, words: &dyn Words) -> Option<String> {
    Some(words.backup_holds(copy.curves?, copy.profiles?))
}

/// Draws the list while it stands, and the question after a restore while
/// that does; carries out what was pressed in either.
#[expect(
    clippy::too_many_lines,
    reason = "the dialog's parts in the document's order"
)]
pub(crate) fn show(ui: &Ui, model: &Model, palette: &Palette, state: &mut State) {
    question(ui, palette, state);
    if !state.backups.open {
        return;
    }
    let id = Id::NULL.with("backups dialog");
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let measure = ui.painter().clone();
    let screen = ui.ctx().content_rect();
    let (_, width) = shell::widths(screen, WIDTH);
    let restoring = state.backups.restoring();

    // What stands in the body: the copies, or what is said in their place,
    // and under them the refusal.
    let lede = Inline::new(
        &measure,
        None,
        words.backups_why(),
        Face::Body,
        size::BODY,
        palette.ink_dim,
        width,
    );
    let empty = match &state.backups.copies {
        None if state.backups.refusal.is_none() => Some(words.loading()),
        Some(copies) if copies.is_empty() => Some(words.backups_none()),
        _ => None,
    }
    .map(|said| {
        Inline::new(
            &measure,
            None,
            said,
            Face::Body,
            size::BODY,
            palette.ink_faint,
            width - 2.0 * EMPTY_PAD,
        )
    });
    let copies = state.backups.copies.clone().unwrap_or_default();
    #[expect(clippy::cast_precision_loss, reason = "ten copies at most")]
    let list_height = if copies.is_empty() {
        0.0
    } else {
        copies.len() as f32 * ROW + crate::shell::gaps(copies.len(), ROW_GAP)
    };
    let room = said::banner_room(width);
    let refusal = state.backups.refusal.clone().map(|failure| {
        let sentence = Inline::new(
            &measure,
            Some((Icon::Failed, palette.bad)),
            &words.restore_problem(&failure.code.to_string(), failure.data.as_ref()),
            Face::Body,
            size::BODY,
            palette.ink,
            room,
        );
        let (issues, details) = if failure.code == FailureCode::ValidationFailed {
            let issues = Issues::of(
                &measure,
                &failure,
                None,
                0.0,
                room,
                speech.locale(),
                palette,
            );
            let lines: Vec<(Option<String>, String)> = said::issues_of(&failure)
                .into_iter()
                .map(|issue| (Some(issue.path), issue.message))
                .collect();
            let details = (!lines.is_empty()).then(|| {
                Details::new(
                    ui,
                    id.with("details"),
                    &lines,
                    room,
                    speech.locale(),
                    palette,
                )
            });
            (Some(issues).filter(|issues| !issues.is_empty()), details)
        } else {
            (None, None)
        };
        (sentence, issues, details)
    });
    let refusal_inner = refusal.as_ref().map(|(sentence, issues, details)| {
        sentence.height()
            + issues
                .as_ref()
                .map_or(0.0, |issues| SPACE[2] + issues.height())
            + details
                .as_ref()
                .map_or(0.0, |details| SPACE[2] + details.height())
    });
    let parts: Vec<f32> = [
        empty.as_ref().map(|empty| empty.height() + 2.0 * EMPTY_PAD),
        (!copies.is_empty()).then_some(list_height),
        refusal_inner.map(said::banner_height),
    ]
    .into_iter()
    .flatten()
    .collect();
    let body_height = parts.iter().sum::<f32>() + crate::shell::gaps(parts.len(), GAP);
    // The heading and the sentence over the body, the buttons under it,
    // keep their height; the body gives way.
    let above = line_height(size::HEAD) + GAP + lede.height() + GAP;
    let below = GAP + shell::action_height();

    let (dialog, body) = shell::open_with_body(
        ui,
        id,
        Spec {
            width: WIDTH,
            alert: false,
            fractional: false,
        },
        above,
        body_height,
        below,
        palette,
        &mut state.focus,
    );
    let painter = dialog.painter.clone();
    let left = dialog.inner.min.x;
    let y = dialog.heading(words.backups_title(), palette);
    dialog.describe(words.backups_why());
    lede.paint(&dialog.sheet, &painter, pos2(left, y));
    let painter = body.painter.clone();
    let mut y = body.top;

    let mut first = true;
    let mut next_part = |y: &mut f32, height: f32| {
        if !first {
            *y += GAP;
        }
        first = false;
        let top = *y;
        *y += height;
        top
    };
    if let Some(empty) = &empty {
        let top = next_part(&mut y, empty.height() + 2.0 * EMPTY_PAD);
        empty.paint(&body.ui, &painter, pos2(left + EMPTY_PAD, top + EMPTY_PAD));
    }
    if !copies.is_empty() {
        let top = next_part(&mut y, list_height);
        rows(
            &body.ui, id, left, top, width, &copies, restoring, palette, state,
        );
    }
    if let (Some((sentence, issues, details)), Some(inner)) = (&refusal, refusal_inner) {
        let top = next_part(&mut y, said::banner_height(inner));
        let at = said::banner(&body.ui, left, top, width, inner, Edge::Bad, palette);
        let mut inside = at.y + sentence.paint(&body.ui, &painter, at);
        if let Some(issues) = issues {
            inside += SPACE[2];
            issues.paint(&painter, pos2(at.x, inside));
            inside += issues.height();
        }
        if let Some(details) = details {
            details.show(
                &body.ui,
                pos2(at.x, inside + SPACE[2]),
                room,
                palette,
                &mut state.focus,
            );
        }
    }
    let y = body.end(&mut state.focus) + GAP;

    // The foot: the restore, refused until a copy is chosen and while one is
    // put back, and the way out.
    let held = state.backups.chosen.is_none() || restoring;
    let restore = Action::primary(if restoring {
        words.saving()
    } else {
        words.backup_restore()
    })
    .refusing(held, restoring);
    let pressed = dialog.foot(
        y,
        &[
            (id.with("restore"), restore),
            (id.with("close"), Action::plain(words.close())),
        ],
        palette,
        &mut state.focus,
    );
    let sealed = model
        .status
        .as_ref()
        .is_some_and(|status| status.config_sealed.is_some());
    match pressed {
        Some(0) => state.backups.restore(sealed, &mut state.requests),
        Some(_) => state.backups.close(),
        None if dialog.let_go(&state.focus) => state.backups.close(),
        None => {}
    }
}

/// The copies as radio buttons, from `top`: a press on a row, or
/// Space on the group, chooses its copy; the arrows move the choice through
/// the copies that can be put back, round at the ends.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the list's place, its copies and the frame's state; the group's keys before its rows"
)]
fn rows(
    ui: &Ui,
    id: Id,
    left: f32,
    top: f32,
    width: f32,
    copies: &[BackupInfo],
    restoring: bool,
    palette: &Palette,
    state: &mut State,
) {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let painter = ui.painter();
    let dark = state.dark();
    let usable_at: Vec<usize> = copies
        .iter()
        .enumerate()
        .filter(|(_, copy)| usable(copy) && !restoring)
        .map(|(at, _)| at)
        .collect();
    let row_of = |at: usize| {
        Rect::from_min_size(
            pos2(
                left,
                top + f32::from(u16::try_from(at).unwrap_or(0)) * (ROW + ROW_GAP),
            ),
            vec2(width, ROW),
        )
    };
    let responses: Vec<_> = copies
        .iter()
        .enumerate()
        .map(|(at, copy)| {
            ui.interact(row_of(at), id.with(("copy", copy.taken)), Sense::click())
                .on_hover_cursor(if usable_at.contains(&at) {
                    CursorIcon::PointingHand
                } else {
                    CursorIcon::NotAllowed
                })
        })
        .collect();
    // The copies are a radio group named by the heading, each named by
    // what its row says.
    for (at, response) in responses.iter().enumerate() {
        Told::of_content(egui::Role::RadioButton)
            .checked(state.backups.chosen == copies.get(at).map(|copy| copy.taken))
            .disabled(!usable_at.contains(&at))
            .on(ui, response);
    }
    let responses: Vec<_> = responses.into_iter().collect();
    // A press on a copy chooses it; an arrow on the group chooses the next
    // copy that can be put back, round at the ends, and takes the keyboard
    // there, as a radio group does; Space chooses the one that has it. Done
    // before the group's stop is said, so that the copy chosen now is the
    // one stop of the group in this frame's order.
    let step = ui.input(|input| {
        if input.key_pressed(Key::ArrowDown) || input.key_pressed(Key::ArrowRight) {
            Some(1_isize)
        } else if input.key_pressed(Key::ArrowUp) || input.key_pressed(Key::ArrowLeft) {
            Some(-1)
        } else {
            None
        }
    });
    let focused = responses.iter().position(egui::Response::has_focus);
    if let (Some(at), Some(step)) = (focused, step)
        && let Some(place) = usable_at.iter().position(|each| *each == at)
    {
        let count = isize::try_from(usable_at.len()).unwrap_or(1).max(1);
        let next = (isize::try_from(place).unwrap_or(0) + step).rem_euclid(count);
        let next = usable_at[usize::try_from(next).unwrap_or(0)];
        state.backups.choose(copies[next].taken);
        state.focus.give(ui, responses[next].id);
    } else if let Some(at) = focused.filter(|at| {
        usable_at.contains(at) && crate::shell::focus::activated(ui, &responses[*at], false)
    }) {
        state.backups.choose(copies[at].taken);
    } else if let Some(at) = responses
        .iter()
        .position(egui::Response::clicked)
        .filter(|at| usable_at.contains(at))
    {
        state.backups.choose(copies[at].taken);
        state.focus.hand(ui, responses[at].id);
    }
    let chosen = state.backups.chosen;
    // The group is one stop: the copy chosen, else the first that can be
    // chosen, as a radio group takes the keyboard.
    let stop_at = copies
        .iter()
        .position(|copy| Some(copy.taken) == chosen)
        .filter(|at| usable_at.contains(at))
        .or_else(|| usable_at.first().copied());
    // The keyboard on the group as the copies come, once an opening: the
    // dialog stands a frame or two before the answer, its buttons its only
    // stops, and the first copy is its first control once they are there.
    let landed = id.with(("landed", state.backups.opening()));
    if let Some(at) = stop_at
        && !ui.data(|data| data.get_temp::<bool>(landed).unwrap_or(false))
    {
        ui.data_mut(|data| data.insert_temp(landed, true));
        state.focus.hand(ui, responses[at].id);
    }
    let mut y = top;
    for (at, copy) in copies.iter().enumerate() {
        let whole = usable(copy);
        let row = row_of(at);
        let enabled = usable_at.contains(&at);
        if responses[at].hovered() && whole {
            painter.rect_filled(row, crate::shell::radius(4.0), palette.bg_row_hot);
        }
        let mark = Rect::from_min_size(
            pos2(left + ROW_X + radio::MARGIN_LEFT, y + RADIO_TOP),
            vec2(radio::SIZE, radio::SIZE),
        );
        if Some(at) == stop_at && enabled {
            state
                .focus
                .trap_stop(ui, &responses[at], Ring::around(mark, radio::SIZE / 2.0));
        }
        let on = Some(copy.taken) == chosen;
        if enabled || on {
            radio::paint(ui, mark, on, palette, dark);
        } else {
            // Switched off: a radio it will not take is faded.
            radio::paint_disabled(ui, mark, palette, dark);
        }
        // The date in the mono face, so that ten of them line up; what the
        // copy holds beside it, or why it cannot be put back.
        let baseline = y + BASELINE;
        let mut x = mark.max.x + radio::MARGIN_RIGHT + ROW_GAP_X;
        let when = Text::new(
            painter,
            &words.backup_taken(copy.taken),
            Face::Mono,
            size::TEXT,
            0.0,
            if whole {
                palette.ink
            } else {
                palette.ink_faint
            },
        );
        when.paint_on_baseline(painter, x, baseline);
        x += when.width() + ROW_GAP_X;
        let said = if whole {
            // The copy kept before a newer version moved the format on says
            // so (ADR-0231): it is the way back for this version.
            let held = holds(copy, words);
            match copy.format {
                Some(format) => Some((
                    held.map_or_else(
                        || words.backup_format(format),
                        |held| format!("{} · {held}", words.backup_format(format)),
                    ),
                    palette.ink_dim,
                )),
                None => held.map(|said| (said, palette.ink_dim)),
            }
        } else {
            Some((words.backup_damaged().to_owned(), palette.warn))
        };
        if let Some((said, colour)) = said {
            Text::new(painter, &said, Face::Body, size::TEXT, 0.0, colour)
                .paint_on_baseline(painter, x, baseline);
        }
        y += ROW + ROW_GAP;
    }
}

/// The question after a restore, in its own words (`backup_kept`,
/// `backup_kept_body`): the copy against what was there a moment ago.
fn question(ui: &Ui, palette: &Palette, state: &mut State) {
    if !state.backups.confirming {
        return;
    }
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let body = state
        .backups
        .compared
        .as_ref()
        .map(|compared| {
            words.backup_kept_body(
                compared.taken,
                compared
                    .now
                    .as_ref()
                    .map(crate::contents::Contents::counted)
                    .as_ref(),
                &compared.before.counted(),
            )
        })
        .unwrap_or_default();
    let asked = Question {
        heading: words.backup_kept(),
        body: &body,
        confirm: words.keep(),
        cancel: words.take_back(),
    };
    match apply::show(ui, Id::NULL.with("backup kept"), &asked, palette, state) {
        Some(Answer::Keep) => {
            let now = state.now;
            state.backups.keep(&mut state.toasts, now, &*speech);
        }
        Some(Answer::Revert) => state.backups.revert(&mut state.requests),
        None => {}
    }
}

#[cfg(test)]
mod tests {
    //! What the dialog says; the store's half is in `backups.rs`.

    use super::*;
    use crate::words::Speech;

    fn copy(taken: u64, revision: Option<u64>) -> BackupInfo {
        serde_json::from_value(serde_json::json!({
            "taken": taken, "revision": revision, "curves": 1, "profiles": 2,
        }))
        .expect("a copy")
    }

    #[test]
    fn a_copy_without_a_revision_is_damaged_and_says_what_it_holds_only_where_counted() {
        let words = Speech::default();
        assert!(usable(&copy(1, Some(3))));
        assert!(!usable(&copy(1, None)));
        assert_eq!(
            holds(&copy(1, Some(3)), &*words).as_deref(),
            Some("1 Kurve, 2 Profile")
        );
        let uncounted: BackupInfo =
            serde_json::from_value(serde_json::json!({ "taken": 1, "revision": 2 }))
                .expect("a copy");
        assert_eq!(holds(&uncounted, &*words), None);
    }

    #[test]
    fn a_refusal_of_the_restore_is_said_in_the_window_s_words() {
        let words = Speech::default();
        assert_eq!(
            words.restore_problem("unauthorized", None),
            words.needs_manage_backups()
        );
        assert!(words.restore_problem("unreachable", None).starts_with(
            "Der Dienst läuft nicht oder ist nicht erreichbar – wiederhergestellt wurde nichts."
        ));
    }
}

/// The dialog, and the dialog frame's case the saved copies are the
/// example for, on the window against the made-up service (`testing.rs`): the list opened
/// from the settings page with the keyboard, a copy put back, and the
/// question after it answered.
#[cfg(test)]
#[cfg(feature = "mock")]
mod in_the_window {
    use egui::Key;
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;

    use crate::mock::address::{Address, RightsWord};
    use crate::testing::{Opening, Window};
    use crate::words::Speech;

    /// The settings page with the right to manage, the list opened by Enter
    /// on its button, the first copy chosen and put back, and the question
    /// after the restore standing.
    fn restored() -> Window {
        let words = Speech::default();
        let mut window = Opening::default()
            .address(Address {
                rights: RightsWord::Manage,
                ..Address::PLAIN
            })
            .page("settings")
            .size(1240.0, 1400.0)
            .open();
        window.answer_from_mock();
        window
            .get_by_role_and_label(Role::Button, words.backups_earlier_button())
            .focus();
        window.step();
        window.key(Key::Enter);
        window.answer_from_mock();
        window.run(2);
        assert!(window.state.backups.open, "{:#?}", window.focused());
        let first = window
            .get_by_role(Role::Dialog)
            .query_all_by_role(Role::RadioButton)
            .next()
            .map(|copy| copy.rect().center());
        assert!(first.is_some(), "a copy in {:#?}", window.spoken());
        window.press_at(first.unwrap_or_default());
        window.press(Role::Button, words.backup_restore());
        window.answer_from_mock();
        window.run(3);
        assert!(window.state.backups.confirming, "{:#?}", window.spoken());
        window
    }

    /// "Stays where the dialog puts it, where
    /// the dialog says so": the list lets go of the keyboard to the question
    /// after the restore, not back to the settings page's button that opened
    /// it.
    #[test]
    fn the_keyboard_goes_to_the_question_after_the_restore_and_not_back() {
        let words = Speech::default();
        let window = restored();
        let at = window
            .focused()
            .unwrap_or_else(|| panic!("the keyboard somewhere"));
        assert_ne!(at.name, words.backups_earlier_button(), "{at:?}");
        assert!(
            [words.keep(), words.take_back()].contains(&at.name.as_str()),
            "{at:?}"
        );
    }

    /// "keeps it on Beibehalten": nothing is sent, and the receipt says the
    /// copy is back.
    #[test]
    fn the_copy_is_kept_on_keep() {
        let words = Speech::default();
        let mut window = restored();
        let _ = window.asked();
        window.press(Role::Button, words.keep());
        assert!(!window.state.backups.confirming);
        let asked = window.asked();
        assert!(
            asked.iter().all(|request| request.method != "config.put"),
            "{asked:?}"
        );
        assert_eq!(
            window
                .state
                .toasts
                .receipts()
                .last()
                .map(|toast| toast.title.as_str()),
            Some(words.backup_restored())
        );
    }

    /// "takes it back on Zurücknehmen": what was in force before the restore
    /// is stored again.
    #[test]
    fn what_was_in_force_is_put_back_on_take_back() {
        let words = Speech::default();
        let before = crate::mock::answer_after(
            crate::testing::INSTANT,
            5,
            0,
            Address::PLAIN,
            &*words,
            &[],
            "config.get",
            serde_json::json!({}),
        )
        .expect("the configuration in force");
        let mut window = restored();
        let _ = window.asked();
        window.press(Role::Button, words.take_back());
        let puts: Vec<_> = window
            .asked()
            .into_iter()
            .filter(|request| request.method == "config.put")
            .collect();
        assert_eq!(puts.len(), 1, "{puts:?}");
        // As the document reads, its numbers in the type the window keeps
        // them in.
        let typed = |value: &serde_json::Value| {
            serde_json::from_value::<hwcockpit_config::Config>(value.clone())
                .and_then(serde_json::to_value)
                .expect("a configuration")
        };
        assert_eq!(typed(&puts[0].params["config"]), typed(&before["config"]));
    }
}
