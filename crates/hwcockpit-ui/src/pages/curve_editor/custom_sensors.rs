// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The section "Eigene Sensoren" (ADR-0022; ADR-0275): a section of its own
//! under the curves' cards, in the same grid, because it answers the same
//! question they do - which one goes on the workbench.
//!
//! **Its head** is "Eigene Sensoren" in a section heading's capitals, as
//! the curves' head. **Each card** (`card.rs`): the name - a press anywhere
//! on the card puts the sensor on the workbench -, the mark of a sensor the
//! service refused something about, its reading in the mono face, under
//! them what it is made from in the words of `custom_summary`, in as many
//! lines as it takes, and a sensor that exists only in the draft says so in
//! a tag with the sentence why. The chosen card carries the accent's edge,
//! as the curves' cards do. Two cards a row at most, as theirs
//! (`curve_cards::COLUMNS`).
//!
//! **"Neuer Sensor"** is the grid's last card, open and dashed, and opens the
//! questions for a new one in a card across the section: its name - the field
//! takes the keyboard as it appears -, its kind, the identifier it will get
//! (`id_for`, made from the name once and never again), "Abbrechen" and
//! "Anlegen". Enter creates, Escape leaves without creating. While the service
//! takes no further sensor the card is switched off and the mark inside it says
//! why (ADR-0051).
//!
//! What the service said about the list as a whole stands above the cards,
//! each a sentence with the warning's glyph.
//!
//! The mark inside a switched-off "Neuer Sensor" opens its sheet
//! (`explain.rs`, lined up with the mark's end).
//!
//! What the service said is in the window's language (`issue_said`,
//! through `Curves::list_problems` and `Curves::issues_by_sensor`).

use egui::{CursorIcon, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use hwcockpit_config::CustomSensor;

use super::card::{self, CARD_GAP, CARD_PAD, Look};
use super::curve_cards::COLUMNS;
use crate::components::clipped::Clipped;
use crate::components::select::{self, Select};
use crate::components::tag::Tag;
use crate::components::text_field;
use crate::custom::{CUSTOM_TYPES, MAX_CUSTOM_SENSORS, MAX_SENSOR_NAME};
use crate::look::{self, Palette, mix_srgb, size};
use crate::shell::State;
use crate::shell::access::Told;
use crate::shell::focus::{Ring, activated};
use crate::shell::icons::{self, Icon};
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::shell::{radius, snapped};
use crate::words::Words;

/// The gap between the head and the cards, and under what the service
/// said (8 px); between a card's lines (2 px); between the name and the
/// mark of a refusal or the reading (8 px).
const HEAD_GAP: f32 = look::SPACE[3];
const LINE_GAP: f32 = look::SPACE[0];
const COLUMN_GAP: f32 = look::SPACE[3];

/// The size of a label in the questions for a new sensor (`size::NOTE`).
const NOTE: f32 = 11.5;

/// The questions' field and select: 3 px above and below and 6 px beside the
/// text's line, as measured (25.39 and 26 px).
const FIELD: f32 = 25.39;
const SELECT: f32 = 26.0;

/// What the section is handed.
pub(crate) struct List<'a> {
    /// The custom sensors of the draft, in stored order.
    pub(crate) sensors: &'a [CustomSensor],
    pub(crate) chosen: Option<&'a str>,
    /// A sensor's current value.
    pub(crate) reading: &'a dyn Fn(&str) -> Option<f64>,
    /// Whether a sensor exists only in the draft.
    pub(crate) pending: &'a dyn Fn(&str) -> bool,
    /// What a sensor does, in the few words a row has.
    pub(crate) describe: &'a dyn Fn(&CustomSensor) -> String,
    /// Whether the service refused something about that sensor.
    pub(crate) flagged: &'a dyn Fn(&str) -> bool,
    /// What the service said about the list as a whole.
    pub(crate) problems: &'a [String],
    /// The identifier a sensor of that name would get.
    pub(crate) id_for: &'a dyn Fn(&str) -> String,
}

/// What the section asks of the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Asked {
    /// A new sensor of that kind under that name.
    Create(&'static str, String),
    /// A sensor put on the workbench.
    Choose(String),
}

/// The questions for a new sensor, while they are open (`creating`, `name`,
/// `type`), kept with the window's state rather than in egui's memory, so that
/// they outlast a window closed to the tray (ADR-0226).
type Creating = crate::curve_picks::NewSensor;

/// The name as it will be stored (`wanted`): trimmed, because a name of
/// spaces is one nobody could read.
fn wanted(name: &str) -> &str {
    name.trim()
}

/// How a sensor's card is laid out at its width: what it does in lines,
/// and how tall it stands.
struct Laid {
    summary: Vec<Text>,
    height: f32,
}

fn lay(
    painter: &egui::Painter,
    sensor: &CustomSensor,
    width: f32,
    list: &List<'_>,
    palette: &Palette,
) -> Laid {
    let inner = width - 2.0 * (CARD_PAD + 1.0);
    let summary = wrapped(
        painter,
        &(list.describe)(sensor),
        Face::Body,
        size::SMALL,
        palette.ink_faint,
        inner,
        0.0,
    );
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let mut height = 2.0
        + 2.0 * CARD_PAD
        + line_height(size::BODY)
        + LINE_GAP
        + summary.len().max(1) as f32 * line_height(size::SMALL);
    if (list.pending)(sensor.id()) {
        height += LINE_GAP + Tag::plain(painter, "Ag", palette).height();
    }
    Laid { summary, height }
}

/// How tall "Neuer Sensor" is as a card of its own: its word between the
/// card's padding.
fn new_height() -> f32 {
    2.0 + 2.0 * CARD_PAD + line_height(size::BODY)
}

/// Draws the section across `place` from its top; says how tall it came out
/// and what was asked.
#[expect(
    clippy::too_many_lines,
    reason = "the section's head, its cards and its questions"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    place: Rect,
    list: &List<'_>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> (f32, Option<Asked>) {
    let painter = ui.painter().clone();
    let left = place.min.x;
    let width = place.width();
    let top = place.min.y;
    // The head, as the curves' over their cards.
    let head_line = line_height(size::TEXT);
    Text::new(
        &painter,
        &words.custom_sensors().to_uppercase(),
        Face::Semibold,
        size::TEXT,
        0.08 * size::TEXT,
        palette.ink_dim,
    )
    .paint_in_line(
        &painter,
        pos2(left, top + (look::TARGET - head_line) / 2.0),
        head_line,
    );
    let mut y = top + look::TARGET + HEAD_GAP;
    let mut asked = None;

    // What the service said about the list.
    let text_line = line_height(size::TEXT);
    for problem in list.problems {
        let glyph = size::TEXT;
        icons::paint(
            ui,
            Icon::Warning,
            Rect::from_min_size(
                pos2(left, y + (text_line - glyph) / 2.0),
                vec2(glyph, glyph),
            ),
            palette.bad,
        );
        let indent = glyph + look::SPACE[1];
        let lines = wrapped(
            &painter,
            &words.refused_here(problem),
            Face::Body,
            size::TEXT,
            palette.ink,
            width - indent,
            0.0,
        );
        let mut line_top = y;
        // The problem is an alert.
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        crate::shell::access::live(
            ui,
            Rect::from_min_size(
                pos2(left, line_top),
                vec2(width, text_line * lines.len() as f32),
            ),
            crate::shell::access::Tone::Alert,
        );
        for line in &lines {
            line.paint_in_line(&painter, pos2(left + indent, line_top), text_line);
            line_top += text_line;
        }
        y = line_top + HEAD_GAP;
    }

    if list.sensors.is_empty() {
        let line = line_height(size::BODY);
        for text in wrapped(
            &painter,
            words.no_custom_why(),
            Face::Body,
            size::BODY,
            palette.ink_faint,
            width,
            0.0,
        ) {
            text.paint_in_line(&painter, pos2(left, y), line);
            y += line;
        }
        y += HEAD_GAP;
    }

    // The cards, and "Neuer Sensor" after them while no questions stand.
    let mut creating: Creating = std::mem::take(&mut state.curve_picks.new_sensor);
    // Opened by a press in this frame: the questions stand from the next,
    // when the press has let go of the keyboard for their field to take.
    let mut opened = false;
    let full = list.sensors.len() >= MAX_CUSTOM_SENSORS;
    let (count, card_width) = card::columns(width, COLUMNS);
    let mut heights: Vec<f32> = Vec::new();
    let laid: Vec<Laid> = list
        .sensors
        .iter()
        .map(|sensor| lay(&painter, sensor, card_width, list, palette))
        .collect();
    heights.extend(laid.iter().map(|each| each.height));
    if !creating.open {
        heights.push(new_height());
    }
    let rows: Vec<f32> = heights
        .chunks(count)
        .map(|row| row.iter().copied().fold(0.0, f32::max))
        .collect();
    for (index, row_height) in rows.iter().enumerate() {
        for column in 0..count {
            let at = index * count + column;
            #[expect(clippy::cast_precision_loss, reason = "two columns")]
            let x = left + column as f32 * (card_width + CARD_GAP);
            let rect = Rect::from_min_size(pos2(x, y), vec2(card_width, *row_height));
            if let (Some(sensor), Some(laid)) = (list.sensors.get(at), laid.get(at)) {
                if sensor_card(ui, id, rect, sensor, laid, list, palette, words, state) {
                    asked = Some(Asked::Choose(sensor.id().to_owned()));
                }
            } else if at == list.sensors.len()
                && !creating.open
                && new_card(ui, id, rect, full, palette, words, state)
            {
                creating = Creating {
                    open: true,
                    ..Creating::default()
                };
                opened = true;
            }
        }
        y += row_height + CARD_GAP;
    }
    if rows.is_empty() {
        y += CARD_GAP;
    }

    // The questions for a new sensor, in a card across the section.
    if opened {
        ui.ctx().request_repaint();
    } else if creating.open {
        let inside = (left + 1.0 + CARD_PAD, width - 2.0 * (CARD_PAD + 1.0));
        let box_top = y;
        let ground = crate::components::panel::ground(ui);
        let (bottom, created) = questions(
            ui,
            id,
            inside.0,
            inside.1,
            box_top + 1.0 + CARD_PAD,
            &mut creating,
            full,
            list,
            palette,
            words,
            state,
        );
        let rect = Rect::from_min_max(
            pos2(left, box_top),
            pos2(left + width, bottom + CARD_PAD + 1.0),
        );
        crate::components::panel::frame(ui, ground, rect, palette);
        y = rect.max.y + CARD_GAP;
        if let Some(created) = created {
            asked = Some(created);
        }
    }
    state.curve_picks.new_sensor = creating;
    (y - CARD_GAP - top, asked)
}

/// One sensor's card in `rect`, as tall as its row: its name, the mark of a
/// refusal and its reading on the first line, what it does under them, and
/// the tag of a sensor not applied yet. Says whether it was pressed.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the card's place, its sensor, the section's facts and the frame's state, in the order drawn"
)]
fn sensor_card(
    ui: &Ui,
    id: Id,
    rect: Rect,
    sensor: &CustomSensor,
    laid: &Laid,
    list: &List<'_>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> bool {
    let painter = ui.painter().clone();
    let sensor_id = sensor.id();
    let here = Some(sensor_id) == list.chosen;
    let unsaved = (list.pending)(sensor_id);
    let response = ui
        .interact(rect, id.with(("card", sensor_id)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    state
        .focus
        .stop(ui, &response, Ring::around(rect, look::RADIUS));
    Told::of_content(egui::Role::Button)
        .current(here)
        .on(ui, &response);
    card::frame(
        ui,
        rect,
        Look {
            hot: response.hovered(),
            chosen: here,
            ..Look::default()
        },
        palette,
    );
    let body = line_height(size::BODY);
    let small = line_height(size::SMALL);
    let left = rect.min.x + 1.0 + CARD_PAD;
    let right = rect.max.x - 1.0 - CARD_PAD;
    let row_top = rect.min.y + 1.0 + CARD_PAD;
    // The value at the far end, in the mono face; a dash where nothing is
    // computed.
    let value = (list.reading)(sensor_id);
    let figure = Text::new(
        &painter,
        &words.reading(value, "temperature"),
        Face::Mono,
        size::BODY,
        0.0,
        palette.ink,
    );
    let unit = Text::new(
        &painter,
        &words.unit("temperature", value),
        Face::Mono,
        size::SMALL,
        0.0,
        palette.ink_faint,
    );
    let unit_x = right - unit.width();
    let figure_x = unit_x - look::SPACE[0] - figure.width();
    super::form::paint_from(ui, &figure, Face::Mono, size::BODY, figure_x, row_top + 2.0);
    super::form::paint_from(ui, &unit, Face::Mono, size::SMALL, unit_x, row_top + 5.0);
    // The mark of a refusal before it, lifted over the card.
    let mut name_right = figure_x - COLUMN_GAP;
    if (list.flagged)(sensor_id) {
        let glyph = size::BODY;
        let mark = Rect::from_min_size(
            pos2(name_right - glyph, row_top + (body - glyph) / 2.0),
            vec2(glyph, glyph),
        );
        icons::paint(ui, Icon::Warning, mark, palette.bad);
        let flag = ui
            .interact(mark, id.with(("flag", sensor_id)), Sense::click())
            .on_hover_cursor(CursorIcon::Help);
        state.focus.stop(ui, &flag, Ring::around(mark, 2.0));
        Told::button(words.sensor_refused()).on(ui, &flag);

        let keyboard = state.focus.visible(true);
        state.tips.show(
            ui,
            &flag,
            Some(words.sensor_refused()),
            crate::components::tip::Side::Top,
            palette,
            keyboard,
        );
        name_right = mark.min.x - COLUMN_GAP;
    }
    let shown_name = if sensor.name().is_empty() {
        "–"
    } else {
        sensor.name()
    };
    Clipped::new(
        &painter,
        shown_name,
        Face::Semibold,
        size::BODY,
        0.0,
        palette.ink,
        (name_right - left).max(0.0),
    )
    .text
    .paint_in_line(&painter, pos2(left, row_top), body);
    // What it is made from, in as many lines as it takes.
    let mut y = row_top + body + LINE_GAP;
    for text in &laid.summary {
        text.paint_in_line(&painter, pos2(left, y), small);
        y += small;
    }
    // Not applied yet: the tag with the sentence why.
    if unsaved {
        let tag = Tag::new(
            &painter,
            words.pending(),
            palette.warn,
            mix_srgb(palette.warn, 0.5, palette.line),
        );
        tag.show(
            ui,
            id.with(("pending", sensor_id)),
            pos2(left, y + LINE_GAP),
            Some(words.pending_why()),
            palette,
            state,
        );
    }
    activated(ui, &response, false)
}

/// "Neuer Sensor" as the last card of the grid: open and dashed, as what makes
/// something is among an empty profile's offers, its word in the middle in the
/// full ink; switched off while the service takes no further sensor, the mark
/// that says why inside its right end (ADR-0051). Says whether it was set off.
fn new_card(
    ui: &Ui,
    id: Id,
    rect: Rect,
    full: bool,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> bool {
    let enabled = !full;
    let word = words.new_sensor();
    let response = ui.interact(
        rect,
        id.with("new"),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let response = response.on_hover_cursor(if enabled {
        CursorIcon::PointingHand
    } else {
        CursorIcon::NotAllowed
    });
    if enabled {
        state
            .focus
            .stop(ui, &response, Ring::around(rect, look::RADIUS));
    }
    Told::button(word).disabled(!enabled).on(ui, &response);
    card::frame(
        ui,
        rect,
        Look {
            hot: response.hovered(),
            open: true,
            off: !enabled,
            ..Look::default()
        },
        palette,
    );
    let painter = ui.painter();
    let body = line_height(size::BODY);
    let text = Text::new(
        painter,
        word,
        Face::Body,
        size::BODY,
        0.0,
        card::faded(!enabled, palette.ink, palette),
    );
    text.paint_in_line(
        painter,
        pos2(
            rect.center().x - text.width() / 2.0,
            rect.center().y - body / 2.0,
        ),
        body,
    );
    if full {
        let glyph = crate::components::explain::glyph(size::BODY);
        crate::components::explain::show_end(
            ui,
            id.with("full"),
            pos2(
                rect.max.x - 1.0 - CARD_PAD - glyph,
                rect.center().y - body / 2.0,
            ),
            size::BODY,
            &crate::components::explain::Says::about(
                words,
                words.too_many_custom(),
                words.new_sensor(),
            ),
            palette,
            &mut state.focus,
        );
    }
    enabled && activated(ui, &response, false)
}

/// A button of the questions' foot: 3 px above and below and 10 px beside
/// its word at `size::TEXT` in `ink_dim` on `bg_row`, edged in
/// `line`; the accented one edged and filled with the accent
/// mixed in, in the full ink. Switched off at 45 %. Says whether it was set
/// off.
#[expect(
    clippy::too_many_arguments,
    reason = "the button's place, its word, its kind and the frame's state"
)]
fn small_button(
    ui: &Ui,
    id: Id,
    at: egui::Pos2,
    word: &str,
    primary: bool,
    enabled: bool,
    palette: &Palette,
    state: &mut State,
) -> (Rect, bool) {
    let painter = ui.painter();
    let line = line_height(size::TEXT);
    let probe = Text::new(painter, word, Face::Body, size::TEXT, 0.0, palette.ink);
    let rect = Rect::from_min_size(
        at,
        vec2(
            probe.width() + 2.0 * (look::SPACE[4] + 1.0),
            line + 2.0 * (3.0 + 1.0),
        ),
    );
    let response = ui.interact(
        rect,
        id,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let response = response.on_hover_cursor(if enabled {
        CursorIcon::PointingHand
    } else {
        CursorIcon::NotAllowed
    });
    if enabled {
        state.focus.stop(ui, &response, Ring::around(rect, 4.0));
    }
    Told::button(word).disabled(!enabled).on(ui, &response);

    let fade = |colour: egui::Color32| {
        if enabled {
            colour
        } else {
            colour.gamma_multiply(0.45)
        }
    };
    let hot = enabled && response.hovered();
    let (fill, edge, ink) = if primary {
        (
            mix_srgb(palette.accent, if hot { 0.32 } else { 0.2 }, palette.bg_row),
            mix_srgb(palette.accent, 0.55, palette.line),
            palette.ink,
        )
    } else if hot {
        (palette.bg_row_hot, palette.line, palette.ink)
    } else {
        (palette.bg_row, palette.line, palette.ink_dim)
    };
    let boxed = snapped(ui, rect);
    painter.rect_filled(boxed, radius(4.0), fade(fill));
    painter.rect_stroke(
        boxed,
        radius(4.0),
        Stroke::new(1.0, fade(edge)),
        StrokeKind::Inside,
    );
    Text::new(painter, word, Face::Body, size::TEXT, 0.0, fade(ink)).paint_in_line(
        painter,
        pos2(rect.min.x + 1.0 + look::SPACE[4], rect.min.y + 4.0),
        line,
    );
    (rect, enabled && activated(ui, &response, false))
}

/// The questions for a new sensor in the foot: label over
/// field, as the column is too narrow for both on a line. Says where they
/// end, and the sensor asked for where "Anlegen" or Enter made one.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the questions' place, their state and the frame's"
)]
fn questions(
    ui: &Ui,
    id: Id,
    left: f32,
    width: f32,
    top: f32,
    creating: &mut Creating,
    full: bool,
    list: &List<'_>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> (f32, Option<Asked>) {
    let painter = ui.painter().clone();
    let note_line = line_height(NOTE);
    let gap = look::SPACE[1];
    let label = |text: &str, y: f32| {
        Text::new(&painter, text, Face::Body, NOTE, 0.0, palette.ink_dim).paint_in_line(
            &painter,
            pos2(left, y),
            note_line,
        );
    };
    let mut y = top;
    label(words.name_label(), y);
    y += note_line + gap;
    let field_id = id.with("name");
    if !creating.focused {
        // The field takes the keyboard as it appears: "Neuer Sensor" was
        // pressed to type a name, and that button is gone.
        ui.ctx().memory_mut(|memory| memory.request_focus(field_id));
        creating.focused = true;
    }
    let typed = text_field::show(
        ui,
        field_id,
        Rect::from_min_size(pos2(left, y), vec2(width, FIELD)),
        &mut creating.name,
        MAX_SENSOR_NAME,
        Some(words.name_example()),
        palette,
        &mut state.focus,
    );
    y += FIELD + 2.0 * gap;
    label(words.sensor_type(), y);
    y += note_line + gap;
    let names: Vec<String> = CUSTOM_TYPES
        .iter()
        .map(|kind| words.custom_type(kind).to_owned())
        .collect();
    if let Some(picked) = select::show_kept(
        ui,
        id.with("kind"),
        Rect::from_min_size(pos2(left, y), vec2(width, SELECT)),
        &Select {
            names: &names,
            chosen: creating.kind,
            enabled: true,
            groups: &[],
        },
        palette,
        &mut state.focus,
    ) {
        creating.kind = picked;
    }
    y += SELECT + 2.0 * gap;
    let name = wanted(&creating.name).to_owned();
    if !name.is_empty() {
        // The identifier, before it is fixed; the end is where a made one
        // differs from the one before it, so the whole of it is behind an
        // ellipsis.
        let will_be = words.id_will_be(&(list.id_for)(&name));
        let small = line_height(size::SMALL);
        let shown = Clipped::new(
            &painter,
            &will_be,
            Face::Mono,
            size::SMALL,
            0.0,
            palette.ink_faint,
            width,
        );
        shown.show(
            ui,
            id.with("id"),
            left,
            y + shown.text.baseline_in(small),
            small,
            palette,
            state,
        );
        y += small + gap;
    }
    y += gap;
    // "Abbrechen" and "Anlegen" at the foot's right end.
    let probe = |word: &str| {
        Text::new(&painter, word, Face::Body, size::TEXT, 0.0, palette.ink).width()
            + 2.0 * (look::SPACE[4] + 1.0)
    };
    let create_x = left + width - probe(words.create());
    let cancel_x = create_x - look::SPACE[2] - probe(words.cancel());
    let (cancel_rect, cancelled) = small_button(
        ui,
        id.with("cancel"),
        pos2(cancel_x, y),
        words.cancel(),
        false,
        true,
        palette,
        state,
    );
    let (_, pressed) = small_button(
        ui,
        id.with("create"),
        pos2(create_x, y),
        words.create(),
        true,
        !name.is_empty(),
        palette,
        state,
    );
    let mut asked = None;
    if (pressed || typed.entered) && !name.is_empty() && !full {
        let kind = CUSTOM_TYPES
            .get(creating.kind)
            .copied()
            .unwrap_or("time_average");
        asked = Some(Asked::Create(kind, name));
        *creating = Creating::default();
    } else if cancelled || typed.escaped {
        *creating = Creating::default();
    }
    (cancel_rect.max.y, asked)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The name is stored trimmed; a card is as tall as its lines, and a
    /// tag more for a sensor not applied yet; "Neuer Sensor" as its word.
    #[test]
    fn a_card_is_as_tall_as_its_lines() {
        assert_eq!(wanted("  Zeitmittel "), "Zeitmittel");
        assert_eq!(wanted("   "), "");
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let painter = ui.painter();
            let sensor: CustomSensor = serde_json::from_value(serde_json::json!({
                "type": "offset", "id": "custom/x", "name": "X",
                "sensor": "cpu/0/temp/package",
                "offset": { "kind": "absolute", "celsius": 5 }
            }))
            .expect("a sensor");
            let describe = |_: &CustomSensor| "Versatz".to_owned();
            let no = |_: &str| false;
            let yes = |_: &str| true;
            let reading = |_: &str| None;
            let id_for = |name: &str| name.to_owned();
            let stored_list = List {
                sensors: &[],
                chosen: None,
                reading: &reading,
                pending: &no,
                describe: &describe,
                flagged: &no,
                problems: &[],
                id_for: &id_for,
            };
            let pending_list = List {
                pending: &yes,
                ..stored_list
            };
            let stored = lay(painter, &sensor, 200.0, &stored_list, &look::DARK).height;
            let one_line = 2.0
                + 2.0 * CARD_PAD
                + line_height(size::BODY)
                + LINE_GAP
                + line_height(size::SMALL);
            assert!((stored - one_line).abs() < 0.01, "{stored}");
            assert!(
                lay(painter, &sensor, 200.0, &pending_list, &look::DARK).height > stored + 17.0
            );
            assert!(new_height() < stored);
        });
        output.textures_delta.clear();
    }
}
