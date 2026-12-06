// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Proving one chip on this machine with one of its outputs (ADR-0173).
//!
//! One dialog for the whole life of a run, as the calibration's is: what
//! the run does and the choice of speed sensor before it, the four parts as
//! a checklist while it runs, and the verdict with its record after it -
//! following the window's one run (`crate::proof`), whoever started it.
//! Closing never stops anything; stopping is its own button and asks
//! nothing first.
//!
//! **A USB device** (ADR-0182) and **a graphics card's cooler** (ADR-0188) are
//! proven by the same run, with the device's sentences wherever the chip's
//! would name the board or the chip: the output goes back to the device, its
//! mark is "Gerät ungeprüft". Under the title stands the chip by its model, the
//! device by its name, or the card by the driver's; what a pass holds for is
//! the chip's family everywhere, this one device here, or every card of the
//! model here.
//!
//! What a pass changes is the service's to say: it lifts the mark, and the
//! window learns it from the layout and the status - "Chip ungeprüft" and
//! the button that led here go by themselves.
//!
//! **The first run of what it proves here takes the right to manage**
//! (ADR-0262). A session without it keeps "Nachweis starten", with a line
//! beside it that Windows asks once; a press runs the command line's `prove`
//! elevated (`Proofs::begin_elevated`), and the dialog follows that run by the
//! service's words as any other - the command line's end is said only where no
//! word of the run came, and a lost connection leaves such a run going, as one
//! started elsewhere.
//!
//! Drawn once by the frame, outside the pages and not over the setup, as a
//! modal dialog 560 px wide.
//!
//! "Protokoll speichern" writes the record through Windows' save dialog
//! (`Proofs::save`), waiting while that dialog is up; where it
//! went, or why it did not, stands over the buttons.
//!
//! Where the window is shorter than the dialog, it scrolls as a whole under
//! the wheel and to a control the keyboard reaches out of sight
//! (no taller than the window less 32 px, `shell::open_scrolling`,
//! `Dialog::end_scroll`).
//!
//! To a screen reader (`shell/access.rs`) the dialog is described by the
//! line under its title, and the outcome and the receipt are said as they
//! arrive, a bad banner as it appears. **Not built yet**: the checklist's
//! states in words.

use egui::{Id, Rect, Ui, pos2, vec2};

use super::bench::{
    self, CHOICE_HEIGHT, Choice, Edge, FIELD_COLUMN_GAP, FIELD_ROW_GAP, FOOT_ABOVE, Flow, Para,
};
use super::shell::{self, Action, Spec};
use crate::calibration::Calibrations;
use crate::look::{Palette, SPACE, size};
use crate::model::Model;
use crate::proof::{RunState, Stand, card_of, checklist, chip_of, device_of};
use crate::shell::State;
use crate::shell::icons::{self, Icon};
use crate::shell::text::{Face, Text, line_height};
use crate::words::Words;
use crate::words::shared::of_a_device;

/// How wide the dialog is.
const WIDTH: f32 = 560.0;

/// The room under the heading (4 px), under the chip's line (8 px), under
/// an outcome (12 px), over most parts (12 px), and round the heading of
/// the checklist and under the checklist (an em of the body's type).
const UNDER_HEADING: f32 = SPACE[1];
const UNDER_CHIP: f32 = SPACE[3];
const UNDER_OUTCOME: f32 = SPACE[5];
const ABOVE: f32 = SPACE[5];
const EM: f32 = size::BODY;

/// What a press in the dialog asks for, carried out once it is drawn.
enum Did {
    Close,
    Begin,
    Cancel,
    Save,
    Pick(String),
}

/// A speed sensor as the choice lists it, with why it is offered first.
fn option_label(
    sensor: &hwcockpit_ipc::SensorInfo,
    paired: Option<&str>,
    suggested: Option<&str>,
    control: &str,
    words: &dyn Words,
) -> String {
    let label = bench::sensor_label(sensor);
    let why = if paired == Some(sensor.id.as_str()) {
        Some(words.paired())
    } else if suggested == Some(sensor.id.as_str()) {
        Some(words.suggested_by(control))
    } else {
        None
    };
    why.map_or_else(|| label.clone(), |why| format!("{label} ({why})"))
}

/// The line under the title: the chip by its model, else the USB device or
/// the card by its name (`proves`).
fn proves(
    model: &Model,
    control: &hwcockpit_ipc::ControlInfo,
    words: &dyn Words,
) -> Option<String> {
    let info = model.info.as_ref();
    if let Some(chip) = info.and_then(|info| chip_of(&info.chips, &control.id)) {
        return Some(words.proof_chip(&chip.model));
    }
    let usb = info.map_or(&[][..], |info| info.usb.as_slice());
    let graphics = info.map_or(&[][..], |info| info.graphics.as_slice());
    device_of(usb, control)
        .or_else(|| card_of(graphics, control))
        .map(|named| words.proof_device(&named))
}

/// What the run does and what it costs, before the start: the board's or
/// the device's, which has the output and gets it back (`PROOF_WHAT`,
/// `PROOF_WHAT_DEVICE`).
fn what_it_does(control: &str, words: &dyn Words) -> &'static str {
    if of_a_device(Some(control)) {
        words.proof_what_device()
    } else {
        words.proof_what()
    }
}

/// What a run that did not pass says, as its two runs: "nicht
/// bestanden" - not for a run that passed and was not stored, which says so
/// itself -, and the problem with whom the output is back with.
fn failure_said(problem: Option<&str>, control: &str, words: &dyn Words) -> (&'static str, String) {
    let failed = if problem == Some("not_stored") {
        ""
    } else {
        words.proof_failed()
    };
    let back = if of_a_device(Some(control)) {
        words.proof_handed_back_device()
    } else {
        words.proof_handed_back()
    };
    (
        failed,
        format!("{} {back}", words.proof_problem(problem, Some(control))),
    )
}

/// What a pass holds for, under what it means: the family everywhere, this
/// one device here, every card of the model here.
fn holds_for(control: &str, words: &dyn Words) -> &'static str {
    if control.starts_with("gpu/") {
        words.proof_passed_this_model()
    } else if of_a_device(Some(control)) {
        words.proof_passed_this_device()
    } else {
        words.proof_passed_everybody()
    }
}

/// Draws the dialog while an output's is open, and carries out what was
/// pressed in it.
#[expect(
    clippy::too_many_lines,
    reason = "the dialog's views in the document's order"
)]
pub(crate) fn show(ui: &Ui, model: &Model, palette: &Palette, state: &mut State) {
    if state.setup.open {
        return;
    }
    let Some(control) = bench::control_of(model, state.proofs.open.as_deref()).cloned() else {
        return;
    };
    let id = Id::NULL.with("proof dialog");
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let config = bench::stored(model);
    let can_operate = bench::can_operate(model);
    let run = state
        .proofs
        .run
        .clone()
        .filter(|run| run.control == control.id);
    let device = of_a_device(Some(&control.id));
    let speeds = bench::speeds(model);
    let reported = |sensor: Option<&str>| {
        sensor
            .filter(|sensor| speeds.iter().any(|each| each.id == *sensor))
            .map(str::to_owned)
    };
    let paired = reported(Calibrations::paired(&control.id, config));
    let suggested = reported(control.tachometer.as_deref());
    let derived = paired
        .clone()
        .or_else(|| suggested.clone())
        .unwrap_or_default();
    // A sensor picked by hand is kept with the runs, not in egui's memory,
    // so that it outlasts a window closed to the tray (ADR-0226).
    let tachometer = state
        .proofs
        .picked(&control.id, &derived)
        .map_or_else(|| derived.clone(), str::to_owned);
    let chosen = speeds.iter().any(|sensor| sensor.id == tachometer);
    let start_held = if !can_operate {
        Some(words.needs_operate_proof())
    } else if state.calibrations.busy() || state.identifications.busy() {
        Some(words.another_running())
    } else if state.proofs.busy_elsewhere(&control.id) {
        Some(words.proof_holds_bench())
    } else {
        None
    };
    let bench_busy =
        state.calibrations.busy() || state.identifications.busy() || state.proofs.busy();
    let can_start = chosen && start_held.is_none() && !bench_busy;
    // The first run of what it proves here - the output still marked, as the
    // service marks it (`marked` in `ipc/handlers/sensors.rs`) - takes the
    // right to manage: without it, the command line's `prove` run elevated, one
    // prompt, and the foot says so (ADR-0262). So too where the service refused
    // the window's own start for that right, on an output marked otherwise
    // (`Proofs::asks_manage`).
    let elevated = can_operate
        && !bench::can_manage(model)
        && (control.writing.as_deref() == Some("unproven")
            || state.proofs.asks_manage(&control.id));
    let foot_hint = start_held.or_else(|| elevated.then(|| words.needs_manage_proof()));
    let name = crate::outputs::display_name(config, &control);
    let line_under = proves(model, &control, words);

    // Which view stands, each a block of its own.
    let view = match run.as_ref().map(|run| run.state) {
        None | Some(RunState::Refused) => 0,
        Some(RunState::Starting | RunState::Running) => 1,
        Some(RunState::Done | RunState::Aborted) => 3,
        Some(RunState::Lost) => 5,
    };
    let mut dialog = shell::open_scrolling(
        ui,
        id,
        Spec {
            width: WIDTH,
            alert: true,
            fractional: true,
        },
        bench::content(ui, id),
        palette,
        &mut state.focus,
    );
    let painter = dialog.painter.clone();
    let left = dialog.inner.min.x;
    let width = dialog.inner.width();
    let body = line_height(size::BODY);
    let banner_room = bench::banner_room(width);
    let mut did: Option<Did> = None;
    let mut landing: Option<Id> = None;
    let mut flow = Flow::at(
        bench::heading(&dialog, words.prove(), &name, 0.0, palette),
        UNDER_HEADING,
    );
    let para = |flow: &mut Flow, margin: f32, lines: &Para| {
        let top = flow.top(margin);
        flow.past(lines.paint(&painter, pos2(left, top)), 0.0);
    };
    let alert = |flow: &mut Flow, said: &str, glyph: Icon| {
        let top = flow.top(ABOVE);
        let lines = Para::plain(
            &painter,
            said,
            Face::Body,
            size::BODY,
            palette.ink,
            banner_room,
        );
        let tall = bench::banner(
            &dialog.sheet,
            left,
            top,
            width,
            &[lines],
            Edge::Bad,
            glyph,
            palette,
        );
        flow.past(tall, 0.0);
    };
    if let Some(line) = &line_under {
        // The line names what is proven, and describes the dialog.
        dialog.describe(line);
        let top = flow.top(0.0);
        let lines = Para::plain(
            &painter,
            line,
            Face::Body,
            size::NOTE,
            palette.ink_faint,
            width,
        );
        flow.past(lines.paint(&painter, pos2(left, top)), UNDER_CHIP);
    }

    // One place for every way a run can end.
    let outcome = run.as_ref().and_then(|run| match run.state {
        RunState::Starting => Some(Para::plain(
            &painter,
            words.calibration_starting(),
            Face::Body,
            size::BODY,
            palette.ink,
            width,
        )),
        RunState::Done => {
            let figures = match (run.before, run.driven, run.after) {
                (Some(before), Some(driven), Some(after)) => {
                    words.proof_passed_figures(before, driven, after, Some(&control.id))
                }
                _ => String::new(),
            };
            Some(Para::runs(
                &painter,
                &[
                    (words.proof_passed(), Face::Bold, palette.ink),
                    (&figures, Face::Body, palette.ink),
                ],
                size::BODY,
                width,
            ))
        }
        RunState::Aborted => {
            let (failed, problem) = failure_said(run.problem.as_deref(), &control.id, words);
            Some(Para::runs(
                &painter,
                &[
                    (failed, Face::Bold, palette.ink),
                    (&problem, Face::Body, palette.ink),
                ],
                size::BODY,
                width,
            ))
        }
        _ => None,
    });
    if let Some(outcome) = &outcome {
        let top = flow.top(0.0);
        // How the run ended, said as it changes, as a status.
        crate::shell::access::live(
            &dialog.sheet,
            Rect::from_min_size(pos2(left, top), vec2(width, outcome.height())),
            crate::shell::access::Tone::Status,
        );
        flow.past(outcome.paint(&painter, pos2(left, top)), UNDER_OUTCOME);
    }

    match run.as_ref().map(|run| run.state) {
        None | Some(RunState::Refused) => {
            para(
                &mut flow,
                0.0,
                &Para::plain(
                    &painter,
                    what_it_does(&control.id, words),
                    Face::Body,
                    size::BODY,
                    palette.ink_dim,
                    width,
                ),
            );
            // In front of the button, not behind it: the noise is the price.
            let top = flow.top(ABOVE);
            let tall = bench::banner(
                &dialog.sheet,
                left,
                top,
                width,
                &[Para::plain(
                    &painter,
                    words.proof_loud(),
                    Face::Bold,
                    size::BODY,
                    palette.ink,
                    banner_room,
                )],
                Edge::Warn,
                Icon::Warning,
                palette,
            );
            flow.past(tall, 0.0);
            if speeds.is_empty() {
                para(
                    &mut flow,
                    ABOVE,
                    &Para::plain(
                        &painter,
                        words.no_tachometer(),
                        Face::Body,
                        size::NOTE,
                        palette.warn,
                        width,
                    ),
                );
            } else {
                // The label and its choice across the rest of the row, the
                // hint under the choice.
                let mut y = flow.top(ABOVE);
                let start = y;
                let label = Text::new(
                    &painter,
                    words.measured_by(),
                    Face::Body,
                    size::BODY,
                    0.0,
                    palette.ink_dim,
                );
                let column = left + label.width() + FIELD_COLUMN_GAP;
                let room = left + width - column;
                let row = CHOICE_HEIGHT.max(body);
                label.paint_in_line(&painter, pos2(left, y + (row - body) / 2.0), body);
                let choice = Choice::of(
                    &speeds,
                    (paired.is_none() && suggested.is_none()).then(|| words.choose_tachometer()),
                    &|sensor| {
                        option_label(
                            sensor,
                            paired.as_deref(),
                            suggested.as_deref(),
                            &control.id,
                            words,
                        )
                    },
                    &tachometer,
                );
                let select_id = id.with("tachometer");
                landing = Some(select_id);
                state.focus.trap_land(select_id);
                if let Some(value) = bench::choose(
                    &dialog.sheet,
                    select_id,
                    Rect::from_min_size(
                        pos2(column, y + (row - CHOICE_HEIGHT) / 2.0),
                        vec2(room, CHOICE_HEIGHT),
                    ),
                    &choice,
                    true,
                    palette,
                    &mut state.focus,
                ) {
                    did = Some(Did::Pick(value));
                }
                y += row + FIELD_ROW_GAP;
                y += Para::plain(
                    &painter,
                    words.proof_tachometer_why(),
                    Face::Body,
                    size::NOTE,
                    palette.ink_faint,
                    room,
                )
                .paint(&painter, pos2(column, y));
                flow.past(y - start, 0.0);
            }
            if let Some(run) = run.as_ref()
                && let Some(refusal) = run.refusal.as_ref()
            {
                // The command line's end, where it was run elevated and no word
                // of the run came (ADR-0262).
                let said = if run.elevated {
                    words.proof_elevated_refusal(&refusal.code.to_string(), Some(&control.id))
                } else {
                    words.proof_refused(
                        &refusal.code.to_string(),
                        refusal.data.as_ref(),
                        Some(&control.id),
                    )
                };
                alert(&mut flow, &said, Icon::Warning);
            }
            let top = flow.top(FOOT_ABOVE);
            let cancel = id.with("close form");
            if speeds.is_empty() {
                landing = Some(cancel);
                state.focus.trap_land(cancel);
            }
            let (pressed, tall) = bench::foot(
                &dialog,
                top,
                foot_hint,
                &[
                    (cancel, Action::plain(words.cancel())),
                    (
                        id.with("start"),
                        Action::primary(words.start_proof()).disabled(!can_start),
                    ),
                ],
                palette,
                &mut state.focus,
            );
            flow.past(tall, 0.0);
            match pressed {
                Some(0) => did = Some(Did::Close),
                Some(_) => did = Some(Did::Begin),
                None => {}
            }
        }
        Some(RunState::Starting | RunState::Running) => {
            let Some(run) = &run else { return };
            // The heading over the checklist, the checklist under it: each
            // part with its mark, 6 px apart.
            let top = flow.top(EM);
            Text::new(
                &painter,
                words.proof_running(),
                Face::Semibold,
                size::BODY,
                0.0,
                palette.ink,
            )
            .paint_in_line(&painter, pos2(left, top), body);
            flow.past(body, EM);
            let mut y = flow.top(SPACE[3]);
            let start = y;
            let reached = if run.state == RunState::Running {
                run.part
            } else {
                None
            };
            for (index, (each, stand)) in checklist(reached).iter().enumerate() {
                if index > 0 {
                    y += SPACE[2];
                }
                let (ink, mark, glyph) = match stand {
                    Stand::Done => (palette.ink_dim, palette.good, Icon::Done),
                    Stand::Current => (palette.ink, palette.accent, Icon::Measuring),
                    Stand::Pending => (palette.ink_faint, palette.ink_faint, Icon::Waiting),
                };
                icons::paint(
                    &dialog.sheet,
                    glyph,
                    Rect::from_min_size(pos2(left, y + 0.15 * EM), vec2(EM, EM)),
                    mark,
                );
                let said = words.proof_part(each, Some(&control.id));
                let begins = y;
                y += Para::plain(
                    &painter,
                    &said,
                    Face::Body,
                    size::BODY,
                    ink,
                    width - EM - SPACE[3],
                )
                .paint(&painter, pos2(left + EM + SPACE[3], y));
                if *stand == Stand::Current {
                    // The current step, marked so in a contrast theme.
                    crate::shell::focus::chosen(
                        &painter,
                        Rect::from_min_max(pos2(left, begins), pos2(left + width, y)),
                        0.0,
                        palette,
                    );
                }
            }
            flow.past(y - start, EM);
            if run.state == RunState::Running {
                para(
                    &mut flow,
                    ABOVE,
                    &Para::plain(
                        &painter,
                        &words.proof_now(run.duty, run.rpm),
                        Face::Mono,
                        size::BODY,
                        palette.ink,
                        width,
                    ),
                );
            }
            if !run.mine {
                para(
                    &mut flow,
                    SPACE[1],
                    &Para::plain(
                        &painter,
                        words.proof_elsewhere(),
                        Face::Body,
                        size::NOTE,
                        palette.ink_faint,
                        width,
                    ),
                );
            }
            if let Some(failure) = &state.proofs.cancel_failure {
                let said = words.proof_refused(
                    &failure.code.to_string(),
                    failure.data.as_ref(),
                    Some(&control.id),
                );
                alert(&mut flow, &said, Icon::Warning);
            }
            let top = flow.top(FOOT_ABOVE);
            let cancel = id.with("cancel");
            landing = Some(cancel);
            state.focus.trap_land(cancel);
            if dialog
                .foot(
                    top,
                    &[(cancel, Action::primary(words.cancel_measuring()))],
                    palette,
                    &mut state.focus,
                )
                .is_some()
            {
                did = Some(Did::Cancel);
            }
            flow.past(shell::action_height(), 0.0);
        }
        Some(RunState::Done | RunState::Aborted) => {
            let Some(run) = &run else { return };
            if run.state == RunState::Done {
                para(
                    &mut flow,
                    0.0,
                    &Para::plain(
                        &painter,
                        if device {
                            words.proof_passed_why_device()
                        } else {
                            words.proof_passed_why()
                        },
                        Face::Body,
                        size::BODY,
                        palette.ink_dim,
                        width,
                    ),
                );
                para(
                    &mut flow,
                    SPACE[2],
                    &Para::plain(
                        &painter,
                        holds_for(&control.id, words),
                        Face::Body,
                        size::NOTE,
                        palette.ink_faint,
                        width,
                    ),
                );
            }
            // Where the record went, once it went, and why it
            // did not.
            if let Some(saved) = &state.proofs.saved {
                let said = format!("{} {}", words.proof_saved(), words.exported_to(saved));
                // Where the record went is a status.
                crate::shell::access::region(
                    &dialog.sheet,
                    id.with("receipt"),
                    Rect::from_min_size(
                        pos2(left, flow.peek(ABOVE)),
                        vec2(width, 2.0 * line_height(size::BODY)),
                    ),
                    crate::shell::access::Tone::Status,
                    &said,
                );
                para(
                    &mut flow,
                    ABOVE,
                    &Para::plain(&painter, &said, Face::Body, size::BODY, palette.good, width),
                );
            }
            if let Some(failure) = &state.proofs.save_failure {
                let said = format!(
                    "{} {}",
                    words.proof_save_failed(),
                    words.report_problem(&failure.code.to_string())
                );
                alert(&mut flow, &said, Icon::Warning);
            }
            let top = flow.top(FOOT_ABOVE);
            let close = id.with("close");
            landing = Some(close);
            state.focus.trap_land(close);
            let saving = state.proofs.saving;
            let save = Action::primary(if saving {
                words.waiting_for_choice()
            } else {
                words.proof_save()
            })
            .disabled(run.record.is_none());
            let save = if run.record.is_some() {
                save.refusing(saving, saving)
            } else {
                save
            };
            match dialog.foot(
                top,
                &[
                    (close, Action::plain(words.close())),
                    (id.with("save"), save),
                ],
                palette,
                &mut state.focus,
            ) {
                Some(0) => did = Some(Did::Close),
                Some(_) => did = Some(Did::Save),
                None => {}
            }
            flow.past(shell::action_height(), 0.0);
        }
        Some(RunState::Lost) => {
            let Some(run) = &run else { return };
            // A run the command line started elevated holds its lease by the
            // command line's session, not this window's (ADR-0262): it goes
            // on, as one started elsewhere does.
            let said = if !run.mine || run.elevated {
                words.proof_lost_elsewhere()
            } else if device {
                words.proof_lost_mine_device()
            } else {
                words.proof_lost_mine()
            };
            alert(&mut flow, said, Icon::Disconnected);
            let top = flow.top(FOOT_ABOVE);
            let close = id.with("close");
            landing = Some(close);
            state.focus.trap_land(close);
            if dialog
                .foot(
                    top,
                    &[(close, Action::primary(words.close()))],
                    palette,
                    &mut state.focus,
                )
                .is_some()
            {
                did = Some(Did::Close);
            }
            flow.past(shell::action_height(), 0.0);
        }
    }
    bench::settled(ui, id, flow.y - dialog.inner.min.y);
    dialog.end_scroll(&mut state.focus);
    bench::settle(ui, id, view, landing, &mut state.focus);

    if did.is_none() && dialog.let_go(&state.focus) {
        did = Some(Did::Close);
    }
    match did {
        Some(Did::Close) => state.proofs.close(),
        Some(Did::Begin) if elevated => state.proofs.begin_elevated(
            &control.id,
            Some(tachometer.as_str()).filter(|chosen| !chosen.is_empty()),
            &mut state.requests,
        ),
        Some(Did::Begin) => state.proofs.begin(
            &control.id,
            Some(tachometer.as_str()).filter(|chosen| !chosen.is_empty()),
            &mut state.requests,
        ),
        Some(Did::Cancel) => state.proofs.cancel(&mut state.requests),
        Some(Did::Save) => state.proofs.save(&mut state.requests),
        Some(Did::Pick(sensor)) => state.proofs.pick(&control.id, derived, sensor),
        None => {}
    }
}

#[cfg(test)]
mod tests {
    //! What the dialog says, in German and in English.

    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn speech(language: &str) -> Speech {
        Speech::new(Locale::restore(Some(language), None, "de-DE"))
    }

    #[test]
    fn a_pass_holds_for_the_family_one_device_or_the_card_s_model() {
        let de = speech("de");
        assert_eq!(
            holds_for("lpc/nct6798d/pwm/1", &*de),
            "Mit diesem Protokoll verliert die Familie die Marke im nächsten Release für alle."
        );
        assert!(holds_for("hid/kraken-x/0/control/0", &*de).contains("dieses eine Gerät"));
        assert!(holds_for("gpu/nvidia/0/cooler/0", &*de).contains("jede Karte dieses Modells"));
        let en = speech("en");
        assert!(holds_for("hid/kraken-x/0/control/0", &*en).contains("this one device"));
    }

    #[test]
    fn the_parts_and_the_refusals_are_the_device_s_at_a_device_s_output() {
        let de = speech("de");
        let chip = Some("lpc/nct6798d/pwm/1");
        let device = Some("hid/kraken-x/0/control/0");
        assert!(de.proof_part("before", chip).contains("Mainboard"));
        assert!(de.proof_part("before", device).contains("Gerät"));
        // The driven part has one sentence for both.
        assert_eq!(
            de.proof_part("driven", chip),
            de.proof_part("driven", device)
        );
        assert!(
            de.proof_problem(Some("did_not_move"), device)
                .ends_with("Das Gerät bleibt ungeprüft.")
        );
        assert!(
            de.proof_problem(Some("did_not_move"), chip)
                .ends_with("Der Chip bleibt ungeprüft.")
        );
        let driven = serde_json::json!({ "reason": "driven" });
        assert!(
            de.proof_refused("unsupported", Some(&driven), chip)
                .contains("auf BIOS")
        );
        assert!(
            !de.proof_refused("unsupported", Some(&driven), device)
                .contains("Mainboard")
        );
        assert_eq!(
            de.proof_refused("unauthorized", None, chip),
            de.needs_operate_proof()
        );
        // A problem the proof shares with the calibration, in its words.
        assert_eq!(
            de.proof_problem(Some("cancelled"), chip),
            de.calibration_problem(Some("cancelled"))
        );
        let en = speech("en");
        assert_eq!(
            en.proof_passed_figures(900.0, 1500.0, 905.0, device),
            "900 → 1,500 rpm, handed back to the device, back at 905 rpm."
        );
        assert_eq!(
            en.proof_now(Some(100.0), Some(1500.0)),
            "At 100 % · speed 1,500 rpm"
        );
        assert_eq!(en.proof_now(None, Some(905.0)), "Speed 905 rpm");
    }

    const PWM: &str = "lpc/nct6779d/control/2";
    const OUTPUT: &str = "hid/kraken-x/0/control/1";
    const COOLER: &str = "gpu/nvidia/0/cooler/0";

    /// What no sentence of a device's dialog may say.
    fn no_chip_nor_board(text: &str) {
        assert!(!text.contains("Chip"), "{text}");
        assert!(!text.contains("Mainboard"), "{text}");
    }

    /// "says what the run does and what it costs, under the chip's name" -
    /// the chip's sentence - and "says the device has the output and gets it
    /// back" and "says the card has the output and gets it back" - the
    /// device's, in German and in English.
    #[test]
    fn before_the_start_the_chip_s_or_the_device_s_sentence_is_said() {
        for speech in [speech("de"), speech("en")] {
            assert_eq!(what_it_does(PWM, &*speech), speech.proof_what());
            for device in [OUTPUT, COOLER] {
                let said = what_it_does(device, &*speech);
                assert_eq!(said, speech.proof_what_device());
                assert_ne!(said, speech.proof_what());
                no_chip_nor_board(said);
            }
        }
        assert!(speech("en").proof_what_device().contains("the device"));
    }

    /// "says a failure, its reason, and that the board has the output
    /// again", and "does not call a run that passed and was not stored one
    /// that did not pass".
    #[test]
    fn a_chip_s_failure_says_its_reason_and_that_the_board_has_the_output_again() {
        let de = speech("de");
        let (failed, said) = failure_said(Some("did_not_move"), PWM, &*de);
        assert_eq!(failed, de.proof_failed());
        assert!(said.contains(&de.proof_problem(Some("did_not_move"), None)));
        assert!(said.ends_with(de.proof_handed_back()), "{said}");
        let (failed, said) = failure_said(Some("not_stored"), PWM, &*de);
        assert_eq!(failed, "");
        assert!(said.contains(&de.proof_problem(Some("not_stored"), None)));
        assert!(!said.contains(de.proof_failed()), "{said}");
    }

    /// "says a failure (%s) leaves the device unchecked and the output with
    /// the device", for a USB device's output and a card's cooler, in German
    /// and in English.
    #[test]
    fn a_device_s_failure_leaves_it_unchecked_and_the_output_with_it() {
        let de = speech("de");
        for (control, problems) in [
            (
                OUTPUT,
                &["did_not_move", "not_as_found", "did_not_return"][..],
            ),
            (COOLER, &["did_not_move"][..]),
        ] {
            for problem in problems {
                let (failed, said) = failure_said(Some(problem), control, &*de);
                assert_eq!(failed, de.proof_failed());
                assert!(said.contains(&de.proof_problem(Some(problem), Some(control))));
                assert!(said.contains("Das Gerät bleibt ungeprüft"), "{said}");
                assert!(said.contains(de.proof_handed_back_device()), "{said}");
                assert!(!said.contains(de.proof_handed_back()), "{said}");
                no_chip_nor_board(&said);
            }
        }
        let en = speech("en");
        let (_, said) = failure_said(Some("did_not_move"), OUTPUT, &*en);
        assert!(said.ends_with(en.proof_handed_back_device()), "{said}");
        assert!(!said.contains(en.proof_handed_back()), "{said}");
    }

    /// Its words: "say the passed run's figures
    /// as the window writes a speed" - a driven speed of 1650.4 written as
    /// a whole number with the thousands' point.
    #[test]
    fn say_the_passed_run_s_figures_as_the_window_writes_a_speed() {
        assert_eq!(
            speech("de").proof_passed_figures(820.0, 1650.4, 826.0, Some(PWM)),
            "820 → 1.650 U/min, jedes Byte zurück, wieder bei 826 U/min."
        );
    }

    /// Its words: "say the proof's own refusals,
    /// and the others as the calibration and identification do".
    #[test]
    fn say_the_proof_s_own_refusals_and_the_others_as_the_calibration_does() {
        let de = speech("de");
        let reason = |reason: &str| serde_json::json!({ "reason": reason });
        assert_eq!(
            de.proof_refused("unsupported", Some(&reason("driven")), Some(PWM)),
            "Diesen Ausgang regelt gerade ein Profil. Der Nachweis sieht zu, wie das Mainboard ihn zurücknimmt – stelle ihn im Profil zuerst auf BIOS."
        );
        assert_eq!(
            de.proof_refused("unsupported", Some(&reason("no_speed_sensor")), Some(PWM)),
            "Diese Maschine meldet keinen Drehzahlsensor – es gibt nichts, was folgen könnte."
        );
        assert_eq!(
            de.proof_refused(
                "busy",
                Some(&serde_json::json!({ "running": PWM })),
                Some(PWM)
            ),
            de.another_running()
        );
        assert_eq!(
            de.proof_refused("unauthorized", None, Some(PWM)),
            de.needs_operate_proof()
        );
        // Refused for the right to manage a first run asks for (ADR-0262).
        let manage = serde_json::json!({ "required": "manage" });
        assert_eq!(
            de.proof_refused("unauthorized", Some(&manage), Some(PWM)),
            de.needs_manage_proof()
        );
    }

    /// ADR-0262: the command line's ends, where it was run elevated for a first
    /// run and no word of the run came - each its own sentence, in German and
    /// in English (NF-012); the rest as every elevated run's, and as the
    /// proof's own refusals.
    #[test]
    fn say_the_command_line_s_ends_of_a_run_started_elevated() {
        let de = speech("de");
        assert_eq!(
            de.proof_elevated_refusal("declined", Some(PWM)),
            "Die Nachfrage von Windows wurde abgelehnt. Gestartet wurde nichts."
        );
        assert!(
            de.proof_elevated_refusal("unauthorized", Some(PWM))
                .starts_with("Auch mit Administratorrechten")
        );
        assert!(
            de.proof_elevated_refusal("elevated_failed", Some(PWM))
                .contains("„hwcockpit prove“")
        );
        assert!(
            de.proof_elevated_refusal("timeout", Some(PWM))
                .contains("sobald der Dienst davon berichtet")
        );
        assert!(
            de.proof_elevated_refusal("cli_missing", Some(PWM))
                .contains("hwcockpit-cli.exe")
        );
        assert_eq!(
            de.needs_manage_proof(),
            "Ein erster Nachweis braucht das Recht „Verwalten“: Windows fragt dafür einmal nach Administratorrechten."
        );
        let en = speech("en");
        assert_eq!(
            en.proof_elevated_refusal("declined", Some(PWM)),
            "The Windows prompt was declined. Nothing was started."
        );
        assert!(
            en.proof_elevated_refusal("unauthorized", Some(PWM))
                .starts_with("Even with administrator rights")
        );
        assert_eq!(
            en.needs_manage_proof(),
            "A first proof needs the right “Manage”: Windows asks once for administrator rights."
        );
    }

    /// "a graphics card's cooler": "says the parts and the refusals in the
    /// device's words".
    #[test]
    fn a_card_s_parts_and_refusals_are_the_device_s() {
        let de = speech("de");
        assert_eq!(
            de.proof_part("before", Some(COOLER)),
            "Das Gerät regelt den Ausgang – HardwareCockpit sieht zu."
        );
        assert_eq!(
            de.proof_part("handing_back", Some(COOLER)),
            de.proof_part("handing_back", Some("hid/kraken-x/0/control/0"))
        );
        let driven = serde_json::json!({ "reason": "driven" });
        assert!(
            de.proof_refused("unsupported", Some(&driven), Some(COOLER))
                .contains("wie das Gerät ihn zurücknimmt")
        );
    }
}

/// The dialog in German and in English on the window against the made-up
/// service (`testing.rs`): the dialog of an output of the unproven chip
/// (`--mock-writing=unproven`), of the Kraken (`--mock-usb=cooler`) and of
/// the GTX 1650's cooler (`--mock-graphics=gtx1650`), opened as its button opens
/// it.
#[cfg(test)]
#[cfg(feature = "mock")]
mod in_the_window {
    use egui::accesskit::Role;

    use crate::mock::address::{Address, GraphicsWord, RightsWord, UsbWord, WritingWord};
    use crate::requests::{Errand, Reply};
    use crate::testing::{Opening, Window};

    const CHIP_OUTPUT: &str = "lpc/nct6779d/control/0";
    const KRAKEN_OUTPUT: &str = "hid/kraken-x/0/control/0";
    const CARD_COOLER: &str = "gpu/nvidia/0/cooler/0";

    fn chip() -> Address {
        Address {
            writing: WritingWord::Unproven,
            ..Address::PLAIN
        }
    }

    fn kraken() -> Address {
        Address {
            usb: UsbWord::Cooler,
            ..Address::PLAIN
        }
    }

    fn card() -> Address {
        Address {
            graphics: GraphicsWord::Gtx1650,
            ..Address::PLAIN
        }
    }

    /// The dialog of `control`, open, tall enough to stand whole.
    fn opened(opening: Opening, control: &str) -> Window {
        let mut window = opening.size(1240.0, 1200.0).open();
        window.state.proofs.show(control);
        window.run(3);
        window
    }

    /// The dialog as a screen reader is told it: its name and its
    /// description.
    fn dialog(window: &Window) -> (String, Option<String>) {
        let found = window.find_all(Role::AlertDialog).pop();
        assert!(found.is_some(), "the dialog in {:#?}", window.spoken());
        found
            .map(|found| (found.name, found.description))
            .unwrap_or_default()
    }

    /// Everything painted, as one text.
    fn painted(window: &Window) -> String {
        window.texts().join(" ")
    }

    /// "says what the run does and what it costs, under the chip's name",
    /// and "says the chip's name under the title, and describes the dialog
    /// by it".
    #[test]
    fn a_chip_s_dialog_says_the_run_under_the_chip_s_name_and_is_described_by_it() {
        let words = crate::words::Speech::default();
        let window = opened(Opening::default().address(chip()), CHIP_OUTPUT);
        let texts = window.texts();
        assert!(
            texts.iter().any(|text| text == "Chip NCT6779D"),
            "{texts:?}"
        );
        assert!(painted(&window).contains(words.proof_loud()), "{texts:?}");
        assert!(
            texts
                .iter()
                .any(|text| words.proof_what().starts_with(text.as_str())),
            "{texts:?}"
        );
        assert_eq!(dialog(&window).1.as_deref(), Some("Chip NCT6779D"));
    }

    /// The dialog's select of the speed sensor, as a screen reader is told
    /// it: the one combo box under the dialog.
    fn tachometer(window: &Window) -> Option<crate::testing::Widget> {
        let (name, _) = dialog(window);
        window
            .under(Role::AlertDialog, &name)
            .into_iter()
            .find(|widget| widget.role == Role::ComboBox)
    }

    /// A speed sensor picked by hand in the dialog outlasts a window closed to
    /// the tray and opened again, which draws in a new egui context (ADR-0226).
    #[test]
    fn a_speed_sensor_picked_by_hand_outlasts_the_tray() {
        let mut window = opened(Opening::default().address(chip()), CHIP_OUTPUT);
        let shown = |window: &Window| {
            tachometer(window)
                .unwrap_or_else(|| panic!("the select in {:#?}", window.spoken()))
                .value
        };
        let before =
            tachometer(&window).unwrap_or_else(|| panic!("the select in {:#?}", window.spoken()));
        window.press_at(before.rect.center());
        let other = window
            .find_all(Role::ListBoxOption)
            .into_iter()
            .find(|option| Some(&option.name) != before.value.as_ref())
            .unwrap_or_else(|| panic!("a second sensor in {:#?}", window.spoken()));
        window.press_at(other.rect.center());
        window.run(2);
        let picked = shown(&window);
        assert_eq!(picked.as_deref(), Some(other.name.as_str()));
        assert_ne!(picked, before.value);

        window.reopen();
        window.past_start();
        assert_eq!(window.state.proofs.open, None, "the dialog went with it");
        window.state.proofs.show(CHIP_OUTPUT);
        window.run(3);
        assert_eq!(shown(&window), picked);
    }

    /// "says a failure, its reason, and that the board has the output
    /// again": the record can be saved after it.
    #[test]
    fn a_chip_s_failure_offers_its_record() {
        let words = crate::words::Speech::default();
        let mut window = opened(Opening::default().address(chip()), CHIP_OUTPUT);
        let progress: hwcockpit_ipc::ProofProgress = serde_json::from_value(serde_json::json!({
            "control": CHIP_OUTPUT, "state": "aborted", "problem": "did_not_move",
            "record": "result: FAILED\n", "record_file": "proof-nct6779d-2026-10-18-14-05.txt",
        }))
        .expect("a word of the run");
        window.state.proofs.follow(Some(&progress), true);
        window.run(3);
        let texts = window.texts();
        assert!(
            texts.iter().any(|text| text == words.proof_failed()),
            "{texts:?}"
        );
        assert!(!window.find(Role::Button, words.proof_save()).disabled);
    }

    /// "says the device has the output and gets it back, and that the
    /// device suggests the sensor", and "says the device's name under the
    /// title, where a chip's output has its chip".
    #[test]
    fn a_usb_device_s_dialog_names_the_device_and_its_suggestion() {
        let words = crate::words::Speech::default();
        let window = opened(Opening::default().address(kraken()), KRAKEN_OUTPUT);
        let texts = window.texts();
        assert!(
            texts.iter().any(|text| text == "Gerät NZXT Kraken X"),
            "{texts:?}"
        );
        assert_eq!(words.suggested_by_device(), "vom Gerät vorgeschlagen");
        assert!(
            texts
                .iter()
                .any(|text| text.ends_with("(vom Gerät vorgeschlagen)")),
            "{texts:?}"
        );
        assert_eq!(dialog(&window).1.as_deref(), Some("Gerät NZXT Kraken X"));
        let all = painted(&window);
        assert!(!all.contains("Chip"), "{all}");
        assert!(!all.contains("Mainboard"), "{all}");
    }

    /// In English: "says before the start that the
    /// device has the output and gets it back", and "names the device under
    /// the title".
    #[test]
    fn a_usb_device_s_dialog_says_it_in_english() {
        let window = opened(
            Opening::default().address(kraken()).english(),
            KRAKEN_OUTPUT,
        );
        let texts = window.texts();
        assert!(
            texts.iter().any(|text| text == "Device NZXT Kraken X"),
            "{texts:?}"
        );
        assert!(
            texts
                .iter()
                .any(|text| text.ends_with("(suggested by the device)")),
            "{texts:?}"
        );
        assert_eq!(dialog(&window).1.as_deref(), Some("Device NZXT Kraken X"));
    }

    /// "says the card has the output and gets it back, as the command line
    /// says it", "names the card under the title, by the driver's name, with
    /// the device's word", and "starts the run on an output this build does
    /// not write yet".
    #[test]
    fn a_card_s_dialog_names_the_card_and_starts_on_an_output_not_written_yet() {
        let words = crate::words::Speech::default();
        let mut window = opened(Opening::default().address(card()), CARD_COOLER);
        let writable = window
            .model
            .layout
            .as_ref()
            .and_then(|layout| layout.controls.iter().find(|each| each.id == CARD_COOLER))
            .map(|cooler| cooler.writable);
        assert_eq!(writable, Some(false));
        let texts = window.texts();
        assert!(
            texts
                .iter()
                .any(|text| text == "Gerät NVIDIA GeForce GTX 1650"),
            "{texts:?}"
        );
        assert!(
            texts
                .iter()
                .any(|text| text.ends_with("(vom Gerät vorgeschlagen)")),
            "{texts:?}"
        );
        let all = painted(&window);
        assert!(!all.contains("Chip"), "{all}");
        assert!(!all.contains("Mainboard"), "{all}");
        let start = window.find(Role::Button, words.start_proof());
        assert!(!start.disabled, "{start:?}");
        let _ = (window.asked(), window.errands());
        // The model's first run, from a window that may only operate: the
        // command line's (ADR-0262).
        window.press(Role::Button, words.start_proof());
        let errands: Vec<Errand> = window
            .errands()
            .into_iter()
            .map(|(errand, _)| errand)
            .collect();
        assert!(
            matches!(errands.as_slice(), [Errand::Prove { control, .. }] if control == CARD_COOLER),
            "{errands:?}"
        );
        assert_eq!(methods(&mut window), Vec::<&str>::new());
    }

    /// The methods of the questions the window put since it was last asked.
    fn methods(window: &mut Window) -> Vec<&'static str> {
        window
            .asked()
            .iter()
            .map(|request| request.method)
            .collect()
    }

    fn managing(address: Address) -> Address {
        Address {
            rights: RightsWord::Manage,
            ..address
        }
    }

    /// ADR-0262: a window without the right to manage keeps "Nachweis starten"
    /// for an output still marked, with the line beside it that Windows asks
    /// once, and a press is the command line's `prove` run elevated - one
    /// errand with the output and the sensor chosen, nothing asked of the
    /// service. A window that may manage asks the service itself, and says
    /// nothing of a prompt.
    #[test]
    fn a_first_run_without_manage_is_the_command_line_s_and_with_it_the_window_s() {
        let words = crate::words::Speech::default();
        let mut window = opened(Opening::default().address(chip()), CHIP_OUTPUT);
        assert!(
            painted(&window).contains(words.needs_manage_proof()),
            "{:?}",
            window.texts()
        );
        let start = window.find(Role::Button, words.start_proof());
        assert!(!start.disabled, "{start:?}");
        let _ = (window.asked(), window.errands());
        window.press(Role::Button, words.start_proof());
        let errands = window.errands();
        let [
            (
                Errand::Prove {
                    control,
                    tachometer,
                },
                Reply::ProofElevated,
            ),
        ] = errands.as_slice()
        else {
            panic!("one errand: {errands:?}");
        };
        assert_eq!(control, CHIP_OUTPUT);
        assert!(tachometer.is_some(), "the sensor chosen");
        assert_eq!(methods(&mut window), Vec::<&str>::new());
        // Declined: said, and the start offered again.
        window.answer(
            Reply::ProofElevated,
            &Err(crate::bridge::Failure::of(
                crate::bridge::FailureCode::Declined,
            )),
        );
        window.run(3);
        assert!(
            painted(&window).contains(&words.proof_elevated_refusal("declined", Some(CHIP_OUTPUT))),
            "{:?}",
            window.texts()
        );
        assert!(!window.find(Role::Button, words.start_proof()).disabled);

        let mut window = opened(Opening::default().address(managing(chip())), CHIP_OUTPUT);
        assert!(!painted(&window).contains(words.needs_manage_proof()));
        let _ = (window.asked(), window.errands());
        window.press(Role::Button, words.start_proof());
        assert_eq!(window.errands(), Vec::new());
        assert_eq!(methods(&mut window), ["proof.start"]);
    }

    /// ADR-0262: an output no longer marked - its chip proven here - is proved
    /// again with the right to operate, by the window itself, and nothing is
    /// said of a prompt.
    #[test]
    fn a_run_of_what_is_proven_here_stays_the_window_s_without_manage() {
        let words = crate::words::Speech::default();
        let mut window = opened(Opening::default(), CHIP_OUTPUT);
        assert!(!painted(&window).contains(words.needs_manage_proof()));
        let _ = (window.asked(), window.errands());
        window.press(Role::Button, words.start_proof());
        assert_eq!(window.errands(), Vec::new());
        assert_eq!(methods(&mut window), ["proof.start"]);
    }

    /// ADR-0262, decided on 2026-11-16: where the service refuses the
    /// window's own start for the right to manage - an output the window did
    /// not take for a first run, `unassigned` among them -, the dialog says
    /// that Windows asks once, and the next press is the command line's
    /// `prove` run elevated rather than the same request again.
    #[test]
    fn a_start_refused_for_manage_is_pressed_again_through_the_command_line() {
        let words = crate::words::Speech::default();
        let mut window = opened(Opening::default(), CHIP_OUTPUT);
        let _ = (window.asked(), window.errands());
        window.press(Role::Button, words.start_proof());
        assert_eq!(methods(&mut window), ["proof.start"]);
        window.answer(
            Reply::ProofStarted,
            &Err(crate::bridge::Failure::with(
                crate::bridge::FailureCode::Unauthorized,
                serde_json::json!({ "required": "manage" }),
            )),
        );
        window.run(3);
        assert!(
            painted(&window).contains(words.needs_manage_proof()),
            "{:?}",
            window.texts()
        );
        let _ = window.errands();
        window.press(Role::Button, words.start_proof());
        assert_eq!(methods(&mut window), Vec::<&str>::new());
        let errands = window.errands();
        assert!(
            matches!(
                errands.as_slice(),
                [(Errand::Prove { control, .. }, Reply::ProofElevated)] if control == CHIP_OUTPUT
            ),
            "{errands:?}"
        );
    }

    /// ADR-0262: a run started elevated is followed by the service's words in
    /// the dialog, its checklist and its end; a lost connection is said as for
    /// a run that goes on elsewhere.
    #[test]
    fn a_run_started_elevated_is_followed_by_the_service_s_words() {
        let words = crate::words::Speech::default();
        let mut window = opened(Opening::default().address(chip()), CHIP_OUTPUT);
        window.press(Role::Button, words.start_proof());
        let _ = window.errands();
        let word = |value: serde_json::Value| -> hwcockpit_ipc::ProofProgress {
            serde_json::from_value(value).expect("a word of the run")
        };
        window.state.proofs.follow(
            Some(&word(serde_json::json!({
                "control": CHIP_OUTPUT, "state": "running", "part": "driven", "duty": 100, "rpm": 1500
            }))),
            true,
        );
        window.run(3);
        assert!(painted(&window).contains(words.proof_running()));
        assert!(
            !painted(&window).contains(words.proof_elsewhere()),
            "this window's run"
        );
        window.state.proofs.follow(None, false);
        window.run(3);
        assert!(
            painted(&window).contains(words.proof_lost_elsewhere()),
            "{:?}",
            window.texts()
        );
    }
}
