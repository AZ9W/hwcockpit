// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The card "Programme mit eigenen Sensoren" of the settings page: the
//! programs allowed to deliver sensors of their own and the ones waiting
//! (ADR-0214), with the way to decide about each. The list is the
//! window's one store of programs (`consents.rs`), which reads it and
//! carries the decisions out.
//!
//! **What it shows**: one entry per program, by the name it gave itself, its
//! identifier under it in the type of an identifier, the account it runs
//! under - by the name Windows gives a program allowed, the name the pipe
//! found for a request -, its sensors with what each measures, and how long
//! a value counts.
//!
//! **Deciding**: a request waiting has "Ablehnen" and "Zulassen", the two
//! answers of the window's question - so a question let go is answered
//! here; a program allowed has "Zurücknehmen"; a program allowed that asks
//! for more has all three, and taking it back refuses the request with it,
//! in one call (ADR-0270).
//! Deciding takes the right "Bedienen": without it the list is shown, the
//! buttons rest at 45 %, and the card says why at its foot - as without the
//! service and before the list has been read (`locked`).
//!
//! **The layout**: what a program is on the left, a column 2 px
//! apart, its answers at the right edge 6 px apart, on the same line
//! where both fit with 12 px between them and under it otherwise, padded
//! 8 px and
//! 14 px, parted from the next by the row's hairline.
//!
//! **Not built yet**: what a screen reader is told beyond the buttons' words
//! (the list's name, the buttons' names, `program_*_named` in the
//! catalogue).

use egui::{Id, Rect, Ui, pos2, vec2};
use hwcockpit_config::{ApiClient, DEFAULT_VALIDITY_S};
use hwcockpit_ipc::ConsentRequest;

use crate::components::minor::Minor;
use crate::components::settings_row::{self, Hint};
use crate::consents::{Act, Consents};
use crate::look::{Palette, SPACE, size};
use crate::shell::text::{Face, Text, baseline_in, line_height, wrapped};
use crate::shell::{State, snapped};
use crate::words::Words;

/// One program as the card lists it: its approval, its request, or both - a
/// program allowed that asks for more (`Entry`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Entry<'a> {
    pub(super) id: &'a str,
    pub(super) name: &'a str,
    pub(super) allowed: Option<&'a ApiClient>,
    pub(super) asking: Option<&'a ConsentRequest>,
}

/// The programs, the allowed ones in the order the configuration holds them,
/// then those that only ask, in the order they asked (`entries`).
pub(super) fn entries(consents: &Consents) -> Vec<Entry<'_>> {
    let allowed = consents.granted.iter().map(|client| Entry {
        id: &client.id,
        name: &client.name,
        allowed: Some(client),
        asking: consents
            .pending
            .iter()
            .find(|request| request.id == client.id),
    });
    let asking = consents
        .pending
        .iter()
        .filter(|request| {
            !consents
                .granted
                .iter()
                .any(|client| client.id == request.id)
        })
        .map(|request| Entry {
            id: &request.id,
            name: &request.name,
            allowed: None,
            asking: Some(request),
        });
    allowed.chain(asking).collect()
}

/// Why nothing on the card can be decided right now (`locked`), in the
/// order the reasons matter.
pub(super) fn locked(
    connected: bool,
    read: bool,
    can_operate: bool,
    words: &dyn Words,
) -> Option<&str> {
    if !connected {
        Some(words.setting_needs_service())
    } else if !read {
        Some(words.setting_not_read())
    } else if !can_operate {
        Some(words.needs_operate_programs())
    } else {
        None
    }
}

/// The sentences under a program's name, in their order: its account, that
/// Windows knows no name for it, its sensors, how long a value counts, and
/// what an allowed program asks for besides.
pub(super) fn sentences(entry: &Entry<'_>, consents: &Consents, words: &dyn Words) -> Vec<String> {
    let sensors_of = |sensors: &[hwcockpit_config::ExternalSensor]| {
        sensors
            .iter()
            .map(|sensor| {
                let kind = serde_json::to_value(sensor.kind)
                    .ok()
                    .and_then(|kind| kind.as_str().map(str::to_owned))
                    .unwrap_or_default();
                words.program_sensor(&sensor.name, &kind)
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    // An account left out by the service - a window that may only read is
    // shown no account but its own (ADR-0225) - comes empty, and is
    // said as another account.
    let account = entry
        .allowed
        .map(|client| client.account.as_str())
        .filter(|sid| !sid.is_empty());
    let named = match entry.allowed {
        None => entry
            .asking
            .map(|request| request.account_name.clone())
            .filter(|name| !name.is_empty()),
        Some(client) => consents.accounts.get(&client.account).cloned().flatten(),
    };
    let mut said = vec![named.as_deref().or(account).map_or_else(
        || words.another_account().to_owned(),
        |name| words.program_account(name),
    )];
    if account.is_some_and(|sid| consents.accounts.get(sid) == Some(&None)) {
        said.push(words.operator_unknown().to_owned());
    }
    let sensors = entry
        .allowed
        .map(|client| client.sensors.as_slice())
        .or_else(|| entry.asking.map(|request| request.sensors.as_slice()))
        .unwrap_or_default();
    said.push(sensors_of(sensors));
    let validity = entry
        .allowed
        .map(|client| client.validity_s)
        .or_else(|| entry.asking.map(|request| request.validity_s))
        .unwrap_or(DEFAULT_VALIDITY_S);
    said.push(words.program_validity(validity));
    if let (Some(_), Some(asking)) = (entry.allowed, entry.asking) {
        said.push(format!(
            "{} {}",
            words.program_asks_more(),
            sensors_of(&asking.sensors)
        ));
    }
    said
}

/// Draws the card's body from `top` - under its head -, `width` wide; says
/// where it ends. A press decides through the store.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the card's parts in the document's order, and the frame's state"
)]
pub(super) fn body(
    ui: &Ui,
    id: Id,
    left: f32,
    top: f32,
    width: f32,
    connected: bool,
    can_operate: bool,
    palette: &Palette,
    state: &mut State,
) -> f32 {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let inner_left = left + SPACE[6];
    let inner = width - 2.0 * SPACE[6];
    let consents = std::mem::take(&mut state.consents);
    let locked = locked(connected, consents.read, can_operate, words);
    let busy = consents.busy().map(str::to_owned);
    let mut y = settings_row::paint_sentences(
        ui,
        &[Hint::of(words.programs_what())],
        inner_left,
        top + SPACE[5],
        inner,
        palette,
    ) + SPACE[5];
    let mut asked: Option<(String, String, Act)> = None;
    if consents.read {
        let listed = entries(&consents);
        if listed.is_empty() {
            y = settings_row::paint_sentences(
                ui,
                &[Hint::of(words.external_programs_none())],
                inner_left,
                y + SPACE[5],
                inner,
                palette,
            ) + SPACE[5];
        }
        for entry in &listed {
            let painter = ui.painter();
            painter.rect_filled(
                snapped(ui, Rect::from_min_size(pos2(left, y), vec2(width, 1.0))),
                0.0,
                palette.line_soft,
            );
            let entry_top = y + 1.0 + SPACE[3];
            let held = locked.is_some() || busy.is_some();
            let waiting = busy.as_deref() == Some(entry.id);
            // The answers, in the order they stand: refuse and allow for a
            // request, take back for an approval.
            let mut answers: Vec<(Minor, Act)> = Vec::new();
            if entry.asking.is_some() {
                answers.push((
                    Minor::new(painter, words.program_decline(), palette).held(held, false),
                    Act::Decline,
                ));
                answers.push((
                    Minor::new(painter, words.program_allow(), palette).held(held, waiting),
                    Act::Allow,
                ));
            }
            if entry.allowed.is_some() {
                answers.push((
                    Minor::new(painter, words.program_revoke(), palette).held(held, false),
                    Act::Revoke,
                ));
            }
            #[expect(clippy::cast_precision_loss, reason = "three buttons at most")]
            let answers_width = answers
                .iter()
                .map(|(button, _)| button.width())
                .sum::<f32>()
                + SPACE[2] * answers.len().saturating_sub(1) as f32;
            // What the program is: its name and the mark of a request, its
            // identifier, its sentences - as wide as its longest line.
            let said = sentences(entry, &consents, words);
            let name = Text::new(
                painter,
                entry.name,
                Face::Body,
                size::BODY,
                0.0,
                palette.ink,
            );
            let mark = entry.allowed.is_none().then(|| {
                Text::new(
                    painter,
                    words.program_waiting(),
                    Face::Body,
                    size::SMALL,
                    0.0,
                    palette.ink_dim,
                )
            });
            let ident = Text::new(
                painter,
                entry.id,
                Face::Mono,
                size::SMALL,
                0.0,
                palette.ink_faint,
            );
            let hint_width = |text: &str| {
                Text::new(painter, text, Face::Body, size::TEXT, 0.0, palette.ink_dim).width()
            };
            let who_wanted = said
                .iter()
                .map(|text| hint_width(text))
                .chain([
                    name.width() + mark.as_ref().map_or(0.0, |mark| SPACE[2] + mark.width()),
                    ident.width(),
                ])
                .fold(0.0_f32, f32::max);
            let beside = who_wanted + SPACE[5] + answers_width <= inner + 0.01;
            let who_width = if beside { who_wanted.min(inner) } else { inner };
            // The name's line, the mark on its baseline.
            let body_line = line_height(size::BODY);
            let mut at = entry_top;
            name.paint_in_line(painter, pos2(inner_left, at), body_line);
            if let Some(mark) = &mark {
                let baseline = at + baseline_in(Face::Body, size::BODY, body_line);
                mark.paint_on_baseline(painter, inner_left + name.width() + SPACE[2], baseline);
            }
            at += body_line + SPACE[0];
            for text in wrapped(
                painter,
                entry.id,
                Face::Mono,
                size::SMALL,
                palette.ink_faint,
                who_width,
                0.0,
            ) {
                text.paint_in_line(painter, pos2(inner_left, at), line_height(size::SMALL));
                at += line_height(size::SMALL);
            }
            for text in &said {
                at = settings_row::paint_sentences(
                    ui,
                    &[Hint::of(text)],
                    inner_left,
                    at + SPACE[0],
                    who_width,
                    palette,
                );
            }
            let (mut x, answers_top) = if beside {
                (inner_left + inner - answers_width, entry_top)
            } else {
                (inner_left, at + SPACE[3])
            };
            for (index, (button, act)) in answers.iter().enumerate() {
                if button.show(
                    ui,
                    id.with((entry.id, index)),
                    pos2(x, answers_top),
                    true,
                    palette,
                    state,
                ) && !held
                {
                    asked = Some((entry.id.to_owned(), entry.name.to_owned(), act.clone()));
                }
                x += button.width() + SPACE[2];
            }
            let bottom = if answers.is_empty() {
                at
            } else {
                at.max(answers_top + Minor::height())
            };
            y = bottom + SPACE[3];
        }
    }
    if let Some(locked) = locked {
        ui.painter().rect_filled(
            snapped(ui, Rect::from_min_size(pos2(left, y), vec2(width, 1.0))),
            0.0,
            palette.line_soft,
        );
        y = settings_row::paint_sentences(
            ui,
            &[Hint::of(locked)],
            inner_left,
            y + 1.0 + SPACE[5],
            inner,
            palette,
        ) + SPACE[5];
    }
    state.consents = consents;
    if let Some((program, name, act)) = asked {
        state
            .consents
            .decide(&program, &name, act, &mut state.requests);
    }
    y
}

#[cfg(test)]
mod tests {
    //! The list, and the card without the right.

    use serde_json::json;

    use super::*;
    use crate::words::Speech;

    const WATER_ACCOUNT: &str = "S-1-5-21-1000-2000-3000-1002";

    fn water() -> ApiClient {
        serde_json::from_value(json!({
            "id": "wasser-bruecke",
            "name": "Wasser-Brücke",
            "account": WATER_ACCOUNT,
            "validity_s": 30,
            "sensors": [
                { "id": "wasser-ein", "name": "Wasser ein", "kind": "temperature" },
                { "id": "pumpe", "name": "Pumpe", "kind": "speed" },
            ],
        }))
        .expect("an approval")
    }

    fn request(id: &str, name: &str, account: &str, sensors: &serde_json::Value) -> ConsentRequest {
        serde_json::from_value(json!({
            "id": id,
            "name": name,
            "account": "S-1-5-21-1000-2000-3000-1003",
            "account_name": account,
            "validity_s": 60,
            "sensors": sensors,
        }))
        .expect("a request")
    }

    #[test]
    fn it_says_that_there_is_nothing_to_list() {
        let mut consents = Consents::default();
        consents.read = true;
        assert_eq!(entries(&consents), []);
        assert_eq!(
            Speech::default().external_programs_none(),
            "Kein Programm zugelassen, keines fragt an."
        );
    }

    /// "lists the programs allowed and asking, with account, sensors and
    /// validity", and the program allowed that asks for more.
    #[test]
    fn it_lists_the_programs_allowed_and_asking_with_what_each_is() {
        let words = Speech::default();
        let lights = request(
            "licht",
            "Lichtsteuerung",
            r"PC\licht",
            &json!([{ "id": "gehaeuse", "name": "Gehäuse", "kind": "temperature" }]),
        );
        let more = ConsentRequest {
            id: "wasser-bruecke".to_owned(),
            name: "Wasser-Brücke".to_owned(),
            account: WATER_ACCOUNT.to_owned(),
            account_name: r"PC\wasser".to_owned(),
            validity_s: 30,
            sensors: serde_json::from_value(json!([
                { "id": "durchfluss", "name": "Durchfluss", "kind": "flow" }
            ]))
            .expect("sensors"),
        };
        let mut consents = Consents::default();
        consents.granted = vec![water()];
        consents.pending = vec![lights, more];
        consents.read = true;
        consents
            .accounts
            .insert(WATER_ACCOUNT.to_owned(), Some(r"PC\wasser".to_owned()));
        let listed = entries(&consents);
        assert_eq!(
            listed.iter().map(|entry| entry.id).collect::<Vec<_>>(),
            ["wasser-bruecke", "licht"]
        );
        assert!(listed[0].allowed.is_some() && listed[0].asking.is_some());
        assert_eq!(
            sentences(&listed[0], &consents, &*words),
            [
                r"Konto PC\wasser",
                "Wasser ein (Temperatur), Pumpe (Drehzahl)",
                "Ein Wert gilt 30 s, danach zeigt der Sensor keinen.",
                "Fragt nach weiteren Sensoren. Durchfluss (Durchfluss)",
            ]
        );
        assert_eq!(
            sentences(&listed[1], &consents, &*words),
            [
                r"Konto PC\licht",
                "Gehäuse (Temperatur)",
                "Ein Wert gilt 60 s, danach zeigt der Sensor keinen.",
            ]
        );
        // An account Windows knows no name for stands as its SID, with the
        // reason beside it.
        consents.accounts.insert(WATER_ACCOUNT.to_owned(), None);
        let listed = entries(&consents);
        let said = sentences(&listed[0], &consents, &*words);
        assert_eq!(said[0], format!("Konto {WATER_ACCOUNT}"));
        assert_eq!(said[1], words.operator_unknown());
    }

    /// ADR-0225: an account the service left out - it comes empty to a
    /// window that may only read - is said as another account, and Windows
    /// is not asked about it.
    #[test]
    fn an_account_left_out_is_said_as_another_account() {
        let words = Speech::default();
        let mut withheld = water();
        withheld.account.clear();
        let mut asking = request("licht", "Lichtsteuerung", "", &json!([]));
        asking.account.clear();
        let mut consents = Consents::default();
        consents.granted = vec![withheld];
        consents.pending = vec![asking];
        consents.read = true;
        let listed = entries(&consents);
        for entry in &listed {
            let said = sentences(entry, &consents, &*words);
            assert_eq!(said[0], "Ein anderes Konto");
            assert_ne!(
                said.get(1).map(String::as_str),
                Some(words.operator_unknown())
            );
        }
    }

    /// "shows the list, lets nothing be pressed, and says why".
    #[test]
    fn what_is_locked_is_said_in_the_order_it_matters() {
        let words = Speech::default();
        assert_eq!(
            locked(false, true, true, &*words),
            Some(words.setting_needs_service())
        );
        assert_eq!(
            locked(true, false, true, &*words),
            Some(words.setting_not_read())
        );
        assert_eq!(
            locked(true, true, false, &*words),
            Some(words.needs_operate_programs())
        );
        assert_eq!(locked(true, true, true, &*words), None);
        assert_eq!(
            words.needs_operate_programs(),
            "Zum Zulassen, Ablehnen und Zurücknehmen fehlt das Recht „Bedienen“. Das haben Konten aus der Gruppe Administratoren – melde dich unter Windows mit einem solchen Konto an."
        );
    }
}
