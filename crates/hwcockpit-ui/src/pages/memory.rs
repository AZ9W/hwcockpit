// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The machine's memory page (F-035, ADR-0032), in the form of
//! `docs/04-design/page-layout.md`.
//!
//! **One card, because the memory is one thing.** The head says what it is:
//! its size in the accent, that nothing here is written, and where its
//! sensors' identifiers begin. The row under it carries the three numbers
//! somebody comes to this page for (`components/reading.rs`): how full the
//! memory is, what programs can still have, and how near Windows is to what
//! it may promise. Under those, two columns - left the state as a surface
//! (`state.rs`: the ring, the promise's bar, the modules, their
//! temperatures, the processor's telemetry of the memory), right the same
//! state in rows to the byte (`sheet.rs`: the breakdown and the ten
//! programs that hold the most memory). At the foot the hour (`hour.rs`).
//! The reckoning is `reckoning.rs`.
//!
//! **Its width decides its form**, by the page's width: everything one under
//! the other below 1000 px; from 1000 the three numbers abreast and the two
//! columns side by side, the left 340 px; from 1400 the programs beside the
//! breakdown, the card's third column.
//!
//! **What the service does not hand over, this page does not draw.** The
//! memory is split into in use, standby and free (ADR-0158); a service from
//! before that sends the system cache in the standby list's place, and this
//! page does not read it: with no standby sensor in the layout the memory is
//! in use and available, two pieces, and nothing is said of the rest.
//!
//! Everything here is read; nothing on this page writes. Without a
//! connection the readings and the hour stop, and the page draws what the
//! service said last in the dimmer ink.
//!
//! **Not built yet:** the arcs' list for a screen reader (the chart's summary
//! and the rows' texts are told, `shell/access.rs`); and the colours of a
//! window in forced colours.
//!
//! Measured at 1240 by 760, 1300 by 760 and
//! 1700 by 900 on 2026-10-31: the card 12 px under the title, its head 39.30
//! px with its border, each of the three numbers 85.19 one pixel apart, the
//! columns padded 14 and 16 apart one under the other, 340 and 22 apart
//! with the right one's rule and its 22 side by side.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
mod hour;
mod modules;
mod reckoning;
mod rows;
mod sheet;
mod state;
mod telemetry;
mod temperatures;

use egui::{Id, Rect, Ui, pos2, vec2};
use hwcockpit_ipc::ValueQuality;

use self::modules::{Fitted, fitted_of};
use self::reckoning::{
    COMMIT_LOAD, COMMIT_TOTAL, COMMIT_USED, Entry, LOAD, STANDBY, TOTAL, USED, absent, pair,
    parts_of, promise_of, ring_on_page, size,
};
use self::temperatures::{TemperatureRow, module_temperature_rows_of};
use crate::charts::ring::{Slice, split_of};
use crate::components::panel;
use crate::components::program_list::{self, Said, Shown};
use crate::components::reading::{self, Reading};
use crate::components::tag::Tag;
use crate::inventory::Programs;
use crate::look::{self, Palette, SPACE, size};
use crate::model::Model;
use crate::pages::overview::figures::Lookup;
use crate::pages::overview::head::{self, Head, Inline};
use crate::polled::Turn;
use crate::quality::last_of;
use crate::shell::State;
use crate::shell::route::Page;
use crate::telemetry::{TelemetryRow, telemetry_rows_of};
use crate::words::Words;

/// How many programs the page lists (`PROGRAMS_ASKED`): all ten asked for.
const PROGRAMS: usize = 10;

/// From this width of the page the card has its two columns and the three
/// numbers abreast, and from this its third column.
const SPLIT_FROM: f32 = 1000.0;
const WIDEST_FROM: f32 = 1400.0;

/// The left column beside the right one (340 px at most), and the gap
/// and the right one's padding beside its rule (22 px each).
const STATE_WIDE: f32 = 340.0;
const SPLIT_GAP: f32 = 22.0;

/// What the page draws, worked out once per frame from the model.
struct Seen {
    total: Option<f64>,
    used: Option<f64>,
    load: Option<f64>,
    standby: Option<f64>,
    commit_used: Option<f64>,
    commit_total: Option<f64>,
    commit_load: Option<f64>,
    /// What the frame says of the two loads the row of readings leads with,
    /// where they are not valid (ADR-0117).
    load_quality: Option<ValueQuality>,
    commit_load_quality: Option<ValueQuality>,
    /// Whether the service has a standby sensor at all: a service from
    /// before ADR-0158 has none (`reported`).
    reported: bool,
    /// What is available, as the ring and the breakdown print it.
    available: Option<f64>,
    ring: Vec<Slice>,
    parts: Vec<Entry>,
    promise: Vec<Entry>,
    fitted: Option<Fitted>,
    temperatures: Option<Vec<TemperatureRow>>,
    telemetry: Vec<TelemetryRow>,
    programs: Shown,
    held_head: Said,
    held_scale: Option<Said>,
}

impl Seen {
    /// What the model says of the memory, with the service's last word on
    /// the programs; nothing where the service reports no memory
    /// (`present`).
    fn of(
        model: &Model,
        look: &Lookup<'_>,
        programs: (&Programs, bool),
        palette: &Palette,
        words: &dyn Words,
    ) -> Option<Self> {
        look.place(LOAD)?;
        let now = |id: &str| look.now(Some(id));
        let (total, used, load, standby) = (now(TOTAL), now(USED), now(LOAD), now(STANDBY));
        let (commit_used, commit_total, commit_load) =
            (now(COMMIT_USED), now(COMMIT_TOTAL), now(COMMIT_LOAD));
        let reported = look.place(STANDBY).is_some();
        let info = model.info.as_ref();
        Some(Self {
            load_quality: load
                .is_none()
                .then(|| look.quality(Some(LOAD)).cloned())
                .flatten(),
            commit_load_quality: commit_load
                .is_none()
                .then(|| look.quality(Some(COMMIT_LOAD)).cloned())
                .flatten(),
            available: split_of(total, used, standby, true).map(|split| split.available),
            ring: ring_on_page(total, used, standby, palette, words),
            parts: parts_of(total, used, standby, reported, words),
            promise: promise_of(commit_used, commit_total, words),
            fitted: info.and_then(|info| fitted_of(&info.memory_modules, words)),
            temperatures: module_temperature_rows_of(
                info.and_then(|info| info.module_temperatures.as_ref()),
                words,
            ),
            telemetry: telemetry_rows_of(
                info.and_then(|info| info.processor.as_ref())
                    .and_then(|processor| processor.telemetry.as_ref()),
                "memory/0",
                &model.sensors,
                words,
            ),
            programs: program_list::programs_shown(
                programs.0,
                programs.1,
                model.connected,
                PROGRAMS,
                total,
                words,
            ),
            held_head: program_list::held_head(words),
            held_scale: program_list::held_scale(total, words),
            reported,
            total,
            used,
            load,
            standby,
            commit_used,
            commit_total,
            commit_load,
        })
    }

    /// The three numbers of the row under the head: how full the memory is,
    /// what is available, and how near Windows is to what it may promise.
    fn heroes<'a>(&'a self, words: &'a dyn Words) -> [Reading<'a>; 3] {
        let load = self.load.or_else(|| last_of(self.load_quality.as_ref()));
        let commit = self
            .commit_load
            .or_else(|| last_of(self.commit_load_quality.as_ref()));
        [
            Reading {
                label: words.memory_physical(),
                says: Some(words.memory_physical_why()),
                value: Some(words.reading(load, "load")),
                unit: Some(words.unit("load", None)),
                quality: self.load_quality.as_ref(),
                note: Some(match (self.used, self.total) {
                    (Some(used), Some(total)) => pair(used, total, words),
                    _ => absent(self.total, words).to_owned(),
                }),
                long: true,
                ..Reading::default()
            },
            Reading {
                label: words.memory_available(),
                says: Some(words.memory_available_diff()),
                value: Some(words.reading(self.available, "data")),
                unit: Some(words.unit("data", self.available)),
                note: Some(if self.available.is_none() {
                    absent(self.total, words).to_owned()
                } else {
                    words.memory_available_why().to_owned()
                }),
                long: true,
                ..Reading::default()
            },
            Reading {
                label: words.memory_commit(),
                says: Some(words.memory_commit_why()),
                value: Some(words.reading(commit, "load")),
                unit: Some(words.unit("load", None)),
                quality: self.commit_load_quality.as_ref(),
                note: Some(match (self.commit_used, self.commit_total) {
                    (Some(used), Some(total)) => pair(used, total, words),
                    _ => absent(self.commit_total, words).to_owned(),
                }),
                long: true,
                ..Reading::default()
            },
        ]
    }
}

/// Draws the page in its column, from its top - under the title the frame
/// drew; says how tall it came out. Reads the programs, which keeps their
/// clock running while the page is drawn.
pub(crate) fn show(ui: &Ui, column: Rect, model: &Model, state: &mut State) -> f32 {
    let base = state.palette();
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let heading = (size::GAUGE * 1.25 * 64.0).floor() / 64.0;
    let top = column.min.y + heading + look::GAP;
    let look = Lookup::of(model);
    if look.place(LOAD).is_none() {
        return heading + look::GAP + empty(ui, column, top, model, &base, words);
    }
    let turn = Turn {
        now: state.now,
        connected: model.connected,
        renewed: model.layout.as_ref().map(|layout| layout.layout),
        hidden: state.hidden,
    };
    let (answer, answered) = state.inventory.programs(turn, &mut state.requests);
    let programs = (answer.clone(), answered);
    // Without a connection the whole page dims: its ink steps
    // down to the dimmer one.
    let palette = if model.connected {
        base
    } else {
        Palette {
            ink: base.ink_dim,
            ..base
        }
    };
    let Some(seen) = Seen::of(model, &look, (&programs.0, programs.1), &palette, words) else {
        return heading + look::GAP;
    };
    let card = Rect::from_min_size(pos2(column.min.x, top), vec2(column.width(), 0.0));
    let height = memory_card(ui, card, model, &look, &seen, &palette, words, state);
    heading + look::GAP + height
}

/// Why there is no memory to show, said first: nothing has been heard yet,
/// nobody can be heard, or the service is there and reports no memory
/// sensors - and not a ring at nought, which would say a machine uses none.
fn absence(model: &Model, words: &dyn Words) -> &'static str {
    if model.connection.is_none() {
        words.loading()
    } else if !model.connected {
        words.no_layout_offline()
    } else {
        words.memory_unreadable()
    }
}

/// The page without the memory, and why.
fn empty(
    ui: &Ui,
    column: Rect,
    top: f32,
    model: &Model,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    panel::sentence(ui, column, top, absence(model, words), palette)
}

/// The memory's card: the head, the three numbers, the two columns and the
/// hour. Says how tall it came out, its frame included.
#[expect(
    clippy::too_many_arguments,
    reason = "the card's place, what it draws and the frame's state"
)]
fn memory_card(
    ui: &Ui,
    card: Rect,
    model: &Model,
    look: &Lookup<'_>,
    seen: &Seen,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let ground = panel::ground(ui);
    let id = Id::NULL.with("memory");
    let inner = Rect::from_min_size(card.min + vec2(1.0, 1.0), vec2(card.width() - 2.0, 0.0));
    let page = card.width();
    let split = page >= SPLIT_FROM;
    let now = model.clock.now_ms();
    let mut y = inner.min.y;
    y += card_head(ui, id.with("head"), inner, seen, palette, words, state);
    y += heroes(
        ui,
        id.with("heroes"),
        inner,
        y,
        seen,
        split,
        now,
        palette,
        words,
        state,
    );
    y += columns(
        ui, id, inner, y, model, look, seen, page, palette, words, state,
    );
    y += hour::show(
        ui,
        id.with("hour"),
        model,
        inner.min.x,
        inner.width(),
        y,
        seen,
        palette,
        words,
        state,
    );
    let height = y + 1.0 - card.min.y;
    panel::frame(
        ui,
        ground,
        Rect::from_min_size(card.min, vec2(card.width(), height)),
        palette,
    );
    height
}

/// The two columns, padded 14 px: one under the other,
/// 16 px apart, below 1000 px of the page; from there side by side,
/// the left one 340 px and the right one 22 px off it behind a rule as tall
/// as the taller of the two. Says how tall they came out, their padding
/// included.
#[expect(
    clippy::too_many_arguments,
    reason = "the columns' place, what they draw and the frame's state"
)]
fn columns(
    ui: &Ui,
    id: Id,
    inner: Rect,
    top: f32,
    model: &Model,
    look: &Lookup<'_>,
    seen: &Seen,
    page: f32,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let now = model.clock.now_ms();
    let pad = SPACE[6];
    let left = inner.min.x + pad;
    let width = inner.width() - 2.0 * pad;
    let two_top = top + pad;
    let tall = if page >= SPLIT_FROM {
        let state_tall = state::show(
            ui,
            id.with("state"),
            left,
            STATE_WIDE.min(width),
            two_top,
            seen,
            look,
            now,
            palette,
            words,
            state,
        );
        let rule = left + STATE_WIDE.min(width) + SPLIT_GAP;
        let sheet_left = rule + 1.0 + SPLIT_GAP;
        let sheet_tall = sheet::show(
            ui,
            id.with("sheet"),
            sheet_left,
            (left + width - sheet_left).max(0.0),
            two_top,
            seen,
            page >= WIDEST_FROM,
            state_tall,
            palette,
            words,
            state,
        );
        let tall = state_tall.max(sheet_tall);
        ui.painter().rect_filled(
            crate::shell::snapped(
                ui,
                Rect::from_min_size(pos2(rule, two_top), vec2(1.0, tall)),
            ),
            0.0,
            palette.line_soft,
        );
        tall
    } else {
        let state_tall = state::show(
            ui,
            id.with("state"),
            left,
            width,
            two_top,
            seen,
            look,
            now,
            palette,
            words,
            state,
        );
        let sheet_top = two_top + state_tall + SPACE[7];
        sheet::show(
            ui,
            id.with("sheet"),
            left,
            width,
            sheet_top,
            seen,
            false,
            0.0,
            palette,
            words,
            state,
        ) + state_tall
            + SPACE[7]
    };
    pad + tall + pad
}

/// The card's head: its name, the size in the accent and "nur lesend" with
/// its sentence beside it, and where the sensors' identifiers begin at the
/// far end, in the mono face with its sentence. Says how tall it came out,
/// its border included.
fn card_head(
    ui: &Ui,
    id: Id,
    inner: Rect,
    seen: &Seen,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    let mut tags: Vec<(Tag, Option<&str>)> = Vec::new();
    if seen.total.is_some() {
        tags.push((
            Tag::new(
                painter,
                &size(seen.total, words),
                palette.accent,
                palette.line,
            ),
            None,
        ));
    }
    tags.push((
        Tag::plain(painter, words.read_only_tag(), palette),
        Some(words.memory_read_only_why()),
    ));
    let aside = reckoning::ids();
    let placed = head::show(
        ui,
        id,
        inner,
        &Head {
            name: words.main_memory(),
            // The memory's own card: the side bar's glyph of its page.
            glyph: Some(Page::Memory.glyph()),
            aside: Some(&aside),
            why: Some(words.memory_ids_why()),
            badges: tags
                .iter()
                .map(|(tag, _)| Inline::of(tag.width(), tag.height(), tag.baseline()))
                .collect(),
            mono: true,
            ..Head::default()
        },
        palette,
        state,
    );
    for (index, ((tag, says), at)) in tags.iter().zip(&placed.badges).enumerate() {
        tag.show(ui, id.with(("tag", index)), *at, *says, palette, state);
    }
    placed.height
}

/// The three numbers: one under the other below 1000 px of the
/// page, abreast from there, one pixel apart over `line_soft` with a line
/// of it under them. Says how tall they came out.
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
    abreast: bool,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    let blocks = seen.heroes(words);
    let columns = if abreast { blocks.len() } else { 1 };
    #[expect(clippy::cast_precision_loss, reason = "three columns")]
    let wide = (inner.width() - (columns as f32 - 1.0)) / columns as f32;
    // Each row as tall as its tallest block (`grid`'s rows stretch).
    let mut rows: Vec<f32> = Vec::new();
    for (index, block) in blocks.iter().enumerate() {
        let row = index / columns;
        let tall = reading::height(painter, wide, block, now, palette, words);
        if rows.len() <= row {
            rows.push(tall);
        } else {
            rows[row] = rows[row].max(tall);
        }
    }
    #[expect(clippy::cast_precision_loss, reason = "three rows")]
    let total = rows.iter().sum::<f32>() + (rows.len() as f32 - 1.0).max(0.0) + 1.0;
    // The gaps' colour behind the blocks, and the line under them.
    painter.rect_filled(
        crate::shell::snapped(
            ui,
            Rect::from_min_size(pos2(inner.min.x, top), vec2(inner.width(), total)),
        ),
        0.0,
        palette.line_soft,
    );
    let mut row_top = top;
    for (row, tall) in rows.iter().enumerate() {
        for column in 0..columns {
            let Some(block) = blocks.get(row * columns + column) else {
                continue;
            };
            #[expect(clippy::cast_precision_loss, reason = "three columns")]
            let x = inner.min.x + column as f32 * (wide + 1.0);
            reading::show(
                ui,
                id.with(("reading", row * columns + column)),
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

#[cfg(test)]
mod tests {
    //! What the page derives: whether there is a card and why not, the parts and the ring
    //! of a service with and without a standby list, the programs, the
    //! modules, their temperatures and the processor's telemetry of the
    //! memory - on thirty-two gigabytes and on the
    //! made-up service.

    use hwcockpit_ipc::SensorInfo;
    use serde_json::json;

    use super::*;
    use crate::bridge::Connection;
    use crate::look::DARK;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    /// What the layout and the frame say of the standby list.
    #[derive(Clone, Copy)]
    enum Standby {
        /// A sensor the layout does not have: a service from before
        /// ADR-0158.
        Absent,
        /// A cycle that brought no value.
        Empty,
        Read(f64),
    }

    /// Thirty-two gigabytes, half of them in use (`READINGS`), with the
    /// standby list as `standby` says.
    fn readings(standby: Standby, total: Option<f64>) -> Model {
        let mut sensors: Vec<(&str, Option<f64>)> = vec![
            (TOTAL, total),
            (USED, Some(17_179_869_184.0)),
            (LOAD, Some(50.0)),
            (COMMIT_TOTAL, Some(42_949_672_960.0)),
            (COMMIT_USED, Some(21_474_836_480.0)),
            (COMMIT_LOAD, Some(50.0)),
        ];
        match standby {
            Standby::Absent => {}
            Standby::Empty => sensors.push((STANDBY, None)),
            Standby::Read(bytes) => sensors.push((STANDBY, Some(bytes))),
        }
        let info = |id: &str| -> SensorInfo {
            serde_json::from_value(json!({ "id": id, "kind": "data", "name": id }))
                .unwrap_or_else(|error| panic!("{error}"))
        };
        Model {
            connected: true,
            connection: Some(Connection {
                connected: true,
                ..Connection::default()
            }),
            sensors: sensors.iter().map(|(id, _)| info(id)).collect(),
            now: sensors.iter().map(|(_, value)| *value).collect(),
            ..Model::default()
        }
    }

    /// What the page derives of `model`, with the programs unanswered.
    fn seen(model: &Model) -> Option<Seen> {
        let speech = speech();
        let look = Lookup::of(model);
        Seen::of(
            model,
            &look,
            (&Programs::Unanswered, false),
            &DARK,
            &*speech,
        )
    }

    fn parts_said(seen: &Seen) -> Vec<String> {
        seen.parts
            .iter()
            .map(|entry| format!("{} {}", entry.name, entry.value))
            .collect()
    }

    fn arcs(seen: &Seen) -> Vec<&str> {
        seen.ring.iter().map(|slice| slice.name.as_str()).collect()
    }

    #[test]
    fn it_shows_what_the_service_reported_split_into_in_use_standby_and_free() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let seen = seen(&readings(
            Standby::Read(4_294_967_296.0),
            Some(34_359_738_368.0),
        ))
        .unwrap_or_else(|| panic!("a card"));
        // 16 of 32 GiB in use and 4 on standby: 12 free, 16 available - and
        // the column adds up as printed.
        assert_eq!(
            parts_said(&seen),
            [
                "In Verwendung 16,0 GiB",
                "Standby 4,0 GiB",
                "Frei 12,0 GiB",
                "Verfügbar 16,0 GiB",
                "Arbeitsspeicher gesamt 32,0 GiB",
            ]
        );
        // The ring, its three arcs named once beside it.
        assert_eq!(arcs(&seen), ["In Verwendung", "Standby", "Frei"]);
        // The second number is titled for what it shows, so that "Frei"
        // means one amount on the page.
        let heroes = seen.heroes(words);
        assert_eq!(heroes[1].label, words.memory_available());
        assert_eq!(heroes[1].value.as_deref(), Some("16,0"));
        assert_eq!(
            heroes[1].note.as_deref(),
            Some(words.memory_available_why())
        );
        assert_eq!(heroes[0].value.as_deref(), Some("50,0"));
        assert_eq!(heroes[0].note.as_deref(), Some("16,0 von 32,0 GiB"));
        assert_eq!(heroes[2].note.as_deref(), Some("20,0 von 40,0 GiB"));
    }

    #[test]
    fn without_a_standby_sensor_it_is_in_use_and_available_and_says_nothing_alarming() {
        // A service from before ADR-0158: its seventh sensor is the system
        // cache, which is not read - `standby` is not in the layout at all.
        let speech = speech();
        let words: &dyn Words = &*speech;
        let seen = seen(&readings(Standby::Absent, Some(34_359_738_368.0)))
            .unwrap_or_else(|| panic!("a card"));
        assert!(!seen.reported);
        assert_eq!(arcs(&seen), ["In Verwendung", "Verfügbar"]);
        assert_eq!(
            parts_said(&seen),
            [
                "In Verwendung 16,0 GiB",
                "Verfügbar 16,0 GiB",
                "Arbeitsspeicher gesamt 32,0 GiB",
            ]
        );
        // No row, no line for the standby list, and no dash with a reason.
        assert!(seen.parts.iter().all(|entry| !entry.missing));
        assert!(
            seen.parts
                .iter()
                .all(|entry| entry.name != words.memory_standby())
        );
        let lines = reckoning::lines_of(seen.reported, words);
        assert!(lines.iter().all(|line| line.id != STANDBY));
    }

    #[test]
    fn a_cycle_without_a_standby_list_keeps_its_rows_with_their_reason() {
        let seen = seen(&readings(Standby::Empty, Some(34_359_738_368.0)))
            .unwrap_or_else(|| panic!("a card"));
        assert_eq!(
            parts_said(&seen),
            [
                "In Verwendung 16,0 GiB",
                "Standby –",
                "Frei –",
                "Verfügbar 16,0 GiB",
                "Arbeitsspeicher gesamt 32,0 GiB",
            ]
        );
        let missing: Vec<&str> = seen
            .parts
            .iter()
            .filter(|entry| entry.missing)
            .map(|entry| entry.key)
            .collect();
        assert_eq!(missing, ["standby", "free"]);
        assert_eq!(absent(seen.total, &*speech()), speech().memory_no_reading());
        // The ring has nothing to divide what is available by.
        assert_eq!(seen.ring.len(), 2);
    }

    #[test]
    fn it_says_why_there_is_no_ring_where_the_size_is_not_known() {
        let seen = seen(&readings(Standby::Read(4_294_967_296.0), None))
            .unwrap_or_else(|| panic!("a card"));
        assert_eq!(seen.ring.len(), 0);
        assert_eq!(absent(seen.total, &*speech()), speech().memory_no_share());
    }

    #[test]
    fn without_memory_it_says_why_loading_offline_or_unreported() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let mut model = Model::default();
        assert!(seen(&model).is_none());
        assert_eq!(absence(&model, words), words.loading());
        model.connection = Some(Connection::default());
        assert_eq!(absence(&model, words), words.no_layout_offline());
        model.connected = true;
        model.connection = Some(Connection {
            connected: true,
            ..Connection::default()
        });
        // And not a ring at nought.
        assert_eq!(absence(&model, words), words.memory_unreadable());
    }

    /// The page against the made-up service: its programs, its modules
    /// and their temperatures, the AMD's sticks, the Core Ultra's telemetry,
    /// a service older than the window, and the page drawn in the window.
    #[cfg(feature = "mock")]
    mod made_up {
        use super::*;

        fn mock(address: crate::mock::address::Address) -> Model {
            let speech = speech();
            crate::mock::model_at("2026-10-12T07:06:00Z", 5, 100, address, &*speech)
                .unwrap_or_else(|| panic!("the made-up service answers"))
        }

        fn mock_seen(model: &Model, programs: &Programs) -> Seen {
            let speech = speech();
            let look = Lookup::of(model);
            Seen::of(model, &look, (programs, true), &DARK, &*speech)
                .unwrap_or_else(|| panic!("a card"))
        }

        /// What the made-up service answers to `memory.programs` for ten.
        fn programs(address: crate::mock::address::Address) -> Programs {
            let speech = speech();
            match crate::mock::answer_at(
                "2026-10-12T07:06:00Z",
                5,
                100,
                address,
                &*speech,
                "memory.programs",
                json!({ "limit": 10 }),
            ) {
                Ok(answer) => serde_json::from_value(answer)
                    .map_or_else(|error| panic!("{error}"), Programs::Held),
                Err(refused) => {
                    assert_eq!(refused.message, "method_not_found");
                    Programs::NotKnown
                }
            }
        }

        #[test]
        fn it_lists_the_ten_programs_that_hold_the_most_memory_against_the_memory_s_size() {
            use crate::mock::address::Address;
            let speech = speech();
            let words: &dyn Words = &*speech;
            let model = mock(Address::PLAIN);
            let held = programs(Address::PLAIN);
            let Programs::Held(list) = &held else {
                panic!("a list");
            };
            let seen = mock_seen(&model, &held);
            let Shown::Rows(rows) = &seen.programs else {
                panic!("rows, not {:?}", seen.programs);
            };
            assert_eq!(rows.len(), 10);
            let names: Vec<&str> = rows.iter().map(|row| row.name.as_str()).collect();
            let listed: Vec<&str> = list
                .programs
                .iter()
                .map(|program| program.name.as_str())
                .collect();
            assert_eq!(names, listed[..10]);
            assert_eq!(names[0], "MsMpEng.exe");
            // The bars' scale is the memory's size, named at the heading.
            let scale = seen.held_scale.as_ref().map(|scale| scale.text.as_str());
            assert_eq!(scale, Some("Anteil an 15,9 GiB"));
            assert_eq!(seen.held_head.text, words.programs_head());
        }

        #[test]
        fn an_older_service_says_where_the_rows_would_stand_and_has_neither_modules_nor_standby() {
            use crate::mock::address::{Address, ServiceWord};
            let older = Address {
                service: ServiceWord::Older,
                ..Address::PLAIN
            };
            let model = mock(older);
            let held = programs(older);
            assert_eq!(held, Programs::NotKnown);
            let seen = mock_seen(&model, &held);
            assert_eq!(seen.programs, Shown::Older);
            assert!(!seen.reported);
            assert_eq!(arcs(&seen), ["In Verwendung", "Verfügbar"]);
            assert_eq!(seen.parts.len(), 3);
            assert_eq!(seen.fitted, None);
            assert_eq!(seen.temperatures, None);
        }

        #[test]
        fn it_names_what_the_memory_is_fitted_with_and_the_modules_temperatures() {
            use crate::mock::address::Address;
            let model = mock(Address::PLAIN);
            let seen = mock_seen(&model, &Programs::Unanswered);
            let fitted = seen.fitted.as_ref().unwrap_or_else(|| panic!("a block"));
            let lines: Vec<String> = fitted
                .lines
                .iter()
                .chain(&fitted.empty)
                .map(|line| line.parts.join(" · "))
                .collect();
            assert_eq!(
                lines,
                [
                    "2 × 8 GiB · DIMM-Modul · DDR3 · 1600 MT/s · Kingston KHX1600C10D3/8G",
                    "2 Steckplätze frei",
                ]
            );
            // The two sensors that are read, found by their identifiers, and the
            // hub that hides its registers, with why.
            let temperatures = seen.temperatures.as_ref().unwrap_or_else(|| panic!("rows"));
            let keys: Vec<&str> = temperatures.iter().map(|row| row.key.as_str()).collect();
            assert_eq!(keys, ["slot-0", "slot-2", "slot-3"]);
            let look = Lookup::of(&model);
            let first = temperatures[0].sensor.as_deref();
            assert!(
                look.now(first)
                    .is_some_and(|value| value > 30.0 && value < 50.0)
            );
            assert_eq!(
                temperatures[2].reason.as_deref(),
                Some(speech().module_temp_reason("registers_hidden"))
            );
            // No telemetry on a processor that has none.
            assert_eq!(seen.telemetry.len(), 0);
        }

        #[test]
        fn the_made_up_amd_has_the_ryzen_machine_s_corsair_sticks() {
            use crate::mock::address::{Address, CpuWord};
            let model = mock(Address {
                cpu: CpuWord::Amd,
                ..Address::PLAIN
            });
            let seen = mock_seen(&model, &Programs::Unanswered);
            let fitted = seen.fitted.as_ref().unwrap_or_else(|| panic!("a block"));
            assert_eq!(
                fitted.lines[0].parts.last().map(String::as_str),
                Some("Corsair (laut Teilenummer) CMK16GX4M2B3200C16")
            );
            assert_eq!(
                fitted.empty.as_ref().map(|line| line.parts.clone()),
                Some(vec!["2 Steckplätze frei".to_owned()])
            );
        }

        #[test]
        fn the_telemetry_s_dram_and_four_throughputs_stand_under_their_source() {
            use crate::mock::address::{Address, TelemetryWord};
            let model = mock(Address {
                telemetry: TelemetryWord::Mtl,
                ..Address::PLAIN
            });
            let seen = mock_seen(&model, &Programs::Unanswered);
            let fields: Vec<(&str, bool)> = seen
                .telemetry
                .iter()
                .map(|row| (row.field, row.unproven))
                .collect();
            // The DRAM's temperature was laid over a reading and carries no
            // mark; the four throughputs do.
            assert_eq!(
                fields,
                [
                    ("dram", false),
                    ("memory_read", true),
                    ("memory_write", true),
                    ("io_read", true),
                    ("io_write", true),
                ]
            );
            // Beside the modules' temperatures, not among them.
            assert!(seen.temperatures.is_some());
            let look = Lookup::of(&model);
            assert!(look.now(Some("memory/0/temp/dram")).is_some());
        }

        #[test]
        fn without_the_telemetry_read_there_is_nothing_of_it() {
            use crate::mock::address::{Address, TelemetryWord};
            let mut model = mock(Address {
                telemetry: TelemetryWord::Mtl,
                ..Address::PLAIN
            });
            if let Some(telemetry) = model
                .info
                .as_mut()
                .and_then(|info| info.processor.as_mut())
                .and_then(|processor| processor.telemetry.as_mut())
            {
                telemetry.state = "unknown".to_owned();
            }
            assert_eq!(mock_seen(&model, &Programs::Unanswered).telemetry.len(), 0);
        }

        /// The page drawn in the window at the three widths its card changes
        /// its form at - one column, two, three - asks for the ten programs, and
        /// is drawn at each.
        #[test]
        fn the_page_is_drawn_at_each_of_its_widths_and_asks_for_the_programs() {
            use crate::preferences::Preferences;
            use crate::shell::Window;
            for width in [1240.0, 1300.0, 1700.0] {
                let speech = speech();
                let model = mock(crate::mock::address::Address::PLAIN);
                let mut state = State::from_preferences(&Preferences {
                    last_page: Some("#/hardware/memory".to_owned()),
                    ..Preferences::default()
                });
                state.speech = speech;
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
                    asked
                        .iter()
                        .any(|request| request.method == "memory.programs"
                            && request.params == json!({ "limit": 10 })),
                    "at {width}"
                );
            }
        }

        /// The page in the tests' window, the questions it asks as it
        /// opens answered by the made-up service.
        mod pressed {
            use egui::accesskit::Role;

            use super::*;
            use crate::mock::address::{Address, TelemetryWord};
            use crate::testing::{Opening, Widget, Window};

            fn a_memory_page(address: Address) -> Window {
                let mut window = Opening::default()
                    .address(address)
                    .page("hardware/memory")
                    .size(1240.0, 2000.0)
                    .open();
                let _ = window.answer_from_mock();
                window
            }

            fn meteor_lake() -> Address {
                Address {
                    telemetry: TelemetryWord::Mtl,
                    ..Address::PLAIN
                }
            }

            /// Where a label of this name stands among what is read.
            fn at(nodes: &[Widget], name: &str) -> Option<usize> {
                nodes
                    .iter()
                    .position(|node| node.role == Role::Label && node.name == name)
            }

            /// "dims what is on screen where the readings have stopped":
            /// the card stays - it is the last thing the service said - and
            /// says by its dimmer ink that it is no longer current.
            #[test]
            fn dims_what_is_on_screen_where_the_readings_have_stopped() {
                let speech = speech();
                let mut window = a_memory_page(Address::PLAIN);
                let ground = window.state.ground_palette();
                let figure = |window: &Window| {
                    let nodes = window.under(Role::Main, "");
                    let used = at(&nodes, &speech.memory_physical().to_uppercase())
                        .unwrap_or_else(|| panic!("the share in use"));
                    window.colours_in(nodes[used + 1].rect)
                };
                assert!(figure(&window).contains(&ground.ink));
                window.model.connected = false;
                window.run(2);
                assert!(
                    window
                        .try_find(Role::Heading, speech.main_memory())
                        .is_some()
                );
                assert!(figure(&window).contains(&ground.ink_dim));
                assert!(!figure(&window).contains(&ground.ink));
            }

            /// "stands under the modules' temperatures, in the left column,
            /// and not among them": the telemetry's block after the
            /// modules' temperatures, in their column, and its DRAM no row
            /// of theirs.
            #[test]
            fn the_telemetry_stands_under_the_modules_temperatures_in_their_column() {
                let speech = speech();
                let window = a_memory_page(meteor_lake());
                let nodes = window.under(Role::Main, "");
                let temps = at(&nodes, &speech.module_temps_head().to_uppercase())
                    .unwrap_or_else(|| panic!("the modules' temperatures"));
                let telemetry = at(&nodes, &speech.telemetry_heading().to_uppercase())
                    .unwrap_or_else(|| panic!("the telemetry's block"));
                assert!(temps < telemetry, "{temps} {telemetry}");
                assert!(
                    (nodes[temps].rect.min.x - nodes[telemetry].rect.min.x).abs() < 0.5,
                    "{:?} {:?}",
                    nodes[temps].rect,
                    nodes[telemetry].rect
                );
                assert!(nodes[telemetry].rect.min.y > nodes[temps].rect.max.y);
                let dram = speech.telemetry_label("dram");
                assert!(
                    nodes[temps..telemetry]
                        .iter()
                        .all(|node| !node.name.contains(dram)),
                    "{:?}",
                    &nodes[temps..telemetry]
                );
                assert!(at(&nodes[telemetry..], dram).is_some());
            }

            /// "is the only memory temperature where the firmware names no
            /// module": soldered memory without a module's temperature has
            /// no block of them, and the DRAM's is the telemetry's first
            /// row.
            #[test]
            fn the_dram_is_the_only_memory_temperature_where_the_firmware_names_no_module() {
                let speech = speech();
                let mut window = a_memory_page(meteor_lake());
                if let Some(info) = window.model.info.as_mut() {
                    info.memory_modules.clear();
                    info.module_temperatures = None;
                }
                window.run(2);
                let nodes = window.under(Role::Main, "");
                let head = speech.module_temps_head().to_uppercase();
                assert!(nodes.iter().all(|node| node.name != head));
                let telemetry = at(&nodes, &speech.telemetry_heading().to_uppercase())
                    .unwrap_or_else(|| panic!("the telemetry's block"));
                let first = nodes[telemetry + 1..]
                    .iter()
                    .find(|node| node.role == Role::Label && !node.name.is_empty())
                    .map(|node| node.name.as_str());
                assert_eq!(first, Some(speech.telemetry_label("dram")));
            }
        }
    }
}
