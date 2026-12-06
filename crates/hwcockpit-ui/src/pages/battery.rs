// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The machine's batteries (ADR-0186), in the form of
//! `docs/04-design/page-layout.md` and in the network page's
//! (`pages/network/parts.rs`).
//!
//! **One card per battery the service reads**: a head that names it -
//! "Akku", or "Akku 1", "Akku 2" with the front of its identifiers at the
//! far end where there are several -; the row of readings somebody comes
//! for - how full it is with its bar and what it does, at what rate, and
//! for how long still, as many as the battery delivers -; everything else
//! in rows, flowing into columns (`components/field.rs`); the hour of the
//! level and of the rate, each on a chart of its own, a share and watts
//! sharing no axis; and a foot that says how old any of it can be. What the
//! page says of a battery is `battery_view` (`crate::battery`), which the
//! overview's card reads as well.
//!
//! **One column, not two** (`page-layout.md`, 9): the surface on the left
//! would be one bar, and a bar under its figure says all it has to.
//!
//! Everything here is read; nothing of the battery is ever written
//! (ADR-0186).
//!
//! **Not built yet:** the cards' names as landmarks for a screen reader where
//! they tell one card from another; and the colours of a window in forced
//! colours.
//!
//! The measures at 1240 and 1700 by 1400: the card 12 px under the title, its head 39.30 px, the
//! readings 133.86 with the line under them, three of 324.33 abreast, a
//! row of the list 72.81 with a value in two lines and 43.52 at the foot of
//! a column, a chart's block 225.91 with a condensed hour's caption, 12
//! between the two, the foot 37.80.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{Id, Painter, Rect, Ui, pos2, vec2};
use hwcockpit_ipc::BatteryInfo;

use crate::battery::{BatteryView, batteries_of, battery_views};
use crate::charts::chart::Chart;
use crate::charts::history::{Line, min_span};
use crate::charts::spans::{cut, kept_of, key};
use crate::components::field;
use crate::components::panel;
use crate::components::span_label;
use crate::components::tag::Tag;
use crate::look::{self, Palette, SPACE, size};
use crate::model::Model;
use crate::pages::network::parts::{
    self, Big, HERO_BOTTOM, HERO_SIDE, HERO_TOP, Sub, TRACK, hero_tracks, note_line, notes,
};
use crate::pages::overview::figures::Lookup;
use crate::pages::overview::head::{self, Head};
use crate::shell::State;
use crate::shell::route::Page;
use crate::shell::snapped;
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::words::Words;

/// The gap between a reading's parts (4 px), and the margin
/// over the bar and over the state (4 px).
const HERO_GAP: f32 = SPACE[1];
const HERO_MARGIN: f32 = SPACE[1];

/// The gap between the state and the battery's own "critical" (6 px).
const STATE_GAP: f32 = SPACE[2];

/// The rows' padding (10 px above, 14 px beside,
/// 12 px below) and the gap before the relative battery's sentence
/// (8 px).
const SIDE_TOP: f32 = SPACE[4];
const SIDE_SIDE: f32 = SPACE[6];
const SIDE_BOTTOM: f32 = SPACE[5];
const SIDE_GAP: f32 = SPACE[3];

/// The hour's padding (10 px above, 12 px below), the gap between its
/// two charts (12 px), a chart's parts' gap (8 px), and the inset of its heading and note (14 px).
const HOUR_TOP: f32 = SPACE[4];
const HOUR_BOTTOM: f32 = SPACE[5];
const HOUR_GAP: f32 = SPACE[5];
const BLOCK_GAP: f32 = SPACE[3];
const HOUR_INSET: f32 = SPACE[6];

/// The caption of a condensed hour: 12 px in, the block's gap above
/// it and 8 px of room under it.
const FOOT: (f32, f32, f32) = (SPACE[5], BLOCK_GAP, SPACE[3]);

/// The level's chart runs from nothing to a full charge (`LEVEL_RANGE`): a
/// level is a share with two fixed ends, and an hour on mains at 99 % drawn
/// across the whole height would look like a discharge.
const LEVEL_RANGE: (f64, f64) = (0.0, 100.0);

/// How much of the bar the level fills, in per cent (`filled`): the reading
/// held to the bar's two ends; the figure says it as it came.
fn filled(level: f64) -> f64 {
    level.clamp(0.0, 100.0)
}

/// The lines of one battery's two charts (`Charted`): the level's in the first
/// step of the palette, the rate's in the second, and no rate's for a relative
/// battery (ADR-0186).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Charted {
    level: Vec<Line>,
    rate: Option<Vec<Line>>,
}

/// The lines of a battery's charts. A window drawn anew every frame keeps
/// nothing, and makes them where they are drawn.
fn charted_of(battery: &BatteryInfo, words: &dyn Words) -> Charted {
    let ids = crate::battery::battery_sensors(&battery.prefix);
    let line = |id: String, name: &str, slot| {
        vec![Line {
            id,
            name: name.to_owned(),
            slot,
            uncoloured: false,
        }]
    };
    Charted {
        level: line(ids.level, words.battery_history_level(), 1),
        rate: (!battery.relative).then(|| line(ids.rate, words.battery_history_rate(), 2)),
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
    let batteries = batteries_of(model.info.as_ref());
    if batteries.is_empty() {
        let said = absence(model, words);
        return heading + look::GAP + panel::sentence(ui, column, top, said, &base);
    }
    // Without a connection the readings and the hour stop, and what is on
    // screen is what the service said last: the whole page dims.
    let palette = if model.connected {
        base
    } else {
        Palette {
            ink: base.ink_dim,
            ..base
        }
    };
    let look = Lookup::of(model);
    let views = battery_views(batteries, |id| look.now(Some(id)), words);
    let several = views.len() > 1;
    let mut y = top;
    for (index, (view, battery)) in views.iter().zip(batteries).enumerate() {
        if index > 0 {
            y += look::GAP;
        }
        let place = Rect::from_min_size(pos2(column.min.x, y), vec2(column.width(), 0.0));
        y += card_of(
            ui,
            Id::NULL.with(("battery", &view.prefix)),
            place,
            model,
            (view, &charted_of(battery, words)),
            several,
            &palette,
            words,
            state,
        );
    }
    heading + look::GAP + (y - top)
}

/// Why there is no battery to show, said first: nothing heard yet, nobody
/// to hear, or a service that reads none, as on a desktop.
fn absence(model: &Model, words: &dyn Words) -> &'static str {
    if model.connection.is_none() {
        words.loading()
    } else if !model.connected {
        words.no_layout_offline()
    } else {
        words.battery_none()
    }
}

/// One battery's card, its frame included; says how tall it came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the card's place, what it draws and the frame's state"
)]
fn card_of(
    ui: &Ui,
    id: Id,
    place: Rect,
    model: &Model,
    (view, charted): (&BatteryView, &Charted),
    several: bool,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let ground = panel::ground(ui);
    let inner = Rect::from_min_size(place.min + vec2(1.0, 1.0), vec2(place.width() - 2.0, 0.0));
    let mut y = inner.min.y;
    y += head::show(
        ui,
        id.with("head"),
        inner,
        &Head {
            name: &view.title,
            // A battery's own card: the side bar's glyph of its page.
            glyph: Some(Page::Battery.glyph()),
            // Which battery this is, where there are several: the front of
            // its sensors' identifiers, as the sensors page names them.
            aside: several.then_some(view.prefix.as_str()),
            ..Head::default()
        },
        palette,
        state,
    )
    .height;
    y += heroes(ui, id.with("heroes"), inner, y, view, palette, words, state);
    y += side(ui, id.with("rows"), inner, y, view, palette, state);
    y += hour(
        ui,
        id.with("hour"),
        model,
        inner,
        y,
        view,
        charted,
        palette,
        words,
        state,
    );
    y += parts::foot(
        ui,
        inner.min.x,
        inner.width(),
        y,
        words.battery_foot(),
        palette,
    );
    let height = y + 1.0 - place.min.y;
    panel::frame(
        ui,
        ground,
        Rect::from_min_size(place.min, vec2(place.width(), height)),
        palette,
    );
    height
}

/// One of the readings as the row draws it.
enum Hero<'a> {
    /// How full it is: the figure, its bar and its scale, what it does.
    Level,
    /// The rate or the time left, said in words.
    Said(&'a str, Option<usize>, &'a str),
}

fn heroes_of<'a>(view: &'a BatteryView, words: &'a dyn Words) -> Vec<Hero<'a>> {
    let mut heroes = vec![Hero::Level];
    if let Some(rate) = &view.rate {
        heroes.push(Hero::Said(words.battery_rate(), Some(2), rate));
    }
    if let Some(remaining) = &view.remaining {
        heroes.push(Hero::Said(words.battery_remaining(), None, remaining));
    }
    heroes
}

/// The line of words a reading is said in (`size::GAUGE`, line height
/// 1.3).
fn said_line() -> f32 {
    (size::GAUGE * 1.3 * 64.0).floor() / 64.0
}

fn said_lines(painter: &Painter, said: &str, width: f32, palette: &Palette) -> Vec<Text> {
    wrapped(
        painter,
        said,
        Face::Body,
        size::GAUGE,
        palette.ink,
        width,
        0.0,
    )
}

fn big_of(painter: &Painter, view: &BatteryView, palette: &Palette, words: &dyn Words) -> Big {
    Big::new(
        painter,
        &words.reading(view.fill, "level"),
        &view
            .fill
            .map_or_else(String::new, |_| words.unit("level", None)),
        view.fill.is_none(),
        palette,
    )
}

/// What the battery does, and "Kritisch" beside it where its own hardware
/// says so: the words, the tag, and how far the row reaches over
/// and under its baseline.
fn state_of(
    painter: &Painter,
    view: &BatteryView,
    palette: &Palette,
) -> (Text, Option<Tag>, f32, f32) {
    let line = line_height(size::BODY);
    let text = Text::new(
        painter,
        &view.state,
        Face::Body,
        size::BODY,
        0.0,
        palette.ink_dim,
    );
    let tag = view
        .critical
        .as_deref()
        .map(|critical| Tag::new(painter, critical, palette.bad, palette.line));
    let mut above = text.baseline_in(line);
    let mut below = line - above;
    if let Some(tag) = &tag {
        above = above.max(tag.baseline());
        below = below.max(tag.height() - tag.baseline());
    }
    (text, tag, above, below)
}

/// How tall a reading comes out at `width`, its padding included.
fn hero_height(
    painter: &Painter,
    width: f32,
    hero: &Hero<'_>,
    view: &BatteryView,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let inner = width - 2.0 * HERO_SIDE;
    let content = match hero {
        Hero::Level => {
            let bar = if view.fill.is_some() {
                #[expect(clippy::cast_precision_loss, reason = "a line or two")]
                let lines = notes(painter, words.battery_scale(), inner, palette).len() as f32;
                HERO_GAP + HERO_MARGIN + TRACK + HERO_GAP + lines * note_line()
            } else {
                0.0
            };
            let (_, _, above, below) = state_of(painter, view, palette);
            big_of(painter, view, palette, words).height()
                + bar
                + HERO_GAP
                + HERO_MARGIN
                + above
                + below
        }
        Hero::Said(_, _, said) => {
            #[expect(clippy::cast_precision_loss, reason = "a line or two")]
            let lines = said_lines(painter, said, inner, palette).len() as f32;
            lines * said_line()
        }
    };
    HERO_TOP + parts::label_height() + HERO_GAP + content + HERO_BOTTOM
}

/// The row of readings: as many abreast as fit, one pixel apart.
/// Says how tall it came out, the line under it included.
#[expect(
    clippy::too_many_arguments,
    reason = "the row's place, what it draws and the frame's state"
)]
fn heroes(
    ui: &Ui,
    id: Id,
    inner: Rect,
    top: f32,
    view: &BatteryView,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter().clone();
    let heroes = heroes_of(view, words);
    let (abreast, wide) = hero_tracks(inner.width(), heroes.len());
    let rows: Vec<f32> = heroes
        .chunks(abreast)
        .map(|row| {
            row.iter()
                .map(|hero| hero_height(&painter, wide, hero, view, palette, words))
                .fold(0.0, f32::max)
        })
        .collect();
    let total = parts::heroes_ground(
        ui,
        inner.min.x,
        top,
        inner.width(),
        abreast,
        wide,
        heroes.len(),
        &rows,
        palette,
    );
    let width = wide - 2.0 * HERO_SIDE;
    for (index, hero) in heroes.iter().enumerate() {
        let (row, column) = (index / abreast, index % abreast);
        #[expect(clippy::cast_precision_loss, reason = "a row or two")]
        let row_top = top + rows[..row].iter().sum::<f32>() + row as f32;
        #[expect(clippy::cast_precision_loss, reason = "a handful of tracks")]
        let x = inner.min.x + column as f32 * (wide + 1.0) + HERO_SIDE;
        let mut y = row_top + HERO_TOP;
        match hero {
            Hero::Level => {
                parts::label(&painter, x, y, words.battery_level(), Some(1), palette);
                y += parts::label_height() + HERO_GAP;
                let big = big_of(&painter, view, palette, words);
                big.paint(&painter, x, y);
                y += big.height();
                if let Some(fill) = view.fill {
                    // A picture of the figure above it; its scale under it.
                    y += HERO_GAP + HERO_MARGIN;
                    parts::track(
                        ui,
                        x,
                        y,
                        width,
                        Some(filled(fill)),
                        palette.series[0],
                        palette,
                    );
                    y += TRACK + HERO_GAP;
                    let said = notes(&painter, words.battery_scale(), width, palette);
                    y += parts::paint_lines(&painter, &said, x, y, note_line());
                }
                y += HERO_GAP + HERO_MARGIN;
                let (text, tag, above, _) = state_of(&painter, view, palette);
                text.paint_on_baseline(&painter, x, y + above);
                if let Some(tag) = &tag {
                    tag.show(
                        ui,
                        id.with(("critical", index)),
                        pos2(x + text.width() + STATE_GAP, y + above - tag.baseline()),
                        None,
                        palette,
                        state,
                    );
                }
            }
            Hero::Said(name, slot, said) => {
                parts::label(&painter, x, y, name, *slot, palette);
                y += parts::label_height() + HERO_GAP;
                let lines = said_lines(&painter, said, width, palette);
                parts::paint_lines(&painter, &lines, x, y, said_line());
            }
        }
    }
    total
}

/// Everything else the service has about the battery, in rows,
/// and why a relative battery has no watt-hours and no rate. Says how tall
/// it came out, its padding included.
fn side(
    ui: &Ui,
    id: Id,
    inner: Rect,
    top: f32,
    view: &BatteryView,
    palette: &Palette,
    state: &mut State,
) -> f32 {
    let painter = ui.painter().clone();
    let x = inner.min.x + SIDE_SIDE;
    let width = inner.width() - 2.0 * SIDE_SIDE;
    let (_, wide) = field::columns(width, view.rows.len());
    let values: Vec<Vec<Text>> = view
        .rows
        .iter()
        .map(|row| field::text_lines(&painter, &row.value, wide, palette))
        .collect();
    let heights: Vec<f32> = values
        .iter()
        .zip(&view.rows)
        .map(|(lines, row)| field::text_height(lines, row.why))
        .collect();
    let mut y = top + SIDE_TOP;
    let laid = field::lay(x, y, width, &heights);
    let labels: Vec<&str> = view.rows.iter().map(|row| row.label).collect();
    field::paint(ui, &laid, &labels, palette);
    for (index, ((lines, row), at)) in values.iter().zip(&view.rows).zip(&laid.values).enumerate() {
        field::show_text(
            ui,
            id.with(("row", index)),
            lines,
            *at,
            laid.wide,
            row.why,
            palette,
            state,
        );
    }
    y += laid.height;
    if let Some(relative) = view.relative {
        y += SIDE_GAP;
        let line = line_height(size::BODY);
        let lines = wrapped(
            &painter,
            relative,
            Face::Body,
            size::BODY,
            palette.ink_dim,
            width,
            0.0,
        );
        y += parts::paint_lines(&painter, &lines, x, y, line);
    }
    y + SIDE_BOTTOM - top
}

/// The hour, across the card after the rows: the level's chart, and the
/// rate's where the battery has one, each under its heading with the unit
/// its axis counts in at the far end. Says how tall it came out, the line
/// over it included.
#[expect(
    clippy::too_many_arguments,
    reason = "the hour's place, what it draws and the frame's state"
)]
fn hour(
    ui: &Ui,
    id: Id,
    model: &Model,
    inner: Rect,
    top: f32,
    view: &BatteryView,
    charted: &Charted,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter().clone();
    let (left, width) = (inner.min.x, inner.width());
    painter.rect_filled(
        snapped(ui, Rect::from_min_size(pos2(left, top), vec2(width, 1.0))),
        0.0,
        palette.line_soft,
    );
    let mut y = top + 1.0 + HOUR_TOP;
    if model.record.recorded() == 0 {
        y += parts::sub(
            ui,
            id.with("sub"),
            left + HOUR_INSET,
            left + width - HOUR_INSET,
            y,
            &Sub {
                words: words.battery_history_level(),
                ..Sub::default()
            },
            palette,
            state,
        );
        y += BLOCK_GAP;
        let said = notes(
            &painter,
            words.no_history(),
            width - 2.0 * HOUR_INSET,
            palette,
        );
        y += parts::paint_lines(&painter, &said, left + HOUR_INSET, y, note_line());
        return y + HOUR_BOTTOM - top;
    }
    let level = Block {
        name: words.battery_history_level(),
        lines: &charted.level,
        kind: "level",
        range: Some(LEVEL_RANGE),
        label: true,
    };
    y += block(
        ui,
        id.with("level"),
        model,
        left,
        width,
        y,
        &level,
        palette,
        words,
        state,
    );
    if let (Some(lines), Some(_)) = (&charted.rate, &view.history.rate) {
        y += HOUR_GAP;
        let rate = Block {
            name: words.battery_history_rate(),
            lines,
            kind: "power",
            range: None,
            label: false,
        };
        y += block(
            ui,
            id.with("rate"),
            model,
            left,
            width,
            y,
            &rate,
            palette,
            words,
            state,
        );
    }
    y + HOUR_BOTTOM - top
}

/// One chart of a battery's hour; the first carries the label that chooses
/// how far back both reach (ADR-0293).
struct Block<'a> {
    name: &'a str,
    lines: &'a [Line],
    kind: &'a str,
    range: Option<(f64, f64)>,
    label: bool,
}

/// Draws a chart with its heading - the line's swatch, its name, the unit
/// and, for the first, the span's label at the far end - from `top`; says
/// how tall it came out. Both charts draw the span kept under
/// `battery/history`, the hour where nobody chose.
#[expect(
    clippy::too_many_arguments,
    reason = "the chart's place, what it draws and the frame's state"
)]
fn block(
    ui: &Ui,
    id: Id,
    model: &Model,
    left: f32,
    width: f32,
    top: f32,
    block: &Block<'_>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let unit = words.unit(block.kind, None);
    let mut y = top;
    let kept = kept_of(model);
    let span = state.spans.shown(key::BATTERY, kept);
    let small = line_height(size::SMALL);
    let (over, label) = if block.label {
        let over = span_label::height().max(small);
        let label = span_label::show_for(
            ui,
            id.with("span"),
            key::BATTERY,
            words.battery_history_level(),
            left + width - HOUR_INSET,
            y + over / 2.0,
            kept,
            palette,
            state,
            words,
        );
        (over, label + SPACE[3])
    } else {
        (small, 0.0)
    };
    let raised = (over - small).max(0.0) / 2.0;
    let heading = parts::sub(
        ui,
        id.with("sub"),
        left + HOUR_INSET,
        left + width - HOUR_INSET - label,
        y + raised,
        &Sub {
            words: block.name,
            when: Some(&unit),
            swatch: Some(block.lines.first().map_or(1, |line| line.slot)),
            ..Sub::default()
        },
        palette,
        state,
    );
    y += (heading + raised).max(over) + BLOCK_GAP;
    let ids: Vec<&str> = block.lines.iter().map(|line| line.id.as_str()).collect();
    let (samples, coarse) = cut(&model.record, &ids, span);
    let shown = Chart {
        id: id.with("chart"),
        lines: block.lines,
        span: min_span(block.kind),
        samples: &samples,
        coarse: Some(&coarse),
        kind: block.kind,
        marks: &[],
        moments: None,
        axis_reaches_marks: true,
        range: block.range,
        base: None,
        unit_size: 1.0,
        foot: FOOT,
    }
    .show(
        ui,
        pos2(left, y),
        width,
        ui.clip_rect(),
        palette,
        &mut state.focus,
        words,
    );
    y + shown.height - top
}

#[cfg(test)]
mod tests {
    //! The lines of the charts and the bar's ends, and what the page
    //! derives and draws: the readings of a charging, a discharging and a
    //! relative battery, the rows, the charts, the cards of several, and
    //! what stands where there is none - in German and in English. The
    //! overview's lookup of a reading is held by its own tests
    //! (`pages/overview/figures.rs`).

    use hwcockpit_ipc::{BatteryInfo, SensorInfo};
    use serde_json::json;

    use super::*;
    use crate::battery::battery_view;
    use crate::bridge::Connection;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    fn english() -> Speech {
        Speech::new(Locale::restore(Some("en"), None, "en-GB"))
    }

    /// The notebook's battery as the service says it, charging.
    fn charging() -> BatteryInfo {
        BatteryInfo {
            prefix: "battery/0".to_owned(),
            name: None,
            maker: None,
            chemistry: None,
            relative: false,
            design_wh: Some(75.002),
            full_wh: Some(75.034),
            full_percent: Some(100.042_665),
            cycles: None,
            state: "charging".to_owned(),
            on_mains: true,
            critical: false,
            saver: Some(false),
        }
    }

    /// The same battery unplugged.
    fn discharging() -> BatteryInfo {
        BatteryInfo {
            state: "discharging".to_owned(),
            on_mains: false,
            ..charging()
        }
    }

    /// A battery in no unit (ADR-0186).
    fn relative() -> BatteryInfo {
        BatteryInfo {
            chemistry: Some("lithium_ion".to_owned()),
            relative: true,
            design_wh: None,
            full_wh: None,
            full_percent: Some(87.0),
            cycles: Some(312),
            saver: Some(true),
            ..discharging()
        }
    }

    /// A layout and a frame that hold these readings.
    fn readings(values: &[(&str, Option<f64>)]) -> Model {
        let info = |id: &str| -> SensorInfo {
            serde_json::from_value(json!({ "id": id, "kind": "level", "name": id }))
                .unwrap_or_else(|error| panic!("{error}"))
        };
        Model {
            connected: true,
            connection: Some(Connection {
                connected: true,
                ..Connection::default()
            }),
            sensors: values.iter().map(|(id, _)| info(id)).collect(),
            now: values.iter().map(|(_, value)| *value).collect(),
            ..Model::default()
        }
    }

    fn view_of(battery: &BatteryInfo, model: &Model, words: &dyn Words) -> BatteryView {
        let look = Lookup::of(model);
        battery_view(battery, &|id| look.now(Some(id)), None, words)
    }

    /// The readings' names, as the row draws them.
    fn heroes_named(view: &BatteryView, words: &dyn Words) -> Vec<&'static str> {
        heroes_of(view, words)
            .iter()
            .map(|hero| match hero {
                Hero::Level => words.battery_level(),
                Hero::Said(name, _, _) => {
                    if *name == words.battery_rate() {
                        words.battery_rate()
                    } else {
                        words.battery_remaining()
                    }
                }
            })
            .collect()
    }

    #[test]
    fn the_charts_lines_are_the_level_s_and_the_rate_s_and_none_of_a_rate_for_a_relative_battery() {
        let speech = speech();
        let charted = charted_of(&charging(), &*speech);
        assert_eq!(
            charted,
            Charted {
                level: vec![Line {
                    id: "battery/0/level/charge".to_owned(),
                    name: speech.battery_history_level().to_owned(),
                    slot: 1,
                    uncoloured: false,
                }],
                rate: Some(vec![Line {
                    id: "battery/0/power/rate".to_owned(),
                    name: speech.battery_history_rate().to_owned(),
                    slot: 2,
                    uncoloured: false,
                }]),
            }
        );
        let other = BatteryInfo {
            prefix: "battery/1".to_owned(),
            ..relative()
        };
        let charted = charted_of(&other, &*speech);
        assert_eq!(charted.rate, None);
        assert_eq!(charted.level[0].id, "battery/1/level/charge");
    }

    #[test]
    fn the_bar_is_held_to_its_two_ends() {
        assert!((filled(62.5) - 62.5).abs() < f64::EPSILON);
        assert!((filled(100.04) - 100.0).abs() < f64::EPSILON);
        assert!(filled(-1.0).abs() < f64::EPSILON);
    }

    #[test]
    fn a_charging_battery_has_its_level_its_bar_its_state_and_its_rate_in_words() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let model = readings(&[
            ("battery/0/level/charge", Some(62.5)),
            ("battery/0/power/rate", Some(20.5)),
            ("battery/0/volt/terminal", Some(16.5)),
            ("battery/0/duration/remaining", None),
        ]);
        let view = view_of(&charging(), &model, words);
        assert_eq!(view.title, words.battery());
        assert_eq!(view.level, "62,5 %");
        assert_eq!(view.fill.map(filled), Some(62.5));
        assert_eq!(view.state, words.battery_state("charging"));
        assert_eq!(view.critical, None);
        assert_eq!(
            heroes_named(&view, words),
            [words.battery_level(), words.battery_rate()]
        );
        assert_eq!(view.rate, Some(words.battery_rate_of(20.5)));
        // The rate once, in its field, and not again in the rows.
        assert!(
            view.rows
                .iter()
                .all(|row| row.label != words.battery_rate()
                    && row.label != words.battery_remaining())
        );
    }

    #[test]
    fn a_discharging_battery_has_its_time_left_and_its_own_critical_beside_the_state() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let model = readings(&[
            ("battery/0/level/charge", Some(8.2)),
            ("battery/0/power/rate", Some(-9.1)),
            ("battery/0/volt/terminal", Some(15.2)),
            ("battery/0/duration/remaining", Some(2460.0)),
        ]);
        let critical = BatteryInfo {
            critical: true,
            ..discharging()
        };
        let view = view_of(&critical, &model, words);
        assert_eq!(view.critical.as_deref(), Some(words.battery_critical()));
        assert_eq!(
            heroes_named(&view, words),
            [
                words.battery_level(),
                words.battery_rate(),
                words.battery_remaining()
            ]
        );
        assert_eq!(view.rate, Some(words.battery_rate_of(-9.1)));
        assert_eq!(view.remaining, Some(words.battery_time_left(2460.0)));
    }

    #[test]
    fn the_capacity_has_its_reason_behind_it_and_no_colour_of_its_own() {
        let speech = speech();
        let model = readings(&[("battery/0/level/charge", Some(62.5))]);
        let view = view_of(&charging(), &model, &*speech);
        let capacity = view
            .rows
            .iter()
            .find(|row| row.label == speech.battery_capacity())
            .unwrap_or_else(|| panic!("a capacity"));
        assert!(capacity.value.contains("75,0 Wh"));
        assert_eq!(capacity.why, Some(speech.battery_capacity_why()));
    }

    #[test]
    fn a_relative_battery_has_no_watt_hours_and_no_rate_and_says_why() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let model = readings(&[
            ("battery/0/level/charge", Some(64.0)),
            ("battery/0/volt/terminal", Some(15.1)),
            ("battery/0/duration/remaining", Some(5400.0)),
        ]);
        let view = view_of(&relative(), &model, words);
        assert_eq!(view.relative, Some(words.battery_relative()));
        assert_eq!(
            heroes_named(&view, words),
            [words.battery_level(), words.battery_remaining()]
        );
        let capacity = view
            .rows
            .iter()
            .find(|row| row.label == words.battery_capacity())
            .unwrap_or_else(|| panic!("a capacity"));
        assert!(!capacity.value.contains("Wh"));
        // The level's hour alone: there is no rate to draw.
        assert_eq!(charted_of(&relative(), words).rate, None);
    }

    #[test]
    fn a_missing_level_is_a_dash_and_no_bar() {
        let speech = speech();
        let model = readings(&[("battery/0/level/charge", None)]);
        let view = view_of(&charging(), &model, &*speech);
        assert_eq!(view.fill, None);
        assert_eq!(view.level, "–");
    }

    #[test]
    fn several_batteries_are_numbered_and_named_by_their_place() {
        let speech = speech();
        let views = battery_views(
            &[
                charging(),
                BatteryInfo {
                    prefix: "battery/1".to_owned(),
                    ..discharging()
                },
            ],
            |_| None,
            &*speech,
        );
        let said: Vec<(&str, &str)> = views
            .iter()
            .map(|view| (view.title.as_str(), view.prefix.as_str()))
            .collect();
        assert_eq!(said, [("Akku 1", "battery/0"), ("Akku 2", "battery/1")]);
    }

    #[test]
    fn without_a_battery_it_says_why_loading_offline_or_none() {
        let speech = speech();
        let words: &dyn Words = &*speech;
        let mut model = Model::default();
        assert_eq!(absence(&model, words), words.loading());
        model.connection = Some(Connection::default());
        assert_eq!(absence(&model, words), words.no_layout_offline());
        model.connected = true;
        model.connection = Some(Connection {
            connected: true,
            ..Connection::default()
        });
        assert_eq!(absence(&model, words), words.battery_none());
    }

    /// No German left standing in the English window: every text of a
    /// charging, a discharging and a relative battery's card, and of the
    /// page without one.
    #[test]
    fn the_page_speaks_english_with_no_german_left() {
        let english = english();
        let words: &dyn Words = &*english;
        let german = |said: &str| {
            said.chars().any(|c| "äöüÄÖÜß„".contains(c))
                || said.split(|c: char| !c.is_alphabetic()).any(|word| {
                    [
                        "der", "die", "das", "und", "nicht", "ist", "eine", "einen", "wird",
                        "oder", "noch", "kein", "keine", "Der", "Die", "Das", "Kein", "Keine",
                    ]
                    .contains(&word)
                })
        };
        let model = readings(&[
            ("battery/0/level/charge", Some(8.2)),
            ("battery/0/power/rate", Some(-9.1)),
            ("battery/0/volt/terminal", Some(15.2)),
            ("battery/0/duration/remaining", Some(2460.0)),
        ]);
        for battery in [
            charging(),
            BatteryInfo {
                critical: true,
                saver: Some(true),
                ..discharging()
            },
            relative(),
        ] {
            let view = view_of(&battery, &model, words);
            let mut said: Vec<String> = vec![
                view.title.clone(),
                view.level.clone(),
                view.state.clone(),
                words.battery_level().to_owned(),
                words.battery_scale().to_owned(),
                words.battery_foot().to_owned(),
                words.battery_history_level().to_owned(),
                words.battery_history_rate().to_owned(),
            ];
            said.extend(view.critical.clone());
            said.extend(view.rate.clone());
            said.extend(view.remaining.clone());
            said.extend(view.relative.map(str::to_owned));
            for row in &view.rows {
                said.push(row.label.to_owned());
                said.push(row.value.clone());
                said.extend(row.why.map(str::to_owned));
            }
            let found: Vec<&String> = said.iter().filter(|said| german(said)).collect();
            assert!(found.is_empty(), "{found:?}");
        }
        assert_eq!(words.battery(), "Battery");
        assert!(!german(words.battery_none()));
        assert!(!german(words.no_layout_offline()) && !german(words.loading()));
    }

    /// The page against the made-up service: each `--mock-battery=` word's
    /// card, and the page drawn in the window, where the side bar has the
    /// entry only where there is a battery.
    #[cfg(feature = "mock")]
    mod made_up {
        use super::*;
        use crate::mock::address::{Address, BatteryWord};

        fn mock(battery: BatteryWord) -> Model {
            let speech = speech();
            crate::mock::model_at(
                "2026-10-12T07:06:00Z",
                5,
                100,
                Address {
                    battery,
                    ..Address::PLAIN
                },
                &*speech,
            )
            .unwrap_or_else(|| panic!("the made-up service answers"))
        }

        fn views(model: &Model) -> Vec<BatteryView> {
            let speech = speech();
            let look = Lookup::of(model);
            battery_views(
                batteries_of(model.info.as_ref()),
                |id| look.now(Some(id)),
                &*speech,
            )
        }

        #[test]
        fn each_battery_word_brings_its_card() {
            let speech = speech();
            assert_eq!(views(&mock(BatteryWord::None)).len(), 0);
            let notebook = &views(&mock(BatteryWord::Notebook))[0];
            assert_eq!(notebook.state, "Lädt");
            assert!(
                notebook
                    .rate
                    .as_deref()
                    .is_some_and(|rate| rate.starts_with("lädt mit "))
            );
            assert_eq!(notebook.remaining, None);
            assert!(
                notebook
                    .fill
                    .is_some_and(|level| level > 60.0 && level < 100.0)
            );
            let discharging = &views(&mock(BatteryWord::Discharging))[0];
            assert_eq!(discharging.state, "Entlädt");
            assert!(
                discharging
                    .rate
                    .as_deref()
                    .is_some_and(|rate| rate.starts_with("entlädt mit "))
            );
            assert!(discharging.remaining.is_some());
            let relative = &views(&mock(BatteryWord::Relative))[0];
            assert_eq!(relative.rate, None);
            assert_eq!(relative.relative, Some(speech.battery_relative()));
            let rows: Vec<(&str, &str)> = relative
                .rows
                .iter()
                .map(|row| (row.label, row.value.as_str()))
                .collect();
            assert!(rows.contains(&("Zellchemie", "Lithium-Ionen")));
            assert!(rows.contains(&("Ladezyklen", "312")));
            assert!(rows.contains(&("Energiesparmodus", "an")));
        }

        /// The page drawn in the window at two widths, with the notebook's
        /// battery and without one.
        #[test]
        fn the_page_is_drawn_with_a_battery_and_without() {
            use crate::preferences::Preferences;
            use crate::shell::Window;
            for (battery, width) in [
                (BatteryWord::Notebook, 1240.0),
                (BatteryWord::Discharging, 1700.0),
                (BatteryWord::None, 1240.0),
            ] {
                let model = mock(battery);
                let mut state = State::from_preferences(&Preferences {
                    last_page: Some("#/hardware/battery".to_owned()),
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
            }
        }
    }
}
