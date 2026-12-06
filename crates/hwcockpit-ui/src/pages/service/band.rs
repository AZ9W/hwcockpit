// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How the service stands: the band at the top of its page, with the actions
//! that fit that state (ADR-0129).
//!
//! One mark, one sentence that says whether it runs, and under it what
//! follows from that; at its far end the buttons: restart and stop for a
//! service that runs, start for one that is stopped. **Which state it is,
//! is not decided here** (`standing.rs`); this draws one sentence per state,
//! and for the two in which the witnesses disagree it says so.
//!
//! **The actions are the window's own.** Start is the connection panel's
//! start (`shell/starting.rs`): one press of either button is one elevated
//! run, and both wait together; it carries the shield, as Windows asks
//! after it. What came of a start pressed here stands under the buttons,
//! across the band. Stop and restart only raise their question
//! (`dialogs/service_stop.rs`), whose answer is
//! carried out and said in the dialog.
//!
//! Laid out padded 12 and 14, the sentences taking the room and wrapping,
//! no narrower than 26 em of the body; the buttons their own width, 16 px
//! after them and in the middle of the row - or under the sentences, 10
//! lower, where the row has no room for both.

use egui::{CursorIcon, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use hwcockpit_ipc::SystemStatus;

use super::standing::{Offer, Standing};
use crate::components::bar_button::{self, BarButton};
use crate::look::{Palette, SPACE, mix_srgb, size};
use crate::model::Model;
use crate::service::{ServiceFacts, ServiceStartType};
use crate::shell::access::Told;
use crate::shell::focus::{Ring, activated};
use crate::shell::icons::{self, Icon};
use crate::shell::light::Tally;
use crate::shell::starting::{Outcome, Phase, Place};
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::shell::{State, radius, snapped};
use crate::words::Words;

/// The sentences' least width beside the buttons: 26 em of the body.
const STATE_LEAST: f32 = 26.0 * size::BODY;

/// The gap between the sentences and the buttons (16 px), between the
/// rows when they wrap (10 px), and between two buttons (8 px).
const COLUMN_GAP: f32 = SPACE[7];
const ROW_GAP: f32 = SPACE[4];
const BUTTON_GAP: f32 = SPACE[3];

/// What the band is handed.
pub(super) struct Band<'a> {
    pub(super) standing: Standing,
    pub(super) offers: &'a [Offer],
    pub(super) facts: Option<&'a ServiceFacts>,
    pub(super) status: Option<&'a SystemStatus>,
    pub(super) tally: Option<Tally>,
    /// Since when the service that answers runs, by this machine's clock.
    pub(super) since: Option<u64>,
    /// Now, by the same clock: "since" carries its day where that is not
    /// today.
    pub(super) now_ms: u64,
    /// Whether the page shows a folder of the log, for a failed start to
    /// point at.
    pub(super) log_shown: bool,
}

/// What a press in the band asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Pressed {
    Start,
    /// "Dienst beenden …" and "Dienst neu starten …": their question.
    Stop,
    Restart,
}

/// The tone of the mark: green only where the service runs and answers,
/// amber where the two witnesses disagree or one is missing, the plain ink
/// for a service that is simply stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tone {
    Good,
    Warn,
    Plain,
}

/// The band's words for a state: its sentence, what follows from it, the
/// mark and its tone (`said`).
struct Said {
    head: String,
    more: Vec<String>,
    icon: Icon,
    tone: Tone,
}

/// Since when, as the clock of this machine writes it - with the day where
/// that is not today: a service started with Windows runs for days, and
/// "seit 08:52:10" would then be read as this morning.
fn since_said(since: u64, now_ms: u64, words: &dyn Words) -> String {
    let day =
        |at: u64| crate::words::locale::local_moment(at).map(|at| (at.year, at.month, at.day));
    if day(since) == day(now_ms) {
        words.moment(since)
    } else {
        words.moment_with_day(since)
    }
}

/// What the service that answers is doing about the fans, in the status
/// bar's own count (`regulation`): nothing before the status, and nothing
/// before a frame has said what each output got.
fn regulation(band: &Band<'_>, words: &dyn Words) -> Option<String> {
    let status = band.status?;
    if !status.regulating {
        return Some(words.service_holds(status.holding.as_deref()));
    }
    band.tally
        .map(|tally| words.service_regulates(tally.held, tally.of))
}

/// The band's words for the state (`said`).
fn said(band: &Band<'_>, words: &dyn Words) -> Said {
    let since = band
        .since
        .map(|since| since_said(since, band.now_ms, words));
    let regulation = regulation(band, words);
    let of = |head: &str, more: Vec<Option<String>>, icon, tone| Said {
        head: head.to_owned(),
        more: more.into_iter().flatten().collect(),
        icon,
        tone,
    };
    match band.standing {
        Standing::Running => of(
            &words.service_runs(since.as_deref()),
            vec![regulation],
            Icon::Check,
            Tone::Good,
        ),
        Standing::Unconfirmed => of(
            &words.service_runs(since.as_deref()),
            vec![regulation, Some(words.service_facts_failed().to_owned())],
            Icon::Check,
            Tone::Warn,
        ),
        Standing::Stopped => of(
            words.service_stopped(),
            vec![
                Some(words.service_bios().to_owned()),
                band.facts
                    .filter(|facts| facts.start_type == ServiceStartType::Disabled)
                    .map(|_| words.service_start_disabled().to_owned()),
            ],
            Icon::Absent,
            Tone::Plain,
        ),
        Standing::Moving => of(
            words.service_moving(),
            vec![Some(words.service_moving_why().to_owned())],
            Icon::Waiting,
            Tone::Plain,
        ),
        Standing::Missing => of(
            words.service_missing(),
            vec![Some(words.service_bios().to_owned())],
            Icon::Absent,
            Tone::Plain,
        ),
        Standing::Console => of(
            if band.facts.is_none() {
                words.service_console_missing()
            } else {
                words.service_console_stopped()
            },
            vec![regulation, Some(words.service_console_why().to_owned())],
            Icon::Info,
            Tone::Warn,
        ),
        Standing::Silent => of(
            words.service_silent(),
            vec![Some(words.service_silent_why().to_owned())],
            Icon::Warning,
            Tone::Warn,
        ),
        // Both ways, as the connection panel says it: with neither witness
        // there is nobody to say which of the two holds.
        Standing::Unseen => of(
            words.service_unseen(),
            vec![Some(words.connection_consequence().to_owned())],
            Icon::Warning,
            Tone::Warn,
        ),
        Standing::Asking => of(
            words.service_asking(),
            Vec::new(),
            Icon::Waiting,
            Tone::Plain,
        ),
    }
}

/// The start button's word, for where a press stands.
fn start_word(phase: Phase, words: &dyn Words) -> &'static str {
    match phase {
        Phase::Asking => words.waiting_for_windows(),
        Phase::Connecting => words.service_start_connecting(),
        Phase::Idle => words.service_start(),
    }
}

/// How wide the start button is: the shield of the type's size, 6 px,
/// its word, the bar button's padding and edge.
fn start_width(ui: &Ui, word: &str) -> f32 {
    bar_button::width(ui.painter(), word) + size::TEXT + SPACE[2]
}

/// Draws the band across `width` from `left` and `top`; says how tall it
/// came out and what was pressed.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the band's parts in the document's order, and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    left: f32,
    width: f32,
    top: f32,
    band: &Band<'_>,
    model: &Model,
    palette: &Palette,
    state: &mut State,
) -> (f32, Option<Pressed>) {
    let ground = crate::components::panel::ground(ui);
    let painter = ui.painter();
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let said = said(band, words);
    let inner_left = left + 1.0 + SPACE[6];
    let inner = width - 2.0 - 2.0 * SPACE[6];
    let phase = state.starting.phase();
    let button_words: Vec<(Offer, &str)> = band
        .offers
        .iter()
        .map(|offer| {
            (
                *offer,
                match offer {
                    Offer::Start => start_word(phase, words),
                    Offer::Restart => words.service_restart_button(),
                    Offer::Stop => words.service_stop_button(),
                },
            )
        })
        .collect();
    let widths: Vec<f32> = button_words
        .iter()
        .map(|(offer, word)| {
            if *offer == Offer::Start {
                start_width(ui, word)
            } else {
                bar_button::width(painter, word)
            }
        })
        .collect();
    #[expect(clippy::cast_precision_loss, reason = "two buttons at most")]
    let acts = widths.iter().sum::<f32>() + BUTTON_GAP * (widths.len().saturating_sub(1)) as f32;
    let has_acts = !widths.is_empty();
    let beside = has_acts && STATE_LEAST + COLUMN_GAP + acts <= inner + 0.01;
    let state_width = if beside {
        inner - COLUMN_GAP - acts
    } else {
        inner
    };

    // The sentences: the mark and the first in `size::HEAD`, bold; the
    // others in the body's size and the dimmer ink, 4 px apart.
    let body = line_height(size::HEAD);
    let mark = size::GLYPH;
    let head_left = inner_left + mark + SPACE[3];
    let head = wrapped(
        painter,
        &said.head,
        Face::Bold,
        size::HEAD,
        palette.ink,
        state_width - mark - SPACE[3],
        0.0,
    );
    let more: Vec<Vec<Text>> = said
        .more
        .iter()
        .map(|sentence| {
            wrapped(
                painter,
                sentence,
                Face::Body,
                size::BODY,
                palette.ink_dim,
                state_width,
                0.0,
            )
        })
        .collect();
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let state_height = body * head.len().max(1) as f32
        + more
            .iter()
            .map(|lines| SPACE[1] + body * lines.len() as f32)
            .sum::<f32>();
    let row_top = top + 1.0 + SPACE[5];
    let button_height = bar_button::height();
    let (state_top, acts_top, rows_bottom) = if beside {
        let cross = state_height.max(button_height);
        (
            row_top + (cross - state_height) / 2.0,
            row_top + (cross - button_height) / 2.0,
            row_top + cross,
        )
    } else if has_acts {
        let acts_top = row_top + state_height + ROW_GAP;
        (row_top, acts_top, acts_top + button_height)
    } else {
        (row_top, row_top, row_top + state_height)
    };
    let tone = match said.tone {
        Tone::Good => palette.good,
        Tone::Warn => palette.warn,
        Tone::Plain => palette.ink_faint,
    };
    icons::paint(
        ui,
        said.icon,
        Rect::from_min_size(
            pos2(inner_left, state_top + (body - mark) / 2.0),
            vec2(mark, mark),
        ),
        tone,
    );
    let mut y = super::lines_at(ui, &head, head_left, state_top, body);
    for lines in &more {
        y += SPACE[1];
        y = super::lines_at(ui, lines, inner_left, y, body);
    }

    // The buttons, at the far end beside the sentences or at the start under
    // them.
    let mut pressed = None;
    let mut x = if beside {
        inner_left + inner - acts
    } else {
        inner_left
    };
    for ((offer, word), wide) in button_words.iter().zip(&widths) {
        let at = pos2(x, acts_top);
        match offer {
            Offer::Start => {
                if start_button(ui, id.with("start"), at, *wide, word, palette, state) {
                    pressed = Some(Pressed::Start);
                }
            }
            Offer::Restart | Offer::Stop => {
                // They raise their question, and nothing more
                // (`stopping.ask`).
                let (asked, _) = BarButton {
                    word,
                    primary: false,
                    off: false,
                    behind: palette.bg_panel,
                }
                .show(
                    ui,
                    id.with(("act", *offer == Offer::Stop)),
                    at,
                    palette,
                    &mut state.focus,
                );
                if asked {
                    pressed = Some(if *offer == Offer::Stop {
                        Pressed::Stop
                    } else {
                        Pressed::Restart
                    });
                }
            }
        }
        x += wide + BUTTON_GAP;
    }

    // What came of a start pressed here, across the band under the two -
    // and no room while there is nothing to say.
    let mut bottom = rows_bottom;
    let mut outcome_said = None;
    if band.offers.contains(&Offer::Start)
        && let Some(outcome) = state
            .starting
            .said(model.connected, model.lost_at, Place::Page)
    {
        let (quiet, says) = match outcome {
            Outcome::Silent => (false, words.service_runs_silent().to_owned()),
            Outcome::Refused(code) => (
                code == crate::bridge::FailureCode::Declined,
                words.service_start_refusal(&code.to_string(), band.log_shown),
            ),
        };
        outcome_said = Some(says.clone());
        let top = bottom + ROW_GAP;
        let line = line_height(size::BODY);
        // What came of the press, a status region.
        crate::shell::access::region(
            ui,
            ui.scope_id().with("service outcome"),
            Rect::from_min_size(pos2(left, top), vec2(inner, 3.0 * line)),
            crate::shell::access::Tone::Status,
            &says,
        );
        // The mark inline before a failure, an em of the body on the line's
        // baseline, 0.14 em under it, a space after it.
        let lead = if quiet {
            0.0
        } else {
            let space = Text::new(painter, " ", Face::Body, size::BODY, 0.0, palette.ink).width();
            size::BODY + space
        };
        let lines = wrapped(
            painter,
            &says,
            Face::Body,
            size::BODY,
            if quiet { palette.ink_dim } else { palette.ink },
            inner,
            lead,
        );
        if !quiet {
            let baseline = top + crate::shell::text::baseline_in(Face::Body, size::BODY, line);
            let glyph = size::BODY;
            icons::paint(
                ui,
                Icon::Warning,
                Rect::from_min_size(
                    pos2(inner_left, baseline + 0.14 * glyph - glyph),
                    vec2(glyph, glyph),
                ),
                palette.warn,
            );
        }
        let mut y = top;
        for (at, text) in lines.iter().enumerate() {
            let x = if at == 0 {
                inner_left + lead
            } else {
                inner_left
            };
            text.paint_in_line(painter, pos2(x, y), line);
            y += line;
        }
        bottom = y;
    }
    let height = bottom + SPACE[5] + 1.0 - top;
    // The band is a card: its ground and its edge round what was drawn, its
    // ground under it.
    let card = Rect::from_min_size(pos2(left, top), vec2(width, height));
    crate::components::panel::frame(ui, ground, card, palette);
    // The band is a region named by what it says (`SERVICE_STANDING`), and
    // its start button points at the page's sentence that Windows will ask
    // and at what came of a start.
    Told::new(egui::Role::Region)
        .named(words.service_standing())
        .container()
        .keeps_texts()
        .at(ui, id.with("standing"), card);
    if band.offers.contains(&Offer::Start) {
        crate::shell::access::pointed(
            ui,
            id.with("start"),
            false,
            &std::iter::once(words.elevation_why().to_owned())
                .chain(outcome_said)
                .collect::<Vec<_>>(),
        );
    }
    (height, pressed)
}

/// The start button, a primary bar button with the shield: the accent's
/// tint, the shield and its word; at rest while a press is carried out,
/// which it says by the hand and by not lighting up - it keeps its focus,
/// refusing and not switched off. Says whether
/// it was pressed.
fn start_button(
    ui: &Ui,
    id: Id,
    at: egui::Pos2,
    wide: f32,
    word: &str,
    palette: &Palette,
    state: &mut State,
) -> bool {
    let painter = ui.painter();
    let busy = state.starting.busy();
    let rect = Rect::from_min_size(at, vec2(wide, bar_button::height()));
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(if busy {
            CursorIcon::Progress
        } else {
            CursorIcon::PointingHand
        });
    Told::button(word).disabled(busy).on(ui, &response);

    state.focus.stop(ui, &response, Ring::around(rect, 4.0));
    let hot = response.hovered() && !busy;
    let fill = mix_srgb(palette.accent, if hot { 0.32 } else { 0.2 }, palette.bg_row);
    let edge = mix_srgb(palette.accent, 0.55, palette.line);
    let boxed = snapped(ui, rect);
    painter.rect_filled(boxed, radius(4.0), fill);
    painter.rect_stroke(
        boxed,
        radius(4.0),
        Stroke::new(1.0, edge),
        StrokeKind::Inside,
    );
    let line = line_height(size::TEXT);
    let inside = pos2(rect.min.x + 1.0 + SPACE[4], rect.min.y + 1.0 + SPACE[1]);
    let glyph = size::TEXT;
    icons::paint(
        ui,
        Icon::Shield,
        Rect::from_min_size(
            pos2(inside.x, inside.y + (line - glyph) / 2.0),
            vec2(glyph, glyph),
        ),
        palette.ink,
    );
    Text::new(painter, word, Face::Body, size::TEXT, 0.0, palette.ink).paint_in_line(
        painter,
        pos2(inside.x + glyph + SPACE[2], inside.y),
        line,
    );
    !busy && activated(ui, &response, false)
}

#[cfg(test)]
mod tests {
    //! How it stands: the band's sentences for the two witnesses.

    use super::*;
    use crate::words::Speech;

    fn band(standing: Standing) -> Band<'static> {
        Band {
            standing,
            offers: &[],
            facts: None,
            status: None,
            tally: Some(Tally { held: 4, of: 5 }),
            since: None,
            now_ms: 0,
            log_shown: true,
        }
    }

    #[test]
    fn each_state_has_its_sentence_and_its_mark() {
        let words = Speech::default();
        let said_of = |band: &Band<'_>| said(band, &*words);
        let running = said_of(&band(Standing::Running));
        assert_eq!(running.head, "Der Dienst läuft.");
        assert_eq!((running.icon, running.tone), (Icon::Check, Tone::Good));
        // Nothing about the fans before the status has come.
        assert_eq!(running.more, Vec::<String>::new());
        let stopped = said_of(&band(Standing::Stopped));
        assert_eq!(stopped.head, words.service_stopped());
        assert_eq!(stopped.more, [words.service_bios()]);
        assert_eq!((stopped.icon, stopped.tone), (Icon::Absent, Tone::Plain));
        let console = said_of(&band(Standing::Console));
        assert_eq!(console.head, words.service_console_missing());
        assert_eq!(console.tone, Tone::Warn);
        let silent = said_of(&band(Standing::Silent));
        assert_eq!(silent.head, words.service_silent());
        let unseen = said_of(&band(Standing::Unseen));
        assert_eq!(unseen.more, [words.connection_consequence()]);
        let unconfirmed = said_of(&band(Standing::Unconfirmed));
        assert_eq!(unconfirmed.more, [words.service_facts_failed()]);
        assert_eq!(
            said_of(&band(Standing::Asking)).head,
            words.service_asking()
        );
        assert_eq!(
            said_of(&band(Standing::Missing)).head,
            words.service_missing()
        );
        assert_eq!(
            said_of(&band(Standing::Moving)).head,
            words.service_moving()
        );
    }

    #[test]
    fn a_stopped_service_that_is_disabled_says_why_it_is_not_offered_a_start() {
        let words = Speech::default();
        let facts = ServiceFacts {
            start_type: ServiceStartType::Disabled,
            ..crate::pages::service::standing::tests::the_facts()
        };
        let band = Band {
            facts: Some(&facts),
            ..band(Standing::Stopped)
        };
        assert_eq!(
            said(&band, &*words).more,
            [words.service_bios(), words.service_start_disabled()]
        );
    }

    #[test]
    fn since_when_is_said_with_its_day_where_that_is_not_today() {
        let words = Speech::default();
        // 12 October 2026, 09:06 at UTC+2; the service started at 05:54.
        let now = 1_791_788_760_000;
        let since = now - (3 * 3600 + 12 * 60) * 1000;
        assert_eq!(since_said(since, now, &*words), words.moment(since));
        let days_before = since - 3 * 24 * 3600 * 1000;
        assert_eq!(
            since_said(days_before, now, &*words),
            words.moment_with_day(days_before)
        );
    }
}
