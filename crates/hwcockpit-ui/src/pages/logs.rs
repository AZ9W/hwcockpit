// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Every line the service has said, as a thing to read through
//! (ADR-0094).
//!
//! One card that is the page, so its name is the page's heading: the head
//! with the buffer, how much of it is listed, and the service's own level
//! of recording - the one control here that changes the machine rather
//! than the view (ADR-0094); the bar with the list's own level,
//! the search, the filter by target, "Folgen", "Neu laden" and the copy;
//! the list and the column with one line whole beside it, or under it in a
//! card narrower than 1000 px; and what the buffer is, under both.
//!
//! # One list, two sizes
//!
//! The list is also drawn in the strip at the foot of the window
//! (ADR-0126), and what the two share is written once: the ask, its level
//! and the clock of "Folgen" (`logs/feed.rs`), the rows
//! (`components/log_lines.rs`), the choice of level
//! (`components/log_level.rs`) and the switch (`components/log_follow.rs`),
//! and what turns the lines into rows (`logs.rs`). What stays here is what
//! only the page has: the search, the filter by target, the column with
//! one line whole, the service's recording level.
//!
//! # Why the clock ends with the page
//!
//! The page holds a feed only while it is on screen ([`Logs::hold`], every
//! frame from `shell.rs`): leaving it drops the feed and its clock, which
//! is the whole of ADR-0094's assurance, and "Folgen" is the
//! page's own and off whenever it opens. While the window is minimised the
//! feed asks nothing; a turn that fell due is paid once it is shown.
//!
//! # A line from the strip
//!
//! A line pressed in the strip opens this page with that line picked: the
//! wish waits in the frame's state
//! (`State::wanted_line`) until the page holds its feed, which asks at the
//! strip's level, and the line is looked for in the first answer with
//! lines in it, picked, and brought to the middle of the list
//! ([`Logs::landed`]). Looked for once: a line the buffer no longer holds
//! is not there to be shown.
//!
//! # The layout
//!
//! The card fills the page's height: the
//! list takes what the bar and the sentence under it leave and scrolls in
//! itself. Two columns from a card of 1000 px, the list and
//! 340 px for the line, `GAP` apart, both the row's height; under that one
//! under the other, two rows sized to their content sharing the height: each
//! row up to its own content, equally where both want more, and what is
//! left over shared equally - the list at least 200 px where it has lines.
//!
//! Measured at 1240 by 760 on 2026-10-31: the card from 68.39 to 713.61 with its head
//! 50.39 high, the recording's bar 31.39 at the head's right end, the bar
//! from 129.78 with the search field 451.91 wide and the switch, "Neu
//! laden" and the copy wrapped to a second row at 168.08, the list from
//! 202.08, 354.06 high with nothing picked and 229.77 with the newest line
//! picked, its rows 24 px with their columns at 258, 348.86, 445.11 and
//! 570.11, the sentence under both at 683.61.
//!
//! The marks open their sheets (`explain.rs`).
//!
//! **Not built yet:** the level's choice named by its question for a screen
//! reader (the text before it labels it); and the
//! recording's bar wrapping inside itself in a
//! head too narrow for it, which only a zoomed window has - the bar goes
//! under the name whole.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
mod line;

use std::sync::Arc;

use egui::{Id, Rect, Ui, pos2, vec2};
use hwcockpit_config::LogLevel;
use hwcockpit_ipc::LogEntry;

use crate::bridge::FailureCode;
use crate::components::log_lines::{self, Lines, Look, Scroll};
use crate::components::minor::Minor;
use crate::components::select::{self, Select};
use crate::components::tag::Tag;
use crate::components::{choice, explain, log_follow, log_level, panel, search_field};
use crate::logs::feed::{Ask, Feed, Holder};
use crate::logs::{Level, LineWish, Sifted, copied, place_of, sift};
use crate::look::{self, Palette, SPACE, size};
use crate::model::Model;
use crate::requests::{Answer, Errand, Reply, Requests};
use crate::shell::State;
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::shell::toasts::{ToastKind, Toasts};
use crate::words::{Speech, Words};

/// The levels the service can record from, as its setting offers them
/// (named by `log_level_name`).
const RECORDINGS: [LogLevel; 4] = [
    LogLevel::Error,
    LogLevel::Warn,
    LogLevel::Info,
    LogLevel::Debug,
];

/// The card's width from which the line stands beside the list
/// (of the card's content box).
const TWO_COLUMNS_FROM: f32 = 1000.0;

/// The column with the line, beside the list (340 px).
const SIDE: f32 = 340.0;

/// The list's floor, for the narrow card.
const LIST_FLOOR: f32 = 200.0;

/// The head's padding above and below (9 px).
const HEAD_PAD: f32 = 9.0;

/// The search field's basis, before the bar's free room is shared
/// (200 px).
const SEARCH_BASIS: f32 = 200.0;

/// The target's list at most (180 px).
const SELECT_MOST: f32 = 180.0;

/// What the page keeps from frame to frame. Everything of it but the
/// recording level on its way is the page's own and goes with it when it
/// is left.
#[derive(Debug, Default)]
pub(crate) struct Logs {
    /// The lines, while the page is on screen.
    feed: Option<Feed>,
    /// How many feeds were made, which numbers the next one.
    feeds: u64,
    /// What is typed in the search field (`needle`).
    needle: String,
    /// The one target the list is narrowed to; empty is every one.
    target: String,
    /// Whether the page asks again by itself: off, as it comes.
    following: bool,
    /// Which line stands in the column, by where it stands in the answer:
    /// not a place in the list drawn, which shrinks while
    /// somebody types. Looked for again in each answer (`landed`).
    picked: Option<usize>,
    /// The line the strip asked this page to show, until an answer has come
    /// in which to look for it (`wanted`).
    wanted: Option<LogEntry>,
    /// A line to bring to the middle of the list once it is drawn.
    reveal: Option<usize>,
    /// The level whose change is on its way, while one is (`storing`).
    storing: Option<LogLevel>,
    /// Whether `HWCOCKPIT_LOG` decided when the level went out, for the
    /// receipt.
    overridden: bool,
    /// How the list is scrolled: from its oldest line, as it opens.
    scroll: Scroll,
    /// How far the column with the line is scrolled.
    side_scroll: f32,
    /// The rows as last sifted, with what they were sifted from: the feed,
    /// its answer, the catalogue, the search and the target.
    sifted: Option<(u64, u64, Speech, String, String, Arc<Sifted>)>,
    /// The heading's box as last drawn, where the focus lands on the page.
    pub(crate) heading: Option<Rect>,
}

impl Logs {
    /// Holds a feed while the page is on screen and none while it is not,
    /// and takes a line the strip asked for: a page that
    /// opens asks once, one that is left takes its clock with it.
    pub(crate) fn hold(&mut self, open: bool, wish: &mut Option<LineWish>) {
        if !open {
            if self.feed.is_some() {
                self.leave();
            }
            return;
        }
        if self.feed.is_none() {
            self.feeds += 1;
            self.feed = Some(Feed::new(Holder::Page, self.feeds));
            self.scroll = Scroll::TOP;
        }
        if let Some(wish) = wish.take() {
            self.show_line(wish);
        }
    }

    /// The page left: everything of its own goes with it.
    fn leave(&mut self) {
        *self = Self {
            feeds: self.feeds,
            storing: self.storing,
            overridden: self.overridden,
            ..Self::default()
        };
    }

    /// The page of a window opened again from the tray, built anew.
    pub(crate) fn reopen(&mut self) {
        self.leave();
    }

    /// Takes a line the strip asked for (`show`): asked for at the strip's
    /// level, and waited for until an answer is there. Where the level is
    /// the page's already, the ask is made again - and dropped if that very
    /// ask is on its way, which is the page having just opened.
    fn show_line(&mut self, wish: LineWish) {
        self.wanted = Some(wish.line);
        if let Some(feed) = self.feed.as_mut() {
            if feed.least() == wish.level {
                feed.reload();
            } else {
                feed.choose(wish.level);
            }
        }
    }

    /// The line waited for, for the tests of the window.
    #[cfg(test)]
    #[cfg(feature = "mock")]
    pub(crate) fn wanted(&self) -> Option<&LogEntry> {
        self.wanted.as_ref()
    }

    /// The level the page asks for, while it holds a feed.
    #[cfg(test)]
    #[cfg(feature = "mock")]
    pub(crate) fn least(&self) -> Option<Level> {
        self.feed.as_ref().map(Feed::least)
    }

    /// Types into the search field, as the pictures and the tests do.
    #[cfg(test)]
    #[cfg(feature = "mock")]
    pub(crate) fn searched(&mut self, needle: &str) {
        needle.clone_into(&mut self.needle);
    }

    /// The asks the feed wrote down.
    pub(crate) fn take_asks(&mut self) -> Vec<Ask> {
        self.feed.as_mut().map(Feed::take_asks).unwrap_or_default()
    }

    /// An answer to one of them, where the feed that asked is still there:
    /// where a line is waited for, it is looked for in the first answer
    /// with lines, picked, and brought into view (`landed`).
    ///
    /// A line picked before is looked for again in the answer by what it says,
    /// not kept at its place: with the buffer full, every answer moves the
    /// lines along, and the place would name another line - in the column, for
    /// "Kopieren" and to a screen reader. A line no longer in the answer is
    /// picked no more.
    pub(crate) fn landed(&mut self, ask: Ask, answer: Option<Vec<LogEntry>>, connected: bool) {
        let Some(feed) = self.feed.as_mut().filter(|feed| feed.id() == ask.feed) else {
            return;
        };
        let before = self.picked.and_then(|at| feed.entries().get(at)).cloned();
        if !feed.landed(ask.number, answer, connected) {
            if feed.entries().is_empty() {
                self.picked = None;
            }
            return;
        }
        self.picked = before.and_then(|line| place_of(feed.entries(), &line));
        let Some(wanted) = self.wanted.take() else {
            return;
        };
        if let Some(at) = place_of(feed.entries(), &wanted) {
            self.picked = Some(at);
            self.reveal = Some(at);
        }
    }

    /// The clock of "Folgen", once a frame: says how long until its next
    /// turn while it runs.
    pub(crate) fn follow(&mut self, now: f64, hidden: bool) -> Option<f64> {
        let following = self.following;
        self.feed
            .as_mut()
            .and_then(|feed| feed.follow(following, now, hidden))
    }

    /// Stores a level the service is to record from (`store`): out through
    /// the elevated command line, the press itself the change.
    fn store(&mut self, next: LogLevel, overridden: bool, requests: &mut Requests) {
        if self.storing.is_some() {
            return;
        }
        self.storing = Some(next);
        self.overridden = overridden;
        requests.run(Errand::LogLevel(next), Reply::RecordingSet(next));
    }

    /// What came of a level stored from here: a receipt that says where the
    /// setting has no effect, a declined prompt as a warning, anything else
    /// as a failure - the stored level left where it was.
    pub(crate) fn answered(
        &mut self,
        level: LogLevel,
        answer: &Answer,
        toasts: &mut Toasts,
        now: f64,
        words: &dyn Words,
    ) {
        self.storing = None;
        match answer {
            Ok(_) => {
                toasts.show(
                    ToastKind::Ok,
                    &words.log_level_changed(level),
                    self.overridden.then(|| words.log_level_overridden()),
                    now,
                );
            }
            Err(failure) => {
                toasts.show(
                    if failure.code == FailureCode::Declined {
                        ToastKind::Warn
                    } else {
                        ToastKind::Crit
                    },
                    words.log_level_not_changed(),
                    Some(&words.log_level_refusal(&failure.code.to_string())),
                    now,
                );
            }
        }
    }

    /// The rows listed, sifted again only where the answer, the catalogue, the
    /// search or the target changed - and shared with the frame rather than
    /// copied for it.
    fn sifted(&mut self, speech: Speech) -> Arc<Sifted> {
        let Some(feed) = self.feed.as_ref() else {
            return Arc::new(Sifted {
                rows: Vec::new(),
                targets: Vec::new(),
                held: 0,
            });
        };
        let fresh = self
            .sifted
            .as_ref()
            .is_none_or(|(id, taken, said, needle, target, _)| {
                (*id, *taken, *said) != (feed.id(), feed.taken(), speech)
                    || *needle != self.needle
                    || *target != self.target
            });
        if fresh {
            let sifted = sift(feed.entries(), &self.needle, &self.target, &*speech);
            self.sifted = Some((
                feed.id(),
                feed.taken(),
                speech,
                self.needle.clone(),
                self.target.clone(),
                Arc::new(sifted),
            ));
        }
        self.sifted.as_ref().map_or_else(
            || {
                Arc::new(Sifted {
                    rows: Vec::new(),
                    targets: Vec::new(),
                    held: 0,
                })
            },
            |(_, _, _, _, _, sifted)| Arc::clone(sifted),
        )
    }
}

/// What the recording level's place in the head holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Recording {
    /// The four levels to choose from, the stored one chosen where it is
    /// known: this window may store one.
    Choice(Option<LogLevel>),
    /// The stored level as a word, and nothing that looks like a control.
    Word(LogLevel),
    /// Neither: not to be changed from here, and not read yet.
    Nothing,
}

/// Never a dead switch (`page-layout.md`, 7): the row of levels where this
/// window may change it, the word alone where it may not.
fn recording(level: Option<LogLevel>, may_manage: bool) -> Recording {
    if may_manage {
        Recording::Choice(level)
    } else {
        level.map_or(Recording::Nothing, Recording::Word)
    }
}

/// What a press on the page asks for, carried out once it is drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Pressed {
    Record(LogLevel),
    Level(Level),
    Reload,
    Copy(String),
    Pick(usize),
}

/// Draws the page into `page` - from its top to the foot of the column -,
/// and says how tall it came out.
pub(crate) fn show(ui: &Ui, page: Rect, model: &Model, state: &mut State) -> f32 {
    let mut logs = std::mem::take(&mut state.logs);
    let height = draw(ui, page, model, &mut logs, state);
    state.logs = logs;
    height
}

#[expect(
    clippy::too_many_lines,
    reason = "the card's parts from its head to its foot"
)]
fn draw(ui: &Ui, page: Rect, model: &Model, logs: &mut Logs, state: &mut State) -> f32 {
    let palette = state.palette();
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let id = Id::NULL.with("logs");
    let painter = ui.painter();
    let Some(feed) = logs.feed.as_ref() else {
        return 0.0;
    };
    let unlisted = feed.unlisted(model.connected);
    let counted = feed.ready() && !feed.failed();
    let least = feed.least();
    let sifted = logs.sifted(speech);
    let mut pressed = Vec::new();

    let ground = panel::ground(ui);
    let band = panel::ground(ui);
    let card_left = page.min.x;
    let card_width = page.width();
    let inner_left = card_left + 1.0 + SPACE[6];
    let inner_width = card_width - 2.0 - 2.0 * SPACE[6];

    // The head.
    let shown = counted.then(|| words.log_lines_of(sifted.rows.len(), sifted.held));
    let (head_bottom, heading) = head(
        ui,
        id.with("head"),
        inner_left,
        inner_width,
        page.min.y + 1.0 + HEAD_PAD,
        shown.as_deref(),
        recording(crate::pages::service::stored_level(model), model.connected),
        logs.storing,
        &palette,
        state,
        &mut pressed,
    );
    logs.heading = Some(heading);
    let band_bottom = head_bottom + HEAD_PAD;
    panel::head(
        ui,
        Some(band),
        card_left + 1.0,
        card_width - 2.0,
        page.min.y + 1.0,
        band_bottom,
        &palette,
    );

    // The body: the bar, the list and its column, and the sentence.
    let mut y = band_bottom + 1.0 + SPACE[4];
    y = bar(
        ui,
        id.with("bar"),
        inner_left,
        inner_width,
        y,
        logs,
        least,
        &sifted,
        &palette,
        state,
        &mut pressed,
    ) + SPACE[4];
    let says = wrapped(
        painter,
        words.log_buffer_says(),
        Face::Body,
        size::TEXT,
        palette.ink_faint,
        inner_width,
        0.0,
    );
    let text_line = line_height(size::TEXT);
    #[expect(clippy::cast_precision_loss, reason = "a line or two")]
    let says_height = says.len() as f32 * text_line;
    let foot = page.max.y - 1.0 - SPACE[5];
    if let Some(unlisted) = unlisted {
        // No list to draw, and which of the reasons it is (`unlisted`).
        for text in wrapped(
            painter,
            &unlisted.said(words),
            Face::Body,
            size::TEXT,
            palette.ink_faint,
            inner_width,
            0.0,
        ) {
            text.paint_in_line(painter, pos2(inner_left, y), text_line);
            y += text_line;
        }
        y += SPACE[4];
    } else {
        let bottom = (foot - says_height - SPACE[4]).max(y + LIST_FLOOR);
        y = split(
            ui,
            id.with("split"),
            Rect::from_min_max(pos2(inner_left, y), pos2(inner_left + inner_width, bottom)),
            card_width - 2.0 >= TWO_COLUMNS_FROM,
            logs,
            &sifted,
            &palette,
            state,
            &mut pressed,
        ) + SPACE[4];
    }
    for text in &says {
        text.paint_in_line(painter, pos2(inner_left, y), text_line);
        y += text_line;
    }
    let card_bottom = (y + SPACE[5] + 1.0).max(page.max.y);
    panel::frame(
        ui,
        ground,
        Rect::from_min_max(page.min, pos2(page.max.x, card_bottom)),
        &palette,
    );

    for press in pressed {
        match press {
            Pressed::Record(level) => {
                let overridden = model
                    .info
                    .as_ref()
                    .is_some_and(|info| info.logging.overridden);
                logs.store(level, overridden, &mut state.requests);
            }
            Pressed::Level(level) => {
                if let Some(feed) = logs.feed.as_mut() {
                    feed.choose(level);
                }
            }
            Pressed::Reload => {
                if let Some(feed) = logs.feed.as_mut() {
                    feed.reload();
                }
            }
            Pressed::Copy(text) => {
                // Put on the clipboard, and said (`copy`): egui hears of no
                // refusal, so the receipt follows every copy.
                ui.ctx().copy_text(text);
                let now = ui.input(|input| input.time);
                state
                    .toasts
                    .show(ToastKind::Ok, words.log_copied(), None, now);
            }
            Pressed::Pick(at) => {
                // Somebody's own pick: a line the strip asked for and not
                // found yet is no longer waited for.
                logs.wanted = None;
                logs.picked = Some(at);
            }
        }
    }
    card_bottom - page.min.y
}

/// The card's head: the name, which is the page's heading,
/// the buffer and how much of it is listed; at the far end the service's
/// own level. One row where both fit, 14 px apart at the least, on
/// one baseline; the level under the name where they do not. Says where
/// the row ends and the heading's box.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the head's place, what it says and the frame's state; its two parts on one baseline"
)]
fn head(
    ui: &Ui,
    id: Id,
    left: f32,
    width: f32,
    top: f32,
    shown: Option<&str>,
    recording: Recording,
    storing: Option<LogLevel>,
    palette: &Palette,
    state: &mut State,
    pressed: &mut Vec<Pressed>,
) -> (f32, Rect) {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let painter = ui.painter();
    let name_line = line_height(size::HEAD);
    let name = Text::new(
        painter,
        words.logs_page(),
        Face::Semibold,
        size::HEAD,
        0.0,
        palette.ink,
    );
    let kind = Tag::new(painter, words.log_buffer(), palette.accent, palette.line);
    let count = shown.map(|shown| Tag::plain(painter, shown, palette).tabular(painter));
    let who_width = name.width()
        + SPACE[4]
        + kind.width()
        + count.as_ref().map_or(0.0, |count| SPACE[4] + count.width());

    // The recording's parts: the caption, the bar or the word, the mark,
    // 8 px apart and centred on one another.
    let what = line::caps(painter, words.log_recording(), palette);
    let labels: Vec<String> = RECORDINGS
        .iter()
        .map(|level| words.log_level_name(*level).to_owned())
        .collect();
    let word = match recording {
        Recording::Word(level) => Some(Text::new(
            painter,
            words.log_level_name(level),
            Face::Body,
            size::TEXT,
            0.0,
            palette.ink_dim,
        )),
        _ => None,
    };
    let glyph = explain::glyph(size::BODY);
    let control = match (&recording, &word) {
        (Recording::Choice(_), _) => Some((
            choice::track_width(painter, &labels),
            choice::track_height(),
        )),
        (_, Some(word)) => Some((word.width(), line_height(size::TEXT))),
        _ => None,
    };
    let rec_width =
        what.width() + control.map_or(0.0, |(wide, _)| SPACE[3] + wide) + SPACE[3] + glyph;
    let caps_line = line_height(size::CAPS);
    let rec_height = control
        .map_or(caps_line, |(_, tall)| tall)
        .max(caps_line)
        .max(glyph);
    // Each part's baseline: the name's in its line, the recording's that of
    // its caption, which is its first item.
    let who_above = name.baseline_in(name_line);
    let rec_above = (rec_height - caps_line) / 2.0 + what.baseline_in(caps_line);
    let one_row = who_width + SPACE[6] + rec_width <= width + 0.01;
    let (who_top, rec_top, rec_left, bottom) = if one_row {
        let above = who_above.max(rec_above);
        let below = (name_line - who_above).max(rec_height - rec_above);
        (
            top + above - who_above,
            top + above - rec_above,
            left + width - rec_width,
            top + above + below,
        )
    } else {
        let second = top + name_line + SPACE[1];
        (top, second, left, second + rec_height)
    };

    let baseline = who_top + who_above;
    name.paint_on_baseline(painter, left, baseline);
    let heading = Rect::from_min_size(pos2(left, who_top), vec2(name.width(), name_line));
    // The page's top heading, where a
    // screen reader's focus lands with the page's.
    crate::shell::access::Told::heading(words.logs_page(), 1).at(
        ui,
        crate::shell::title::heading_id(ui),
        heading,
    );
    let mut x = left + name.width() + SPACE[4];
    let rect = kind.paint(painter, pos2(x, baseline - kind.baseline()));
    x = rect.max.x + SPACE[4];
    if let Some(count) = &count {
        count.paint(painter, pos2(x, baseline - count.baseline()));
    }

    let middle = rec_top + rec_height / 2.0;
    what.paint_in_line(painter, pos2(rec_left, middle - caps_line / 2.0), caps_line);
    let mut x = rec_left + what.width() + SPACE[3];
    match recording {
        Recording::Choice(level) => {
            let chosen = level.and_then(|level| RECORDINGS.iter().position(|at| *at == level));
            let busy = storing.and_then(|level| RECORDINGS.iter().position(|at| *at == level));
            let (picked, bar) = choice::show_track(
                ui,
                id.with("recording"),
                pos2(x, middle - choice::track_height() / 2.0),
                &labels,
                chosen,
                busy,
                palette,
                &mut state.focus,
            );
            if let Some(level) = picked.and_then(|index| RECORDINGS.get(index)) {
                pressed.push(Pressed::Record(*level));
            }
            x = bar.max.x + SPACE[3];
        }
        Recording::Word(_) => {
            if let Some(word) = &word {
                let line = line_height(size::TEXT);
                word.paint_in_line(painter, pos2(x, middle - line / 2.0), line);
                x += word.width() + SPACE[3];
            }
        }
        Recording::Nothing => {}
    }
    explain::show_end(
        ui,
        id.with("recording why"),
        pos2(x, middle - glyph / 2.0),
        size::BODY,
        &explain::Says::about(words, words.log_recording_why(), words.log_recording()),
        palette,
        &mut state.focus,
    );
    (bottom, heading)
}

/// One item of the bar, laid out: its width and height, and whether it
/// takes the line's free room (the search) or is pushed to the line's end
/// by it.
#[derive(Debug, Clone, Copy)]
struct Item {
    width: f32,
    height: f32,
    grows: bool,
    pushed: bool,
}

/// Where each item of a wrapping row stands, each in the middle of its
/// line, 8 px between lines and 12 px between items: lines as
/// long as fit with their bases, the free room of a line to the item that
/// grows or else before the one pushed to the end. Says each item's box,
/// and where the row ends.
fn flow(items: &[Item], left: f32, width: f32, top: f32) -> (Vec<Rect>, f32) {
    let gap = SPACE[5];
    let mut lines: Vec<Vec<usize>> = Vec::new();
    let mut used = 0.0;
    for (index, item) in items.iter().enumerate() {
        match lines.last_mut() {
            Some(line) if used + gap + item.width <= width + 0.01 => {
                line.push(index);
                used += gap + item.width;
            }
            _ => {
                lines.push(vec![index]);
                used = item.width;
            }
        }
    }
    let mut boxes = vec![Rect::NOTHING; items.len()];
    let mut y = top;
    for (number, line) in lines.iter().enumerate() {
        if number > 0 {
            y += SPACE[3];
        }
        #[expect(clippy::cast_precision_loss, reason = "a handful of items")]
        let gaps = line.len().saturating_sub(1) as f32 * gap;
        let taken: f32 = line.iter().map(|at| items[*at].width).sum::<f32>() + gaps;
        let free = (width - taken).max(0.0);
        let grows = line.iter().any(|at| items[*at].grows);
        let tall = line.iter().map(|at| items[*at].height).fold(0.0, f32::max);
        let mut x = left;
        for at in line {
            let item = items[*at];
            let mut wide = item.width;
            if item.grows {
                wide += free;
            } else if item.pushed && !grows {
                x += free;
            }
            boxes[*at] = Rect::from_min_size(
                pos2(x, y + (tall - item.height) / 2.0),
                vec2(wide, item.height),
            );
            x += wide + gap;
        }
        y += tall;
    }
    (boxes, y)
}

/// The bar: the list's own level, the search and what it
/// reaches, the target, and at the far end "Folgen", "Neu laden" and the
/// copy. Says where it ends.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the bar's place, its items in the order the narrowing happens, and the frame's state"
)]
fn bar(
    ui: &Ui,
    id: Id,
    left: f32,
    width: f32,
    top: f32,
    logs: &mut Logs,
    least: Level,
    sifted: &Sifted,
    palette: &Palette,
    state: &mut State,
    pressed: &mut Vec<Pressed>,
) -> f32 {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let painter = ui.painter();
    let glyph = explain::glyph(size::BODY);
    let target_what = line::caps(painter, words.log_target(), palette);
    let mut names = vec![words.log_target_all().to_owned()];
    names.extend(sifted.targets.iter().cloned());
    let select_width = select::width(painter, &names, SELECT_MOST);
    let reload = Minor::new(painter, words.log_reload(), palette);
    let copy = Minor::new(painter, words.log_copy(), palette);
    let follow_width = log_follow::width(painter, words.log_follow(), SPACE[3]);
    let items = [
        Item {
            width: log_level::width(painter, words),
            height: choice::height(),
            grows: false,
            pushed: false,
        },
        Item {
            width: SEARCH_BASIS,
            height: search_field::height(),
            grows: true,
            pushed: false,
        },
        Item {
            width: glyph,
            height: glyph,
            grows: false,
            pushed: false,
        },
        Item {
            width: target_what.width() + SPACE[2] + select_width,
            height: select::HEIGHT,
            grows: false,
            pushed: false,
        },
        Item {
            width: follow_width + SPACE[3] + reload.width() + SPACE[3] + copy.width(),
            height: look::TARGET,
            grows: false,
            pushed: true,
        },
    ];
    let (boxes, bottom) = flow(&items, left, width, top);

    // The list's own level.
    let (picked, _, _) = log_level::show(
        ui,
        id.with("level"),
        boxes[0].min,
        boxes[0].width(),
        least,
        palette,
        &mut state.focus,
        words,
    );
    if let Some(level) = picked {
        pressed.push(Pressed::Level(level));
    }

    // The search, named in the field itself, and what it reaches beside it.
    search_field::show_passing_cross(
        ui,
        id.with("search"),
        boxes[1],
        &mut logs.needle,
        words.log_search(),
        words.sensors_search_clear(),
        palette,
        state,
    );
    explain::show(
        ui,
        id.with("search why"),
        boxes[2].min,
        size::BODY,
        &explain::Says::about(words, words.log_search_scope(), words.log_search()),
        palette,
        &mut state.focus,
    );

    // The targets of the whole answer, as a name and a list.
    let middle = boxes[3].center().y;
    let caps_line = line_height(size::CAPS);
    target_what.paint_in_line(
        painter,
        pos2(boxes[3].min.x, middle - caps_line / 2.0),
        caps_line,
    );
    let chosen = sifted
        .targets
        .iter()
        .position(|name| *name == logs.target)
        .map_or(0, |at| at + 1);
    let list = Rect::from_min_size(
        pos2(boxes[3].max.x - select_width, middle - select::HEIGHT / 2.0),
        vec2(select_width, select::HEIGHT),
    );
    if let Some(index) = select::show_kept(
        ui,
        id.with("target"),
        list,
        &Select {
            names: &names,
            chosen,
            enabled: true,
            groups: &[],
        },
        palette,
        &mut state.focus,
    ) {
        logs.target = if index == 0 {
            String::new()
        } else {
            names.get(index).cloned().unwrap_or_default()
        };
    }

    // What a reader does with the result, at the far end.
    let middle = boxes[4].center().y;
    let (_, end, _) = log_follow::show(
        ui,
        id.with("follow"),
        boxes[4].min.x,
        middle,
        SPACE[3],
        &mut logs.following,
        words.log_follow_why(),
        palette,
        state,
    );
    let mut x = end + SPACE[3];
    let at = pos2(x, middle - Minor::height() / 2.0);
    if reload.show(ui, id.with("reload"), at, true, palette, state) {
        pressed.push(Pressed::Reload);
    }
    x += reload.width() + SPACE[3];
    // Disabled and not absent where nothing is listed: a button that went
    // away with the last line would move the two beside it.
    let any = !sifted.rows.is_empty();
    if copy.show(
        ui,
        id.with("copy"),
        pos2(x, middle - Minor::height() / 2.0),
        any,
        palette,
        state,
    ) {
        pressed.push(Pressed::Copy(copied(&sifted.rows)));
    }
    bottom
}

/// How two rows sized to their content share `free` between a list that wants
/// `list` and a column that wants `side`, with no floor of their own: each up
/// to what it wants, equally where both want more than half, and what is left
/// over shared equally.
fn shared(free: f32, list: f32, side: f32) -> (f32, f32) {
    let free = free.max(0.0);
    if list + side <= free {
        let extra = (free - list - side) / 2.0;
        return (list + extra, side + extra);
    }
    let half = free / 2.0;
    if side <= half {
        (free - side, side)
    } else if list <= half {
        (list, free - list)
    } else {
        (half, half)
    }
}

/// The list and the column with the line, in `rect`; says where
/// they end.
#[expect(
    clippy::too_many_arguments,
    reason = "the split's place, its shape, the page's state and the frame's"
)]
fn split(
    ui: &Ui,
    id: Id,
    rect: Rect,
    two: bool,
    logs: &mut Logs,
    sifted: &Sifted,
    palette: &Palette,
    state: &mut State,
    pressed: &mut Vec<Pressed>,
) -> f32 {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let painter = ui.painter();
    let picked = sifted.rows.iter().find(|row| Some(row.at) == logs.picked);
    let text_line = line_height(size::TEXT);
    let (list, side) = if two {
        let list_width = rect.width() - SIDE - look::GAP;
        (
            Rect::from_min_size(rect.min, vec2(list_width, rect.height())),
            Rect::from_min_size(
                pos2(rect.max.x - SIDE, rect.min.y),
                vec2(SIDE, rect.height()),
            ),
        )
    } else {
        let wants = if sifted.rows.is_empty() {
            text_line
        } else {
            log_lines::content_height(sifted.rows.len(), Look::Framed).max(LIST_FLOOR)
        };
        let side_wants = line::height(painter, picked, rect.width(), palette, words);
        let (first, second) = shared(rect.height() - look::GAP, wants, side_wants);
        (
            Rect::from_min_size(rect.min, vec2(rect.width(), first)),
            Rect::from_min_size(
                pos2(rect.min.x, rect.min.y + first + look::GAP),
                vec2(rect.width(), second),
            ),
        )
    };

    if sifted.rows.is_empty() {
        Text::new(
            painter,
            words.log_none_match(),
            Face::Body,
            size::TEXT,
            0.0,
            palette.ink_faint,
        )
        .paint_in_line(painter, list.min, text_line);
    } else {
        // At least the floor, where the row leaves the list less.
        let boxed =
            Rect::from_min_size(list.min, vec2(list.width(), list.height().max(LIST_FLOOR)));
        let mut controls = Vec::new();
        if let Some(at) = log_lines::show(
            ui,
            id.with("lines"),
            boxed,
            &Lines {
                rows: &sifted.rows,
                picked: logs.picked,
                look: Look::Framed,
                pinned: false,
                says: None,
            },
            &mut logs.scroll,
            &mut logs.reveal,
            palette,
            &mut state.focus,
            &mut controls,
        ) {
            pressed.push(Pressed::Pick(at));
        }
    }

    let picked = picked.cloned();
    if line::show(
        ui,
        id.with("line"),
        side,
        &mut logs.side_scroll,
        picked.as_ref(),
        palette,
        state,
        words,
    ) && let Some(row) = &picked
    {
        pressed.push(Pressed::Copy(copied([row])));
    }
    list.max.y.max(side.max.y)
}

#[cfg(test)]
mod tests;
