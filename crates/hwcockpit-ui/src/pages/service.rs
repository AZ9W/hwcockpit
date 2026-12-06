// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The service's own page (ADR-0129): how it stands, how Windows keeps it,
//! what it regulates, what it writes and what it last did - and what can be
//! done about each: the band (`band.rs`), the cards (`operation.rs`,
//! `regulation.rs`, `logging.rs`, `recent.rs`) and what the band says
//! (`standing.rs`).
//!
//! # Two witnesses
//!
//! **The service** says how it regulates (the model: the status, the frame,
//! `system.info`). **Windows** says how it is registered and whether it runs
//! (`service::facts`, asked through `control::Control`) - so it is answered
//! while the service is stopped. `standing.rs` works out what the two say
//! together; this file asks Windows, hands both down, and keeps what the
//! cards keep from frame to frame.
//!
//! # When Windows is asked
//!
//! When the page opens, and then every five seconds while it is shown and
//! the window is not minimised ([`Polled`]: a turn that falls
//! due while minimised is made up once when the window is shown). Out of
//! turn whenever this window has reason to think the answer changed: the
//! connection came or went, or a start has run its course
//! (`shell/starting.rs`); after a change of the start type it is asked again
//! directly, and the list holds its pick until that answer is there. Leaving
//! the page stops the clock: a page opened anew starts afresh
//! ([`Service::reopen`]).
//!
//! # The layout
//!
//! The title with its sentence, the band across the top, and under it the
//! four cards two by two from a page of 760 px - one under the other below
//! it -, each card as tall as its row; under them the sentence that Windows
//! asks for an administrator, said once for the page. Measured at 1240 by
//! 1400 on 2026-10-31: the band 70.59 px
//! from 102.69, the cards from 185.28, 482.50 wide with 12 between them, the
//! first row 479.27 and the second 578.34, the sentence 12 under them.
//!
//! The question before the service is stopped or restarted and before the
//! start type is set to "Deaktiviert" is the window's (`stopping.rs`,
//! `dialogs/service_stop.rs`): the page's buttons raise it. Every output to
//! the BIOS and back is the window's one handover (`handover.rs`), which
//! asks nobody (ADR-0244).
//!
//! To a screen reader (`shell/access.rs`) the outcome of a start is said as it
//! arrives; the band is a region named `SERVICE_STANDING` that reads its
//! sentences, and each card a region named by its heading of the second
//! level; the lists are named by their rows' labels (`access::named`); and
//! the page's
//! sentence that Windows will ask, said once under the cards, is pointed at
//! by every elevated control - the start, the start type, the two shields
//! of the logs - with the refusal where one cannot be used.

mod band;
// The page's cases that ask the drawn page, on the tests' window.
#[cfg(test)]
#[cfg(feature = "mock")]
mod cases;
mod logging;
mod operation;
mod recent;
mod regulation;
pub(crate) mod standing;

use egui::{Id, Rect, Ui, pos2, vec2};
use hwcockpit_config::LogLevel;
use hwcockpit_ipc::{Right, SystemInfo};

use self::standing::{Asked, FACTS_EVERY, facts_of, offers_of, standing_of};
use crate::bridge::FailureCode;
use crate::components::panel;
use crate::look::{self, Palette, SPACE, size};
use crate::model::Model;
use crate::pages::events::Events;
use crate::polled::{Polled, Turn};
use crate::requests::{Answer, Errand, Reply, Requests};
use crate::service::{ProgramBuild, ServiceFacts, ServiceStartType};
use crate::shell::State;
use crate::shell::icons::{self, Icon};
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::shell::toasts::{ToastKind, Toasts};
use crate::words::Words;

/// From how wide a page the cards stand two by two.
pub(crate) const TWO_COLUMNS: f32 = 760.0;

/// A card head's padding above and below.
const HEAD_PAD: f32 = 9.0;

/// What the service's page keeps from frame to frame.
#[derive(Debug)]
pub(crate) struct Service {
    /// What Windows last said about the installed service (`asked`).
    asked: Asked,
    /// Counts the questions to Windows, so that an answer overtaken by a
    /// later question is dropped (`asks`).
    asks: u64,
    /// The state of the connection the last question went out under.
    under: bool,
    /// The clock that asks Windows while the page is shown.
    clock: Polled<()>,
    /// The question the clock has out, by its number, and its round.
    in_clock: Option<(u64, u64)>,
    /// The question asked after a change of the start type, which lets the
    /// pick go once it is answered (`refreshed`).
    refresh: Option<u64>,
    /// The connection and the starts run their course at the last frame,
    /// for the questions out of turn; none before the first.
    seen: Option<(bool, u64)>,
    /// Since when the service has been running, kept so that "seit" stands
    /// still while the status's whole seconds wander (`anchor`).
    anchor: Option<u64>,
    /// The start type on its way to Windows (`storing`).
    storing: Option<ServiceStartType>,
    /// This window's own build, once it has been answered (`mine`).
    mine: Option<ProgramBuild>,
    /// Whether it was asked for since the page opened.
    recalled: bool,
    /// The card "Logs": the picks and the waits for Windows.
    logging: logging::Logging,
    /// The card "Zuletzt": the events page's ask of the same buffer.
    recent: Events,
}

impl Default for Service {
    fn default() -> Self {
        Self {
            asked: Asked::Asking,
            asks: 0,
            under: false,
            clock: Polled::new(FACTS_EVERY, ()),
            in_clock: None,
            refresh: None,
            seen: None,
            anchor: None,
            storing: None,
            mine: None,
            recalled: false,
            logging: logging::Logging::default(),
            recent: Events::default(),
        }
    }
}

impl Service {
    /// The page opened anew - from another page, or in a window opened again
    /// from the tray: what it kept goes, and it asks once more. The numbers
    /// of the questions go on, so that an answer to a question of before is
    /// not taken for one of now.
    pub(crate) fn reopen(&mut self) {
        let asks = self.asks;
        let mut recent = Events::default();
        std::mem::swap(&mut recent, &mut self.recent);
        recent.reopen();
        *self = Self {
            asks,
            recent,
            ..Self::default()
        };
    }

    /// Whether this answer is one of the page's.
    pub(crate) fn asks(reply: Reply) -> bool {
        matches!(
            reply,
            Reply::Facts(_)
                | Reply::WindowBuild
                | Reply::StartTypeSet(_)
                | Reply::LogLevelSet(_)
                | Reply::EventLogSet(_)
                | Reply::RecentLines(_)
        )
    }

    /// One question to Windows (`ask`), under the connection as it stands.
    fn ask(&mut self, requests: &mut Requests, connected: bool) -> u64 {
        self.asks += 1;
        self.under = connected;
        requests.run(Errand::Facts, Reply::Facts(self.asks));
        self.asks
    }

    /// What the page does on every frame before it is drawn: the build asked
    /// for once, the card "Zuletzt" asked once, and Windows asked on the
    /// clock and out of turn.
    fn follow(
        &mut self,
        model: &Model,
        settled: u64,
        now: f64,
        hidden: bool,
        requests: &mut Requests,
    ) {
        if !self.recalled {
            self.recalled = true;
            requests.run(Errand::WindowBuild, Reply::WindowBuild);
        }
        self.recent.follow_as(requests, Reply::RecentLines);
        self.recent.settle_lost(model.connected);
        // Out of turn where the connection came or went, or a start ran its
        // course - not on the first frame, which the clock asks at anyway.
        let seen = (model.connected, settled);
        if self.seen.is_some_and(|before| before != seen) {
            self.clock.nudge();
        }
        self.seen = Some(seen);
        // The connection is given as standing: the clock is told of it by
        // the nudge above, both ways, where `Polled` would hear only its
        // coming back.
        let turn = Turn {
            now,
            connected: true,
            renewed: None,
            hidden,
        };
        if let Some(round) = self.clock.read(turn) {
            let number = self.ask(requests, model.connected);
            self.in_clock = Some((number, round));
        }
        // Since when the service runs: kept while a new reckoning agrees
        // with it within two seconds, and taken anew where it does not - a
        // service that was restarted (`since`).
        let reckoned = model
            .status
            .as_ref()
            .zip(model.status_at)
            .map(|(status, at)| at.saturating_sub(status.uptime_s.saturating_mul(1000)));
        self.anchor = match (reckoned, self.anchor) {
            (None, _) => None,
            (Some(reckoned), Some(anchor)) if reckoned.abs_diff(anchor) <= 2000 => Some(anchor),
            (Some(reckoned), _) => Some(reckoned),
        };
        // A pick the stored level caught up with leaves nothing to apply.
        self.logging
            .settle(stored_level(model), stored_event_log(model));
    }

    /// Takes an answer to one of the page's questions.
    pub(crate) fn answered(
        &mut self,
        reply: Reply,
        answer: &Answer,
        toasts: &mut Toasts,
        now: f64,
        words: &dyn Words,
    ) {
        match reply {
            Reply::Facts(number) => {
                if let Some((asked, round)) = self.in_clock
                    && asked == number
                {
                    self.clock.landed(round, Some(()));
                    self.in_clock = None;
                }
                if number == self.asks {
                    self.asked = match answer {
                        Ok(value) => serde_json::from_value::<Option<ServiceFacts>>(value.clone())
                            .map_or(Asked::Failed, |facts| Asked::Answered {
                                facts,
                                under: self.under,
                            }),
                        Err(_) => Asked::Failed,
                    };
                }
                // Whatever came of a change of the start type, what holds is
                // what Windows says now - and only then is the pick let go.
                if self.refresh == Some(number) {
                    self.refresh = None;
                    self.storing = None;
                }
            }
            Reply::WindowBuild => {
                // Nothing where it does not answer: the comparison then says
                // that one of the two names no build, which is true.
                self.mine = answer
                    .as_ref()
                    .ok()
                    .and_then(|value| serde_json::from_value(value.clone()).ok());
            }
            Reply::StartTypeSet(picked) => {
                let word = picked.word().unwrap_or_default();
                match answer {
                    Ok(_) => {
                        toasts.show(ToastKind::Ok, &words.start_type_changed(word), None, now);
                    }
                    Err(failure) => {
                        let code = failure.code.to_string();
                        toasts.show(
                            refused_kind(failure.code),
                            words.start_type_not_changed(),
                            Some(&words.start_type_refusal(&code)),
                            now,
                        );
                    }
                }
                // Asked again, and the pick held until the answer is there;
                // the question goes out with the next frame.
                self.refresh = Some(0);
            }
            Reply::LogLevelSet(_) | Reply::EventLogSet(_) => {
                self.logging.answered(reply, answer, toasts, now, words);
            }
            Reply::RecentLines(number) => self.recent.answered(number, answer),
            _ => {}
        }
    }
}

/// A declined prompt is somebody's answer and is a warning; everything else
/// is a failure.
fn refused_kind(code: FailureCode) -> ToastKind {
    if code == FailureCode::Declined {
        ToastKind::Warn
    } else {
        ToastKind::Crit
    }
}

/// The level of the log as stored - the default where the configuration
/// names none - and nothing until the configuration has been read.
pub(crate) fn stored_level(model: &Model) -> Option<LogLevel> {
    let stored = model.profiles.as_ref()?.stored.as_ref()?;
    Some(stored.0.config.general.log_level.unwrap_or_default())
}

/// The Windows application log as stored, nothing until the configuration
/// has been read.
fn stored_event_log(model: &Model) -> Option<bool> {
    let stored = model.profiles.as_ref()?.stored.as_ref()?;
    Some(stored.0.config.general.event_log)
}

/// Whether the page shows a folder of the log - the one the service named,
/// or the default one where it has never spoken: a start that
/// failed points at it, and must not point at a folder that is not there.
fn log_shown(info: Option<&SystemInfo>) -> bool {
    info.is_none_or(|info| info.logging.directory.is_some())
}

/// Draws the page in its column, from its top; says how tall it came out.
pub(crate) fn show(ui: &Ui, column: Rect, model: &Model, state: &mut State) -> f32 {
    let mut page = std::mem::take(&mut state.service);
    let height = draw(ui, column, model, &mut page, state);
    state.service = page;
    height
}

/// Paints a card's head with its name, and says where the name's baseline
/// lies and where the head's band ends.
fn head_name(ui: &Ui, left: f32, top: f32, name: &str, palette: &Palette) -> (f32, f32) {
    let line = line_height(size::HEAD);
    let row_top = top + 1.0 + HEAD_PAD;
    let text = Text::new(
        ui.painter(),
        name,
        Face::Semibold,
        size::HEAD,
        0.0,
        palette.ink,
    );
    let baseline = row_top + text.baseline_in(line);
    text.paint_on_baseline(ui.painter(), left + 1.0 + SPACE[6], baseline);
    // The card's name is its heading.
    crate::shell::access::Told::heading(name, 2).at(
        ui,
        Id::NULL.with(("card heading", name)),
        Rect::from_min_size(
            pos2(left + 1.0 + SPACE[6], row_top),
            vec2(text.width(), line),
        ),
    );
    (baseline, row_top + line + HEAD_PAD)
}

/// Frames a card round its ground, and tells it as the region its heading
/// names.
fn card(ui: &Ui, ground: egui::layers::ShapeIdx, rect: Rect, name: &str, palette: &Palette) {
    panel::frame(ui, ground, rect, palette);
    crate::pages::settings::card_region(ui, name, rect);
}

/// Paints lines of text from `top`, each `line` apart; says where they end.
fn lines_at(ui: &Ui, lines: &[Text], left: f32, top: f32, line: f32) -> f32 {
    let mut y = top;
    for text in lines {
        text.paint_in_line(ui.painter(), pos2(left, y), line);
        y += line;
    }
    y
}

#[expect(
    clippy::too_many_lines,
    reason = "the page's parts in the document's order, and what they are drawn from"
)]
fn draw(ui: &Ui, column: Rect, model: &Model, page: &mut Service, state: &mut State) -> f32 {
    let palette = state.palette();
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let id = Id::NULL.with("service");
    // Asked again once a start or one of the three questions' answers has
    // run its course (`starting.settled`, `stopping.settled`).
    page.follow(
        model,
        state.starting.settled() + state.stopping.settled,
        state.now,
        state.hidden,
        &mut state.requests,
    );
    if page.refresh == Some(0) {
        let number = page.ask(&mut state.requests, model.connected);
        page.refresh = Some(number);
    }
    if let Some(due) = page.clock.next_due() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(
                (due - state.now).max(0.0),
            ));
    }
    let connected = model.connected;
    let standing = standing_of(&page.asked, connected);
    let facts = facts_of(&page.asked).cloned();
    let offers = offers_of(standing, facts.as_ref().map(|facts| facts.start_type));
    let tally = crate::shell::light::tally_of(model);
    let now_ms = model.clock.now_ms();

    let title = crate::shell::title::lede(
        ui,
        column,
        words.service_page(),
        words.service_lede(),
        &palette,
    );
    let left = column.min.x;
    let width = column.width();
    let mut y = column.min.y + title + look::GAP;

    // The band.
    let (band_height, pressed) = band::show(
        ui,
        id.with("band"),
        left,
        width,
        y,
        &band::Band {
            standing,
            offers,
            facts: facts.as_ref(),
            status: model.status.as_ref(),
            tally,
            since: page.anchor,
            now_ms,
            log_shown: log_shown(model.info.as_ref()),
        },
        model,
        &palette,
        state,
    );
    match pressed {
        // The connection panel's start (`starting.start("page")`): one run
        // for both buttons.
        Some(band::Pressed::Start) => {
            state
                .starting
                .press(model.lost_at, crate::shell::starting::Place::Page);
        }
        Some(band::Pressed::Stop) => state.stopping.ask(crate::stopping::Question::Stop),
        Some(band::Pressed::Restart) => {
            state.stopping.ask(crate::stopping::Question::Restart);
        }
        None => {}
    }
    y += band_height + look::GAP;

    // The four cards, in the order of ADR-0129's list.
    let two = width >= TWO_COLUMNS;
    let cell = if two {
        (width - look::GAP) / 2.0
    } else {
        width
    };
    let second_left = if two { left + cell + look::GAP } else { left };
    let operation_ground = panel::ground(ui);
    let (operation_height, operation_pressed) = operation::show(
        ui,
        id.with("operation"),
        left,
        y,
        cell,
        &operation::Operation {
            asked: &page.asked,
            standing,
            info: model.info.as_ref(),
            mine: page.mine.as_ref(),
            storing: page.storing,
        },
        &palette,
        state,
    );
    match operation_pressed {
        // A start type set, elevated: the list holds the pick until Windows
        // has said what is in force (`change`).
        Some(operation::Pressed::StartType(picked)) => {
            page.storing = Some(picked);
            state
                .requests
                .run(Errand::StartType(picked), Reply::StartTypeSet(picked));
        }
        // Its question first; the answer sets it.
        Some(operation::Pressed::Disable) => {
            state.stopping.ask(crate::stopping::Question::Disable);
        }
        Some(operation::Pressed::Copy(path)) => {
            ui.ctx().copy_text(path);
            let now = ui.input(|input| input.time);
            let said = state.speech.log_copied();
            state.toasts.show(ToastKind::Ok, said, None, now);
        }
        None => {}
    }
    let first_row_top = y;
    if !two {
        card(
            ui,
            operation_ground,
            Rect::from_min_size(pos2(left, y), vec2(cell, operation_height)),
            words.service_operation(),
            &palette,
        );
        y += operation_height + look::GAP;
    }
    let regulation_ground = panel::ground(ui);
    let can_operate = connected
        && model
            .connection
            .as_ref()
            .is_some_and(|connection| connection.rights.contains(&Right::Operate));
    let (regulation_height, switched) = regulation::show(
        ui,
        id.with("regulation"),
        second_left,
        y,
        cell,
        &regulation::Regulation {
            status: model.status.as_ref(),
            info: model.info.as_ref(),
            tally,
            profile: model
                .profiles
                .as_ref()
                .and_then(|profiles| profiles.active_name()),
            connected,
            allowed: can_operate,
            busy: state.handover.busy,
        },
        &palette,
        state,
    );
    if two {
        let row = operation_height.max(regulation_height);
        card(
            ui,
            operation_ground,
            Rect::from_min_size(pos2(left, first_row_top), vec2(cell, row)),
            words.service_operation(),
            &palette,
        );
        card(
            ui,
            regulation_ground,
            Rect::from_min_size(pos2(second_left, first_row_top), vec2(cell, row)),
            words.regulation(),
            &palette,
        );
        y = first_row_top + row + look::GAP;
    } else {
        card(
            ui,
            regulation_ground,
            Rect::from_min_size(pos2(left, y), vec2(cell, regulation_height)),
            words.regulation(),
            &palette,
        );
        y += regulation_height + look::GAP;
    }
    // Neither direction asks first (ADR-0244).
    match switched {
        Some(true) => state.handover.resume(&mut state.requests),
        Some(false) => state.handover.release(&mut state.requests),
        None => {}
    }

    let second_row_top = y;
    let logging_ground = panel::ground(ui);
    let logging_height = logging::show(
        ui,
        id.with("logging"),
        left,
        y,
        cell,
        &mut page.logging,
        &logging::Stored {
            info: model.info.as_ref(),
            connected,
            level: stored_level(model),
            event_log: stored_event_log(model),
        },
        &palette,
        state,
    );
    if !two {
        card(
            ui,
            logging_ground,
            Rect::from_min_size(pos2(left, y), vec2(cell, logging_height)),
            words.service_logging(),
            &palette,
        );
        y += logging_height + look::GAP;
    }
    let recent_ground = panel::ground(ui);
    let recent_height = recent::show(
        ui,
        id.with("recent"),
        second_left,
        y,
        cell,
        &mut page.recent,
        model,
        &palette,
        state,
    );
    if two {
        let row = logging_height.max(recent_height);
        card(
            ui,
            logging_ground,
            Rect::from_min_size(pos2(left, second_row_top), vec2(cell, row)),
            words.service_logging(),
            &palette,
        );
        card(
            ui,
            recent_ground,
            Rect::from_min_size(pos2(second_left, second_row_top), vec2(cell, row)),
            words.service_recent(),
            &palette,
        );
        y = second_row_top + row + look::GAP;
    } else {
        card(
            ui,
            recent_ground,
            Rect::from_min_size(pos2(left, y), vec2(cell, recent_height)),
            words.service_recent(),
            &palette,
        );
        y += recent_height + look::GAP;
    }

    // Said once for the page, under its cards: the shield the
    // buttons it speaks of carry, in `warn` in the middle of the first
    // line, 6 px before the sentence in the ink of a note.
    let line = line_height(size::TEXT);
    let glyph = size::TEXT;
    icons::paint(
        ui,
        Icon::Shield,
        Rect::from_min_size(pos2(left, y + (line - glyph) / 2.0), vec2(glyph, glyph)),
        palette.warn,
    );
    let text_left = left + glyph + SPACE[2];
    let lines = wrapped(
        ui.painter(),
        words.elevation_why(),
        Face::Body,
        size::TEXT,
        palette.ink_faint,
        left + width - text_left,
        0.0,
    );
    y = lines_at(ui, &lines, text_left, y, line);

    if page.recent.busy() || page.logging.busy() || page.storing.is_some() {
        // Drawn at once when the answer lands; meanwhile on a slow beat.
        ui.ctx()
            .request_repaint_after(crate::requests::WHILE_WAITING);
    }
    y - column.min.y
}

#[cfg(test)]
mod tests {
    //! When Windows is asked, what the page reads together,
    //! since when the service runs, and what it sends.

    use serde_json::json;

    use super::*;
    use crate::bridge::Failure;
    use crate::requests::Request;
    use crate::words::Speech;

    fn connected() -> Model {
        Model {
            connected: true,
            ..Model::default()
        }
    }

    /// The receipts shown, oldest first.
    fn receipts(toasts: &Toasts) -> Vec<crate::shell::toasts::Toast> {
        toasts.receipts().cloned().collect()
    }

    /// The errands of a frame, by kind.
    fn errands(requests: &mut Requests) -> Vec<Errand> {
        requests
            .take_errands()
            .into_iter()
            .map(|(errand, _)| errand)
            .collect()
    }

    /// Answers the last question to Windows with these facts.
    fn answer_facts(page: &mut Service, facts: Option<&ServiceFacts>) {
        let words = Speech::default();
        let mut toasts = Toasts::default();
        page.answered(
            Reply::Facts(page.asks),
            &Ok(json!(facts)),
            &mut toasts,
            0.0,
            &*words,
        );
    }

    #[test]
    fn windows_is_asked_when_the_page_opens_and_every_five_seconds() {
        let mut page = Service::default();
        let mut requests = Requests::default();
        let model = connected();
        page.follow(&model, 0, 0.0, false, &mut requests);
        assert_eq!(errands(&mut requests), [Errand::WindowBuild, Errand::Facts]);
        // The card "Zuletzt" asks once, as the events page does.
        let asked: Vec<Request> = requests.take();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].method, "log.tail");
        answer_facts(&mut page, Some(&standing::tests::the_facts()));
        for second in 1..5 {
            page.follow(&model, 0, f64::from(second), false, &mut requests);
            assert_eq!(errands(&mut requests), [], "at {second} s");
        }
        page.follow(&model, 0, 5.0, false, &mut requests);
        assert_eq!(errands(&mut requests), [Errand::Facts]);
        assert_eq!(requests.take(), []);
    }

    #[test]
    fn a_minimised_window_sits_out_its_turns_and_makes_up_one() {
        let mut page = Service::default();
        let mut requests = Requests::default();
        let model = connected();
        page.follow(&model, 0, 0.0, false, &mut requests);
        let _ = requests.take_errands();
        answer_facts(&mut page, None);
        page.follow(&model, 0, 5.0, true, &mut requests);
        page.follow(&model, 0, 10.0, true, &mut requests);
        assert_eq!(errands(&mut requests), []);
        page.follow(&model, 0, 11.0, false, &mut requests);
        assert_eq!(errands(&mut requests), [Errand::Facts]);
    }

    #[test]
    fn the_connection_going_and_a_start_run_its_course_are_asked_about_out_of_turn() {
        let mut page = Service::default();
        let mut requests = Requests::default();
        page.follow(&connected(), 0, 0.0, false, &mut requests);
        let _ = requests.take_errands();
        answer_facts(&mut page, Some(&standing::tests::the_facts()));
        assert_eq!(standing_of(&page.asked, true), standing::Standing::Running);
        // The connection goes: the old answer says nothing about now, and
        // Windows is asked at once.
        let gone = Model::default();
        assert_eq!(standing_of(&page.asked, false), standing::Standing::Asking);
        page.follow(&gone, 0, 1.0, false, &mut requests);
        assert_eq!(errands(&mut requests), [Errand::Facts]);
        assert!(!page.under);
        answer_facts(&mut page, None);
        // A start ran its course.
        page.follow(&gone, 1, 2.0, false, &mut requests);
        assert_eq!(errands(&mut requests), [Errand::Facts]);
        // An answer to a question a later one overtook lands nowhere: the
        // question after a change of the start type goes out beside the
        // clock's.
        let words = Speech::default();
        let mut toasts = Toasts::default();
        let before = page.asks;
        let kept = page.asked.clone();
        let _ = page.ask(&mut requests, false);
        page.answered(
            Reply::Facts(before),
            &Ok(json!(standing::tests::the_facts())),
            &mut toasts,
            2.5,
            &*words,
        );
        assert_eq!(page.asked, kept);
    }

    #[test]
    fn a_question_that_failed_is_said_as_that() {
        let mut page = Service::default();
        let mut requests = Requests::default();
        page.follow(&connected(), 0, 0.0, false, &mut requests);
        let words = Speech::default();
        let mut toasts = Toasts::default();
        page.answered(
            Reply::Facts(page.asks),
            &Err(Failure::of(FailureCode::ServiceUnknown)),
            &mut toasts,
            0.0,
            &*words,
        );
        assert_eq!(page.asked, Asked::Failed);
        assert_eq!(
            standing_of(&page.asked, true),
            standing::Standing::Unconfirmed
        );
    }

    #[test]
    fn since_when_it_runs_stands_still_and_moves_with_a_restart() {
        let mut page = Service::default();
        let mut requests = Requests::default();
        let status = |uptime: u64| -> hwcockpit_ipc::SystemStatus {
            serde_json::from_value(json!({
                "regulating": true, "emergency": false, "emergency_state": "armed",
                "emergency_controls": 0, "uptime_s": uptime, "cycles": uptime,
            }))
            .expect("a status")
        };
        let mut model = connected();
        model.status = Some(status(100));
        model.status_at = Some(1_000_000);
        page.follow(&model, 0, 0.0, false, &mut requests);
        assert_eq!(page.anchor, Some(900_000));
        // Four seconds on, a second more counted than the clock moved.
        model.status = Some(status(105));
        model.status_at = Some(1_004_000);
        page.follow(&model, 0, 4.0, false, &mut requests);
        assert_eq!(page.anchor, Some(900_000));
        // Restarted: a few seconds of running time.
        model.status = Some(status(3));
        model.status_at = Some(1_008_000);
        page.follow(&model, 0, 8.0, false, &mut requests);
        assert_eq!(page.anchor, Some(1_005_000));
        // No status, no moment.
        model.status = None;
        page.follow(&model, 0, 9.0, false, &mut requests);
        assert_eq!(page.anchor, None);
    }

    #[test]
    fn a_start_type_set_is_said_and_windows_asked_again_before_the_pick_goes() {
        let mut page = Service::default();
        let mut requests = Requests::default();
        let words = Speech::default();
        let mut toasts = Toasts::default();
        page.storing = Some(ServiceStartType::Manual);
        page.answered(
            Reply::StartTypeSet(ServiceStartType::Manual),
            &Ok(serde_json::Value::Null),
            &mut toasts,
            0.0,
            &*words,
        );
        assert_eq!(
            receipts(&toasts)[0].title,
            "Starttyp „Manuell“ gilt ab sofort."
        );
        // Asked with the next frame; the pick holds until the answer.
        assert_eq!(page.refresh, Some(0));
        let number = page.ask(&mut requests, true);
        page.refresh = Some(number);
        assert_eq!(page.storing, Some(ServiceStartType::Manual));
        answer_facts(&mut page, Some(&standing::tests::the_facts()));
        assert_eq!(page.storing, None);
        // A declined prompt is a warning, a failure a failure.
        page.answered(
            Reply::StartTypeSet(ServiceStartType::Manual),
            &Err(Failure::of(FailureCode::Declined)),
            &mut toasts,
            0.0,
            &*words,
        );
        assert_eq!(receipts(&toasts)[1].kind, ToastKind::Warn);
        assert_eq!(receipts(&toasts)[1].title, "Starttyp nicht geändert.");
        assert_eq!(
            receipts(&toasts)[1].hint.as_deref(),
            Some("Die Nachfrage von Windows wurde abgelehnt.")
        );
    }
}
