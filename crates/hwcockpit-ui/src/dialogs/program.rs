// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The question when a program asks to deliver sensors of its own (ADR-0214).
//!
//! Which program, under which account, with which sensors - and "Zulassen"
//! or "Ablehnen". Drawn once by the frame, over whatever page is on screen:
//! a program asks whichever page is open. Nothing is decided here - the
//! answers go to the window's one list (`crate::consents`), which sends them
//! and holds the requests still to be asked: several in a row are asked one
//! after the other in this one dialog, which stays while the next stands.
//!
//! An alert dialog of the shell (`shell.rs`), 480 px wide: a press beside it
//! is no answer. Escape is one, of a kind - "later": the request goes on
//! waiting at the service, and the settings page has it. The keyboard
//! starts on "Ablehnen", the answer that lets nothing in.
//!
//! **A refusal of the service** is said over the buttons with the warning's
//! glyph, in the window's words; the question stays until it is answered or let
//! go. Both buttons refuse a press while an answer is on its way, and keep
//! their place in Tab's order. One refusal is not said here: `not_found`, a
//! request that left before its answer arrived. Nothing changed at the service
//! and there is nothing left to ask, so the question goes and a toast says that
//! the program no longer asks (ADR-0270; `crate::consents`).
//!
//! To a screen reader (`shell/access.rs`) the dialog is described by its
//! question, and what came of the answer is said as it arrives.

use egui::{Id, Rect, Ui, pos2, vec2};

use super::shell::{self, Action, GAP, Spec};
use crate::look::{self, Palette, size};
use crate::shell::State;
use crate::shell::icons::{self, Icon};
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::words::Words;

/// How wide the dialog is (`width="480px"`).
const WIDTH: f32 = 480.0;

/// The room over the foot beyond the shell's gap.
const FOOT_ABOVE: f32 = look::SPACE[2];

/// Where an inline glyph stands under its line's baseline, in em.
const GLYPH_DROP: f32 = 0.14;

/// The question, with every sensor and its kind (`question`).
pub(crate) fn question_of(asked: &hwcockpit_ipc::ConsentRequest, words: &dyn Words) -> String {
    let sensors: Vec<String> = asked
        .sensors
        .iter()
        .map(|sensor| {
            // The kind by its word, as the settings page's card says it.
            let kind = serde_json::to_value(sensor.kind)
                .ok()
                .and_then(|kind| kind.as_str().map(str::to_owned))
                .unwrap_or_default();
            words.program_sensor(&sensor.name, &kind)
        })
        .collect();
    words.program_asks(&asked.name, &asked.account_name, &sensors)
}

/// Draws the question while a request waits to be asked, and hands its
/// answers on.
#[expect(
    clippy::too_many_lines,
    reason = "the dialog's parts in the document's order"
)]
pub(crate) fn show(ui: &Ui, palette: &Palette, state: &mut State) {
    let Some(asked) = state.consents.question().cloned() else {
        return;
    };
    let id = Id::NULL.with("program dialog");
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let screen = ui.ctx().content_rect();
    let (_, inner) = shell::widths(screen, WIDTH);
    let measure = ui.painter().clone();
    let line = line_height(size::BODY);
    let lines = |text: &str, colour, first: f32| {
        wrapped(&measure, text, Face::Body, size::BODY, colour, inner, first)
    };
    let body = [
        lines(&question_of(&asked, words), palette.ink, 0.0),
        lines(words.program_asks_what(), palette.ink_dim, 0.0),
        lines(words.program_asks_later(), palette.ink_dim, 0.0),
    ];
    let space = Text::new(&measure, " ", Face::Body, size::BODY, 0.0, palette.ink).width();
    let refusal = state.consents.refused.as_ref().map(|failure| {
        lines(
            &words.programs_refusal(&failure.code.to_string()),
            palette.ink,
            size::BODY + space,
        )
    });
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let body_height = body
        .iter()
        .map(|part| part.len() as f32 * line)
        .sum::<f32>()
        + crate::shell::gaps(body.len(), GAP);
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let refusal_height = refusal
        .as_ref()
        .map_or(0.0, |said| GAP + said.len() as f32 * line);
    let content = line_height(size::HEAD)
        + GAP
        + body_height
        + refusal_height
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
    let mut y = dialog.heading(words.program_asks_title(), palette);
    // Its question and the two sentences under it (`AlertDialog.Description`).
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
    if let Some(said) = &refusal {
        y += GAP;
        // What came of the answer, said as a status.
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
            if index == 0 {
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
    let busy = state.consents.busy().is_some();
    let decline = id.with("decline");
    state.focus.trap_land(decline);
    let pressed = dialog.foot(
        y,
        &[
            (
                decline,
                Action::plain(words.program_decline()).refusing(busy, false),
            ),
            (
                id.with("allow"),
                Action::primary(words.program_allow()).refusing(busy, busy),
            ),
        ],
        palette,
        &mut state.focus,
    );
    match pressed {
        Some(0) => state.consents.answer(false, &mut state.requests),
        Some(_) => state.consents.answer(true, &mut state.requests),
        None if dialog.let_go(&state.focus) => state.consents.later(),
        None => {}
    }
}

#[cfg(test)]
mod tests {
    //! What the question says.

    use serde_json::json;

    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    #[test]
    fn it_names_the_program_its_account_and_every_sensor_with_its_kind() {
        let asked: hwcockpit_ipc::ConsentRequest = serde_json::from_value(json!({
            "id": "wasser-bruecke",
            "name": "Wasser-Brücke",
            "account": "S-1-5-21-1000-2000-3000-1009",
            "account_name": r"PC\Wasser",
            "validity_s": 30,
            "sensors": [
                { "id": "wasser-ein", "name": "Wasser ein", "kind": "temperature" },
                { "id": "pumpe", "name": "Pumpe", "kind": "speed" },
            ],
        }))
        .expect("a request");
        let de = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let said = question_of(&asked, &*de);
        assert!(said.starts_with(
            r"Das Programm „Wasser-Brücke“ (Konto PC\Wasser) möchte 2 Sensoren liefern:"
        ));
        assert!(said.contains("Wasser ein (Temperatur)"));
        assert!(said.contains("Pumpe (Drehzahl)"));
        assert!(said.ends_with("Zulassen?"));
        let en = Speech::new(Locale::restore(Some("en"), None, "de-DE"));
        assert!(question_of(&asked, &*en).contains("wants to deliver 2 sensors"));
    }
}

/// The question on the window against the made-up
/// service (`testing.rs`): the made-up program asks four seconds in.
#[cfg(test)]
#[cfg(feature = "mock")]
mod in_the_window {
    use egui::accesskit::Role;

    use crate::mock::address::{Address, ExternalWord};
    use crate::testing::Opening;
    use crate::words::Speech;

    /// "puts the focus on the answer that lets nothing in": "Ablehnen" has
    /// the keyboard as the question opens.
    #[test]
    fn the_keyboard_starts_on_the_answer_that_lets_nothing_in() {
        let mut window = Opening::default()
            .address(Address {
                external: ExternalWord::Asks,
                ..Address::PLAIN
            })
            .seconds(6)
            .open();
        window.answer_from_mock();
        window.run(3);
        let words = Speech::default();
        assert!(
            window.state.consents.question().is_some(),
            "{:#?}",
            window.spoken()
        );
        let at = window.focused().map(|widget| (widget.role, widget.name));
        assert_eq!(at, Some((Role::Button, words.program_decline().to_owned())));
    }

    /// `api.consents.list` with the made-up program allowed, as it is
    /// allowed, and asking for one sensor more (`mock/external.rs`).
    fn asking_for_more() -> serde_json::Value {
        use serde_json::json;
        let approval = json!({
            "id": "wasser-bruecke", "name": "Wasser-Brücke",
            "account": "S-1-5-21-1000-2000-3000-1002", "validity_s": 30,
            "sensors": [
                { "id": "wasser-ein", "name": "Wasser ein", "kind": "temperature" },
                { "id": "pumpe", "name": "Pumpe", "kind": "speed" },
                { "id": "durchfluss", "name": "Durchfluss", "kind": "flow" },
            ],
        });
        let mut more = approval.clone();
        more["account_name"] = json!(r"PC\Wasser");
        if let Some(sensors) = more["sensors"].as_array_mut() {
            sensors
                .push(json!({ "id": "wasser-aus", "name": "Wasser aus", "kind": "temperature" }));
        }
        json!({ "granted": [approval], "pending": [more] })
    }

    /// ADR-0270, as it was found: the made-up program is allowed with its three
    /// sensors and asks again - the list answered so by hand, as a running
    /// made-up service would after the program asked for more -, and its
    /// request leaves before "Ablehnen" arrives: the made-up service finds
    /// nothing waiting and answers `not_found`. The question goes, the toast
    /// says that the program no longer asks, the list is read again, and the
    /// approval and the three sensors stay.
    #[test]
    fn a_refusal_after_the_request_left_keeps_the_approval_and_says_so() {
        use std::cell::RefCell;

        use serde_json::{Value, json};

        use crate::mock::Step;

        let listed = asking_for_more();
        let mut window = Opening {
            steps: &[Step::Allow],
            ..Opening::default()
        }
        .address(Address {
            external: ExternalWord::Asks,
            ..Address::PLAIN
        })
        .seconds(6)
        .open();
        window.answer_from_mock_but(&|method, _, _| {
            (method == "api.consents.list").then(|| Ok(listed.clone()))
        });
        window.run(3);
        let words = Speech::default();
        assert_eq!(
            window
                .state
                .consents
                .question()
                .map(|asked| asked.id.as_str()),
            Some("wasser-bruecke"),
            "{:#?}",
            window.spoken()
        );

        window.press(Role::Button, words.program_decline());
        // What was asked, answered by the made-up service: allowed, nothing
        // waiting.
        let decided: RefCell<Vec<Value>> = RefCell::new(Vec::new());
        let answered = window.answer_from_mock_but(&|method, params, _| {
            if method == "api.consents.decide" {
                decided.borrow_mut().push(params.clone());
            }
            None
        });
        window.run(3);

        assert_eq!(
            decided.into_inner(),
            [json!({ "id": "wasser-bruecke", "allow": false })]
        );
        let at = |method: &str| answered.iter().position(|each| each == method);
        assert!(
            at("api.consents.decide") < at("api.consents.list")
                && at("api.consents.decide").is_some(),
            "the list read again: {answered:?}"
        );
        assert!(window.state.consents.question().is_none());
        assert!(window.state.consents.refused.is_none());
        let said = words.program_no_longer_asks("Wasser-Brücke");
        assert!(
            window
                .state
                .toasts
                .receipts()
                .any(|toast| toast.title == said),
            "{:#?}",
            window.spoken()
        );
        // Drawn, its first line at least where it wraps.
        let texts = window.texts();
        assert!(
            texts
                .iter()
                .any(|text| text.chars().count() > 10 && said.starts_with(text.as_str())),
            "{texts:?}"
        );
        assert_eq!(
            window
                .state
                .consents
                .granted
                .iter()
                .map(|client| client.id.as_str())
                .collect::<Vec<_>>(),
            ["wasser-bruecke"],
            "the approval stays"
        );
        assert_eq!(
            window
                .model
                .sensors
                .iter()
                .filter(|sensor| sensor.id.starts_with("ext/wasser-bruecke/"))
                .count(),
            3,
            "the sensors stay"
        );
    }
}
