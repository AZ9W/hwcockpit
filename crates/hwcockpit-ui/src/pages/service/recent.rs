// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the service last did: the card "Zuletzt" of its page (ADR-0129): a
//! handful of the occasions the service named
//! about itself, newest first.
//!
//! **The events page's list, narrowed and cut short.** The same ask of the
//! same buffer (`log.tail` at `info`, five hundred lines - `pages/events.rs`,
//! whose state this card keeps a second one of), the same pairing and
//! folding (`occasions`), the same sentences and the same care about an end
//! that is not in the buffer (`ongoing`). What this card adds is the
//! choice: only what is about the service as a whole (`about_service`), and
//! only the newest six.
//!
//! **Asked when the card is drawn and on its button, and at no other time**
//! (ADR-0034; NF-004). A list in hand stays when the connection goes;
//! with the service gone at the time of the ask the card says that the list
//! cannot be asked for, and where the log file is.
//!
//! Measured on 2026-10-31: the body padded 10,
//! 14 and 12, a row 18.13 px and 7 apart, the moment and the sentence 8
//! apart, the buttons 10 under the list.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{Id, Pos2, Ui, pos2};

use crate::components::copy_text::CopyText;
use crate::components::minor::Minor;
use crate::emergency::hold_of;
use crate::events::{Now, Occasion, about_service, lasted, occasions, ongoing};
use crate::logs::DEFAULT_LOG_FOLDER;
use crate::look::{Palette, SPACE, size};
use crate::model::Model;
use crate::pages::events::{Events, Unanswered};
use crate::requests::Reply;
use crate::shell::State;
use crate::shell::focus::Landing;
use crate::shell::route::Page;
use crate::shell::text::{Face, Text, baseline_in, line_height, wrapped};
use crate::shell::toasts::ToastKind;
use crate::words::Words;

/// How many occasions the card shows: a handful, on a page of five cards.
const SHOWN: usize = 6;

/// The gap between two rows of the list.
const ROW_GAP: f32 = 7.0;

/// Every occasion about the service itself in the lines, newest first
/// (`own`): the card shows the newest [`SHOWN`] of them.
fn own_of(entries: &[hwcockpit_ipc::LogEntry], words: &dyn Words) -> Vec<Occasion> {
    let said = |code: &str, fields: Option<&str>| words.event_code(code, fields);
    occasions(entries, &said)
        .into_iter()
        .filter(about_service)
        .collect()
}

/// What a press in the card asks for.
enum Pressed {
    Again,
    Events,
    Copy(String),
}

/// Draws the card from `left` and `top`, `width` wide; says how tall its
/// content came out.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the card's parts in the document's order, and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    left: f32,
    top: f32,
    width: f32,
    recent: &mut Events,
    model: &Model,
    palette: &Palette,
    state: &mut State,
) -> f32 {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let painter = ui.painter();
    let own = own_of(recent.entries(), words);
    let shown = &own[..own.len().min(SHOWN)];
    let status = model.status.as_ref();
    let still = ongoing(
        &own,
        Now {
            holds: hold_of(status).is_some(),
            alarms: status.map_or(&[], |status| status.alarms.as_slice()),
        },
    );

    let band = crate::components::panel::ground(ui);
    let (baseline, head_bottom) = super::head_name(ui, left, top, words.service_recent(), palette);
    // How much of what there is the card shows, as the quiet remark at the
    // far end of the head.
    if !shown.is_empty() {
        let aside = Text::new(
            painter,
            &words.service_recent_shown(shown.len(), own.len()),
            Face::Body,
            size::SMALL,
            0.0,
            palette.ink_faint,
        );
        aside.paint_on_baseline(
            painter,
            left + width - 1.0 - SPACE[6] - aside.width(),
            baseline,
        );
    }
    crate::components::panel::head(
        ui,
        Some(band),
        left + 1.0,
        width - 2.0,
        top + 1.0,
        head_bottom,
        palette,
    );
    let inner_left = left + 1.0 + SPACE[6];
    let inner = width - 2.0 - 2.0 * SPACE[6];
    let mut y = head_bottom + 1.0 + SPACE[4];
    let text = line_height(size::TEXT);
    let mut pressed = None;
    let sentence = |y: f32, said: &str| -> f32 {
        let lines = wrapped(
            painter,
            said,
            Face::Body,
            size::TEXT,
            palette.ink_faint,
            inner,
            0.0,
        );
        super::lines_at(ui, &lines, inner_left, y, text)
    };
    match recent.unanswered(model.connected) {
        Some(Unanswered::Loading) => y = sentence(y, words.loading()),
        Some(Unanswered::Offline) => {
            y = sentence(y, words.service_recent_offline());
            // Where the log file is: the folder the service named, the
            // default one where it has never spoken, and nothing where it
            // said it writes no file.
            let folder = match &model.info {
                None => Some(DEFAULT_LOG_FOLDER.to_owned()),
                Some(info) => info.logging.directory.clone(),
            };
            if let Some(folder) = folder {
                y += SPACE[4];
                let (end, copy) = copy_text(
                    ui,
                    id.with("copy"),
                    pos2(inner_left, y),
                    inner,
                    &folder,
                    palette,
                    state,
                );
                if copy {
                    pressed = Some(Pressed::Copy(folder));
                }
                y = end;
            }
        }
        Some(Unanswered::Back) => y = sentence(y, &words.log_back(words.refresh())),
        Some(Unanswered::Failed) => y = sentence(y, words.log_failed()),
        None if shown.is_empty() => y = sentence(y, words.service_recent_none()),
        None => {
            for (place, event) in shown.iter().enumerate() {
                if place > 0 {
                    y += ROW_GAP;
                }
                let span = lasted(event)
                    .map(|seconds| words.lasted_for(seconds))
                    .or_else(|| {
                        event.running.then(|| {
                            if still.contains(&place) {
                                words.event_ongoing(&event.code).to_owned()
                            } else {
                                words.event_end_unknown().to_owned()
                            }
                        })
                    });
                y += row(
                    ui,
                    inner_left,
                    inner,
                    y,
                    &words.moment_with_day(event.at),
                    &words.event_said(event),
                    span.as_deref(),
                    palette,
                );
            }
        }
    }

    // The button that asks again and the way to the events page.
    y += SPACE[4];
    let again = Minor::new(painter, words.refresh(), palette);
    if again.show(
        ui,
        id.with("again"),
        pos2(inner_left, y),
        !recent.busy(),
        palette,
        state,
    ) {
        pressed = Some(Pressed::Again);
    }
    let events = Minor::new(painter, words.open_events(), palette);
    if events.show(
        ui,
        id.with("events"),
        pos2(inner_left + again.width() + SPACE[3], y),
        true,
        palette,
        state,
    ) {
        pressed = Some(Pressed::Events);
    }
    y += Minor::height();

    match pressed {
        Some(Pressed::Again) => recent.ask_as(&mut state.requests, Reply::RecentLines),
        Some(Pressed::Events) => {
            if state.go(Page::Events) {
                state.focus.land(ui, Landing::Title);
            }
        }
        Some(Pressed::Copy(folder)) => {
            ui.ctx().copy_text(folder);
            let now = ui.input(|input| input.time);
            let said = state.speech.log_copied();
            state.toasts.show(ToastKind::Ok, said, None, now);
        }
        None => {}
    }
    y + SPACE[5] + 1.0 - top
}

/// A path to copy: the path in the digits' face at
/// `size::TEXT` in the dimmer ink (`components/copy_text.rs`). Says where
/// it ends, and whether the button was pressed.
fn copy_text(
    ui: &Ui,
    id: Id,
    at: Pos2,
    width: f32,
    path: &str,
    palette: &Palette,
    state: &mut State,
) -> (f32, bool) {
    let words = state.speech;
    let copy = CopyText::new(
        ui.painter(),
        path,
        size::TEXT,
        palette.ink_dim,
        words.info_copy_path(),
        palette,
    );
    let pressed = copy.show(ui, id, at, width, palette, state);
    (at.y + copy.height(width), pressed)
}

/// One row of the list: the moment, the sentence - broken
/// where it is longer than its room, and under the moment where the row
/// has not even 14 em of the type for it - and the span after it, on the
/// first line's baseline. Says how tall it came out.
#[expect(clippy::too_many_arguments, reason = "its place and its three parts")]
fn row(
    ui: &Ui,
    left: f32,
    width: f32,
    top: f32,
    when: &str,
    said: &str,
    lasted: Option<&str>,
    palette: &Palette,
) -> f32 {
    let painter = ui.painter();
    let line = line_height(size::DETAIL);
    let when = Text::new(
        painter,
        when,
        Face::Body,
        size::DETAIL,
        0.0,
        palette.ink_faint,
    );
    let when_width = when.tabular_width(painter);
    let span = lasted.map(|lasted| {
        Text::new(
            painter,
            lasted,
            Face::Mono,
            size::NOTE,
            0.0,
            palette.ink_faint,
        )
    });
    let span_room = span.as_ref().map_or(0.0, |span| span.width() + SPACE[3]);
    let least = 14.0 * size::DETAIL;
    let beside = when_width + SPACE[3] + least + span_room <= width + 0.01;
    let baseline = top + baseline_in(Face::Body, size::DETAIL, line);
    when.paint_on_baseline(painter, left, baseline);
    let (x, said_top) = if beside {
        (left + when_width + SPACE[3], top)
    } else {
        (left, top + line + SPACE[0])
    };
    let room = left + width - x - span_room;
    let lines = wrapped(
        painter,
        said,
        Face::Body,
        size::DETAIL,
        palette.ink_dim,
        room.max(0.0),
        0.0,
    );
    let said_baseline = said_top + baseline_in(Face::Body, size::DETAIL, line);
    let mut widest: f32 = 0.0;
    for (at, text) in lines.iter().enumerate() {
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        let down = line * at as f32;
        text.paint_on_baseline(painter, x, said_baseline + down);
        widest = widest.max(text.width());
    }
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let mut height = said_top - top + line * lines.len().max(1) as f32;
    if let Some(span) = span {
        let said_width = if lines.len() > 1 { room } else { widest };
        span.paint_on_baseline(painter, x + said_width + SPACE[3], said_baseline);
        let mono = line_height(size::NOTE);
        let span_top = said_baseline - baseline_in(Face::Mono, size::NOTE, mono);
        height = height.max(span_top + mono - top);
    }
    height
}

#[cfg(test)]
mod tests {
    //! What it last did: the card's choice out of the events page's list.

    use hwcockpit_ipc::LogEntry;

    use super::*;
    use crate::words::Speech;

    fn line(seconds: u64, code: &str, level: &str, fields: &str) -> LogEntry {
        LogEntry {
            at: seconds * 1000,
            level: level.to_owned(),
            target: "hwcockpitd".to_owned(),
            message: code.to_owned(),
            code: Some(code.to_owned()),
            fields: fields.to_owned(),
        }
    }

    #[test]
    fn it_lists_what_is_about_the_service_itself_newest_first() {
        let words = Speech::default();
        let own = own_of(
            &[
                line(1, "controls_released", "info", ""),
                line(2, "fan_stopped", "warn", "control=\"lpc/x/control/1\""),
                line(3, "controls_resumed", "info", ""),
                line(4, "panicked", "error", ""),
            ],
            &*words,
        );
        let codes: Vec<&str> = own.iter().map(|one| one.code.as_str()).collect();
        // The outputs' occasions are the events page's.
        assert_eq!(codes, ["panicked", "controls_resumed", "controls_released"]);
    }

    #[test]
    fn it_shows_a_handful_and_says_how_many_of_how_many() {
        let words = Speech::default();
        let codes = [
            "service_failed",
            "panicked",
            "restore_rescued",
            "restore_incomplete",
            "hand_back_failed",
            "configuration_unreadable",
            "configuration_warned",
            "not_elevated",
            "loop_stalled",
        ];
        let lines: Vec<LogEntry> = (0..9)
            .zip(codes)
            .map(|(at, code)| line(at, code, "error", ""))
            .collect();
        let own = own_of(&lines, &*words);
        assert_eq!(own.len(), 9);
        assert_eq!(own[..own.len().min(SHOWN)].len(), 6);
        assert_eq!(
            words.service_recent_shown(6, own.len()),
            "die letzten 6 von 9 im Puffer"
        );
    }
}
