// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What happens when the window is closed or the program ended with a curve
//! draft unsaved, and the question the frame raises for it.
//!
//! Closing the window gives it up, its draft with it (NF-004, `app.rs`), and
//! a draft that was not stored went without a word - the side bar's dot
//! beside "Kurven" was all there was. So a close request - the header's
//! button, Alt+F4, the task bar, `hwcockpit window hide` - goes through at
//! once only where nothing is unsaved, and asks first where something is.
//!
//! Ending the program - "Beenden" in the tray's menu, "HardwareCockpit beenden" in
//! the palette - loses the draft as surely, and asks the same question
//! while the window is open over one (decided on 2026-11-14), in the words
//! of ending ([`Leaving::Program`]): HardwareCockpit is not left in the tray, and a
//! question that said "Fenster … schließen" would promise that it is. Its
//! answers that let go end the program then. A window closed into the tray
//! holds no draft to ask about - the close stored it or gave it up -, so
//! ending from the tray then goes through at once (`App::quit_asked`).
//!
//! The question is `dialogs/apply.rs` with three answers over whatever page
//! is on screen: Escape and the first button keep the window, so the
//! answer a stray key gives is the one that loses nothing.
//!
//! - **"Übernehmen und schließen"** ("Übernehmen und beenden"), the
//!   accented one, stores the draft as the editor's "Übernehmen" does, on
//!   the curves page, where the editor can ask what its store asks - the
//!   question before it about the service's warnings (ADR-0039) and the one
//!   after it whether to keep it (ADR-0242). The window goes, or the
//!   program ends, once the store went through and nothing is asked about
//!   it any more; a store that could not be sent, was refused, was not
//!   confirmed or was taken back leaves the window open on the editor,
//!   which says why (`CurveEditor::apply_now`, `CurveEditor::take_settled`).
//! - **"Ohne Speichern schließen"** ("Ohne Speichern beenden") lets the
//!   window go, or the program end, and `app.rs` carries it out without
//!   asking again - as `destroy` was no second request.
//! - **"Weiter bearbeiten"** leads to the editor, and nothing goes.

use egui::{Id, Ui};

use crate::curves::editor::Curves;
use crate::curves::steps::unsaved_curves;
use crate::dialogs::apply::{self, Question, Three};
use crate::look::Palette;
use crate::model::Model;
use crate::shell::State;
use crate::shell::focus::Landing;
use crate::shell::route::Page;
use crate::words::Words;

/// What the question is asked before: the window going into the tray, or
/// the program ending.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Leaving {
    /// A close request: the header's button, Alt+F4, the task bar,
    /// `hwcockpit window hide`.
    #[default]
    Window,
    /// An end of the program: "Beenden" in the tray's menu, "HardwareCockpit
    /// beenden" in the palette.
    Program,
}

impl Leaving {
    /// The question's heading about the curves `names`, and its two answers
    /// that let go - without saving, and after storing -, in the words of
    /// what goes. The body and "Weiter bearbeiten" are the same for both.
    fn said(self, words: &dyn Words, names: &[String]) -> (String, &'static str, &'static str) {
        match self {
            Self::Window => (
                words.close_unsaved(names),
                words.close_discard(),
                words.close_apply(),
            ),
            Self::Program => (
                words.quit_unsaved(names),
                words.quit_discard(),
                words.quit_apply(),
            ),
        }
    }
}

/// The question's state (`Closing`).
#[derive(Debug, Default)]
pub(crate) struct Closing {
    /// Whether the question is on screen.
    pub(crate) asking: bool,
    /// The curves the question names, read when the close was asked for.
    /// Not worked out each frame: what the question says should not change
    /// under the reader while it stands.
    pub(crate) names: Vec<String>,
    /// What the question was last asked before: what its answers let go.
    pub(crate) leaving: Leaving,
    /// "Übernehmen und schließen" was pressed and its store sent: the
    /// window goes once the store went through.
    applying: bool,
    /// The window or the program is still to go: "Ohne Speichern
    /// schließen" was pressed, or the store of "Übernehmen und schließen"
    /// went through.
    going: bool,
}

impl Closing {
    /// A close was asked for: says whether it goes through
    /// at once. Held back only while the editor holds a draft that is not
    /// stored, and then the question stands.
    pub(crate) fn requested(&mut self, curves: &Curves) -> bool {
        self.asked(curves, Leaving::Window)
    }

    /// An end of the program was asked for: says whether it goes through at
    /// once, held back as a close is ([`Self::requested`]), and the question
    /// standing in the words of ending.
    pub(crate) fn quit_requested(&mut self, curves: &Curves) -> bool {
        self.asked(curves, Leaving::Program)
    }

    /// Whether what `leaving` names goes through at once; the question
    /// stands where it does not. The request asked last decides what the
    /// answers let go.
    fn asked(&mut self, curves: &Curves, leaving: Leaving) -> bool {
        if !curves.dirty() {
            return true;
        }
        self.names = unsaved_curves(curves.saved(), curves.draft());
        self.leaving = leaving;
        self.asking = true;
        false
    }

    /// "Ohne Speichern schließen" (`discard`): the window goes, or the
    /// program ends, and the draft with it.
    pub(crate) fn discard(&mut self) {
        self.asking = false;
        self.going = true;
    }

    /// Whether the window is to go now, for the loop; asked once. Not where
    /// the question was asked before the program's end, which
    /// [`Self::take_ending`] says.
    pub(crate) fn take_going(&mut self) -> bool {
        self.leaving == Leaving::Window && std::mem::take(&mut self.going)
    }

    /// Whether the program is to end now, for the loop: the question asked
    /// before its end answered so that it goes; asked once.
    pub(crate) fn take_ending(&mut self) -> bool {
        self.leaving == Leaving::Program && std::mem::take(&mut self.going)
    }
}

/// "Übernehmen und schließen": the draft stored as "Übernehmen" stores it,
/// on the curves page, where what the store asks can stand; the keyboard on
/// the page's heading once the dialog has closed. Where the editor would
/// not take a press of "Übernehmen" - no service, no right, a part changed
/// here and elsewhere waiting for a decision - nothing is sent and the
/// window stays on the editor, whose bar says why.
fn apply_and_close(ui: &Ui, model: &Model, state: &mut State) {
    state.closing.asking = false;
    if state.route.page() != Page::Curves {
        state.go(Page::Curves);
    }
    state.closing.applying = state.curve_editor.apply_now(model, &mut state.requests);
    state.focus.land(ui, Landing::Title);
}

/// While "Übernehmen und schließen" waits: the window goes once the store
/// stands with nothing more asked about it, and stays where it did not
/// come to that.
fn follow(state: &mut State) {
    if !state.closing.applying {
        return;
    }
    if let Some(stands) = state.curve_editor.take_settled() {
        state.closing.applying = false;
        state.closing.going = stands;
    }
}

/// "Weiter bearbeiten" (`stay`): the window stays, and the keyboard goes to
/// the editor - to the curves page first where another page is on screen,
/// since the draft is kept while the editor is closed and the question was
/// about it. Landed on the page's heading once the dialog has closed, which
/// would otherwise hand the keyboard back to wherever it was before.
fn stay(ui: &Ui, state: &mut State) {
    state.closing.asking = false;
    if state.route.page() != Page::Curves {
        state.go(Page::Curves);
    }
    state.focus.land(ui, Landing::Title);
}

/// Draws the question while it stands, in the words of what it lets go,
/// and carries out its answer; follows the store "Übernehmen und schließen"
/// sent.
pub(crate) fn show(ui: &Ui, model: &Model, palette: &Palette, state: &mut State) {
    follow(state);
    if !state.closing.asking {
        return;
    }
    let speech = state.speech;
    let (heading, discard, confirm) = state.closing.leaving.said(&*speech, &state.closing.names);
    let question = Question {
        heading: &heading,
        body: speech.close_unsaved_body(),
        confirm,
        cancel: speech.close_keep_editing(),
    };
    match apply::show_three(
        ui,
        Id::NULL.with("close question"),
        &question,
        discard,
        palette,
        state,
    ) {
        Some(Three::Confirm) => apply_and_close(ui, model, state),
        Some(Three::Beside) => state.closing.discard(),
        Some(Three::Cancel) => stay(ui, state),
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::Speech;

    /// An editor holding what is stored, and one whose first curve was
    /// moved.
    fn editors() -> (Curves, Curves) {
        let stored: hwcockpit_ipc::ConfigResult = serde_json::from_value(serde_json::json!({
            "revision": 4,
            "config": crate::curves::editor::tests::config(),
        }))
        .expect("stored");
        let mut clean = Curves::default();
        clean.follow(Some(&stored), &[], 0.0);
        let mut edited = Curves::default();
        edited.follow(Some(&stored), &[], 0.0);
        edited.choose(Some("cpu".to_owned()));
        let mut moved = edited.curve().expect("the curve").clone();
        if let hwcockpit_config::CurveDef::Graph { points, .. } = &mut moved
            && let Some(first) = points.first_mut()
        {
            first.percent = 80.0;
        }
        edited.replace(moved, false, 0.0);
        (clean, edited)
    }

    /// "goes through at once where nothing is unsaved".
    #[test]
    fn a_close_goes_through_at_once_where_nothing_is_unsaved() {
        let (clean, _) = editors();
        let mut closing = Closing::default();
        assert!(closing.requested(&clean));
        assert!(!closing.asking);
        assert!(!closing.take_going());
    }

    /// "is held back while a curve draft is unsaved, and asks about that
    /// curve"; "goes through once on discarding".
    #[test]
    fn a_close_is_held_back_over_a_draft_and_goes_once_on_discarding() {
        let (_, edited) = editors();
        let mut closing = Closing::default();
        assert!(!closing.requested(&edited));
        assert!(closing.asking);
        assert_eq!(closing.names, ["CPU"]);
        assert_eq!(
            Speech::default().close_unsaved(&closing.names),
            "Ungespeicherte Änderungen an „CPU“ – Fenster trotzdem schließen?"
        );
        closing.discard();
        assert!(!closing.asking);
        assert!(closing.take_going());
        assert!(!closing.take_going());
    }

    /// "an end of the program goes through at once where nothing is
    /// unsaved".
    #[test]
    fn a_quit_goes_through_at_once_where_nothing_is_unsaved() {
        let (clean, _) = editors();
        let mut closing = Closing::default();
        assert!(closing.quit_requested(&clean));
        assert!(!closing.asking);
        assert!(!closing.take_ending());
    }

    /// "is held back while a curve draft is unsaved, asks in the words of
    /// ending, and ends the program once on discarding - and closes no
    /// window for it".
    #[test]
    fn a_quit_is_held_back_over_a_draft_and_ends_once_on_discarding() {
        let (_, edited) = editors();
        let mut closing = Closing::default();
        assert!(!closing.quit_requested(&edited));
        assert!(closing.asking);
        assert_eq!(closing.leaving, Leaving::Program);
        assert_eq!(
            Speech::default().quit_unsaved(&closing.names),
            "Ungespeicherte Änderungen an „CPU“ – HardwareCockpit trotzdem beenden?"
        );
        closing.discard();
        assert!(!closing.take_going(), "no close");
        assert!(closing.take_ending());
        assert!(!closing.take_ending());
    }

    /// "the request asked last decides what the answers let go": a close
    /// asked for over the question before the end of the program closes
    /// the window, and the other way round.
    #[test]
    fn the_request_asked_last_decides_what_the_answers_let_go() {
        let (_, edited) = editors();
        let mut closing = Closing::default();
        assert!(!closing.quit_requested(&edited));
        assert!(!closing.requested(&edited));
        closing.discard();
        assert!(!closing.take_ending());
        assert!(closing.take_going());
        assert!(!closing.requested(&edited));
        assert!(!closing.quit_requested(&edited));
        closing.discard();
        assert!(!closing.take_going());
        assert!(closing.take_ending());
    }

    /// "asks again on the next request after staying".
    #[test]
    fn a_close_asks_again_after_staying() {
        let (_, edited) = editors();
        let mut closing = Closing::default();
        assert!(!closing.requested(&edited));
        closing.asking = false;
        assert!(!closing.requested(&edited));
        assert!(closing.asking);
        assert!(!closing.take_going());
    }

    /// "writes the page on screen on the way out, before the window goes":
    /// the address is written down as it changes, and what waits is
    /// written by `App::close` (`settle_frame`) before the window is given
    /// up; nothing of the way out takes it back.
    #[test]
    fn the_page_on_screen_is_written_on_the_way_out() {
        let mut state = State::from_preferences(&crate::preferences::Preferences {
            last_page: Some("#/sensors".to_owned()),
            ..crate::preferences::Preferences::default()
        });
        state.keep(Page::Sensors, &[("q", "fan")]);
        state.closing();
        assert!(
            state
                .take_kept()
                .contains(&crate::shell::state::Keep::LastPage(
                    "#/sensors?q=fan".to_owned()
                ))
        );
    }

    /// "names the page, one curve, two, or the first and a count", before a
    /// close and before the end of the program alike.
    #[test]
    fn the_question_names_the_page_one_curve_two_or_a_count() {
        let speech = Speech::default();
        let names = |list: &[&str]| list.iter().map(|&each| each.to_owned()).collect::<Vec<_>>();
        for (leaving, ask) in [
            (Leaving::Window, "Fenster trotzdem schließen?"),
            (Leaving::Program, "HardwareCockpit trotzdem beenden?"),
        ] {
            let heading = |list: &[&str]| leaving.said(&*speech, &names(list)).0;
            assert_eq!(
                heading(&[]),
                format!("Ungespeicherte Änderungen unter „Kurven“ – {ask}")
            );
            assert_eq!(
                heading(&["A"]),
                format!("Ungespeicherte Änderungen an „A“ – {ask}")
            );
            assert_eq!(
                heading(&["A", "B"]),
                format!("Ungespeicherte Änderungen an „A“ und „B“ – {ask}")
            );
            assert_eq!(
                heading(&["A", "B", "C"]),
                format!("Ungespeicherte Änderungen an „A“ und 2 weiteren Kurven – {ask}")
            );
        }
    }

    /// "lets go in the words of what goes": the window is closed, the
    /// program ended.
    #[test]
    fn the_answers_that_let_go_say_what_goes() {
        let speech = Speech::default();
        let (_, discard, apply) = Leaving::Window.said(&*speech, &[]);
        assert_eq!(
            (discard, apply),
            ("Ohne Speichern schließen", "Übernehmen und schließen")
        );
        let (_, discard, apply) = Leaving::Program.said(&*speech, &[]);
        assert_eq!(
            (discard, apply),
            ("Ohne Speichern beenden", "Übernehmen und beenden")
        );
    }
}

#[cfg(test)]
#[cfg(feature = "mock")]
mod pressed {
    use egui::accesskit::Role;
    use serde_json::json;

    use super::*;
    use crate::contents::tests::a_profile;
    use crate::pages::curve_editor::on_the_page::{READ, a_graph, an_editor};
    use crate::testing::Opening;

    /// "Keeps the window on staying, and leads to
    /// the editor": a draft moved on the curves page, the window asked to
    /// close from the overview, "Weiter bearbeiten" pressed - the question
    /// gone, the window kept, the curves page on screen, the draft kept.
    #[test]
    fn staying_keeps_the_window_and_leads_to_the_editor() {
        let mut window = an_editor(
            Opening::default(),
            json!({
                "curves": [a_graph("c1", "Prozessor", 50.0, READ)],
                "profiles": [a_profile("p1", json!({}), "Alltag")],
                "active_profile": "p1",
            }),
        );
        let curves = &mut window.state.curve_editor.curves;
        curves.choose(Some("c1".to_owned()));
        let mut moved = curves.curve().expect("the curve").clone();
        if let hwcockpit_config::CurveDef::Graph { points, .. } = &mut moved
            && let Some(first) = points.first_mut()
        {
            first.percent = 80.0;
        }
        curves.replace(moved, false, 0.0);
        assert!(curves.dirty());
        window.state.go(Page::Overview);
        window.run(1);
        let curves = &window.state.curve_editor.curves;
        assert!(!window.state.closing.requested(curves));
        window.run(2);
        let stay = window.state.speech.close_keep_editing();
        window.press(Role::Button, stay);
        window.run(1);
        assert!(!window.state.closing.asking);
        assert!(!window.state.closing.take_going());
        assert_eq!(window.state.route.page(), Page::Curves);
        assert!(window.state.curve_editor.curves.dirty());
    }

    // "Übernehmen und schließen", on the made-up machine: the third point
    // of "CPU" moved up from the keyboard, the window asked to close from
    // the overview.

    use egui::Key;
    use egui_kittest::kittest::Queryable;

    use crate::bridge::{Failure, FailureCode};
    use crate::testing::Window;

    const POINT: &str = "Stützpunkt 3 von 5";
    /// The question after a store that is heard (ADR-0242).
    const KEPT: &str = "Kurve „CPU“ ist aktiv – behalten?";

    /// The draft moved, and the overview on screen.
    fn drafted() -> Window {
        let mut window = Opening::default()
            .page("rules/profiles-and-curves")
            .size(1240.0, 1200.0)
            .open();
        window.answer_from_mock();
        window.press(Role::Button, "CPU");
        window.get_by_role_and_label(Role::Slider, POINT).focus();
        window.step();
        window.key(Key::ArrowUp);
        window.key(Key::ArrowUp);
        window.key(Key::Tab);
        window.run(2);
        assert!(window.state.curve_editor.curves.dirty());
        window.state.go(Page::Overview);
        window.run(1);
        window
    }

    /// The draft moved, the overview on screen and the close question
    /// standing.
    fn asked_to_close() -> Window {
        let mut window = drafted();
        assert!(!window.state.close_requested());
        window.run(2);
        assert!(window.state.closing.asking);
        window
    }

    /// "Übernehmen und schließen" pressed - "Übernehmen und beenden" where
    /// the question stands before the program's end -: the curves page on
    /// screen, and whether a store was sent.
    fn apply_and_close(window: &mut Window) -> bool {
        let _ = window.asked();
        let (_, _, apply) = window
            .state
            .closing
            .leaving
            .said(&*window.state.speech, &[]);
        window.press(Role::Button, apply);
        window.run(1);
        assert!(!window.state.closing.asking);
        assert_eq!(window.state.route.page(), Page::Curves);
        let asked = window.asked();
        let stored = asked.iter().any(|request| request.method == "config.put");
        for request in asked {
            window.state.requests.put_back(request);
        }
        stored
    }

    /// The store answered with `failure` by hand, the rest by the made-up
    /// service.
    fn refused_with(window: &mut Window, failure: &Failure) {
        for request in window.asked() {
            if request.method == "config.put" {
                window.answer(request.reply, &Err(failure.clone()));
            } else {
                window.state.requests.put_back(request);
            }
        }
        window.answer_from_mock();
        window.run(3);
    }

    /// "offers „Übernehmen und schließen“ first, accented, then „Ohne
    /// Speichern schließen“, and keeps „Weiter bearbeiten“ where Escape
    /// and the keyboard land": the three in the order Tab reaches them, the
    /// keyboard on the quiet one as the question opens.
    #[test]
    fn the_question_offers_to_apply_and_close_as_its_accented_answer() {
        let window = asked_to_close();
        let speech = window.state.speech;
        let heading = speech.close_unsaved(&window.state.closing.names);
        let buttons: Vec<String> = window
            .under(Role::AlertDialog, &heading)
            .into_iter()
            .filter(|node| node.role == Role::Button)
            .map(|node| node.name)
            .collect();
        assert_eq!(
            buttons,
            [
                speech.close_keep_editing(),
                speech.close_discard(),
                speech.close_apply()
            ]
        );
        let on = window
            .focused()
            .unwrap_or_else(|| panic!("the keyboard somewhere"));
        assert_eq!(on.name, speech.close_keep_editing());
    }

    /// "stores the draft as „Übernehmen“ does, asks what the store asks,
    /// and lets the window go once the store is kept": the store sent from
    /// the curves page, the question after it standing and the window kept
    /// until „Beibehalten“.
    #[test]
    fn applying_stores_asks_after_the_store_and_closes_once_it_is_kept() {
        let mut window = asked_to_close();
        assert!(apply_and_close(&mut window));
        window.answer_from_mock();
        window.run(3);
        assert!(window.try_find(Role::AlertDialog, KEPT).is_some());
        assert!(!window.state.closing.take_going(), "not before it is kept");
        window.press(Role::Button, window.state.speech.keep());
        window.run(2);
        assert!(window.state.closing.take_going());
        assert!(!window.state.closing.take_going(), "asked once");
    }

    /// "keeps the window where the store is taken back": „Zurücknehmen“ on
    /// the question after it leaves the window open on the editor.
    #[test]
    fn applying_keeps_the_window_where_the_store_is_taken_back() {
        let mut window = asked_to_close();
        assert!(apply_and_close(&mut window));
        window.answer_from_mock();
        window.run(3);
        window.press(Role::Button, window.state.speech.take_back());
        window.answer_from_mock();
        window.run(3);
        assert!(!window.state.closing.take_going());
        assert!(!window.state.closing.applying);
        assert_eq!(window.state.route.page(), Page::Curves);
    }

    /// "closes at once where the store is heard nowhere yet": with every
    /// output at the BIOS there is no question after the store, and the
    /// window goes with its receipt.
    #[test]
    fn applying_closes_at_once_where_the_store_is_heard_nowhere() {
        let mut window = asked_to_close();
        if let Some(status) = window.model.status.as_mut() {
            status.holding = Some("released".to_owned());
        }
        window.run(1);
        assert!(apply_and_close(&mut window));
        window.answer_from_mock();
        window.run(3);
        assert!(window.try_find(Role::AlertDialog, KEPT).is_none());
        assert!(window.state.closing.take_going());
    }

    /// "keeps the window where the store is refused, and the editor says
    /// why".
    #[test]
    fn applying_keeps_the_window_where_the_store_is_refused() {
        let mut window = asked_to_close();
        assert!(apply_and_close(&mut window));
        refused_with(&mut window, &Failure::of(FailureCode::InternalError));
        assert!(!window.state.closing.take_going());
        assert!(!window.state.closing.applying);
        assert!(window.state.curve_editor.curves.dirty());
        assert!(window.state.curve_editor.curves.trouble.is_some());
    }

    /// "asks about the service's warnings first, and keeps the window
    /// where they are not confirmed" (ADR-0039).
    #[test]
    fn applying_keeps_the_window_where_the_warnings_are_not_confirmed() {
        let mut window = asked_to_close();
        assert!(apply_and_close(&mut window));
        refused_with(
            &mut window,
            &Failure {
                code: FailureCode::NeedsConfirmation,
                data: Some(json!({ "issues": [{
                    "path": "curves[0].points", "message": "falls", "level": "warn",
                    "code": "curve_falls"
                }] })),
            },
        );
        let speech = window.state.speech;
        assert!(
            window
                .try_find(Role::AlertDialog, speech.curve_warning_title())
                .is_some()
        );
        assert!(!window.state.closing.take_going());
        window.press(Role::Button, speech.cancel());
        window.run(2);
        assert!(!window.state.closing.take_going());
        assert!(!window.state.closing.applying);
        assert!(window.state.curve_editor.curves.dirty());
    }

    /// "sends nothing where „Übernehmen“ would not take a press, and keeps
    /// the window on the editor": a session without the right "Bedienen".
    #[test]
    fn applying_sends_nothing_where_the_editor_would_not_store() {
        let mut window = asked_to_close();
        if let Some(connection) = window.model.connection.as_mut() {
            connection.rights = vec![hwcockpit_ipc::Right::Read];
        }
        window.run(1);
        assert!(!apply_and_close(&mut window));
        window.run(2);
        assert!(!window.state.closing.applying);
        assert!(!window.state.closing.take_going());
        assert!(window.state.curve_editor.curves.dirty());
    }

    // Ending the program over the draft (decided on 2026-11-14): "HardwareCockpit
    // beenden" in the palette and "Beenden" in the tray's menu ask the same
    // question first, in the words of ending, and its answers end the
    // program. The tray's choice reaches the frame as `App::quit_asked`
    // hands it over, through `State::quit_requested`; the palette's is
    // pressed.

    /// "HardwareCockpit beenden" run from the palette, as a person who walked to
    /// it does.
    fn quit_from_the_palette(window: &mut Window) {
        window.ctrl(Key::K);
        window.run(1);
        window.state.command_palette.selected = Some("actions/quit".to_owned());
        window.key(Key::Enter);
        window.run(2);
    }

    /// "Beenden" chosen in the tray's menu while the window is open, as
    /// `App::quit_asked` hands it to the frame: says whether the program
    /// ends at once.
    fn quit_from_the_tray(window: &mut Window) -> bool {
        let at_once = window.state.quit_requested();
        window.run(2);
        at_once
    }

    /// "asks first from the palette, in the words of ending, with the
    /// keyboard on „Weiter bearbeiten“": the program not ended, the
    /// question standing with its three answers in the order Tab reaches
    /// them.
    #[test]
    fn quitting_from_the_palette_over_a_draft_asks_first_in_the_words_of_ending() {
        let mut window = drafted();
        quit_from_the_palette(&mut window);
        assert!(!window.state.command_palette.open);
        assert!(!window.state.take_quit(), "not before it is answered");
        assert!(window.state.closing.asking);
        let speech = window.state.speech;
        let heading = speech.quit_unsaved(&window.state.closing.names);
        assert_eq!(
            heading,
            "Ungespeicherte Änderungen an „CPU“ – HardwareCockpit trotzdem beenden?"
        );
        let buttons: Vec<String> = window
            .under(Role::AlertDialog, &heading)
            .into_iter()
            .filter(|node| node.role == Role::Button)
            .map(|node| node.name)
            .collect();
        assert_eq!(
            buttons,
            [
                speech.close_keep_editing(),
                speech.quit_discard(),
                speech.quit_apply()
            ]
        );
        let on = window
            .focused()
            .unwrap_or_else(|| panic!("the keyboard somewhere"));
        assert_eq!(on.name, speech.close_keep_editing());
    }

    /// "ends the program once on „Ohne Speichern beenden“, and closes no
    /// window for it".
    #[test]
    fn quitting_from_the_palette_ends_the_program_once_on_discarding() {
        let mut window = drafted();
        quit_from_the_palette(&mut window);
        window.press(Role::Button, window.state.speech.quit_discard());
        window.run(1);
        assert!(!window.state.closing.asking);
        assert!(!window.state.closing.take_going(), "no close besides");
        assert!(window.state.take_quit());
        assert!(!window.state.take_quit(), "asked once");
    }

    /// "quits nothing on „Weiter bearbeiten“, and leads to the editor".
    #[test]
    fn staying_quits_nothing_and_leads_to_the_editor() {
        let mut window = drafted();
        quit_from_the_palette(&mut window);
        window.press(Role::Button, window.state.speech.close_keep_editing());
        window.run(1);
        assert!(!window.state.closing.asking);
        assert!(!window.state.take_quit());
        assert!(!window.state.closing.take_going());
        assert_eq!(window.state.route.page(), Page::Curves);
        assert!(window.state.curve_editor.curves.dirty());
    }

    /// "asks first from the tray, and ends the program on „Ohne Speichern
    /// beenden“".
    #[test]
    fn quitting_from_the_tray_over_a_draft_asks_first_and_ends_on_discarding() {
        let mut window = drafted();
        assert!(!quit_from_the_tray(&mut window));
        let speech = window.state.speech;
        let heading = speech.quit_unsaved(&window.state.closing.names);
        assert!(window.try_find(Role::AlertDialog, &heading).is_some());
        assert!(!window.state.take_quit(), "not before it is answered");
        window.press(Role::Button, speech.quit_discard());
        window.run(1);
        assert!(window.state.take_quit());
        assert!(!window.state.closing.take_going(), "no close besides");
    }

    /// "ends the program from the tray's question once the store is kept,
    /// and not before": the store sent from the curves page, the question
    /// after it standing and the program kept until „Beibehalten“.
    #[test]
    fn applying_from_the_tray_s_question_ends_the_program_once_the_store_is_kept() {
        let mut window = drafted();
        assert!(!quit_from_the_tray(&mut window));
        assert!(apply_and_close(&mut window));
        window.answer_from_mock();
        window.run(3);
        assert!(window.try_find(Role::AlertDialog, KEPT).is_some());
        assert!(!window.state.take_quit(), "not before it is kept");
        window.press(Role::Button, window.state.speech.keep());
        window.run(2);
        assert!(!window.state.closing.take_going(), "no close besides");
        assert!(window.state.take_quit());
        assert!(!window.state.take_quit(), "asked once");
    }

    /// "keeps the program where the store is taken back": „Zurücknehmen“ on
    /// the question after it leaves the window open on the editor.
    #[test]
    fn applying_from_the_tray_s_question_keeps_the_program_where_the_store_is_taken_back() {
        let mut window = drafted();
        assert!(!quit_from_the_tray(&mut window));
        assert!(apply_and_close(&mut window));
        window.answer_from_mock();
        window.run(3);
        window.press(Role::Button, window.state.speech.take_back());
        window.answer_from_mock();
        window.run(3);
        assert!(!window.state.take_quit());
        assert!(!window.state.closing.applying);
        assert_eq!(window.state.route.page(), Page::Curves);
    }

    /// "ends the program from the tray at once where nothing is unsaved":
    /// no question.
    #[test]
    fn quitting_from_the_tray_goes_at_once_where_nothing_is_unsaved() {
        let mut window = Opening::default().open();
        assert!(quit_from_the_tray(&mut window));
        assert!(!window.state.closing.asking);
        assert!(!window.state.focus.covered(), "no question");
    }
}
