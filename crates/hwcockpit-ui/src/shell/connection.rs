// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the window says while it has no connection to the service, in a banner
//! with the two things to copy and its buttons.
//!
//! In that order: why there is no connection and what that means for the
//! fans, since when, how old what is on screen is, that the window comes
//! back by itself, and what to do - "Dienst starten" where the service's
//! pipe could not be opened, the ways by hand, and where the service writes
//! its log.
//!
//! Laid out by hand, as the frame is: the panel's boxes were measured in
//! the mock on 2026-10-30 (`--mock-scenario=offline` at 1240 by 760, after
//! the outage and after a press under `--mock-start=failed`), and every one
//! came out as the rules below put it.
//!
//! A copy says "Kopiert." in a toast. To a screen reader
//! the reason and what it means for the fans are an alert, said as the
//! panel appears and again only where the reason changes, the clock and the
//! retries outside it; what came of a start is a status; and the start
//! button is described by the line that Windows will ask and by that
//! outcome.

use egui::{
    CornerRadius, CursorIcon, Painter, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

use super::focus::{Ring, activated};
use super::icons::{self, Icon};
use super::snapped;
use super::starting::{Outcome, Phase, Place};
use super::state::State;
use super::text::{Face, Text, baseline_in, line_height, wrapped};
use super::toasts::ToastKind;
use crate::bridge::{FailureCode, RETRY_AFTER};
use crate::look::{self, Palette, size};
use crate::model::Model;
use crate::words::Words;

/// The Windows service, by the name it is registered under, which the
/// services console lists and `sc` takes (`SERVICE` in the panel).
const SERVICE: &str = "HardwareCockpit";

/// The command that starts it from an elevated prompt.
const START_COMMAND: &str = "sc start HardwareCockpit";

/// The banner's left edge, and its other edges.
const EDGE_LEFT: f32 = 3.0;
const EDGE: f32 = 1.0;

/// How far a glyph standing in a line hangs under its baseline, in ems.
const ICON_DROP: f32 = 0.14;

/// The corner of the panel's buttons.
const BUTTON_RADIUS: f32 = 4.0;

/// Whether starting the service is the way out at all: not where the
/// service runs and speaks another version (`startable`).
fn startable(problem: Option<FailureCode>) -> bool {
    problem != Some(FailureCode::ProtocolMismatch)
}

/// Whether the window offers to start the service itself: where its pipe
/// could not be opened, and for no other reason (`offered`).
fn offered(problem: Option<FailureCode>) -> bool {
    problem == Some(FailureCode::Unreachable)
}

/// Where the log is, and the sentence that goes with it (`log`): the
/// default place before the service has ever described itself, the folder
/// it named, or nothing where it said it writes none.
fn log(model: &Model, words: &dyn Words) -> Option<(&'static str, String)> {
    match &model.info {
        None => Some((
            words.connection_log_default(),
            crate::logs::DEFAULT_LOG_FOLDER.to_owned(),
        )),
        Some(info) => info
            .logging
            .directory
            .clone()
            .map(|folder| (words.connection_log(), folder)),
    }
}

/// What came of the last press, as a sentence, and whether it is quiet: a
/// declined prompt is somebody's answer and not a fault (`outcome`).
fn outcome_said(outcome: Outcome, log: bool, words: &dyn Words) -> (bool, String) {
    match outcome {
        Outcome::Silent => (false, words.service_runs_silent().to_owned()),
        Outcome::Refused(code) => (
            code == FailureCode::Declined,
            words.service_start_refusal(&code.to_string(), log),
        ),
    }
}

/// The button's words while a press stands where it stands.
fn button_words(phase: Phase, words: &dyn Words) -> &'static str {
    match phase {
        Phase::Idle => words.service_start(),
        Phase::Asking => words.waiting_for_windows(),
        Phase::Connecting => words.service_start_connecting(),
    }
}

/// The paragraphs before the button, each with its colour: the reason's
/// consequence, since when, how old the readings are, and the retries.
fn sentences(model: &Model, now: u64, words: &dyn Words) -> Vec<String> {
    let mut said = vec![words.connection_consequence().to_owned()];
    if let Some(lost) = model.lost_at {
        let lasted = now.saturating_sub(lost) / 1000;
        said.push(words.connection_lost_at(&words.moment(lost), &words.outage_lasted(lasted)));
    }
    if model.layout.is_some() {
        said.push(match model.silent_since {
            Some(at) => format!(
                "{} {}",
                words.stale(),
                words.last_readings_at(&words.moment(at))
            ),
            None => words.stale().to_owned(),
        });
    }
    // After a refusal that lasts the bridge waits longer each time, up to a
    // minute (`lasting` in `hwcockpit-ui-core`'s bridge): "every 2 s" would no
    // longer be true there.
    let lasting = model
        .connection
        .as_ref()
        .and_then(|connection| connection.problem)
        .is_some_and(crate::bridge::lasting);
    said.push(if lasting {
        words.connection_retries_growing().to_owned()
    } else {
        words.connection_retries(RETRY_AFTER.as_secs())
    });
    said
}

/// Draws the panel at the top of the page's column, and says where it ends.
#[expect(
    clippy::too_many_lines,
    reason = "the panel's parts in the document's order, its live region with them"
)]
pub(super) fn show(
    ui: &Ui,
    column: Rect,
    model: &Model,
    palette: &Palette,
    state: &mut State,
    words: &dyn Words,
) -> f32 {
    let painter = ui.painter().clone();
    let problem = model
        .connection
        .as_ref()
        .and_then(|connection| connection.problem);
    let line = line_height(size::BODY);
    // The box's background goes under what is laid out below, once its
    // height is known.
    let ground = painter.add(egui::Shape::Noop);
    let x = column.min.x + EDGE_LEFT + look::SPACE[5];
    let width = column.width() - EDGE_LEFT - EDGE - 2.0 * look::SPACE[5];
    let mut y = column.min.y + EDGE + look::SPACE[3];

    // The reason, in bold, after the glyph; then what it means for the
    // fans, 2 px under it.
    let glyph = size::BODY;
    let reason = format!(
        " {}",
        words.problem(problem.map(|code| code.to_string()).as_deref())
    );
    let rows = wrapped(
        &painter,
        &reason,
        Face::Bold,
        size::BODY,
        palette.ink,
        width,
        glyph,
    );
    glyph_on_line(
        ui,
        Icon::Disconnected,
        x,
        y,
        line,
        Face::Bold,
        glyph,
        palette.bad,
    );
    y = paint_rows(&painter, &rows, x, y, line, glyph);
    // The live region, an alert: the reason and what it
    // means for the fans, said as the panel appears and again only where
    // the reason changes; the clock and the retries outside it.
    super::access::region(
        ui,
        ui.scope_id().with("connection said"),
        Rect::from_min_max(pos2(x, column.min.y), pos2(x + width, y)),
        super::access::Tone::Alert,
        &format!("{} {}", reason.trim(), words.connection_consequence()),
    );
    y += look::SPACE[0];
    let mut first = true;
    for sentence in sentences(model, model.clock.now_ms(), words) {
        // The consequence in the ink, every sentence after it quieter, 4 px
        // apart.
        let colour = if first { palette.ink } else { palette.ink_dim };
        if !first {
            y += look::SPACE[1];
        }
        first = false;
        let rows = wrapped(
            &painter,
            &sentence,
            Face::Body,
            size::BODY,
            colour,
            width,
            0.0,
        );
        y = paint_rows(&painter, &rows, x, y, line, 0.0);
    }

    let has_log = log(model, words);
    if offered(problem) {
        // The start: a gap and its own margin above.
        y += 2.0 * look::SPACE[1];
        y = start_button(ui, x, y, width, model, palette, state, has_log.is_some());
    }
    if startable(problem) {
        let sentence = if offered(problem) {
            words.connection_start_by_hand(SERVICE)
        } else {
            words.connection_start(SERVICE)
        };
        y += 2.0 * look::SPACE[1];
        y = way(
            ui,
            x,
            y,
            width,
            &sentence,
            START_COMMAND,
            words.copy_command(),
            palette,
            state,
        );
    }
    if let Some((sentence, folder)) = &has_log {
        y += 2.0 * look::SPACE[1];
        y = way(
            ui,
            x,
            y,
            width,
            sentence,
            folder,
            words.info_copy_path(),
            palette,
            state,
        );
    }

    let bottom = y + look::SPACE[3] + EDGE;
    let outer = snapped(
        ui,
        Rect::from_min_max(column.min, pos2(column.max.x, bottom)),
    );
    painter.set(ground, banner(outer, palette));
    bottom
}

/// The banner's box: `bg_panel` in a border of `line`, the left edge
/// 3 px of `bad`, the corners `look::RADIUS`.
fn banner(outer: Rect, palette: &Palette) -> egui::Shape {
    let radius = super::radius(look::RADIUS);
    let inner = Rect::from_min_max(
        pos2(outer.min.x + EDGE_LEFT, outer.min.y + EDGE),
        pos2(outer.max.x - EDGE, outer.max.y - EDGE),
    );
    // The inner corner is the outer one less the border: 3 by 5 on the left,
    // which egui draws round, and 5 on the right.
    let inner_radius = CornerRadius {
        nw: 4,
        sw: 4,
        ne: 5,
        se: 5,
    };
    let right_of_edge = Rect::from_min_max(pos2(outer.min.x + EDGE_LEFT, outer.min.y), outer.max);
    egui::Shape::Vec(vec![
        egui::Shape::rect_filled(outer, radius, palette.bad),
        egui::Shape::rect_filled(
            right_of_edge,
            CornerRadius {
                nw: 0,
                sw: 0,
                ne: radius.ne,
                se: radius.se,
            },
            palette.line,
        ),
        egui::Shape::rect_filled(inner, inner_radius, palette.bg_panel),
    ])
}

/// Paints the rows of a paragraph from `y`, the first indented by `first`;
/// returns where the paragraph ends.
fn paint_rows(painter: &Painter, rows: &[Text], x: f32, y: f32, line: f32, first: f32) -> f32 {
    let mut top = y;
    for (index, row) in rows.iter().enumerate() {
        let indent = if index == 0 { first } else { 0.0 };
        row.paint_in_line(painter, pos2(x + indent, top), line);
        top += line;
    }
    top
}

/// A glyph of one em at the start of a line, hanging 0.14 em under its
/// baseline.
#[expect(clippy::too_many_arguments, reason = "where, in which line and how")]
fn glyph_on_line(
    ui: &Ui,
    icon: Icon,
    x: f32,
    top: f32,
    line: f32,
    face: Face,
    em: f32,
    colour: egui::Color32,
) {
    let baseline = top + baseline_in(face, em, line);
    icons::paint(
        ui,
        icon,
        Rect::from_min_size(pos2(x, baseline + ICON_DROP * em - em), vec2(em, em)),
        colour,
    );
}

/// "Dienst starten", what Windows will do beside it, and what came of the
/// last press under it. Returns where it
/// ends.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the panel's place and what it reads, and the button, its sentence and its outcome in one"
)]
fn start_button(
    ui: &Ui,
    x: f32,
    y: f32,
    width: f32,
    model: &Model,
    palette: &Palette,
    state: &mut State,
    log: bool,
) -> f32 {
    let painter = ui.painter();
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let phase = state.starting.phase();
    let busy = phase != Phase::Idle;
    // The accented bar button: `size::TEXT`, padded 4 px by 10 px, a
    // border of 1 px; the shield before the words.
    let small_line = line_height(size::TEXT);
    let label = Text::new(
        painter,
        &format!(" {}", button_words(phase, words)),
        Face::Body,
        size::TEXT,
        0.0,
        palette.ink,
    );
    let button = Rect::from_min_size(
        pos2(x, y),
        vec2(
            2.0 * (EDGE + look::SPACE[4]) + size::TEXT + label.width(),
            2.0 * (EDGE + look::SPACE[1]) + small_line,
        ),
    );
    let id = ui.scope_id().with("service start");
    let response = ui.interact(button, id, Sense::click());
    let hovered = response.hovered() && !busy;
    // Named by its words, without the space that stands between them and
    // the shield.
    super::access::Told::button(label.text().trim())
        .disabled(busy)
        .on(ui, &response);

    // The tint a background, `Canvas` in a contrast theme
    // (`Palette::tint`).
    let fill = palette.tint(
        look::mix_srgb(
            palette.accent,
            if hovered { 0.32 } else { 0.20 },
            palette.bg_row,
        ),
        palette.bg_row,
    );
    let edge = look::mix_srgb(palette.accent, 0.55, palette.line);
    let boxed = snapped(ui, button);
    painter.rect_filled(boxed, super::radius(BUTTON_RADIUS), fill);
    painter.rect_stroke(
        boxed,
        super::radius(BUTTON_RADIUS),
        Stroke::new(1.0, edge),
        StrokeKind::Inside,
    );
    let content = pos2(
        button.min.x + EDGE + look::SPACE[4],
        button.min.y + EDGE + look::SPACE[1],
    );
    // The glyph in the button's ink, not the banner's red: a shield on a
    // button would read as the thing that is broken.
    glyph_on_line(
        ui,
        Icon::Shield,
        content.x,
        content.y,
        small_line,
        Face::Body,
        size::TEXT,
        palette.ink,
    );
    label.paint_in_line(painter, pos2(content.x + size::TEXT, content.y), small_line);
    response.clone().on_hover_cursor(if busy {
        CursorIcon::Progress
    } else {
        CursorIcon::PointingHand
    });
    state
        .focus
        .stop(ui, &response, Ring::around(button, BUTTON_RADIUS));
    if activated(ui, &response, false) {
        state.starting.press(model.lost_at, Place::Panel);
    }

    // What Windows will do, beside the button where it fits, centred on it
    // (centred on it), and under it where it does not.
    let asks = Text::new(
        painter,
        words.service_start_asks(),
        Face::Body,
        size::BODY,
        0.0,
        palette.ink_dim,
    );
    let line = line_height(size::BODY);
    let beside = button.width() + look::SPACE[3] + asks.width() <= width;
    let row_bottom = if beside {
        asks.paint_in_line(
            painter,
            pos2(
                button.max.x + look::SPACE[3],
                y + (button.height() - line) / 2.0,
            ),
            line,
        );
        button.max.y
    } else {
        let top = button.max.y + look::SPACE[1];
        asks.paint_in_line(painter, pos2(x, top), line);
        top + line
    };

    let said = state
        .starting
        .said(model.connected, model.lost_at, Place::Panel)
        .map(|outcome| outcome_said(outcome, log, words));
    // The button points at the line that Windows will ask and at what came
    // of the press.
    super::access::pointed(
        ui,
        id,
        false,
        &[
            words.service_start_asks().to_owned(),
            said.as_ref()
                .map_or_else(String::new, |(_, said)| said.clone()),
        ],
    );
    match said {
        // What came of the press, said as it arrives, as a status.
        Some(said) => {
            let top = row_bottom + look::SPACE[2];
            let bottom = told(ui, x, top, width, said.clone(), palette);
            super::access::region(
                ui,
                ui.scope_id().with("connection outcome"),
                Rect::from_min_max(pos2(x, top), pos2(x + width, bottom)),
                super::access::Tone::Status,
                &said.1,
            );
            bottom
        }
        None => row_bottom,
    }
}

/// What came of the last press, under the button (6 px above it): a
/// declined prompt in the quieter ink,
/// everything else with the mark before it. Returns where it ends.
fn told(
    ui: &Ui,
    x: f32,
    top: f32,
    width: f32,
    (quiet, said): (bool, String),
    palette: &Palette,
) -> f32 {
    let painter = ui.painter();
    let line = line_height(size::BODY);
    if quiet {
        let rows = wrapped(
            painter,
            &said,
            Face::Body,
            size::BODY,
            palette.ink_dim,
            width,
            0.0,
        );
        return paint_rows(painter, &rows, x, top, line, 0.0);
    }
    glyph_on_line(
        ui,
        Icon::Warning,
        x,
        top,
        line,
        Face::Body,
        size::BODY,
        palette.bad,
    );
    let rows = wrapped(
        painter,
        &format!(" {said}"),
        Face::Body,
        size::BODY,
        palette.ink,
        width,
        size::BODY,
    );
    paint_rows(painter, &rows, x, top, line, size::BODY)
}

/// One way by hand: what to do, and the text to copy with its button
/// beside it on one baseline (`components/copy_text.rs`). Returns where it
/// ends.
#[expect(
    clippy::too_many_arguments,
    reason = "the panel's place and what it shows"
)]
fn way(
    ui: &Ui,
    x: f32,
    y: f32,
    width: f32,
    sentence: &str,
    copied: &str,
    label: &str,
    palette: &Palette,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    let line = line_height(size::BODY);
    let small_line = line_height(size::SMALL);
    let rows = wrapped(
        painter,
        sentence,
        Face::Body,
        size::BODY,
        palette.ink,
        width,
        0.0,
    );
    let text_width = rows.iter().map(Text::width).fold(0.0, f32::max);
    let code = Text::new(painter, copied, Face::Mono, size::BODY, 0.0, palette.ink);
    let button_text = Text::new(
        painter,
        label,
        Face::Body,
        size::SMALL,
        0.0,
        palette.ink_dim,
    );
    // The small button: at least `look::TARGET` each way, padded 2 px by
    // 8 px, a border of 1 px, the words in the middle.
    let button_size = vec2(
        (button_text.width() + 2.0 * (look::SPACE[3] + EDGE)).max(look::TARGET),
        (small_line + 2.0 * (look::SPACE[0] + EDGE)).max(look::TARGET),
    );
    let copy_width = code.width() + look::SPACE[3] + button_size.x;

    // On one baseline: the text's and the code's
    // lie as far under their tops as a line of 14 px puts them, the
    // button's under its border, its padding and the room its minimum
    // height leaves round its line.
    let text_above = baseline_in(Face::Body, size::BODY, line);
    let code_above = baseline_in(Face::Mono, size::BODY, line);
    let inside = (button_size.y - 2.0 * (EDGE + look::SPACE[0]) - small_line) / 2.0;
    let button_above =
        EDGE + look::SPACE[0] + inside + baseline_in(Face::Body, size::SMALL, small_line);
    let above = text_above.max(code_above).max(button_above);
    let below = (line - text_above)
        .max(line - code_above)
        .max(button_size.y - button_above);

    let one_line = rows.len() == 1 && text_width + look::SPACE[3] + copy_width <= width;
    let (copy_x, baseline) = if one_line {
        (x + text_width + look::SPACE[3], y + above)
    } else {
        // The copy wraps under the sentence, 4 px lower.
        let text_bottom = y + line * f32::from(u16::try_from(rows.len()).unwrap_or(1));
        (x, text_bottom + look::SPACE[1] + above)
    };
    let text_top = if one_line { baseline - text_above } else { y };
    paint_rows(painter, &rows, x, text_top, line, 0.0);
    code.paint_in_line(painter, pos2(copy_x, baseline - code_above), line);

    let button = Rect::from_min_size(
        pos2(
            copy_x + code.width() + look::SPACE[3],
            baseline - button_above,
        ),
        button_size,
    );
    let id = ui.scope_id().with(("copy", copied));
    let response: Response = ui.interact(button, id, Sense::click());
    // Named by its words, "Kopieren" or "Kopiert".
    super::access::Told::of_content(egui::Role::Button).on(ui, &response);

    let hovered = response.hovered();
    let boxed = snapped(ui, button);
    if hovered {
        painter.rect_filled(boxed, super::radius(BUTTON_RADIUS), palette.bg_row);
    }
    painter.rect_stroke(
        boxed,
        super::radius(BUTTON_RADIUS),
        Stroke::new(1.0, palette.line),
        StrokeKind::Inside,
    );
    let words = if hovered {
        Text::new(painter, label, Face::Body, size::SMALL, 0.0, palette.ink)
    } else {
        button_text
    };
    words.paint_on_baseline(painter, button.center().x - words.width() / 2.0, baseline);
    response.clone().on_hover_cursor(CursorIcon::PointingHand);
    state
        .focus
        .stop(ui, &response, Ring::around(button, BUTTON_RADIUS));
    if activated(ui, &response, false) {
        // Put on the clipboard, and said. egui
        // hands the text to the window's clipboard and hears of no refusal,
        // so the receipt follows every copy.
        ui.ctx().copy_text(copied.to_owned());
        let now = ui.input(|input| input.time);
        let said = state.speech.log_copied();
        state.toasts.show(ToastKind::Ok, said, None, now);
    }
    baseline + below
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::Connection;
    use crate::words::Speech;

    /// The panel in German, as the window speaks by default.
    fn german() -> Speech {
        Speech::default()
    }

    fn lost(problem: Option<FailureCode>) -> Model {
        Model {
            connection: Some(Connection {
                connected: false,
                problem,
                ..Connection::default()
            }),
            ..Model::default()
        }
    }

    #[test]
    fn the_button_is_offered_where_the_pipe_could_not_be_opened_alone() {
        assert!(offered(Some(FailureCode::Unreachable)));
        for problem in [
            None,
            Some(FailureCode::Timeout),
            Some(FailureCode::ServerUntrusted),
            Some(FailureCode::ProtocolMismatch),
            Some(FailureCode::Unknown),
        ] {
            assert!(!offered(problem), "{problem:?}");
        }
        // The ways by hand stand for every reason but another version.
        assert!(startable(Some(FailureCode::ServerUntrusted)));
        assert!(startable(None));
        assert!(!startable(Some(FailureCode::ProtocolMismatch)));
    }

    #[test]
    fn the_reason_is_said_in_the_window_s_words() {
        let words = german();
        assert_eq!(
            words.problem(Some(&FailureCode::Unreachable.to_string())),
            "Der Dienst läuft nicht oder ist nicht erreichbar."
        );
        assert_eq!(words.problem(None), "Keine Verbindung zum Dienst.");
        assert_eq!(
            words.problem(Some("timeout")),
            "Der Dienst antwortet nicht."
        );
        assert!(
            words
                .problem(Some("protocol_mismatch"))
                .starts_with("Dienst und Oberfläche")
        );
        assert!(words.problem(Some("from_later")).contains("„from_later“"));
    }

    #[test]
    fn what_came_of_a_press_is_said_and_a_declined_prompt_quietly() {
        let speech = german();
        let words: &dyn Words = &*speech;
        let (quiet, said) = outcome_said(Outcome::Refused(FailureCode::Declined), true, words);
        assert!(quiet);
        assert_eq!(
            said,
            "Die Nachfrage von Windows wurde abgelehnt. Gestartet wurde nichts."
        );
        let (quiet, said) =
            outcome_said(Outcome::Refused(FailureCode::ElevatedFailed), true, words);
        assert!(!quiet);
        assert!(
            said.contains("steht im Ordner unten; ob er installiert"),
            "{said}"
        );
        let (_, said) = outcome_said(Outcome::Refused(FailureCode::ElevatedFailed), false, words);
        assert!(said.contains("beendet hat. Ob er installiert"), "{said}");
        let (_, said) = outcome_said(Outcome::Refused(FailureCode::CliMissing), true, words);
        assert!(said.starts_with("Der Dienst wurde nicht gestartet. Neben dem Programm"));
        let (_, said) = outcome_said(Outcome::Refused(FailureCode::Timeout), true, words);
        assert!(said.starts_with("Die Kommandozeile ist nicht rechtzeitig"));
        let (quiet, said) = outcome_said(Outcome::Silent, true, words);
        assert!(!quiet);
        assert_eq!(said, words.service_runs_silent());
        assert_eq!(button_words(Phase::Idle, words), "Dienst starten");
        assert_eq!(button_words(Phase::Asking, words), "Wartet auf Windows …");
        assert_eq!(
            button_words(Phase::Connecting, words),
            "Dienst läuft – verbindet …"
        );
    }

    /// ADR-0248, decided on 2026-11-15: a start that ended at once because
    /// another run of the service holds the hardware is said as that, in
    /// both languages and with or without the folder of the log - what to
    /// end, and where the entry is -, not as the start whose reason the
    /// window cannot see.
    #[test]
    fn a_start_turned_away_by_another_run_is_said_as_that() {
        use crate::words::locale::Locale;
        assert_eq!(FailureCode::ServiceHeld.to_string(), "service_held");
        let english = Speech::new(Locale::restore(Some("en"), None, "de-DE"));
        for (speech, ended, entry) in [
            (
                german(),
                "gleich wieder beendet: Ein anderer Lauf",
                "Ereignis 32",
            ),
            (english, "ended again at once: another run", "event 32"),
        ] {
            let words: &dyn Words = &*speech;
            let failed = outcome_said(Outcome::Refused(FailureCode::ElevatedFailed), true, words);
            for log in [true, false] {
                let (quiet, said) =
                    outcome_said(Outcome::Refused(FailureCode::ServiceHeld), log, words);
                assert!(!quiet);
                assert!(said.contains(ended) && said.contains(entry), "{said}");
                assert!(
                    said.contains("„--console“") || said.contains("“--console”"),
                    "{said}"
                );
                assert_ne!((quiet, said), failed);
            }
        }
    }

    #[test]
    fn the_log_is_pointed_at_where_the_service_named_it() {
        // Never described: the default place.
        let model = lost(Some(FailureCode::Unreachable));
        let words = german();
        assert_eq!(
            log(&model, &*words),
            Some((
                words.connection_log_default(),
                crate::logs::DEFAULT_LOG_FOLDER.to_owned()
            ))
        );
    }

    #[test]
    fn the_sentences_name_since_when_and_how_old() {
        let mut model = lost(Some(FailureCode::Unreachable));
        // 2026-10-12T07:06:04Z, lost; the readings from that second.
        model.lost_at = Some(1_791_788_764_000);
        model.silent_since = Some(1_791_788_764_000);
        let words = german();
        let said = sentences(&model, 1_791_788_767_600, &*words);
        let lost_at = words.moment(1_791_788_764_000);
        assert_eq!(said[0], words.connection_consequence());
        assert_eq!(said[1], format!("Getrennt um {lost_at}, seit 3 s."));
        // Without a layout, no lists to speak of.
        assert_eq!(
            said[2],
            "Das Fenster versucht es alle 2 s von selbst wieder und verbindet sich, sobald der Dienst antwortet."
        );
        model.layout = Some(hwcockpit_ipc::Layout {
            layout: 1,
            sensors: Vec::new(),
            controls: Vec::new(),
        });
        let said = sentences(&model, 1_791_788_767_600, &*words);
        assert_eq!(
            said[2],
            format!(
                "{} Die letzten Messwerte sind von {lost_at}; die Verläufe enden dort.",
                words.stale()
            )
        );
        assert_eq!(words.outage_lasted(59), "59 s");
        assert_eq!(words.outage_lasted(60), "1 min");
        assert_eq!(words.outage_lasted(3725), "1 h 2 min");
    }

    /// After a refusal that lasts - another version, another process on the
    /// pipe - the bridge waits longer each time, and the panel does not say
    /// "every 2 s" there; for a service that is just not there, it still does.
    #[test]
    fn the_retries_are_said_as_they_are_tried() {
        let words = german();
        for lasting in [FailureCode::ProtocolMismatch, FailureCode::ServerUntrusted] {
            let said = sentences(&lost(Some(lasting)), 0, &*words);
            assert_eq!(
                said.last().map(String::as_str),
                Some(words.connection_retries_growing()),
                "{lasting:?}"
            );
        }
        let said = sentences(&lost(Some(FailureCode::Unreachable)), 0, &*words);
        assert_eq!(
            said.last(),
            Some(&words.connection_retries(RETRY_AFTER.as_secs()))
        );
    }

    /// "Leaves the clock out before the
    /// window has a moment to count from": no sentence of since when, and
    /// the reason said all the same.
    #[test]
    fn the_clock_is_left_out_before_there_is_a_moment_to_count_from() {
        let model = lost(Some(FailureCode::Unreachable));
        assert_eq!(model.lost_at, None);
        let words = german();
        let said = sentences(&model, 1_791_788_767_600, &*words);
        assert_eq!(
            said,
            [
                words.connection_consequence().to_owned(),
                words.connection_retries(RETRY_AFTER.as_secs()),
            ]
        );
        assert!(
            said.iter()
                .all(|sentence| !sentence.starts_with("Getrennt um"))
        );
        assert_eq!(
            words.problem(Some("unreachable")),
            "Der Dienst läuft nicht oder ist nicht erreichbar."
        );
    }

    /// "says nothing about readings that never came": the lists are said
    /// to stand still, and no moment of their last readings is named.
    #[test]
    fn nothing_is_said_of_readings_that_never_came() {
        let mut model = lost(Some(FailureCode::Unreachable));
        model.layout = Some(hwcockpit_ipc::Layout {
            layout: 1,
            sensors: Vec::new(),
            controls: Vec::new(),
        });
        model.silent_since = None;
        let words = german();
        let said = sentences(&model, 1_791_788_767_600, &*words);
        assert!(said.iter().any(|sentence| sentence == words.stale()));
        assert!(
            said.iter()
                .all(|sentence| !sentence.contains("Die letzten Messwerte sind von"))
        );
    }

    /// "offers no folder where the service said it writes none".
    #[test]
    fn no_folder_is_offered_where_the_service_said_it_writes_none() {
        let mut model = lost(Some(FailureCode::Unreachable));
        let mut info = described();
        info.logging.directory = None;
        model.info = Some(info);
        assert_eq!(log(&model, &*german()), None);
    }

    /// "says each refusal in words of its own": six codes, six
    /// sentences, and a start that ran out of time not said as one that
    /// failed.
    #[test]
    fn each_refusal_is_said_in_words_of_its_own() {
        let words = german();
        let said: Vec<String> = [
            "declined",
            "timeout",
            "cli_missing",
            "elevated_failed",
            "internal_error",
            "service_held",
        ]
        .iter()
        .map(|code| words.service_start_refusal(code, true))
        .collect();
        let distinct: std::collections::BTreeSet<&String> = said.iter().collect();
        assert_eq!(distinct.len(), said.len());
        assert!(
            !words
                .service_start_refusal("timeout", true)
                .contains("nicht gestartet")
        );
    }

    /// The made-up machine's description (`mock/golden.json`).
    pub(super) fn described() -> hwcockpit_ipc::SystemInfo {
        let golden: serde_json::Value =
            serde_json::from_str(include_str!("../mock/golden.json")).expect("the file is JSON");
        serde_json::from_value(golden["opened"][0]["info"].clone()).expect("a description")
    }

    /// "Says the refusal %s in
    /// English": each code's sentence, the start of it as the case writes
    /// it. A code this build does not know arrives as `unknown` here: the
    /// command line's answer is read into the codes the window knows
    /// (`FailureCode`).
    #[test]
    fn each_refusal_is_said_in_english() {
        use crate::words::locale::Locale;
        let english = Speech::new(Locale::restore(Some("en"), None, "de-DE"));
        let refusals = [
            (
                "declined",
                "The Windows prompt was declined. Nothing was started.",
            ),
            ("timeout", "The command line did not finish in time."),
            (
                "cli_missing",
                "The service was not started. The command line hwcockpit-cli.exe is missing",
            ),
            (
                "elevated_failed",
                "The service could not be started. This window cannot see why",
            ),
            (
                "internal_error",
                "Starting failed inside this program itself",
            ),
            (
                "service_held",
                "The service ended again at once: another run of the service already controls the fans",
            ),
            ("unknown", "Starting failed. The reason came as a code"),
        ];
        for (code, begins) in refusals {
            let said = english.service_start_refusal(code, true);
            assert!(said.contains(begins), "{code}: {said}");
        }
    }
}

#[cfg(test)]
#[cfg(feature = "mock")]
mod pressed {
    //! The panel in the window over the made-up service that is not
    //! running (`--mock-scenario=offline`).

    use egui::accesskit::Role;

    use super::*;
    use crate::mock::address::{Address, Scenario};
    use crate::testing::{Opening, Window};

    /// The window ten seconds into an outage of the made-up service.
    fn offline() -> Window {
        Opening::default()
            .address(Address {
                scenario: Scenario::Offline,
                ..Address::PLAIN
            })
            .seconds(10)
            .open()
    }

    /// The same, in English.
    fn offline_english() -> Window {
        Opening::default()
            .address(Address {
                scenario: Scenario::Offline,
                ..Address::PLAIN
            })
            .seconds(10)
            .english()
            .open()
    }

    /// The live regions a screen reader is told, with their words.
    fn regions(window: &Window) -> Vec<(Role, String)> {
        window
            .widgets()
            .into_iter()
            .filter(|widget| matches!(widget.role, Role::Alert | Role::Status))
            .map(|widget| (widget.role, widget.name))
            .collect()
    }

    /// "Does not announce the clock: it
    /// ticks outside the live region": the alert holds the reason and what
    /// it means for the fans and not the clock; nothing is said of a press
    /// before there was one; a second on, the clock has moved and neither
    /// region has.
    #[test]
    fn the_clock_ticks_outside_the_live_region() {
        let mut window = offline();
        let speech = window.state.speech;
        let lost = window
            .model
            .lost_at
            .expect("an outage counted from a moment");
        let before = regions(&window);
        let alerts: Vec<&String> = before
            .iter()
            .filter(|(role, _)| *role == Role::Alert)
            .map(|(_, said)| said)
            .collect();
        assert_eq!(alerts.len(), 1, "{before:?}");
        assert!(alerts[0].contains(speech.connection_consequence()));
        assert!(!alerts[0].contains(&speech.moment(lost)));
        assert!(
            before
                .iter()
                .all(|(role, said)| *role != Role::Status || said.is_empty()),
            "{before:?}"
        );
        let texts = window.texts();
        let now = window.time();
        window.run_to(now + 1.0);
        assert_ne!(window.texts(), texts);
        assert_eq!(regions(&window), before);
    }

    /// "names the service and copies the command that starts it": the
    /// ways by hand under the button say they are the fallback, and the
    /// command goes to the clipboard with a receipt.
    #[test]
    fn the_command_that_starts_the_service_is_named_and_copied() {
        let mut window = offline();
        let speech = window.state.speech;
        let texts = window.texts().join(" ");
        assert!(
            texts.contains(&speech.connection_start_by_hand(SERVICE)),
            "{texts}"
        );
        assert!(!texts.contains(&speech.connection_start(SERVICE)));
        let _ = window.take_copied();
        window.press(Role::Button, speech.copy_command());
        assert_eq!(window.take_copied(), [START_COMMAND]);
        assert_eq!(START_COMMAND, "sc start HardwareCockpit");
        assert!(
            window
                .state
                .toasts
                .receipts()
                .any(|toast| toast.title == speech.log_copied())
        );
    }

    /// "copies the folder the service named for its log".
    #[test]
    fn the_folder_the_service_named_for_its_log_is_copied() {
        let mut window = offline();
        let speech = window.state.speech;
        let mut info = tests::described();
        info.logging.directory = Some(r"C:\ProgramData\HardwareCockpit\logs".to_owned());
        window.model.info = Some(info);
        window.run(2);
        assert!(
            window
                .texts()
                .iter()
                .any(|text| text.contains(speech.connection_log()))
        );
        let _ = window.take_copied();
        window.press(Role::Button, speech.info_copy_path());
        assert_eq!(
            window.take_copied(),
            [r"C:\ProgramData\HardwareCockpit\logs"]
        );
    }

    /// "offers no folder where the service said it writes none": no
    /// button to copy one either.
    #[test]
    fn no_folder_and_no_button_where_the_service_writes_no_log() {
        let mut window = offline();
        let speech = window.state.speech;
        let mut info = tests::described();
        info.logging.directory = None;
        window.model.info = Some(info);
        window.run(2);
        assert!(
            window
                .try_find(Role::Button, speech.info_copy_path())
                .is_none()
        );
        assert!(
            !window
                .texts()
                .iter()
                .any(|text| text.contains(crate::logs::DEFAULT_LOG_FOLDER))
        );
    }

    /// "Offers the button and the ways
    /// by hand in English".
    #[test]
    fn in_english_the_button_and_the_ways_by_hand() {
        let window = offline_english();
        window.find(Role::Button, "Start service");
        let texts = window.texts().join(" ");
        assert!(
            texts.contains("Windows will ask for administrator rights."),
            "{texts}"
        );
        assert!(
            texts.contains("Or by hand: Windows Services › HardwareCockpit"),
            "{texts}"
        );
        for german in [
            "ä", "ö", "ü", "ß", "„", " der ", " die ", " und ", " nicht ",
        ] {
            assert!(!texts.contains(german), "{german}: {texts}");
        }
    }

    /// "waits in English": pressed, the button waits for Windows.
    #[test]
    fn in_english_the_button_waits() {
        let mut window = offline_english();
        window.press(Role::Button, "Start service");
        assert!(window.state.starting.take_wanted());
        window.run(1);
        window.find(Role::Button, "Waiting for Windows…");
    }
}

/// The connection panel's "Dienst
/// starten" pressed on the tests' window against the made-up service that
/// lost its connection four seconds in (`--mock-scenario=offline`). What the
/// made-up Windows answers is handed back as the event loop hands it
/// (`Window::answer_start`), as `--mock-start=` says it would
/// (`MadeUpControl::start`); a service it brings back is the made-up service
/// switched to `normal` (`Window::readdress`). Nothing is started.
#[cfg(test)]
#[cfg(feature = "mock")]
mod started {
    use std::time::Instant;

    use egui::Key;
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;

    use crate::bridge::FailureCode;
    use crate::mock::address::{Address, Scenario, StartWord};
    use crate::testing::{Opening, Widget, Window};

    const GONE: &str = "Der Dienst läuft nicht oder ist nicht erreichbar.";
    const START: &str = "Dienst starten";
    const WAITING: &str = "Wartet auf Windows …";
    const CONNECTING: &str = "Dienst läuft – verbindet …";
    const DECLINED: &str = "Die Nachfrage von Windows wurde abgelehnt. Gestartet wurde nichts.";
    const FAILED: &str = "Der Dienst ließ sich nicht starten. Warum, kann dieses Fenster nicht sehen – möglich ist, dass er nicht installiert ist, deaktiviert ist oder sich gleich wieder beendet hat. Was er zuletzt geschrieben hat, steht im Ordner unten; ob er installiert und aktiviert ist, zeigen die Windows-Dienste.";
    const SILENT: &str = "Windows meldet, dass der Dienst läuft – diesem Fenster antwortet er aber noch nicht. Das Fenster versucht es weiter.";
    const HELD: &str = "Der Dienst hat sich gleich wieder beendet: Ein anderer Lauf des Dienstes steuert die Lüfter schon, etwa einer mit „--console“ in einem Konsolenfenster. Den erst beenden, dann den Dienst starten. Der Eintrag dazu steht im Windows-Ereignisprotokoll unter „Anwendung“, Quelle HardwareCockpit, Ereignis 32.";

    /// The window ten seconds in, its service gone since the fourth, the
    /// made-up Windows answering a start as `start` says.
    fn without_service(start: StartWord) -> Window {
        Opening::default()
            .address(without(start))
            .seconds(10)
            .open()
    }

    fn without(start: StartWord) -> Address {
        Address {
            scenario: Scenario::Offline,
            start,
            ..Address::PLAIN
        }
    }

    /// The panel's alert, if it stands.
    fn reason(window: &Window) -> Option<Widget> {
        window
            .find_all(Role::Alert)
            .into_iter()
            .find(|alert| alert.name.contains(GONE))
    }

    /// The panel's button, whatever it says: the one the
    /// sentence about Windows describes.
    fn start_button(window: &Window) -> Widget {
        window
            .find_all(Role::Button)
            .into_iter()
            .find(|button| {
                button.description.as_deref().is_some_and(|said| {
                    said.starts_with("Windows fragt dafür nach Administratorrechten.")
                })
            })
            .unwrap_or_else(|| panic!("the panel's button in {:#?}", window.spoken()))
    }

    /// What came of the last press, where the panel says it.
    fn outcome(window: &Window) -> String {
        window
            .find_all(Role::Status)
            .into_iter()
            .map(|status| status.name)
            .find(|said| !said.is_empty())
            .unwrap_or_default()
    }

    /// The side bar's reading of the processor, there while frames come.
    fn reading(window: &Window) -> bool {
        window
            .under(Role::Navigation, "Hauptnavigation")
            .iter()
            .any(|link| {
                link.role == Role::Link
                    && link.name == "Prozessor"
                    && link
                        .description
                        .as_deref()
                        .is_some_and(|reading| reading.ends_with("°C"))
            })
    }

    /// "a press brings the service back, and the panel goes": the button
    /// waits for Windows, then for the window to connect, in that order, and
    /// once the made-up service answers again the panel is gone, the side
    /// bar reads again and nothing was said of it.
    #[test]
    fn a_press_brings_the_service_back_and_the_panel_goes() {
        let mut window = without_service(StartWord::Ok);
        assert!(reason(&window).is_some());
        assert!(!reading(&window));
        assert_eq!(start_button(&window).name, START);
        let at = start_button(&window).rect.center();
        window.press_at(at);
        assert_eq!(start_button(&window).name, WAITING);
        assert!(window.answer_start(Ok(()), Instant::now()));
        assert_eq!(start_button(&window).name, CONNECTING);
        window.readdress(Address::PLAIN);
        window.run(2);
        assert_eq!(reason(&window), None);
        assert!(
            !window
                .texts()
                .iter()
                .any(|text| text.contains("Windows fragt dafür"))
        );
        assert!(reading(&window), "{:#?}", window.spoken());
        assert!(
            !window
                .texts()
                .join(" ")
                .contains("antwortet er aber noch nicht")
        );
        assert_eq!(window.state.toasts.receipts().count(), 0);
    }

    /// "while it waits the button takes no second press and keeps the
    /// keyboard": pressed with Enter, it says it waits and keeps the
    /// keyboard, a second Enter starts nothing more; three of the window's
    /// tries after Windows' answer (`SETTLE`) it says that the service has
    /// not answered and hands the button back, the keyboard still on it.
    #[test]
    fn while_it_waits_the_button_takes_no_second_press_and_keeps_the_keyboard() {
        let mut window = without_service(StartWord::Silent);
        window.get_by_role_and_label(Role::Button, START).focus();
        window.step();
        window.key(Key::Enter);
        let waiting = start_button(&window);
        assert_eq!(waiting.name, WAITING);
        assert!(waiting.focused, "{:?}", window.focused());
        window.key(Key::Enter);
        assert!(window.answer_start(Ok(()), Instant::now()));
        let connecting = start_button(&window);
        assert_eq!(connecting.name, CONNECTING);
        assert!(connecting.focused, "{:?}", window.focused());
        // The second Enter asked for nothing.
        assert!(!window.state.starting.take_wanted());
        let later = Instant::now() + crate::shell::starting::SETTLE;
        window.state.starting.follow(false, later);
        window.run(2);
        assert_eq!(outcome(&window), SILENT);
        let back = start_button(&window);
        assert_eq!(back.name, START);
        assert!(!back.disabled);
        assert!(back.focused, "{:?}", window.focused());
    }

    /// "a declined prompt is said in the panel, and the button can be
    /// pressed again": said as an answer and not as a fault - no alert of
    /// its own -, the panel as it stood; pressed again the old answer goes
    /// while Windows asks, and comes again.
    #[test]
    fn a_declined_prompt_is_said_in_the_panel_and_the_button_can_be_pressed_again() {
        let mut window = without_service(StartWord::Declined);
        let at = start_button(&window).rect.center();
        window.press_at(at);
        window.answer_start(Err(FailureCode::Declined), Instant::now());
        assert_eq!(outcome(&window), DECLINED);
        assert!(
            window
                .find_all(Role::Alert)
                .iter()
                .all(|alert| !alert.name.contains(DECLINED))
        );
        assert!(reason(&window).is_some());
        let button = start_button(&window);
        assert_eq!(button.name, START);
        assert!(!button.disabled);
        window.press_at(at);
        assert_eq!(start_button(&window).name, WAITING);
        assert_eq!(outcome(&window), "");
        assert!(window.answer_start(Err(FailureCode::Declined), Instant::now()));
        assert_eq!(outcome(&window), DECLINED);
    }

    /// "a start that failed says that the window cannot tell why, and
    /// where to look": the sentence, the button handed back, and what it
    /// points at - the folder and the ways by hand - on the panel.
    #[test]
    fn a_start_that_failed_says_that_the_window_cannot_tell_why_and_where_to_look() {
        let mut window = without_service(StartWord::Failed);
        let at = start_button(&window).rect.center();
        window.press_at(at);
        window.answer_start(Err(FailureCode::ElevatedFailed), Instant::now());
        assert_eq!(outcome(&window), FAILED);
        let button = start_button(&window);
        assert_eq!(button.name, START);
        assert!(!button.disabled);
        let painted = window.texts().join(" ");
        assert!(painted.contains("sc start HardwareCockpit"), "{painted}");
        assert!(
            painted.contains(r"C:\ProgramData\HardwareCockpit\logs"),
            "{painted}"
        );
    }

    /// `--mock-start=held` (ADR-0248, decided on 2026-11-15): a start that
    /// ended at once because another run of the service holds the hardware
    /// says so in the panel, in the command line's words - which run to end,
    /// and where the entry is -, not as a start whose reason the window
    /// cannot see; the button is handed back for the next try.
    #[test]
    fn a_start_turned_away_by_another_run_says_so_in_the_panel() {
        let mut window = without_service(StartWord::Held);
        let at = start_button(&window).rect.center();
        window.press_at(at);
        let refused = StartWord::Held.refusal().expect("a refusal");
        window.answer_start(Err(refused), Instant::now());
        assert_eq!(outcome(&window), HELD);
        assert_ne!(HELD, FAILED);
        let button = start_button(&window);
        assert_eq!(button.name, START);
        assert!(!button.disabled);
    }
}
