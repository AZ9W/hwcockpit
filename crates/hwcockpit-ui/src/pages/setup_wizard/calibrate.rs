// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Step 2 of the setup, measuring every fan one after the other (F-004,
//! F-055).
//!
//! Every port of the machine is listed in one table, the ones this build may
//! not drive included; each writable one is measured or skipped before the
//! setup goes on. Which fan comes next is the setup's business
//! (`crate::setup`), the runs themselves the shared calibration's
//! (`crate::calibration`). Beside "Gemessen an" every row says whether its fan
//! turns right now (`spin_of`, asked for on 2026-10-21). While a fan is loud
//! the step asks which one it is, with the curve of the run beside the question
//! (`plot.rs`). A port without a tachometer, or one whose fan never turned, is
//! offered "Erkennen" (ADR-0016); every port its role (ADR-0018); a pump is
//! answered by its role (ADR-0019); a port the service refused for want of an
//! answer about a pump offers that answer (ADR-0066); a graphics card's cooler
//! is its card's (ADR-0188). The answer about a pump and taking the role
//! "Pumpe" off take the right to manage (ADR-0225): a session without it is
//! offered both all the same, each carried out by the command line run elevated
//! with one prompt, and the measuring goes on unelevated (ADR-0263).
//!
//! The table is laid out as a table of automatic width: every
//! column as wide as its widest cell where there is room, the room left
//! shared by those widths, and a heading over a number that may wrap.
//!
//! The name field offers the names of `FAN_NAME_SUGGESTIONS` under it
//! (`components/suggestions.rs`). A shortened identifier has the whole of
//! it in its tip, and the mark of a turning fan says why, both hints
//! (`components/hint.rs`).
//!
//! Where the window is narrower than the table at its least, the table
//! scrolls sideways inside the panel's edge (`scroll.rs`) - under Shift and
//! the wheel, and to a control the keyboard reaches out of sight.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{Color32, Id, Painter, Rect, Shape, Stroke, StrokeKind, Ui, pos2, vec2};
use hwcockpit_config::{Calibration, FanRole};

use super::{
    Did, Edge, Look, Part, Run as Piece, STAGE_GAP, banner, banner_room, bar, bar_height, button,
    button_size, flow, line, paint, paint_flow, panel_head, paragraph, say, sentences, stage_head,
    two_columns,
};
use crate::calibration::{RunState, pump_not_ruled_out};
use crate::components::calibration_plot::{self, Plot};
use crate::components::panel;
use crate::components::select::{self, Select};
use crate::components::{hint, suggestions, text_field};
use crate::fan_header::{Spin, spin_of};
use crate::identify::{self, describe};
use crate::look::{self, Palette, SPACE, mix_oklab, size};
use crate::model::Model;
use crate::pages::overview::figures::short;
use crate::presets::{ROLES, role_word};
use crate::setup::{Machine, Port, PortFailure, PortState, Setup, bench_busy};
use crate::shell::State;
use crate::shell::icons::{self, Icon};
use crate::shell::scroll::{self, Axis, Scroller};
use crate::shell::snapped;
use crate::shell::text::{Face, Text};
use crate::words::Words;
use crate::words::issues::warnings_said;

/// The sparkline, in user units: small enough to sit in a table cell.
const SPARK_W: f32 = 96.0;
const SPARK_H: f32 = 28.0;
const SPARK_PAD: f32 = 3.0;

/// A table cell's padding (8 px above and below, 12 px beside), the
/// heading's (6 px and 12 px), the role column's sides (6 px), and the
/// note's indent (38 px).
const CELL_Y: f32 = SPACE[3];
const CELL_X: f32 = SPACE[5];
const HEAD_Y: f32 = SPACE[2];
const ROLE_X: f32 = SPACE[2];
const NOTE_INDENT: f32 = 38.0;

/// The least width of a port's head: 12 em.
const HEAD_LEAST: f32 = 12.0 * size::BODY;

/// A list of choices of the table: as tall as one at the body's size.
const SELECT_HEIGHT: f32 = select::SETTINGS_HEIGHT;

/// The glyph of each state.
fn mark(state: PortState) -> Icon {
    match state {
        PortState::Waiting => Icon::Waiting,
        PortState::Measuring => Icon::Measuring,
        PortState::Measured => Icon::Done,
        PortState::Skipped | PortState::ReadOnly | PortState::Card => Icon::Absent,
        PortState::Failed => Icon::Warning,
        PortState::Pump => Icon::Control,
    }
}

/// The word of each state (`STATES`).
pub(super) fn state_word(state: PortState, words: &dyn Words) -> &'static str {
    match state {
        PortState::Waiting => words.port_waiting(),
        PortState::Measuring => words.port_measuring(),
        PortState::Measured => words.port_measured(),
        PortState::Skipped | PortState::ReadOnly => words.port_skipped(),
        PortState::Failed => words.port_failed(),
        PortState::Pump => words.port_pump(),
        PortState::Card => words.port_card(),
    }
}

/// Whether a port is offered "Erkennen".
pub(super) fn offers_identify(port: &Port<'_>) -> bool {
    matches!(
        port.state,
        PortState::Waiting | PortState::Failed | PortState::Pump
    ) && (port.tachometer.is_empty()
        || port
            .failure
            .as_ref()
            .and_then(|failure| failure.problem.as_deref())
            == Some("never_turned"))
}

/// What a failure says.
fn failure_text(failure: &PortFailure, words: &dyn Words) -> String {
    match &failure.refusal {
        Some(refusal) => {
            words.calibration_refusal(&refusal.code.to_string(), refusal.data.as_ref())
        }
        None => words.calibration_problem(failure.problem.as_deref()),
    }
}

/// A speed sensor by its name and the end of its identifier.
fn sensor_label(sensor: &hwcockpit_ipc::SensorInfo) -> String {
    format!("{} · {}", sensor.name, short(&sensor.id))
}

/// A speed sensor as the choice lists it, with why it is offered first.
pub(super) fn option_label(
    port: &Port<'_>,
    sensor: &hwcockpit_ipc::SensorInfo,
    words: &dyn Words,
) -> String {
    let mut why: Vec<&str> = Vec::new();
    if Some(&sensor.id) == port.paired.as_ref() {
        why.push(words.paired());
    } else if Some(&sensor.id) == port.suggested.as_ref() {
        why.push(words.suggested_by(&port.control.id));
    }
    if Some(&sensor.id) == port.found.as_ref() {
        why.push(words.identified());
    }
    if why.is_empty() {
        sensor_label(sensor)
    } else {
        format!("{} ({})", sensor_label(sensor), why.join(", "))
    }
}

/// What a speed sensor reads this cycle, by the layout's place of it.
fn speed_now(model: &Model, id: &str) -> Option<f64> {
    model
        .sensors
        .iter()
        .position(|sensor| sensor.id == id)
        .and_then(|at| model.now.get(at).copied().flatten())
}

/// The mark of a port's fan this cycle, by the sensor chosen for it.
pub(super) fn spin_for(port: &Port<'_>, model: &Model) -> Option<(Spin, Option<f64>)> {
    if port.tachometer.is_empty() || port.state == PortState::ReadOnly {
        return None;
    }
    let rpm = speed_now(model, &port.tachometer);
    Some((spin_of(rpm), rpm))
}

/// One column of the table: its least and its greatest width, padding
/// included.
#[derive(Debug, Clone, Copy, Default)]
struct Width {
    least: f32,
    most: f32,
}

impl Width {
    fn take(&mut self, least: f32, most: f32) {
        self.least = self.least.max(least);
        self.most = self.most.max(most);
    }
}

/// The widths of the columns at a table this wide, as a table of automatic
/// width shares them out.
fn share(columns: &[Width], width: f32) -> Vec<f32> {
    let most: f32 = columns.iter().map(|column| column.most).sum();
    let least: f32 = columns.iter().map(|column| column.least).sum();
    if most <= width {
        let extra = width - most;
        return columns
            .iter()
            .map(|column| {
                column.most
                    + if most > 0.0 {
                        extra * column.most / most
                    } else {
                        0.0
                    }
            })
            .collect();
    }
    if least >= width {
        return columns.iter().map(|column| column.least).collect();
    }
    let room = width - least;
    let span = most - least;
    columns
        .iter()
        .map(|column| column.least + room * (column.most - column.least) / span)
        .collect()
}

/// A select's width for these names at the body's size: the longest, the
/// padding and the chevron's room.
fn select_width(painter: &Painter, names: &[String], pad: f32) -> f32 {
    let longest = names
        .iter()
        .map(|name| {
            Text::new(
                painter,
                name,
                Face::Body,
                size::BODY,
                0.0,
                Color32::PLACEHOLDER,
            )
            .width()
        })
        .fold(0.0, f32::max);
    longest + 2.0 * (pad + 1.0) + 4.0 + 16.19
}

/// The longest word of a heading, for the least width of one that wraps.
fn longest_word(painter: &Painter, text: &str) -> f32 {
    text.split(' ')
        .map(|word| head_text(painter, word, Color32::PLACEHOLDER).width())
        .fold(0.0, f32::max)
}

/// A heading of the table: capitals at `size::SMALL`, semibold, spaced.
fn head_text(painter: &Painter, text: &str, colour: Color32) -> Text {
    Text::new(
        painter,
        &text.to_uppercase(),
        Face::Semibold,
        size::SMALL,
        0.06 * size::SMALL,
        colour,
    )
}

/// A heading broken into the lines a column this wide gives it.
fn head_lines(painter: &Painter, text: &str, room: f32, colour: Color32) -> Vec<Text> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split(' ') {
        match lines.last_mut() {
            Some(last)
                if head_text(painter, &format!("{last} {word}"), colour).width() <= room + 0.01 =>
            {
                last.push(' ');
                last.push_str(word);
            }
            _ => lines.push(word.to_owned()),
        }
    }
    lines
        .iter()
        .map(|line| head_text(painter, line, colour))
        .collect()
}

/// Speed over duty as one line through the stored table, scaled to its own
/// fastest point.
fn spark(painter: &Painter, at: egui::Pos2, stored: &Calibration, palette: &Palette) {
    let top = stored
        .table
        .iter()
        .map(|(_, rpm)| *rpm)
        .max()
        .unwrap_or(0)
        .max(1);
    let inner = SPARK_H - 2.0 * SPARK_PAD;
    painter.line_segment(
        [
            pos2(at.x + SPARK_PAD, at.y + SPARK_H - SPARK_PAD),
            pos2(at.x + SPARK_W - SPARK_PAD, at.y + SPARK_H - SPARK_PAD),
        ],
        Stroke::new(1.0, palette.line),
    );
    #[expect(clippy::cast_precision_loss, reason = "a speed")]
    let points: Vec<egui::Pos2> = stored
        .table
        .iter()
        .map(|(duty, rpm)| {
            pos2(
                at.x + SPARK_PAD + duty.clamp(0.0, 100.0) / 100.0 * (SPARK_W - 2.0 * SPARK_PAD),
                at.y + SPARK_PAD + inner - (*rpm as f32) / (top as f32) * inner,
            )
        })
        .collect();
    painter.add(Shape::line(points, Stroke::new(1.6, palette.series[2])));
}

/// What a port's note says beyond its cells, as runs of one size (`noted`).
fn note_runs<'a>(port: &Port<'_>, texts: &'a NoteTexts, palette: &Palette) -> Vec<Piece<'a>> {
    let mut runs = Vec::new();
    let plain = |text: &'a str| Piece {
        text,
        face: Face::Body,
        colour: palette.ink_dim,
    };
    match port.state {
        PortState::Measuring => runs.push(Piece {
            text: &texts.now,
            face: Face::Mono,
            colour: palette.accent,
        }),
        PortState::ReadOnly | PortState::Card => runs.push(plain(&texts.held)),
        _ => {
            if port.state == PortState::Pump {
                runs.push(plain(&texts.pump));
            }
            if port.state == PortState::Failed && port.failure.is_some() {
                runs.push(Piece {
                    text: &texts.failed,
                    face: Face::Body,
                    colour: palette.warn,
                });
                runs.push(plain(&texts.failed_why));
            }
            if port.identifying {
                runs.push(Piece {
                    text: &texts.identifying,
                    face: Face::Mono,
                    colour: palette.accent,
                });
            } else if let Some((text, found)) = &texts.identified {
                runs.push(Piece {
                    text,
                    face: Face::Body,
                    colour: if *found { palette.good } else { palette.warn },
                });
            }
            if matches!(port.state, PortState::Waiting | PortState::Failed)
                && port.tachometer.is_empty()
            {
                runs.push(Piece {
                    text: &texts.missing,
                    face: Face::Body,
                    colour: palette.warn,
                });
            }
        }
    }
    runs
}

/// The sentences a port's note is made of, worded once.
struct NoteTexts {
    now: String,
    held: String,
    pump: String,
    failed: String,
    failed_why: String,
    identifying: String,
    identified: Option<(String, bool)>,
    missing: String,
}

/// Whether a port has a note (`noted`).
fn noted(port: &Port<'_>) -> bool {
    matches!(
        port.state,
        PortState::Measuring
            | PortState::Failed
            | PortState::ReadOnly
            | PortState::Pump
            | PortState::Card
    ) || (matches!(port.state, PortState::Waiting | PortState::Failed)
        && port.tachometer.is_empty())
        || port.identifying
        || (port.identified.is_some() && port.state != PortState::Skipped)
}

/// The buttons of a port's last cell.
fn actions(port: &Port<'_>, busy: bool, words: &dyn Words) -> Vec<(&'static str, bool, Did)> {
    let id = port.control.id.clone();
    let mut found = Vec::new();
    if offers_identify(port) {
        found.push((words.identify(), !busy, Did::Identify(id.clone())));
    }
    if matches!(port.state, PortState::Measured | PortState::Failed) {
        found.push((
            words.measure_again(),
            !busy && !port.tachometer.is_empty(),
            Did::MeasureOne(id.clone()),
        ));
    }
    if port.state == PortState::Skipped {
        let word = if port.role == Some(FanRole::Pump) {
            words.include_pump()
        } else {
            words.include()
        };
        found.push((word, true, Did::Include(id)));
    } else if !matches!(
        port.state,
        PortState::Measuring | PortState::ReadOnly | PortState::Card
    ) && !port.identifying
    {
        found.push((words.skip(), true, Did::Skip(id)));
    }
    found
}

/// Draws step 2 from `top`; says how tall it stood with its bar, and what
/// was pressed.
#[expect(
    clippy::too_many_arguments,
    reason = "the step's place, what it reads and the frame's state"
)]
#[expect(
    clippy::too_many_lines,
    reason = "the step's parts and its table in their order"
)]
pub(super) fn show(
    ui: &Ui,
    left: f32,
    top: f32,
    width: f32,
    model: &Model,
    machine: &Machine<'_>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> (f32, Vec<Did>) {
    let painter = ui.painter().clone();
    let locale = *state.speech.locale();
    let ports = state
        .setup
        .ports(machine, &state.calibrations, &state.identifications);
    let busy = bench_busy(&state.calibrations, &state.identifications, machine);
    let pending = Setup::pending(&ports).len();
    let speeds = machine.speeds();
    let run = state.calibrations.run.clone();
    // Saying that no pump hangs on a port, and taking the role "Pumpe" off
    // one, take the right to manage (ADR-0225); giving the role does
    // not. Without the right both are still offered, and each
    // goes to the command line run elevated (ADR-0263).
    let manage = machine.manage;
    let pump_held =
        |port: &Port<'_>| !manage && machine.stored_role(&port.control.id) == Some(FanRole::Pump);
    let mut did: Vec<Did> = Vec::new();

    let mut y = top;
    y += stage_head(
        ui,
        left,
        y,
        width,
        words.setup_steps()[1],
        &[words.setup_calibrate_lede()],
        palette,
    );
    y += STAGE_GAP;

    // The banner in front of the button: the noise is the price.
    {
        let stop_word = if state.identifications.busy() {
            words.identify_stop()
        } else {
            words.stop_measuring()
        };
        let stop = busy.then(|| button_size(&painter, stop_word, Look::Plain));
        let room = banner_room(width, true) - stop.map_or(0.0, |size| size.x + SPACE[3]);
        let (loud, loud_high) = paragraph(
            &painter,
            words.setup_loud(),
            Face::Bold,
            size::BODY,
            palette.ink,
            room,
        );
        let (safe, safe_high) = paragraph(
            &painter,
            words.calibrate_safe(),
            Face::Body,
            size::BODY,
            palette.ink_dim,
            room,
        );
        let progress = state
            .setup
            .progress()
            .map(|(index, total)| words.port_of(index, total));
        // The status line is there from the start, its margin with it; the
        // progress's own margin collapses with it (6 px over
        // 4 px).
        let progress_high = progress
            .as_ref()
            .map_or(SPACE[1], |_| SPACE[2] + line(size::BODY));
        let words_high = loud_high + SPACE[1] + safe_high + progress_high;
        let inner = words_high.max(stop.map_or(0.0, |size| size.y));
        let (at, height) = banner(ui, left, y, width, inner, Edge::Warn, true, palette);
        let mut text_y = at.y + paint(&painter, &loud, at, size::BODY) + SPACE[1];
        text_y += paint(&painter, &safe, pos2(at.x, text_y), size::BODY);
        if let Some(progress) = &progress {
            // Which port is measured, said as it moves on, a status region.
            crate::shell::access::region(
                ui,
                Id::NULL.with("setup progress"),
                Rect::from_min_size(pos2(at.x, text_y + SPACE[2]), vec2(width, line(size::BODY))),
                crate::shell::access::Tone::Status,
                progress,
            );
            Text::new(
                &painter,
                progress,
                Face::Semibold,
                size::BODY,
                0.0,
                palette.ink,
            )
            .paint_in_line(&painter, pos2(at.x, text_y + SPACE[2]), line(size::BODY));
        }
        if let Some(stop) = stop {
            let x = left + width - 1.0 - SPACE[5] - stop.x;
            if button(
                ui,
                Id::NULL.with("setup stop"),
                pos2(x, at.y),
                stop_word,
                Look::Plain,
                true,
                palette,
                state,
            ) {
                did.push(Did::Stop);
            }
        }
        y += height;
    }
    if let Some(failure) = state.calibrations.cancel_failure.clone() {
        y += STAGE_GAP;
        let said = words.calibration_refusal(&failure.code.to_string(), failure.data.as_ref());
        y += sentences(
            ui,
            left,
            y,
            width,
            &[(&said, false)],
            Edge::Bad,
            true,
            palette,
        );
    }
    if let Some(failure) = state.identifications.cancel_failure.clone() {
        y += STAGE_GAP;
        let said = words.identify_refusal(&failure.code.to_string(), failure.data.as_ref());
        y += sentences(
            ui,
            left,
            y,
            width,
            &[(&said, false)],
            Edge::Bad,
            true,
            palette,
        );
    }
    if speeds.is_empty() {
        y += STAGE_GAP;
        y += sentences(
            ui,
            left,
            y,
            width,
            &[(words.no_tachometer(), false)],
            Edge::Warn,
            true,
            palette,
        );
    }
    y += STAGE_GAP;

    // The table: the columns' widths first, from every cell.
    let role_names: Vec<String> = std::iter::once(words.role_none().to_owned())
        .chain(
            ROLES
                .iter()
                .map(|role| words.role_name(role_word(*role)).to_owned()),
        )
        .collect();
    let headings = [
        words.port(),
        words.role(),
        words.measured_by(),
        words.starts_from(),
        words.stops_from(),
        words.characteristic(),
        "",
    ];
    let mut columns = [Width::default(); 7];
    for (index, heading) in headings.iter().enumerate() {
        let pad = if index == 1 {
            2.0 * ROLE_X
        } else {
            2.0 * CELL_X
        };
        let whole = head_text(&painter, heading, palette.ink_faint).width();
        let least = if index == 3 || index == 4 {
            longest_word(&painter, heading)
        } else {
            whole
        };
        columns[index].take(least + pad, whole + pad);
    }
    let dash = Text::new(&painter, "–", Face::Body, size::BODY, 0.0, palette.ink).width();
    let role_select = select_width(&painter, &role_names, SPACE[1]);
    #[expect(
        clippy::items_after_statements,
        reason = "what each row was laid out with, beside the reckoning that uses it"
    )]
    struct Laid {
        options: Vec<String>,
        chosen: usize,
        values: Vec<String>,
        tach_width: f32,
        spin: Option<(Spin, Option<f64>)>,
        acts: Vec<(&'static str, bool, Did)>,
        acts_width: f32,
        stored: Option<Calibration>,
    }
    let mut laid: Vec<Laid> = Vec::new();
    for port in &ports {
        let name = state
            .setup
            .names
            .get(&port.control.id)
            .map(|name| name.trim())
            .filter(|name| !name.is_empty())
            .map_or_else(|| machine.display_name(port.control), str::to_owned);
        let name_width =
            Text::new(&painter, &name, Face::Body, size::BODY, 0.0, palette.ink).width();
        let sub_width = Text::new(
            &painter,
            &short(&port.control.id),
            Face::Mono,
            size::SMALL,
            0.0,
            palette.ink,
        )
        .width()
            + Text::new(
                &painter,
                &format!(" · {}", state_word(port.state, words)),
                Face::Body,
                size::SMALL,
                0.0,
                palette.ink,
            )
            .width();
        let head = HEAD_LEAST.max(size::BODY + SPACE[3] + name_width.max(sub_width));
        // The line under the name wraps; the head is never narrower than
        // 12 em.
        columns[0].take(HEAD_LEAST + 2.0 * CELL_X, head + 2.0 * CELL_X);
        let role = if matches!(port.state, PortState::ReadOnly | PortState::Card) {
            dash
        } else {
            role_select
        };
        columns[1].take(role + 2.0 * ROLE_X, role + 2.0 * ROLE_X);
        let mut options: Vec<String> = Vec::new();
        let mut values: Vec<String> = Vec::new();
        if port.proposed.is_empty() {
            options.push(words.choose_tachometer().to_owned());
            values.push(String::new());
        }
        for sensor in &speeds {
            options.push(option_label(port, sensor, words));
            values.push(sensor.id.clone());
        }
        let chosen = values
            .iter()
            .position(|value| *value == port.tachometer)
            .unwrap_or(0);
        let spin = spin_for(port, model);
        let spin_width = spin.map_or(0.0, |(spin, rpm)| {
            Text::new(
                &painter,
                &words.spin_mark(spin, rpm),
                Face::Body,
                size::NOTE,
                0.0,
                palette.ink,
            )
            .width()
        });
        let tach_width = match port.state {
            PortState::ReadOnly => dash,
            PortState::Card => {
                let named = speeds
                    .iter()
                    .find(|sensor| sensor.id == port.tachometer)
                    .map_or_else(|| "–".to_owned(), |sensor| sensor_label(sensor));
                Text::new(&painter, &named, Face::Body, size::BODY, 0.0, palette.ink).width()
            }
            _ => select_width(&painter, &options, SPACE[2]),
        }
        .max(spin_width);
        columns[2].take(tach_width + 2.0 * CELL_X, tach_width + 2.0 * CELL_X);
        let stored = (port.state == PortState::Measured)
            .then(|| {
                state
                    .calibrations
                    .stored(&port.control.id, machine.config)
                    .cloned()
            })
            .flatten();
        for (column, value) in [
            (3, stored.as_ref().map(|kept| kept.start)),
            (4, stored.as_ref().map(|kept| kept.stop)),
        ] {
            let text = value.map_or_else(
                || "–".to_owned(),
                |value| format!("{value:.0} {}", words.si_percent()),
            );
            let wide = Text::new(&painter, &text, Face::Mono, size::BODY, 0.0, palette.ink).width();
            columns[column].take(wide + 2.0 * CELL_X, wide + 2.0 * CELL_X);
        }
        let spark_width = if stored.is_some() { SPARK_W } else { dash };
        columns[5].take(spark_width + 2.0 * CELL_X, spark_width + 2.0 * CELL_X);
        let acts = actions(port, busy, words);
        let acts_width = acts
            .iter()
            .map(|(word, _, _)| button_size(&painter, word, Look::Small).x)
            .sum::<f32>()
            + crate::shell::gaps(acts.len(), SPACE[2]);
        columns[6].take(acts_width + 2.0 * CELL_X, acts_width + 2.0 * CELL_X);
        laid.push(Laid {
            options,
            chosen,
            values,
            tach_width,
            spin,
            acts,
            acts_width,
            stored,
        });
    }
    // Wider than its panel, the table scrolls sideways inside the panel's
    // edge rather than squeezing (`scroll.rs`):
    // its columns at their least, the edge standing, and the scroll bar's
    // strip under the last row and inside the lower edge.
    let shown_width = width - 2.0;
    let widths = share(&columns, shown_width);
    let inner_width = widths.iter().sum::<f32>().max(shown_width);
    let table_id = Id::NULL.with("setup ports");
    let high = ui
        .data(|data| data.get_temp::<f32>(table_id.with("high")))
        .unwrap_or(0.0);
    let scroller = Scroller::kept(
        ui,
        table_id,
        Rect::from_min_size(
            pos2(left + 1.0, y),
            vec2(shown_width, (high - 1.0).max(0.0)),
        ),
        inner_width,
        Axis::Across,
        &mut state.focus,
    );
    let (outer, outer_left) = (ui, left);
    let sideways = scroll::inside(
        ui,
        table_id.with("box"),
        Rect::from_min_max(
            pos2(left + 1.0, ui.clip_rect().min.y),
            pos2(left + 1.0 + shown_width, ui.clip_rect().max.y),
        ),
    );
    let ui = &sideways;
    let painter = ui.painter().clone();
    let left = left - scroller.offset();
    let starts: Vec<f32> = widths
        .iter()
        .scan(left + 1.0, |x, wide| {
            let at = *x;
            *x += wide;
            Some(at)
        })
        .collect();

    let table_top = y;
    let ground = panel::ground(ui);
    // The heading row, its lines on the foot of the row.
    let head_rows: Vec<Vec<Text>> = headings
        .iter()
        .enumerate()
        .map(|(index, heading)| {
            let pad = if index == 1 {
                2.0 * ROLE_X
            } else {
                2.0 * CELL_X
            };
            if index == 3 || index == 4 {
                head_lines(&painter, heading, widths[index] - pad, palette.ink_faint)
            } else {
                vec![head_text(&painter, heading, palette.ink_faint)]
            }
        })
        .collect();
    let small_line = line(size::SMALL);
    #[expect(clippy::cast_precision_loss, reason = "a line or two")]
    let head_height =
        2.0 * HEAD_Y + head_rows.iter().map(Vec::len).max().unwrap_or(1) as f32 * small_line;
    panel::head(
        ui,
        Some(ground),
        left + 1.0,
        inner_width,
        y + 1.0,
        y + 1.0 + head_height,
        palette,
    );
    // `panel::head` used the ground: the card's own is set over it below.
    let ground = panel::ground(ui);
    for (index, lines) in head_rows.iter().enumerate() {
        let pad = if index == 1 { ROLE_X } else { CELL_X };
        #[expect(clippy::cast_precision_loss, reason = "a line or two")]
        let mut line_y =
            y + 1.0 + HEAD_Y + head_height - 2.0 * HEAD_Y - lines.len() as f32 * small_line;
        for text in lines {
            let x = if index == 3 || index == 4 {
                starts[index] + widths[index] - pad - text.width()
            } else {
                starts[index] + pad
            };
            text.paint_in_line(&painter, pos2(x, line_y), small_line);
            line_y += small_line;
        }
    }
    // Half the line under the heading row is its own in the collapsed
    // borders of the table.
    y += 1.0 + head_height + 0.5;

    let note_texts: Vec<NoteTexts> = ports
        .iter()
        .map(|port| {
            let sensor_name = |id: &str| {
                speeds
                    .iter()
                    .find(|sensor| sensor.id == id)
                    .map_or_else(|| id.to_owned(), |sensor| sensor_label(sensor))
            };
            NoteTexts {
                now: run.as_ref().and_then(|run| run.duty).map_or_else(
                    || words.calibration_starting().to_owned(),
                    |duty| words.measuring_at(duty, run.as_ref().and_then(|run| run.rpm)),
                ),
                held: if port.state == PortState::Card {
                    words.card_port_why(f64::from(port.control.min_duty))
                } else {
                    words.read_only_port_why().to_owned()
                },
                pump: words.pump_not_measured().to_owned(),
                failed: port
                    .failure
                    .as_ref()
                    .map(|failure| failure_text(failure, words))
                    .unwrap_or_default(),
                failed_why: words.failed_why().to_owned(),
                identifying: words
                    .identifying_at(state.identifications.run.as_ref().and_then(|run| run.duty)),
                identified: port
                    .identified
                    .as_ref()
                    .filter(|_| port.state != PortState::Skipped)
                    .map(|run| {
                        (
                            describe(run, &sensor_name, words),
                            identify::clearest(Some(run)).is_some(),
                        )
                    }),
                missing: words.no_tachometer_chosen().to_owned(),
            }
        })
        .collect();

    for (index, port) in ports.iter().enumerate() {
        let lay = &laid[index];
        let id = Id::NULL.with(("setup port", &port.control.id));
        let row_top = y;
        let tinted = port.state == PortState::Measuring || port.identifying;
        // The mark is a tip: its dotted line a pixel under its words.
        let spin_line = lay.spin.map_or(0.0, |_| SPACE[0] + line(size::NOTE) + 1.0);
        let tach_high = match port.state {
            PortState::ReadOnly | PortState::Card => line(size::BODY),
            _ => SELECT_HEIGHT,
        } + spin_line;
        let who_room = widths[0] - 2.0 * CELL_X - size::BODY - SPACE[3];
        let name = state
            .setup
            .names
            .get(&port.control.id)
            .map(|name| name.trim())
            .filter(|name| !name.is_empty())
            .map_or_else(|| machine.display_name(port.control), str::to_owned);
        // A failed row is in the colour of caution as a whole; only what has a
        // colour of its own keeps it.
        let row_ink = if port.state == PortState::Failed {
            palette.warn
        } else {
            palette.ink
        };
        let name_ink = if matches!(port.state, PortState::Skipped | PortState::ReadOnly) {
            palette.ink_dim
        } else {
            row_ink
        };
        let (name_lines, name_high) =
            paragraph(&painter, &name, Face::Body, size::BODY, name_ink, who_room);
        let short_id = short(&port.control.id);
        let rest = format!("· {}", state_word(port.state, words));
        // The row's head as a screen reader reads it: the name, then the
        // identifier and the state under it.
        let row_head = format!("{name} {short_id} {rest}");
        let sub_lines = flow(
            &painter,
            &[
                Piece {
                    text: &short_id,
                    face: Face::Mono,
                    colour: palette.ink_faint,
                },
                Piece {
                    text: &rest,
                    face: Face::Body,
                    colour: palette.ink_faint,
                },
            ],
            size::SMALL,
            who_room,
        );
        #[expect(clippy::cast_precision_loss, reason = "a line or two")]
        let who_high = name_high + line(size::SMALL) * sub_lines.len() as f32;
        let content = who_high
            .max(SELECT_HEIGHT)
            .max(tach_high)
            .max(if lay.stored.is_some() { SPARK_H } else { 0.0 });
        let row_height = 1.0 + 2.0 * CELL_Y + content;
        let note_lines = if noted(port) {
            flow(
                &painter,
                &note_runs(port, &note_texts[index], palette),
                size::NOTE,
                inner_width - NOTE_INDENT - CELL_X,
            )
        } else {
            Vec::new()
        };
        let pump_asked = port.state == PortState::Failed
            && pump_not_ruled_out(
                port.failure
                    .as_ref()
                    .and_then(|failure| failure.refusal.as_ref()),
            );
        let rule_out_failure = state
            .calibrations
            .rule_out_failures
            .get(&port.control.id)
            .cloned();
        let note_room = inner_width - NOTE_INDENT - CELL_X;
        let (pump_lines, pump_high) = paragraph(
            &painter,
            words.pump_ruled_out_why(),
            Face::Body,
            size::NOTE,
            palette.ink_dim,
            note_room,
        );
        let failure_said = rule_out_failure
            .as_ref()
            .map(|failure| {
                words.floor_refusal(
                    &failure.said(),
                    &warnings_said(&crate::curves::editor::issues_of(failure), &locale),
                )
            })
            // Without the right the answer is the command line's, run
            // elevated, and the place of its failure says so before anybody
            // presses (ADR-0263).
            .or_else(|| (!manage).then(|| words.needs_manage_no_pump().to_owned()));
        let (failure_lines, failure_high) =
            failure_said.as_deref().map_or((Vec::new(), 0.0), |said| {
                paragraph(
                    &painter,
                    said,
                    Face::Body,
                    size::NOTE,
                    palette.warn,
                    note_room,
                )
            });
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        let flowed = line(size::NOTE) * note_lines.len() as f32;
        let ruled = if pump_asked {
            SPACE[1]
                + pump_high
                + SPACE[1]
                + button_size(&painter, words.pump_ruled_out_confirm(), Look::Small).y
                + if failure_high > 0.0 {
                    SPACE[1] + failure_high
                } else {
                    0.0
                }
        } else {
            0.0
        };
        let note_height = if noted(port) {
            flowed + ruled + CELL_Y
        } else {
            0.0
        };
        if tinted {
            painter.rect_filled(
                Rect::from_min_size(
                    pos2(left + 1.0, row_top),
                    vec2(inner_width, row_height + note_height),
                ),
                0.0,
                // A background, `Canvas` in a contrast theme
                // (`Palette::tint`).
                palette.tint(
                    mix_oklab(palette.accent, 0.07, palette.bg_panel),
                    palette.bg_panel,
                ),
            );
        }
        painter.rect_filled(
            snapped(
                ui,
                Rect::from_min_size(pos2(left + 1.0, row_top), vec2(inner_width, 1.0)),
            ),
            0.0,
            palette.line_soft,
        );
        let middle = row_top + 1.0 + CELL_Y + content / 2.0;
        // The port: its glyph, its name, its identifier and its state.
        let mark_colour = match port.state {
            PortState::Measured => palette.good,
            PortState::Measuring => palette.accent,
            PortState::Failed => palette.warn,
            _ if port.identifying => palette.accent,
            _ => palette.ink_faint,
        };
        let who_top = middle - who_high / 2.0;
        let x0 = starts[0] + CELL_X;
        icons::paint(
            ui,
            mark(port.state),
            Rect::from_min_size(
                pos2(x0, who_top + 0.2 * size::BODY),
                vec2(size::BODY, size::BODY),
            ),
            mark_colour,
        );
        let name_x = x0 + size::BODY + SPACE[3];
        paint(&painter, &name_lines, pos2(name_x, who_top), size::BODY);
        paint_flow(
            &painter,
            &sub_lines,
            pos2(name_x, who_top + name_high),
            size::SMALL,
        );
        // The whole identifier behind a shortened one.
        if let Some((first, _)) = sub_lines.first().and_then(|pieces| pieces.first()) {
            let full = (short_id != port.control.id).then_some(port.control.id.as_str());
            hint::around(
                ui,
                id.with(("whole id", port.control.id.as_str())),
                Rect::from_min_size(
                    pos2(name_x, who_top + name_high),
                    vec2(first.width(), line(size::SMALL)),
                ),
                full,
                palette,
                state,
            );
        }
        // The role.
        if matches!(port.state, PortState::ReadOnly | PortState::Card) {
            Text::new(&painter, "–", Face::Body, size::BODY, 0.0, row_ink).paint_in_line(
                &painter,
                pos2(starts[1] + ROLE_X, middle - line(size::BODY) / 2.0),
                line(size::BODY),
            );
        } else {
            let chosen = port
                .role
                .and_then(|role| ROLES.iter().position(|each| *each == role))
                .map_or(0, |at| at + 1);
            let place = Rect::from_min_size(
                pos2(starts[1] + ROLE_X, middle - SELECT_HEIGHT / 2.0),
                vec2(role_select, SELECT_HEIGHT),
            );
            if let Some(picked) = select::show_kept_as(
                ui,
                id.with("role"),
                place,
                &Select {
                    names: &role_names,
                    chosen,
                    enabled: !state.setup.taking_off(&port.control.id),
                    groups: &[],
                },
                palette,
                &mut state.focus,
                select::Look {
                    font: size::BODY,
                    behind: None,
                },
            ) {
                did.push(Did::Role(
                    port.control.id.clone(),
                    picked.checked_sub(1).and_then(|at| ROLES.get(at).copied()),
                ));
            }
            // Named by the column's head and the row's, not by the text read
            // before it.
            crate::shell::access::named(
                ui,
                id.with("role"),
                &format!("{} {row_head}", words.role()),
            );
        }
        // What it is measured by, and whether its fan turns now.
        let tach_top = middle - tach_high / 2.0;
        let x2 = starts[2] + CELL_X;
        match port.state {
            PortState::ReadOnly => {
                Text::new(&painter, "–", Face::Body, size::BODY, 0.0, row_ink).paint_in_line(
                    &painter,
                    pos2(x2, tach_top),
                    line(size::BODY),
                );
            }
            PortState::Card => {
                let named = speeds
                    .iter()
                    .find(|sensor| sensor.id == port.tachometer)
                    .map_or_else(|| "–".to_owned(), |sensor| sensor_label(sensor));
                Text::new(&painter, &named, Face::Body, size::BODY, 0.0, row_ink).paint_in_line(
                    &painter,
                    pos2(x2, tach_top),
                    line(size::BODY),
                );
            }
            _ => {
                let enabled = port.state != PortState::Measuring && !port.identifying;
                let place = Rect::from_min_size(
                    pos2(x2, tach_top),
                    vec2(
                        lay.tach_width
                            .max(select_width(&painter, &lay.options, SPACE[2])),
                        SELECT_HEIGHT,
                    ),
                );
                if let Some(picked) = select::show_kept_as(
                    ui,
                    id.with("tachometer"),
                    place,
                    &Select {
                        names: &lay.options,
                        chosen: lay.chosen,
                        enabled,
                        groups: &[],
                    },
                    palette,
                    &mut state.focus,
                    select::Look {
                        font: size::BODY,
                        behind: Some(palette.bg_panel),
                    },
                ) && let Some(value) = lay.values.get(picked)
                {
                    did.push(Did::Tachometer(port.control.id.clone(), value.clone()));
                }
                // As the role's.
                crate::shell::access::named(
                    ui,
                    id.with("tachometer"),
                    &format!("{} {row_head}", words.measured_by()),
                );
            }
        }
        if let Some((spin, rpm)) = lay.spin {
            let colour = if spin == Spin::Turns {
                palette.good
            } else {
                palette.warn
            };
            let mark = Text::new(
                &painter,
                &words.spin_mark(spin, rpm),
                Face::Body,
                size::NOTE,
                0.0,
                colour,
            );
            let top = tach_top + tach_high - spin_line + SPACE[0];
            // Why it is marked so.
            hint::show(
                ui,
                id.with(("spin", port.control.id.as_str())),
                &mark,
                x2,
                top + mark.baseline_in(line(size::NOTE)),
                line(size::NOTE),
                Some(words.spin_why(spin)),
                palette,
                state,
            );
        }
        // The start, the stop and the characteristic.
        for (column, value) in [
            (3, lay.stored.as_ref().map(|kept| kept.start)),
            (4, lay.stored.as_ref().map(|kept| kept.stop)),
        ] {
            let text = value.map_or_else(
                || "–".to_owned(),
                |value| format!("{value:.0} {}", words.si_percent()),
            );
            let face = if value.is_some() {
                Face::Mono
            } else {
                Face::Body
            };
            let laid_text = Text::new(&painter, &text, face, size::BODY, 0.0, row_ink);
            laid_text.paint_in_line(
                &painter,
                pos2(
                    starts[column] + widths[column] - CELL_X - laid_text.width(),
                    middle - line(size::BODY) / 2.0,
                ),
                line(size::BODY),
            );
        }
        match &lay.stored {
            Some(stored) => spark(
                &painter,
                pos2(starts[5] + CELL_X, middle - SPARK_H / 2.0),
                stored,
                palette,
            ),
            None => Text::new(&painter, "–", Face::Body, size::BODY, 0.0, row_ink).paint_in_line(
                &painter,
                pos2(starts[5] + CELL_X, middle - line(size::BODY) / 2.0),
                line(size::BODY),
            ),
        }
        // The actions, at the right end.
        let mut x = starts[6] + widths[6] - CELL_X - lay.acts_width;
        for (word, enabled, then) in &lay.acts {
            let size_of = button_size(&painter, word, Look::Small);
            if button(
                ui,
                id.with(*word),
                pos2(x, middle - size_of.y / 2.0),
                word,
                Look::Small,
                *enabled,
                palette,
                state,
            ) {
                did.push(then.clone());
            }
            x += size_of.x + SPACE[2];
        }
        y += row_height;
        // The note under the row, without a line between the two.
        if noted(port) {
            let note_x = left + 1.0 + NOTE_INDENT;
            let mut note_y = y + paint_flow(&painter, &note_lines, pos2(note_x, y), size::NOTE);
            if pump_asked {
                note_y += SPACE[1];
                note_y += paint(&painter, &pump_lines, pos2(note_x, note_y), size::NOTE) + SPACE[1];
                let confirm = words.pump_ruled_out_confirm();
                let enabled = !busy && state.calibrations.ruling_out.is_none();
                if button(
                    ui,
                    id.with("ruled out"),
                    pos2(note_x, note_y),
                    confirm,
                    Look::Small,
                    enabled,
                    palette,
                    state,
                ) {
                    did.push(Did::RuleOut(port.control.id.clone()));
                }
                note_y += button_size(&painter, confirm, Look::Small).y;
                if failure_high > 0.0 {
                    note_y += SPACE[1];
                    // The failure is an alert.
                    crate::shell::access::live(
                        ui,
                        Rect::from_min_size(pos2(note_x, note_y), vec2(note_room, failure_high)),
                        crate::shell::access::Tone::Alert,
                    );
                    paint(&painter, &failure_lines, pos2(note_x, note_y), size::NOTE);
                }
            }
            y += note_height;
        }
    }
    y += scroll::reserved(inner_width, shown_width, 0.0);
    y += 1.0;
    let _ = scroller.end(ui, palette, &mut state.focus);
    let (ui, left) = (outer, outer_left);
    let painter = ui.painter().clone();
    ui.data_mut(|data| data.insert_temp(table_id.with("high"), y - table_top));
    panel::frame(
        ui,
        ground,
        Rect::from_min_size(pos2(left, table_top), vec2(width, y - table_top)),
        palette,
    );

    // Said once for every choice of role and every "Erkennen".
    if ports
        .iter()
        .any(|port| !matches!(port.state, PortState::ReadOnly | PortState::Card))
    {
        y += STAGE_GAP;
        y += say(
            &painter,
            words.role_why(),
            Face::Body,
            size::NOTE,
            palette.ink_faint,
            left,
            y,
            width,
        );
        // What taking a pump's role off takes here (ADR-0225,
        // ADR-0263): Windows asks once, and the role is off at once.
        if ports.iter().any(pump_held) {
            y += SPACE[1];
            y += say(
                &painter,
                words.needs_manage_pump_role(),
                Face::Body,
                size::NOTE,
                palette.ink_faint,
                left,
                y,
                width,
            );
        }
        // Where the role "CPU" is taken off a port nobody allowed or forbade
        // to stand still: stored as "may not", its fan keeps turning
        // (ADR-0271).
        if ports.iter().any(|port| {
            !matches!(port.state, PortState::ReadOnly | PortState::Card)
                && machine.keeps_turning(&port.control.id, port.role)
        }) {
            y += SPACE[1];
            y += say(
                &painter,
                words.role_cpu_keeps_turning(),
                Face::Body,
                size::NOTE,
                palette.ink_faint,
                left,
                y,
                width,
            );
        }
        // Why the role "Pumpe" did not come off, where it did not: the port
        // stays a pump (ADR-0263). An alert as it appears.
        if let Some((control, code)) = &state.setup.pump_off_refused
            && ports.iter().any(|port| &port.control.id == control)
        {
            let said = words.floor_refusal(&code.to_string(), "");
            let (lines, high) =
                paragraph(&painter, &said, Face::Body, size::NOTE, palette.warn, width);
            y += SPACE[1];
            crate::shell::access::live(
                ui,
                Rect::from_min_size(pos2(left, y), vec2(width, high)),
                crate::shell::access::Tone::Alert,
            );
            y += paint(&painter, &lines, pos2(left, y), size::NOTE);
        }
    }
    if ports.iter().any(offers_identify) {
        y += STAGE_GAP;
        y += say(
            &painter,
            words.identify_why(),
            Face::Body,
            size::NOTE,
            palette.ink_faint,
            left,
            y,
            width,
        );
    }

    // "Welcher Lüfter dreht gerade?", and the curve of the run beside it.
    if let Some(port) = state.setup.asking(&ports) {
        y += STAGE_GAP;
        let control = port.control.id.clone();
        if state
            .setup_page
            .name
            .as_ref()
            .is_none_or(|(of, _)| *of != control)
        {
            let given = state.setup.names.get(&control).cloned().unwrap_or_default();
            state.setup_page.name = Some((control.clone(), given));
        }
        let two = two_columns(ui);
        let measuring = port.state == PortState::Measuring
            && run
                .as_ref()
                .is_some_and(|run| run.control == control && run.state != RunState::Refused);
        let column = if two {
            (width - look::GAP) / 2.0
        } else {
            width
        };
        let head = 2.0 + 2.0 * SPACE[3] + line(size::TEXT);
        let body = column - 2.0 - 2.0 * SPACE[5];
        // The question's panel.
        let why = words.which_fan_why(
            &port.control.name,
            port.state == PortState::Measuring || port.identifying,
        );
        let (ask_lines, ask_high) = paragraph(
            &painter,
            &why,
            Face::Body,
            size::BODY,
            palette.ink_dim,
            body,
        );
        let label = Text::new(
            &painter,
            words.fan_name(),
            Face::Body,
            size::BODY,
            0.0,
            palette.ink_dim,
        );
        let field_x = label.width() + SPACE[4];
        let field_height = 2.0 * (SPACE[1] + 1.0) + line(size::BODY);
        let (later_lines, later_high) = paragraph(
            &painter,
            words.names_later(),
            Face::Body,
            size::NOTE,
            palette.ink_faint,
            body - field_x,
        );
        let again = button_size(&painter, words.spin_again(), Look::Plain);
        let hint_room = body - again.x - SPACE[4];
        let again_inline = hint_room >= 16.0 * size::BODY;
        let (again_lines, again_high) = paragraph(
            &painter,
            words.spin_again_why(),
            Face::Body,
            size::NOTE,
            palette.ink_faint,
            if again_inline { hint_room } else { body },
        );
        let again_height = if again_inline {
            again.y.max(again_high)
        } else {
            again.y + SPACE[1] + again_high
        };
        let ask_height = head
            + 2.0 * SPACE[5]
            + ask_high
            + SPACE[4]
            + field_height
            + SPACE[1]
            + later_high
            + SPACE[4]
            + again_height
            + 1.0;
        let ground = panel::ground(ui);
        panel_head(ui, left, y, column, None, words.which_fan(), palette);
        let x = left + 1.0 + SPACE[5];
        let mut at = y + head + SPACE[5];
        at += paint(&painter, &ask_lines, pos2(x, at), size::BODY) + SPACE[4];
        label.paint_in_line(
            &painter,
            pos2(x, at + (field_height - line(size::BODY)) / 2.0),
            line(size::BODY),
        );
        if let Some((of, text)) = state.setup_page.name.as_mut() {
            let field_id = Id::NULL.with(("setup name", of.as_str()));
            let field =
                Rect::from_min_size(pos2(x + field_x, at), vec2(body - field_x, field_height));
            let typed = text_field::show_sized(
                ui,
                field_id,
                field,
                text,
                64,
                None,
                size::BODY,
                palette,
                &mut state.focus,
            );
            // The names offered under it.
            let taken = suggestions::show(
                ui,
                field_id,
                field,
                text,
                &words.fan_name_suggestions(),
                typed.changed,
                size::BODY,
                palette,
            );
            if typed.changed || taken {
                did.push(Did::Name(of.clone(), text.clone()));
            }
        }
        at += field_height + SPACE[1];
        at += paint(&painter, &later_lines, pos2(x + field_x, at), size::NOTE) + SPACE[4];
        let button_top = if again_inline {
            at + (again_height - again.y) / 2.0
        } else {
            at
        };
        if button(
            ui,
            Id::NULL.with("setup spin again"),
            pos2(x, button_top),
            words.spin_again(),
            Look::Plain,
            !busy,
            palette,
            state,
        ) {
            did.push(Did::SpinAgain);
        }
        if again_inline {
            paint(
                &painter,
                &again_lines,
                pos2(
                    x + again.x + SPACE[4],
                    at + (again_height - again_high) / 2.0,
                ),
                size::NOTE,
            );
        } else {
            paint(
                &painter,
                &again_lines,
                pos2(x, at + again.y + SPACE[1]),
                size::NOTE,
            );
        }
        let ask_rect = Rect::from_min_size(pos2(left, y), vec2(column, ask_height));
        panel::frame(ui, ground, ask_rect, palette);
        super::panel_region(ui, words.which_fan(), ask_rect);
        painter.rect_stroke(
            snapped(ui, ask_rect),
            crate::shell::radius(look::RADIUS),
            Stroke::new(1.0, mix_oklab(palette.accent, 0.35, palette.line)),
            StrokeKind::Inside,
        );
        let mut tallest = ask_height;
        // The curve, only while it is measured.
        if measuring && let Some(run) = &run {
            let (plot_left, plot_top) = if two {
                (left + column + look::GAP, y)
            } else {
                (left, y + ask_height + look::GAP)
            };
            let plot = Plot {
                points: &run.points,
                duty: run.duty,
                result: None,
            };
            let plot_id = Id::NULL.with("setup plot");
            let plot_height =
                head + 2.0 * SPACE[5] + calibration_plot::height(ui, plot_id, body, &plot) + 1.0;
            let ground = panel::ground(ui);
            panel_head(
                ui,
                plot_left,
                plot_top,
                column,
                None,
                words.calibration_plot(),
                palette,
            );
            calibration_plot::show(
                ui,
                plot_id,
                pos2(plot_left + 1.0 + SPACE[5], plot_top + head + SPACE[5]),
                body,
                &plot,
                palette,
                words,
                &mut state.focus,
                &mut state.tips,
            );
            let plotted = Rect::from_min_size(pos2(plot_left, plot_top), vec2(column, plot_height));
            panel::frame(ui, ground, plotted, palette);
            super::panel_region(ui, words.calibration_plot(), plotted);
            tallest = if two {
                ask_height.max(plot_height)
            } else {
                ask_height + look::GAP + plot_height
            };
        }
        y += tallest;
    }

    let natural = y + look::GAP;
    let measure_first = pending > 0;
    let bar_parts = [
        Part::Button {
            id: "later",
            word: words.setup_later(),
            look: Look::Ghost,
            enabled: true,
            did: Did::Later,
        },
        Part::Hint(format!("{} {}", words.step2_hint(), words.skipped_why())),
        Part::Button {
            id: "measure",
            word: words.measure_all(),
            look: if measure_first {
                Look::Primary
            } else {
                Look::Plain
            },
            enabled: !busy && pending > 0,
            did: Did::MeasureAll,
        },
        Part::Button {
            id: "back",
            word: words.back(),
            look: Look::Plain,
            enabled: !busy,
            did: Did::Back,
        },
        Part::Button {
            id: "next",
            word: words.next(),
            look: if measure_first {
                Look::Plain
            } else {
                Look::Primary
            },
            enabled: Setup::can_continue_from_step_2(&ports, busy),
            did: Did::Forward,
        },
    ];
    did.extend(bar(ui, left, natural, width, &bar_parts, palette, state));
    (
        natural + bar_height(&painter, &bar_parts, width, palette) - top,
        did,
    )
}

#[cfg(test)]
mod tests {
    //! What a row says, in German and in English.

    use serde_json::json;

    use super::*;
    use crate::calibration::Calibrations;
    use crate::identify::Identifications;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    const FAN: &str = "lpc/nct6798d/fan/0";
    const PWM: &str = "lpc/nct6798d/pwm/0";

    fn control(id: &str, extra: &serde_json::Value) -> hwcockpit_ipc::ControlInfo {
        let mut value = json!({
            "id": id, "name": id, "min_duty": 0.0, "supports_zero": true,
            "stopping_needs_release": false, "writable": true,
        });
        if let (Some(base), Some(more)) = (value.as_object_mut(), extra.as_object()) {
            base.extend(more.clone());
        }
        serde_json::from_value(value).expect("control")
    }

    fn sensor(id: &str) -> hwcockpit_ipc::SensorInfo {
        serde_json::from_value(json!({ "id": id, "kind": "speed", "name": id, "unit": "rpm" }))
            .expect("sensor")
    }

    fn model_of(
        controls: Vec<hwcockpit_ipc::ControlInfo>,
        sensors: Vec<hwcockpit_ipc::SensorInfo>,
        now: Vec<Option<f64>>,
    ) -> Model {
        let controls = serde_json::to_value(controls).expect("controls");
        let layout = serde_json::from_value(
            json!({ "layout": 1, "sensors": &sensors, "controls": controls }),
        )
        .expect("layout");
        Model {
            connected: true,
            sensors,
            now,
            layout: Some(layout),
            ..Model::default()
        }
    }

    fn speech(language: &str) -> Speech {
        Speech::new(Locale::restore(Some(language), None, "de-DE"))
    }

    /// Whether a fan turns at a port, before anything is measured: by the
    /// sensor chosen, live, in German and in English.
    #[test]
    fn each_port_says_whether_its_fan_turns_now() {
        let fans = [
            "lpc/nct6798d/fan/0",
            "lpc/nct6798d/fan/2",
            "lpc/nct6798d/fan/3",
        ];
        let pwms = [
            "lpc/nct6798d/pwm/0",
            "lpc/nct6798d/pwm/2",
            "lpc/nct6798d/pwm/3",
        ];
        let model = model_of(
            pwms.iter()
                .zip(fans)
                .map(|(pwm, fan)| control(pwm, &json!({ "tachometer": fan })))
                .collect(),
            fans.iter().map(|fan| sensor(fan)).collect(),
            vec![Some(877.0), Some(0.0), None],
        );
        let machine = Machine::of(&model);
        let setup = Setup::default();
        let ports = setup.ports(
            &machine,
            &Calibrations::default(),
            &Identifications::default(),
        );
        let de = speech("de");
        let marks: Vec<String> = ports
            .iter()
            .filter_map(|port| spin_for(port, &model))
            .map(|(spin, rpm)| de.spin_mark(spin, rpm))
            .collect();
        assert_eq!(marks, ["dreht · 877 rpm", "steht · 0 rpm", "kein Messwert"]);
        let en = speech("en");
        assert_eq!(en.spin_mark(Spin::Turns, Some(1991.0)), "turns · 1,991 rpm");
        assert_eq!(en.spin_mark(Spin::Unread, None), "no reading");
        // The third port measured by the second fan's sensor reads that one.
        let mut setup = Setup::default();
        setup.choose_tachometer(pwms[2], fans[1]);
        let ports = setup.ports(
            &machine,
            &Calibrations::default(),
            &Identifications::default(),
        );
        assert_eq!(spin_for(&ports[2], &model), Some((Spin::Stands, Some(0.0))));
    }

    /// The speed sensor the hardware suggests is the chip's at a chip's
    /// output and the device's at a USB device's (ADR-0182).
    #[test]
    fn the_suggestion_is_the_chip_s_or_the_device_s() {
        let device = "hid/kraken-x/0/control/0";
        let device_fan = "hid/kraken-x/0/fan/0";
        let model = model_of(
            vec![
                control(PWM, &json!({ "tachometer": FAN })),
                control(device, &json!({ "tachometer": device_fan })),
            ],
            vec![sensor(FAN), sensor(device_fan)],
            vec![None, None],
        );
        let machine = Machine::of(&model);
        let ports = Setup::default().ports(
            &machine,
            &Calibrations::default(),
            &Identifications::default(),
        );
        let de = speech("de");
        let speeds = machine.speeds();
        assert!(
            option_label(&ports[0], speeds[0], &*de).contains(&format!("({})", de.suggested()))
        );
        let labelled = option_label(&ports[1], speeds[1], &*de);
        assert!(labelled.contains(&format!("({})", de.suggested_by_device())));
        assert_eq!(speech("en").suggested_by(device), "suggested by the device");
    }

    /// A graphics card's cooler is its card's: no role, no choice, nothing
    /// to press, not measured and not in the way of "Weiter".
    #[test]
    fn a_card_s_cooler_is_the_card_s() {
        let cooler = "gpu/nvidia/0/cooler/0";
        let cooler_fan = "gpu/nvidia/0/fan/0";
        for writable in [true, false] {
            let model = model_of(
                vec![
                    control(PWM, &json!({ "tachometer": FAN })),
                    control(
                        cooler,
                        &json!({ "name": "GPU Fan 1", "writable": writable, "min_duty": 41.0, "supports_zero": false, "tachometer": cooler_fan }),
                    ),
                ],
                vec![sensor(FAN), sensor(cooler_fan)],
                vec![Some(900.0), Some(1991.0)],
            );
            let machine = Machine::of(&model);
            let mut setup = Setup::default();
            let ports = setup.ports(
                &machine,
                &Calibrations::default(),
                &Identifications::default(),
            );
            assert_eq!(ports[1].state, PortState::Card);
            let de = speech("de");
            assert_eq!(state_word(ports[1].state, &*de), de.port_card());
            assert_eq!(
                de.card_port_why(41.0),
                "Keine Kalibrierung nötig – die Karte regelt ihren Lüfter selbst, Untergrenze 41 %."
            );
            assert_eq!(
                speech("en").card_port_why(41.0),
                "No calibration needed – the card controls its fan itself, lower limit 41 %."
            );
            assert_eq!(actions(&ports[1], false, &*de), Vec::new());
            assert_eq!(
                spin_for(&ports[1], &model),
                Some((Spin::Turns, Some(1991.0)))
            );
            assert_eq!(
                Setup::pending(&ports)
                    .iter()
                    .map(|port| port.control.id.as_str())
                    .collect::<Vec<_>>(),
                [PWM]
            );
            setup.skip(PWM);
            let ports = setup.ports(
                &machine,
                &Calibrations::default(),
                &Identifications::default(),
            );
            assert!(Setup::can_continue_from_step_2(&ports, false));
        }
    }

    /// "says the card's sensor was suggested by the device, not by a chip":
    /// a graphics card's cooler is a
    /// device's output, and the board's chip a chip's.
    #[test]
    fn the_card_s_sensor_was_suggested_by_the_device_not_by_a_chip() {
        let de = speech("de");
        assert_eq!(
            de.suggested_by("gpu/nvidia/0/cooler/0"),
            de.suggested_by_device()
        );
        assert_eq!(de.suggested_by(PWM), de.suggested());
    }

    /// "marks each fan as turning, standing or unread, and the card's cooler
    /// as the card's": the four marks of
    /// three board ports and the card's cooler in English, the card's state
    /// and its sentence, and no German in any of them.
    #[test]
    fn marks_each_fan_and_the_card_s_cooler_in_english() {
        let fans = [
            "lpc/nct6798d/fan/0",
            "lpc/nct6798d/fan/2",
            "lpc/nct6798d/fan/3",
        ];
        let pwms = [
            "lpc/nct6798d/pwm/0",
            "lpc/nct6798d/pwm/2",
            "lpc/nct6798d/pwm/3",
        ];
        let cooler = "gpu/nvidia/0/cooler/0";
        let cooler_fan = "gpu/nvidia/0/fan/0";
        let mut controls: Vec<_> = pwms
            .iter()
            .zip(fans)
            .map(|(pwm, fan)| control(pwm, &json!({ "tachometer": fan })))
            .collect();
        controls.push(control(
            cooler,
            &json!({ "name": "GPU Fan 1", "min_duty": 41.0, "supports_zero": false, "tachometer": cooler_fan }),
        ));
        let model = model_of(
            controls,
            fans.iter()
                .chain(std::iter::once(&cooler_fan))
                .map(|fan| sensor(fan))
                .collect(),
            vec![Some(877.0), Some(0.0), None, Some(1991.0)],
        );
        let machine = Machine::of(&model);
        let ports = Setup::default().ports(
            &machine,
            &Calibrations::default(),
            &Identifications::default(),
        );
        let en = speech("en");
        let marks: Vec<String> = ports
            .iter()
            .filter_map(|port| spin_for(port, &model))
            .map(|(spin, rpm)| en.spin_mark(spin, rpm))
            .collect();
        assert_eq!(
            marks,
            [
                "turns · 877 rpm",
                "stands · 0 rpm",
                "no reading",
                "turns · 1,991 rpm"
            ]
        );
        assert_eq!(ports[3].state, PortState::Card);
        assert_eq!(state_word(ports[3].state, &*en), en.port_card());
        assert_eq!(
            en.card_port_why(41.0),
            "No calibration needed – the card controls its fan itself, lower limit 41 %."
        );
        let german = ['ä', 'ö', 'ü', 'Ä', 'Ö', 'Ü', 'ß', '„'];
        for spin in [Spin::Turns, Spin::Stands, Spin::Unread] {
            for said in [en.spin_mark(spin, Some(0.0)), en.spin_why(spin).to_owned()] {
                assert!(!said.contains(german), "{said}");
            }
        }
        assert!(!en.port_card().contains(german));
        assert_eq!(en.suggested_by(cooler), "suggested by the device");
    }

    /// A port refused for want of an answer about a pump offers that answer,
    /// and an answer not stored is said in the warning's words.
    #[test]
    fn a_port_refused_for_a_pump_offers_the_answer() {
        let model = model_of(
            vec![control(PWM, &json!({ "tachometer": FAN }))],
            vec![sensor(FAN)],
            vec![None],
        );
        let machine = Machine::of(&model);
        let mut setup = Setup::default();
        setup.failed.insert(
            PWM.to_owned(),
            PortFailure {
                problem: None,
                refusal: Some(crate::bridge::Failure {
                    data: Some(json!({ "reason": "pump_not_ruled_out" })),
                    ..crate::bridge::Failure::of(crate::bridge::FailureCode::Unsupported)
                }),
            },
        );
        let ports = setup.ports(
            &machine,
            &Calibrations::default(),
            &Identifications::default(),
        );
        assert_eq!(ports[0].state, PortState::Failed);
        assert!(noted(&ports[0]));
        assert!(pump_not_ruled_out(
            ports[0]
                .failure
                .as_ref()
                .and_then(|failure| failure.refusal.as_ref())
        ));
        let de = speech("de");
        let refused = crate::bridge::Failure::of(crate::bridge::FailureCode::Unauthorized);
        assert_eq!(
            de.store_refusal(&refused.code.to_string(), ""),
            de.save_problem("unauthorized")
        );
    }
}
