// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The card "Hardware-Bericht" of the settings page (ADR-0043), with the
//! detailed report (ADR-0187) and the diagnostic bundle (ADR-0017)
//! in rows of their own: three rows of a plain command (`action.rs`) and the dialog that shows a
//! text before anything is saved (`report_dialog.rs`).
//!
//! - **The report** asks the service (`diagnostics.report` through the
//!   bridge's desk); it needs the service and
//!   "Bedienen", which the row says where they are missing, and says
//!   before it runs that it only reads. The text comes up in the dialog.
//! - **The detailed report** runs with three ticks, each printed with its
//!   risk; options of one run, so the box stands before its name. While it
//!   runs, the boxes show the ticks it runs with and are locked, and under
//!   them how long it measures and how far it is - a bar that no longer
//!   claims to know past its length. The run and its text are the frame's
//!   state (`detailed.rs`); a text that arrived comes up in the dialog the
//!   moment this page is open, behind a text of this card's own.
//! - **The bundle** is an errand of the event loop: it asks the service and reads the logs
//!   of two days (`Errand::Bundle`, `bundle.rs`), needs neither the service
//!   nor a right, and says inside the text what the service did not
//!   answer. Its text comes up in the same dialog, under its own heading.
//! - **"Speichern unter …"** in the dialog writes the text on screen
//!   through Windows' save dialog (`Errand::SaveReport`,
//!   `Errand::SaveBundle`), with a receipt that says where it went.
//!
//! **The ticks' layout**: the name of the group at
//! `size::TEXT` in the full ink, 6 px over the first option; the
//! options 8 px apart, the box before its name and its risk -
//! 8 px between them, the box's foot on the name's baseline; the
//! risk 2 px under the name. The fieldset stands 6 px under
//! the row's sentences. The progress 4 px and 6 px under the
//! ticks - the gap of the row's words and the progress's own margin: the
//! sentence of how long, and 6 px under it the bar of 8 px beside
//! the clock, 10 px apart.

use egui::{Color32, CornerRadius, Id, Rect, Ui, pos2, vec2};
use hwcockpit_ipc::methods::{self, Nothing};

use super::action::{self, Action};
use super::detailed::{Text as Arrived, Ticks};
use super::report_dialog::{self, Scroll};
use super::tick::{self, Tick};
use crate::bridge::Failure;
use crate::components::settings_row::{self, Hint};
use crate::look::{Palette, SPACE, size};
use crate::requests::{Answer, Errand, Reply, Requests};
use crate::shell::text::{Face, Text, baseline_in, line_height};
use crate::shell::toasts::{ToastKind, Toasts};
use crate::shell::{State, snapped};
use crate::words::Words;

/// Which kind of text was put on screen last (`what`): the quick report,
/// the detailed one or the bundle.
use crate::requests::TextKind as Kind;

/// What the card keeps from frame to frame.
#[derive(Debug, Default)]
pub(super) struct Report {
    /// The report or the bundle, while it is on screen (`shown`): its text
    /// and the name it saves under.
    pub(super) shown: Option<Arrived>,
    /// Which kind was put on screen last.
    what: Kind,
    /// Whether the service is reading the chips (`building`), and the
    /// number of that question.
    building: bool,
    asked: u64,
    /// Whether the bundle is being put together (`bundling`), and
    /// the number of that press.
    bundling: bool,
    bundled: u64,
    /// Whether Windows' save dialog is up for the text on screen
    /// (`saving`).
    saving: bool,
    /// The detailed report's ticks as set here, each off until ticked
    /// (`picked`): the next run's.
    picked: Ticks,
    /// How far the dialog's text is scrolled.
    scroll: Scroll,
}

/// Why the report cannot be built from here: without a
/// connection nobody reads the hardware, and the run holds the register
/// block while the regulation waits, which takes "Bedienen".
pub(super) fn report_refused(
    connected: bool,
    can_operate: bool,
    words: &dyn Words,
) -> Option<&'static str> {
    if !connected {
        Some(words.report_needs_service())
    } else if can_operate {
        None
    } else {
        Some(words.report_needs_operate())
    }
}

impl Report {
    /// Whether something of the card's is on its way.
    pub(super) fn busy(&self) -> bool {
        self.building || self.bundling
    }

    /// Asks the service for the report: not while it reads
    /// or the bundle is put together, nor while a text is on screen.
    fn build(&mut self, refused: bool, waiting: bool, requests: &mut Requests) {
        if refused || self.building || self.bundling || waiting {
            return;
        }
        self.building = true;
        self.asked += 1;
        requests.ask::<methods::DiagnosticsReport>(&Nothing {}, Reply::Report(self.asked));
    }

    /// The service's answer: the report on screen, or why there is none.
    pub(super) fn answered(
        &mut self,
        number: u64,
        answer: &Answer,
        toasts: &mut Toasts,
        now: f64,
        words: &dyn Words,
    ) {
        if number != self.asked {
            return;
        }
        self.building = false;
        let report = answer.as_ref().ok().and_then(|value| {
            Some(Arrived {
                text: value["text"].as_str()?.to_owned(),
                name: value["report"].as_str()?.to_owned(),
            })
        });
        match (report, answer) {
            (Some(report), _) => {
                self.what = Kind::Report;
                self.shown = Some(report);
                self.scroll = Scroll::default();
            }
            (None, Err(failure)) => Self::failed(failure, toasts, now, words),
            (None, Ok(_)) => Self::failed(
                &Failure::of(crate::bridge::FailureCode::ProtocolError),
                toasts,
                now,
                words,
            ),
        }
    }

    fn failed(failure: &Failure, toasts: &mut Toasts, now: f64, words: &dyn Words) {
        toasts.show(
            ToastKind::Crit,
            words.report_failed(),
            Some(&words.report_problem(&failure.code.to_string())),
            now,
        );
    }

    /// Asks for the diagnostic bundle: refused by
    /// nothing but another run of this card - no service and no right
    /// stands in the way, because the bundle answers for both inside the
    /// text.
    fn bundle(&mut self, waiting: bool, requests: &mut Requests) {
        if self.building || self.bundling || waiting {
            return;
        }
        self.bundling = true;
        self.bundled += 1;
        requests.run(Errand::Bundle, Reply::Bundled(self.bundled));
    }

    /// The errand's answer: the bundle on screen, or why there is none - the
    /// errand's own failure, said as the report's are.
    pub(super) fn bundled(
        &mut self,
        number: u64,
        answer: &Answer,
        toasts: &mut Toasts,
        now: f64,
        words: &dyn Words,
    ) {
        if number != self.bundled {
            return;
        }
        self.bundling = false;
        let bundle = answer.as_ref().ok().and_then(|value| {
            Some(Arrived {
                text: value["text"].as_str()?.to_owned(),
                name: value["name"].as_str()?.to_owned(),
            })
        });
        let failure = match (bundle, answer) {
            (Some(bundle), _) => {
                self.what = Kind::Bundle;
                self.shown = Some(bundle);
                self.scroll = Scroll::default();
                return;
            }
            (None, Err(failure)) => failure.clone(),
            (None, Ok(_)) => Failure::of(crate::bridge::FailureCode::ProtocolError),
        };
        toasts.show(
            ToastKind::Crit,
            words.bundle_failed(),
            Some(&words.bundle_problem(&failure.code.to_string())),
            now,
        );
    }

    /// Writes the text on screen to a file somebody picks: the text with the
    /// name it was offered under,
    /// so what lands in the file is what was read. A report and the
    /// detailed one go as a report, the bundle as itself.
    /// Not twice at once.
    fn save(&mut self, kind: Kind, text: &Arrived, requests: &mut Requests) {
        if self.saving {
            return;
        }
        self.saving = true;
        let errand = match kind {
            Kind::Report | Kind::Detailed => Errand::SaveReport {
                text: text.text.clone(),
                report: text.name.clone(),
            },
            Kind::Bundle => Errand::SaveBundle {
                text: text.text.clone(),
                name: text.name.clone(),
            },
        };
        requests.run(errand, Reply::TextSaved(kind));
    }

    /// What came of a save: where the file went - the export's sentence,
    /// which says "Gespeichert unter …" and fits all three -, nothing where
    /// the dialog was closed without a choice, or why it was not written,
    /// in the words of the kind saved.
    pub(super) fn saved(
        &mut self,
        kind: Kind,
        answer: &Answer,
        toasts: &mut Toasts,
        now: f64,
        words: &dyn Words,
    ) {
        self.saving = false;
        match answer {
            Ok(serde_json::Value::String(path)) => {
                let title = match kind {
                    Kind::Report => words.report_saved(),
                    Kind::Detailed => words.detailed_saved(),
                    Kind::Bundle => words.bundle_saved(),
                };
                toasts.show(ToastKind::Ok, title, Some(&words.exported_to(path)), now);
            }
            Ok(_) => {}
            Err(failure) => {
                let code = failure.code.to_string();
                let (title, problem) = match kind {
                    Kind::Report => (words.report_failed(), words.report_problem(&code)),
                    Kind::Detailed => (
                        words.detailed_not_saved(),
                        words.detailed_problem(&code, None, false),
                    ),
                    Kind::Bundle => (words.bundle_not_saved(), words.bundle_problem(&code)),
                };
                toasts.show(ToastKind::Crit, title, Some(&problem), now);
            }
        }
    }
}

/// What the dialog shows: this card's own text, else the detailed one
/// waiting, and which kind it is (`kind`).
fn on_screen<'a>(card: &'a Report, waiting: Option<&'a Arrived>) -> Option<(&'a Arrived, Kind)> {
    match (&card.shown, waiting) {
        (Some(shown), _) => Some((shown, card.what)),
        (None, Some(waiting)) => Some((waiting, Kind::Detailed)),
        (None, None) => None,
    }
}

/// How tall the detailed report's options stand in the words' column of
/// `width`, the progress included while a run goes on (`options`).
fn options_height(ui: &Ui, width: f32, running: bool, words: &dyn Words, seconds: u32) -> f32 {
    let painter = ui.painter();
    let text_line = line_height(size::TEXT);
    let body_line = line_height(size::BODY);
    let said_width = width - tick::SIDE - SPACE[3];
    let mut height = SPACE[2] + text_line + SPACE[2];
    for (index, risk) in [
        words.detailed_load_risk(),
        words.detailed_firmware_risk(),
        words.detailed_registers_risk(),
    ]
    .into_iter()
    .enumerate()
    {
        let lines = crate::shell::text::wrapped(
            painter,
            risk,
            Face::Body,
            size::TEXT,
            Color32::PLACEHOLDER,
            said_width,
            0.0,
        );
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        let risk_height = lines.len() as f32 * text_line;
        height += body_line + SPACE[0] + risk_height;
        if index > 0 {
            height += SPACE[3];
        }
    }
    if running {
        let expect = crate::shell::text::wrapped(
            painter,
            words.detailed_expect(seconds),
            Face::Body,
            size::TEXT,
            Color32::PLACEHOLDER,
            width,
            0.0,
        );
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        let expect_height = expect.len() as f32 * text_line;
        height += SPACE[1] + SPACE[2] + expect_height + SPACE[2] + text_line;
    }
    height
}

/// How tall the progress bar is: 8 px in the middle of its line (measured
/// in the pictures on 2026-11-01).
const BAR_HEIGHT: f32 = 8.0;

/// Draws the progress bar at `rect`: a track in an edge, and the accent's
/// fill to `share` of it - none where the run no longer claims to know. The
/// track `#3b3b3b` in an edge of `#5f5f5f` in the dark, as read off the
/// pictures; in the light `#efefef` in `#b2b2b2`.
fn progress_bar(ui: &Ui, rect: Rect, share: Option<f32>, palette: &Palette) {
    let painter = ui.painter();
    // In the theme's controls (`look::Controls`).
    let (track, edge) = (palette.controls.track, palette.controls.progress_edge);
    let boxed = snapped(ui, rect);
    let corner = CornerRadius::same(4);
    painter.rect_filled(boxed, corner, track);
    painter.rect_stroke(
        boxed,
        corner,
        egui::Stroke::new(1.0, edge),
        egui::StrokeKind::Inside,
    );
    if let Some(share) = share {
        let filled = Rect::from_min_size(
            boxed.min,
            vec2(boxed.width() * share.clamp(0.0, 1.0), boxed.height()),
        );
        painter.rect_filled(filled, corner, palette.accent);
    }
}

/// Draws the card's three rows from `top` - under its head -, `width` wide,
/// and the dialog over the window where a text is on screen; says where the
/// rows end.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the card's rows in the document's order, and the frame's state"
)]
pub(super) fn rows(
    ui: &Ui,
    id: Id,
    left: f32,
    top: f32,
    width: f32,
    card: &mut Report,
    connected: bool,
    can_operate: bool,
    palette: &Palette,
    state: &mut State,
) -> f32 {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let now = state.now;
    let refused = report_refused(connected, can_operate, words);
    let waiting = state.detailed.result.clone();
    let screen = on_screen(card, waiting.as_ref()).map(|(text, kind)| (text.clone(), kind));
    let harmless = (!card.building
        && screen
            .as_ref()
            .is_none_or(|(_, kind)| *kind != Kind::Report))
    .then(|| words.report_harmless());

    // The quick report.
    let shown = action::show(
        ui,
        id.with("report"),
        left,
        top,
        width,
        true,
        &Action {
            label: words.report_label(),
            why: words.report_why(),
            note: harmless,
            more: 0.0,
            elevated: false,
            button: words.report_button(),
            running: Some(words.report_running()),
            refused,
            waiting: card.building,
            transfer_busy: false,
        },
        palette,
        state,
    );
    if shown.pressed {
        card.build(refused.is_some(), screen.is_some(), &mut state.requests);
    }
    let mut y = top + shown.height;

    // The detailed report: its ticks and, while it runs, its progress.
    let running = state.detailed.running;
    let progress = state.detailed.progress(now);
    let ticks = running.map_or(card.picked, |run| run.ticks);
    let seconds = running.map_or(60, |run| run.seconds);
    let button_width = action::button_size(
        ui,
        if running.is_some() {
            words.detailed_running()
        } else {
            words.detailed_button()
        },
        action::Kind::Shield,
    )
    .x;
    let words_width = settings_row::words_width(width, button_width);
    let more = options_height(ui, words_width, running.is_some(), words, seconds);
    let detailed = Action {
        label: words.detailed_label(),
        why: words.detailed_why(),
        note: None,
        more,
        elevated: true,
        button: words.detailed_button(),
        running: Some(words.detailed_running()),
        refused: None,
        waiting: running.is_some(),
        transfer_busy: false,
    };
    // The ticks before the button: they stand in the row's words, which come
    // before its control, so they are read and reached by Tab first (the
    // probe of the order read, `testing/sweeps/rows.rs`).
    let laid = action::lay(ui, left, y, width, false, &detailed, palette, state);
    if let Some(at) = laid.more() {
        let painter = ui.painter();
        let text_line = line_height(size::TEXT);
        let body_line = line_height(size::BODY);
        let mut at_y = at.y + SPACE[2];
        Text::new(
            painter,
            words.detailed_ticks(),
            Face::Body,
            size::TEXT,
            0.0,
            palette.ink,
        )
        .paint_in_line(painter, pos2(at.x, at_y), text_line);
        at_y += text_line + SPACE[2];
        let said_left = at.x + tick::SIDE + SPACE[3];
        let said_width = words_width - tick::SIDE - SPACE[3];
        for (index, (name, risk)) in [
            (words.detailed_load(), words.detailed_load_risk()),
            (words.detailed_firmware(), words.detailed_firmware_risk()),
            (words.detailed_registers(), words.detailed_registers_risk()),
        ]
        .into_iter()
        .enumerate()
        {
            if index > 0 {
                at_y += SPACE[3];
            }
            let name_text = Text::new(painter, name, Face::Body, size::BODY, 0.0, palette.ink);
            name_text.paint_in_line(painter, pos2(said_left, at_y), body_line);
            // The box's foot on the name's baseline.
            let baseline = at_y + baseline_in(Face::Body, size::BODY, body_line);
            let label =
                Rect::from_min_size(pos2(said_left, at_y), vec2(name_text.width(), body_line));
            let checked = match index {
                0 => ticks.load,
                1 => ticks.firmware,
                _ => ticks.registers,
            };
            if let Some(on) = tick::show(
                ui,
                id.with(("tick", index)),
                pos2(at.x, baseline - tick::SIDE),
                label,
                Tick {
                    checked,
                    unknown: false,
                    locked: running.is_some(),
                    busy: false,
                },
                palette,
                state,
            ) {
                match index {
                    0 => card.picked.load = on,
                    1 => card.picked.firmware = on,
                    _ => card.picked.registers = on,
                }
            }
            // The risk is what the box is described by.
            crate::shell::access::pointed(ui, id.with(("tick", index)), false, &[risk.to_owned()]);
            at_y = settings_row::paint_sentences(
                ui,
                &[Hint::of(risk)],
                said_left,
                at_y + body_line + SPACE[0],
                said_width,
                palette,
            );
        }
        if let Some((elapsed, seconds, over)) = progress {
            at_y = settings_row::paint_sentences(
                ui,
                &[Hint::of(words.detailed_expect(seconds))],
                at.x,
                at_y + SPACE[1] + SPACE[2],
                words_width,
                palette,
            ) + SPACE[2];
            let painter = ui.painter();
            let said = words.detailed_progress(elapsed, seconds);
            let clock = Text::new(painter, &said, Face::Body, size::TEXT, 0.0, palette.ink_dim);
            let bar_width = (words_width - SPACE[4] - clock.width()).max(12.0 * size::BODY);
            let bar_height = BAR_HEIGHT;
            #[expect(clippy::cast_possible_truncation, reason = "a share of a bar")]
            let share = (!over).then(|| (elapsed / f64::from(seconds)) as f32);
            progress_bar(
                ui,
                Rect::from_min_size(
                    pos2(at.x, at_y + (text_line - bar_height) / 2.0),
                    vec2(bar_width, bar_height),
                ),
                share,
                palette,
            );
            clock.paint_in_line(painter, pos2(at.x + bar_width + SPACE[4], at_y), text_line);
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(250));
        }
    }
    let shown = action::press(ui, id.with("detailed"), &laid, &detailed, palette, state);
    if shown.pressed {
        let picked = card.picked;
        state.detailed.start(picked, now, &mut state.requests);
    }
    y += shown.height;

    // The bundle: an errand of the event loop (see the head of this file).
    let shown = action::show(
        ui,
        id.with("bundle"),
        left,
        y,
        width,
        false,
        &Action {
            label: words.bundle_label(),
            why: words.bundle_why(),
            note: None,
            more: 0.0,
            elevated: false,
            button: words.bundle_button(),
            running: Some(words.bundle_running()),
            refused: None,
            waiting: card.bundling,
            transfer_busy: false,
        },
        palette,
        state,
    );
    if shown.pressed {
        card.bundle(screen.is_some(), &mut state.requests);
    }
    y += shown.height;

    // The dialog, over the window, while a text is on screen.
    if let Some((text, kind)) = screen {
        let (heading, privacy) = match kind {
            Kind::Report => (words.report_heading(), words.report_privacy()),
            Kind::Detailed => (words.detailed_heading(), words.detailed_privacy()),
            Kind::Bundle => (words.bundle_heading(), words.bundle_privacy()),
        };
        let answer = report_dialog::show(
            ui,
            id.with("dialog"),
            &report_dialog::Shown {
                heading,
                privacy,
                text: &text.text,
                save: if card.saving {
                    words.waiting_for_choice()
                } else {
                    words.report_save()
                },
                close: words.report_close(),
                saving: card.saving,
            },
            &mut card.scroll,
            palette,
            &mut state.focus,
        );
        if answer == Some(report_dialog::Answer::Save) {
            card.save(kind, &text, &mut state.requests);
        }
        if answer == Some(report_dialog::Answer::Close) {
            // This card's own text first; the detailed one is let go in its
            // store once it is the one on screen.
            card.scroll = Scroll::default();
            if card.shown.take().is_none() {
                card.what = Kind::Detailed;
                state.detailed.dismiss();
            }
        }
    }
    y
}

#[cfg(test)]
mod tests {
    //! The card's logic.

    use super::*;
    use crate::bridge::FailureCode;
    use crate::words::Speech;
    use serde_json::json;

    #[test]
    fn the_report_needs_the_service_before_the_right() {
        let words = Speech::default();
        assert_eq!(
            report_refused(false, false, &*words),
            Some(words.report_needs_service())
        );
        assert_eq!(
            report_refused(true, false, &*words),
            Some(words.report_needs_operate())
        );
        assert_eq!(report_refused(true, true, &*words), None);
    }

    /// The report asked once, shown in the dialog with its own heading, and
    /// a failure said without a dialog ("leaves the report its own heading
    /// and receipt", "says that it could not be built, and shows no
    /// dialog").
    #[test]
    fn a_report_is_asked_once_and_shown_or_its_failure_said() {
        let words = Speech::default();
        let mut card = Report::default();
        let mut requests = Requests::default();
        let mut toasts = Toasts::default();
        card.build(false, false, &mut requests);
        card.build(false, false, &mut requests);
        let asked = requests.take();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].method, "diagnostics.report");
        card.answered(
            1,
            &Ok(json!({ "text": "report", "report": "hwcockpit-report-k7q2m9xd" })),
            &mut toasts,
            0.0,
            &*words,
        );
        let (text, kind) = on_screen(&card, None).expect("on screen");
        assert_eq!(kind, Kind::Report);
        assert_eq!(text.name, "hwcockpit-report-k7q2m9xd");
        // A detailed text waits behind this card's own.
        let waiting = Arrived {
            text: "detailed".to_owned(),
            name: "detailed-x".to_owned(),
        };
        assert_eq!(
            on_screen(&card, Some(&waiting)).map(|(_, kind)| kind),
            Some(Kind::Report)
        );
        card.shown = None;
        assert_eq!(
            on_screen(&card, Some(&waiting)).map(|(_, kind)| kind),
            Some(Kind::Detailed)
        );
        // Refused, or while a text is on screen: nothing asked.
        card.build(true, false, &mut requests);
        card.build(false, true, &mut requests);
        assert!(!requests.any());
        card.build(false, false, &mut requests);
        card.answered(
            2,
            &Err(Failure::of(FailureCode::Timeout)),
            &mut toasts,
            0.0,
            &*words,
        );
        assert!(card.shown.is_none());
        let said: Vec<_> = toasts.failures().cloned().collect();
        assert_eq!(said[0].title, words.report_failed());
        assert_eq!(
            said[0].hint.as_deref(),
            Some(words.report_problem("timeout").as_str())
        );
    }

    #[test]
    fn the_bundle_s_words_say_what_is_in_it() {
        assert_eq!(
            Speech::default().bundle_why(),
            "Fasst Hardware-Bericht, Systemzustand, Konfiguration und die Protokolle von Dienst und Fenster der letzten zwei Tage in einem Text zusammen – die Namen des Kontos, des Rechners und des Profilordners sind darin ersetzt, und gesendet wird nichts."
        );
    }
}
