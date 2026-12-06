// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The machine's drives (F-034, ADR-0033), in the
//! form of `docs/04-design/page-layout.md`.
//!
//! **One card per drive, and the card is a control desk.** Its head names
//! the drive: how it is attached in the accent, its size in binary units -
//! as the overview's card says it -, its number as Windows calls it, that
//! it can be unplugged, what to make of its health with the reason behind
//! the badge, and at the far end the firmware revision and the serial
//! number; under that, how old the card's numbers are, or that a hard disk
//! sleeps and since when (ADR-0166). Under the head the counters the drive
//! keeps, as the row of readings every card answers at the same height
//! (`components/reading.rs`); under those, on the left the drive's wear over
//! its life (`health.rs`, `spare.rs`, `moved.rs`) and on the right every row
//! the drive keeps (`table.rs`), and under the table what is now - how full
//! the drive is (`space.rs`), how warm (`temperature.rs`) and how busy
//! (`activity.rs`, ADR-0216) - and how it is divided (`partitions.rs`,
//! ADR-0042). In one column - a page narrower than 1000 px, or a drive with
//! no table - what is now comes first, under the counters. A drive with no
//! medium says "kein Medium" in place of everything under its head. The
//! reckoning is `reckoning.rs`.
//!
//! **Asked for, not handed.** The health tables are no part of a frame: the
//! drives are asked for when the page opens and once a minute while it is
//! drawn, on the clock the overview's card reads as well
//! (`Inventory::drives`). Where nobody answers, what the last answer said
//! stays on screen and dims: an empty list would claim this machine has no
//! drives.
//!
//! Everything here is read; nothing on this page writes - at a drive there
//! is nothing to set (ADR-0033).
//!
//! **Not built yet:** the cards' names as landmarks and the arcs' list for a
//! screen reader (the charts' summaries are told, `charts/chart.rs`); the
//! colours of a window in forced colours; and the head's badges and its
//! remark wrapping onto a second line in a card too narrow for them.
//!
//! Measured at 1240 by 760 and 1700 by 900 on
//! 2026-10-31: the cards 12 px apart under the title, a head of 58.88 px
//! with its second row, the counters 88.48 with a hairline under them, the
//! columns padded 14 and 16 apart one under the other; side by side the
//! left one 340 px, the right one 22 off it behind its rule.

// The activity's rates, the reckoning, the bar and the label of a block,
// and the drive's colour are the overview's drive card's as well
// (`pages/overview/drives/column.rs`).
pub(crate) mod activity;
mod health;
mod moved;
mod partitions;
pub(crate) mod reckoning;
pub(crate) mod rows;
mod space;
mod spare;
mod table;
pub(crate) mod temperature;

use egui::{Id, Painter, Rect, Ui, pos2, vec2};
use hwcockpit_ipc::DriveInfo;

use self::reckoning::{Partitions, Seen, partitions_of, seen_of};
use crate::components::hint;
use crate::components::panel;
use crate::components::reading::{self, Reading};
use crate::components::tag::Tag;
use crate::look::{self, Palette, SPACE, size};
use crate::model::Model;
use crate::pages::overview::drives::tone;
use crate::pages::overview::figures::Lookup;
use crate::pages::overview::head::{self, Head, Inline};
use crate::polled::Turn;
use crate::shell::State;
use crate::shell::route::Page;
use crate::shell::snapped;
use crate::shell::text::{Face, Text, baseline_in, line_height};
use crate::space::{Space, space_of};
use crate::words::Words;

/// From this width of the page a card with a table has its two columns.
const SPLIT_FROM: f32 = 1000.0;

/// The left column beside the right one (340 px at most), and the gap
/// and the right one's padding beside its rule (22 px each).
const WEAR_WIDE: f32 = 340.0;
const SPLIT_GAP: f32 = 22.0;

/// The columns' padding (14 px) and the gap between them one
/// under the other, and between the right column's parts (16 px).
const TWO_PAD: f32 = SPACE[6];
const TWO_GAP: f32 = SPACE[7];

/// The counters' least width; they share what is left.
const HERO_LEAST: f32 = 150.0;

/// From this width of what is now, the ring and the temperature stand side
/// by side, two fifths to three,
/// 16 px apart; one over the other otherwise, 14 px apart.
const PAIR_FROM: f32 = 480.0;
const PAIR_GAP: f32 = SPACE[7];
const STACK_GAP: f32 = SPACE[6];

/// What a card draws, besides its head: which of its parts are there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the six conditions the card is drawn by, each one by itself"
)]
struct Plan {
    /// No medium in it: "kein Medium" in place of everything under the head.
    empty: bool,
    /// The row of counters under the head.
    heroes: bool,
    /// Two columns: the drive answered and keeps rows of its own.
    split: bool,
    /// The row of what is now: how full, how warm, how busy.
    timed: bool,
    /// The partitions' block.
    parted: bool,
    /// The ring and the temperature, both.
    both: bool,
}

impl Plan {
    fn of(
        drive: &DriveInfo,
        seen: &Seen,
        space: Option<&Space>,
        parts: Option<&Partitions>,
    ) -> Self {
        Self {
            empty: drive.medium == Some(false),
            heroes: !seen.counts.is_empty(),
            split: drive.why.is_none() && !drive.attributes.is_empty(),
            timed: space.is_some() || seen.has || seen.activity.is_some(),
            parted: parts.is_some(),
            both: space.is_some() && seen.has,
        }
    }
}

/// One drive, worked out once a frame: what its card says, how full it is,
/// how it is divided.
struct Card<'a> {
    drive: &'a DriveInfo,
    seen: Seen,
    space: Option<Space>,
    parts: Option<Partitions>,
}

/// Draws the page in its column, from its top - under the title the frame
/// drew; says how tall it came out. Reads the drives, which keeps their
/// clock running while the page is drawn.
pub(crate) fn show(ui: &Ui, column: Rect, model: &Model, state: &mut State) -> f32 {
    let base = state.palette();
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let heading = (size::GAUGE * 1.25 * 64.0).floor() / 64.0;
    let top = column.min.y + heading + look::GAP;
    let turn = Turn {
        now: state.now,
        connected: model.connected,
        renewed: model.layout.as_ref().map(|layout| layout.layout),
        hidden: state.hidden,
    };
    let found = state.inventory.drives(turn, &mut state.requests).to_vec();
    if found.is_empty() {
        let said = absence(state.inventory.drives_answered(), model.connected, words);
        return heading + look::GAP + panel::sentence(ui, column, top, said, &base);
    }
    // Without a connection what is on screen is what the service said last,
    // and the whole page dims.
    let palette = if model.connected {
        base
    } else {
        Palette {
            ink: base.ink_dim,
            ..base
        }
    };
    let look = Lookup::of(model);
    // Each drive's temperature and activity drawn over the span chosen at
    // the label over the cards (ADR-0293); their figures keep the hour.
    let kept = crate::charts::spans::kept_of(model);
    let span = state
        .spans
        .shown(crate::charts::spans::key::STORAGE_SMALL, kept);
    let hour = |id: &str| model.record.readings(id).spanned(span);
    let now = model.clock.now_ms();
    // The service's clock, which stamps `read_at` as well, and this
    // machine's only before the first frame.
    let at = model.last_frame_at.unwrap_or(now);
    let page = column.width();
    let mut y = top;
    if !found.is_empty() {
        y += crate::components::span_label::small_row(
            ui,
            Id::NULL.with("drives-small"),
            crate::charts::spans::key::STORAGE_SMALL,
            column.min.x,
            page,
            0.0,
            y - look::GAP,
            kept,
            &palette,
            state,
            words,
        ) - look::GAP
            + SPACE[2];
    }
    for (index, drive) in found.iter().enumerate() {
        if index > 0 {
            y += look::GAP;
        }
        let card = Card {
            drive,
            seen: seen_of(drive, &look, &hour, words),
            space: space_of(drive, &palette, words),
            parts: partitions_of(drive, words),
        };
        let place = Rect::from_min_size(pos2(column.min.x, y), vec2(page, 0.0));
        y += card_of(
            ui,
            Id::NULL.with(("drive", &drive.prefix)),
            place,
            &card,
            (now, at),
            &palette,
            words,
            state,
        );
    }
    heading + look::GAP + (y - top)
}

/// Why there is no drive to show, said first: nothing heard yet, nobody to
/// hear, or a service that reports none.
fn absence(answered: bool, connected: bool, words: &dyn Words) -> &'static str {
    if !answered {
        words.loading()
    } else if !connected {
        words.no_layout_offline()
    } else {
        words.drives_none()
    }
}

/// One drive's card, its frame included; says how tall it came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the card's place, what it draws, its two moments and the frame's state"
)]
fn card_of(
    ui: &Ui,
    id: Id,
    place: Rect,
    card: &Card<'_>,
    (now, at): (u64, u64),
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let ground = panel::ground(ui);
    let inner = Rect::from_min_size(place.min + vec2(1.0, 1.0), vec2(place.width() - 2.0, 0.0));
    let plan = Plan::of(
        card.drive,
        &card.seen,
        card.space.as_ref(),
        card.parts.as_ref(),
    );
    let mut y = inner.min.y;
    y += card_head(ui, id.with("head"), inner, card, at, palette, words, state);
    if plan.empty {
        // "kein Medium" in the body's inset and the dim ink, its dotted line
        // under it.
        let text = Text::new(
            ui.painter(),
            words.drive_no_medium(),
            Face::Body,
            size::BODY,
            0.0,
            palette.ink_dim,
        );
        let line = line_height(size::BODY);
        hint::show(
            ui,
            id.with("empty"),
            &text,
            inner.min.x + TWO_PAD,
            y + TWO_PAD + text.baseline_in(line),
            line,
            Some(words.drive_no_medium_why()),
            palette,
            state,
        );
        y += TWO_PAD + line + 1.0 + TWO_PAD;
    } else {
        if plan.heroes {
            y += heroes(
                ui,
                id.with("heroes"),
                inner,
                y,
                &card.seen,
                now,
                palette,
                words,
                state,
            );
        }
        y += columns(
            ui,
            id,
            inner,
            y,
            place.width(),
            card,
            plan,
            now,
            palette,
            words,
            state,
        );
    }
    let height = y + 1.0 - place.min.y;
    let whole = Rect::from_min_size(place.min, vec2(place.width(), height));
    panel::frame(ui, ground, whole, palette);
    // The card, a region named by the drive's heading, what is drawn in it
    // under it - in sight or scrolled out of it.
    crate::shell::access::Told::new(egui::Role::Region)
        .named(&card.drive.model)
        .container()
        .keeps_texts()
        .at(ui, id.with("card"), whole);
    height
}

/// The badges beside a drive's name, and the sentence behind each: how it
/// is attached in the accent, its size, its number, whether it can be
/// unplugged, and the verdict in its colour.
fn tags_of<'a>(
    painter: &Painter,
    card: &'a Card<'_>,
    palette: &Palette,
    words: &dyn Words,
) -> Vec<(Tag, Option<&'a str>)> {
    let drive = card.drive;
    let mut tags = vec![(
        Tag::new(
            painter,
            words.drive_bus(&drive.bus),
            palette.accent,
            palette.line,
        ),
        None,
    )];
    if let Some(bytes) = drive.bytes {
        #[expect(clippy::cast_precision_loss, reason = "a drive's bytes")]
        let bytes = bytes as f64;
        tags.push((
            Tag::plain(painter, &words.data_like(bytes, bytes), palette),
            None,
        ));
    }
    tags.push((
        Tag::plain(painter, &words.drive_physical(drive.number), palette),
        None,
    ));
    if drive.removable {
        tags.push((Tag::plain(painter, words.drive_removable(), palette), None));
    }
    if let Some(verdict) = card.seen.judged {
        let colour = tone(verdict, palette);
        tags.push((
            Tag::new(
                painter,
                &words.drive_verdict(verdict.code()),
                colour,
                colour,
            ),
            card.seen.judged_why.as_deref(),
        ));
    }
    tags
}

/// The quiet remark at the far end of the head: the
/// firmware revision with its word, the dot, the serial number - each only
/// where the drive names it, the revision and the number in the mono face.
struct Ident {
    firmware: Option<(Text, Text)>,
    serial: Option<Text>,
    blank: f32,
    dot: Text,
}

/// The remark's line, and the pixel each code in the mono face reaches
/// under it, under which its dotted line stands.
fn ident_line() -> f32 {
    line_height(size::SMALL) + 1.0
}

impl Ident {
    fn of(
        painter: &Painter,
        drive: &DriveInfo,
        palette: &Palette,
        words: &dyn Words,
    ) -> Option<Self> {
        let small =
            |text: &str, face| Text::new(painter, text, face, size::SMALL, 0.0, palette.ink_faint);
        let firmware = drive
            .firmware
            .as_deref()
            .filter(|firmware| !firmware.is_empty())
            .map(|firmware| {
                (
                    small(words.drive_firmware(), Face::Body),
                    small(firmware, Face::Mono),
                )
            });
        let serial = drive
            .serial
            .as_deref()
            .filter(|serial| !serial.is_empty())
            .map(|serial| small(serial, Face::Mono));
        (firmware.is_some() || serial.is_some()).then(|| Self {
            firmware,
            serial,
            blank: small("a a", Face::Body).width() - 2.0 * small("a", Face::Body).width(),
            dot: small("·", Face::Body),
        })
    }

    fn width(&self) -> f32 {
        let firmware = self
            .firmware
            .as_ref()
            .map_or(0.0, |(word, code)| word.width() + self.blank + code.width());
        let serial = self.serial.as_ref().map_or(0.0, Text::width);
        let between = if self.firmware.is_some() && self.serial.is_some() {
            self.blank + self.dot.width() + self.blank
        } else {
            0.0
        };
        firmware + between + serial
    }

    fn inline(&self) -> Inline {
        let above = baseline_in(Face::Body, size::SMALL, line_height(size::SMALL));
        Inline {
            width: self.width(),
            above,
            below: ident_line() + 1.0 - above,
        }
    }

    /// Draws it with its top left at `at`, each part with its sentence.
    fn show(
        &self,
        ui: &Ui,
        id: Id,
        at: egui::Pos2,
        palette: &Palette,
        words: &dyn Words,
        state: &mut State,
    ) {
        let painter = ui.painter();
        let baseline = at.y + baseline_in(Face::Body, size::SMALL, line_height(size::SMALL));
        let mut x = at.x;
        if let Some((word, code)) = &self.firmware {
            word.paint_on_baseline(painter, x, baseline);
            code.paint_on_baseline(painter, x + word.width() + self.blank, baseline);
            let wide = word.width() + self.blank + code.width();
            hint::around(
                ui,
                id.with("firmware"),
                Rect::from_min_size(pos2(x, at.y), vec2(wide, ident_line())),
                Some(words.drive_firmware_why()),
                palette,
                state,
            );
            x += wide;
            if self.serial.is_some() {
                x += self.blank;
                self.dot.paint_on_baseline(painter, x, baseline);
                x += self.dot.width() + self.blank;
            }
        }
        if let Some(serial) = &self.serial {
            serial.paint_on_baseline(painter, x, baseline);
            hint::around(
                ui,
                id.with("serial"),
                Rect::from_min_size(pos2(x, at.y), vec2(serial.width(), ident_line())),
                Some(words.drive_serial()),
                palette,
                state,
            );
        }
    }
}

/// The second row of the head: how old the card's numbers are, or that a
/// hard disk sleeps and since when in front of it, with the sentence that
/// fits (`DRIVE_READ_AT_WHY`, `drive_asleep_why`).
fn under_of(drive: &DriveInfo, at: u64, words: &dyn Words) -> Option<(String, &'static str)> {
    match (drive.read_at, drive.asleep_since) {
        (Some(read), None) => Some((words.drive_read_at(read, at), words.drive_read_at_why())),
        (Some(read), Some(since)) => Some((
            format!(
                "{} · {}",
                words.drive_asleep(since, at),
                words.drive_read_at(read, at)
            ),
            words.drive_asleep_why(),
        )),
        (None, Some(since)) => Some((words.drive_asleep(since, at), words.drive_asleep_why())),
        (None, None) => None,
    }
}

/// The card's head. Says how tall it came out, its border
/// included.
#[expect(
    clippy::too_many_arguments,
    reason = "the head's place, what it draws and the frame's state"
)]
fn card_head(
    ui: &Ui,
    id: Id,
    inner: Rect,
    card: &Card<'_>,
    at: u64,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter().clone();
    let tags = tags_of(&painter, card, palette, words);
    let ident = Ident::of(&painter, card.drive, palette, words);
    let under = under_of(card.drive, at, words);
    let placed = head::show(
        ui,
        id,
        inner,
        &Head {
            name: &card.drive.model,
            // A drive's own card, one without a medium as well: the side
            // bar's glyph of its page.
            glyph: Some(Page::Drives.glyph()),
            badges: tags
                .iter()
                .map(|(tag, _)| Inline::of(tag.width(), tag.height(), tag.baseline()))
                .collect(),
            actions: ident.iter().map(Ident::inline).collect(),
            under: under.as_ref().map(|(said, _)| said.as_str()),
            under_why: under.as_ref().map(|(_, why)| *why),
            // The card's heading.
            heading: Some(2),
            ..Head::default()
        },
        palette,
        state,
    );
    for (index, ((tag, says), at)) in tags.iter().zip(&placed.badges).enumerate() {
        tag.show(ui, id.with(("tag", index)), *at, *says, palette, state);
    }
    if let (Some(ident), Some(at)) = (&ident, placed.actions.first()) {
        ident.show(ui, id.with("ident"), *at, palette, words, state);
    }
    placed.height
}

/// How many counters of a row stand abreast and how wide each is: as many
/// of at least 150 px as fit, a pixel apart, sharing the width.
fn hero_tracks(width: f32, count: usize) -> (usize, f32) {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a handful of tracks"
    )]
    let fit = (((width + 1.0) / (HERO_LEAST + 1.0)).floor() as usize).max(1);
    let abreast = fit.min(count.max(1));
    #[expect(clippy::cast_precision_loss, reason = "a handful of tracks")]
    let wide = (width - (abreast as f32 - 1.0)) / abreast as f32;
    (abreast, wide)
}

/// The counters under the head, as many abreast as fit, one
/// pixel apart over `line_soft` with a line of it under them. Says how
/// tall they came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the row's place, what it draws and the frame's state"
)]
fn heroes(
    ui: &Ui,
    id: Id,
    inner: Rect,
    top: f32,
    seen: &Seen,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter().clone();
    let blocks: Vec<Reading<'_>> = seen
        .counts
        .iter()
        .map(|fact| Reading {
            label: &fact.name,
            says: fact.why,
            value: Some(fact.value.clone()),
            unit: fact.unit.clone(),
            note: fact.sub.clone(),
            tone: fact.good.then_some(palette.good),
            ..Reading::default()
        })
        .collect();
    let (abreast, wide) = hero_tracks(inner.width(), blocks.len());
    let rows: Vec<f32> = blocks
        .chunks(abreast)
        .map(|row| {
            row.iter()
                .map(|block| reading::height(&painter, wide, block, now, palette, words))
                .fold(0.0, f32::max)
        })
        .collect();
    #[expect(clippy::cast_precision_loss, reason = "a row or two")]
    let total = rows.iter().sum::<f32>() + (rows.len() as f32 - 1.0).max(0.0) + 1.0;
    painter.rect_filled(
        snapped(
            ui,
            Rect::from_min_size(pos2(inner.min.x, top), vec2(inner.width(), total)),
        ),
        0.0,
        palette.line_soft,
    );
    let mut row_top = top;
    for (row, (chunk, tall)) in blocks.chunks(abreast).zip(&rows).enumerate() {
        for (column, block) in chunk.iter().enumerate() {
            #[expect(clippy::cast_precision_loss, reason = "a handful of tracks")]
            let x = inner.min.x + column as f32 * (wide + 1.0);
            reading::show(
                ui,
                id.with(("reading", row * abreast + column)),
                Rect::from_min_size(pos2(x, row_top), vec2(wide, *tall)),
                block,
                now,
                palette,
                words,
                state,
            );
        }
        row_top += tall + 1.0;
    }
    total
}

/// The two columns, padded 14: one under the other, 16 apart, in this
/// order - what is now, the wear, the table, the
/// partitions -; from 1000 px of the page and with a table, the wear on the
/// left 340 px wide, and on the right the table, what is now under it and
/// the partitions under that, each behind the column's rule and 22 off it,
/// a hairline over the two under the table. Says how tall they came out,
/// their padding included.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the columns' place, what they draw and the frame's state, in both forms"
)]
fn columns(
    ui: &Ui,
    id: Id,
    inner: Rect,
    top: f32,
    page: f32,
    card: &Card<'_>,
    plan: Plan,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let left = inner.min.x + TWO_PAD;
    let width = inner.width() - 2.0 * TWO_PAD;
    let two_top = top + TWO_PAD;
    let seen = &card.seen;
    let tall = if plan.split && page >= SPLIT_FROM {
        let wear_wide = WEAR_WIDE.min(width);
        let wear = wear(
            ui,
            id.with("wear"),
            left,
            two_top,
            wear_wide,
            card,
            now,
            palette,
            words,
            state,
        );
        let rule_x = left + wear_wide + SPLIT_GAP;
        let right = rule_x + 1.0 + SPLIT_GAP;
        let right_wide = (left + width - right).max(0.0);
        let painter = ui.painter().clone();
        let line = |x: f32, top: f32, wide: f32, high: f32| {
            painter.rect_filled(
                snapped(ui, Rect::from_min_size(pos2(x, top), vec2(wide, high))),
                0.0,
                palette.line_soft,
            );
        };
        let mut y = two_top;
        // The table, behind the column's rule; its foot over the hairline of
        // what stands under it.
        let sheet = table::show(
            ui,
            id.with("sheet"),
            right,
            y,
            right_wide,
            &card.drive.attributes,
            seen.names.as_deref(),
            palette,
            words,
            state,
        ) + if plan.timed || plan.parted {
            TWO_GAP
        } else {
            0.0
        };
        line(rule_x, y, 1.0, sheet);
        y += sheet;
        if plan.timed {
            let content = now_row(
                ui,
                id.with("now"),
                right,
                y + 1.0 + TWO_GAP,
                right_wide,
                card,
                now,
                palette,
                words,
                state,
            );
            let high = 1.0 + TWO_GAP + content + if plan.parted { TWO_GAP } else { 0.0 };
            line(rule_x, y, right_wide + SPLIT_GAP + 1.0, 1.0);
            line(rule_x, y, 1.0, high);
            y += high;
        }
        if let Some(parts) = &card.parts {
            let content = partitions::show(
                ui,
                id.with("division"),
                right,
                y + 1.0 + TWO_GAP,
                right_wide,
                parts,
                palette,
                words,
                state,
            );
            let high = 1.0 + TWO_GAP + content;
            line(rule_x, y, right_wide + SPLIT_GAP + 1.0, 1.0);
            line(rule_x, y, 1.0, high);
            y += high;
        }
        wear.max(y - two_top)
    } else {
        let mut y = two_top;
        let mut first = true;
        let mut gap = |y: &mut f32| {
            if !first {
                *y += TWO_GAP;
            }
            first = false;
        };
        if plan.timed {
            gap(&mut y);
            y += now_row(
                ui,
                id.with("now"),
                left,
                y,
                width,
                card,
                now,
                palette,
                words,
                state,
            );
        }
        gap(&mut y);
        y += wear(
            ui,
            id.with("wear"),
            left,
            y,
            width,
            card,
            now,
            palette,
            words,
            state,
        );
        if plan.split {
            gap(&mut y);
            y += table::show(
                ui,
                id.with("sheet"),
                left,
                y,
                width,
                &card.drive.attributes,
                seen.names.as_deref(),
                palette,
                words,
                state,
            );
        }
        if let Some(parts) = &card.parts {
            gap(&mut y);
            y += partitions::show(
                ui,
                id.with("division"),
                left,
                y,
                width,
                parts,
                palette,
                words,
                state,
            );
        }
        y - two_top
    };
    TWO_PAD + tall + TWO_PAD
}

/// The drive's wear over its life: what it has used of its rated
/// life or why that is not said, its spare blocks, what it has moved -
/// 14 px apart. Says how tall it came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the column's place, what it draws and the frame's state"
)]
fn wear(
    ui: &Ui,
    id: Id,
    x: f32,
    top: f32,
    width: f32,
    card: &Card<'_>,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let seen = &card.seen;
    let mut y = top
        + health::show(
            ui,
            x,
            top,
            width,
            card.drive.why.as_deref(),
            seen.used,
            seen.used_source.as_deref(),
            seen.forecast,
            palette,
            words,
        );
    if let Some(spare) = seen.spare {
        y += health::WEAR_GAP;
        y += spare::show(
            ui,
            id.with("spare"),
            x,
            y,
            width,
            (spare, seen.spare_limit, &seen.spare_why),
            now,
            palette,
            words,
            state,
        );
    }
    if let Some(moved) = &seen.moved {
        y += health::WEAR_GAP;
        y += moved::show(
            ui,
            id.with("moved"),
            x,
            y,
            width,
            moved,
            now,
            palette,
            words,
            state,
        );
    }
    y - top
}

/// What is now: how full the drive is and how warm, side by side
/// where the row is wide enough for both and the ring first over the
/// temperature where it is not, and what it is doing across the row under
/// them. Says how tall it came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the row's place, what it draws and the frame's state"
)]
fn now_row(
    ui: &Ui,
    id: Id,
    x: f32,
    top: f32,
    width: f32,
    card: &Card<'_>,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let seen = &card.seen;
    let mut y = top;
    let beside = card.space.is_some() && seen.has && width >= PAIR_FROM;
    if beside {
        let ring_wide = (width - PAIR_GAP) * 2.0 / 5.0;
        let warm_wide = (width - PAIR_GAP) * 3.0 / 5.0;
        let ring = card.space.as_ref().map_or(0.0, |space| {
            space::show(ui, x, y, ring_wide, space, palette, words)
        });
        let warm = temperature::show(
            ui,
            id.with("temperature"),
            x + ring_wide + PAIR_GAP,
            y,
            warm_wide,
            seen,
            now,
            palette,
            words,
            state,
        );
        y += ring.max(warm);
    } else {
        if let Some(space) = &card.space {
            y += space::show(ui, x, y, width, space, palette, words);
        }
        if seen.has {
            if card.space.is_some() {
                y += STACK_GAP;
            }
            y += temperature::show(
                ui,
                id.with("temperature"),
                x,
                y,
                width,
                seen,
                now,
                palette,
                words,
                state,
            );
        }
    }
    if let Some(activity) = &seen.activity {
        if card.space.is_some() || seen.has {
            y += STACK_GAP;
        }
        y += activity::show(
            ui,
            id.with("activity"),
            x,
            y,
            width,
            activity,
            now,
            palette,
            words,
            state,
        );
    }
    y - top
}

#[cfg(test)]
mod tests {
    //! What the page derives and lays out: which of the three empty states is said, the
    //! sizes in binary units, the counters under the head, what is now and
    //! what the drive's life has done in their order, a drive without a
    //! medium, the firmware and the partitions - on drives of the protocol's
    //! shape and on the made-up service. The ask and its clock are
    //! `polled.rs`'s and `inventory.rs`'s, and held there.

    use hwcockpit_ipc::{DriveAttribute, DriveVolume, SensorInfo};
    use serde_json::json;

    use super::*;
    use crate::look::DARK;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    const GIB: u64 = 1024 * 1024 * 1024;

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    /// A drive as the service names one, with as little as the protocol
    /// allows.
    fn a_drive(number: u32, model: &str) -> DriveInfo {
        DriveInfo {
            prefix: format!("storage/{number}"),
            number,
            model: model.to_owned(),
            bus: "nvme".to_owned(),
            ..DriveInfo::default()
        }
    }

    /// Two rows of the drive's own table (`ROWS`).
    fn rows() -> Vec<DriveAttribute> {
        vec![
            DriveAttribute {
                key: "power-on-hours".to_owned(),
                quantity: "hours".to_owned(),
                raw: 9_412,
                ..DriveAttribute::default()
            },
            DriveAttribute {
                key: "power-cycles".to_owned(),
                quantity: "count".to_owned(),
                raw: 1_906,
                ..DriveAttribute::default()
            },
        ]
    }

    /// A layout and a frame that hold these readings.
    fn readings(values: &[(String, &str, f64)]) -> Model {
        let info = |id: &str, kind: &str| -> SensorInfo {
            serde_json::from_value(json!({ "id": id, "kind": kind, "name": id }))
                .unwrap_or_else(|error| panic!("{error}"))
        };
        Model {
            connected: true,
            sensors: values.iter().map(|(id, kind, _)| info(id, kind)).collect(),
            now: values.iter().map(|(_, _, value)| Some(*value)).collect(),
            ..Model::default()
        }
    }

    fn card_of<'a>(drive: &'a DriveInfo, model: &Model) -> Card<'a> {
        let speech = speech();
        let look = Lookup::of(model);
        let hour = |id: &str| model.record.readings(id);
        Card {
            drive,
            seen: seen_of(drive, &look, &hour, &*speech),
            space: space_of(drive, &DARK, &*speech),
            parts: partitions_of(drive, &*speech),
        }
    }

    fn plan(card: &Card<'_>) -> Plan {
        Plan::of(
            card.drive,
            &card.seen,
            card.space.as_ref(),
            card.parts.as_ref(),
        )
    }

    /// The badges' words, as the head draws them.
    fn tags(card: &Card<'_>) -> Vec<String> {
        let speech = speech();
        let ctx = crate::charts::testing::context();
        let mut said = Vec::new();
        crate::charts::testing::frame(&ctx, 0.0, Vec::new(), |ui| {
            said = tags_of(ui.painter(), card, &DARK, &*speech)
                .iter()
                .map(|(tag, _)| tag.word().to_owned())
                .collect();
        });
        said
    }

    #[test]
    fn which_of_the_three_empty_states_is_said() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        // Nothing heard yet: whatever the connection, the page waits.
        assert_eq!(absence(false, true, words), words.loading());
        assert_eq!(absence(false, false, words), words.loading());
        // Nobody to hear: not that the machine has no drives.
        assert_eq!(absence(true, false, words), words.no_layout_offline());
        // The service answered with none.
        assert_eq!(absence(true, true, words), words.drives_none());
    }

    #[test]
    fn a_drive_s_size_is_written_in_binary_units_as_the_overview_s_card_writes_it() {
        let sold = DriveInfo {
            bytes: Some(500_107_862_016),
            ..a_drive(0, "Samsung SSD 970 EVO Plus 500GB")
        };
        let large = DriveInfo {
            bytes: Some(3_000_592_982_016),
            ..a_drive(1, "WDC WD30EFRX-68EUZN0")
        };
        let model = Model::default();
        let sold_tags = tags(&card_of(&sold, &model));
        let large_tags = tags(&card_of(&large, &model));
        assert!(sold_tags.contains(&"465,8 GiB".to_owned()), "{sold_tags:?}");
        assert!(
            large_tags.contains(&"2.794,5 GiB".to_owned()),
            "{large_tags:?}"
        );
        assert!(
            sold_tags
                .iter()
                .chain(&large_tags)
                .all(|tag| !tag.ends_with(" GB") && !tag.ends_with(" TB"))
        );
        assert_eq!(sold_tags[0], "NVMe");
        assert_eq!(sold_tags.last().map(String::as_str), Some("PhysicalDrive0"));
    }

    /// The SSD with letters, a temperature, its wear, its spare and what it
    /// has moved; the card reader with no letter and a temperature; the hard
    /// disk with a letter and no temperature sensor - each counting its
    /// hours and its power cycles.
    fn three_drives() -> (Vec<DriveInfo>, Model) {
        let letters = vec![
            DriveVolume {
                letter: "C".to_owned(),
                total: Some(250 * GIB),
                free: Some(50 * GIB),
            },
            DriveVolume {
                letter: "D".to_owned(),
                total: Some(200 * GIB),
                free: Some(150 * GIB),
            },
        ];
        let ssd = DriveInfo {
            bytes: Some(500 * GIB),
            volumes: letters,
            attributes: rows(),
            ..a_drive(0, "Samsung SSD 970 EVO Plus 500GB")
        };
        let reader = DriveInfo {
            attributes: rows(),
            ..a_drive(1, "Generic STORAGE DEVICE")
        };
        let disk = DriveInfo {
            bytes: Some(500 * GIB),
            volumes: vec![DriveVolume {
                letter: "E".to_owned(),
                total: Some(500 * GIB),
                free: Some(125 * GIB),
            }],
            attributes: rows(),
            ..a_drive(2, "WDC WD30EFRX-68EUZN0")
        };
        let id = |prefix: &str, of: &str| format!("{prefix}/{of}");
        let model = readings(&[
            (id("storage/0", "duration/power-on"), "duration", 9_412.0),
            (id("storage/0", "count/power-cycles"), "count", 1_906.0),
            (id("storage/0", "temp/composite"), "temperature", 41.0),
            (id("storage/0", "load/life"), "load", 97.0),
            (id("storage/0", "load/spare"), "load", 100.0),
            (id("storage/0", "data/written"), "data", 28.4e12),
            (id("storage/0", "data/read"), "data", 41.9e12),
            (id("storage/1", "duration/power-on"), "duration", 312.0),
            (id("storage/1", "count/power-cycles"), "count", 48.0),
            (id("storage/1", "temp/composite"), "temperature", 33.0),
            (id("storage/2", "duration/power-on"), "duration", 31_207.0),
            (id("storage/2", "count/power-cycles"), "count", 2_418.0),
        ]);
        (vec![ssd, reader, disk], model)
    }

    #[test]
    fn the_counters_stand_under_the_head_and_the_wear_keeps_to_its_column() {
        let speech = speech();
        let (drives, model) = three_drives();
        for drive in &drives {
            assert!(plan(&card_of(drive, &model)).heroes, "{}", drive.model);
        }
        let ssd = card_of(&drives[0], &model);
        // The wear's blocks: what is used, the projection, the spare, the
        // amounts - and no temperature among them, no ring.
        assert_eq!(ssd.seen.used, Some(3.0));
        assert!(ssd.seen.forecast.is_some());
        assert_eq!(ssd.seen.spare, Some(100.0));
        assert!(ssd.seen.moved.is_some());
        let names: Vec<&str> = ssd
            .seen
            .counts
            .iter()
            .map(|fact| fact.name.as_str())
            .collect();
        assert_eq!(names, [speech.drive_power_on(), "Einschaltvorgänge"]);
    }

    #[test]
    fn what_is_now_stands_in_one_row_the_ring_first_each_only_where_it_has_something_to_say() {
        let (drives, model) = three_drives();
        let ssd = card_of(&drives[0], &model);
        let both = plan(&ssd);
        assert!(both.timed && both.both && both.split);
        let named: Vec<&str> = ssd
            .space
            .as_ref()
            .map(|space| space.rows.iter().map(|row| row.name.as_str()).collect())
            .unwrap_or_default();
        assert_eq!(named, ["C:", "D:", "Frei", "Ohne Laufwerk", "Gesamt"]);
        assert_eq!(
            ssd.space.as_ref().map(|space| space.label.as_str()),
            Some("Belegung")
        );
        // The card reader: its temperature alone, nothing said of space.
        let reader = card_of(&drives[1], &model);
        let alone = plan(&reader);
        assert!(alone.timed && !alone.both && reader.seen.has && reader.space.is_none());
        // The hard disk: its ring alone.
        let disk = card_of(&drives[2], &model);
        let ringed = plan(&disk);
        assert!(ringed.timed && !ringed.both && !disk.seen.has);
        assert_eq!(
            disk.space.as_ref().map(|space| space.label.as_str()),
            Some("Laufwerk E:")
        );
        // Neither: no row of what is now.
        let bare = DriveInfo {
            attributes: rows(),
            ..a_drive(0, "Samsung SSD 990 PRO")
        };
        let bare_card = card_of(&bare, &Model::default());
        assert!(!plan(&bare_card).timed);
    }

    #[test]
    fn the_temperature_s_hour_is_a_chart_with_its_mean_on_the_figure_s_line() {
        let speech = speech();
        let (drives, mut model) = three_drives();
        // A second second, two degrees warmer: the least that has a line.
        let at = model
            .sensors
            .iter()
            .position(|sensor| sensor.id == "storage/0/temp/composite")
            .unwrap_or_else(|| panic!("the sensor"));
        let layout: hwcockpit_ipc::Layout = serde_json::from_value(
            json!({ "layout": 1, "sensors": model.sensors, "controls": [] }),
        )
        .unwrap_or_else(|error| panic!("{error}"));
        let frame = |t: u64, s: &[Option<f64>]| -> hwcockpit_ipc::Frame {
            serde_json::from_value(json!({ "seq": 1, "t": t, "layout": 1, "s": s, "c": [] }))
                .unwrap_or_else(|error| panic!("{error}"))
        };
        let mut record = crate::charts::history::Record::default();
        record.enumerated(&layout);
        let mut second = model.now.clone();
        record.record(&frame(1_700_000_000_000, &model.now));
        second[at] = Some(43.0);
        record.record(&frame(1_700_000_001_000, &second));
        model.record = record;
        let ssd = card_of(&drives[0], &model);
        let figures: Vec<&str> = ssd
            .seen
            .chart
            .axis
            .as_ref()
            .map(|axis| {
                axis.figures
                    .iter()
                    .map(|figure| figure.text.as_str())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(figures, ["43,0", "41,0"]);
        assert_eq!(ssd.seen.facts.len(), 1);
        assert_eq!(ssd.seen.facts[0].name, speech.span_mean());
        assert_eq!(ssd.seen.facts[0].value, "42,0 °C");
    }

    #[test]
    fn a_drive_without_a_medium_says_so_in_place_of_its_readings() {
        let reader = DriveInfo {
            bus: "usb".to_owned(),
            removable: true,
            medium: Some(false),
            why: Some("drive_silent".to_owned()),
            ..a_drive(1, "Generic Mass-Storage")
        };
        let id = "storage/1/temp/composite".to_owned();
        let model = readings(&[(id, "temperature", 33.0)]);
        let empty = card_of(&reader, &model);
        assert!(plan(&empty).empty);
        assert!(tags(&empty).contains(&speech().drive_removable().to_owned()));
        // With a card in it, the reader is read as any drive is.
        let full = DriveInfo {
            medium: Some(true),
            why: None,
            attributes: rows(),
            ..reader
        };
        assert!(!plan(&card_of(&full, &model)).empty);
    }

    #[test]
    fn the_firmware_stands_before_the_serial_number_and_the_partitions_last() {
        let speech = speech();
        let ident = |drive: &DriveInfo| {
            let ctx = crate::charts::testing::context();
            let mut said = None;
            crate::charts::testing::frame(&ctx, 0.0, Vec::new(), |ui| {
                said = Ident::of(ui.painter(), drive, &DARK, &*speech).map(|ident| {
                    (
                        ident
                            .firmware
                            .as_ref()
                            .map(|(word, code)| format!("{} {}", word.text(), code.text())),
                        ident.serial.as_ref().map(|serial| serial.text().to_owned()),
                    )
                });
            });
            said
        };
        let ssd = DriveInfo {
            serial: Some("S0000000000000A".to_owned()),
            firmware: Some("2B2QEXM7".to_owned()),
            partition_style: Some("gpt".to_owned()),
            ..a_drive(0, "Samsung SSD 970 EVO Plus 500GB")
        };
        assert_eq!(
            ident(&ssd),
            Some((
                Some("Firmware 2B2QEXM7".to_owned()),
                Some("S0000000000000A".to_owned())
            ))
        );
        assert!(plan(&card_of(&ssd, &Model::default())).parted);
        let old = DriveInfo {
            serial: Some("WD-EXAMPLE00000".to_owned()),
            ..a_drive(0, "WDC WD30EFRX-68EUZN0")
        };
        assert_eq!(
            ident(&old),
            Some((None, Some("WD-EXAMPLE00000".to_owned())))
        );
        assert!(!plan(&card_of(&old, &Model::default())).parted);
        let nameless = DriveInfo {
            firmware: Some("CXM03B1Q".to_owned()),
            ..a_drive(0, "SAMSUNG SSD 830 Series")
        };
        assert_eq!(
            ident(&nameless),
            Some((Some("Firmware CXM03B1Q".to_owned()), None))
        );
        assert_eq!(ident(&a_drive(0, "x")), None);
    }

    #[test]
    fn the_head_s_second_row_says_how_old_the_numbers_are_or_that_the_disk_sleeps() {
        let speech = speech();
        let at = 1_700_000_000_000;
        let read = DriveInfo {
            read_at: Some(at - 23_000),
            ..a_drive(0, "x")
        };
        assert_eq!(
            under_of(&read, at, &*speech),
            Some(("gerade gelesen".to_owned(), speech.drive_read_at_why()))
        );
        let asleep = DriveInfo {
            read_at: Some(at - 320_000),
            asleep_since: Some(at - 280_000),
            ..a_drive(1, "x")
        };
        let (said, why) = under_of(&asleep, at, &*speech).unwrap_or_else(|| panic!("a row"));
        assert!(
            said.starts_with("schläft seit ") && said.ends_with(" · gelesen vor 5 min"),
            "{said}"
        );
        assert_eq!(why, speech.drive_asleep_why());
        let never = DriveInfo {
            asleep_since: Some(at - 280_000),
            ..a_drive(1, "x")
        };
        assert!(under_of(&never, at, &*speech).is_some_and(|(said, _)| !said.contains('·')));
        assert_eq!(under_of(&a_drive(2, "x"), at, &*speech), None);
    }

    #[test]
    fn the_counters_lay_out_as_many_abreast_as_fit() {
        // 975 px: four of 243, measured in the mock; three of 324.33; two of 487.
        let (four, wide) = hero_tracks(975.0, 4);
        assert_eq!(four, 4);
        assert!((wide - 243.0).abs() < 0.01, "{wide}");
        let (three, wide) = hero_tracks(975.0, 3);
        assert_eq!(three, 3);
        assert!((wide - 324.33).abs() < 0.01, "{wide}");
        assert_eq!(hero_tracks(975.0, 2).0, 2);
        assert_eq!(hero_tracks(300.0, 4).0, 1);
    }

    /// The page against the made-up service: what each `--mock-drive=` word
    /// brings to the SATA port's card, and the page drawn in the window at
    /// the widths its cards change their form at.
    #[cfg(feature = "mock")]
    mod made_up {
        use super::*;
        use crate::mock::address::{Address, DriveWord};

        const AT: &str = "2026-10-12T07:06:00Z";

        fn mock(drive: DriveWord) -> (Model, Vec<DriveInfo>) {
            let speech = speech();
            let address = Address {
                drive,
                ..Address::PLAIN
            };
            let model = crate::mock::model_at(AT, 5, 100, address, &*speech)
                .unwrap_or_else(|| panic!("the made-up service answers"));
            let listed =
                crate::mock::answer_at(AT, 5, 100, address, &*speech, "storage.list", json!({}))
                    .unwrap_or_else(|_| panic!("storage.list"));
            let drives: hwcockpit_ipc::DriveList =
                serde_json::from_value(listed).unwrap_or_else(|error| panic!("{error}"));
            (model, drives.drives)
        }

        #[test]
        fn the_made_up_drives_are_an_nvme_drive_a_hard_disk_and_an_empty_card_reader() {
            let speech = speech();
            let (model, drives) = mock(DriveWord::Plain);
            assert_eq!(drives.len(), 3);
            let ssd = card_of(&drives[0], &model);
            let keys: Vec<&str> = ssd.seen.counts.iter().map(|fact| fact.key).collect();
            assert_eq!(
                keys,
                ["power-on", "power-cycles", "errors", "critical-warning"]
            );
            assert_eq!(ssd.seen.counts[3].value, "keine");
            assert_eq!((ssd.seen.ceiling, ssd.seen.limit), (Some(86.0), Some(85.0)));
            assert!(ssd.seen.activity.is_some() && ssd.seen.forecast.is_some());
            assert_eq!(
                ssd.parts.as_ref().map(|parts| parts.table.as_str()),
                Some("GPT · 5 Partitionen")
            );
            let disk = card_of(&drives[1], &model);
            assert_eq!(disk.seen.judged, Some(crate::drives::Verdict::Healthy));
            assert_eq!(disk.seen.used, None);
            assert!(table::normalised(&disk.drive.attributes));
            assert_eq!(disk.seen.thresholds, None);
            let reader = card_of(&drives[2], &model);
            assert!(plan(&reader).empty);
            assert_eq!(
                tags(&reader).last().map(String::as_str),
                Some(speech.drive_removable())
            );
        }

        #[test]
        fn each_drive_word_brings_its_card() {
            let speech = speech();
            let (model, drives) = mock(DriveWord::Samsung);
            let samsung = card_of(&drives[1], &model);
            assert_eq!(samsung.drive.model, "SAMSUNG SSD 830 Series");
            assert_eq!(samsung.seen.used, Some(8.0));
            assert_eq!(
                samsung.seen.used_source.as_deref(),
                Some("laut Samsung-Profil · Attribut 177")
            );
            assert_eq!(
                samsung.seen.names.as_deref(),
                Some("Namen laut Samsung-Profil")
            );
            assert_eq!(samsung.seen.counts.len(), 2);
            let (model, drives) = mock(DriveWord::Pending);
            let pending = card_of(&drives[1], &model);
            assert_eq!(pending.seen.judged, Some(crate::drives::Verdict::Watch));
            assert!(
                pending
                    .seen
                    .judged_why
                    .as_deref()
                    .is_some_and(|why| why.contains("Schwebende Sektoren (197)"))
            );
            let (model, drives) = mock(DriveWord::Asleep);
            let asleep = card_of(&drives[1], &model);
            assert!(asleep.seen.has && asleep.seen.temperature.is_none());
            assert!(
                asleep
                    .seen
                    .activity
                    .as_ref()
                    .is_some_and(|activity| activity.busy.is_none())
            );
            let at = model.last_frame_at.unwrap_or_default();
            assert!(
                under_of(asleep.drive, at, &*speech)
                    .is_some_and(|(said, _)| said.starts_with("schläft seit "))
            );
            let (model, drives) = mock(DriveWord::Protected);
            let protected = card_of(&drives[1], &model);
            let protected_plan = plan(&protected);
            assert!(!protected_plan.split && !protected_plan.heroes && protected_plan.timed);
            assert!(!protected.seen.has && protected.seen.activity.is_none());
            assert_eq!(protected.drive.why.as_deref(), Some("asleep_protected"));
        }

        /// The page drawn in the window, in one column and in two, asks for
        /// the drives.
        #[test]
        fn the_page_is_drawn_at_its_widths_and_asks_for_the_drives() {
            use crate::preferences::Preferences;
            use crate::shell::Window;
            for width in [1240.0, 1700.0] {
                let (model, _) = mock(DriveWord::Plain);
                let mut state = State::from_preferences(&Preferences {
                    last_page: Some("#/hardware/drives".to_owned()),
                    ..Preferences::default()
                });
                state.speech = speech();
                let ctx = crate::charts::testing::context();
                for time in [1.0, 1.1] {
                    let input = egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(width, 900.0),
                        )),
                        time: Some(time),
                        ..egui::RawInput::default()
                    };
                    let mut output = ctx.run_ui(input, |ui| {
                        crate::app::content(ui, &model, &mut state, Window::default());
                    });
                    output.textures_delta.clear();
                }
                let asked = state.take_requests();
                assert!(
                    asked.iter().any(|request| request.method == "storage.list"),
                    "at {width}"
                );
            }
        }

        /// The ring is kept out of the accessibility tree, and every swatch
        /// with it: in the tests'
        /// window, the band of the made-up drive is read as its label, its
        /// share and its rows, and nothing of the ring or the swatches -
        /// what the picture shows is said in the rows.
        #[test]
        fn the_ring_and_its_swatches_stay_out_of_what_is_read() {
            use egui::accesskit::Role;
            let speech = speech();
            let mut window = crate::testing::Opening::default()
                .page("hardware/drives")
                .size(1240.0, 2000.0)
                .open();
            let _ = window.answer_from_mock();
            let nodes = window.under(Role::Main, "");
            let label = speech.drive_space().to_uppercase();
            let from = nodes
                .iter()
                .position(|node| node.name == label)
                .unwrap_or_else(|| panic!("the band's label"));
            let whole = nodes[from..]
                .iter()
                .position(|node| node.name == speech.drive_space_total())
                .map_or_else(|| panic!("the whole"), |at| from + at + 2);
            let read: Vec<(Role, &str)> = nodes[from..whole]
                .iter()
                .map(|node| (node.role, node.name.as_str()))
                .collect();
            assert!(
                read.iter().all(|(role, _)| *role == Role::Label),
                "{read:?}"
            );
            let names: Vec<&str> = read.iter().map(|(_, name)| *name).collect();
            assert_eq!(
                names,
                [
                    label.as_str(),
                    "58,0",
                    "%",
                    "C:",
                    "188,7 von 250,0 GiB",
                    "D:",
                    "81,3 von 214,9 GiB",
                    "Frei",
                    "194,9 GiB",
                    "Ohne Laufwerk",
                    "0,9 GiB",
                    "Gesamt",
                    "465,8 GiB",
                ]
            );
            assert_eq!(window.find_all(Role::Image), []);
        }
    }
}
