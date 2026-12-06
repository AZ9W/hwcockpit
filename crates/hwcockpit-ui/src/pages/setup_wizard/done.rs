// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Step 4 of the setup, what is now in place.
//!
//! Read off what was saved, not off what was asked: the outputs regulated, the
//! ones left and why, the curves, the pumps, the profile in force, the fans
//! measured and the hand-back to the BIOS. Whether the fans follow the curves
//! is the service's answer (`system.status`), and the heading says only what
//! that answer holds. There is no way back into the step that saves;
//! "Einrichtung noch einmal durchlaufen" starts over.

use egui::{Rect, Ui, pos2, vec2};
use hwcockpit_config::FanRole;

use super::{
    Did, Item, ItemLine, Look, Part, STAGE_GAP, bar, bar_height, item, paint, panel_head,
    paragraph, stage_head, two_columns,
};
use crate::components::panel;
use crate::look::{self, Palette, SPACE, size};
use crate::presets::role_word;
use crate::setup::{Machine, PortState, Setup};
use crate::shell::State;
use crate::shell::icons::Icon;
use crate::shell::text::Face;
use crate::words::Words;

/// What holds now that the curves are stored (`standing`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Standing {
    /// The service says it regulates.
    Regulating,
    /// It takes no fan over at all (`setup.unarmed`).
    Held,
    /// Everything in between - right after the save, the ordinary case.
    Waiting,
}

/// What holds, by the service's word.
pub(super) fn standing(machine: &Machine<'_>) -> Standing {
    if machine.status.is_some_and(|status| status.regulating) {
        Standing::Regulating
    } else if !Setup::unarmed(machine).is_empty() {
        Standing::Held
    } else {
        Standing::Waiting
    }
}

/// The step's heading and its opening sentences.
pub(super) fn heading(machine: &Machine<'_>, words: &dyn Words) -> (&'static str, Vec<String>) {
    match standing(machine) {
        Standing::Regulating => (words.done_title(), vec![words.done_lede().to_owned()]),
        Standing::Held => {
            let mut ledes = vec![words.done_lede_held().to_owned()];
            for code in Setup::unarmed(machine) {
                ledes.push(format!(
                    "{} {}",
                    words.warning(&code),
                    words.warning_why(&code).unwrap_or_default()
                ));
            }
            (words.done_title_held(), ledes)
        }
        Standing::Waiting => {
            let mut ledes = vec![words.done_lede_waiting().to_owned()];
            // Not the wait itself: "nothing assigned" and "starting" are what
            // the status says until it has caught up with the save.
            if let Some(code) = machine
                .status
                .and_then(|status| status.holding.as_deref())
                .filter(|code| *code != "nothing_assigned" && *code != "starting")
            {
                ledes.push(words.done_holding(&words.holding(Some(code))));
            }
            (words.done_title_waiting(), ledes)
        }
    }
}

/// The buttons of the step's bar: start over, or finish - no way back.
pub(super) fn buttons(words: &dyn Words) -> [&'static str; 2] {
    [words.setup_again(), words.finish()]
}

/// A finding of good news: the tick in the colour of good news.
fn good_item<'a>(palette: &Palette, lines: Vec<ItemLine<'a>>) -> Item<'a> {
    Item {
        glyph: Icon::Done,
        colour: palette.good,
        lines,
    }
}

/// Draws step 4 from `top`; says how tall it stood with its bar, and what
/// was pressed.
#[expect(
    clippy::too_many_arguments,
    reason = "the step's place, what it reads and the frame's state"
)]
#[expect(clippy::too_many_lines, reason = "the summary's lines in their order")]
pub(super) fn show(
    ui: &Ui,
    left: f32,
    top: f32,
    width: f32,
    machine: &Machine<'_>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> (f32, Vec<Did>) {
    let painter = ui.painter().clone();
    let (title, ledes) = heading(machine, words);
    let mut y = top;
    // The held reasons are a strong warning and its sentence in one lede.
    let borrowed: Vec<&str> = ledes.iter().map(String::as_str).collect();
    y += stage_head(ui, left, y, width, title, &borrowed, palette);

    if let Some(saved) = state.setup.saved.clone() {
        y += STAGE_GAP;
        let ports = state
            .setup
            .ports(machine, &state.calibrations, &state.identifications);
        let name_of = |id: &str, hardware: &hwcockpit_ipc::ControlInfo| {
            saved
                .choice
                .names
                .get(id)
                .cloned()
                .unwrap_or_else(|| machine.display_name(hardware))
        };
        let left_alone: Vec<_> = ports
            .iter()
            .filter(|port| !saved.choice.controls.contains(&port.control.id))
            .collect();
        let names = |pick: &dyn Fn(PortState) -> bool| -> String {
            left_alone
                .iter()
                .filter(|port| pick(port.state))
                .map(|port| name_of(&port.control.id, port.control))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let skipped = names(&|state| !matches!(state, PortState::ReadOnly | PortState::Card));
        let read_only = names(&|state| state == PortState::ReadOnly);
        let with_card = names(&|state| state == PortState::Card);
        let regulated = saved.choice.controls.len();
        let measured = regulated.saturating_sub(saved.pumps);
        let regulated_said = words.regulated_ports(regulated, ports.len());
        let skipped_said = format!("{skipped}: {}", words.skipped_why());
        let read_only_said = format!("{read_only}: {}", words.read_only_port_why());
        let card_said = format!("{with_card}: {}", words.card_port_kept());
        let roles: Vec<&str> = saved
            .roles
            .iter()
            .map(|role: &FanRole| role_word(*role))
            .collect();
        let curves = words.curves_created(&roles, &saved.sensor_name, &saved.case_sensor_name);
        let pumps = words.pumps_run(saved.pumps, saved.choice.pump_curve);
        let profile = words.profile_active(words.preset_name(saved.choice.preset.id()));
        let calibrated = words.calibrated_fans(measured);

        let mut first_lines = vec![ItemLine::strong(&regulated_said)];
        if !skipped.is_empty() {
            first_lines.push(ItemLine::plain(&skipped_said));
        }
        if !read_only.is_empty() {
            first_lines.push(ItemLine::plain(&read_only_said));
        }
        if !with_card.is_empty() {
            first_lines.push(ItemLine::plain(&card_said));
        }
        let mut items = vec![
            good_item(palette, first_lines),
            good_item(palette, vec![ItemLine::strong(&curves)]),
        ];
        if saved.pumps > 0 {
            items.push(good_item(
                palette,
                vec![
                    ItemLine::strong(&pumps),
                    ItemLine::plain(words.pumps_run_why()),
                ],
            ));
        }
        items.push(good_item(palette, vec![ItemLine::strong(&profile)]));
        if measured > 0 {
            items.push(good_item(
                palette,
                vec![
                    ItemLine::strong(&calibrated),
                    ItemLine::plain(words.calibrated_fans_why()),
                ],
            ));
        }
        items.push(good_item(
            palette,
            vec![
                ItemLine::strong(words.handback_title()),
                ItemLine::plain(words.handback_why()),
            ],
        ));

        let two = two_columns(ui);
        let column = if two {
            (width - look::GAP) / 2.0
        } else {
            width
        };
        let head = 2.0 + 2.0 * SPACE[3] + super::line(size::TEXT);

        let ground = panel::ground(ui);
        panel_head(
            ui,
            left,
            y,
            column,
            Some((Icon::Done, palette.good)),
            words.set_up(),
            palette,
        );
        let mut at = y + head;
        for (index, found) in items.iter().enumerate() {
            at += item(ui, left, at, column, found, index == 0, palette);
        }
        let set_height = at + 1.0 - y;
        let set = Rect::from_min_size(pos2(left, y), vec2(column, set_height));
        panel::frame(ui, ground, set, palette);
        super::panel_region(ui, words.set_up(), set);

        let (keep_left, keep_top) = if two {
            (left + column + look::GAP, y)
        } else {
            (left, y + set_height + look::GAP)
        };
        let ground = panel::ground(ui);
        panel_head(
            ui,
            keep_left,
            keep_top,
            column,
            None,
            words.keep_it(),
            palette,
        );
        let room = column - 2.0 - 2.0 * SPACE[5];
        let (lines, high) = paragraph(
            &painter,
            words.autostart_where(),
            Face::Body,
            size::BODY,
            palette.ink_dim,
            room,
        );
        paint(
            &painter,
            &lines,
            pos2(keep_left + 1.0 + SPACE[5], keep_top + head + SPACE[4]),
            size::BODY,
        );
        let keep_height = head + 2.0 * SPACE[4] + high + 1.0;
        let keep = Rect::from_min_size(pos2(keep_left, keep_top), vec2(column, keep_height));
        panel::frame(ui, ground, keep, palette);
        super::panel_region(ui, words.keep_it(), keep);
        y += if two {
            set_height.max(keep_height)
        } else {
            set_height + look::GAP + keep_height
        };
    }

    let natural = y + look::GAP;
    let [again, finish] = buttons(words);
    let parts = [
        Part::Button {
            id: "again",
            word: again,
            look: Look::Ghost,
            enabled: true,
            did: Did::Again,
        },
        Part::Hint(words.next_stop().to_owned()),
        Part::Button {
            id: "finish",
            word: finish,
            look: Look::Primary,
            enabled: true,
            did: Did::Finish,
        },
    ];
    let did = bar(ui, left, natural, width, &parts, palette, state);
    (
        natural + bar_height(&painter, &parts, width, palette) - top,
        did,
    )
}

#[cfg(test)]
mod tests {
    //! What the last step says.

    use serde_json::json;

    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn machine_with<'a>(
        status: Option<&'a hwcockpit_ipc::SystemStatus>,
        info: Option<&'a hwcockpit_ipc::SystemInfo>,
    ) -> Machine<'a> {
        Machine {
            controls: &[],
            sensors: &[],
            layout: true,
            config: None,
            info,
            status,
            connected: true,
            operate: true,
            manage: false,
            proving: false,
        }
    }

    fn status(regulating: bool, holding: Option<&str>) -> hwcockpit_ipc::SystemStatus {
        serde_json::from_value(json!({
            "regulating": regulating, "holding": holding, "emergency": false,
            "emergency_state": "armed", "uptime_s": 1, "cycles": 1,
        }))
        .expect("status")
    }

    #[test]
    fn it_says_what_holds_not_what_was_hoped_for() {
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let regulating = status(true, None);
        let (title, ledes) = heading(&machine_with(Some(&regulating), None), &*speech);
        assert_eq!(title, speech.done_title());
        assert_eq!(ledes, [speech.done_lede()]);

        // The status on hand was asked for before the curves existed.
        let waiting = status(false, Some("nothing_assigned"));
        let (title, ledes) = heading(&machine_with(Some(&waiting), None), &*speech);
        assert_eq!(title, speech.done_title_waiting());
        assert!(
            !ledes
                .iter()
                .any(|lede| lede.contains(&speech.holding(Some("nothing_assigned"))))
        );

        let released = status(false, Some("released"));
        let (_, ledes) = heading(&machine_with(Some(&released), None), &*speech);
        assert!(ledes.contains(&speech.done_holding(&speech.holding(Some("released")))));

        let info: hwcockpit_ipc::SystemInfo = serde_json::from_value(json!({
            "service": "0.1.0", "protocol": 1, "driver": { "usable": true }, "chips": [],
            "warnings": ["emergency_unarmed"],
        }))
        .expect("info");
        let unarmed = status(false, Some("emergency_unarmed"));
        let (title, ledes) = heading(&machine_with(Some(&unarmed), Some(&info)), &*speech);
        assert_eq!(title, speech.done_title_held());
        assert!(ledes.iter().any(|lede| {
            lede.contains(speech.warning_why("emergency_unarmed").unwrap_or("missing"))
        }));
        assert!(!ledes.iter().any(|lede| lede == speech.done_lede()));
    }

    #[test]
    fn it_offers_no_way_back_into_the_step_that_saves() {
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let labels = buttons(&*speech);
        assert!(!labels.contains(&speech.back()));
        assert_eq!(labels, [speech.setup_again(), speech.finish()]);
    }
}
