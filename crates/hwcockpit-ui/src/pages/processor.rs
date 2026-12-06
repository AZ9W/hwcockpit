// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The processor's page (ADR-0020, ADR-0049, ADR-0092).
//!
//! One device, in the form every page of this window has: the object's own
//! card first - its name and badges in the head (`head.rs`), the readings
//! somebody comes for in a row under it (`components/processor_key.rs`),
//! the groups of the cores across the whole of it with the switch over them
//! (`cores.rs`, `group.rs`, `band.rs`), the hour behind them (`history.rs`),
//! the NPU's load where the processor has one, what is looked up as a
//! quiet strip at the foot (`facts.rs`), and what the processor is in a
//! sheet behind a badge of the head (`particulars.rs`, ADR-0285) - and after that card, in the page's
//! twelve columns, the chiplets on AMD (`chiplets.rs`) and the programs that
//! use the processor most (F-033, ADR-0155).
//!
//! The groups are grouped by measurement and not by core, the rows inside
//! them in the processor's own order, identical in all of them (ADR-0049);
//! what a core *is* stands in the clock group's rows alone (ADR-0050). The
//! shape they are drawn in - rows or bands - is one choice for all of them,
//! read from `ui.json` as the window opens and stored at once when it
//! changes (`processor_groups`). The reckoning
//! is `processor.rs` at the crate's root; this module draws.
//!
//! Everything here is read; nothing on this page writes to the processor or
//! to the service. Without a connection the reading and the hour stop and
//! the page draws what the service said last, in the dimmer ink.
//!
//! Measured at 1240 by 760 on 2026-10-31: the
//! card's head 39.47 px with its border, the row of readings 130.41, the
//! groups' stage padded 10, 14 and 12 with the switch's row of 25.39 and
//! the groups 8 under it, the hour from its hairline padded 10 and 12, the
//! strip at the foot padded 8 and 14; a card of a third 12 px under the
//! processor's.

mod band;
// The page's cases that ask the drawn page, on the tests' window.
#[cfg(test)]
#[cfg(feature = "mock")]
mod cases;
mod chiplets;
mod cores;
pub(crate) mod facts;
mod group;
mod head;
mod history;
mod particulars;

use egui::{Rect, Ui, pos2, vec2};
use hwcockpit_ipc::{EmergencyInfo, ProcessorInfo};

use crate::charts::marks::Moment;
use crate::components::panel;
use crate::components::processor_key::{self, Place};
use crate::components::program_list::{self, Said};
use crate::emergency::{Hold, hold_of};
use crate::look::{self, Palette, SPACE, size};
use crate::model::Model;
use crate::pages::overview::figures::{Lookup, short};
use crate::pages::overview::head as card_head;
use crate::polled::Turn;
use crate::processor::{
    Chiplet, Drawn, Key, Reads, chiplets_of, drawn_of, nothing_to_control, nothing_to_move,
    power_moments_of, power_now_of,
};
use crate::shell::State;
use crate::shell::state::Keep;
use crate::shell::text::{Face, line_height, wrapped};
use crate::telemetry::{TelemetryShown, telemetry_shown_of};
use crate::words::{GroupShape, Words};

/// How many programs the card lists (`BUSY_ASKED`).
pub(crate) const BUSY_ASKED: u32 = 10;

/// The fields whose hours carry the power mode's switches (`MOMENTED`): the
/// clock, the temperature and the power - not the load, which the mode does
/// not set.
const MOMENTED: [&str; 3] = ["clock", "temperature", "power"];

/// What the processor's page keeps from frame to frame.
#[derive(Debug, Default)]
pub(crate) struct Processor {
    /// The shape the groups of the cores are drawn in.
    pub(crate) shape: GroupShape,
}

impl Processor {
    /// The page as the window opens, with the shape `ui.json` names:
    /// the rows for anything this build does not
    /// know.
    pub(crate) fn restored(stored: Option<&str>) -> Self {
        Self {
            shape: GroupShape::of_stored(stored),
        }
    }

    /// The shape chosen, drawn at once and stored (`remember`).
    pub(crate) fn choose(&mut self, shape: GroupShape) -> Option<Keep> {
        (self.shape != shape).then(|| {
            self.shape = shape;
            Keep::ProcessorGroups(shape)
        })
    }
}

/// What the page draws, worked out once per frame from the model.
pub(super) struct Seen {
    pub(super) cpu: ProcessorInfo,
    pub(super) emergency: Option<EmergencyInfo>,
    pub(super) hold: Option<Hold>,
    pub(super) unregulated: bool,
    pub(super) controllable: bool,
    /// The processor's reading now, if it is one.
    pub(super) value: Option<f64>,
    pub(super) drawn: Drawn,
    pub(super) chiplets: Vec<Chiplet>,
    pub(super) moments: Vec<Moment>,
    pub(super) power_now: Option<String>,
    pub(super) telemetry: Vec<TelemetryShown>,
}

impl Seen {
    /// What the model says of the processor; nothing where there is none.
    /// `span` is what the band of readings' small hours draw (ADR-0293).
    pub(super) fn of(model: &Model, span: u32, words: &dyn Words) -> Option<Self> {
        let info = model.info.as_ref()?;
        let cpu = info.processor.clone()?;
        let look = Lookup::of(model);
        let finite = |value: Option<f64>| value.filter(|value| value.is_finite());
        let now = |id: &str| finite(look.now(Some(id)));
        let name_of = |id: &str| {
            look.place(id)
                .and_then(|at| model.sensors.get(at))
                .map_or_else(|| short(id), |sensor| sensor.name.clone())
        };
        let samples_of = |id: &str| model.record.readings(id).spanned(span);
        let quality_of = |id: &str| look.quality(Some(id)).cloned();
        let reads = Reads {
            value: now(&cpu.sensor),
            watts: cpu.power.as_deref().and_then(now),
            now: &now,
            name_of: &name_of,
            samples_of: &samples_of,
            quality_of: &quality_of,
        };
        let drawn = drawn_of(&cpu, &reads, words);
        let prefix = cpu.sensor.split('/').take(2).collect::<Vec<_>>().join("/");
        Some(Self {
            emergency: info.emergency.clone(),
            hold: hold_of(model.status.as_ref()),
            unregulated: nothing_to_move(model.status.as_ref()),
            controllable: !nothing_to_control(model.status.as_ref()),
            value: reads.value,
            chiplets: chiplets_of(&cpu, &now, &name_of),
            moments: power_moments_of(info.power_plan.as_ref(), words),
            power_now: power_now_of(info.power_plan.as_ref(), words),
            telemetry: telemetry_shown_of(
                cpu.telemetry.as_ref(),
                &prefix,
                &model.sensors,
                &now,
                words,
            ),
            drawn,
            cpu,
        })
    }
}

/// Draws the page in its column, from its top - under the title the frame
/// drew; says how tall it came out.
pub(crate) fn show(ui: &Ui, column: Rect, model: &Model, state: &mut State) -> f32 {
    let base = state.palette();
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let heading = (size::GAUGE * 1.25 * 64.0).floor() / 64.0;
    let top = column.min.y + heading + look::GAP;
    let small = state.spans.shown(
        crate::charts::spans::key::PROCESSOR_SMALL,
        crate::charts::spans::kept_of(model),
    );
    let Some(seen) = Seen::of(model, small, words) else {
        return heading + look::GAP + empty(ui, column, top, model, &base, words);
    };
    let palette = if model.connected {
        base
    } else {
        Palette {
            ink: base.ink_dim,
            ..base
        }
    };
    let now = model.clock.now_ms();
    let card = Rect::from_min_size(pos2(column.min.x, top), vec2(column.width(), 0.0));
    let height = processor_card(ui, card, model, &seen, now, &palette, words, state);
    let mut y = top + height + look::GAP;

    // The cards of a third, placed in the twelve columns four wide each,
    // side by side and filled densely.
    let span = third(column.width());
    let mut x = column.min.x;
    let mut row = 0.0_f32;
    let mut cards: Vec<Card> = Vec::new();
    if !seen.chiplets.is_empty() {
        cards.push(Card::Chiplets);
    }
    cards.push(Card::Busy);
    for card in cards {
        if x + span > column.max.x + 0.5 {
            x = column.min.x;
            y += row + look::GAP;
            row = 0.0;
        }
        let rect = Rect::from_min_size(pos2(x, y), vec2(span, 0.0));
        let tall = match card {
            Card::Chiplets => chiplets::show(ui, rect, &seen.chiplets, &palette, words, state),
            Card::Busy => busy(ui, rect, model, &palette, words, state),
        };
        row = row.max(tall);
        x += span + look::GAP;
    }
    y += row;
    y - column.min.y
}

/// The cards placed in the twelve columns after the processor's.
enum Card {
    Chiplets,
    Busy,
}

/// How wide a card of a third is: the whole page under 600 px, half of it to
/// 960, a third from there.
fn third(page: f32) -> f32 {
    let track = (page - 11.0 * look::GAP) / 12.0;
    let span = if page >= 960.0 {
        4.0
    } else if page >= 600.0 {
        6.0
    } else {
        12.0
    };
    span * track + (span - 1.0) * look::GAP
}

/// The page without a processor, and why: nothing heard
/// yet, nobody to hear, or a service that cannot read the temperature.
fn empty(
    ui: &Ui,
    column: Rect,
    top: f32,
    model: &Model,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let said = if model.connection.is_none() {
        words.loading()
    } else if !model.connected {
        words.no_layout_offline()
    } else {
        words.processor_unreadable()
    };
    let painter = ui.painter();
    let line = line_height(size::BODY);
    let pad = SPACE[5];
    let lines = wrapped(
        painter,
        said,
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

/// The processor's card: the head, the row of readings, the groups, the
/// hour, the NPU's field and the strip at the foot. Says how tall it came
/// out, its frame included.
#[expect(
    clippy::too_many_arguments,
    reason = "the card's place, what it draws and the frame's state"
)]
fn processor_card(
    ui: &Ui,
    card: Rect,
    model: &Model,
    seen: &Seen,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let ground = panel::ground(ui);
    let id = egui::Id::NULL.with("processor");
    let inner = Rect::from_min_size(card.min + vec2(1.0, 1.0), vec2(card.width() - 2.0, 0.0));
    let mut y = inner.min.y;
    y += head::show(ui, id.with("head"), inner, seen, palette, words, state);
    // The label of the band of readings' small hours (ADR-0293).
    y += crate::components::span_label::small_row(
        ui,
        id.with("small"),
        crate::charts::spans::key::PROCESSOR_SMALL,
        inner.min.x,
        inner.width(),
        SPACE[6],
        y,
        crate::charts::spans::kept_of(model),
        palette,
        state,
        words,
    );
    y += keys(
        ui,
        id.with("keys"),
        inner.min.x,
        inner.width(),
        y,
        seen,
        now,
        palette,
        words,
        state,
    );
    let mut processor = std::mem::take(&mut state.processor);
    y += cores::show(
        ui,
        id.with("cores"),
        inner.min.x,
        inner.width(),
        y,
        &seen.drawn.groups,
        &mut processor,
        palette,
        words,
        state,
    );
    state.processor = processor;
    y += history::show(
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
    if let Some(npu) = &seen.drawn.npu {
        y += npu_part(
            ui,
            id.with("npu"),
            inner.min.x,
            inner.width(),
            y,
            npu,
            now,
            palette,
            words,
            state,
        );
    }
    y += facts::show(
        ui,
        id.with("facts"),
        inner.min.x,
        inner.width(),
        y,
        seen,
        palette,
        words,
        state,
    );
    let height = y + 1.0 - card.min.y;
    let whole = Rect::from_min_size(card.min, vec2(card.width(), height));
    panel::frame(ui, ground, whole, palette);
    // A region named by the processor's heading.
    region(ui, id.with("card"), &seen.cpu.brand, whole);
    height
}

/// The row of readings under the head, as
/// `components/processor_key.rs` lays a row out; the power mode's moments
/// on the fields it sets. Says how tall it came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the row's place, what it draws and the frame's state"
)]
fn keys(
    ui: &Ui,
    id: egui::Id,
    left: f32,
    width: f32,
    top: f32,
    seen: &Seen,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    processor_key::row(
        ui,
        id,
        Rect::from_min_size(pos2(left, top), vec2(width, 0.0)),
        &seen.drawn.keys,
        &seen.moments,
        &MOMENTED,
        now,
        palette,
        words,
        state,
    )
}

/// The NPU's field in a band of its own: as wide as a field of
/// the row, in the tracks it lays its fields in, under a hairline. Says how
/// tall it came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the band's place, its field and the frame's state"
)]
fn npu_part(
    ui: &Ui,
    id: egui::Id,
    left: f32,
    width: f32,
    top: f32,
    key: &Key,
    now: u64,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    painter.rect_filled(
        crate::shell::snapped(ui, Rect::from_min_size(pos2(left, top), vec2(width, 1.0))),
        0.0,
        palette.line_soft,
    );
    let least = processor_key::LEAST.max((width - 3.0) / 4.0);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a handful of tracks"
    )]
    let fit = (((width + 1.0) / (least + 1.0)).floor() as usize).max(1);
    #[expect(clippy::cast_precision_loss, reason = "a handful of tracks")]
    let wide = (width - (fit as f32 - 1.0)) / fit as f32;
    let face = processor_key::face_height(painter, wide, key, now, palette, words);
    let chart = processor_key::chart_height(painter, wide, key, palette);
    processor_key::show(
        ui,
        id,
        Place {
            rect: Rect::from_min_size(pos2(left, top + 1.0), vec2(wide, face + chart)),
            face,
        },
        key,
        &[],
        now,
        palette,
        words,
        state,
    );
    1.0 + face + chart
}

/// The programs that use the processor most (ADR-0155): a card of its own,
/// its scale as the remark at the far end with what the figure is behind
/// it, the rows asked for every five seconds while the page is drawn.
/// Says how tall it came out.
fn busy(
    ui: &Ui,
    rect: Rect,
    model: &Model,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let id = egui::Id::NULL.with("processor-busy");
    let turn = Turn {
        now: state.now,
        connected: model.connected,
        renewed: model.layout.as_ref().map(|layout| layout.layout),
        hidden: state.hidden,
    };
    let (answer, answered) = state.inventory.busy(turn, &mut state.requests);
    let shown = program_list::busy_shown(
        answer,
        answered,
        model.connected,
        BUSY_ASKED as usize,
        words,
    );
    let ground = panel::ground(ui);
    let inner = Rect::from_min_size(rect.min + vec2(1.0, 1.0), vec2(rect.width() - 2.0, 0.0));
    let placed = card_head::show(
        ui,
        id.with("head"),
        inner,
        &card_head::Head {
            name: words.busy_head(),
            // A list of programs, about no device and no sensor: the load's
            // glyph, as each figure is the share of the processor's time a
            // program takes.
            glyph: crate::pages::sensors::glyphs::of_kind("load"),
            aside: Some(words.busy_scale()),
            why: Some(words.busy_scale_why()),
            // The card's heading.
            heading: Some(2),
            ..card_head::Head::default()
        },
        palette,
        state,
    );
    // The rows held off the frame as the head is.
    let body = Rect::from_min_size(
        pos2(
            inner.min.x + SPACE[6],
            inner.min.y + placed.height + SPACE[5],
        ),
        vec2(inner.width() - 2.0 * SPACE[6], 0.0),
    );
    let list = program_list::show(
        ui,
        id.with("list"),
        body,
        &shown,
        None,
        None::<&Said>,
        palette,
        words,
        state,
    );
    // Named by the card's heading, as the list draws none of its own; a
    // list only where there are rows - in their place the sentence is a
    // paragraph.
    if matches!(shown, program_list::Shown::Rows(_)) {
        program_list::named(
            ui,
            id.with("list"),
            Rect::from_min_size(body.min, vec2(body.width(), list)),
            words.busy_head(),
        );
    }
    let height = 1.0 + placed.height + SPACE[5] + list + SPACE[6] + 1.0;
    let whole = Rect::from_min_size(rect.min, vec2(rect.width(), height));
    panel::frame(ui, ground, whole, palette);
    // A card of a third, a region named by its heading.
    region(ui, id.with("card"), words.busy_head(), whole);
    height
}

/// A card of the page as a region named by its heading, what is drawn in it
/// under it, in sight or scrolled out of it.
pub(super) fn region(ui: &Ui, id: egui::Id, name: &str, rect: Rect) {
    crate::shell::access::Told::new(egui::Role::Region)
        .named(name)
        .container()
        .keeps_texts()
        .at(ui, id, rect);
}

#[cfg(test)]
mod tests {
    //! What the page derives: the badge's four states, the shape and its keeping, the
    //! programs' card, the row of readings' tracks and the cards of a third;
    //! and against the made-up service, what each of its processors brings.

    use hwcockpit_ipc::{ProgramBusy, ProgramsBusy};
    use serde_json::json;

    use super::head::{Stand, stand_of};
    use super::*;
    use crate::inventory::Busy;
    use crate::preferences::Preferences;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    /// A page with a processor at `value`, a rule entering at 105, held as
    /// `hold` says, with nothing regulated where `unregulated`.
    fn seen(value: Option<f64>, hold: Option<Hold>, unregulated: bool) -> Seen {
        let cpu: ProcessorInfo = serde_json::from_value(json!({
            "vendor": "intel", "brand": "Core", "family": 6, "model": 58,
            "sensor": "cpu/0/temp/package", "reading": "package",
            "module": { "name": "IntelMSR", "release": "PawnIO.Modules 0.2.3" },
        }))
        .unwrap_or_else(|error| panic!("{error}"));
        let emergency: EmergencyInfo = serde_json::from_value(json!({
            "sources": ["cpu/0/temp/package"],
            "enter_celsius": 105, "exit_celsius": 95, "hold_s": 10, "basis": "near_limit",
        }))
        .unwrap_or_else(|error| panic!("{error}"));
        Seen {
            cpu,
            emergency: Some(emergency),
            hold,
            unregulated,
            controllable: true,
            value,
            drawn: Drawn::default(),
            chiplets: Vec::new(),
            moments: Vec::new(),
            power_now: None,
            telemetry: Vec::new(),
        }
    }

    #[test]
    fn the_badge_says_how_far_the_rule_is_and_how_it_holds() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        // Under the threshold: the distance, all is well, whatever is
        // regulated.
        for unregulated in [false, true] {
            assert_eq!(
                stand_of(&seen(Some(45.0), None, unregulated), words),
                Some((Stand::Calm, words.below_the_rule(60.0)))
            );
        }
        // At the threshold where something is regulated: hot.
        assert_eq!(
            stand_of(&seen(Some(106.0), None, false), words).map(|(stand, _)| stand),
            Some(Stand::Hot)
        );
        // At the threshold where nothing is regulated: a notice, in the
        // distance's own words.
        assert_eq!(
            stand_of(&seen(Some(106.0), None, true), words),
            Some((Stand::Early, words.below_the_rule(-1.0)))
        );
        // The rule holds with nothing to move: the state's name, whatever the
        // reading, and with none.
        for value in [Some(106.0), Some(90.0), None] {
            assert_eq!(
                stand_of(&seen(value, Some(Hold::Nothing), true), words),
                Some((Stand::Quiet, words.at_emergency_threshold().to_owned()))
            );
        }
        // An emergency the moment an output is held, whatever was said of
        // what is regulated.
        for unregulated in [false, true] {
            assert_eq!(
                stand_of(&seen(Some(90.0), Some(Hold::Outputs), unregulated), words)
                    .map(|(stand, _)| stand),
                Some(Stand::Hot)
            );
        }
        // No reading, or no rule: no badge.
        assert_eq!(stand_of(&seen(None, None, false), words), None);
        let mut unarmed = seen(Some(45.0), None, false);
        unarmed.emergency = None;
        assert_eq!(stand_of(&unarmed, words), None);
    }

    #[test]
    fn the_shape_is_read_from_ui_json_and_stored_when_chosen() {
        assert_eq!(Processor::restored(None).shape, GroupShape::Rows);
        assert_eq!(Processor::restored(Some("bands")).shape, GroupShape::Bands);
        assert_eq!(Processor::restored(Some("columns")).shape, GroupShape::Rows);
        let mut page = Processor::restored(None);
        assert_eq!(page.choose(GroupShape::Rows), None);
        let keep = page.choose(GroupShape::Bands);
        assert_eq!(keep, Some(Keep::ProcessorGroups(GroupShape::Bands)));
        assert_eq!(page.shape, GroupShape::Bands);
        let mut stored = Preferences::default();
        if let Some(keep) = keep {
            keep.apply(&mut stored);
        }
        assert_eq!(stored.processor_groups.as_deref(), Some("bands"));
        let state = State::from_preferences(&stored);
        assert_eq!(state.processor.shape, GroupShape::Bands);
    }

    #[test]
    fn the_fields_and_the_cards_take_the_page_s_width() {
        // Four fields of 243 in 975, one-pixel gaps between them.
        let (abreast, wide) = processor_key::tracks(975.0, 4);
        assert_eq!(abreast, 4);
        assert!((wide - 243.0).abs() < 1e-3);
        // Fewer fit than there are: they wrap.
        assert_eq!(processor_key::tracks(400.0, 4).0, 2);
        assert_eq!(processor_key::tracks(100.0, 4).0, 1);
        // A card of a third from 960 px, a half from 600, the whole below.
        assert!((third(977.0) - 317.666_67).abs() < 1e-3);
        assert!((third(700.0) - 344.0).abs() < 1e-3);
        assert!((third(500.0) - 500.0).abs() < 1e-3);
    }

    #[test]
    fn the_programs_card_measures_first_and_lists_at_the_next_answer() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let measuring = Busy::Listed(ProgramsBusy {
            programs: Vec::new(),
            measuring: true,
            why: None,
        });
        assert_eq!(
            program_list::busy_shown(&measuring, true, true, 10, words),
            program_list::Shown::Measuring
        );
        let listed = Busy::Listed(ProgramsBusy {
            programs: (0..12)
                .map(|at| ProgramBusy {
                    name: format!("p{at}.exe"),
                    processes: if at == 0 { 3 } else { 1 },
                    share: 50.0 - f64::from(at),
                })
                .collect(),
            measuring: false,
            why: None,
        });
        let program_list::Shown::Rows(rows) =
            program_list::busy_shown(&listed, true, true, BUSY_ASKED as usize, words)
        else {
            panic!("rows");
        };
        assert_eq!(rows.len(), 10);
        assert_eq!(
            rows[0].figure,
            crate::processor::said(Some(50.0), "load", words)
        );
        assert_eq!(rows[0].share, Some(50.0));
        assert_eq!(rows[0].processes, Some(words.programs_processes(3)));
        assert_eq!(rows[1].processes, None);
        assert_eq!(
            program_list::busy_shown(&Busy::NotKnown, true, true, 10, words),
            program_list::Shown::Older
        );
        assert_eq!(
            program_list::busy_shown(&Busy::Unanswered, false, true, 10, words),
            program_list::Shown::Loading
        );
    }

    /// What the made-up service's page says at the shots' second.
    #[cfg(feature = "mock")]
    fn made_up(address: crate::mock::address::Address) -> Seen {
        let speech = speech();
        let model = crate::mock::model_at("2026-10-12T07:06:00Z", 5, 100, address, &*speech)
            .unwrap_or_else(|| panic!("the made-up service answers"));
        Seen::of(&model, 60, &*speech).unwrap_or_else(|| panic!("a processor"))
    }

    #[cfg(feature = "mock")]
    #[test]
    fn each_made_up_processor_brings_what_its_page_draws() {
        use crate::mock::address::{Address, CpuWord, PowerWord, TelemetryWord};

        let intel = made_up(Address::PLAIN);
        assert_eq!(
            intel
                .drawn
                .groups
                .iter()
                .map(|group| group.key)
                .collect::<Vec<_>>(),
            ["temperature", "clock", "load", "voltage"]
        );
        assert!(intel.chiplets.is_empty() && intel.telemetry.is_empty());
        assert!(intel.drawn.npu.is_none());
        assert!(intel.drawn.limited.is_some());

        let amd = made_up(Address {
            cpu: CpuWord::Amd,
            ..Address::PLAIN
        });
        assert_eq!(
            amd.drawn
                .groups
                .iter()
                .map(|group| group.key)
                .collect::<Vec<_>>(),
            ["power", "clock", "load", "voltage"]
        );
        assert_eq!(amd.chiplets.len(), 1);
        assert_eq!(amd.drawn.regulators.len(), 2);
        assert_eq!(amd.drawn.smu, Vec::new());

        let i9 = made_up(Address {
            cpu: CpuWord::I9,
            ..Address::PLAIN
        });
        let clock = i9
            .drawn
            .groups
            .iter()
            .find(|group| group.key == "clock")
            .unwrap_or_else(|| panic!("a clock group"));
        assert_eq!(clock.rows.len(), 16);
        assert!(clock.rows.iter().all(|row| row.grade.is_some()));

        let mtl = made_up(Address {
            telemetry: TelemetryWord::Mtl,
            ..Address::PLAIN
        });
        assert!(mtl.drawn.npu.is_some());
        assert_eq!(mtl.telemetry.len(), 11);

        let plain = made_up(Address::PLAIN);
        let switches = made_up(Address {
            power: PowerWord::Switches,
            ..Address::PLAIN
        });
        assert!(switches.moments.len() > plain.moments.len());
        assert!(switches.power_now.is_some());
    }
}

#[cfg(test)]
#[cfg(feature = "mock")]
mod pressed {
    //! The page's choice and tips, pressed and pointed at through egui's own
    //! input.

    use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};

    use crate::mock::address::Address;
    use crate::preferences::Preferences;
    use crate::shell::{State, Window};
    use crate::words::locale::Locale;
    use crate::words::{GroupShape, Speech};

    /// The window at 1240 by 760, on the processor's page, run for one frame
    /// with `events`.
    fn frame(
        ctx: &egui::Context,
        model: &crate::model::Model,
        state: &mut State,
        time: f64,
        events: Vec<Event>,
    ) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1240.0, 760.0))),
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

    #[test]
    fn a_press_on_the_switch_draws_the_bands_and_stores_them() {
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let model = crate::mock::model_at("2026-10-12T07:06:00Z", 5, 100, Address::PLAIN, &*speech)
            .unwrap_or_else(|| panic!("the made-up service answers"));
        let mut state = State::from_preferences(&Preferences {
            last_page: Some("#/hardware/cpu".to_owned()),
            ..Preferences::default()
        });
        state.speech = speech;
        let ctx = egui::Context::default();
        crate::look::apply(&ctx, true);
        frame(&ctx, &model, &mut state, 1.0, Vec::new());
        frame(&ctx, &model, &mut state, 1.1, Vec::new());
        // Over a core's row and the throttling point's line first, whose
        // readings open as tips, then to the switch.
        frame(
            &ctx,
            &model,
            &mut state,
            1.15,
            vec![Event::PointerMoved(pos2(500.0, 475.0))],
        );
        frame(
            &ctx,
            &model,
            &mut state,
            1.17,
            vec![Event::PointerMoved(pos2(619.0, 500.0))],
        );
        let bands = pos2(1165.0, 334.0);
        frame(
            &ctx,
            &model,
            &mut state,
            1.2,
            vec![Event::PointerMoved(bands)],
        );
        frame(&ctx, &model, &mut state, 1.3, vec![press(bands, true)]);
        frame(&ctx, &model, &mut state, 1.4, vec![press(bands, false)]);
        frame(&ctx, &model, &mut state, 1.5, Vec::new());
        assert_eq!(state.processor.shape, GroupShape::Bands);
        let mut stored = Preferences::default();
        for keep in state.take_kept() {
            keep.apply(&mut stored);
        }
        assert_eq!(stored.processor_groups.as_deref(), Some("bands"));
    }
}
