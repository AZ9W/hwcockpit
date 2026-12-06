// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The question before the service is stopped, restarted or disabled
//! (decided on 2026-10-11, ADR-0129).
//!
//! Drawn once by the frame, over whatever page is on screen: the service's
//! page and the palette raise it through the window's one store
//! (`crate::stopping`), which sends the answer. An alert dialog of the shell
//! (`shell.rs`), 480 px wide: a press beside it is no answer, the keyboard
//! starts on the answer that changes nothing, and Escape gives that answer
//! too - but not while a "yes" is carried out, which nothing takes back.
//!
//! **What it says, in the order somebody needs it**: what happens - the
//! first sentence, in the ink -, then in the dimmer ink for how long and the
//! way back, the other action somebody may have meant, and that Windows will
//! ask; each 10 px apart. Where the machine has no output
//! HardwareCockpit may write (`nothing_to_control`), the stop and the restart say
//! what is lost - the watching - instead, and the stop leaves out the
//! sentence that points at "Alles ans BIOS", which does not stand there.
//!
//! **What came of the answer** stands over the buttons once there is
//! something to say: a declined prompt in the voice of the
//! sentences above, everything else with the warning's glyph; no room while
//! there is nothing. The answering button carries the shield, as Windows
//! asks after it, and says while it waits what it waits for; both buttons
//! refuse a press then and keep their place in Tab's order.
//!
//! To a screen reader (`shell/access.rs`) the dialog is described by what it
//! asks, the answering button by Windows' question and what came of the
//! last answer, and the outcome is said as it arrives.

use egui::{Id, Rect, Ui, pos2, vec2};

use super::shell::{self, Action, GAP, Spec};
use crate::look::{self, Palette, size};
use crate::shell::State;
use crate::shell::icons::{self, Icon};
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::stopping::{Phase, Question};
use crate::words::Words;

/// How wide the dialog is (`width="480px"`).
const WIDTH: f32 = 480.0;

/// The room over the foot beyond the shell's gap.
const FOOT_ABOVE: f32 = look::SPACE[2];

/// Where an inline glyph stands under its line's baseline, in em.
const GLYPH_DROP: f32 = 0.14;

/// What a question says on this machine: its heading, what happens, what
/// else there is to know, and the word on the answering button (`SAID`,
/// `here`).
struct Said {
    heading: &'static str,
    what: &'static str,
    more: Vec<String>,
    answer: &'static str,
}

/// The sentences of `question`, the measuring ones where the machine has
/// no output HardwareCockpit may write.
fn said(question: Question, measuring: bool, words: &dyn Words) -> Said {
    match question {
        Question::Stop if measuring => Said {
            heading: words.service_stop_title(),
            what: words.service_stop_what_measuring(),
            more: vec![words.service_stop_until()],
            answer: words.service_stop_do(),
        },
        Question::Stop => Said {
            heading: words.service_stop_title(),
            what: words.service_stop_what(),
            more: vec![words.service_stop_until(), words.service_stop_not_release()],
            answer: words.service_stop_do(),
        },
        Question::Restart => Said {
            heading: words.service_restart_title(),
            what: if measuring {
                words.service_restart_what_measuring()
            } else {
                words.service_restart_what()
            },
            more: vec![
                if measuring {
                    words.service_restart_after_measuring()
                } else {
                    words.service_restart_after()
                }
                .to_owned(),
            ],
            answer: words.service_restart_do(),
        },
        Question::Disable => Said {
            heading: words.service_disable_title(),
            what: words.service_disable_what(),
            more: vec![
                words.service_disable_runs_on().to_owned(),
                words.service_disable_back().to_owned(),
            ],
            answer: words.service_disable_do(),
        },
    }
}

/// What the answering button says: its verb, that Windows is being waited
/// for, or what the window waits for after Windows has answered (`doing`).
fn doing(phase: Phase, answer: &'static str, words: &dyn Words) -> &'static str {
    match phase {
        Phase::Idle => answer,
        Phase::Asking => words.waiting_for_windows(),
        Phase::Parting => words.service_stop_parting(),
        Phase::Returning => words.service_start_connecting(),
    }
}

/// What the answering button is described by: that Windows will ask, and
/// what came of the last answer where something did.
fn answer_described(words: &dyn Words, outcome: Option<&str>) -> String {
    match outcome {
        Some(said) => format!("{} {said}", words.service_start_asks()),
        None => words.service_start_asks().to_owned(),
    }
}

/// Draws the question while the store asks it, and hands its answers on.
#[expect(
    clippy::too_many_lines,
    reason = "the dialog's parts in the document's order"
)]
pub(crate) fn show(ui: &Ui, measuring: bool, palette: &Palette, state: &mut State) {
    if !state.stopping.asking {
        return;
    }
    let id = Id::NULL.with("service stop dialog");
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let stopping = state.stopping.clone();
    let here = said(stopping.question, measuring, words);
    let screen = ui.ctx().content_rect();
    let (_, inner) = shell::widths(screen, WIDTH);
    let measure = ui.painter().clone();
    let line = line_height(size::BODY);
    let lines = |text: &str, colour, first: f32| {
        wrapped(&measure, text, Face::Body, size::BODY, colour, inner, first)
    };
    let mut body: Vec<Vec<Text>> = vec![lines(here.what, palette.ink, 0.0)];
    for sentence in &here.more {
        body.push(lines(sentence, palette.ink_dim, 0.0));
    }
    body.push(lines(words.service_start_asks(), palette.ink_dim, 0.0));
    // What came of the last answer: the glyph and a space before it, where
    // it is not a declined prompt.
    let space = Text::new(&measure, " ", Face::Body, size::BODY, 0.0, palette.ink).width();
    let outcome = stopping.outcome.as_ref().map(|outcome| {
        let quiet = outcome.quiet();
        let says = outcome.says(stopping.question, words);
        let first = if quiet { 0.0 } else { size::BODY + space };
        (
            quiet,
            lines(
                &says,
                if quiet { palette.ink_dim } else { palette.ink },
                first,
            ),
        )
    });
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let lines_of = |parts: &[Vec<Text>]| {
        parts
            .iter()
            .map(|part| part.len() as f32 * line)
            .sum::<f32>()
            + crate::shell::gaps(parts.len(), GAP)
    };
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let outcome_height = outcome
        .as_ref()
        .map_or(0.0, |(_, said)| GAP + said.len() as f32 * line);
    let content = line_height(size::HEAD)
        + GAP
        + lines_of(&body)
        + outcome_height
        + GAP
        + FOOT_ABOVE
        + shell::action_height();
    let dialog = shell::open(
        ui,
        id,
        Spec {
            width: WIDTH,
            alert: true,
            fractional: false,
        },
        content,
        palette,
        &mut state.focus,
    );
    let left = dialog.inner.min.x;
    let mut y = dialog.heading(here.heading, palette);
    // What it asks, the sentences under it and what the button sets off
    // (`AlertDialog.Description`).
    dialog.describe(&shell::said_of(&body));
    for (index, part) in body.iter().enumerate() {
        if index > 0 {
            y += GAP;
        }
        for text in part {
            text.paint_in_line(&dialog.painter, pos2(left, y), line);
            y += line;
        }
    }
    if let Some((quiet, said)) = &outcome {
        y += GAP;
        // What came of the press, said as a status.
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        crate::shell::access::live(
            &dialog.sheet,
            Rect::from_min_size(
                pos2(left, y),
                vec2(dialog.inner.width(), line * said.len() as f32),
            ),
            crate::shell::access::Tone::Status,
        );
        for (index, text) in said.iter().enumerate() {
            let mut x = left;
            if index == 0 && !quiet {
                let baseline = y + text.baseline_in(line);
                icons::paint(
                    &dialog.sheet,
                    Icon::Warning,
                    Rect::from_min_size(
                        pos2(left, baseline + GLYPH_DROP * size::BODY - size::BODY),
                        vec2(size::BODY, size::BODY),
                    ),
                    palette.warn,
                );
                x += size::BODY + space;
            }
            text.paint_in_line(&dialog.painter, pos2(x, y), line);
            y += line;
        }
    }
    y += GAP + FOOT_ABOVE;
    let busy = stopping.busy();
    let cancel = id.with("cancel");
    state.focus.trap_land(cancel);
    let described = answer_described(
        words,
        stopping
            .outcome
            .as_ref()
            .map(|outcome| outcome.says(stopping.question, words))
            .as_deref(),
    );
    let pressed = dialog.foot(
        y,
        &[
            (cancel, Action::plain(words.cancel()).refusing(busy, false)),
            (
                id.with("confirm"),
                Action::primary(doing(stopping.phase, here.answer, words))
                    .with_glyph(Icon::Shield)
                    .refusing(busy, busy)
                    .described(&described),
            ),
        ],
        palette,
        &mut state.focus,
    );
    match pressed {
        Some(0) => state.stopping.decline(),
        Some(_) => state.stopping.confirm(&mut state.requests),
        None if dialog.let_go(&state.focus) => state.stopping.decline(),
        None => {}
    }
}

#[cfg(test)]
mod tests {
    //! What the question says, in German and in English.

    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn speech(language: &str) -> Speech {
        Speech::new(Locale::restore(Some(language), None, "de-DE"))
    }

    #[test]
    fn the_stop_says_what_happens_for_how_long_and_what_else_was_perhaps_meant() {
        let de = speech("de");
        let stop = said(Question::Stop, false, &*de);
        assert_eq!(stop.heading, "Dienst beenden?");
        assert!(
            stop.what
                .starts_with("Alle Lüfter gehen sofort ans BIOS zurück.")
        );
        assert_eq!(stop.more.len(), 2);
        assert!(stop.more[0].contains("„Dienst starten“"));
        assert!(stop.more[1].contains("„Alles ans BIOS“"));
        assert!(stop.more[1].contains("„Ausgänge“"));
        assert_eq!(stop.answer, "Dienst beenden");
        // Where nothing may be written, the watching, and no pointer to a
        // button that does not stand there.
        let measuring = said(Question::Stop, true, &*de);
        assert!(measuring.what.contains("für sie ändert sich nichts"));
        assert_eq!(measuring.more.len(), 1);
    }

    #[test]
    fn a_restart_says_that_the_bios_has_the_fans_for_the_moment_in_between() {
        let de = speech("de");
        let restart = said(Question::Restart, false, &*de);
        assert_eq!(restart.heading, "Dienst neu starten?");
        assert!(restart.what.contains("steuert das BIOS alle Lüfter"));
        assert!(restart.more[0].contains("auch wenn vorher alles ans BIOS"));
        let en = speech("en");
        let disable = said(Question::Disable, false, &*en);
        assert_eq!(disable.heading, "Set the start type to “Disabled”?");
        assert_eq!(disable.answer, "Disable");
        assert_eq!(disable.more.len(), 2);
    }

    #[test]
    fn the_answering_button_says_what_it_waits_for() {
        let de = speech("de");
        assert_eq!(doing(Phase::Idle, "Dienst beenden", &*de), "Dienst beenden");
        assert_eq!(
            doing(Phase::Asking, "Dienst beenden", &*de),
            de.waiting_for_windows()
        );
        assert_eq!(
            doing(Phase::Parting, "Dienst beenden", &*de),
            "Dienst beendet – trennt …"
        );
        let en = speech("en");
        assert_eq!(
            doing(Phase::Parting, "Stop service", &*en),
            "Service stopped – disconnecting…"
        );
        assert_eq!(
            doing(Phase::Returning, "Restart service", &*en),
            en.service_start_connecting()
        );
    }

    /// "says before a restart what the moment in between lacks where the
    /// BIOS has the fans anyway (%s)": neither the moment's BIOS nor the
    /// profile afterwards, and Windows' question still.
    #[test]
    fn a_restart_says_what_the_moment_lacks_where_the_bios_has_the_fans_anyway() {
        let de = speech("de");
        let restart = said(Question::Restart, true, &*de);
        assert_ne!(restart.what, de.service_restart_what());
        assert!(
            !restart
                .more
                .contains(&de.service_restart_after().to_owned())
        );
        assert_eq!(
            restart.what,
            "Der Dienst wird beendet und gleich wieder gestartet. Für den Moment dazwischen überwacht HardwareCockpit nichts: keine Notfallregel, keine Alarme, keine Messwerte. Die Lüfter regelt auf diesem Rechner ohnehin das BIOS."
        );
        assert_eq!(
            restart.more,
            ["Danach misst und überwacht er wieder. Dieses Fenster verbindet sich von selbst neu."]
        );
    }

    /// "says each refusal the stop can be answered with in a sentence of its
    /// own": a timeout does not say that nothing was stopped, and a code
    /// this build does not know is said with the code.
    #[test]
    fn a_timeout_claims_nothing_and_an_unknown_refusal_keeps_its_code() {
        let de = speech("de");
        assert!(!de.service_stop_refusal("timeout").contains("nicht beendet"));
        assert!(
            de.service_stop_refusal("something_new")
                .contains("something_new")
        );
    }

    /// In English: "waits in English", "says the
    /// refusal %s in English", "says in English what the %s takes where the
    /// BIOS has the fans anyway", "says the restart's refusal %s in
    /// English", "says a declined change of the start type in English".
    #[test]
    fn the_question_waits_refuses_and_measures_in_english() {
        let en = speech("en");
        assert_eq!(
            doing(Phase::Asking, "Stop service", &*en),
            "Waiting for Windows…"
        );
        for (code, begins) in [
            (
                "declined",
                "The Windows prompt was declined. Nothing was stopped.",
            ),
            ("timeout", "The command line did not finish in time."),
            (
                "cli_missing",
                "The service was not stopped. The command line hwcockpit-cli.exe is missing",
            ),
            (
                "elevated_failed",
                "The service could not be stopped. This window cannot see why.",
            ),
            (
                "internal_error",
                "Stopping failed inside this program itself",
            ),
            (
                "something_new",
                "Stopping failed. The reason came as a code",
            ),
        ] {
            assert!(
                en.service_stop_refusal(code).contains(begins),
                "{code}: {}",
                en.service_stop_refusal(code)
            );
        }
        for (code, begins) in [
            (
                "declined",
                "The Windows prompt was declined. Nothing was restarted.",
            ),
            ("timeout", "The command line did not finish in time."),
            (
                "cli_missing",
                "The service was not restarted. The command line hwcockpit-cli.exe is missing",
            ),
            (
                "elevated_failed",
                "Restarting failed. This window cannot see why",
            ),
            (
                "internal_error",
                "Restarting failed inside this program itself",
            ),
            (
                "something_new",
                "Restarting failed. The reason came as a code",
            ),
        ] {
            assert!(
                en.service_restart_refusal(code).contains(begins),
                "{code}: {}",
                en.service_restart_refusal(code)
            );
        }
        for question in [Question::Stop, Question::Restart] {
            let measuring = said(question, true, &*en);
            let all = format!("{} {}", measuring.what, measuring.more.join(" "));
            assert!(
                all.contains("On this computer the BIOS controls the fans anyway"),
                "{all}"
            );
            assert!(!all.contains("go back to the BIOS"), "{all}");
            assert!(
                !all.contains("controls by the active profile again"),
                "{all}"
            );
        }
        assert_eq!(
            en.start_type_refusal("declined"),
            "The Windows prompt was declined."
        );
    }
}

/// The question on the window against the made-up
/// service (`testing.rs`): the question asked through the window's store,
/// as the palette's command and the service page's button ask it, and once
/// raised by the palette itself.
#[cfg(test)]
#[cfg(feature = "mock")]
mod in_the_window {
    use egui::Key;
    use egui::accesskit::Role;
    use egui_kittest::kittest::{NodeT, Queryable};

    use crate::mock::address::{Address, OutputsWord};
    use crate::stopping::Question;
    use crate::testing::{Opening, Window};

    /// The window with the question asked, as the palette's command or the
    /// service page's button asks it.
    fn asked(address: Address, question: Question) -> Window {
        let mut window = Opening::default().address(address).open();
        window.state.stopping.ask(question);
        window.run(3);
        window
    }

    /// "is described by all four, so that they are heard as it opens",
    /// "has two answers, the one that changes nothing first", "names the
    /// stopping answer by what Windows will do, and by what came of it",
    /// and "has the focus when the question opens".
    #[test]
    fn the_question_is_described_answers_cancel_first_and_starts_on_it() {
        let window = asked(Address::PLAIN, Question::Stop);
        let words = crate::words::Speech::default();
        let dialog = window.find(Role::AlertDialog, "Dienst beenden?");
        let description = dialog.description.clone().unwrap_or_default();
        for sentence in [
            words.service_stop_what().to_owned(),
            words.service_stop_until(),
            words.service_stop_not_release(),
            words.service_start_asks().to_owned(),
        ] {
            assert!(description.contains(&sentence), "{description}");
        }
        let answers: Vec<String> = window
            .get_by_role_and_label(Role::AlertDialog, "Dienst beenden?")
            .query_all_by_role(Role::Button)
            .map(|button| button.accesskit_node().label().unwrap_or_default())
            .collect();
        assert_eq!(answers, ["Abbrechen", "Dienst beenden"]);
        let stop = window.find(Role::Button, "Dienst beenden");
        assert_eq!(
            stop.description.as_deref(),
            Some(words.service_start_asks())
        );
        let focused = window.focused().map(|widget| (widget.role, widget.name));
        assert_eq!(focused, Some((Role::Button, "Abbrechen".to_owned())));
    }

    /// "names the stopping answer ... by what came of it": a declined
    /// prompt said under the question describes the answer as well.
    #[test]
    fn the_answer_is_described_by_what_came_of_it() {
        let mut window = asked(Address::PLAIN, Question::Stop);
        window.state.stopping.outcome = Some(crate::stopping::Outcome::Refused(
            crate::bridge::FailureCode::Declined,
        ));
        window.run(2);
        let words = crate::words::Speech::default();
        let stop = window.find(Role::Button, "Dienst beenden");
        assert_eq!(
            stop.description,
            Some(format!(
                "{} {}",
                words.service_start_asks(),
                words.service_stop_refusal("declined")
            ))
        );
    }

    /// "sends nobody to "Alles ans BIOS" ... (%s)" and "says before a
    /// restart what the moment in between lacks ... (%s)": the made-up
    /// machine with no output, and with none HardwareCockpit may write, says what
    /// the watching takes and nothing of the fans going back.
    #[test]
    fn a_machine_with_nothing_to_hand_over_is_told_what_the_watching_takes() {
        let words = crate::words::Speech::default();
        for outputs in [OutputsWord::None, OutputsWord::ReadOnly] {
            let address = Address {
                outputs,
                ..Address::PLAIN
            };
            let window = asked(address, Question::Stop);
            let said = window.texts().join(" ");
            assert!(!said.contains("Alles ans BIOS"), "{outputs:?}: {said}");
            assert!(said.contains(words.service_stop_what_measuring()), "{said}");
            let window = asked(address, Question::Restart);
            let said = window.texts().join(" ");
            assert!(
                !said.contains(words.service_restart_what()),
                "{outputs:?}: {said}"
            );
            assert!(
                said.contains(words.service_restart_what_measuring()),
                "{said}"
            );
        }
    }

    /// "goes to the heading of the page where what raised it is gone": the
    /// palette's field holds the keyboard when its command raises the
    /// question and is gone when the question is answered.
    #[test]
    fn the_keyboard_goes_to_the_page_s_heading_where_what_raised_it_is_gone() {
        let mut window = Window::open(Address::PLAIN);
        window.ctrl(Key::K);
        window.type_text("Dienst beenden");
        window.key(Key::Enter);
        window.run(3);
        assert!(
            window
                .try_find(Role::AlertDialog, "Dienst beenden?")
                .is_some(),
            "{:#?}",
            window.spoken()
        );
        assert!(!window.state.command_palette.open);
        window.key(Key::Escape);
        window.run(4);
        assert!(
            window
                .try_find(Role::AlertDialog, "Dienst beenden?")
                .is_none()
        );
        let heading = window.find(Role::Heading, "Übersicht");
        assert!(heading.focused, "{:?}", window.focused());
    }
}

/// "Dienst beenden": the question raised
/// from the service page's band and from the palette on the tests' window,
/// answered by the made-up Windows as `--mock-stop=` says (`errand_at`). The
/// service a stop takes away is the made-up service switched to its outage
/// (`--mock-scenario=offline`, `Window::readdress`) before the answer comes
/// back, as the pipe of a service that ends breaks before Windows reports
/// it; one a start brings back is switched to `normal`. Nothing is stopped.
#[cfg(test)]
#[cfg(feature = "mock")]
mod asked_on_the_page {
    use std::time::Instant;

    use egui::accesskit::Role;
    use egui::{Key, Modifiers, Rect, pos2};
    use egui_kittest::kittest::Queryable;

    use crate::mock::address::{Address, Scenario, StopWord};
    use crate::requests::Errand;
    use crate::testing::{Opening, Widget, Window};

    const QUESTION: &str = "Dienst beenden?";
    const ROW: &str = "Dienst beenden …";
    const STOP: &str = "Dienst beenden";
    const CANCEL: &str = "Abbrechen";
    const BAND: &str = "So steht der Dienst";
    const ASKS: &str = "Windows fragt dafür nach Administratorrechten.";
    const WAITING: &str = "Wartet auf Windows …";
    const PARTING: &str = "Dienst beendet – trennt …";
    const GONE: &str = "Der Dienst läuft nicht oder ist nicht erreichbar.";
    const STOPPED: &str = "Der Dienst läuft nicht.";
    const DECLINED: &str = "Die Nachfrage von Windows wurde abgelehnt. Beendet wurde nichts.";
    const FAILED: &str = "Der Dienst ließ sich nicht beenden. Warum, kann dieses Fenster nicht sehen. Solange es verbunden ist, läuft der Dienst weiter; beenden lässt er sich auch in den Windows-Diensten.";
    const STILL_CONNECTED: &str = "Windows meldet den Dienst als beendet – dieses Fenster ist aber weiter verbunden. Was ihm antwortet, läuft dann nicht als Windows-Dienst, sondern etwa in einer Konsole, und wurde nicht beendet.";

    /// The service's page of a window whose service runs, as `stop` says,
    /// once Windows has answered what the page asked as it opened.
    fn service_page(stop: StopWord) -> Window {
        let mut window = Opening::default()
            .address(Address {
                stop,
                ..Address::PLAIN
            })
            .page("system/service")
            .open();
        window.answer_from_mock();
        window
    }

    /// The made-up service as a stop leaves it: gone.
    fn gone() -> Address {
        Address {
            scenario: Scenario::Offline,
            ..Address::PLAIN
        }
    }

    fn question(window: &Window) -> Option<Widget> {
        window.try_find(Role::AlertDialog, QUESTION)
    }

    /// The answer that stops, whatever it says: the one button in the
    /// question that the sentence about Windows describes.
    fn stop_in(window: &Window) -> Widget {
        window
            .under(Role::AlertDialog, QUESTION)
            .into_iter()
            .find(|node| {
                node.role == Role::Button
                    && node
                        .description
                        .as_deref()
                        .is_some_and(|said| said.starts_with(ASKS))
            })
            .unwrap_or_else(|| panic!("the stopping answer in {:#?}", window.spoken()))
    }

    fn cancel_in(window: &Window) -> Widget {
        window
            .under(Role::AlertDialog, QUESTION)
            .into_iter()
            .find(|node| node.role == Role::Button && node.name == CANCEL)
            .unwrap_or_else(|| panic!("the answer no in {:#?}", window.spoken()))
    }

    /// What came of the answer, where the question says it.
    fn said_in(window: &Window) -> String {
        window
            .under(Role::AlertDialog, QUESTION)
            .into_iter()
            .find(|node| node.role == Role::Status)
            .map(|node| node.name)
            .unwrap_or_default()
    }

    /// The alerts that say something.
    fn alerts_said(window: &Window) -> Vec<String> {
        window
            .find_all(Role::Alert)
            .into_iter()
            .map(|alert| alert.name)
            .filter(|said| !said.trim().is_empty())
            .collect()
    }

    /// What a region says, one space between its nodes.
    fn band_said(window: &Window) -> String {
        window
            .under(Role::Region, BAND)
            .iter()
            .map(|node| node.name.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// What the keyboard is on, by role and name.
    fn on(window: &Window) -> Option<(Role, String)> {
        window.focused().map(|widget| (widget.role, widget.name))
    }

    fn button(name: &str) -> (Role, String) {
        (Role::Button, name.to_owned())
    }

    /// The button that raises the question, with the keyboard on it, and
    /// Enter.
    fn ask_by_keyboard(window: &mut Window) {
        window.get_by_role_and_label(Role::Button, ROW).focus();
        window.step();
        window.key(Key::Enter);
        window.run(2);
        assert!(question(window).is_some(), "{:#?}", window.spoken());
    }

    /// The stops asked of the made-up Windows since this was last asked,
    /// answered as `--mock-stop=` says: how many.
    fn stops_answered(window: &mut Window) -> usize {
        window
            .answer_from_mock()
            .iter()
            .filter(|errand| *errand == "Stop")
            .count()
    }

    /// Whether a box lies inside another, to half a point.
    fn inside(inner: Rect, outer: Rect) -> bool {
        outer.expand(0.5).contains_rect(inner)
    }

    /// The question inside the window, whole, its answers inside it, and
    /// nothing lying over it.
    fn whole(window: &Window) {
        let size = window.size();
        let around = question(window)
            .unwrap_or_else(|| panic!("the question"))
            .rect;
        assert!(
            inside(around, Rect::from_min_size(pos2(0.0, 0.0), size)),
            "{around:?} in {size:?}"
        );
        for answer in [cancel_in(window), stop_in(window)] {
            assert!(inside(answer.rect, around), "{answer:?} in {around:?}");
        }
        let (sampled, covered) = window.cover_of(around);
        assert!(sampled > 0);
        assert_eq!(covered, []);
    }

    /// "the page's button opens the question inside the window, 1240 by
    /// 760" and "760 by 520": opened as the window opens and made small
    /// then, the button a plain button in the band; the question says its
    /// sentences and that Windows will ask, stands whole inside the window
    /// with both answers in it, and nothing lies over it.
    #[test]
    fn the_page_s_button_opens_the_question_inside_the_window() {
        for (width, height) in [(1240.0, 760.0), (760.0, 520.0)] {
            let mut window = service_page(StopWord::Ok);
            window.resize(width, height);
            let row = window
                .under(Role::Region, BAND)
                .into_iter()
                .find(|node| node.role == Role::Button && node.name == ROW)
                .unwrap_or_else(|| panic!("the band's button at {width}"));
            assert!(!row.disabled);
            window.press(Role::Button, ROW);
            window.run(2);
            let said = window.texts().join(" ");
            for begins in [
                "Alle Lüfter gehen sofort ans BIOS zurück.",
                "Das bleibt so, bis der Dienst wieder",
                "Sollen nur die Lüfter ans BIOS gehen,",
                ASKS,
            ] {
                assert!(said.contains(begins), "{width}: {begins} in {said}");
            }
            assert_eq!(stop_in(&window).name, STOP);
            whole(&window);
        }
    }

    /// "the question opens with the keyboard on the answer that changes
    /// nothing, and keeps it inside": two stops, round again either way.
    #[test]
    fn the_question_opens_on_the_answer_that_changes_nothing_and_keeps_the_keyboard() {
        let mut window = service_page(StopWord::Ok);
        ask_by_keyboard(&mut window);
        assert_eq!(on(&window), Some(button(CANCEL)));
        window.key(Key::Tab);
        assert_eq!(on(&window), Some(button(STOP)));
        window.key(Key::Tab);
        assert_eq!(on(&window), Some(button(CANCEL)));
        window.key_with(Modifiers::SHIFT, Key::Tab);
        assert_eq!(on(&window), Some(button(STOP)));
    }

    /// "\"Abbrechen\" and Escape change nothing: nothing is asked, and
    /// the service runs on": each way back puts the keyboard on the button
    /// that raised it, a press beside the question is no answer, and no
    /// stop went to Windows.
    #[test]
    fn cancel_and_escape_change_nothing_and_a_press_beside_it_is_no_answer() {
        let mut window = service_page(StopWord::Ok);
        ask_by_keyboard(&mut window);
        let at = cancel_in(&window).rect.center();
        window.press_at(at);
        window.run(2);
        assert_eq!(question(&window), None);
        assert_eq!(on(&window), Some(button(ROW)));
        window.key(Key::Enter);
        window.run(2);
        assert!(question(&window).is_some());
        window.key(Key::Escape);
        window.run(2);
        assert_eq!(question(&window), None);
        assert_eq!(on(&window), Some(button(ROW)));
        window.key(Key::Enter);
        window.run(2);
        window.press_at(pos2(8.0, 400.0));
        window.run(2);
        assert!(question(&window).is_some());
        window.key(Key::Escape);
        window.run(2);
        assert_eq!(question(&window), None);
        assert_eq!(stops_answered(&mut window), 0);
        assert!(window.model.connected);
        assert!(!window.find(Role::Button, ROW).disabled);
    }

    /// "the stopping answer takes the service away, and \"Dienst starten\"
    /// brings it back": the answer waits for Windows and for nothing else,
    /// the question goes with the service, the panel says the rest with its
    /// one alert, the page says that the service does not run and offers
    /// the start in place of the stop, with the keyboard on the page's
    /// heading; the panel's start brings it back, the page's button waiting
    /// with it, one start for the two, and the question can be asked again.
    #[test]
    fn the_stopping_answer_takes_the_service_away_and_the_start_brings_it_back() {
        let mut window = service_page(StopWord::Ok);
        ask_by_keyboard(&mut window);
        let at = stop_in(&window).rect.center();
        window.press_at(at);
        assert_eq!(stop_in(&window).name, WAITING);
        window.readdress(gone());
        assert_eq!(stops_answered(&mut window), 1);
        window.run(3);
        assert_eq!(question(&window), None);
        assert!(!window.texts().join(" ").contains(PARTING));
        let panel = alerts_said(&window);
        assert_eq!(panel.len(), 1, "{panel:?}");
        assert!(panel[0].contains(GONE), "{panel:?}");
        let band = window.under(Role::Region, BAND);
        assert!(
            band_said(&window).contains(STOPPED),
            "{}",
            band_said(&window)
        );
        assert!(!band.iter().any(|node| node.name == ROW));
        let landed = window.focused().unwrap_or_else(|| panic!("the keyboard"));
        assert_eq!(
            (landed.role, landed.level, landed.name.as_str()),
            (Role::Heading, Some(1), "Dienst")
        );
        assert!(
            band.iter()
                .any(|node| node.role == Role::Button && node.name == "Dienst starten")
        );
        // The panel's button over the page: one press, and the page's
        // button of the same kind waits with it.
        let panel_start = window
            .find_all(Role::Button)
            .into_iter()
            .find(|node| node.name == "Dienst starten" && !band.contains(node))
            .unwrap_or_else(|| panic!("the panel's button"));
        window.press_at(panel_start.rect.center());
        assert!(
            window
                .under(Role::Region, BAND)
                .iter()
                .any(|node| node.role == Role::Button && node.name == WAITING)
        );
        assert!(window.answer_start(Ok(()), Instant::now()));
        window.readdress(Address::PLAIN);
        window.answer_from_mock();
        window.run(2);
        assert!(alerts_said(&window).iter().all(|said| !said.contains(GONE)));
        assert!(!window.find(Role::Button, ROW).disabled);
        assert!(
            !band_said(&window).contains(STOPPED),
            "{}",
            band_said(&window)
        );
        assert!(!window.state.starting.take_wanted());
        window.press(Role::Button, ROW);
        window.run(2);
        assert!(question(&window).is_some());
        assert_eq!(stops_answered(&mut window), 0);
    }

    /// "while it waits neither answer can be pressed, and Escape does not
    /// lose the answer": under `--mock-stop=stays` the page offers no stop
    /// and says why, so the question is raised from the palette; once
    /// answered, both answers rest and the keyboard stays, Enter and Escape
    /// change nothing, the answer says the service is parting, and six
    /// seconds later (`SETTLE`) the question says that nothing was stopped
    /// and hands the answers back, inside the window.
    #[test]
    fn while_it_waits_neither_answer_can_be_pressed_and_escape_does_not_lose_it() {
        let mut window = service_page(StopWord::Stays);
        let band = window.under(Role::Region, BAND);
        assert!(!band.iter().any(|node| node.name == ROW));
        assert!(
            band_said(&window)
                .contains("der unter Windows eingerichtete Dienst ist es nicht: Der läuft nicht."),
            "{}",
            band_said(&window)
        );
        window.ctrl(Key::K);
        window.type_text("Dienst beenden");
        window.key(Key::Enter);
        window.run(3);
        assert!(question(&window).is_some(), "{:#?}", window.spoken());
        window.get_by_role_and_label(Role::Button, STOP).focus();
        window.step();
        window.key(Key::Enter);
        let waiting = stop_in(&window);
        assert_eq!(waiting.name, WAITING);
        assert!(waiting.disabled && cancel_in(&window).disabled);
        assert!(waiting.focused, "{:?}", window.focused());
        window.key(Key::Enter);
        window.key(Key::Escape);
        window.run(1);
        assert!(question(&window).is_some());
        // Windows has answered "stopped", and the window is still connected.
        assert_eq!(stops_answered(&mut window), 1);
        window.run(2);
        assert_eq!(stop_in(&window).name, PARTING);
        window.key(Key::Escape);
        window.run(1);
        assert!(question(&window).is_some());
        let later = Instant::now() + crate::stopping::SETTLE;
        window.state.stopping.follow(true, later);
        window.run(2);
        // Its lines joined as a live region joins them (`access::live`):
        // the sentence broken after "Windows-" is read with a space there.
        assert_eq!(
            said_in(&window).split_whitespace().collect::<String>(),
            STILL_CONNECTED.split_whitespace().collect::<String>()
        );
        let stop = stop_in(&window);
        assert_eq!(stop.name, STOP);
        assert!(!stop.disabled && !cancel_in(&window).disabled);
        assert!(window.model.connected);
        let around = question(&window).map_or(Rect::NOTHING, |widget| widget.rect);
        assert!(around.min.y >= 0.0 && around.max.y <= 760.0, "{around:?}");
    }

    /// "a declined prompt is said in the question, which stays and can be
    /// answered again": empty until there is something to say; said as an
    /// answer, with no alert; nothing stopped; pressed again the old
    /// sentence goes while Windows asks and comes again; and no still
    /// closes it.
    #[test]
    fn a_declined_prompt_is_said_in_the_question_which_can_be_answered_again() {
        let mut window = service_page(StopWord::Declined);
        window.press(Role::Button, ROW);
        window.run(2);
        assert_eq!(said_in(&window), "");
        let at = stop_in(&window).rect.center();
        window.press_at(at);
        assert_eq!(stops_answered(&mut window), 1);
        window.run(2);
        assert_eq!(said_in(&window), DECLINED);
        assert_eq!(alerts_said(&window), Vec::<String>::new());
        let stop = stop_in(&window);
        assert_eq!(stop.name, STOP);
        assert!(!stop.disabled);
        assert!(window.model.connected);
        window.press_at(at);
        assert_eq!(stop_in(&window).name, WAITING);
        assert_eq!(said_in(&window), "");
        assert_eq!(stops_answered(&mut window), 1);
        window.run(2);
        assert_eq!(said_in(&window), DECLINED);
        let cancel = cancel_in(&window).rect.center();
        window.press_at(cancel);
        window.run(2);
        assert_eq!(question(&window), None);
    }

    /// "a stop that failed is said in the question, which still fits, 1240
    /// by 760" and "760 by 520": the longest thing the question says, whole
    /// inside the window, the sentence inside the question and over its
    /// answers.
    #[test]
    fn a_stop_that_failed_is_said_in_the_question_which_still_fits() {
        for (width, height) in [(1240.0, 760.0), (760.0, 520.0)] {
            let mut window = service_page(StopWord::Failed);
            window.resize(width, height);
            window.press(Role::Button, ROW);
            window.run(2);
            let at = stop_in(&window).rect.center();
            window.press_at(at);
            assert_eq!(stops_answered(&mut window), 1);
            window.run(3);
            assert_eq!(said_in(&window), FAILED);
            assert!(!stop_in(&window).disabled);
            assert!(window.model.connected);
            whole(&window);
            let around = question(&window).map_or(Rect::NOTHING, |widget| widget.rect);
            let said = window
                .under(Role::AlertDialog, QUESTION)
                .into_iter()
                .find(|node| node.role == Role::Status)
                .map_or(Rect::NOTHING, |node| node.rect);
            assert!(inside(said, around), "{said:?} in {around:?}");
            assert!(said.max.y <= stop_in(&window).rect.min.y + 0.5, "{said:?}");
        }
    }

    /// "the palette's command raises the same question, and the palette
    /// does not open over it": over the overview, with the keyboard on the
    /// answer no; Ctrl+K rests while it stands; answered no, the keyboard
    /// lands on the page's heading, and no stop went out.
    #[test]
    fn the_palette_raises_the_same_question_and_does_not_open_over_it() {
        let mut window = Opening::default().open();
        window.ctrl(Key::K);
        window.type_text("Dienst beenden");
        window.key(Key::Enter);
        window.run(3);
        assert!(!window.state.command_palette.open);
        assert!(question(&window).is_some());
        assert!(
            window
                .texts()
                .join(" ")
                .contains("Alle Lüfter gehen sofort ans BIOS zurück.")
        );
        assert_eq!(on(&window), Some(button(CANCEL)));
        window.ctrl(Key::K);
        window.run(1);
        assert!(!window.state.command_palette.open);
        assert!(question(&window).is_some());
        window.key(Key::Escape);
        window.run(3);
        assert_eq!(question(&window), None);
        let landed = window.focused().unwrap_or_else(|| panic!("the keyboard"));
        assert_eq!((landed.role, landed.level), (Role::Heading, Some(1)));
        assert!(
            window
                .errands()
                .iter()
                .all(|(errand, _)| *errand != Errand::Stop)
        );
    }
}
