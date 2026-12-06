// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the service has said since it started (ADR-0034).
//!
//! One view of one buffer: the **events** - the lines that name an occasion
//! (ADR-0030) - in the window's language, with the time they happened at,
//! and over them what stands right now, in a card of its own, "Was gerade
//! ansteht": the emergency and the alarms as the header's list shows them,
//! and what the service says is missing - "Nichts zu melden." only where
//! none of them stands, so that the card never says all is well under a
//! light that says otherwise ([`now_card`]). The lines themselves are the
//! log page's (ADR-0094); the way to it stands in the bar.
//!
//! The lines are asked for when the page opens and on the button - and at no
//! other time. No timer and no subscription: nothing runs while nobody is
//! looking (ADR-0034; NF-004). The tier over the events is applied here,
//! because that list is already in hand.
//!
//! # Why the count on the head is worded as carefully as it is
//!
//! Three limits stand between it and the machine: the buffer holds a
//! thousand lines and drops its oldest without saying so
//! (`hwcockpitd/src/logbuffer.rs`, `KEPT`); one answer carries at most five
//! hundred (`MOST`, and [`EVENT_LINES`] asks for exactly that, so a full
//! answer means "there may be more"); and the buffer keeps only from the
//! level the configuration names, `warn` as it comes (`keep_from`). So the
//! counts count the occasions in hand, the head says how far the list
//! reaches, a tier the service does not keep shows a dash with its reason,
//! and the mark beside the counts carries the rest.
//!
//! # The layout
//!
//! The title with its sentence; the bar with the way to the log and the
//! button that asks again; the two cards under one another, never side by
//! side (a chronology read in two columns is two chronologies); and under
//! them where the older lines are. Measured on 2026-10-31: the bar 25.39 px,
//! the cards' heads 39.30 with their border, the bodies padded 10, 14 and 12,
//! a row of the list 18.13 px - 18.67 with the mono span of its length - and
//! 7 px apart.
//!
//! The mark beside the counts opens its sheet (`events_count_why`,
//! `explain.rs`).
//!
//! In a card too narrow for the name and the counts in one row, the counts
//! and their mark go on in a row under the name.
//!
//! A screen reader is told the controls' names and the cards' texts
//! (`shell/access.rs`); nothing on the page speaks as it changes.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use hwcockpit_ipc::methods;
use std::collections::BTreeSet;

use egui::{Color32, CursorIcon, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use hwcockpit_config::LogLevel;
use hwcockpit_ipc::{Alarm, LogEntry, SystemInfo};

use crate::alarms::{active, ink_of, listed, mark_of, name_of, when_of};
use crate::components::minor::Minor;
use crate::components::tag::Tag;
use crate::components::{choice, explain, panel};
use crate::emergency::hold_of;
use crate::events::{Now, Occasion, lasted, occasions, ongoing};
use crate::logs::{DEFAULT_LOG_FOLDER, Tone, tone};
use crate::look::{self, Palette, SPACE, size};
use crate::model::Model;
use crate::requests::{Answer, Reply, Requests};
use crate::shell::State;
use crate::shell::access::Told;
use crate::shell::focus::{Landing, Ring, activated};
use crate::shell::route::Page;
use crate::shell::text::{Face, Text, baseline_in, line_height, wrapped};
use crate::shell::toasts::ToastKind;
use crate::shell::{radius, snapped};
use crate::words::{EventTier, Words};

/// How many lines the page asks for: as many as the service will part with
/// (`MOST` in `logbuffer.rs`), which is what makes a full answer
/// detectable (`EVENT_LINES`).
pub(crate) const EVENT_LINES: usize = 500;

/// A card head's padding above and below.
const HEAD_PAD: f32 = 9.0;

/// The gap between the dot, the moment, the sentence and the span of a row
/// (8 px), and between the rows (7 px).
const ROW_GAP: f32 = 7.0;

/// The dot of a level: 7 px, moved a pixel up from the row's baseline.
const DOT: f32 = 7.0;

/// The gap between the counts on the head.
const TAG_GAP: f32 = 5.0;

/// What the events page keeps from frame to frame.
#[derive(Debug, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the four states of the page, each its own fact"
)]
pub(crate) struct Events {
    /// From which level down the occasions are shown.
    pub(crate) tier: EventTier,
    /// The answer of the last ask, as it arrived: oldest first.
    entries: Vec<LogEntry>,
    /// Whether that ask came back with nothing at all.
    failed: bool,
    /// Whether one is on its way; the button waits for it.
    busy: bool,
    /// False until the first answer has arrived, whatever it said.
    ready: bool,
    /// Whether the last ask that failed went out while there was no
    /// connection (`lost`): settled on the next frame drawn after its
    /// answer, with the connection as it stands then.
    lost: Option<bool>,
    /// The number of the last ask; an answer to an earlier one lands
    /// nowhere.
    number: u64,
    /// Whether the page has asked since it was opened.
    asked: bool,
}

impl Events {
    /// The page opened anew - from another page, or in a window opened again
    /// from the tray: what it kept goes, and it asks once more. The number of
    /// the asks goes on, so that the answer to an ask of before is not taken
    /// for one of now.
    pub(crate) fn reopen(&mut self) {
        *self = Self {
            number: self.number,
            ..Self::default()
        };
    }

    /// Asks once since it was opened: the page opens, and then - and only
    /// then - is the service asked (ADR-0034).
    pub(crate) fn follow(&mut self, requests: &mut Requests) {
        self.follow_as(requests, Reply::EventLines);
    }

    /// The same for another list of the same buffer, whose answers come back
    /// as `reply` says - the card "Zuletzt" of the service's page, which asks
    /// as this page asks.
    pub(crate) fn follow_as(&mut self, requests: &mut Requests, reply: fn(u64) -> Reply) {
        if !self.asked {
            self.ask_as(requests, reply);
        }
    }

    /// One ask of `log.tail` (`ask`): at `info`, whatever the service's own
    /// level is set to - every occasion is said at `info` or above, and a
    /// stricter ask would let only half of a pair through.
    pub(crate) fn ask(&mut self, requests: &mut Requests) {
        self.ask_as(requests, Reply::EventLines);
    }

    /// The same, its answer coming back as `reply` says.
    pub(crate) fn ask_as(&mut self, requests: &mut Requests, reply: fn(u64) -> Reply) {
        self.asked = true;
        self.busy = true;
        self.number += 1;
        requests.ask::<methods::LogTailGet>(
            &hwcockpit_ipc::LogTail {
                level: Some("info".to_owned()),
                limit: Some(u32::try_from(EVENT_LINES).unwrap_or(u32::MAX)),
            },
            reply(self.number),
        );
    }

    /// The answer of the last ask, as it arrived: oldest first.
    pub(crate) fn entries(&self) -> &[LogEntry] {
        &self.entries
    }

    /// Whether an ask is on its way; the button waits for it.
    pub(crate) fn busy(&self) -> bool {
        self.busy
    }

    /// What stands in place of a list of a card that does not tier it -
    /// the card "Zuletzt": before
    /// the first answer, and whose failure it is. `None` where there is a
    /// list to draw, empty or not; `Some(None)` where the failure is the
    /// connection's and the card says so itself.
    pub(crate) fn unanswered(&self, connected: bool) -> Option<Unanswered> {
        if !self.ready {
            return Some(Unanswered::Loading);
        }
        if !self.failed {
            return None;
        }
        Some(if !connected {
            Unanswered::Offline
        } else if self.lost == Some(true) {
            Unanswered::Back
        } else {
            Unanswered::Failed
        })
    }

    /// Settles whose failure the last one was, on the first frame drawn after
    /// it (`lost`): the connection as it stands then.
    pub(crate) fn settle_lost(&mut self, connected: bool) {
        if self.failed && self.lost.is_none() {
            self.lost = Some(!connected);
        }
    }

    /// The service's answer to an ask of this page.
    pub(crate) fn answered(&mut self, number: u64, answer: &Answer) {
        if number != self.number {
            return;
        }
        let entries = answer.as_ref().ok().and_then(|value| {
            serde_json::from_value::<hwcockpit_ipc::LogEntries>(value.clone()).ok()
        });
        if let Some(answer) = entries {
            self.entries = answer.entries;
            self.failed = false;
            self.lost = Some(false);
        } else {
            self.entries = Vec::new();
            self.failed = true;
            self.lost = None;
        }
        self.busy = false;
        self.ready = true;
    }

    /// What stands in place of the list, where something does:
    /// four kinds of nothing, and
    /// they are different facts.
    pub(crate) fn instead(
        &self,
        connected: bool,
        listing: &Listing,
        words: &dyn Words,
    ) -> Option<String> {
        if !self.ready {
            return Some(words.loading().to_owned());
        }
        if self.failed {
            // Whose failure it is: without a connection it says so, once
            // the connection is back that the button fetches the lines, and
            // only a failure with a connection standing is the service's.
            return Some(if !connected {
                words.log_offline().to_owned()
            } else if self.lost == Some(true) {
                words.log_back(words.refresh())
            } else {
                words.log_failed().to_owned()
            });
        }
        if listing.events.is_empty() {
            return Some(words.events_none().to_owned());
        }
        listing
            .shown
            .is_empty()
            .then(|| words.events_none_at_tier().to_owned())
    }
}

/// Why a list is not there, for a card that says it in its own words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unanswered {
    /// Not answered yet.
    Loading,
    /// No connection now.
    Offline,
    /// The connection is back after an ask that went out without one: the
    /// button fetches the list.
    Back,
    /// The service's own failure.
    Failed,
}

/// How severe a level is, the lower the worse (`rank`): the ranking the
/// service filters by (`rank` in `logbuffer.rs`), anything this build has no
/// rank for below `info`.
fn rank(level: &str) -> u8 {
    match level {
        "error" => 0,
        "warn" => 1,
        "info" => 2,
        _ => 3,
    }
}

/// A level the configuration names, by its rank.
fn rank_of(level: LogLevel) -> u8 {
    match level {
        LogLevel::Error => 0,
        LogLevel::Warn => 1,
        LogLevel::Info => 2,
        LogLevel::Debug => 3,
    }
}

/// The level a tier is the floor of; none for all of them.
fn tier_level(tier: EventTier) -> Option<&'static str> {
    match tier {
        EventTier::All => None,
        EventTier::Warn => Some("warn"),
        EventTier::Error => Some("error"),
    }
}

/// Everything the page derives from the answer, the tier and the status.
pub(crate) struct Listing {
    /// What has happened, newest first (`events`).
    pub(crate) events: Vec<Occasion>,
    /// The places of those the tier leaves (`shown`).
    pub(crate) shown: Vec<usize>,
    /// How many occasions of each level the answer holds - errors, warnings,
    /// and everything else (`counted`).
    pub(crate) counted: [usize; 3],
    /// Whether the answer was as long as the service will make one (`cut`).
    pub(crate) cut: bool,
    /// The oldest moment the list reaches (`reach`).
    pub(crate) reach: Option<u64>,
    /// The places of the occasions that may say they still go on (`still`).
    pub(crate) still: BTreeSet<usize>,
}

impl Listing {
    /// The page's list of what the service said.
    pub(crate) fn of(
        entries: &[LogEntry],
        tier: EventTier,
        model: &Model,
        words: &dyn Words,
    ) -> Self {
        let said = |code: &str, fields: Option<&str>| words.event_code(code, fields);
        let events = occasions(entries, &said);
        let shown = events
            .iter()
            .enumerate()
            .filter(|(_, event)| {
                tier_level(tier).is_none_or(|floor| rank(&event.level) <= rank(floor))
            })
            .map(|(at, _)| at)
            .collect();
        let mut counted = [0; 3];
        for event in &events {
            let bucket = match event.level.as_str() {
                "error" => 0,
                "warn" => 1,
                _ => 2,
            };
            counted[bucket] += 1;
        }
        let status = model.status.as_ref();
        let still = ongoing(
            &events,
            Now {
                holds: hold_of(status).is_some(),
                alarms: status.map_or(&[], |status| status.alarms.as_slice()),
            },
        );
        Self {
            events,
            shown,
            counted,
            cut: entries.len() >= EVENT_LINES,
            reach: entries.first().map(|entry| entry.at),
            still,
        }
    }
}

/// The level the service keeps lines from, where this window can tell
/// (`floor`): nothing where `HWCOCKPIT_LOG` has the last word over the
/// setting, or the stored configuration has not been read yet.
pub(crate) fn floor(model: &Model) -> Option<LogLevel> {
    let info = model.info.as_ref()?;
    if info.logging.overridden {
        return None;
    }
    let stored = model.profiles.as_ref()?.stored.as_ref()?;
    Some(stored.0.config.general.log_level.unwrap_or_default())
}

/// Whether lines of this level reach the buffer at all (`keeps`): the
/// errors are settled without the floor, every level there is includes
/// them.
pub(crate) fn keeps(level: &str, floor: Option<LogLevel>) -> Option<bool> {
    if rank(level) == 0 {
        return Some(true);
    }
    floor.map(|floor| rank(level) <= rank_of(floor))
}

/// The sentence under the cards, cut around the folder so that it can be
/// set apart and copied (`where`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Where {
    pub(crate) before: String,
    pub(crate) path: String,
    pub(crate) after: String,
}

/// Where the older lines are (`where`): the folder the service named; none
/// where it has spoken and named none - it writes no file -; the folder it
/// writes to by default, said as the default, where it has not spoken.
pub(crate) fn where_of(info: Option<&SystemInfo>, words: &dyn Words) -> Option<Where> {
    let folder = info.and_then(|info| info.logging.directory.as_deref());
    if folder.is_none() && info.is_some() {
        return None;
    }
    let path = folder.unwrap_or(DEFAULT_LOG_FOLDER);
    let sentence = if folder.is_none() {
        words.log_folder_default(path)
    } else {
        words.log_folder(path)
    };
    Some(match sentence.split_once(path) {
        None => Where {
            before: sentence.clone(),
            path: String::new(),
            after: String::new(),
        },
        Some((before, after)) => Where {
            before: before.to_owned(),
            path: path.to_owned(),
            after: after.to_owned(),
        },
    })
}

/// Draws the page in its column, from its top; says how tall it came out.
pub(crate) fn show(ui: &Ui, column: Rect, model: &Model, state: &mut State) -> f32 {
    let mut page = std::mem::take(&mut state.events);
    let height = draw(ui, column, model, &mut page, state);
    state.events = page;
    height
}

/// What a press on the page asks for, carried out once it is drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Pressed {
    Logs,
    Again,
    Tier(EventTier),
    Copy(String),
}

fn draw(ui: &Ui, column: Rect, model: &Model, page: &mut Events, state: &mut State) -> f32 {
    let palette = state.palette();
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let id = Id::NULL.with("events");
    page.follow(&mut state.requests);
    page.settle_lost(model.connected);
    let mut pressed = Vec::new();
    let title =
        crate::shell::title::lede(ui, column, words.events(), words.events_lede(), &palette);
    let left = column.min.x;
    let width = column.width();
    let mut y = column.min.y + title + look::GAP;

    // The bar: the way to the log, and the one button that asks again.
    y += bar(
        ui,
        id.with("bar"),
        left,
        width,
        y,
        page.busy,
        &palette,
        state,
        &mut pressed,
    );
    y += look::GAP;

    // What stands right now, over what has happened - once the service
    // has spoken.
    if let Some(info) = &model.info {
        let open = Open::of(model, &info.warnings, state.messages.acknowledged());
        y += now_card(ui, left, width, y, &open, &palette, words);
        y += look::GAP;
    }
    let listing = Listing::of(&page.entries, page.tier, model, words);
    y += events_card(
        ui,
        id.with("what"),
        left,
        width,
        y,
        page,
        &listing,
        model,
        &palette,
        state,
        &mut pressed,
    );
    y += look::GAP;
    y += folder(
        ui,
        id.with("folder"),
        left,
        width,
        y,
        where_of(model.info.as_ref(), words).as_ref(),
        &palette,
        state,
        &mut pressed,
    );

    for press in pressed {
        match press {
            Pressed::Logs => {
                if state.go(Page::Logs) {
                    state.focus.land(ui, Landing::Title);
                }
            }
            Pressed::Again => {
                if !page.busy {
                    page.ask(&mut state.requests);
                }
            }
            Pressed::Tier(tier) => page.tier = tier,
            Pressed::Copy(path) => {
                // Put on the clipboard, and said (`copy`): egui hears of no
                // refusal, so the receipt follows every copy.
                ui.ctx().copy_text(path);
                let now = ui.input(|input| input.time);
                let said = state.speech.log_copied();
                state.toasts.show(ToastKind::Ok, said, None, now);
            }
        }
    }
    if page.busy {
        // Drawn at once when the answer lands; meanwhile on a slow beat.
        ui.ctx()
            .request_repaint_after(crate::requests::WHILE_WAITING);
    }
    y - column.min.y
}

/// The bar: "Protokoll" as a minor button at its start, and "Aktualisieren"
/// at its end, in the shape of a choice's buttons; says how
/// tall it came out.
#[expect(
    clippy::too_many_arguments,
    reason = "its place, whether the page waits, and the frame's state"
)]
fn bar(
    ui: &Ui,
    id: Id,
    left: f32,
    width: f32,
    top: f32,
    busy: bool,
    palette: &Palette,
    state: &mut State,
    pressed: &mut Vec<Pressed>,
) -> f32 {
    let painter = ui.painter();
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let tall = choice::height();
    let logs = Minor::new(painter, words.logs_page(), palette);
    if logs.show(
        ui,
        id.with("logs"),
        pos2(left, top + (tall - Minor::height()) / 2.0),
        true,
        palette,
        state,
    ) {
        pressed.push(Pressed::Logs);
    }
    // Padded 3 px above and below and 10 px beside, an edge of `line` round
    // `bg_row`, `size::TEXT` in `ink_dim`, the full ink under the
    // pointer; at 45 % and waiting while an ask is on its way.
    let word = Text::new(
        painter,
        words.refresh(),
        Face::Body,
        size::TEXT,
        0.0,
        palette.ink_dim,
    );
    let wide = word.width() + 2.0 * (SPACE[4] + 1.0);
    let rect = Rect::from_min_size(pos2(left + width - wide, top), vec2(wide, tall));
    let response = ui.interact(
        rect,
        id.with("again"),
        if busy { Sense::hover() } else { Sense::click() },
    );
    let response = if busy {
        response.on_hover_cursor(CursorIcon::Progress)
    } else {
        response.on_hover_cursor(CursorIcon::PointingHand)
    };
    // Named by its words, refused while it waits.
    Told::of_content(egui::Role::Button)
        .disabled(busy)
        .on(ui, &response);

    if !busy {
        state
            .focus
            .stop(ui, &response, Ring::around(rect, look::RADIUS));
    }
    let fade = |colour: Color32| {
        if busy {
            colour.gamma_multiply(0.45)
        } else {
            colour
        }
    };
    let boxed = snapped(ui, rect);
    painter.rect_filled(boxed, radius(look::RADIUS), fade(palette.bg_row));
    painter.rect_stroke(
        boxed,
        radius(look::RADIUS),
        Stroke::new(1.0, fade(palette.line)),
        StrokeKind::Inside,
    );
    let ink = if !busy && response.hovered() {
        palette.ink
    } else {
        palette.ink_dim
    };
    let word = Text::new(
        painter,
        words.refresh(),
        Face::Body,
        size::TEXT,
        0.0,
        fade(ink),
    );
    word.paint_in_line(
        painter,
        pos2(rect.min.x + 1.0 + SPACE[4], rect.min.y + 1.0 + 3.0),
        line_height(size::TEXT),
    );
    if !busy && activated(ui, &response, false) {
        pressed.push(Pressed::Again);
    }
    tall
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
    (baseline, row_top + line + HEAD_PAD)
}

/// What stands right now, read as the header reads it (`Open`), so that the
/// card over the occasions and the header's light and list cannot disagree.
#[derive(Debug)]
struct Open<'a> {
    /// Whether there is a connection: without one nothing current is known.
    connected: bool,
    /// The alarms as the header's list shows them, in its order and with
    /// what this window acknowledged applied (`listed` in `alarms.rs`) -
    /// the emergency's among them while there is one, raised in the same
    /// pass (`looks` in `crates/hwcockpitd/src/alarms.rs`). Before them the
    /// emergency as an entry of its own, without a time, where the status
    /// says one and the list holds no emergency's alarm that holds: a
    /// service that keeps no list of alarms. Each with the name of what it
    /// is about (`name_of`), and whether it has a time to say.
    alarms: Vec<Listed>,
    /// What the service says is missing.
    warnings: &'a [String],
}

/// An alarm of [`Open`]: the alarm, the name of what it is about, and
/// whether it has a time to say.
#[derive(Debug)]
struct Listed {
    alarm: Alarm,
    name: Option<String>,
    dated: bool,
}

impl<'a> Open<'a> {
    fn of(model: &Model, warnings: &'a [String], acknowledged: &BTreeSet<u64>) -> Self {
        let listed = listed(model, acknowledged);
        let mut alarms = Vec::with_capacity(listed.len() + 1);
        let unlisted = model.connected
            && model.status.as_ref().is_some_and(|status| status.emergency)
            && !listed
                .iter()
                .any(|alarm| alarm.code == "emergency" && active(alarm));
        if unlisted {
            alarms.push(Listed {
                alarm: Alarm {
                    id: 0,
                    code: "emergency".to_owned(),
                    priority: "high".to_owned(),
                    state: "active_unacknowledged".to_owned(),
                    since: 0,
                    cleared: None,
                    source: None,
                    duty: None,
                    start: None,
                    held_s: None,
                    unreturned: false,
                    unreached: false,
                },
                name: None,
                dated: false,
            });
        }
        alarms.extend(listed.into_iter().map(|alarm| Listed {
            name: name_of(model, alarm.source.as_deref()),
            alarm,
            dated: true,
        }));
        Self {
            connected: model.connected,
            alarms,
            warnings,
        }
    }

    /// Whether nothing at all stands: no emergency, no alarm on the list,
    /// no warning, and a connection to say so.
    fn none(&self) -> bool {
        self.connected && self.alarms.is_empty() && self.warnings.is_empty()
    }
}

/// The card of what stands right now ("Was gerade ansteht"): the emergency
/// and the alarms as the header's list shows them - each its mark in the
/// form and the colour of its priority, its rank in words, what it is about
/// and since when (`mark_of`, `ink_of`, `when_of` in `alarms.rs`) -, then what
/// the service says is missing. That nothing is to report, in the good
/// colour, only where nothing at all stands - the one place on this page
/// where `good` is honest, as this card is then the whole of what the
/// service has to complain about, and about now. Without a connection
/// nothing of now is known, and it says so as the header's list does. Says
/// how tall it came out.
///
/// Not the overview's "Systemzustand", and not named so: that band says how
/// the machine stands, this card lists what stands.
fn now_card(
    ui: &Ui,
    left: f32,
    width: f32,
    top: f32,
    open: &Open<'_>,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let ground = panel::ground(ui);
    let band = panel::ground(ui);
    let (_, head_bottom) = head_name(ui, left, top, words.events_now(), palette);
    panel::head(
        ui,
        Some(band),
        left + 1.0,
        width - 2.0,
        top + 1.0,
        head_bottom,
        palette,
    );
    let inner_left = left + 1.0 + SPACE[6];
    let inner_width = width - 2.0 - 2.0 * SPACE[6];
    let mut y = head_bottom + 1.0 + SPACE[4];
    let mut rows: Vec<(Lead, String, Option<String>)> = Vec::new();
    if !open.connected {
        rows.push((
            Lead::Dot(palette.ink_faint),
            words.messages_disconnected().to_owned(),
            None,
        ));
    } else if open.none() {
        rows.push((
            Lead::Dot(palette.good),
            words.messages_none().to_owned(),
            None,
        ));
    } else {
        for Listed { alarm, name, dated } in &open.alarms {
            let lead = Lead::Mark {
                mark: mark_of(alarm),
                ink: ink_of(alarm, palette),
                rank: words.alarm_rank(&alarm.priority, !active(alarm)),
            };
            let title = words.alarm_title(&alarm.code, name.as_deref());
            rows.push((lead, title, dated.then(|| when_of(alarm, words))));
        }
        // By position: the same code may arrive twice, once per chip.
        for code in open.warnings {
            rows.push((Lead::Dot(palette.warn), words.warning(code), None));
        }
    }
    for (at, (lead, said, span)) in rows.iter().enumerate() {
        if at > 0 {
            y += ROW_GAP;
        }
        y += row(
            ui,
            inner_left,
            inner_width,
            y,
            lead,
            None,
            said,
            span.as_deref(),
            palette,
        );
    }
    let bottom = y + SPACE[5] + 1.0;
    panel::frame(
        ui,
        ground,
        Rect::from_min_max(pos2(left, top), pos2(left + width, bottom)),
        palette,
    );
    bottom - top
}

/// What a row of a list begins with (`Lead`): the level's dot, or an
/// alarm's mark in the form and the colour the header's list gives it, with
/// its rank in words after it.
#[derive(Debug)]
enum Lead {
    Dot(Color32),
    Mark {
        mark: &'static str,
        ink: Color32,
        rank: String,
    },
}

/// One row of a list: the level's dot or an alarm's mark and rank, the
/// moment where there is one, the sentence - broken where it is longer than
/// its room - and the span after it; all on the first line's baseline. Says
/// how tall it came out.
#[expect(clippy::too_many_arguments, reason = "its place and its four parts")]
fn row(
    ui: &Ui,
    left: f32,
    width: f32,
    top: f32,
    lead: &Lead,
    when: Option<&str>,
    said: &str,
    lasted: Option<&str>,
    palette: &Palette,
) -> f32 {
    let painter = ui.painter();
    let line = line_height(size::DETAIL);
    let baseline = top + baseline_in(Face::Body, size::DETAIL, line);
    let mut x = left + DOT + SPACE[3];
    match lead {
        // On a row set on the baseline, up into the middle of the first line.
        Lead::Dot(dot) => {
            painter.circle_filled(
                pos2(left + DOT / 2.0, baseline - 1.0 - DOT / 2.0),
                DOT / 2.0,
                *dot,
            );
        }
        Lead::Mark { mark, ink, rank } => {
            // The mark over the dot's place, for the eye alone: the rank
            // says it in words.
            let mark = Text::new(painter, mark, Face::Body, size::DETAIL, 0.0, *ink);
            let mark_left = left + (DOT - mark.width()) / 2.0;
            mark.paint_on_baseline(painter, mark_left, baseline);
            crate::shell::access::hidden_on(
                painter,
                Rect::from_min_size(pos2(mark_left, top), vec2(mark.width(), line)),
            );
            let rank = Text::new(
                painter,
                rank,
                Face::Body,
                size::CAPS,
                0.06 * size::CAPS,
                palette.ink_dim,
            );
            rank.paint_on_baseline(painter, x, baseline);
            x += rank.width() + SPACE[3];
        }
    }
    if let Some(when) = when {
        let text = Text::new(
            painter,
            when,
            Face::Body,
            size::DETAIL,
            0.0,
            palette.ink_faint,
        );
        text.paint_on_baseline(painter, x, baseline);
        x += text.tabular_width(painter) + SPACE[3];
    }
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
    let room = left + width - x - span.as_ref().map_or(0.0, |span| span.width() + SPACE[3]);
    let lines = wrapped(
        painter,
        said,
        Face::Body,
        size::DETAIL,
        palette.ink_dim,
        room.max(0.0),
        0.0,
    );
    let mut widest: f32 = 0.0;
    for (at, text) in lines.iter().enumerate() {
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        let down = line * at as f32;
        text.paint_on_baseline(painter, x, baseline + down);
        widest = widest.max(text.width());
    }
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let mut height = line * lines.len().max(1) as f32;
    if let Some(span) = span {
        // The sentence's box as wide as its words, or as its room where they
        // were broken; the span after it.
        let said_width = if lines.len() > 1 { room } else { widest };
        span.paint_on_baseline(painter, x + said_width + SPACE[3], baseline);
        let mono = line_height(size::NOTE);
        let span_top = baseline - baseline_in(Face::Mono, size::NOTE, mono);
        height = height.max(span_top + mono - top);
    }
    height
}

/// The occasions' card: its name with the counts and the mark, how far the
/// list reaches, the tiers, and the list or what stands in its place. Says
/// how tall it came out.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the card's parts in the document's order, and what they are drawn from"
)]
fn events_card(
    ui: &Ui,
    id: Id,
    left: f32,
    width: f32,
    top: f32,
    page: &Events,
    listing: &Listing,
    model: &Model,
    palette: &Palette,
    state: &mut State,
    pressed: &mut Vec<Pressed>,
) -> f32 {
    let painter = ui.painter();
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let ground = panel::ground(ui);
    let band = panel::ground(ui);
    let text_left = left + 1.0 + SPACE[6];
    let text_width = width - 2.0 - 2.0 * SPACE[6];
    let name_line = line_height(size::HEAD);
    let row_top = top + 1.0 + HEAD_PAD;
    let name = Text::new(
        painter,
        words.events_card(),
        Face::Semibold,
        size::HEAD,
        0.0,
        palette.ink,
    );
    let baseline = row_top + name.baseline_in(name_line);
    name.paint_on_baseline(painter, text_left, baseline);

    // The counts, a badge each, on the name's baseline, 10 px after
    // it; coloured only where there is something to colour. Where the row
    // has no room for them and their mark, they go on under the name,
    // 2 px below it.
    let floor = floor(model);
    let counts: Vec<(String, Option<String>, Color32, Color32)> = ["error", "warn", "info"]
        .into_iter()
        .enumerate()
        .map(|(at, level)| {
            let many = listing.counted[at];
            let kept = keeps(level, floor);
            if kept == Some(false) {
                // A dash with its reason: nothing of this tier was ever
                // written down (ADR-0026).
                (
                    words.event_count_none(level).to_owned(),
                    floor.map(|floor| words.events_below_kept(floor)),
                    palette.ink_faint,
                    palette.line,
                )
            } else {
                let (ink, edge) = match tone(level).filter(|_| many > 0) {
                    Some(Tone::Bad) => (palette.bad, palette.bad),
                    Some(Tone::Warn) => (palette.warn, palette.warn),
                    None => (palette.ink_faint, palette.line),
                };
                (
                    words.event_count(level, many),
                    kept.is_none()
                        .then(|| words.events_kept_unknown().to_owned()),
                    ink,
                    edge,
                )
            }
        })
        .collect();
    let tags: Vec<Tag> = counts
        .iter()
        .map(|(word, _, ink, edge)| Tag::new(painter, word, *ink, *edge).tabular(painter))
        .collect();
    let glyph = explain::glyph(size::BODY);
    let counts_width = tags.iter().map(Tag::width).sum::<f32>()
        + crate::shell::gaps(tags.len(), TAG_GAP)
        + TAG_GAP
        + glyph;
    let under = name.width() + SPACE[4] + counts_width > text_width + 0.01;
    let (mut x, counts_baseline) = if under {
        let ascent = tags.first().map_or(0.0, Tag::baseline);
        (text_left, row_top + name_line + SPACE[0] + ascent)
    } else {
        (text_left + name.width() + SPACE[4], baseline)
    };
    let mut tags_top = row_top;
    let mut tags_height: f32 = 0.0;
    for (at, (tag, (_, says, _, _))) in tags.into_iter().zip(&counts).enumerate() {
        if at > 0 {
            x += TAG_GAP;
        }
        tags_top = counts_baseline - tag.baseline();
        tags_height = tag.height();
        let rect = tag.show(
            ui,
            id.with(("count", at)),
            pos2(x, tags_top),
            says.as_deref(),
            palette,
            state,
        );
        x = rect.max.x;
    }
    // The mark, centred in the row of the counts.
    explain::show(
        ui,
        id.with("why"),
        pos2(x + TAG_GAP, tags_top + (tags_height - glyph) / 2.0),
        size::BODY,
        &explain::Says::plain(words, words.events_count_why()),
        palette,
        &mut state.focus,
    );
    let who_right = x + TAG_GAP + glyph;
    let who_bottom = if under {
        tags_top + tags_height
    } else {
        row_top + name_line
    };
    let mut head_bottom = who_bottom + HEAD_PAD;

    // How far the list reaches, in the ink of a note, at the far end - or
    // under the name where the row has no room for it.
    if let Some(reach) = listing.reach {
        let aside = Text::new(
            painter,
            &words.events_reach(reach, listing.cut, EVENT_LINES),
            Face::Body,
            size::SMALL,
            0.0,
            palette.ink_faint,
        );
        if !under && who_right + SPACE[6] + aside.width() <= text_left + text_width + 0.01 {
            aside.paint_on_baseline(
                painter,
                text_left + text_width - aside.tabular_width(painter),
                baseline,
            );
        } else {
            let line = line_height(size::SMALL);
            let below = who_bottom + SPACE[1];
            aside.paint_in_line(painter, pos2(text_left, below), line);
            head_bottom = below + line + HEAD_PAD;
        }
    }
    panel::head(
        ui,
        Some(band),
        left + 1.0,
        width - 2.0,
        top + 1.0,
        head_bottom,
        palette,
    );

    // The body: the tiers, and under them the list.
    let mut y = head_bottom + 1.0 + SPACE[4];
    let labels: Vec<String> = EventTier::ALL
        .iter()
        .map(|tier| words.event_tier_label(*tier).to_owned())
        .collect();
    let chosen = EventTier::ALL
        .iter()
        .position(|tier| *tier == page.tier)
        .unwrap_or(0);
    let (picked, row_box) = choice::show_within(
        ui,
        id.with("tier"),
        pos2(text_left, y),
        text_width,
        &labels,
        chosen,
        palette,
        &mut state.focus,
    );
    if let Some(picked) = picked
        && let Some(tier) = EventTier::ALL.get(picked)
    {
        pressed.push(Pressed::Tier(*tier));
    }
    y = row_box.max.y + SPACE[4];

    if let Some(sentence) = page.instead(model.connected, listing, words) {
        let line = line_height(size::TEXT);
        let lines = wrapped(
            painter,
            &sentence,
            Face::Body,
            size::TEXT,
            palette.ink_faint,
            text_width,
            0.0,
        );
        for text in &lines {
            text.paint_in_line(painter, pos2(text_left, y), line);
            y += line;
        }
    } else {
        for (place, at) in listing.shown.iter().enumerate() {
            let Some(event) = listing.events.get(*at) else {
                continue;
            };
            if place > 0 {
                y += ROW_GAP;
            }
            // What has an end says how long it took; what has none says which
            // of the two things that can mean.
            let span = lasted(event)
                .map(|seconds| words.lasted_for(seconds))
                .or_else(|| {
                    event.running.then(|| {
                        if listing.still.contains(at) {
                            words.event_ongoing(&event.code).to_owned()
                        } else {
                            words.event_end_unknown().to_owned()
                        }
                    })
                });
            let dot = match tone(&event.level) {
                Some(Tone::Bad) => palette.bad,
                Some(Tone::Warn) => palette.warn,
                None => palette.ink_faint,
            };
            y += row(
                ui,
                text_left,
                text_width,
                y,
                &Lead::Dot(dot),
                Some(&words.moment_with_day(event.at)),
                &words.event_said(event),
                span.as_deref(),
                palette,
            );
        }
    }
    let bottom = y + SPACE[5] + 1.0;
    panel::frame(
        ui,
        ground,
        Rect::from_min_max(pos2(left, top), pos2(left + width, bottom)),
        palette,
    );
    bottom - top
}

/// The width a run of text takes in a line with the spaces at its end
/// counted, as they count before what follows on the line.
fn spanned(painter: &egui::Painter, text: &str, face: Face, font: f32) -> f32 {
    let with = Text::new(
        painter,
        &format!("{text}|"),
        face,
        font,
        0.0,
        Color32::PLACEHOLDER,
    );
    let bar = Text::new(painter, "|", face, font, 0.0, Color32::PLACEHOLDER);
    with.width() - bar.width()
}

/// Where the rest of the lines are, under the cards: a path to read and to
/// copy, not a folder to open - this window opens no folder (ADR-0094).
/// Says how tall it came out.
#[expect(
    clippy::too_many_arguments,
    reason = "its place, what it says, and the frame's state"
)]
fn folder(
    ui: &Ui,
    id: Id,
    left: f32,
    width: f32,
    top: f32,
    place: Option<&Where>,
    palette: &Palette,
    state: &mut State,
    pressed: &mut Vec<Pressed>,
) -> f32 {
    let painter = ui.painter();
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let line = line_height(size::TEXT);
    let Some(place) = place.filter(|place| !place.path.is_empty()) else {
        let sentence = place.map_or_else(
            || words.log_no_folder().to_owned(),
            |place| format!("{}{}", place.before, place.after),
        );
        let lines = wrapped(
            painter,
            &sentence,
            Face::Body,
            size::TEXT,
            palette.ink_faint,
            width,
            0.0,
        );
        let mut y = top;
        for text in &lines {
            text.paint_in_line(painter, pos2(left, y), line);
            y += line;
        }
        return y - top;
    };
    // The sentence, the path in the mono face, and the button after a space
    // and 8 px, all on the button's baseline - the
    // line is as tall as the button.
    let button = Minor::new(painter, words.info_copy_path(), palette);
    let before = spanned(painter, &place.before, Face::Body, size::TEXT);
    let path = Text::new(
        painter,
        &place.path,
        Face::Mono,
        size::TEXT,
        0.0,
        palette.ink_faint,
    );
    let after = spanned(
        painter,
        &format!("{} ", place.after),
        Face::Body,
        size::TEXT,
    );
    let whole = before + path.width() + after + SPACE[3] + button.width();
    let (path_at, button_at, height) = if whole <= width + 0.01 {
        let baseline = top + Minor::baseline();
        Text::new(
            painter,
            place.before.trim_end(),
            Face::Body,
            size::TEXT,
            0.0,
            palette.ink_faint,
        )
        .paint_on_baseline(painter, left, baseline);
        (
            pos2(left + before, baseline),
            pos2(left + before + path.width() + after + SPACE[3], top),
            Minor::height(),
        )
    } else {
        // A long path on a narrow window: the sentence on its own lines,
        // the path and the button on the next.
        let lines = wrapped(
            painter,
            place.before.trim_end(),
            Face::Body,
            size::TEXT,
            palette.ink_faint,
            width,
            0.0,
        );
        let mut y = top;
        for text in &lines {
            text.paint_in_line(painter, pos2(left, y), line);
            y += line;
        }
        let baseline = y + Minor::baseline();
        // Where the path leaves the button no room beside it: the button
        // under it, where the keyboard and a press reach it.
        let beside = path.width() + after + SPACE[3];
        let button_at = if beside + button.width() <= width + 0.01 {
            pos2(left + beside, y)
        } else {
            pos2(left, y + Minor::height() + SPACE[1])
        };
        let height = button_at.y - top + Minor::height();
        (pos2(left, baseline), button_at, height)
    };
    path.paint_on_baseline(painter, path_at.x, path_at.y);
    if !place.after.trim().is_empty() {
        Text::new(
            painter,
            place.after.trim(),
            Face::Body,
            size::TEXT,
            0.0,
            palette.ink_faint,
        )
        .paint_on_baseline(painter, path_at.x + path.width(), path_at.y);
    }
    if button.show(ui, id.with("copy"), button_at, true, palette, state) {
        pressed.push(Pressed::Copy(place.path.clone()));
    }
    height
}

#[cfg(test)]
mod tests {
    //! What the page asks, and what it says in place of the list and under it.

    use serde_json::Value;
    use serde_json::json;

    use super::*;
    use crate::bridge::{Failure, FailureCode};
    use crate::words::Speech;

    /// A line of the given code.
    fn an_occasion(seconds: u64, code: &str, level: &str, fields: &str) -> LogEntry {
        LogEntry {
            at: seconds * 1000,
            level: level.to_owned(),
            target: "hwcockpitd".to_owned(),
            message: code.to_owned(),
            code: Some(code.to_owned()).filter(|code| !code.is_empty()),
            fields: fields.to_owned(),
        }
    }

    /// The answer to `log.tail` with these lines.
    #[expect(
        clippy::unnecessary_wraps,
        reason = "an answer as the bridge's desk hands it"
    )]
    fn lines(entries: &[LogEntry]) -> Answer {
        Ok(json!({ "entries": entries }))
    }

    /// The page as it opens, its ask answered.
    fn opened_with(answer: &Answer) -> Events {
        let mut page = Events::default();
        let mut requests = Requests::default();
        page.follow(&mut requests);
        page.answered(page.number, answer);
        page
    }

    /// What the page says for a list, connected or not, in German.
    fn said(page: &Events, model: &Model) -> Option<String> {
        let words = Speech::default();
        let listing = Listing::of(&page.entries, page.tier, model, &*words);
        page.instead(model.connected, &listing, &*words)
    }

    fn connected() -> Model {
        Model {
            connected: true,
            ..Model::default()
        }
    }

    #[test]
    fn it_asks_once_as_it_opens_and_again_only_when_told() {
        let mut page = Events::default();
        let mut requests = Requests::default();
        page.follow(&mut requests);
        let asked = requests.take();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].method, "log.tail");
        // `info` and five hundred: the occasions are written at every level.
        assert_eq!(asked[0].params, json!({ "level": "info", "limit": 500 }));
        // Every frame after it asks nothing: no interval, no switch that
        // gives it one (NF-004).
        for _ in 0..600 {
            page.follow(&mut requests);
        }
        assert_eq!(requests.take(), []);
        // The button asks again.
        page.ask(&mut requests);
        assert_eq!(requests.take().len(), 1);
        // Opened anew, it asks once more, and an answer to an ask of before
        // lands nowhere.
        let before = page.number;
        page.reopen();
        page.follow(&mut requests);
        assert_eq!(requests.take().len(), 1);
        page.answered(before, &lines(&[an_occasion(1, "panicked", "error", "")]));
        assert!(!page.ready);
    }

    #[test]
    fn it_lists_what_the_service_called_an_occasion_and_nothing_else() {
        let page = opened_with(&lines(&[
            an_occasion(1, "service_started", "info", ""),
            LogEntry {
                code: None,
                message: "a line with no code at all".to_owned(),
                ..an_occasion(2, "", "warn", "")
            },
        ]));
        let words = Speech::default();
        let listing = Listing::of(&page.entries, page.tier, &connected(), &*words);
        assert_eq!(listing.events.len(), 1);
        assert_eq!(listing.events[0].code, "service_started");
        assert_eq!(said(&page, &connected()), None);
    }

    #[test]
    fn four_kinds_of_nothing_are_four_sentences() {
        let words = Speech::default();
        // Before an answer.
        let page = Events::default();
        assert_eq!(said(&page, &connected()).as_deref(), Some(words.loading()));
        // Nobody answered: not "nothing happened".
        let refused: Answer = Err(Failure::of(FailureCode::Unreachable));
        let mut page = opened_with(&refused);
        page.lost = Some(false);
        assert_ne!(
            said(&page, &connected()).as_deref(),
            Some(words.events_none())
        );
        // The buffer holds none.
        let page = opened_with(&lines(&[]));
        assert_eq!(
            said(&page, &connected()).as_deref(),
            Some(words.events_none())
        );
        // It holds one, and the tier hides it.
        let mut page = opened_with(&lines(&[an_occasion(1, "service_started", "info", "")]));
        assert_eq!(said(&page, &connected()), None);
        page.tier = EventTier::Error;
        assert_eq!(
            said(&page, &connected()).as_deref(),
            Some(words.events_none_at_tier())
        );
    }

    /// Without a connection the page says so, and blames the service
    /// only where it is there and gave nothing.
    #[test]
    fn whose_failure_it_is_is_said() {
        let words = Speech::default();
        let refused: Answer = Err(Failure::of(FailureCode::Unreachable));
        let offline = Model::default();
        let mut page = opened_with(&refused);
        page.lost = Some(!offline.connected);
        assert_eq!(said(&page, &offline).as_deref(), Some(words.log_offline()));
        // The connection back after an ask that went out without one.
        assert_eq!(
            said(&page, &connected()),
            Some(words.log_back(words.refresh()))
        );
        // A refusal with the connection standing is the service's own.
        let failed: Answer = Err(Failure::of(FailureCode::InternalError));
        let mut page = opened_with(&failed);
        page.lost = Some(false);
        assert_eq!(
            said(&page, &connected()).as_deref(),
            Some(words.log_failed())
        );
        // An answer that is not lines is no lines.
        let odd: Answer = Ok(Value::Null);
        assert!(opened_with(&odd).failed);
    }

    fn an_info(directory: Option<&str>) -> SystemInfo {
        let mut logging = json!({ "overridden": false });
        if let Some(directory) = directory {
            logging["directory"] = json!(directory);
        }
        serde_json::from_value(json!({
            "service": "0.1.0", "protocol": 1, "driver": { "usable": true },
            "chips": [], "warnings": [], "logging": logging,
        }))
        .expect("an info")
    }

    #[test]
    fn the_folder_is_the_service_s_the_default_or_none() {
        let words = Speech::default();
        // Not heard from: the default folder, said as the default.
        let place = where_of(None, &*words).expect("a folder");
        assert_eq!(place.path, r"%ProgramData%\HardwareCockpit\logs");
        assert_eq!(
            format!("{}{}{}", place.before, place.path, place.after),
            words.log_folder_default(DEFAULT_LOG_FOLDER)
        );
        // The folder it reports.
        let info = an_info(Some(r"D:\Data\HardwareCockpit\logs"));
        let place = where_of(Some(&info), &*words).expect("a folder");
        assert_eq!(
            format!("{}{}{}", place.before, place.path, place.after),
            words.log_folder(r"D:\Data\HardwareCockpit\logs")
        );
        assert_eq!(place.path, r"D:\Data\HardwareCockpit\logs");
        // It has spoken and named none: it writes no file.
        assert_eq!(where_of(Some(&an_info(None)), &*words), None);
    }

    /// The alarms' history (ADR-0105): a standstill and its end are one row
    /// with its span, and one still standing says so only while the service
    /// holds its alarm.
    #[test]
    fn a_standstill_is_one_row_and_still_stands_only_while_its_alarm_does() {
        let words = Speech::default();
        let about = |seconds, code, control: &str, level| {
            an_occasion(seconds, code, level, &format!("control=\"{control}\""))
        };
        let page = opened_with(&lines(&[
            about(0, "fan_stopped", "lpc/x/control/1", "warn"),
            about(25, "fan_turns_again", "lpc/x/control/1", "info"),
        ]));
        let listing = Listing::of(&page.entries, page.tier, &connected(), &*words);
        assert_eq!(listing.shown.len(), 1);
        let row = &listing.events[0];
        assert_eq!(row.code, "fan_stopped");
        assert_eq!(
            lasted(row).map(|span| words.lasted_for(span)).as_deref(),
            Some("25 s")
        );

        let page = opened_with(&lines(&[
            about(0, "fan_stopped", "lpc/x/control/1", "warn"),
            an_occasion(5, "panicked", "error", ""),
            about(10, "fan_stopped", "lpc/x/control/2", "warn"),
        ]));
        let model = Model {
            connected: true,
            status: Some(
                serde_json::from_value(json!({
                    "regulating": true, "emergency": false, "emergency_state": "armed",
                    "emergency_controls": 0, "uptime_s": 0, "cycles": 0,
                    "alarms": [{ "id": 1, "code": "fan_stopped", "priority": "medium",
                        "state": "active_unacknowledged", "since": 0,
                        "source": "lpc/x/control/2" }],
                }))
                .expect("a status"),
            ),
            ..Model::default()
        };
        let listing = Listing::of(&page.entries, page.tier, &model, &*words);
        // Newest first: the second fan still stands; the first has no end
        // here and no alarm.
        assert_eq!(listing.still.iter().copied().collect::<Vec<_>>(), [0]);
        assert_eq!(words.event_ongoing(&listing.events[0].code), "besteht noch");
        assert!(listing.events[2].running && !listing.still.contains(&2));
        assert_eq!(listing.counted, [1, 2, 0]);
    }

    /// The tiers and the counts: a floor, and the counts over all of it.
    #[test]
    fn a_tier_is_a_floor_and_the_counts_are_taken_over_everything() {
        let words = Speech::default();
        let mut page = opened_with(&lines(&[
            an_occasion(1, "controls_released", "info", ""),
            an_occasion(2, "loop_stalled", "warn", ""),
            an_occasion(3, "panicked", "error", ""),
        ]));
        let all = Listing::of(&page.entries, page.tier, &connected(), &*words);
        assert_eq!(all.shown, [0, 1, 2]);
        page.tier = EventTier::Warn;
        let warn = Listing::of(&page.entries, page.tier, &connected(), &*words);
        assert_eq!(warn.shown, [0, 1]);
        assert_eq!(warn.counted, all.counted);
        assert_eq!(warn.reach, Some(1000));
        assert!(!warn.cut);
        // A tier the service keeps no lines of has a dash; errors are always
        // kept; without a known floor nothing is settled.
        assert_eq!(keeps("info", Some(LogLevel::Warn)), Some(false));
        assert_eq!(keeps("warn", Some(LogLevel::Warn)), Some(true));
        assert_eq!(keeps("error", None), Some(true));
        assert_eq!(keeps("warn", None), None);
    }

    /// "names the default folder of the log, as the default, and copies
    /// it": in the tests' window, with no description heard from the
    /// service, the folder is the default and "Pfad kopieren" puts it on
    /// the clipboard.
    #[cfg(feature = "mock")]
    #[test]
    fn names_the_default_folder_of_the_log_as_the_default_and_copies_it() {
        use egui::accesskit::Role;
        let words = Speech::default();
        let mut window = crate::testing::Opening::default()
            .page("events")
            .size(1240.0, 2000.0)
            .open();
        window.model.info = None;
        window.model.connected = false;
        window.run(2);
        let painted = window.texts().join(" ");
        let default = words.log_folder_default(DEFAULT_LOG_FOLDER);
        let (before, _) = default
            .split_once(DEFAULT_LOG_FOLDER)
            .unwrap_or((default.as_str(), ""));
        assert!(painted.contains(before.trim()), "{painted}");
        assert!(painted.contains(DEFAULT_LOG_FOLDER), "{painted}");
        assert!(!painted.contains(words.log_no_folder()), "{painted}");
        let _ = window.take_copied();
        window.press(Role::Button, words.info_copy_path());
        assert_eq!(
            window.take_copied(),
            [r"%ProgramData%\HardwareCockpit\logs"]
        );
    }
}

/// The card of what stands right now, on the tests' window against the
/// made-up service: the emergency and the alarms as the header's list shows
/// them, the warnings, and "Nichts zu melden." only where none of them
/// stands.
#[cfg(test)]
#[cfg(feature = "mock")]
mod open_now {
    use egui::accesskit::Role;
    use egui::{Color32, Rect};

    use crate::mock::address::{Address, Scenario};
    use crate::testing::{Opening, Window};

    /// The events page on this machine, tall enough for the whole page.
    fn events(address: Address) -> Window {
        Opening::default()
            .address(address)
            .page("events")
            .size(1240.0, 2000.0)
            .open()
    }

    /// The card's body: from under its name down to the occasions' card's
    /// name.
    fn card(window: &Window) -> Rect {
        let speech = window.state.speech;
        let painted = window.painted();
        let name = painted
            .iter()
            .find(|(text, _)| text == speech.events_now())
            .map_or_else(
                || panic!("the card's name in {:?}", window.texts()),
                |(_, rect)| *rect,
            );
        let bottom = painted
            .iter()
            .find(|(text, _)| text == speech.events_card())
            .map_or_else(
                || panic!("the occasions' card in {:?}", window.texts()),
                |(_, rect)| rect.min.y,
            );
        // From the card's edge, a padding before its name.
        Rect::from_x_y_ranges(name.min.x - 16.0..=window.size().x, name.max.y..=bottom)
    }

    /// What the card says, one painted text after the other.
    fn said(window: &Window) -> Vec<String> {
        let card = card(window);
        window
            .painted()
            .into_iter()
            .filter(|(_, rect)| card.contains(rect.center()))
            .map(|(text, _)| text)
            .collect()
    }

    /// The ink a text in the card is painted in.
    fn ink_of(window: &Window, text: &str) -> Option<Color32> {
        let card = card(window);
        window
            .drawn()
            .into_iter()
            .find(|drawn| drawn.text.as_deref() == Some(text) && card.contains(drawn.rect.center()))
            .and_then(|drawn| drawn.ink)
    }

    /// Whether a dot of this colour is painted in the card.
    fn dotted(window: &Window, colour: Color32) -> bool {
        let card = card(window);
        window.drawn().into_iter().any(|drawn| {
            drawn.text.is_none() && drawn.fill == Some(colour) && card.contains(drawn.rect.center())
        })
    }

    /// "has a name of its own, and not the overview's": "Was gerade
    /// ansteht", and no "Systemzustand" on the page.
    #[test]
    fn has_a_name_of_its_own_and_not_the_overview_s() {
        let window = events(Address::PLAIN);
        let speech = window.state.speech;
        assert_eq!(speech.events_now(), "Was gerade ansteht");
        assert!(
            window
                .texts()
                .iter()
                .any(|text| text == speech.events_now())
        );
        assert!(
            !window
                .texts()
                .iter()
                .any(|text| text == speech.system_state()),
            "{:?}",
            window.texts()
        );
    }

    /// "says nothing is to report, in the good colour, only where nothing
    /// stands".
    #[test]
    fn says_nothing_is_to_report_in_the_good_colour_only_where_nothing_stands() {
        let mut window = events(Address::PLAIN);
        let speech = window.state.speech;
        let palette = window.state.palette();
        assert_eq!(said(&window), [speech.messages_none()]);
        assert!(dotted(&window, palette.good));
        // A warning of the service's: amber, and nothing good.
        if let Some(info) = window.model.info.as_mut() {
            info.warnings = vec!["driver_missing".to_owned()];
        }
        window.run(1);
        let lines = said(&window).join(" ");
        assert!(!lines.contains(speech.messages_none()), "{lines}");
        assert!(dotted(&window, palette.warn));
        assert!(!dotted(&window, palette.good));
    }

    /// "lists the emergency and its alarm in the list's form, colour and
    /// word": the high mark in the colour of alarm, "HOCH", what it is
    /// about and since when - and nothing to report nowhere.
    #[test]
    fn lists_the_emergency_and_its_alarm_in_the_list_s_form_colour_and_word() {
        let window = events(Address {
            scenario: Scenario::Emergency,
            ..Address::PLAIN
        });
        let speech = window.state.speech;
        let palette = window.state.palette();
        let lines = said(&window);
        let joined = lines.join(" ");
        assert!(!joined.contains(speech.messages_none()), "{joined}");
        assert!(!dotted(&window, palette.good));
        assert!(
            lines.contains(&speech.alarm_rank("high", false)),
            "{lines:?}"
        );
        assert!(
            joined.contains(&speech.alarm_title("emergency", None)),
            "{joined}"
        );
        assert!(joined.contains("seit "), "{joined}");
        assert_eq!(ink_of(&window, "●"), Some(palette.bad));
        // The mark for the eye alone; the rank in words for a screen reader.
        let told: Vec<String> = window
            .widgets()
            .into_iter()
            .filter(|widget| {
                widget.role == Role::Label && card(&window).contains(widget.rect.center())
            })
            .map(|widget| widget.name)
            .collect();
        assert!(told.contains(&speech.alarm_rank("high", false)), "{told:?}");
        assert!(!told.iter().any(|name| name == "●"), "{told:?}");
    }

    /// "lists a medium alarm in amber, and one over with its check": the
    /// marks and the ranks of the list.
    #[test]
    fn lists_a_medium_alarm_in_amber_and_one_over_with_its_check() {
        let window = events(Address {
            scenario: Scenario::Limited,
            ..Address::PLAIN
        });
        let speech = window.state.speech;
        let palette = window.state.palette();
        let lines = said(&window);
        assert!(
            lines.contains(&speech.alarm_rank("medium", false)),
            "{lines:?}"
        );
        assert!(
            lines.contains(&speech.alarm_rank("medium", true)),
            "{lines:?}"
        );
        assert_eq!(ink_of(&window, "○"), Some(palette.warn));
        assert_eq!(ink_of(&window, "✓"), Some(palette.good));
        assert!(!lines.join(" ").contains(speech.messages_none()));
    }

    /// "names the emergency where the status says one and the list holds
    /// no alarm for it": a service that keeps no list - high, without a
    /// time.
    #[test]
    fn names_the_emergency_where_the_status_says_one_and_the_list_has_none() {
        let mut window = events(Address::PLAIN);
        if let Some(status) = window.model.status.as_mut() {
            status.emergency = true;
            status.alarms.clear();
        }
        window.run(1);
        let speech = window.state.speech;
        let palette = window.state.palette();
        let joined = said(&window).join(" ");
        assert!(
            joined.contains(&speech.alarm_title("emergency", None)),
            "{joined}"
        );
        assert!(!joined.contains("seit "), "{joined}");
        assert!(!joined.contains(speech.messages_none()), "{joined}");
        assert_eq!(ink_of(&window, "●"), Some(palette.bad));
    }

    /// "says without a connection that nothing of now can be seen", as the
    /// header's list does - and not that nothing is to report.
    #[test]
    fn says_without_a_connection_that_nothing_of_now_can_be_seen() {
        let mut window = events(Address::PLAIN);
        window.model.connected = false;
        window.model.status = None;
        window.run(1);
        let speech = window.state.speech;
        let palette = window.state.palette();
        let joined = said(&window).join(" ");
        assert!(joined.contains("Keine Verbindung zum Dienst"), "{joined}");
        assert!(!joined.contains(speech.messages_none()), "{joined}");
        assert!(!dotted(&window, palette.good));
    }
}
