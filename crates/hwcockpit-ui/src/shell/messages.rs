// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The list under the header's light (ADR-0034, decision C; ADR-0105): the
//! alarms and the warnings the service names.
//!
//! **The list** is the service's (`system.status`, `alarms`): it raises,
//! clears and remembers every alarm, and every window reads the same one.
//! Opening the list is looking; acknowledging is saying so, and only that
//! lets the light go back. What this window acknowledged counts at once,
//! before the next status says so (`seen`), so that a button that came back
//! after it was pressed does not invite a second press.
//!
//! **Each entry**: the mark and the word for its priority, what it is
//! about, when, the sentence about what it means and what to do, and at most
//! three ways out - a page, which closes the list, or taking
//! an output back from a foreign writer, which asks the service and leaves
//! the list open so that the alarm can be seen clearing - and "Quittieren"
//! while nobody has. "Alle quittieren" over the list sends the numbers the
//! list shows, never "all": an alarm raised between drawing and pressing is
//! one nobody has seen. Acknowledging and taking back need the right
//! "Bedienen"; without it the buttons are off and a line says why.
//!
//! **Under the alarms** what the service says is missing right now, each
//! with its reason printed under it, and the two about
//! the kernel driver with the button that installs it
//! (`components/driver_install.rs`, ADR-0013, F-046) - beside what is said
//! where the sheet has room, under it at the end where it has not, which at
//! the sheet's 400 px is nearly always. Nothing current while there is no
//! connection: the list says why it is empty instead.
//!
//! **The sheet**: 6 px under the light, its right edge on the light's, 400 px
//! wide and at most the window less 32 px, padded 10 px above and 12 px
//! beside and below inside an edge of `line` with the window's corner, on
//! `bg_panel` with `shadow_pop`, its parts 8 px apart in a column. It keeps
//! the keyboard while it stands (`Focus::trap`), the first of its buttons
//! taking it as it opens; Escape, a press beside it and the light again close
//! it, and the keyboard goes back to the light.
//!
//! Where it is taller than 460 px or 60 % of the window it scrolls inside
//! itself, to a
//! control the keyboard reaches out of sight as well (`scroll.rs`).
//!
//! To a screen reader (`shell/access.rs`) the light is "Meldungen anzeigen"
//! (`header.rs`), the sheet a dialog `MESSAGES`, a failed acknowledgement
//! an alert.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use hwcockpit_ipc::methods;
use std::collections::BTreeSet;

use egui::{Color32, CursorIcon, Id, Order, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use hwcockpit_ipc::{Alarm, AlarmsAcknowledged, Right};

use super::State;
use super::focus::{Landing, Ring, activated};
use super::route::Page;
use super::scroll::{Axis, Scroller};
use super::text::{Face, Text, baseline_in, line_height, wrapped};
use super::{layer, radius, shadow, snapped};
use crate::alarms::{
    Action, actions_of, active, consequence_of, ink_of, listed, mark_of, name_of, unacknowledged,
    when_of,
};
use crate::components::driver_install::{self, DriverInstall};
use crate::components::explain::{Align, placed};
use crate::components::minor::Minor;
use crate::installing::Place;
use crate::look::{self, Palette, SPACE, size};
use crate::model::Model;
use crate::requests::{Answer, Reply, Requests};
use crate::words::Words;

/// The sheet's widest, and how far it keeps from the window's sides.
const WIDTH: f32 = 400.0;
const MARGIN: f32 = 16.0;

/// The highest it grows, at most 60 % of the window.
const HIGHEST: f32 = 460.0;

/// Its padding (10 px above, 12 px beside and below) and edge.
const PAD_TOP: f32 = SPACE[4];
const PAD_SIDE: f32 = SPACE[5];
const PAD_BOTTOM: f32 = SPACE[5];
const EDGE: f32 = 1.0;

/// Between its parts (8 px), between the entries (10 px), and between an
/// entry's lines (4 px).
const GAP: f32 = SPACE[3];
const ENTRY_GAP: f32 = SPACE[4];
const PART_GAP: f32 = SPACE[1];

/// The gaps of an entry's first line (2 px between its lines, 8 px between
/// its parts) and between its ways out (6 px).
const WHAT_ROW_GAP: f32 = SPACE[0];
const WHAT_GAP: f32 = SPACE[3];
const WAYS_GAP: f32 = SPACE[2];

/// The warnings: 7 px apart, the dot 7 px and 8 px before what is said,
/// the reason 2 px under it, and what is said beside the driver's button
/// no narrower than 20 em, the button under it 6 px lower where it is not.
const LINES_GAP: f32 = 7.0;
const DOT: f32 = 7.0;
const DOT_GAP: f32 = SPACE[3];
const WHY_TOP: f32 = SPACE[0];
const SAID_LEAST: f32 = 20.0 * size::TEXT;
const DRIVING_ROW_GAP: f32 = SPACE[2];

/// The way into the events page (padded 3 px by 10 px).
const MORE_PAD_Y: f32 = 3.0;
const MORE_PAD_X: f32 = SPACE[4];

/// The list's state, one for the window.
#[derive(Debug, Default)]
pub(crate) struct Messages {
    /// Whether the list stands (`open`).
    pub(crate) open: bool,
    /// What this window has acknowledged, until the next status says so
    /// (`acknowledged`): a number once acknowledged never becomes
    /// unacknowledged again, so the set is safe to keep.
    acknowledged: BTreeSet<u64>,
    /// Whether an acknowledgement or a reclaim is on its way (`busy`).
    busy: bool,
    /// Whether the last of them was refused or not answered (`failed`).
    failed: bool,
}

impl Messages {
    /// What this window has acknowledged, for the light and the system
    /// state's cards (`seen`).
    pub(crate) fn acknowledged(&self) -> &BTreeSet<u64> {
        &self.acknowledged
    }

    /// Whether an acknowledgement or a reclaim is on its way: the cards
    /// of the system state wait for it as the list does.
    pub(crate) fn busy(&self) -> bool {
        self.busy
    }

    /// Whether an answer is the list's.
    pub(crate) fn asks(reply: Reply) -> bool {
        matches!(reply, Reply::AlarmsAcknowledged | Reply::AlarmReclaimed)
    }

    /// Acknowledges these alarms (`acknowledge`), by their numbers: from
    /// the list, and from an output's card in the system state (ADR-0241),
    /// which shares what was acknowledged and what is on its way with it.
    pub(crate) fn acknowledge(&mut self, ids: &[u64], requests: &mut Requests) {
        self.busy = true;
        self.failed = false;
        requests.ask::<methods::AlarmsAcknowledge>(
            &hwcockpit_ipc::AlarmAcknowledge {
                alarms: ids.to_vec(),
                all: false,
            },
            Reply::AlarmsAcknowledged,
        );
    }

    /// Takes the output an alarm is about back from a foreign writer
    /// (`act` with `reclaim`, ADR-0065).
    fn reclaim(&mut self, source: &str, requests: &mut Requests) {
        self.busy = true;
        self.failed = false;
        requests.ask::<methods::ControlsReclaim>(
            &hwcockpit_ipc::ControlReclaim {
                controls: vec![source.to_owned()],
            },
            Reply::AlarmReclaimed,
        );
    }

    /// The service's answer: what it acknowledged is kept, and a refusal or
    /// no answer says so under the list.
    pub(crate) fn answered(&mut self, reply: Reply, answer: &Answer) {
        self.busy = false;
        match (reply, answer) {
            (Reply::AlarmsAcknowledged, Ok(value)) => {
                match serde_json::from_value::<AlarmsAcknowledged>(value.clone()) {
                    Ok(done) => self.acknowledged.extend(done.acknowledged),
                    Err(_) => self.failed = true,
                }
            }
            (_, Ok(_)) => {}
            (_, Err(_)) => self.failed = true,
        }
    }
}

/// Whether this session may acknowledge and take an output back: the right
/// "Bedienen" (ADR-0105).
fn may_operate(model: &Model) -> bool {
    model.connected
        && model
            .connection
            .as_ref()
            .is_some_and(|connection| connection.rights.contains(&Right::Operate))
}

/// What a way out is called on its button (`ACTION_WORDS`); `graphics` is
/// how many graphics adapters the side bar lists, which names a card's page.
fn action_word(action: Action, words: &dyn Words, graphics: usize) -> String {
    match action {
        Action::Control => words.alarm_to_control().to_owned(),
        Action::Curves => words.alarm_to_curves().to_owned(),
        Action::Processor => words.alarm_to_processor().to_owned(),
        Action::Graphics(index) => words.alarm_to_graphics(index, graphics),
        Action::Drives => words.alarm_to_drives().to_owned(),
        Action::Reclaim => words.alarm_reclaim().to_owned(),
    }
}

/// One part of a row whose parts wrap and stand on one baseline: its lines,
/// laid out for the width it got, and how far its first baseline lies under
/// its top.
struct Part {
    lines: Vec<Text>,
    line: f32,
    left: f32,
    /// How far its text stands in from its left, centred in a width of its
    /// own, an em wide.
    inset: f32,
    top: f32,
    baseline: f32,
}

impl Part {
    fn height(&self) -> f32 {
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        let lines = self.lines.len() as f32;
        self.line * lines
    }
}

/// What one part of an entry's first line says, and how: the text, its face,
/// its size, its letter spacing, its ink, and a width of its own where it
/// has one.
struct Said<'a> {
    text: &'a str,
    face: Face,
    size: f32,
    spacing: f32,
    ink: Color32,
    fixed: Option<f32>,
}

impl<'a> Said<'a> {
    fn of(text: &'a str, face: Face, size: f32, ink: Color32) -> Self {
        Self {
            text,
            face,
            size,
            spacing: 0.0,
            ink,
            fixed: None,
        }
    }
}

/// Lays an entry's first line out (wrapping, on the baseline, 2 px between
/// its lines and 8 px between its parts): each
/// part goes on the line where it fits whole, else it begins the next; one
/// wider than the line is as wide as the line and wraps inside it; one with
/// a width of its own has its text in the middle of it. Says the parts placed
/// from the row's top left, and the row's height.
fn what_row(painter: &egui::Painter, parts: &[Said<'_>], width: f32) -> (Vec<Part>, f32) {
    let mut placed: Vec<Part> = Vec::new();
    let mut rows: Vec<(usize, usize)> = Vec::new();
    let mut used = 0.0;
    let mut first = 0;
    for (index, part) in parts.iter().enumerate() {
        let Said {
            text: said,
            face,
            size,
            spacing,
            ink,
            fixed,
        } = part;
        let natural = Text::new(painter, said, *face, *size, *spacing, *ink).width();
        let whole = fixed.unwrap_or(natural);
        let wanted = if index > first {
            WHAT_GAP + whole
        } else {
            whole
        };
        if index > first && used + wanted > width + 0.01 {
            rows.push((first, index));
            first = index;
            used = 0.0;
        }
        let left = if index > first { used + WHAT_GAP } else { 0.0 };
        let room = (width - left).max(0.0);
        let line = line_height(*size);
        let lines = if whole <= room + 0.01 {
            vec![Text::new(painter, said, *face, *size, *spacing, *ink)]
        } else {
            wrapped(painter, said, *face, *size, *ink, room, 0.0)
        };
        let laid = fixed.unwrap_or_else(|| lines.iter().map(Text::width).fold(0.0, f32::max));
        placed.push(Part {
            baseline: baseline_in(*face, *size, line),
            lines,
            line,
            left,
            inset: fixed.map_or(0.0, |fixed| (fixed - natural) / 2.0),
            top: 0.0,
        });
        used = left + laid.min(room);
    }
    rows.push((first, parts.len()));
    // Each row on its parts' baseline, as high as they need above and
    // under it.
    let mut top = 0.0;
    for (index, (from, to)) in rows.iter().enumerate() {
        if index > 0 {
            top += WHAT_ROW_GAP;
        }
        let row = &placed[*from..*to];
        let above = row.iter().map(|part| part.baseline).fold(0.0, f32::max);
        let below = row
            .iter()
            .map(|part| part.height() - part.baseline)
            .fold(0.0, f32::max);
        for part in &mut placed[*from..*to] {
            part.top = top + above - part.baseline;
        }
        top += above + below;
    }
    (placed, top)
}

/// An entry of the list of alarms, laid out.
struct Entry {
    alarm: Alarm,
    what: Vec<Part>,
    what_height: f32,
    consequence: Vec<Text>,
    ways: Vec<(Way, Minor)>,
    ways_at: Vec<egui::Vec2>,
    ways_height: f32,
}

/// One way out, or the acknowledgement, of an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Act(Action),
    Acknowledge,
}

/// Where a row of buttons that wraps puts each of them (6 px apart both
/// ways), and its height.
fn ways_row(widths: &[f32], width: f32) -> (Vec<egui::Vec2>, f32) {
    let high = Minor::height();
    let mut at = Vec::new();
    let (mut x, mut y) = (0.0, 0.0);
    for wide in widths {
        if x > 0.0 && x + wide > width + 0.01 {
            x = 0.0;
            y += high + WAYS_GAP;
        }
        at.push(vec2(x, y));
        x += wide + WAYS_GAP;
    }
    let height = if widths.is_empty() { 0.0 } else { y + high };
    (at, height)
}

/// A warning's row, laid out.
struct Warning {
    said: Vec<Text>,
    /// The reason under it, and the versions under that: blocks of their
    /// own, each 2 px under what is above it.
    under: Vec<Vec<Text>>,
    install: Option<(DriverInstall, driver_install::Row)>,
}

impl Warning {
    /// How far the first baseline of what is said lies under the row's
    /// top, beside the button where it stands beside it.
    fn above(&self) -> f32 {
        let said = baseline_in(Face::Body, size::TEXT, line_height(size::TEXT));
        match &self.install {
            Some((_, row)) if !row.under => said.max(driver_install::baseline()),
            _ => said,
        }
    }

    fn said_height(&self) -> f32 {
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        let said = line_height(size::TEXT) * self.said.len() as f32;
        let under: f32 = self
            .under
            .iter()
            .map(|block| {
                #[expect(clippy::cast_precision_loss, reason = "a few lines")]
                let lines = block.len() as f32;
                WHY_TOP + line_height(size::SMALL) * lines
            })
            .sum();
        said + under
    }

    fn height(&self) -> f32 {
        let said_top = self.above() - baseline_in(Face::Body, size::TEXT, line_height(size::TEXT));
        let said = said_top + self.said_height();
        match &self.install {
            Some((install, row)) if row.under => said + DRIVING_ROW_GAP + install.height(),
            Some((install, _)) => {
                let button_top = self.above() - driver_install::baseline();
                said.max(button_top + install.height())
            }
            None => said,
        }
    }
}

/// Draws the list under the light at `light` while it stands, and follows
/// what closes it.
#[expect(
    clippy::too_many_lines,
    reason = "the sheet's parts in the document's order, which is the order Tab walks"
)]
pub(super) fn show(ui: &Ui, light: Rect, model: &Model, palette: &Palette, state: &mut State) {
    if !state.messages.open {
        return;
    }
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    // How many graphics pages the side bar lists, which a card's page is
    // named by.
    let graphics = model.info.as_ref().map_or(0, |info| info.graphics.len());
    let measure = ui.painter().clone();
    let screen = ui.ctx().content_rect();
    let width = WIDTH.min(screen.width() - 2.0 * MARGIN);
    let inner = width - 2.0 * (EDGE + PAD_SIDE);
    let connected = model.connected;
    let operate = may_operate(model);
    let busy = state.messages.busy;
    let alarms = listed(model, &state.messages.acknowledged);
    let waiting: Vec<u64> = alarms
        .iter()
        .filter(|alarm| unacknowledged(alarm))
        .map(|alarm| alarm.id)
        .collect();
    let text = line_height(size::TEXT);

    // The heading and "Alle quittieren" on one line, on their baseline.
    let heading = Text::new(
        &measure,
        &words.alarms_heading().to_uppercase(),
        Face::Semibold,
        size::TEXT,
        0.08 * size::TEXT,
        palette.ink_dim,
    );
    let all =
        (waiting.len() > 1).then(|| Minor::new(&measure, words.alarms_acknowledge_all(), palette));
    let heading_base = baseline_in(Face::Semibold, size::TEXT, text);
    let (top_above, top_below) = if all.is_some() {
        (
            heading_base.max(Minor::baseline()),
            (text - heading_base).max(Minor::height() - Minor::baseline()),
        )
    } else {
        (heading_base, text - heading_base)
    };
    let mut height = EDGE + PAD_TOP + top_above + top_below;

    // Without a connection: why the list is empty.
    let note = |said: &str| {
        wrapped(
            &measure,
            said,
            Face::Body,
            size::TEXT,
            palette.ink_faint,
            inner,
            0.0,
        )
    };
    let disconnected = (!connected).then(|| note(words.messages_disconnected()));
    let nothing = (connected && alarms.is_empty()).then(|| note(words.alarms_none()));
    let block = |lines: &[Text]| {
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        let lines = lines.len() as f32;
        lines * text
    };
    if let Some(lines) = disconnected.as_ref().or(nothing.as_ref()) {
        height += GAP + block(lines);
    }

    // The entries.
    let entries: Vec<Entry> = alarms
        .iter()
        .map(|alarm| {
            let over = !active(alarm);
            let mark_ink = ink_of(alarm, palette);
            let rank = words.alarm_rank(&alarm.priority, over);
            let title = words.alarm_title(
                &alarm.code,
                name_of(model, alarm.source.as_deref()).as_deref(),
            );
            let when = when_of(alarm, words);
            let (what, what_height) = what_row(
                &measure,
                &[
                    Said {
                        fixed: Some(size::TEXT),
                        ..Said::of(mark_of(alarm), Face::Body, size::TEXT, mark_ink)
                    },
                    Said {
                        spacing: 0.06 * size::CAPS,
                        ..Said::of(&rank, Face::Body, size::CAPS, palette.ink_dim)
                    },
                    Said::of(
                        &title,
                        Face::Body,
                        size::TEXT,
                        if over { palette.ink_dim } else { palette.ink },
                    ),
                    Said::of(&when, Face::Mono, size::SMALL, palette.ink_faint),
                ],
                inner,
            );
            let consequence = wrapped(
                &measure,
                &consequence_of(alarm, words),
                Face::Body,
                size::TEXT,
                palette.ink_dim,
                inner,
                0.0,
            );
            let mut ways: Vec<(Way, Minor)> = actions_of(alarm, model.info.as_ref())
                .into_iter()
                .map(|action| {
                    (
                        Way::Act(action),
                        Minor::new(&measure, &action_word(action, words, graphics), palette),
                    )
                })
                .collect();
            if unacknowledged(alarm) {
                ways.push((
                    Way::Acknowledge,
                    Minor::new(&measure, words.alarm_acknowledge(), palette),
                ));
            }
            let widths: Vec<f32> = ways.iter().map(|(_, minor)| minor.width()).collect();
            let (ways_at, ways_height) = ways_row(&widths, inner);
            Entry {
                alarm: alarm.clone(),
                what,
                what_height,
                consequence,
                ways,
                ways_at,
                ways_height,
            }
        })
        .collect();
    let entry_height = |entry: &Entry| {
        entry.what_height + PART_GAP + block(&entry.consequence) + PART_GAP + entry.ways_height
    };
    if connected && !entries.is_empty() {
        height += GAP
            + entries.iter().map(entry_height).sum::<f32>()
            + super::gaps(entries.len(), ENTRY_GAP);
    }

    // Why the buttons are locked, and a refusal.
    let locked =
        (connected && !operate && !waiting.is_empty()).then(|| note(words.alarms_locked()));
    let failed = (connected && state.messages.failed).then(|| {
        wrapped(
            &measure,
            words.alarms_acknowledge_failed(),
            Face::Body,
            size::TEXT,
            palette.bad,
            inner,
            0.0,
        )
    });
    for lines in [locked.as_ref(), failed.as_ref()].into_iter().flatten() {
        height += GAP + block(lines);
    }

    // What the service says is missing, with the driver's button.
    let warnings: Vec<Warning> = if connected {
        model.info.as_ref().map_or_else(Vec::new, |info| {
            let versions = info
                .driver
                .installed
                .as_deref()
                .zip(info.driver.minimum.as_deref())
                .map(|(installed, minimum)| words.driver_versions(installed, minimum));
            info.warnings
                .iter()
                .map(|code| {
                    let driving = driver_install::offered_for(code);
                    let install = driving.then(|| {
                        let natural = DriverInstall::natural_width(
                            &measure,
                            code,
                            Place::Header,
                            palette,
                            words,
                            &state.installing,
                        );
                        let row = driver_install::row(inner, DOT, DOT_GAP, SAID_LEAST, natural);
                        (
                            DriverInstall::new(
                                &measure,
                                code,
                                Place::Header,
                                row.column,
                                palette,
                                words,
                                &state.installing,
                            ),
                            row,
                        )
                    });
                    let said_width = install
                        .as_ref()
                        .map_or(inner - DOT - DOT_GAP, |(_, row)| row.said);
                    let mut blocks = Vec::new();
                    if let Some(why) = words.warning_why(code) {
                        blocks.push(why.to_owned());
                    }
                    if code == "driver_outdated"
                        && let Some(versions) = &versions
                    {
                        blocks.push(versions.clone());
                    }
                    Warning {
                        said: wrapped(
                            &measure,
                            &words.warning(code),
                            Face::Body,
                            size::TEXT,
                            palette.ink_dim,
                            said_width,
                            0.0,
                        ),
                        under: blocks
                            .iter()
                            .map(|said| {
                                wrapped(
                                    &measure,
                                    said,
                                    Face::Body,
                                    size::SMALL,
                                    palette.ink_faint,
                                    said_width,
                                    0.0,
                                )
                            })
                            .collect(),
                        install,
                    }
                })
                .collect()
        })
    } else {
        Vec::new()
    };
    if !warnings.is_empty() {
        height += GAP
            + warnings.iter().map(Warning::height).sum::<f32>()
            + super::gaps(warnings.len(), LINES_GAP);
    }

    // The way into the whole history.
    let more = Text::new(
        &measure,
        words.open_events(),
        Face::Body,
        size::TEXT,
        0.0,
        palette.ink_dim,
    );
    let more_size = vec2(
        more.width() + 2.0 * (MORE_PAD_X + EDGE),
        text + 2.0 * (MORE_PAD_Y + EDGE),
    );
    height += GAP + more_size.y + PAD_BOTTOM + EDGE;

    // Placed under the light, its end on the light's end, inside the window.
    let highest = HIGHEST.min(0.6 * screen.height());
    let shown = height.min(highest);
    let rect = placed(screen, light, vec2(width, shown), Align::End);
    let id = Id::NULL.with("messages");
    let mut sheet = layer(ui, "messages", Order::Foreground, rect);
    sheet.set_clip_rect(rect);
    state.focus.trap(&sheet, id);
    // The pointer finds the sheet and nothing under it.
    let ground = sheet.interact(rect, id.with("sheet"), Sense::click());
    // A dialog named `messages`; its ground says nothing.
    super::access::ground(&ground);
    super::access::Told::new(egui::Role::Dialog)
        .named(state.speech.messages())
        .layer(&sheet);
    let painter = sheet.painter().clone();
    shadow(&painter, rect, look::RADIUS, &palette.shadow_pop);
    painter.rect_filled(rect, radius(look::RADIUS), palette.bg_panel);
    painter.rect_stroke(
        rect,
        radius(look::RADIUS),
        Stroke::new(EDGE, palette.line),
        StrokeKind::Inside,
    );
    // What it lists scrolls inside its edge, its padding with it, where it
    // is taller than [`HIGHEST`] or 60 % of the window (`scroll.rs`).
    let view = rect.shrink(EDGE);
    let scroller = Scroller::kept(
        &sheet,
        id.with("scrolled"),
        view,
        height - 2.0 * EDGE,
        Axis::Down,
        &mut state.focus,
    );
    sheet.set_clip_rect(view);
    let painter = sheet.painter().clone();
    let left = rect.min.x + EDGE + PAD_SIDE;
    let right = rect.max.x - EDGE - PAD_SIDE;
    let mut y = rect.min.y + EDGE + PAD_TOP - scroller.offset();

    // The heading and "Alle quittieren".
    heading.paint_on_baseline(&painter, left, y + top_above);
    if let Some(all) = &all {
        let at = pos2(right - all.width(), y + top_above - Minor::baseline());
        if all.show(&sheet, id.with("all"), at, operate && !busy, palette, state) {
            state.messages.acknowledge(&waiting, &mut state.requests);
        }
    }
    y += top_above + top_below;

    let paint_block = |lines: &[Text], y: &mut f32| {
        for line in lines {
            line.paint_in_line(&painter, pos2(left, *y), text);
            *y += text;
        }
    };
    if let Some(lines) = disconnected.as_ref().or(nothing.as_ref()) {
        y += GAP;
        paint_block(lines, &mut y);
    }

    // The entries.
    let mut went = None;
    if connected && !entries.is_empty() {
        y += GAP;
        for (index, entry) in entries.iter().enumerate() {
            if index > 0 {
                y += ENTRY_GAP;
            }
            for part in &entry.what {
                let mut top = y + part.top;
                for line in &part.lines {
                    line.paint_in_line(
                        &painter,
                        pos2(left + part.left + part.inset, top),
                        part.line,
                    );
                    top += part.line;
                }
            }
            y += entry.what_height + PART_GAP;
            paint_block(&entry.consequence, &mut y);
            y += PART_GAP;
            for ((way, minor), at) in entry.ways.iter().zip(&entry.ways_at) {
                let enabled = match way {
                    Way::Act(Action::Reclaim) | Way::Acknowledge => operate && !busy,
                    Way::Act(_) => true,
                };
                let key = id.with(("way", entry.alarm.id, format!("{way:?}")));
                if minor.show(
                    &sheet,
                    key,
                    pos2(left + at.x, y + at.y),
                    enabled,
                    palette,
                    state,
                ) {
                    match way {
                        Way::Acknowledge => {
                            state
                                .messages
                                .acknowledge(&[entry.alarm.id], &mut state.requests);
                        }
                        Way::Act(Action::Reclaim) => {
                            if let Some(source) = &entry.alarm.source {
                                state.messages.reclaim(source, &mut state.requests);
                            }
                        }
                        Way::Act(Action::Control) => went = Some(Page::Control),
                        Way::Act(Action::Curves) => went = Some(Page::Curves),
                        Way::Act(Action::Processor) => went = Some(Page::Processor),
                        Way::Act(Action::Graphics(index)) => {
                            went = Some(Page::Graphics(*index));
                        }
                        Way::Act(Action::Drives) => went = Some(Page::Drives),
                    }
                }
            }
            y += entry.ways_height;
        }
    }
    for lines in [locked.as_ref(), failed.as_ref()].into_iter().flatten() {
        y += GAP;
        let above = y;
        paint_block(lines, &mut y);
        // That the acknowledgement failed is an alert.
        if failed
            .as_ref()
            .is_some_and(|failed| std::ptr::eq(failed, lines))
        {
            super::access::live(
                &sheet,
                Rect::from_min_max(pos2(left, above), pos2(rect.max.x, y)),
                super::access::Tone::Alert,
            );
        }
    }

    // The warnings.
    if !warnings.is_empty() {
        y += GAP;
        let said_line = line_height(size::TEXT);
        let small = line_height(size::SMALL);
        for (index, warning) in warnings.iter().enumerate() {
            if index > 0 {
                y += LINES_GAP;
            }
            let above = warning.above();
            let baseline = y + above;
            // The dot, its foot on the baseline and a pixel up.
            painter.circle_filled(
                pos2(left + DOT / 2.0, baseline - 1.0 - DOT / 2.0),
                DOT / 2.0,
                palette.warn,
            );
            let said_left = left + DOT + DOT_GAP;
            let mut top = baseline - baseline_in(Face::Body, size::TEXT, said_line);
            for line in &warning.said {
                line.paint_in_line(&painter, pos2(said_left, top), said_line);
                top += said_line;
            }
            for block in &warning.under {
                top += WHY_TOP;
                for line in block {
                    line.paint_in_line(&painter, pos2(said_left, top), small);
                    top += small;
                }
            }
            if let Some((install, row)) = &warning.install {
                let at = if row.under {
                    pos2(right - row.column, top + DRIVING_ROW_GAP)
                } else {
                    pos2(right - row.column, baseline - driver_install::baseline())
                };
                let _ = install.show(
                    &sheet,
                    id.with(("install", index)),
                    at,
                    row.column,
                    Place::Header,
                    palette,
                    state,
                );
            }
            y += warning.height();
        }
    }

    // "Ereignisverlauf öffnen".
    y += GAP;
    let more_rect = Rect::from_min_size(pos2(left, y), more_size);
    let response = sheet
        .interact(more_rect, id.with("more"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    super::access::Told::of_content(egui::Role::Button).on(&sheet, &response);

    state
        .focus
        .stop(&sheet, &response, Ring::around(more_rect, look::RADIUS));
    let hot = response.hovered();
    let boxed = snapped(&sheet, more_rect);
    painter.rect_filled(
        boxed,
        radius(look::RADIUS),
        if hot {
            palette.bg_row_hot
        } else {
            palette.bg_row
        },
    );
    painter.rect_stroke(
        boxed,
        radius(look::RADIUS),
        Stroke::new(EDGE, palette.line),
        StrokeKind::Inside,
    );
    Text::new(
        &painter,
        words.open_events(),
        Face::Body,
        size::TEXT,
        0.0,
        if hot { palette.ink } else { palette.ink_dim },
    )
    .paint_in_line(
        &painter,
        pos2(
            more_rect.min.x + EDGE + MORE_PAD_X,
            more_rect.min.y + EDGE + MORE_PAD_Y,
        ),
        text,
    );
    if activated(&sheet, &response, false) {
        went = Some(Page::Events);
    }
    let _ = scroller.end(&sheet, palette, &mut state.focus);

    // A page closes the list behind it.
    if let Some(page) = went {
        state.messages.open = false;
        if state.go(page) {
            state.focus.land(ui, Landing::Title);
        }
        return;
    }
    // Escape, and a press beside the sheet and the light, close it; the
    // keyboard goes back to the light (`Focus::trap`).
    let beside = ui.input(|input| {
        input.pointer.primary_pressed()
            && input
                .pointer
                .interact_pos()
                .is_some_and(|at| !rect.contains(at) && !light.contains(at))
    });
    if state.focus.escaped() || beside {
        state.messages.open = false;
    }
}

#[cfg(test)]
mod tests {
    //! The alarm list under the light and the warnings under the alarms, as
    //! far as the list's
    //! logic goes: what it lists, how each entry is marked and dated, what
    //! a press asks of the service and what the answer leaves.

    use hwcockpit_ipc::{ControlInfo, Layout, SystemStatus};
    use serde_json::json;

    use super::*;
    use crate::alarms::tests::an_alarm;
    use crate::bridge::{Connection, Failure, FailureCode};
    use crate::shell::light::{Tone, light_of};
    use crate::words::Speech;

    fn status(alarms: Vec<Alarm>) -> SystemStatus {
        let mut status: SystemStatus = serde_json::from_value(serde_json::json!({
            "regulating": true, "emergency": false, "emergency_state": "armed",
            "uptime_s": 1, "cycles": 1,
        }))
        .expect("a status");
        status.alarms = alarms;
        status
    }

    fn alarmed(alarms: Vec<Alarm>, rights: Vec<Right>) -> Model {
        Model {
            connected: true,
            connection: Some(Connection {
                connected: true,
                rights,
                ..Connection::default()
            }),
            status: Some(status(alarms)),
            layout: Some(Layout {
                layout: 1,
                sensors: vec![],
                controls: vec![ControlInfo {
                    id: "lpc/nct6798d/pwm/0".to_owned(),
                    name: "Fan 1".to_owned(),
                    min_duty: 20.0,
                    supports_zero: true,
                    stopping_needs_release: false,
                    no_firmware_automatic: false,
                    writable: true,
                    trust: None,
                    writing: None,
                    tachometer: None,
                }],
            }),
            ..Model::default()
        }
    }

    #[test]
    fn lists_each_alarm_with_its_priority_by_shape_and_what_it_is_about() {
        let mut pump = an_alarm(1, "pump_stopped", "high", "active_unacknowledged", 3);
        pump.source = Some("lpc/nct6798d/pwm/0".to_owned());
        let model = alarmed(
            vec![
                an_alarm(3, "emergency", "high", "cleared_unacknowledged", 1),
                an_alarm(2, "foreign_writer", "medium", "active_unacknowledged", 2),
                pump,
            ],
            vec![Right::Read, Right::Operate],
        );
        let alarms = listed(&model, &BTreeSet::new());
        let marks: Vec<&str> = alarms.iter().map(mark_of).collect();
        assert_eq!(marks, ["●", "○", "✓"]);
        let speech = Speech::default();
        assert_eq!(speech.alarm_rank("high", false), "HOCH");
        // Named by the output's name in the layout, not by its identifier.
        let first = alarms.first().expect("an entry");
        assert_eq!(
            name_of(&model, first.source.as_deref()).as_deref(),
            Some("Fan 1")
        );
        assert_eq!(name_of(&model, Some("cpu/0")).as_deref(), Some("cpu/0"));
        assert_eq!(name_of(&model, None), None);
    }

    #[test]
    fn dates_an_entry_by_when_it_was_raised_acknowledged_or_cleared() {
        let speech = Speech::default();
        let raised = an_alarm(1, "fan_stopped", "high", "active_unacknowledged", 0);
        assert!(when_of(&raised, &*speech).starts_with("seit "));
        let seen = an_alarm(1, "fan_stopped", "high", "active_acknowledged", 0);
        assert!(when_of(&seen, &*speech).ends_with(", quittiert"));
        let mut over = an_alarm(1, "fan_stopped", "high", "cleared_unacknowledged", 0);
        over.cleared = Some(60_000);
        assert_eq!(
            when_of(&over, &*speech),
            speech.alarm_cleared(&speech.moment(60_000))
        );
    }

    /// The numbers it showed, never the protocol's `all`; shown as
    /// acknowledged at once, before the next status says so.
    #[test]
    fn acknowledges_one_and_every_shown_one_by_number() {
        let model = alarmed(
            vec![
                an_alarm(4, "pump_stopped", "high", "active_unacknowledged", 0),
                an_alarm(7, "sensor_failed", "high", "active_unacknowledged", 0),
            ],
            vec![Right::Read, Right::Operate],
        );
        assert!(may_operate(&model));
        let mut messages = Messages::default();
        let mut requests = Requests::default();
        messages.acknowledge(&[4, 7], &mut requests);
        let asked = requests.take();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].method, "alarms.acknowledge");
        assert_eq!(asked[0].params, json!({ "alarms": [4, 7], "all": false }));
        assert!(messages.busy);
        messages.answered(
            Reply::AlarmsAcknowledged,
            &Ok(json!({ "acknowledged": [4, 7] })),
        );
        assert!(!messages.busy && !messages.failed);
        let light = light_of(&model, messages.acknowledged(), &*Speech::default());
        assert_eq!(
            (light.word.as_str(), light.tone),
            ("2 Alarme offen", Tone::Warn)
        );
    }

    #[test]
    fn is_locked_without_the_right_to_operate_and_a_refusal_is_said() {
        let model = alarmed(
            vec![an_alarm(
                1,
                "pump_stopped",
                "high",
                "active_unacknowledged",
                0,
            )],
            vec![Right::Read],
        );
        assert!(!may_operate(&model));
        let mut messages = Messages::default();
        let mut requests = Requests::default();
        messages.acknowledge(&[1], &mut requests);
        messages.answered(
            Reply::AlarmsAcknowledged,
            &Err(Failure::of(FailureCode::Unreachable)),
        );
        assert!(messages.failed);
        assert!(messages.acknowledged().is_empty());
    }

    #[test]
    fn takes_an_output_back_from_a_foreign_writer() {
        let mut messages = Messages::default();
        let mut requests = Requests::default();
        messages.reclaim("mock/control/1", &mut requests);
        let asked = requests.take();
        assert_eq!(asked[0].method, "controls.reclaim");
        assert_eq!(asked[0].params, json!({ "controls": ["mock/control/1"] }));
        assert_eq!(asked[0].reply, Reply::AlarmReclaimed);
        assert!(Messages::asks(Reply::AlarmReclaimed));
        assert!(!Messages::asks(Reply::Reclaimed));
    }

    #[test]
    fn shows_no_alarm_from_before_a_break_in_the_connection() {
        let mut model = alarmed(
            vec![an_alarm(
                1,
                "pump_stopped",
                "high",
                "active_unacknowledged",
                0,
            )],
            vec![Right::Read, Right::Operate],
        );
        model.connected = false;
        assert_eq!(listed(&model, &BTreeSet::new()), Vec::<Alarm>::new());
        assert!(!may_operate(&model));
    }

    /// The buttons of an entry wrap where the sheet has no room for them.
    #[test]
    fn ways_out_wrap_where_the_sheet_ends() {
        let (at, height) = ways_row(&[100.0, 100.0, 100.0], 250.0);
        assert_eq!(at, [vec2(0.0, 0.0), vec2(106.0, 0.0), vec2(0.0, 30.0)]);
        assert!((height - (2.0 * Minor::height() + WAYS_GAP)).abs() < 0.01);
        assert_eq!(ways_row(&[], 250.0).1, 0.0);
    }
}
