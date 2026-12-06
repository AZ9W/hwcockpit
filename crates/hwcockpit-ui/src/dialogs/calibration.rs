// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Measuring one fan, at the output it belongs to (F-004, F-055).
//!
//! One dialog for the whole life of a run: the form before it, the chart
//! while it runs, the result or the reason after it. Which of those is shown
//! follows from the window's one run (`crate::calibration`), not from
//! anything pressed here - a run started from the command line looks exactly
//! the same as one started from this button.
//!
//! Closing is always allowed and never stops anything: the run carries on,
//! and the output's row says so and leads back here. Stopping is its own
//! button, and asks nothing first. Beside the choice of tachometer,
//! "Erkennen" finds out which sensor this fan is on (ADR-0016), whoever
//! started it; what it found is chosen, never stored.
//!
//! A pump is never measured (ADR-0019): starting is held for one stored as a
//! pump, while "Erkennen" stays. The service refuses an output nobody has
//! ruled a pump out for (ADR-0066), and that refusal has its way out under
//! it: the answer is stored, then the measurement follows.
//!
//! Drawn once by the frame, outside the pages and not over the setup,
//! as a modal dialog 640 px wide: Escape closes it, a
//! press beside it does nothing (`Spec::alert`).
//!
//! Where the window is shorter than the dialog, it scrolls as a whole under
//! the wheel and to a control the keyboard reaches out of sight
//! (no taller than the window less 32 px, `shell::open_scrolling`,
//! `Dialog::end_scroll`).
//!
//! To a screen reader (`shell/access.rs`) the dialog is named by its heading,
//! the outcome and the identification's answer are said as they change, and
//! a bad banner and an answer not stored as they appear.

use egui::{Id, Rect, Ui, pos2, vec2};
use hwcockpit_config::FanRole;

use super::bench::{
    self, CHOICE_HEIGHT, Choice, Edge, FIELD_COLUMN_GAP, FIELD_ROW_GAP, FOOT_ABOVE, Flow, Para,
};
use super::shell::{self, Action, Spec};
use crate::calibration::{Calibrations, RunState, pump_not_ruled_out};
use crate::components::calibration_plot::{self, Plot};
use crate::identify::{clearest, describe};
use crate::look::{Palette, SPACE, size};
use crate::model::Model;
use crate::shell::State;
use crate::shell::icons::Icon;
use crate::shell::text::{Face, Text, line_height};
use crate::words::Words;
use crate::words::issues::warnings_said;

/// How wide the dialog is.
const WIDTH: f32 = 640.0;

/// The room under the heading (8 px), under an outcome (12 px), above most
/// parts (12 px).
const UNDER_HEADING: f32 = SPACE[3];
const UNDER_OUTCOME: f32 = SPACE[5];
const ABOVE: f32 = SPACE[5];

/// What a press in the dialog asks for, carried out once it is drawn.
enum Did {
    Close,
    Begin,
    Cancel,
    Again,
    Identify,
    StopIdentifying,
    RuleOut,
    Pick(String),
}

/// The sensor offered first: the pairing, else the hardware's candidate,
/// else none (`preset`); and why a sensor is offered first, for its label.
struct Offer {
    paired: Option<String>,
    suggested: Option<String>,
    found: Option<String>,
}

/// A speed sensor as the choice lists it, with why it is offered first -
/// and whether an identification found it.
fn option_label(
    sensor: &hwcockpit_ipc::SensorInfo,
    offer: &Offer,
    control: &str,
    words: &dyn Words,
) -> String {
    let why: Vec<&str> = [
        if offer.paired.as_deref() == Some(sensor.id.as_str()) {
            Some(words.paired())
        } else if offer.suggested.as_deref() == Some(sensor.id.as_str()) {
            Some(words.suggested_by(control))
        } else {
            None
        },
        (offer.found.as_deref() == Some(sensor.id.as_str())).then(|| words.identified()),
    ]
    .into_iter()
    .flatten()
    .collect();
    let label = bench::sensor_label(sensor);
    if why.is_empty() {
        label
    } else {
        format!("{label} ({})", why.join(", "))
    }
}

/// Why the answer about a pump was not stored: a refusal
/// that brings warnings in their words and that it cannot be confirmed
/// here, every other as every save says it (ADR-0146).
fn not_stored(failure: &crate::bridge::Failure, words: &dyn Words) -> String {
    words.floor_refusal(
        &failure.said(),
        &warnings_said(&crate::curves::editor::issues_of(failure), words.locale()),
    )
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
    let Some(control) = bench::control_of(model, state.calibrations.open.as_deref()).cloned()
    else {
        return;
    };
    let id = Id::NULL.with("calibration dialog");
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let config = bench::stored(model);
    let can_operate = bench::can_operate(model);
    let may_manage = model
        .connection
        .as_ref()
        .is_some_and(|connection| connection.rights.contains(&hwcockpit_ipc::Right::Manage));
    let run = state
        .calibrations
        .run
        .clone()
        .filter(|run| run.control == control.id);
    let speeds = bench::speeds(model);
    let reported = |sensor: Option<&str>| {
        sensor
            .filter(|sensor| speeds.iter().any(|each| each.id == *sensor))
            .map(str::to_owned)
    };
    let identifications = &state.identifications;
    let identifying = identifications
        .run
        .clone()
        .filter(|run| identifications.busy() && run.control == control.id);
    let identified = identifications.last.get(&control.id).cloned();
    let answer = identifications.answered.get(&control.id).cloned();
    let offer = Offer {
        paired: reported(Calibrations::paired(&control.id, config)),
        suggested: reported(control.tachometer.as_deref()),
        found: reported(clearest(answer.as_ref()).map(|follower| follower.sensor.as_str())),
    };
    let preset = offer
        .paired
        .clone()
        .or_else(|| offer.suggested.clone())
        .unwrap_or_default();
    // What an identification found, else the preset - and a sensor picked
    // by hand over either, until what it was picked over changes.
    let derived = match (&answer, &offer.found) {
        (Some(_), Some(found)) => found.clone(),
        _ => preset.clone(),
    };
    let basis = format!(
        "{derived}|{:?}",
        answer
            .as_ref()
            .map(|answer| (answer.state, answer.followers.len(), answer.duty))
    );
    // Kept with the window's calibrations, not in egui's memory, so that it
    // outlasts a window closed to the tray (ADR-0226).
    let tachometer = state
        .calibrations
        .picked(&control.id, &basis)
        .map_or(derived, ToOwned::to_owned);
    let chosen = speeds.iter().any(|sensor| sensor.id == tachometer);
    let stored = state.calibrations.stored(&control.id, config).cloned();
    let blocked = if !can_operate {
        Some(words.needs_operate())
    } else if state.calibrations.busy_elsewhere(&control.id)
        || state.identifications.busy_elsewhere(&control.id)
    {
        Some(words.another_running())
    } else if state.proofs.busy() {
        Some(words.proof_holds_bench())
    } else {
        None
    };
    let pump = config
        .and_then(|config| config.controls.get(&control.id))
        .and_then(|entry| entry.role)
        == Some(FanRole::Pump);
    let start_held = [pump.then(|| words.pump_not_measured()), blocked]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    let bench_busy =
        state.calibrations.busy() || state.identifications.busy() || state.proofs.busy();
    let can_measure = !pump && chosen && blocked.is_none() && !bench_busy;
    let pump_asked = run.as_ref().is_some_and(|run| {
        run.state == RunState::Refused && pump_not_ruled_out(run.refusal.as_ref())
    });
    let rule_out_failure = state
        .calibrations
        .rule_out_failures
        .get(&control.id)
        .cloned();
    let name = crate::outputs::display_name(config, &control);

    // Which view stands, each a block of its own.
    let view = match run.as_ref().map(|run| run.state) {
        None | Some(RunState::Refused) => 0,
        Some(RunState::Starting) => 1,
        Some(RunState::Running) => 2,
        Some(RunState::Done) => 3,
        Some(RunState::Aborted) => 4,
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
    let mut did: Option<Did> = None;
    let mut landing: Option<Id> = None;
    let mut flow = Flow::at(
        bench::heading(&dialog, words.calibrate_title(), &name, 0.0, palette),
        UNDER_HEADING,
    );
    let banner_room = bench::banner_room(width);
    // A banner of one sentence in the ink with a glyph, `ABOVE` over it.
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
    // A paragraph with its margin over it.
    let para = |flow: &mut Flow, margin: f32, lines: &Para, at: f32| {
        let top = flow.top(margin);
        flow.past(lines.paint(&painter, pos2(at, top)), 0.0);
    };

    // One place for every way a run can end, with its margin
    // under it; empty, it takes no room and lets the margins meet.
    let outcome = run.as_ref().and_then(|run| match run.state {
        RunState::Starting => Some(Para::plain(
            &painter,
            words.calibration_starting(),
            Face::Body,
            size::BODY,
            palette.ink,
            width,
        )),
        RunState::Done => Some(Para::runs(
            &painter,
            &[
                (words.calibration_done(), Face::Bold, palette.ink),
                (words.calibration_done_why(), Face::Body, palette.ink),
            ],
            size::BODY,
            width,
        )),
        RunState::Aborted => {
            let problem = words.calibration_problem(run.problem.as_deref());
            Some(Para::runs(
                &painter,
                &[
                    (&problem, Face::Bold, palette.ink),
                    (words.calibration_handed_back(), Face::Body, palette.ink),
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
    let cancel_failure =
        state.calibrations.cancel_failure.clone().map(|failure| {
            words.calibration_refusal(&failure.code.to_string(), failure.data.as_ref())
        });

    match run.as_ref().map(|run| run.state) {
        None | Some(RunState::Refused) => {
            para(
                &mut flow,
                0.0,
                &Para::plain(
                    &painter,
                    words.calibrate_what(),
                    Face::Body,
                    size::BODY,
                    palette.ink_dim,
                    width,
                ),
                left,
            );
            // In front of the button, not behind it: the noise is the price.
            let top = flow.top(ABOVE);
            let tall = bench::banner(
                &dialog.sheet,
                left,
                top,
                width,
                &[
                    Para::plain(
                        &painter,
                        words.calibrate_loud(),
                        Face::Bold,
                        size::BODY,
                        palette.ink,
                        banner_room,
                    ),
                    Para::plain(
                        &painter,
                        words.calibrate_safe(),
                        Face::Body,
                        size::BODY,
                        palette.ink_dim,
                        banner_room,
                    ),
                ],
                Edge::Warn,
                Icon::Warning,
                palette,
            );
            flow.past(tall, 0.0);
            if let Some(kept) = &stored {
                let said = words.previous_calibration(
                    f64::from(kept.start),
                    f64::from(kept.stop),
                    kept.rpm_min,
                    kept.rpm_max,
                );
                para(
                    &mut flow,
                    ABOVE,
                    &Para::plain(
                        &painter,
                        &said,
                        Face::Body,
                        size::BODY,
                        palette.ink_dim,
                        width,
                    ),
                    left,
                );
            }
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
                    left,
                );
            } else {
                // The label and its choice, the button that finds the answer
                // beside it, and the hints under the choice.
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
                let identify_action = if identifying.is_none() {
                    Action::plain(words.identify()).disabled(blocked.is_some() || bench_busy)
                } else {
                    Action::plain(words.identify_stop())
                };
                let button = dialog.action_width(&identify_action);
                let row = shell::action_height().max(CHOICE_HEIGHT).max(body);
                label.paint_in_line(&painter, pos2(left, y + (row - body) / 2.0), body);
                let choice = Choice::of(
                    &speeds,
                    preset.is_empty().then(|| words.choose_tachometer()),
                    &|sensor| option_label(sensor, &offer, &control.id, words),
                    &tachometer,
                );
                let select_rect = Rect::from_min_size(
                    pos2(column, y + (row - CHOICE_HEIGHT) / 2.0),
                    vec2(room - button - SPACE[3], CHOICE_HEIGHT),
                );
                let select_id = id.with("tachometer");
                landing = Some(select_id);
                state.focus.trap_land(select_id);
                if let Some(value) = bench::choose(
                    &dialog.sheet,
                    select_id,
                    select_rect,
                    &choice,
                    identifying.is_none(),
                    palette,
                    &mut state.focus,
                ) {
                    did = Some(Did::Pick(value));
                }
                let button_rect = Rect::from_min_size(
                    pos2(
                        left + width - button,
                        y + (row - shell::action_height()) / 2.0,
                    ),
                    vec2(button, shell::action_height()),
                );
                if dialog.action(
                    id.with("identify"),
                    button_rect,
                    &identify_action,
                    palette,
                    &mut state.focus,
                ) {
                    did = Some(if identifying.is_none() {
                        Did::Identify
                    } else {
                        Did::StopIdentifying
                    });
                }
                y += row;
                for hint in [words.tachometer_why(), words.identify_why()] {
                    y += FIELD_ROW_GAP;
                    y += Para::plain(
                        &painter,
                        hint,
                        Face::Body,
                        size::NOTE,
                        palette.ink_faint,
                        room,
                    )
                    .paint(&painter, pos2(column, y));
                }
                // The answer, or the line while it runs: a
                // row of the grid even while it says nothing.
                y += FIELD_ROW_GAP;
                let sensor_name = |sensor: &str| {
                    speeds
                        .iter()
                        .find(|each| each.id == sensor)
                        .map_or_else(|| sensor.to_owned(), |each| bench::sensor_label(each))
                };
                let said = identifying
                    .as_ref()
                    .map(|running| {
                        (
                            describe(running, &sensor_name, words),
                            Face::Mono,
                            palette.ink,
                        )
                    })
                    .or_else(|| {
                        identified.as_ref().map(|ended| {
                            let colour = if clearest(Some(ended)).is_none() {
                                palette.warn
                            } else {
                                palette.good
                            };
                            (describe(ended, &sensor_name, words), Face::Body, colour)
                        })
                    });
                if let Some((said, face, colour)) = said {
                    let lines = Para::plain(&painter, &said, face, size::BODY, colour, room);
                    // The answer is a status, read as it comes.
                    crate::shell::access::live(
                        &dialog.sheet,
                        Rect::from_min_size(pos2(column, y), vec2(room, lines.height())),
                        crate::shell::access::Tone::Status,
                    );
                    y += lines.paint(&painter, pos2(column, y));
                }
                flow.past(y - start, 0.0);
                if let Some(failure) = &state.identifications.cancel_failure {
                    let said =
                        words.identify_refusal(&failure.code.to_string(), failure.data.as_ref());
                    alert(&mut flow, &said, Icon::Warning);
                }
            }
            if let Some(refusal) = run.as_ref().and_then(|run| run.refusal.as_ref()) {
                let said =
                    words.calibration_refusal(&refusal.code.to_string(), refusal.data.as_ref());
                alert(&mut flow, &said, Icon::Warning);
                // The way out of that one refusal, under it: the sentence,
                // the button at its own width, and what was not stored, 6 px
                // apart.
                if pump_asked {
                    para(
                        &mut flow,
                        SPACE[3],
                        &Para::plain(
                            &painter,
                            words.pump_ruled_out_why(),
                            Face::Body,
                            size::BODY,
                            palette.ink_dim,
                            width,
                        ),
                        left,
                    );
                    let top = flow.top(SPACE[2]);
                    // Saying so takes the right to manage (ADR-0225): without
                    // it, the command line run elevated says it, one prompt,
                    // and the measurement follows (ADR-0263).
                    let confirm = Action::plain(words.pump_ruled_out_confirm())
                        .disabled(!can_measure || state.calibrations.ruling_out.is_some());
                    let rect = Rect::from_min_size(
                        pos2(left, top),
                        vec2(dialog.action_width(&confirm), shell::action_height()),
                    );
                    if dialog.action(
                        id.with("rule out"),
                        rect,
                        &confirm,
                        palette,
                        &mut state.focus,
                    ) {
                        did = Some(Did::RuleOut);
                    }
                    flow.past(shell::action_height(), 0.0);
                    if let Some(failure) = &rule_out_failure {
                        // Why it was not stored is an alert.
                        crate::shell::access::live(
                            &dialog.sheet,
                            Rect::from_min_size(
                                pos2(left, flow.peek(SPACE[2])),
                                vec2(width, 3.0 * line_height(size::BODY)),
                            ),
                            crate::shell::access::Tone::Alert,
                        );
                        let said = not_stored(failure, words);
                        para(
                            &mut flow,
                            SPACE[2],
                            &Para::plain(
                                &painter,
                                &said,
                                Face::Body,
                                size::BODY,
                                palette.bad,
                                width,
                            ),
                            left,
                        );
                    } else if !may_manage {
                        para(
                            &mut flow,
                            SPACE[2],
                            &Para::plain(
                                &painter,
                                words.needs_manage_no_pump(),
                                Face::Body,
                                size::BODY,
                                palette.ink_dim,
                                width,
                            ),
                            left,
                        );
                    }
                }
            }
            let top = flow.top(FOOT_ABOVE);
            let close = id.with("close");
            if speeds.is_empty() {
                landing = Some(close);
                state.focus.trap_land(close);
            }
            let (pressed, tall) = bench::foot(
                &dialog,
                top,
                (!start_held.is_empty()).then_some(start_held.as_str()),
                &[
                    (close, Action::plain(words.close())),
                    (
                        id.with("start"),
                        Action::primary(words.start_measuring()).disabled(!can_measure),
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
        Some(RunState::Starting) => {
            if let Some(said) = &cancel_failure {
                alert(&mut flow, said, Icon::Warning);
            }
            let top = flow.top(FOOT_ABOVE);
            let cancel = id.with("cancel starting");
            landing = Some(cancel);
            state.focus.trap_land(cancel);
            if dialog
                .foot(
                    top,
                    &[(cancel, Action::plain(words.cancel_measuring()))],
                    palette,
                    &mut state.focus,
                )
                .is_some()
            {
                did = Some(Did::Cancel);
            }
            flow.past(shell::action_height(), 0.0);
        }
        Some(RunState::Running) => {
            let Some(run) = &run else { return };
            let plot = Plot {
                points: &run.points,
                duty: run.duty,
                result: None,
            };
            let plot_id = id.with(("plot", control.id.as_str()));
            let top = flow.top(0.0);
            calibration_plot::show(
                &dialog.sheet,
                plot_id,
                pos2(left, top),
                width,
                &plot,
                palette,
                words,
                &mut state.focus,
                &mut state.tips,
            );
            flow.past(
                calibration_plot::height(&dialog.sheet, plot_id, width, &plot),
                0.0,
            );
            // The line under the chart changes every second.
            let now = run.duty.map_or_else(
                || words.measured_points(run.points.len()),
                |duty| {
                    format!(
                        "{} · {}",
                        words.measuring_at(duty, run.rpm),
                        words.measured_points(run.points.len())
                    )
                },
            );
            para(
                &mut flow,
                SPACE[3],
                &Para::plain(&painter, &now, Face::Mono, size::BODY, palette.ink, width),
                left,
            );
            if !run.mine {
                para(
                    &mut flow,
                    SPACE[1],
                    &Para::plain(
                        &painter,
                        words.running_elsewhere(),
                        Face::Body,
                        size::NOTE,
                        palette.ink_faint,
                        width,
                    ),
                    left,
                );
            }
            if let Some(said) = &cancel_failure {
                alert(&mut flow, said, Icon::Warning);
            }
            let top = flow.top(FOOT_ABOVE);
            let close = id.with("close");
            landing = Some(close);
            state.focus.trap_land(close);
            match dialog.foot(
                top,
                &[
                    (close, Action::plain(words.close())),
                    (id.with("cancel"), Action::primary(words.cancel_measuring())),
                ],
                palette,
                &mut state.focus,
            ) {
                Some(0) => did = Some(Did::Close),
                Some(_) => did = Some(Did::Cancel),
                None => {}
            }
            flow.past(shell::action_height(), 0.0);
        }
        Some(RunState::Done | RunState::Aborted) => {
            let Some(run) = &run else { return };
            let plot = Plot {
                points: &run.points,
                duty: None,
                result: if run.state == RunState::Done {
                    run.result.as_ref()
                } else {
                    None
                },
            };
            // How far it got, if it got anywhere: an empty chart says
            // nothing.
            if run.state == RunState::Done || !run.points.is_empty() {
                let plot_id = id.with(("plot", control.id.as_str()));
                let top = flow.top(0.0);
                calibration_plot::show(
                    &dialog.sheet,
                    plot_id,
                    pos2(left, top),
                    width,
                    &plot,
                    palette,
                    words,
                    &mut state.focus,
                    &mut state.tips,
                );
                flow.past(
                    calibration_plot::height(&dialog.sheet, plot_id, width, &plot),
                    0.0,
                );
            }
            if let Some(result) = plot.result {
                // The result, a term and its figure to a row, the rows 2 px
                // apart and the columns 16 px.
                let mut y = flow.top(ABOVE);
                let start = y;
                let rows = [
                    (
                        words.result_start(),
                        format!("{:.0} {}", result.start, words.si_percent()),
                    ),
                    (
                        words.result_stop(),
                        format!("{:.0} {}", result.stop, words.si_percent()),
                    ),
                    (
                        words.result_speeds(),
                        format!("{}–{} {}", result.rpm_min, result.rpm_max, words.si_rpm()),
                    ),
                    (words.result_points(), result.table.len().to_string()),
                ];
                let terms: Vec<Text> = rows
                    .iter()
                    .map(|(term, _)| {
                        Text::new(&painter, term, Face::Body, size::BODY, 0.0, palette.ink_dim)
                    })
                    .collect();
                let figures_at =
                    left + terms.iter().map(Text::width).fold(0.0, f32::max) + SPACE[7];
                for (index, (term, (_, figure))) in terms.iter().zip(&rows).enumerate() {
                    if index > 0 {
                        y += SPACE[0];
                    }
                    term.paint_in_line(&painter, pos2(left, y), body);
                    Text::new(&painter, figure, Face::Mono, size::BODY, 0.0, palette.ink)
                        .paint_in_line(&painter, pos2(figures_at, y), body);
                    y += body;
                }
                flow.past(y - start, 0.0);
            }
            let top = flow.top(FOOT_ABOVE);
            let close = id.with("close");
            landing = Some(close);
            state.focus.trap_land(close);
            match dialog.foot(
                top,
                &[
                    (id.with("again"), Action::plain(words.measure_again())),
                    (close, Action::primary(words.close())),
                ],
                palette,
                &mut state.focus,
            ) {
                Some(0) => did = Some(Did::Again),
                Some(_) => did = Some(Did::Close),
                None => {}
            }
            flow.past(shell::action_height(), 0.0);
        }
        Some(RunState::Lost) => {
            let Some(run) = &run else { return };
            // The connection went; whether the fan is still measured
            // depends on who started it.
            let said = if run.mine {
                words.calibration_lost_mine()
            } else {
                words.calibration_lost_elsewhere()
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

    // Escape closes, the way it closes any dialog - and closing is all it
    // does (`oncancel`).
    if did.is_none() && dialog.let_go(&state.focus) {
        did = Some(Did::Close);
    }
    match did {
        Some(Did::Close) => state.calibrations.close(),
        Some(Did::Begin) => state
            .calibrations
            .begin(&control.id, &tachometer, &mut state.requests),
        Some(Did::Cancel) => state.calibrations.cancel(&mut state.requests),
        Some(Did::Again) => state.calibrations.dismiss(),
        Some(Did::Identify) => {
            state
                .identifications
                .begin(&control.id, bench_busy, &mut state.requests);
        }
        Some(Did::StopIdentifying) => state.identifications.cancel(&mut state.requests),
        Some(Did::RuleOut) => {
            state.calibrations.rule_out_and_measure(
                &control.id,
                &tachometer,
                may_manage,
                &mut state.requests,
            );
        }
        Some(Did::Pick(sensor)) => state.calibrations.pick(&control.id, basis, sensor),
        None => {}
    }
}

/// Opens the table of measured points under the plot of `control`'s dialog,
/// as a press on its summary opens it (the pictures').
#[cfg(test)]
#[cfg(feature = "mock")]
pub(crate) fn open_table(ctx: &egui::Context, control: &str) {
    let plot = Id::NULL.with("calibration dialog").with(("plot", control));
    calibration_plot::open(ctx, plot);
}

#[cfg(test)]
mod tests {
    //! What the dialog says.

    use super::*;
    use crate::bridge::{Failure, FailureCode};
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    fn sensor(id: &str) -> hwcockpit_ipc::SensorInfo {
        serde_json::from_value(serde_json::json!({ "id": id, "kind": "speed", "name": "Fan 1" }))
            .expect("a sensor")
    }

    /// "the speed sensor the hardware suggests": the chip's at a chip's
    /// output, the device's at a USB device's.
    #[test]
    fn the_sensor_the_hardware_suggests_is_the_chip_s_or_the_device_s() {
        let de = speech();
        let fan = sensor("lpc/nct6798d/fan/0");
        let offer = Offer {
            paired: None,
            suggested: Some(fan.id.clone()),
            found: None,
        };
        let said = option_label(&fan, &offer, "lpc/nct6798d/pwm/0", &*de);
        assert_eq!(said, "Fan 1 · fan/0 (vom Chip vorgeschlagen)");
        let device = sensor("hid/kraken-x/0/fan/0");
        let offer = Offer {
            suggested: Some(device.id.clone()),
            ..offer
        };
        let said = option_label(&device, &offer, "hid/kraken-x/0/control/0", &*de);
        assert!(said.ends_with(&format!("({})", de.suggested_by_device())));
        assert!(!said.contains("Chip"));
        // Paired and found by an identification, both said.
        let offer = Offer {
            paired: Some(fan.id.clone()),
            suggested: None,
            found: Some(fan.id.clone()),
        };
        assert_eq!(
            option_label(&fan, &offer, "lpc/nct6798d/pwm/0", &*de),
            format!("Fan 1 · fan/0 ({}, {})", de.paired(), de.identified())
        );
    }

    /// "the answer that no pump hangs here, where it is not given": the
    /// command line's ends in the words of a floor's change (ADR-0263) - a
    /// declined prompt as such -, every other refusal in the words every
    /// save has.
    #[test]
    fn an_answer_not_stored_is_said_as_a_floor_s_change() {
        let de = speech();
        let declined = Failure::of(FailureCode::Declined);
        assert_eq!(
            not_stored(&declined, &*de),
            de.floor_refusal("declined", "")
        );
        assert!(not_stored(&declined, &*de).contains("abgelehnt"));
        let conflict = Failure::of(FailureCode::Conflict);
        assert_eq!(
            not_stored(&conflict, &*de),
            de.floor_refusal("conflict", "")
        );
        let unreachable = Failure::of(FailureCode::Unreachable);
        assert!(
            not_stored(&unreachable, &*de).contains("geändert wurde nichts"),
            "{}",
            not_stored(&unreachable, &*de)
        );
        let sealed = Failure::of(FailureCode::ConfigSealed);
        assert_eq!(not_stored(&sealed, &*de), de.save_problem("config_sealed"));
    }

    /// "says the warning the store brings, and not that the code is
    /// unknown": the answer about a pump refused with a warning is said in
    /// the warning's words, asked once without accepting it, and nothing is
    /// measured on it.
    #[test]
    fn a_warning_the_store_brings_is_said_and_nothing_is_measured_on_it() {
        use crate::requests::{Reply, Requests};
        let de = speech();
        let mut runs = Calibrations::default();
        let mut requests = Requests::default();
        runs.rule_out_and_measure("pwm/0", "fan/0", true, &mut requests);
        let read = requests.take();
        let Reply::RuleOutRead(number) = read[0].reply else {
            panic!("not a read: {read:?}");
        };
        let document =
            serde_json::to_value(hwcockpit_config::Config::default()).expect("a document");
        runs.answered(
            Reply::RuleOutRead(number),
            &Ok(serde_json::json!({ "revision": 4, "config": document })),
            &mut requests,
        );
        let puts = requests.take();
        assert_eq!(puts.len(), 1, "{puts:?}");
        assert_eq!(puts[0].method, "config.put");
        assert!(puts[0].params.get("accept_warnings").is_none(), "{puts:?}");
        let falls = serde_json::json!({
            "path": "curves[0].points", "message": "the curve falls as it gets hotter",
            "level": "warn", "code": "curve_falls",
            "params": { "cooler": 60, "hotter": 30, "unit": "percent" },
        });
        let mut refused = Failure::of(FailureCode::NeedsConfirmation);
        refused.data = Some(serde_json::json!({ "issues": [falls.clone()] }));
        runs.answered(Reply::RuleOutStored(number), &Err(refused), &mut requests);
        assert_eq!(requests.take(), Vec::new(), "no measurement on a refusal");
        let failure = &runs.rule_out_failures["pwm/0"];
        let said = not_stored(failure, &*de);
        let issue: hwcockpit_config::Issue = serde_json::from_value(falls).expect("an issue");
        assert_eq!(
            said,
            format!(
                "Der Dienst warnt vor dieser Änderung: {} Hier lässt sie sich nicht bestätigen.",
                crate::words::issues::issue_said(&issue, de.locale())
            )
        );
        assert!(!said.contains("needs_confirmation"));
        assert_ne!(said, de.save_problem("needs_confirmation"));
    }
}
