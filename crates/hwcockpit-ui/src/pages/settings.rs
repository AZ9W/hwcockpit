// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The page that changes something (F-041, ADR-0023, ADR-0030, ADR-0043):
//! one card per theme, each a module beside this one - the window's own
//! (`window.rs`), the emergency rule's (`rule.rs`, with `thresholds.rs`),
//! the approved accounts (`operators.rs`, with `accounts.rs`) and the
//! notifications (`notifications.rs`); the tick box of a setting in force
//! when it is ticked (`tick.rs`) and the row of a plain command
//! (`action.rs`).
//!
//! # The layout
//!
//! The title with its sentence, then the cards in two columns from a page
//! of `2 × (24 em + 20 + 300 + 28 + 2) + 12` px - where a row in either
//! column still keeps its control beside its words (ADR-0135) - and in one
//! below that. Which card stands in which column is said here, and the
//! order is the order the page is read in: the left column - the window's
//! card, the emergency rule's, the approved accounts, the programs with
//! sensors of their own, and where the service offers them the embedded
//! controller, the SMU table and the notebook's fans -, then the right - the
//! notifications, the line where the service's card stood, the backup and
//! the report. In one column the two stand under one another. Each column is
//! as tall as its own cards, `GAP` between cards.
//! Measured on 2026-10-31: at 1240 by 760 the
//! title and its two lines to 136.23 px, the cards from 148.23 in one column
//! of 977; at 1700 the two columns of 712.5 from 102.69.
//!
//! **The line where the service's card stood** (`moved`): its two settings
//! and the stop went to the service's page (ADR-0129); one quiet line in the
//! ink of a note, and the way there as a minor button beside it on the
//! line's baseline, under it where it does not fit.
//!
//! # Storing
//!
//! The rule's thresholds and the approved accounts are stored by
//! [`Settings::write`], each card's change on its own: the
//! configuration read (`config.get`), the change applied to what came,
//! stored on that revision (`config.put`), once more on a `conflict`. The
//! bridge asks the service to describe itself again before it answers, so
//! the rule's card reads what runs from the next frame on
//! (`described_again` in `bridge.rs`). Nothing of the window's card or the
//! notifications goes to the service.
//!
//! # The second part
//!
//! The programs with sensors of their own (`programs.rs`, on the window's
//! one list in `consents.rs`), the three switches of the hardware's
//! readings (`firmware.rs`), the backup (`backup.rs`) and the report
//! (`report.rs`, with `report_dialog.rs` and `detailed.rs`). The
//! three switches stand only where the service offers them, and the
//! conditions are this page's ([`offers`]); they are stored as the rule's
//! thresholds are (`Change::Switch`).

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
mod accounts;
pub(crate) mod action;
mod backup;
// The page's cases that ask the drawn page, on the tests' window.
#[cfg(test)]
#[cfg(feature = "mock")]
mod cases;
pub(crate) mod detailed;
mod firmware;
mod notifications;
mod operators;
mod programs;
mod report;
mod report_dialog;
mod rule;
mod thresholds;
mod tick;
mod window;

use egui::{Id, Rect, Ui, pos2};
use hwcockpit_config::Config;
use hwcockpit_ipc::methods::{self, Nothing};
use hwcockpit_ipc::{ConfigResult, Right, SystemInfo};
use serde_json::json;

use self::operators::Change as OperatorsChange;
use self::thresholds::Thresholds;
use crate::bridge::{Failure, FailureCode};
use crate::components::minor::Minor;
use crate::components::panel;
use crate::look::{self, Palette, SPACE, size};
use crate::model::Model;
use crate::requests::{Answer, Reply, Requests};
use crate::shell::State;
use crate::shell::focus::Landing;
use crate::shell::route::Page;
use crate::shell::text::{Face, Text, baseline_in, line_height, wrapped};
use crate::shell::toasts::Toasts;
use crate::words::{Speech, Words};

/// From how wide a page the cards stand in two columns: two cards whose
/// rows keep their control beside their words - the words' 24 em, the gap,
/// the control's column, the row's padding, the card's border - and `GAP`
/// between them (`@container`, measured in the mock on 2026-10-12: 1384 px).
pub(crate) const TWO_COLUMNS: f32 =
    2.0 * (24.0 * size::BODY + 20.0 + 300.0 + 28.0 + 2.0) + look::GAP;

/// A card head's padding above and below.
const HEAD_PAD: f32 = 9.0;

/// A change of the stored configuration this page sends.
#[derive(Debug, Clone, PartialEq)]
enum Change {
    /// The rule's thresholds set, or given back to the machine.
    Thresholds(rule::Setting),
    /// The approved accounts changed.
    Operators(OperatorsChange),
    /// One of the three switches of the hardware's readings set.
    Switch(firmware::Which, bool),
}

/// A change on its way: read, then stored, once more on a conflict.
#[derive(Debug, Clone, PartialEq)]
struct Writing {
    number: u64,
    change: Change,
    /// Whether it was sent once already and met a conflict.
    again: bool,
}

/// What the settings page keeps from frame to frame.
#[derive(Debug, Default)]
pub(crate) struct Settings {
    window: window::Window,
    rule: rule::Rule,
    operators: operators::Operators,
    /// The three switches' cards: the embedded controller, the SMU table,
    /// the notebook's fans, in that order.
    switches: [firmware::Card; 3],
    report: report::Report,
    /// The changes on their way, each by its number - every card stores
    /// for itself, as `stored.write` was called by each - and the number
    /// the next one gets.
    writings: Vec<Writing>,
    written: u64,
}

impl Settings {
    /// The page opened anew - from another page, or in a window opened again
    /// from the tray: what the cards kept goes, and they ask again. The numbers go on, so that an
    /// answer to a question of before is not taken for one of now - a change
    /// on its way is stored all the same, and nobody is told.
    pub(crate) fn reopen(&mut self) {
        let written = self.written;
        *self = Self {
            written,
            ..Self::default()
        };
    }

    /// Whether this answer is one of the page's.
    pub(crate) fn asks(reply: Reply) -> bool {
        matches!(
            reply,
            Reply::SettingsRead(_)
                | Reply::SettingsStored(_)
                | Reply::Autostart(_)
                | Reply::AutostartSet
                | Reply::AccountSid(_)
                | Reply::AccountNames(_)
                | Reply::Report(_)
                | Reply::Bundled(_)
                | Reply::TextSaved(_)
        )
    }

    /// Whether something of the page's is on its way.
    fn busy(&self) -> bool {
        !self.writings.is_empty()
            || self.window.busy()
            || self.rule.busy()
            || self.operators.busy()
            || self.report.busy()
    }

    /// A switch's card, by which it is.
    fn switch(&mut self, which: firmware::Which) -> &mut firmware::Card {
        let at = match which {
            firmware::Which::Embedded => 0,
            firmware::Which::Smu => 1,
            firmware::Which::NotebookFans => 2,
        };
        &mut self.switches[at]
    }

    /// Starts a change of the stored configuration (`stored.write`): the
    /// configuration is read first, and the change applied to what comes.
    fn write(&mut self, change: Change, requests: &mut Requests) {
        self.written += 1;
        self.writings.push(Writing {
            number: self.written,
            change,
            again: false,
        });
        requests.ask::<methods::ConfigGet>(&Nothing {}, Reply::SettingsRead(self.written));
    }

    /// Takes the answer to one of the page's questions.
    pub(crate) fn answered(
        &mut self,
        reply: Reply,
        answer: &Answer,
        requests: &mut Requests,
        toasts: &mut Toasts,
        now: f64,
        speech: &Speech,
    ) {
        let words: &dyn Words = &**speech;
        match reply {
            Reply::SettingsRead(number) => self.read(number, answer, requests, toasts, now, speech),
            Reply::SettingsStored(number) => {
                self.stored(number, answer, requests, toasts, now, speech);
            }
            Reply::Autostart(_) | Reply::AutostartSet => {
                self.window
                    .answered(reply, answer, requests, toasts, now, words);
            }
            Reply::AccountSid(_) | Reply::AccountNames(_) => {
                self.operators.answered(reply, answer, words);
            }
            Reply::Report(number) => self.report.answered(number, answer, toasts, now, words),
            Reply::Bundled(number) => self.report.bundled(number, answer, toasts, now, words),
            Reply::TextSaved(kind) => self.report.saved(kind, answer, toasts, now, words),
            _ => {}
        }
    }

    /// The configuration read for a change: the change applied to it and
    /// stored on its revision.
    fn read(
        &mut self,
        number: u64,
        answer: &Answer,
        requests: &mut Requests,
        toasts: &mut Toasts,
        now: f64,
        speech: &Speech,
    ) {
        let Some(writing) = self
            .writings
            .iter()
            .find(|writing| writing.number == number)
            .cloned()
        else {
            return;
        };
        let current = match answer {
            Ok(value) => serde_json::from_value::<ConfigResult>(value.clone())
                .map_err(|error| Failure::logged(FailureCode::ProtocolError, &error)),
            Err(failure) => Err(failure.clone()),
        };
        let current = match current {
            Ok(current) => current,
            Err(failure) => {
                self.failed(number, &failure, toasts, now, speech);
                return;
            }
        };
        let next: Config = match &writing.change {
            Change::Thresholds(setting) => {
                thresholds::with_thresholds(&current.config, setting.thresholds())
            }
            Change::Operators(OperatorsChange::Approve { sid, .. }) => {
                accounts::with_approved(&current.config, sid)
            }
            Change::Operators(OperatorsChange::Withdraw { sid, .. }) => {
                accounts::with_withdrawn(&current.config, sid)
            }
            Change::Switch(which, on) => {
                let mut next = current.config.clone();
                match which {
                    firmware::Which::Embedded => next.general.embedded_controller = *on,
                    firmware::Which::Smu => next.general.smu_table = *on,
                    firmware::Which::NotebookFans => next.general.asus_firmware_fans = *on,
                }
                next
            }
        };
        requests.ask::<methods::ConfigPutStored>(
            &hwcockpit_ipc::ConfigPut {
                base_revision: current.revision,
                config: next,
                accept_warnings: false,
            },
            Reply::SettingsStored(number),
        );
    }

    /// A change stored, or refused; once more on a conflict.
    fn stored(
        &mut self,
        number: u64,
        answer: &Answer,
        requests: &mut Requests,
        toasts: &mut Toasts,
        now: f64,
        speech: &Speech,
    ) {
        let Some(at) = self
            .writings
            .iter()
            .position(|writing| writing.number == number)
        else {
            return;
        };
        match answer {
            Err(failure) if failure.code == FailureCode::Conflict && !self.writings[at].again => {
                self.writings[at].again = true;
                requests.ask::<methods::ConfigGet>(&Nothing {}, Reply::SettingsRead(number));
            }
            Err(failure) => self.failed(number, &failure.clone(), toasts, now, speech),
            Ok(_) => {
                let writing = self.writings.remove(at);
                let words: &dyn Words = &**speech;
                match writing.change {
                    Change::Thresholds(set) => self.rule.stored(set, toasts, now, words),
                    Change::Operators(change) => {
                        self.operators.stored(&change, toasts, now, words);
                    }
                    Change::Switch(which, on) => {
                        self.switch(which).stored(which, on, toasts, now, words);
                    }
                }
            }
        }
    }

    /// Why a change did not go through, said by the card it was of.
    fn failed(
        &mut self,
        number: u64,
        failure: &Failure,
        toasts: &mut Toasts,
        now: f64,
        speech: &Speech,
    ) {
        let Some(at) = self
            .writings
            .iter()
            .position(|writing| writing.number == number)
        else {
            return;
        };
        let writing = self.writings.remove(at);
        let words: &dyn Words = &**speech;
        let locale = speech.locale();
        match writing.change {
            Change::Thresholds(_) => self.rule.failed(failure, toasts, now, words, locale),
            Change::Operators(_) => self.operators.failed(failure, toasts, now, words, locale),
            Change::Switch(which, _) => {
                self.switch(which)
                    .failed(which, failure, toasts, now, words);
            }
        }
    }
}

/// Which of the three switches the service offers (`ec`, `smu`,
/// `notebook_fans`): the board's embedded controller
/// where its map is listed (ADR-0181), the SMU table where it is offered
/// (ADR-0183), an ASUS notebook's fans on a model not listed that has the
/// firmware's interface - off, read or stopped (ADR-0185).
fn offers(info: Option<&SystemInfo>) -> (bool, bool, bool) {
    let Some(info) = info else {
        return (false, false, false);
    };
    let value = serde_json::to_value(info).unwrap_or_default();
    let embedded = value["embedded_controller"]["listed"] == json!(true);
    let smu = value["processor"]["smu"]["offered"] == json!(true);
    let fans = value["notebook_fans"]["listed"] == json!(false)
        && ["off", "reading", "stopped"]
            .iter()
            .any(|state| value["notebook_fans"]["state"] == json!(state));
    (embedded, smu, fans)
}

/// Draws the page in its column, from its top; says how tall it came out.
pub(crate) fn show(ui: &Ui, column: Rect, model: &Model, state: &mut State) -> f32 {
    let mut page = std::mem::take(&mut state.settings);
    let height = draw(ui, column, model, &mut page, state);
    state.settings = page;
    height
}

/// Paints a card's head - its name, and where it has one the quiet remark
/// at the far end: on the name's baseline
/// where both fit with 14 px between them, on a line of its own
/// 4 px under the name otherwise. Says where the head's border ends.
/// The info page draws its cards' heads with it too.
pub(crate) fn card_head(
    ui: &Ui,
    left: f32,
    top: f32,
    width: f32,
    name: &str,
    aside: Option<&str>,
    palette: &Palette,
) -> f32 {
    let band = panel::ground(ui);
    let painter = ui.painter();
    let inner_left = left + 1.0 + SPACE[6];
    let inner = width - 2.0 - 2.0 * SPACE[6];
    let line = line_height(size::HEAD);
    let row_top = top + 1.0 + HEAD_PAD;
    let named = Text::new(painter, name, Face::Semibold, size::HEAD, 0.0, palette.ink);
    let name_above = named.baseline_in(line);
    let mut bottom = row_top + line;
    let mut baseline = row_top + name_above;
    if let Some(aside) = aside {
        let small = line_height(size::SMALL);
        let said = Text::new(
            painter,
            aside,
            Face::Body,
            size::SMALL,
            0.0,
            palette.ink_faint,
        );
        let aside_above = baseline_in(Face::Body, size::SMALL, small);
        if named.width() + SPACE[6] + said.width() <= inner + 0.01 {
            // One row aligned on the baselines, as tall as its two boxes.
            let above = name_above.max(aside_above);
            let below = (line - name_above).max(small - aside_above);
            baseline = row_top + above;
            said.paint_on_baseline(painter, inner_left + inner - said.width(), baseline);
            bottom = row_top + above + below;
        } else {
            let mut y = bottom + SPACE[1];
            for text in wrapped(
                painter,
                aside,
                Face::Body,
                size::SMALL,
                palette.ink_faint,
                inner,
                0.0,
            ) {
                text.paint_in_line(painter, pos2(inner_left, y), small);
                y += small;
            }
            bottom = y;
        }
    }
    named.paint_on_baseline(painter, inner_left, baseline);
    // The card's name is its heading.
    let named_rect = Rect::from_min_size(
        pos2(inner_left, baseline - name_above),
        egui::vec2(named.width(), line),
    );
    crate::shell::access::Told::heading(name, 2).at(
        ui,
        Id::NULL.with(("card heading", name)),
        named_rect,
    );
    let end = bottom + HEAD_PAD;
    panel::head(
        ui,
        Some(band),
        left + 1.0,
        width - 2.0,
        top + 1.0,
        end,
        palette,
    );
    end + 1.0
}

/// A card is a region named by its heading, whose texts and controls are
/// read under it, as every card of the settings, the service's and the info
/// page is drawn. Told once the card's frame is known.
pub(crate) fn card_region(ui: &Ui, name: &str, rect: Rect) {
    crate::shell::access::Told::new(egui::accesskit::Role::Region)
        .named(name)
        .container()
        .keeps_texts()
        .at(ui, Id::NULL.with(("card region", name)), rect);
}

/// A card with a head of `name`, its body drawn by `body` from under the
/// head (the card's inside: its left, its top, its width), framed round
/// both; says how tall it came out.
pub(crate) fn card(
    ui: &Ui,
    left: f32,
    top: f32,
    width: f32,
    name: &str,
    palette: &Palette,
    body: impl FnOnce(f32, f32, f32) -> f32,
) -> f32 {
    let ground = panel::ground(ui);
    let under = card_head(ui, left, top, width, name, None, palette);
    let end = body(left + 1.0, under, width - 2.0);
    let frame = Rect::from_min_max(pos2(left, top), pos2(left + width, end + 1.0));
    panel::frame(ui, ground, frame, palette);
    card_region(ui, name, frame);
    end + 1.0 - top
}

/// The line where the service's card stood (`moved`): the sentence in the
/// ink of a note at `size::TEXT`, the way to the service's page 8 px
/// after it on its baseline, or 4 px under it where the line has no
/// room. Says how tall it came out, and whether the way was taken.
fn moved(
    ui: &Ui,
    id: Id,
    left: f32,
    top: f32,
    width: f32,
    palette: &Palette,
    state: &mut State,
) -> (f32, bool) {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let painter = ui.painter();
    let line = line_height(size::TEXT);
    let button = Minor::new(painter, words.service_page(), palette);
    let lines = wrapped(
        painter,
        words.settings_service_moved(),
        Face::Body,
        size::TEXT,
        palette.ink_faint,
        width,
        0.0,
    );
    let one = lines.len() == 1;
    let last = lines.last().map_or(0.0, Text::width);
    let above = baseline_in(Face::Body, size::TEXT, line);
    let (text_top, button_at, bottom) = if one && last + SPACE[3] + button.width() <= width + 0.01 {
        // One line aligned on the baselines: the button's 24 px and the
        // sentence's line on its word's baseline.
        let text_top = top + Minor::baseline() - above;
        (
            text_top,
            pos2(left + last + SPACE[3], top),
            top + Minor::height().max(text_top - top + line),
        )
    } else {
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        let text_bottom = top + lines.len() as f32 * line;
        (
            top,
            pos2(left, text_bottom + SPACE[1]),
            text_bottom + SPACE[1] + Minor::height(),
        )
    };
    let mut y = text_top;
    for text in &lines {
        text.paint_in_line(painter, pos2(left, y), line);
        y += line;
    }
    let pressed = button.show(ui, id, button_at, true, palette, state);
    (bottom - top, pressed)
}

#[expect(
    clippy::too_many_lines,
    reason = "the page's cards in the order the page is read in"
)]
fn draw(ui: &Ui, column: Rect, model: &Model, page: &mut Settings, state: &mut State) -> f32 {
    let palette = state.palette();
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let id = Id::NULL.with("settings");
    let connected = model.connected;
    let rights = model
        .connection
        .as_ref()
        .map(|connection| connection.rights.clone())
        .unwrap_or_default();
    let can_manage = connected && rights.contains(&Right::Manage);
    let stored = model
        .profiles
        .as_ref()
        .and_then(|profiles| profiles.stored.as_ref());

    let title = crate::shell::title::lede(
        ui,
        column,
        words.settings(),
        words.settings_lede(),
        &palette,
    );
    let left = column.min.x;
    let width = column.width();
    let two = width >= TWO_COLUMNS;
    let cell = if two {
        (width - look::GAP) / 2.0
    } else {
        width
    };
    let top = column.min.y + title + look::GAP;
    let mut y = top;
    let mut changes: Vec<Change> = Vec::new();

    // The left column: the window's card, the emergency rule's, the
    // approved accounts, and the second part's cards under them.
    let ground = panel::ground(ui);
    let body = card_head(
        ui,
        left,
        y,
        cell,
        words.appearance_section(),
        None,
        &palette,
    );
    let end = window::rows(
        ui,
        id.with("window"),
        left + 1.0,
        body,
        cell - 2.0,
        &mut page.window,
        &palette,
        state,
    );
    let frame = Rect::from_min_max(pos2(left, y), pos2(left + cell, end + 1.0));
    panel::frame(ui, ground, frame, &palette);
    card_region(ui, words.appearance_section(), frame);
    y = end + 1.0 + look::GAP;

    let ground = panel::ground(ui);
    let body = card_head(ui, left, y, cell, words.rule(), None, &palette);
    let facts = rule::Facts {
        connected,
        can_manage,
        info: model.info.as_ref(),
        thresholds: stored.map_or(rule::Stored::NotRead, |stored| {
            stored
                .0
                .config
                .safety
                .emergency
                .as_ref()
                .map_or(rule::Stored::Auto, |set| {
                    rule::Stored::Own(Thresholds::of(set))
                })
        }),
    };
    let (end, change) = rule::body(
        ui,
        id.with("rule"),
        left + 1.0,
        body,
        cell - 2.0,
        &mut page.rule,
        &facts,
        &palette,
        state,
    );
    if let Some(change) = change {
        changes.push(Change::Thresholds(change));
    }
    let frame = Rect::from_min_max(pos2(left, y), pos2(left + cell, end + 1.0));
    panel::frame(ui, ground, frame, &palette);
    card_region(ui, words.rule(), frame);
    y = end + 1.0 + look::GAP;

    let ground = panel::ground(ui);
    let body = card_head(ui, left, y, cell, words.operators(), None, &palette);
    let operators = stored.map(|stored| stored.0.config.security.operators.as_slice());
    let withheld = stored.is_some_and(|stored| {
        stored
            .0
            .withheld
            .iter()
            .any(|path| path == "security.operators")
    });
    let locked = operators::locked(connected, operators.is_some(), can_manage, words);
    let (end, change) = operators::body(
        ui,
        id.with("operators"),
        left + 1.0,
        body,
        cell - 2.0,
        &mut page.operators,
        operators,
        withheld,
        locked,
        &palette,
        state,
    );
    if let Some(change) = change {
        changes.push(Change::Operators(change));
    }
    let frame = Rect::from_min_max(pos2(left, y), pos2(left + cell, end + 1.0));
    panel::frame(ui, ground, frame, &palette);
    card_region(ui, words.operators(), frame);
    y = end + 1.0 + look::GAP;

    // The programs that deliver sensors of their own.
    let can_operate = connected && rights.contains(&Right::Operate);
    y += card(
        ui,
        left,
        y,
        cell,
        words.programs(),
        &palette,
        |inside, top, width| {
            programs::body(
                ui,
                id.with("programs"),
                inside,
                top,
                width,
                connected,
                can_operate,
                &palette,
                state,
            )
        },
    ) + look::GAP;

    // Where offered, the three switches.
    let (embedded, smu, fans) = offers(model.info.as_ref());
    for (offered, which) in [
        (embedded, firmware::Which::Embedded),
        (smu, firmware::Which::Smu),
        (fans, firmware::Which::NotebookFans),
    ] {
        let Some(doing) = model
            .info
            .as_ref()
            .filter(|_| offered)
            .and_then(|info| firmware::Doing::of(info, which))
        else {
            continue;
        };
        let facts = firmware::Facts {
            which,
            connected,
            can_manage,
            stored: stored.map(|stored| which.stored(&stored.0.config.general)),
            doing: &doing,
        };
        let mut asked = None;
        let mut switch = *page.switch(which);
        y += card(
            ui,
            left,
            y,
            cell,
            firmware::name(which, words),
            &palette,
            |inside, top, width| {
                let (end, change) = firmware::body(
                    ui,
                    id.with(which.key()),
                    inside,
                    top,
                    width,
                    &mut switch,
                    &facts,
                    &palette,
                    state,
                );
                asked = change;
                end
            },
        ) + look::GAP;
        *page.switch(which) = switch;
        if let Some(on) = asked {
            changes.push(Change::Switch(which, on));
        }
    }
    let left_bottom = y - look::GAP;

    // The right column: the notifications, the line where the service's
    // card stood, the backup and the report.
    let (right, mut y) = if two {
        (left + cell + look::GAP, top)
    } else {
        (left, y)
    };
    let ground = panel::ground(ui);
    let body = card_head(
        ui,
        right,
        y,
        cell,
        words.notify_section(),
        Some(words.notify_windows()),
        &palette,
    );
    let end = notifications::rows(
        ui,
        id.with("notifications"),
        right + 1.0,
        body,
        cell - 2.0,
        &palette,
        state,
    );
    let frame = Rect::from_min_max(pos2(right, y), pos2(right + cell, end + 1.0));
    panel::frame(ui, ground, frame, &palette);
    card_region(ui, words.notify_section(), frame);
    y = end + 1.0 + look::GAP;

    let (tall, to_service) = moved(ui, id.with("moved"), right, y, cell, &palette, state);
    if to_service && state.go(Page::Service) {
        state.focus.land(ui, Landing::Title);
    }
    y += tall + look::GAP;

    // The backup and the report.
    y += card(
        ui,
        right,
        y,
        cell,
        words.backup_section(),
        &palette,
        |inside, top, width| {
            backup::rows(
                ui,
                id.with("backup"),
                inside,
                top,
                width,
                connected,
                can_operate,
                can_manage,
                &palette,
                state,
            )
        },
    ) + look::GAP;
    y += card(
        ui,
        right,
        y,
        cell,
        words.report_section(),
        &palette,
        |inside, top, width| {
            report::rows(
                ui,
                id.with("report"),
                inside,
                top,
                width,
                &mut page.report,
                connected,
                can_operate,
                &palette,
                state,
            )
        },
    ) + look::GAP;
    let right_bottom = y - look::GAP;

    // What the cards asked to store.
    for change in changes {
        page.write(change, &mut state.requests);
    }
    if page.busy() {
        // Drawn at once when the answer lands; meanwhile on a slow beat.
        ui.ctx()
            .request_repaint_after(crate::requests::WHILE_WAITING);
    }
    left_bottom.max(right_bottom) - column.min.y
}

/// "Eigene Werte" pressed on the emergency rule's card, for a picture of
/// its fields (`pictures.rs`).
#[cfg(test)]
#[cfg(feature = "mock")]
pub(crate) fn own(state: &mut State) {
    state.settings.rule.choose(rule::Way::Own);
}

#[cfg(test)]
mod tests;
