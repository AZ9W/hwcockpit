// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A graphics unit's page, in the form of the processor's (ADR-0134;
//! ADR-0024 for the Intel path, ADR-0041 for a card on the bus).
//!
//! **One card**, the unit's, with the processor's bands in the processor's
//! order: the head (`head.rs`); the readings somebody comes for, each with
//! its hour as a small chart, in the processor's row
//! (`components/processor_key.rs`); the unit's parts as groups across the
//! whole card - its engines (`engines.rs`), its memory (`memory.rs`), its
//! coolers (`fans.rs`), whatever else it reports and the processor's
//! telemetry of it (`readings.rs`), each in the frame of `group.rs` and
//! only where the unit has it -, as many abreast as the width holds and
//! never three of four (`abreast_of`); one chart of the hour with a switch
//! (`history.rs`); what is looked up as a strip at the foot, in the
//! processor's strip; and as the last line what HardwareCockpit drives of it.
//! Every unit has an entry of its own in the side bar and a page of its own
//! (`Page::Graphics`), and this page shows the one its address names.
//!
//! The reckoning is `unit.rs`; this module draws.
//! Everything here is read: nothing on this page writes to the unit or the
//! service - "Schreiben nachweisen" (`fans.rs`) opens the proof's dialog,
//! which is the window's and not the page's (`dialogs/proof.rs`). Without
//! a connection the readings and the hour stop and the page draws what the
//! service said last, in the dimmer ink.
//!
//! Measured at 1240 by 760 on 2026-10-31: the
//! card 12 px under the title, its head 39.30 px with its border, the row of
//! readings 130.41, the groups two abreast of 487 with a seam of one pixel,
//! the hour from its hairline padded 10 and 12, the strip at the foot
//! padded 8 and 14, and the last line padded 9, 14 and 11 at
//! `size::CAPS` with a line of 1.6.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
mod engines;
mod fans;
mod group;
mod head;
mod history;
mod memory;
mod readings;
pub(crate) mod unit;

use egui::{CornerRadius, Rect, Ui, pos2, vec2};
use hwcockpit_ipc::{ControlInfo, GraphicsInfo, Right};

use self::fans::Coolers;
use self::group::{Frame, Parts, SEAM};
use self::readings::{List, Reading};
use self::unit::{
    BandKey, Charted, Engine, Extra, Fact, Look, Memory, abreast_of, any_memory_of, band_of,
    charts_of, coolers_of, coolers_stand, engines_of, extras_of, facts_of, field_tone_of,
    headline_id_of, keys_of, last_span_of, memory_of, more_of, more_temperatures_of, named_of,
    tone_of,
};
use crate::components::panel;
use crate::components::processor_key;
use crate::look::{self, Palette, SPACE, size};
use crate::model::Model;
use crate::pages::overview::figures::Lookup;
use crate::pages::processor::facts::{self, Plain};
use crate::processor::{Ink, Key};
use crate::shell::State;
use crate::shell::text::{Face, line_height, wrapped};
use crate::telemetry::{TelemetryRow, telemetry_rows_of};
use crate::words::{CoolersStand, Words};

/// What a graphics unit's page keeps while it is open, and drops when it is
/// opened anew: whether the line of the rested engines is open, and which
/// reading the chart's switch was turned to. Neither is remembered - a
/// summary that came back opened, or a chart on another reading, would be a
/// page somebody once looked at and not the page everybody is shown.
#[derive(Debug, Default)]
pub(crate) struct Graphics {
    pub(crate) open: bool,
    pub(crate) chosen: Option<BandKey>,
}

/// What the page draws, worked out once per frame from the model.
struct Seen<'a> {
    adapter: &'a GraphicsInfo,
    keys: Vec<Key>,
    engines: Vec<Engine>,
    memory: Option<Memory>,
    coolers: Vec<&'a ControlInfo>,
    duties: Vec<Option<f64>>,
    stand: Option<CoolersStand>,
    more: Vec<Extra>,
    telemetry: Vec<TelemetryRow>,
    charts: Vec<Charted>,
    load_tone: Ink,
    memory_tone: Ink,
    speed_tone: Option<Ink>,
    facts: Vec<Fact>,
}

impl<'a> Seen<'a> {
    /// What the model says of the unit; `span` is what the band of
    /// readings' small hours draw (ADR-0293).
    fn of(
        model: &'a Model,
        index: usize,
        span: u32,
        look: &Look<'_>,
        words: &dyn Words,
    ) -> Option<Self> {
        let info = model.info.as_ref()?;
        let adapter = info.graphics.get(index)?;
        let lookup = Lookup::of(model);
        let hour_of = |id: &str| model.record.readings(id).spanned(span);
        let quality_of = |id: &str| lookup.quality(Some(id)).cloned();
        let band = band_of(Some(adapter), words);
        let telemetry = telemetry_rows_of(
            info.processor
                .as_ref()
                .and_then(|processor| processor.telemetry.as_ref()),
            &adapter.prefix,
            &model.sensors,
            words,
        );
        let mut named = named_of(Some(adapter));
        named.extend(telemetry.iter().map(|row| row.id.clone()));
        let extras = extras_of(Some(adapter), &model.sensors, &named, look);
        let more_temperatures = more_temperatures_of(
            extras
                .iter()
                .map(|extra| extra.kind.as_str())
                .chain(telemetry.iter().map(|row| row.kind.as_str())),
        );
        let keys = keys_of(
            Some(adapter),
            &band,
            look,
            &hour_of,
            more_temperatures,
            &quality_of,
            words,
        );
        let controls: &[ControlInfo] = model
            .layout
            .as_ref()
            .map_or(&[], |layout| layout.controls.as_slice());
        let coolers = coolers_of(Some(adapter), controls);
        // What the frame says a cooler is driven at; nothing where nothing
        // drives it (ADR-0025), as the card itself holds it is not sent.
        let duties = coolers
            .iter()
            .map(|cooler| {
                let at = controls.iter().position(|each| each.id == cooler.id)?;
                let duty = model.controls.as_ref()?.get(at)?.0?;
                Some(f64::from(duty))
            })
            .collect();
        Some(Self {
            keys,
            engines: engines_of(Some(adapter), look, &hour_of, words),
            memory: any_memory_of(Some(adapter))
                .then(|| memory_of(Some(adapter), look, &hour_of, words)),
            stand: coolers_stand(&coolers),
            coolers,
            duties,
            more: more_of(Some(adapter), &extras, words),
            telemetry,
            charts: charts_of(&band, words),
            load_tone: tone_of(&band, BandKey::Load),
            memory_tone: tone_of(&band, BandKey::Memory),
            speed_tone: field_tone_of(&band, BandKey::Speed),
            facts: facts_of(Some(adapter), words),
            adapter,
        })
    }

    /// The cooler that waits for its proof, whose mark the head carries.
    fn waiting(&self) -> Option<&ControlInfo> {
        (self.stand == Some(CoolersStand::Unproven))
            .then(|| {
                self.coolers
                    .iter()
                    .find(|cooler| cooler.writing.as_deref() == Some("unproven"))
                    .copied()
            })
            .flatten()
    }
}

/// Which groups a unit's card has, in the order they stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    Engines,
    Memory,
    Fans,
    More,
    Telemetry,
}

impl Seen<'_> {
    fn groups(&self) -> Vec<Group> {
        let mut groups = Vec::new();
        if !self.engines.is_empty() {
            groups.push(Group::Engines);
        }
        if self.memory.is_some() {
            groups.push(Group::Memory);
        }
        if !self.coolers.is_empty() {
            groups.push(Group::Fans);
        }
        if !self.more.is_empty() {
            groups.push(Group::More);
        }
        if !self.telemetry.is_empty() {
            groups.push(Group::Telemetry);
        }
        groups
    }
}

/// Draws the page in its column, from its top - under the title the frame
/// drew; says how tall it came out.
pub(crate) fn show(ui: &Ui, column: Rect, model: &Model, state: &mut State, index: usize) -> f32 {
    let base = state.palette();
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let heading = (size::GAUGE * 1.25 * 64.0).floor() / 64.0;
    let top = column.min.y + heading + look::GAP;
    let look = Look::of(&model.sensors, &model.now);
    let small = state.spans.shown(
        crate::charts::spans::key::GRAPHICS_SMALL,
        crate::charts::spans::kept_of(model),
    );
    let Some(seen) = Seen::of(model, index, small, &look, words) else {
        return heading + look::GAP + empty(ui, column, top, model, index, &base, words);
    };
    let palette = if model.connected {
        base
    } else {
        Palette {
            ink: base.ink_dim,
            ..base
        }
    };
    let card = Rect::from_min_size(pos2(column.min.x, top), vec2(column.width(), 0.0));
    let height = unit_card(ui, card, model, &look, &seen, &palette, words, state);
    heading + look::GAP + height
}

/// The page without its unit, and why: nothing heard yet,
/// nobody to hear, or a service that lists no unit at the place the address
/// names.
fn empty(
    ui: &Ui,
    column: Rect,
    top: f32,
    model: &Model,
    index: usize,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let said = if model.connection.is_none() {
        words.loading().to_owned()
    } else if !model.connected {
        words.no_layout_offline().to_owned()
    } else {
        let count = model.info.as_ref().map_or(0, |info| info.graphics.len());
        words.graphics_missing(index, count)
    };
    let painter = ui.painter();
    let line = line_height(size::BODY);
    let pad = SPACE[5];
    let lines = wrapped(
        painter,
        &said,
        Face::Body,
        size::BODY,
        palette.ink_faint,
        column.width() - 2.0 * (pad + 1.0),
        0.0,
    );
    #[expect(clippy::cast_precision_loss, reason = "a line or two")]
    let height = 2.0 * (pad + 1.0) + line * lines.len() as f32;
    let ground = panel::ground(ui);
    let card = Rect::from_min_size(pos2(column.min.x, top), vec2(column.width(), height));
    panel::frame(ui, ground, card, palette);
    let mut y = top + 1.0 + pad;
    for text in &lines {
        text.paint_in_line(painter, pos2(column.min.x + 1.0 + pad, y), line);
        y += line;
    }
    height
}

/// The unit's card: the head, the row of readings, the groups, the hour, the
/// strip at the foot and the last line. Says how tall it came out, its frame
/// included.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the card's place, what it draws and the frame's state; its head, the label of its small hours and its bands in their order"
)]
fn unit_card(
    ui: &Ui,
    card: Rect,
    model: &Model,
    look: &Look<'_>,
    seen: &Seen<'_>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let ground = panel::ground(ui);
    let id = egui::Id::NULL.with(("graphics", &seen.adapter.prefix));
    let inner = Rect::from_min_size(card.min + vec2(1.0, 1.0), vec2(card.width() - 2.0, 0.0));
    let now = model.clock.now_ms();
    let mut y = inner.min.y;
    y += head::show(
        ui,
        id.with("head"),
        inner,
        seen.adapter,
        seen.stand,
        seen.waiting(),
        palette,
        words,
        state,
    );
    if !seen.keys.is_empty() {
        // The label of the band of readings' small hours (ADR-0293).
        y += crate::components::span_label::small_row(
            ui,
            id.with("small"),
            crate::charts::spans::key::GRAPHICS_SMALL,
            inner.min.x,
            inner.width(),
            SPACE[6],
            y,
            crate::charts::spans::kept_of(model),
            palette,
            state,
            words,
        );
        y += processor_key::row(
            ui,
            id.with("keys"),
            Rect::from_min_size(pos2(inner.min.x, y), vec2(inner.width(), 0.0)),
            &seen.keys,
            &[],
            &[],
            now,
            palette,
            words,
            state,
        );
    }
    y += groups(
        ui,
        id.with("groups"),
        model,
        look,
        inner,
        y,
        seen,
        now,
        palette,
        words,
        state,
    );
    let mut graphics = std::mem::take(&mut state.graphics);
    y += history::show(
        ui,
        id.with("hour"),
        model,
        look,
        inner.min.x,
        inner.width(),
        y,
        &seen.charts,
        headline_id_of(Some(seen.adapter)),
        &mut graphics.chosen,
        palette,
        words,
        state,
    );
    state.graphics = graphics;
    let entries: Vec<Plain<'_>> = seen
        .facts
        .iter()
        .map(|fact| Plain {
            name: &fact.name,
            why: fact.why.as_deref(),
            value: &fact.value,
            words: fact.words,
        })
        .collect();
    y += facts::plain(
        ui,
        id.with("facts"),
        inner.min.x,
        inner.width(),
        y,
        &entries,
        palette,
        words,
        state,
    );
    y += foot(ui, inner.min.x, inner.width(), y, seen, palette, words);
    let height = y + 1.0 - card.min.y;
    let whole = Rect::from_min_size(card.min, vec2(card.width(), height));
    panel::frame(ui, ground, whole, palette);
    // The card, a region named by the unit's heading, what is drawn in it
    // under it - its texts as well,
    // which a region without them would leave unread.
    crate::shell::access::Told::new(egui::Role::Region)
        .named(&seen.adapter.name)
        .container()
        .keeps_texts()
        .at(ui, id.with("card"), whole);
    height
}

/// The groups of the unit across the card: as many abreast as
/// fit, the last taking what its row leaves, every row's four parts lined
/// up, the seam's colour behind them. Says how tall they came out.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the band's place, what it draws and the frame's state; the groups laid out, then drawn"
)]
fn groups(
    ui: &Ui,
    id: egui::Id,
    model: &Model,
    look: &Look<'_>,
    inner: Rect,
    top: f32,
    seen: &Seen<'_>,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let groups = seen.groups();
    if groups.is_empty() {
        return 0.0;
    }
    let painter = ui.painter();
    let width = inner.width();
    let columns = abreast_of(width, groups.len());
    let last = last_span_of(groups.len(), columns);
    #[expect(clippy::cast_precision_loss, reason = "four columns at the most")]
    let track = (width - (columns as f32 - 1.0) * SEAM) / columns as f32;
    // Each group's place in the grid: its row, its column and its span.
    let mut placed = Vec::new();
    let (mut row, mut column) = (0_usize, 0_usize);
    for (number, group) in groups.iter().enumerate() {
        let span = if number + 1 == groups.len() { last } else { 1 };
        if column + span > columns {
            row += 1;
            column = 0;
        }
        placed.push((*group, row, column, span));
        column += span;
    }
    let lookup = Lookup::of(model);
    let quality_of = |id: &str| lookup.quality(Some(id)).cloned();
    let can_operate = model
        .connection
        .as_ref()
        .is_some_and(|connection| connection.rights.contains(&Right::Operate));
    let coolers = Coolers {
        listed: &seen.coolers,
        duties: seen.duties.clone(),
        can_operate,
    };
    let more = List {
        readings: seen.more.iter().map(Reading::from).collect(),
        always_unit: true,
    };
    let telemetry = List {
        readings: seen.telemetry.iter().map(Reading::from).collect(),
        always_unit: false,
    };
    let frame_of = |group: Group| -> Frame<'_> {
        match group {
            Group::Engines => engines::frame(&seen.engines, seen.load_tone.colour(palette), words),
            Group::Memory => memory::frame(
                seen.memory.as_ref().unwrap_or(&Memory::default()),
                seen.memory_tone.colour(palette),
                words,
            ),
            Group::Fans => fans::frame(
                &coolers,
                seen.speed_tone.map(|ink| ink.colour(palette)),
                words,
            ),
            Group::More => readings::more_frame(words),
            Group::Telemetry => readings::telemetry_frame(words),
        }
    };
    let wide_of = |span: usize| -> f32 {
        #[expect(clippy::cast_precision_loss, reason = "four columns at the most")]
        let span = span as f32;
        span * track + (span - 1.0) * SEAM
    };
    let open = state.graphics.open;
    let picture_of = |group: Group, wide: f32| -> f32 {
        match group {
            Group::Engines => engines::height(&seen.engines, open),
            Group::Memory => seen
                .memory
                .as_ref()
                .map_or(0.0, |held| memory::height(painter, wide, held, palette)),
            Group::Fans => fans::height(painter, wide, &coolers, look, palette, words),
            Group::More => {
                readings::height(painter, wide, &more, look, &quality_of, now, palette, words)
            }
            Group::Telemetry => readings::height(
                painter,
                wide,
                &telemetry,
                look,
                &quality_of,
                now,
                palette,
                words,
            ),
        }
    };
    let rows = row + 1;
    let mut row_parts = vec![Parts::default(); rows];
    for (group, row, _, span) in &placed {
        let wide = wide_of(*span);
        let parts = group::parts(
            painter,
            wide,
            &frame_of(*group),
            picture_of(*group, wide),
            palette,
        );
        row_parts[*row] = row_parts[*row].max(parts);
    }
    let mut row_top = Vec::with_capacity(rows);
    let mut y = top;
    for parts in &row_parts {
        row_top.push(y);
        y += parts.height() + SEAM;
    }
    let bottom = y - SEAM;
    // The seam's colour behind the groups.
    painter.rect_filled(
        crate::shell::snapped(
            ui,
            Rect::from_min_max(pos2(inner.min.x, top), pos2(inner.max.x, bottom)),
        ),
        0.0,
        palette.line_soft,
    );
    for (group, row, column, span) in placed {
        let parts = row_parts[row];
        #[expect(clippy::cast_precision_loss, reason = "four columns at the most")]
        let x = inner.min.x + column as f32 * (track + SEAM);
        let rect = Rect::from_min_size(pos2(x, row_top[row]), vec2(wide_of(span), parts.height()));
        let frame = frame_of(group);
        let key = match group {
            Group::Engines => "engines",
            Group::Memory => "memory",
            Group::Fans => "fans",
            Group::More => "more",
            Group::Telemetry => "telemetry",
        };
        let picture = group::show(ui, id.with(key), rect, parts, &frame, palette, words, state);
        match group {
            Group::Engines => {
                let mut open = state.graphics.open;
                engines::show(
                    ui,
                    id.with("engines-rows"),
                    rect,
                    picture,
                    &seen.engines,
                    seen.load_tone.colour(palette),
                    &mut open,
                    palette,
                    words,
                    state,
                );
                state.graphics.open = open;
            }
            Group::Memory => {
                if let Some(held) = &seen.memory {
                    memory::show(
                        ui,
                        id.with("memory-rows"),
                        rect,
                        picture,
                        held,
                        seen.memory_tone.colour(palette),
                        palette,
                        state,
                    );
                }
            }
            Group::Fans => fans::show(
                ui,
                id.with("fans-rows"),
                rect,
                picture,
                &coolers,
                look,
                palette,
                words,
                state,
            ),
            Group::More => readings::show(
                ui,
                id.with("more-rows"),
                rect,
                picture,
                &more,
                look,
                &quality_of,
                now,
                palette,
                words,
                state,
            ),
            Group::Telemetry => readings::show(
                ui,
                id.with("telemetry-rows"),
                rect,
                picture,
                &telemetry,
                look,
                &quality_of,
                now,
                palette,
                words,
                state,
            ),
        }
    }
    bottom - top
}

/// The foot's padding: 9 above, 14 px beside, 11 below.
const FOOT_TOP: f32 = 9.0;
const FOOT_BOTTOM: f32 = 11.0;

/// What HardwareCockpit drives of the unit, as the last line of the card, its
/// foot: nothing for the graphics in a processor, and for a card what
/// stands of its coolers. Says how tall it came out.
fn foot(
    ui: &Ui,
    left: f32,
    width: f32,
    top: f32,
    seen: &Seen<'_>,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let painter = ui.painter();
    let said = if seen.adapter.integrated {
        words.no_fan_integrated().to_owned()
    } else {
        words.card_fans_foot(seen.coolers.len(), seen.stand.unwrap_or_default())
    };
    let line = (size::CAPS * 1.6 * 64.0).floor() / 64.0;
    let lines = wrapped(
        painter,
        &said,
        Face::Body,
        size::CAPS,
        palette.ink_faint,
        width - 2.0 * SPACE[6],
        0.0,
    );
    #[expect(clippy::cast_precision_loss, reason = "a line or two")]
    let height = 1.0 + FOOT_TOP + lines.len() as f32 * line + FOOT_BOTTOM;
    // Inside the card's frame, whose corner clips it at the foot.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the window's corner is a few points"
    )]
    let corner = (look::RADIUS - 1.0).max(0.0) as u8;
    painter.rect_filled(
        crate::shell::snapped(
            ui,
            Rect::from_min_size(pos2(left, top), vec2(width, height)),
        ),
        CornerRadius {
            nw: 0,
            ne: 0,
            sw: corner,
            se: corner,
        },
        palette.bg_sunken,
    );
    painter.rect_filled(
        crate::shell::snapped(ui, Rect::from_min_size(pos2(left, top), vec2(width, 1.0))),
        0.0,
        palette.line_soft,
    );
    let mut y = top + 1.0 + FOOT_TOP;
    for text in &lines {
        text.paint_in_line(painter, pos2(left + SPACE[6], y), line);
        y += line;
    }
    height
}

#[cfg(test)]
#[cfg(feature = "mock")]
mod tests {
    //! What the page derives, against the made-up service: the card, the graphics in the
    //! processor with the Core Ultra's telemetry, the passively cooled card
    //! and the GTX 1650 whose cooler waits for its proof.

    use super::*;
    use crate::mock::address::{Address, GraphicsWord, TelemetryWord};
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    fn model(graphics: GraphicsWord, telemetry: TelemetryWord) -> Model {
        let speech = speech();
        crate::mock::model_at(
            "2026-10-12T07:06:00Z",
            5,
            100,
            Address {
                telemetry,
                graphics,
                ..Address::PLAIN
            },
            &*speech,
        )
        .unwrap_or_else(|| panic!("the made-up service answers"))
    }

    /// What the page of the `index`th unit draws of `model`.
    fn page(model: &Model, index: usize, check: impl FnOnce(&Seen<'_>, &dyn Words)) {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let look = Look::of(&model.sensors, &model.now);
        let seen = Seen::of(model, index, 60, &look, words).unwrap_or_else(|| panic!("a unit"));
        check(&seen, words);
    }

    fn keys(seen: &Seen<'_>) -> Vec<&'static str> {
        seen.keys.iter().map(|key| key.key).collect()
    }

    #[test]
    fn the_card_on_the_bus_has_its_fields_its_groups_and_its_foot() {
        let card = model(GraphicsWord::Card, TelemetryWord::None);
        page(&card, 0, |seen, words| {
            assert_eq!(keys(seen), ["temperature", "speed", "load", "clock"]);
            assert_eq!(
                seen.groups(),
                [Group::Engines, Group::Memory, Group::Fans, Group::More]
            );
            assert_eq!(seen.stand, Some(CoolersStand::Read));
            assert!(seen.waiting().is_none());
            // Its other temperature among its other sensors, its fan's
            // speed not.
            let more: Vec<&str> = seen.more.iter().map(|extra| extra.name.as_str()).collect();
            assert_eq!(
                more,
                [words.kind_label("voltage"), "Memory Clock", "Hot Spot"]
            );
            assert!(seen.more.iter().all(|extra| !extra.id.ends_with("/fan/0")));
            // Which temperature the field shows, behind its name.
            assert_eq!(seen.keys[0].why, Some(words.temperature_shown("Core")));
            // The temperature in the unit's colour, the speed in the next,
            // the coolers with the speed.
            assert_eq!(seen.keys[0].tone, Ink::Series(3));
            assert_eq!(seen.keys[1].tone, Ink::Series(1));
            assert_eq!(seen.speed_tone, Some(Ink::Series(1)));
            assert_eq!(seen.telemetry.len(), 0);
            assert_eq!(seen.facts.last().map(|fact| fact.key), Some("unreported"));
            assert!(seen.facts.iter().all(|fact| fact.key != "throttle"));
            // No duty: nothing drives the cooler.
            assert_eq!(seen.duties, [None]);
        });
    }

    #[test]
    fn the_graphics_in_the_processor_have_their_engines_memory_and_telemetry() {
        let integrated = model(GraphicsWord::Integrated, TelemetryWord::Mtl);
        let units = integrated
            .info
            .as_ref()
            .map_or(0, |info| info.graphics.len());
        assert_eq!(units, 2);
        page(&integrated, 0, |seen, _| {
            assert!(seen.adapter.integrated);
            assert_eq!(keys(seen), ["load", "power", "clock", "memory"]);
            assert_eq!(seen.engines.len(), 8);
            assert_eq!(
                seen.groups(),
                [Group::Engines, Group::Memory, Group::Telemetry]
            );
            // The die and the regulator as a group of their own, and not
            // among the unit's other sensors.
            let rows: Vec<&str> = seen.telemetry.iter().map(|row| row.field).collect();
            assert_eq!(rows, ["graphics_min", "graphics_max", "gt_power"]);
            assert_eq!(seen.more.len(), 0);
            assert_eq!(seen.coolers.len(), 0);
            assert_eq!(seen.stand, None);
            let facts: Vec<&str> = seen.facts.iter().map(|fact| fact.key).collect();
            assert_eq!(
                facts,
                ["vendor", "pci", "kernel", "power", "library", "unreported"]
            );
        });
        // The card beside it has none of the die.
        page(&integrated, 1, |seen, _| {
            assert!(!seen.adapter.integrated);
            assert_eq!(seen.telemetry.len(), 0);
        });
        // Without the telemetry the graphics in the processor have no such
        // group.
        let plain = model(GraphicsWord::Integrated, TelemetryWord::None);
        page(&plain, 0, |seen, _| {
            assert_eq!(seen.telemetry.len(), 0);
            assert_eq!(seen.groups(), [Group::Engines, Group::Memory]);
        });
    }

    #[test]
    fn the_passive_card_has_no_speed_and_its_cooler_none_either() {
        let passive = model(GraphicsWord::Passive, TelemetryWord::None);
        page(&passive, 0, |seen, _| {
            assert_eq!(keys(seen), ["temperature", "load", "clock", "memory"]);
            assert_eq!(seen.speed_tone, None);
            assert_eq!(seen.coolers.len(), 1);
            assert!(seen.coolers[0].tachometer.is_none());
        });
    }

    #[test]
    fn the_gtx_1650_carries_its_cooler_s_mark_and_its_throttling_point() {
        let gtx = model(GraphicsWord::Gtx1650, TelemetryWord::None);
        page(&gtx, 0, |seen, words| {
            assert_eq!(seen.adapter.name, "NVIDIA GeForce GTX 1650");
            assert_eq!(seen.stand, Some(CoolersStand::Unproven));
            let waiting = seen
                .waiting()
                .unwrap_or_else(|| panic!("a cooler that waits"));
            assert_eq!(
                words.writing_mark(waiting.writing.as_deref(), Some(&waiting.id)),
                "Gerät ungeprüft"
            );
            assert!(unit::proof_opens_writing(waiting));
            assert!((waiting.min_duty - 41.0).abs() < f32::EPSILON);
            let throttle = seen
                .facts
                .iter()
                .find(|fact| fact.key == "throttle")
                .unwrap_or_else(|| panic!("the throttling point"));
            assert_eq!(throttle.value, "83 °C");
            // The level the card holds the cooler at is not sent: a gap.
            assert_eq!(seen.duties, [None]);
        });
    }

    #[test]
    fn a_unit_the_service_does_not_list_is_no_page() {
        let card = model(GraphicsWord::Card, TelemetryWord::None);
        let speech = speech();
        let look = Look::of(&card.sensors, &card.now);
        assert!(Seen::of(&card, 1, 60, &look, &*speech).is_none());
        assert_eq!(
            speech.graphics_missing(1, 1),
            "Diese Adresse nennt Grafik 2, der Dienst meldet aber nur eine."
        );
    }
}

#[cfg(test)]
#[cfg(feature = "mock")]
mod pressed {
    //! The line of the rested engines and the chart's switch, pressed
    //! through egui's own input.

    use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};

    use super::unit::BandKey;
    use crate::mock::address::{Address, GraphicsWord, TelemetryWord};
    use crate::preferences::Preferences;
    use crate::shell::{State, Window};
    use crate::words::Speech;
    use crate::words::locale::Locale;

    /// The window at 1240 by 1100 - tall enough for the hour - run for one
    /// frame with `events`.
    fn frame(
        ctx: &egui::Context,
        model: &crate::model::Model,
        state: &mut State,
        time: f64,
        events: Vec<Event>,
    ) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1240.0, 1100.0))),
            time: Some(time),
            events,
            ..RawInput::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            crate::app::content(ui, model, state, Window::default());
        });
        output.textures_delta.clear();
    }

    fn press(at: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    /// The window opened on the first unit's page of the made-up machine.
    fn opened(
        graphics: GraphicsWord,
        telemetry: TelemetryWord,
    ) -> (egui::Context, crate::model::Model, State) {
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let model = crate::mock::model_at(
            "2026-10-12T07:06:00Z",
            5,
            100,
            Address {
                telemetry,
                graphics,
                ..Address::PLAIN
            },
            &*speech,
        )
        .unwrap_or_else(|| panic!("the made-up service answers"));
        let mut state = State::from_preferences(&Preferences {
            last_page: Some("#/hardware/gpu/0".to_owned()),
            ..Preferences::default()
        });
        state.speech = speech;
        let ctx = egui::Context::default();
        crate::look::apply(&ctx, true);
        frame(&ctx, &model, &mut state, 1.0, Vec::new());
        frame(&ctx, &model, &mut state, 1.1, Vec::new());
        (ctx, model, state)
    }

    /// The pointer to `at`, pressed and let go there.
    fn click(
        ctx: &egui::Context,
        model: &crate::model::Model,
        state: &mut State,
        at: Pos2,
        time: f64,
    ) {
        frame(ctx, model, state, time, vec![Event::PointerMoved(at)]);
        frame(ctx, model, state, time + 0.1, vec![press(at, true)]);
        frame(ctx, model, state, time + 0.2, vec![press(at, false)]);
        frame(ctx, model, state, time + 0.3, Vec::new());
    }

    #[test]
    fn the_line_of_the_rested_engines_opens_and_closes_again() {
        let (ctx, model, mut state) = opened(GraphicsWord::Integrated, TelemetryWord::Mtl);
        assert!(!state.graphics.open);
        // "4 weitere ohne Last in der letzten Stunde", at 247 to 511 and
        // 534 to 558.
        let line = pos2(300.0, 546.0);
        click(&ctx, &model, &mut state, line, 1.2);
        assert!(state.graphics.open);
        click(&ctx, &model, &mut state, line, 2.0);
        assert!(!state.graphics.open);
    }

    #[test]
    fn the_switch_turns_the_chart_and_a_page_opened_anew_is_on_its_headline() {
        let (ctx, model, mut state) = opened(GraphicsWord::Card, TelemetryWord::None);
        assert_eq!(state.graphics.chosen, None);
        // "Drehzahl", at 993.58 to 1062.47 and 751.78 to 777.17.
        click(&ctx, &model, &mut state, pos2(1028.0, 764.0), 1.2);
        assert_eq!(state.graphics.chosen, Some(BandKey::Speed));
        // Another page, and back: the choice was the page's own.
        assert!(state.go(crate::shell::route::Page::Processor));
        frame(&ctx, &model, &mut state, 2.0, Vec::new());
        assert!(state.go(crate::shell::route::Page::Graphics(0)));
        frame(&ctx, &model, &mut state, 2.1, Vec::new());
        assert_eq!(state.graphics.chosen, None);
    }
}

#[cfg(test)]
#[cfg(feature = "mock")]
mod cases {
    //! The cases that ask the drawn page, on the
    //! tests' window against the made-up service: the three kinds of
    //! nothing and the address one too far, the bands in the processor's
    //! order with the last line, the headings and regions, the chart's
    //! switch by its name, and the GTX 1650 whose cooler waits for its
    //! proof (ADR-0188) before and after it.

    use egui::Rect;
    use egui::accesskit::Role;
    use hwcockpit_ipc::Right;

    use crate::mock::Step;
    use crate::mock::address::{Address, GraphicsWord, TelemetryWord};
    use crate::testing::{Opening, Widget, Window};
    use crate::words::locale::Locale;
    use crate::words::{CoolersStand, Speech};

    /// The made-up GTX 1650's cooler.
    const COOLER: &str = "gpu/nvidia/0/cooler/0";

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, crate::testing::DISPLAY))
    }

    /// The page of the unit at `index`, tall enough for the whole card.
    fn a_graphics_page(opening: Opening, index: usize) -> Window {
        let mut window = opening
            .page(&format!("hardware/gpu/{index}"))
            .size(1240.0, 2000.0)
            .open();
        let _ = window.answer_from_mock();
        window
    }

    fn integrated() -> Opening {
        Opening::default().address(Address {
            graphics: GraphicsWord::Integrated,
            telemetry: TelemetryWord::Mtl,
            ..Address::PLAIN
        })
    }

    fn gtx() -> Address {
        Address {
            graphics: GraphicsWord::Gtx1650,
            ..Address::PLAIN
        }
    }

    /// The GTX 1650 after a made-up proof on its cooler has passed.
    fn proven() -> Opening {
        Opening {
            steps: &[Step::Prove(COOLER, 5050)],
            ..Opening::default().address(gtx()).seconds(17)
        }
    }

    /// Every text painted, one after the other: a sentence wrapped over
    /// lines is its lines with a space between.
    fn joined(window: &Window) -> String {
        window.texts().join(" ")
    }

    /// The unit's card, the region named by its name.
    fn card(window: &Window) -> Widget {
        window.find_all(Role::Region)[0].clone()
    }

    /// The texts painted inside a box, one after the other.
    fn inside(window: &Window, rect: Rect) -> String {
        window
            .painted()
            .into_iter()
            .filter(|(_, at)| rect.contains_rect(*at))
            .map(|(text, _)| text)
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The card's head: what is read from its name to its first field.
    fn head(window: &Window) -> Vec<String> {
        let speech = speech();
        let nodes = window.under(Role::Region, &card(window).name);
        let field = nodes
            .iter()
            .position(|node| {
                node.role == Role::Button
                    && [speech.kind_label("temperature"), speech.graphics_load()]
                        .iter()
                        .any(|label| node.name == label.to_uppercase())
            })
            .unwrap_or(nodes.len());
        nodes[..field]
            .iter()
            .map(|node| node.name.clone())
            .collect()
    }

    /// The group of the coolers: what is painted in its region.
    fn fans(window: &Window) -> String {
        let speech = speech();
        inside(window, window.find(Role::Region, speech.fans()).rect)
    }

    /// The page without its unit: none listed.
    fn without_graphics(window: &mut Window) {
        if let Some(info) = window.model.info.as_mut() {
            info.graphics.clear();
        }
        window.run(2);
    }

    #[test]
    fn says_this_machine_reports_no_graphics_where_it_reports_none() {
        let speech = speech();
        let mut window = a_graphics_page(Opening::default(), 0);
        without_graphics(&mut window);
        assert!(joined(&window).contains(&speech.graphics_missing(0, 0)));
    }

    #[test]
    fn says_the_address_names_one_more_than_there_is_where_it_does() {
        let speech = speech();
        let window = a_graphics_page(Opening::default(), 1);
        // Not the sentence above: this machine reports graphics, and this
        // address asks for the second of one.
        let said = joined(&window);
        assert!(said.contains(&speech.graphics_missing(1, 1)), "{said}");
        assert!(!said.contains(&speech.graphics_missing(0, 0)));
    }

    #[test]
    fn says_it_is_loading_until_the_window_has_heard_anything() {
        let speech = speech();
        let mut window = a_graphics_page(Opening::default(), 0);
        window.model.connection = None;
        without_graphics(&mut window);
        let said = joined(&window);
        assert!(said.contains(speech.loading()), "{said}");
        assert!(!said.contains(&speech.graphics_missing(0, 0)));
    }

    #[test]
    fn says_there_is_no_service_where_there_is_none() {
        let speech = speech();
        let mut window = a_graphics_page(Opening::default(), 0);
        window.model.connected = false;
        without_graphics(&mut window);
        let said = joined(&window);
        assert!(said.contains(speech.no_layout_offline()), "{said}");
        assert!(!said.contains(&speech.graphics_missing(0, 0)));
    }

    /// "has the processor's bands, in its order, and the sentence about
    /// the fans last": the head, the readings, the groups, the hour, what
    /// is looked up, and as the card's last line what HardwareCockpit drives of
    /// it - for the graphics in a processor, nothing.
    #[test]
    fn has_the_processor_s_bands_in_its_order_and_the_sentence_about_the_fans_last() {
        let speech = speech();
        let window = a_graphics_page(integrated(), 0);
        let card = card(&window);
        let name = window.find(Role::Heading, &card.name).rect;
        let keys = window
            .find(Role::Button, &speech.graphics_load().to_uppercase())
            .rect;
        let groups = window.find(Role::Heading, speech.graphics_load()).rect;
        let hour = window.find(Role::Heading, speech.graphics_history()).rect;
        assert!(name.max.y <= keys.min.y, "{name:?} {keys:?}");
        assert!(keys.max.y <= groups.min.y, "{keys:?} {groups:?}");
        assert!(groups.max.y <= hour.min.y, "{groups:?} {hour:?}");
        let said = inside(&window, card.rect);
        assert!(said.ends_with(speech.no_fan_integrated()), "{said}");
    }

    /// What the card paints is told as well, its last line and its groups'
    /// rows with the rest: the card and its groups are regions that hold
    /// their texts, as a drive's card is.
    #[test]
    fn tells_what_the_card_paints_its_last_line_and_its_groups_rows_too() {
        let speech = speech();
        for (opening, last) in [
            (integrated(), speech.no_fan_integrated().to_owned()),
            (
                Opening::default().address(gtx()),
                speech.card_fans_foot(1, CoolersStand::Unproven),
            ),
        ] {
            let window = a_graphics_page(opening, 0);
            let told = |region: &str| {
                window
                    .under(Role::Region, region)
                    .into_iter()
                    .map(|node| node.name)
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let card = card(&window);
            let said = told(&card.name);
            assert!(said.ends_with(&last), "{last:?} last in {said:?}");
            // Each group's rows, every text painted in its region.
            for group in [speech.graphics_load(), speech.memory()] {
                let region = window.find(Role::Region, group).rect;
                let said = told(group).to_lowercase();
                for (text, _) in window
                    .painted()
                    .into_iter()
                    .filter(|(text, at)| region.contains_rect(*at) && !text.trim().is_empty())
                {
                    let text = text.trim().to_lowercase();
                    assert!(said.contains(&text), "{group}: {text:?} in {said:?}");
                }
            }
        }
    }

    /// "names every group and the card for a screen reader, and heads them
    /// in order": the page, the unit, its groups, the hour - no level left
    /// out -, every region named, and nothing that announces itself.
    #[test]
    fn names_every_group_and_the_card_for_a_screen_reader_and_heads_them_in_order() {
        let speech = speech();
        let window = a_graphics_page(integrated(), 0);
        let headings: Vec<(usize, String)> = window
            .under(Role::Main, "")
            .into_iter()
            .filter(|node| node.role == Role::Heading)
            .map(|node| (node.level.unwrap_or_default(), node.name))
            .collect();
        let card = card(&window).name;
        assert_eq!(
            headings,
            [
                (1, speech.graphics_label(0, 2)),
                (2, card),
                (3, speech.graphics_load().to_owned()),
                (3, speech.memory().to_owned()),
                (3, speech.telemetry_heading().to_owned()),
                (3, speech.graphics_history().to_owned()),
            ]
        );
        for region in window.find_all(Role::Region) {
            assert!(!region.name.is_empty(), "{region:?}");
        }
        let live: Vec<Widget> = window
            .under(Role::Main, "")
            .into_iter()
            .filter(|node| node.live.is_some())
            .collect();
        assert_eq!(live, []);
    }

    /// The switch over the chart is a group named by what it chooses
    /// (`says={GRAPHICS_CHART_CHOICE}`), turned to the reading the unit is
    /// built round.
    #[test]
    fn the_chart_s_switch_is_named_by_what_it_chooses() {
        let speech = speech();
        let window = a_graphics_page(integrated(), 0);
        let groups: Vec<Widget> = window
            .under(Role::Main, "")
            .into_iter()
            .filter(|node| node.role == Role::RadioGroup)
            .collect();
        assert_eq!(groups.len(), 1, "{groups:?}");
        assert_eq!(groups[0].name, speech.graphics_chart_choice());
        let radios: Vec<String> = window
            .under(Role::RadioGroup, speech.graphics_chart_choice())
            .into_iter()
            .map(|radio| radio.name)
            .collect();
        assert_eq!(radios.len(), 4, "{radios:?}");
        assert_eq!(radios[0], speech.graphics_load());
    }

    /// "keeps what the coolers' group says, and counts them in the last
    /// line".
    #[test]
    fn keeps_what_the_coolers_group_says_and_counts_them_in_the_last_line() {
        let speech = speech();
        let window = a_graphics_page(Opening::default(), 0);
        assert!(fans(&window).contains("30,0"));
        let said = inside(&window, card(&window).rect);
        assert!(
            said.ends_with(&speech.card_fans_foot(1, CoolersStand::Read)),
            "{said}"
        );
    }

    #[test]
    fn carries_the_cooler_s_mark_in_its_head_offers_the_proof_and_says_the_card_regulates_until_it()
    {
        let speech = speech();
        let window = a_graphics_page(Opening::default().address(gtx()), 0);
        let head = head(&window);
        assert!(
            head.iter().any(|said| said == "Gerät ungeprüft"),
            "{head:?}"
        );
        assert!(head.iter().all(|said| said != speech.read_only_tag()));
        let foot = speech.card_fans_foot(1, CoolersStand::Unproven);
        assert!(foot.contains(&format!("„{}“", speech.prove())), "{foot}");
        let said = inside(&window, card(&window).rect);
        assert!(said.ends_with(&foot), "{said}");
        let fans = fans(&window);
        assert!(fans.contains("41,0"), "{fans}");
        assert!(!window.find(Role::Button, speech.prove()).disabled);
        // The level the card holds the cooler at is not sent: the row is a
        // gap, and says why.
        assert!(fans.contains(speech.cooler_duty_why()), "{fans}");
    }

    #[test]
    fn locks_the_proof_s_button_where_the_session_may_not_operate() {
        let speech = speech();
        let mut window = a_graphics_page(Opening::default().address(gtx()), 0);
        if let Some(connection) = window.model.connection.as_mut() {
            connection.rights = vec![Right::Read];
        }
        window.run(2);
        assert!(window.find(Role::Button, speech.prove()).disabled);
    }

    #[test]
    fn says_after_the_proof_that_hwcockpit_can_regulate_its_fans_and_offers_no_proof_any_more() {
        let speech = speech();
        let window = a_graphics_page(proven(), 0);
        let head = head(&window);
        assert!(
            head.iter()
                .any(|said| said == speech.graphics_fans_written_tag()),
            "{head:?}"
        );
        assert!(head.iter().all(|said| said != speech.read_only_tag()));
        assert!(head.iter().all(|said| said != "Gerät ungeprüft"));
        let said = inside(&window, card(&window).rect);
        let foot = speech.card_fans_foot(1, CoolersStand::Writable);
        assert!(said.ends_with(&foot), "{said}");
        assert!(!foot.contains("noch nicht"));
        assert!(!joined(&window).contains(speech.prove()));
        assert!(window.try_find(Role::Button, speech.prove()).is_none());
    }

    #[test]
    fn shows_the_duty_hwcockpit_drives_the_cooler_at_once_a_profile_drives_it() {
        let speech = speech();
        let mut window = a_graphics_page(proven(), 0);
        let at = window
            .model
            .layout
            .as_ref()
            .and_then(|layout| layout.controls.iter().position(|each| each.id == COOLER))
            .unwrap_or_else(|| panic!("the cooler in the layout"));
        if let Some(duty) = window
            .model
            .controls
            .as_mut()
            .and_then(|controls| controls.get_mut(at))
        {
            *duty = (Some(70.0), "manual".to_owned());
        }
        window.run(2);
        let fans = fans(&window);
        assert!(fans.contains("70,0"), "{fans}");
        assert!(!fans.contains(speech.cooler_duty_why()), "{fans}");
    }

    #[test]
    fn keeps_the_read_card_s_badge_and_sentence_for_a_card_read_through_the_older_interface() {
        let speech = speech();
        let window = a_graphics_page(Opening::default(), 0);
        let head = head(&window);
        assert!(
            head.iter().any(|said| said == speech.read_only_tag()),
            "{head:?}"
        );
        let said = inside(&window, card(&window).rect);
        assert!(
            said.ends_with(&speech.card_fans_foot(1, CoolersStand::Read)),
            "{said}"
        );
    }
}

/// The page of the graphics in a processor (`--mock-graphics=integrated`)
/// pressed with the keyboard on the tests' window, its width the size the
/// window opens in and tall enough for the card's foot: the line of the
/// engines that rested, the chart's switch, and the sheet behind a mark in
/// the strip at the foot.
#[cfg(test)]
#[cfg(feature = "mock")]
mod keyed {
    use egui::accesskit::{Role, Toggled};
    use egui::{Key, Rect};
    use egui_kittest::kittest::Queryable;

    use crate::mock::address::{Address, GraphicsWord};
    use crate::testing::{Opening, Window};

    const RESTED: &str = "4 weitere ohne Last in der letzten Stunde";

    fn integrated() -> Window {
        let mut window = Opening::default()
            .address(Address {
                graphics: GraphicsWord::Integrated,
                ..Address::PLAIN
            })
            .page("hardware/gpu/0")
            .size(1240.0, 1400.0)
            .open();
        window.answer_from_mock();
        window
    }

    fn painted(window: &Window) -> String {
        window.texts().join(" ")
    }

    /// The chart's switch: which of its radios is checked.
    fn chosen(window: &Window) -> Vec<String> {
        window
            .find_all(Role::RadioButton)
            .into_iter()
            .filter(|radio| radio.toggled == Some(Toggled::True))
            .map(|radio| radio.name)
            .collect()
    }

    /// "opens that line with the keyboard, in the columns of the rows over
    /// it, and closes it again": Enter opens it with the four that rested
    /// reading nought, the keyboard stays on it and Tab goes on to the
    /// memory's first name; Space closes it.
    #[test]
    fn the_line_of_the_rested_engines_opens_with_the_keyboard_and_closes_again() {
        let mut window = integrated();
        assert_eq!(window.find(Role::Button, RESTED).expanded, Some(false));
        let closed = painted(&window);
        assert!(!closed.contains("Engine 1"), "{closed}");
        window.get_by_role_and_label(Role::Button, RESTED).focus();
        window.step();
        window.key(Key::Enter);
        let line = window.find(Role::Button, RESTED);
        assert_eq!(line.expanded, Some(true));
        assert!(line.focused, "{:?}", window.focused());
        let open = painted(&window);
        for name in ["Engine 1", "Video Decode 2", "Engine 4", "Video Encode"] {
            assert!(open.contains(name), "{name}: {open}");
        }
        window.key(Key::Tab);
        let next = window.focused().map(|on| on.name).unwrap_or_default();
        assert!(next.starts_with("Geteilter Speicher"), "{next}");
        window.get_by_role_and_label(Role::Button, RESTED).focus();
        window.step();
        window.key(Key::Space);
        assert_eq!(window.find(Role::Button, RESTED).expanded, Some(false));
        assert!(!painted(&window).contains("Engine 1"));
    }

    /// "has one chart, opened on the load, and its switch changes the
    /// reading and the axis": the readings of the row above in its order,
    /// the load chosen; the arrow moves along the switch and Enter chooses
    /// the power, whose legend says watts; the shared memory counts its
    /// axis in a unit named beside the heading, and the clock reads in MHz.
    #[test]
    fn the_chart_s_switch_changes_the_reading_with_the_keyboard_and_the_pointer() {
        let mut window = integrated();
        let radios: Vec<String> = window
            .find_all(Role::RadioButton)
            .into_iter()
            .map(|radio| radio.name)
            .filter(|name| {
                ["Auslastung", "Leistung", "Takt", "Geteilter Speicher"].contains(&name.as_str())
            })
            .collect();
        assert_eq!(
            radios,
            ["Auslastung", "Leistung", "Takt", "Geteilter Speicher"]
        );
        assert!(chosen(&window).contains(&"Auslastung".to_owned()));
        window
            .get_by_role_and_label(Role::RadioButton, "Auslastung")
            .focus();
        window.step();
        window.key(Key::ArrowRight);
        window.key(Key::Enter);
        window.run(2);
        let now = chosen(&window);
        assert!(now.contains(&"Leistung".to_owned()), "{now:?}");
        assert!(!now.contains(&"Auslastung".to_owned()), "{now:?}");
        let said = painted(&window);
        assert!(said.contains(" W"), "{said}");
        window.press(Role::RadioButton, "Geteilter Speicher");
        window.run(2);
        assert!(chosen(&window).contains(&"Geteilter Speicher".to_owned()));
        assert!(
            window.texts().iter().any(|text| text == "GiB"),
            "{}",
            painted(&window)
        );
        window.press(Role::RadioButton, "Takt");
        window.run(2);
        assert!(chosen(&window).contains(&"Takt".to_owned()));
        assert!(painted(&window).contains("MHz"), "{}", painted(&window));
    }

    /// "says at the foot what is looked up, and once what the unit does not
    /// report": the sentence about an interface behind its mark, a sheet
    /// that Escape closes; the identifier at the head's far end.
    #[test]
    fn the_foot_says_what_is_looked_up_with_the_sentence_behind_its_mark() {
        let mut window = integrated();
        let said = painted(&window);
        assert_eq!(
            said.to_lowercase().matches("nicht gemeldet").count(),
            1,
            "{said}"
        );
        assert!(said.contains("gpu/intel/0/…"), "{said}");
        let (_, label) = window
            .painted()
            .into_iter()
            .rfind(|(text, _)| text.to_lowercase().starts_with("auslastung, speicher"))
            .unwrap_or_else(|| panic!("the strip's entry in {said}"));
        let mark: Rect = window
            .find_all(Role::Button)
            .into_iter()
            .filter(|button| crate::testing::is_mark(&*window.state.speech, &button.name))
            .min_by(|a, b| {
                (a.rect.center() - label.right_center())
                    .length()
                    .total_cmp(&(b.rect.center() - label.right_center()).length())
            })
            .unwrap_or_else(|| panic!("the entry's mark"))
            .rect;
        window.press_at(mark.center());
        window.run(2);
        assert!(
            painted(&window).contains("Statistik des Windows-Grafikkerns"),
            "{}",
            painted(&window)
        );
        window.key(Key::Escape);
        window.run(2);
        assert!(!painted(&window).contains("Statistik des Windows-Grafikkerns"));
    }
}
