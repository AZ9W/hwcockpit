// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The source of a curve: which temperature it
//! follows, and what that temperature reads at the moment.
//!
//! **A combobox**: a field that shows the chosen sensor's name and searches as
//! soon as something is typed into it - the whole name selected as it gets the
//! keyboard, so that typing replaces it -, a button that opens the list without
//! typing, and the list under them: the temperatures grouped by device under
//! the names the setup gives them, the custom sensors as a group of their own,
//! each with its reading, live, and the mark of an input that reads like
//! nothing is connected (`sensorpick.rs`). A stored sensor the machine no
//! longer reports is offered as a group of its own rather than dropped, chosen.
//! A choice of another sensor is reported by its identifier; the one chosen
//! chosen again is no change. Escape, a press beside the list or a choice
//! closes it, and a closed list forgets its search.
//!
//! **Under the field** the sensor's identifier, its marks - a custom
//! sensor, an implausible reading, a temperature worked out in the window,
//! a source the service lists as standing still (ADR-0212) - and its reading
//! in the unit chosen (ADR-0115), a stale one's last value with "Stand"
//! beside it (ADR-0117). Then what is to be said: a sensor not applied yet,
//! a stale value that no longer counts, a sensor that reports nothing, an
//! input that reads like nothing is connected.
//!
//! To a screen reader (`shell/access.rs`) the field is an editable combo box
//! labelled by the text before it, its options options of a list.

use egui::text::{CCursor, CCursorRange};
use egui::{
    CornerRadius, CursorIcon, Id, Key, Order, Rect, Sense, Stroke, StrokeKind, TextEdit, Ui, pos2,
    vec2,
};
use hwcockpit_ipc::{SensorInfo, ValueQuality, ValueState};

use super::form::{self, Column, HINT_GAP, LINE_GAP};
use super::parameters::Ctx;
use super::sensorpick::{PickGroup, groups_of, implausible, narrowed};
use crate::components::clipped::Clipped;
use crate::components::tag::Tag;
use crate::components::value_mark::ValueMark;
use crate::devices::DeviceName;
use crate::look::{self, Palette, size};
use crate::pages::overview::figures::short;
use crate::quality::{figure_why, last_of};
use crate::shell::State;
use crate::shell::access::Told;
use crate::shell::focus::Ring;
use crate::shell::scroll;
use crate::shell::text::{Face, Text, line_height};
use crate::shell::{layer, radius, shadow, snapped};
use crate::words::Words;

/// The picker's box: 60 % of the line at most, 23.39 px high, its button
/// 24.7 px wide, as measured.
const PICK_SHARE: f32 = 0.6;
const PICK_HEIGHT: f32 = 23.39;
const BUTTON: f32 = 24.7;

/// The list: at most 340 px wide and 420 high, padded 4 px, 4 px
/// under the box.
const LIST_WIDTH: f32 = 340.0;
const LIST_HEIGHT: f32 = 420.0;
const LIST_OFFSET: f32 = 4.0;

/// What the section is handed.
pub(crate) struct Source<'a> {
    /// The sensor the curve follows, as the document has it.
    pub(crate) sensor_id: &'a str,
    /// The temperatures a curve may follow, and the custom sensors.
    pub(crate) sensors: &'a [SensorInfo],
    pub(crate) pending: &'a dyn Fn(&str) -> bool,
    pub(crate) reading: &'a dyn Fn(&str) -> Option<f64>,
    pub(crate) quality: &'a dyn Fn(&str) -> Option<ValueQuality>,
    pub(crate) frozen: &'a [String],
    pub(crate) device: &'a dyn Fn(&str) -> DeviceName,
    pub(crate) now_ms: u64,
    /// For a custom sensor the service does not compute yet, what the window
    /// worked out for it and why (`computed`, ADR-0111): its value stands
    /// where the reading would, the tag "berechnet im Fenster" beside it.
    pub(crate) computed: Option<(f64, &'a str)>,
}

/// How a hint under the line is coloured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Faint,
    Warn,
}

/// What the section says of the chosen sensor, worked out apart from the
/// drawing.
#[derive(Debug, Clone, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each a mark the line beside the reading draws"
)]
pub(crate) struct Said {
    /// What the field says while nobody is searching (`label`).
    pub(crate) label: String,
    /// What the sensor says now (`measured`).
    pub(crate) measured: Option<f64>,
    /// What the frame says of it where it has no valid reading.
    pub(crate) quality: Option<ValueQuality>,
    /// What the line draws: a stale one's last value (`drawn`).
    pub(crate) drawn: Option<f64>,
    /// Whether it reads like nothing is connected (`odd`).
    pub(crate) odd: bool,
    /// Whether it is a custom sensor, whether its value was worked out in
    /// the window, and whether it stands still.
    pub(crate) custom: bool,
    pub(crate) computed: bool,
    pub(crate) frozen: bool,
    /// The hint under the line, if one is said.
    pub(crate) hint: Option<(String, Tone)>,
}

/// The temperatures a curve may follow, alone.
fn temperatures(sensors: &[SensorInfo]) -> Vec<SensorInfo> {
    sensors
        .iter()
        .filter(|sensor| sensor.kind == "temperature")
        .cloned()
        .collect()
}

/// The words of one option; a sensor not applied yet says so.
fn option_name(sensor: &SensorInfo, pending: &dyn Fn(&str) -> bool, words: &dyn Words) -> String {
    if pending(&sensor.id) {
        format!("{} ({})", sensor.name, words.pending())
    } else {
        sensor.name.clone()
    }
}

/// What the section says of the chosen sensor.
pub(crate) fn said(source: &Source<'_>, words: &dyn Words) -> Said {
    let temperatures = temperatures(source.sensors);
    let chosen = temperatures
        .iter()
        .find(|sensor| sensor.id == source.sensor_id);
    let id = source.sensor_id;
    // Or, for one the service does not compute yet, what the window worked
    // out for it.
    let measured = (source.reading)(id).or(source.computed.map(|(value, _)| value));
    let quality = if measured.is_none() {
        (source.quality)(id)
    } else {
        None
    };
    let drawn = measured.or_else(|| last_of(quality.as_ref()));
    let odd = chosen.is_some_and(|sensor| implausible(sensor, measured));
    let name = short(id);
    let hint = if (source.pending)(id) {
        let note = source
            .computed
            .map_or_else(|| words.pending_source(), |(_, note)| note);
        Some((note.to_owned(), Tone::Faint))
    } else if quality
        .as_ref()
        .is_some_and(|quality| quality.state == ValueState::Stale)
    {
        Some((words.source_stale(&name), Tone::Faint))
    } else if measured.is_none() {
        Some((words.source_gone(&name), Tone::Faint))
    } else if odd {
        Some((words.implausible_why(), Tone::Warn))
    } else {
        None
    };
    Said {
        label: chosen.map_or_else(
            || short(id),
            |sensor| option_name(sensor, source.pending, words),
        ),
        measured,
        quality,
        drawn,
        odd,
        custom: hwcockpit_config::is_custom(id),
        computed: source.computed.is_some(),
        frozen: source.frozen.iter().any(|each| each == id),
        hint,
    }
}

/// One group of the list as it is drawn: its heading and its options, by
/// identifier and name.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Listed {
    pub(crate) heading: String,
    pub(crate) options: Vec<(String, String)>,
}

/// The list as it stands for a search (`shown`, with the group of a stored
/// sensor this machine no longer reports while nothing is searched for).
pub(crate) fn listed(source: &Source<'_>, search: Option<&str>, words: &dyn Words) -> Vec<Listed> {
    let temperatures = temperatures(source.sensors);
    let groups = groups_of(&temperatures, source.device, words.custom_sensors());
    let shown: Vec<PickGroup> = match search {
        Some(search) => narrowed(&groups, search),
        None => groups,
    };
    let mut listed = Vec::new();
    let unknown = !temperatures
        .iter()
        .any(|sensor| sensor.id == source.sensor_id);
    if unknown && search.is_none() {
        listed.push(Listed {
            heading: words.sensor_gone_group().to_owned(),
            options: vec![(source.sensor_id.to_owned(), short(source.sensor_id))],
        });
    }
    listed.extend(shown.into_iter().map(|group| {
        Listed {
            heading: words.device_group(&group.title, group.detail.as_deref()),
            options: group
                .sensors
                .iter()
                .map(|sensor| {
                    (
                        sensor.id.clone(),
                        option_name(sensor, source.pending, words),
                    )
                })
                .collect(),
        }
    }));
    listed
}

/// A choice from the list, as it is reported (`choose`): only another
/// sensor than the one chosen.
pub(crate) fn chosen(value: &str, sensor_id: &str) -> Option<String> {
    (!value.is_empty() && value != sensor_id).then(|| value.to_owned())
}

/// What the picker keeps from frame to frame: whether its list is open,
/// what was typed since it opened, and the option the keys stand on.
#[derive(Debug, Clone, Default)]
struct Pick {
    open: bool,
    search: Option<String>,
    highlighted: Option<String>,
    scrolled: f32,
}

/// Draws the section from `top`; says where it ends, and the sensor chosen
/// in this frame, if one was.
#[expect(
    clippy::too_many_lines,
    reason = "the section's two lines and its list in the document's order"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    column: Column,
    top: f32,
    source: &Source<'_>,
    ctx: &Ctx<'_>,
    state: &mut State,
) -> (f32, Option<String>) {
    let words = ctx.words;
    let palette = ctx.palette;
    let (left, width) = (column.inner_left(), column.inner_width());
    let right = left + width;
    let painter = ui.painter();
    let said = said(source, words);
    let y = top;

    // The picker.
    let line = column.field(ui, y, false, palette);
    form::name(
        ui,
        words.sensor_label(),
        left,
        line + (PICK_HEIGHT - form::body_line()) / 2.0,
        palette,
    );
    let pick_width = PICK_SHARE * width;
    let pick = Rect::from_min_size(
        pos2(right - pick_width, line),
        vec2(pick_width, PICK_HEIGHT),
    );
    let kept_id = id.with("pick");
    let mut kept: Pick = ui.data(|data| data.get_temp(kept_id)).unwrap_or_default();
    let field_id = id.with("search");
    let focused = ui.ctx().memory(|memory| memory.has_focus(field_id));
    let boxed = snapped(ui, pick);
    painter.rect_filled(boxed, radius(4.0), palette.bg_sunken);
    painter.rect_stroke(
        boxed,
        radius(4.0),
        Stroke::new(
            1.0,
            if focused || kept.open {
                palette.accent
            } else {
                palette.line_strong
            },
        ),
        StrokeKind::Inside,
    );
    // The button that opens the list, a line of `line_soft` before it.
    let button = Rect::from_min_max(
        pos2(pick.max.x - 1.0 - BUTTON, pick.min.y + 1.0),
        pos2(pick.max.x - 1.0, pick.max.y - 1.0),
    );
    painter.rect_filled(
        snapped(
            ui,
            Rect::from_min_size(button.min, vec2(1.0, button.height())),
        ),
        0.0,
        palette.line_soft,
    );
    let opener = ui
        .interact(button, id.with("open"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    Told::button(words.sensor_list()).on(ui, &opener);
    state.focus.stop(ui, &opener, Ring::around(button, 0.0));
    let arrow = Text::new(
        painter,
        "▾",
        Face::Body,
        size::BODY,
        0.0,
        if opener.hovered() {
            palette.ink
        } else {
            palette.ink_faint
        },
    );
    arrow.paint_in_line(
        painter,
        pos2(
            button.min.x + 1.0 + look::SPACE[2],
            pick.min.y + (PICK_HEIGHT - form::body_line()) / 2.0,
        ),
        form::body_line(),
    );
    if crate::shell::focus::activated(ui, &opener, false) {
        kept.open = !kept.open;
        if !kept.open {
            kept.search = None;
        }
    }

    // The field: the name while nobody searches, the search once somebody
    // types.
    let inner = Rect::from_min_max(
        pos2(pick.min.x + 1.0 + look::SPACE[2], pick.min.y + 1.0),
        pos2(button.min.x - look::SPACE[2], pick.max.y - 1.0),
    );
    let mut text = kept.search.clone().unwrap_or_else(|| said.label.clone());
    let measure = Text::new(painter, "0", Face::Body, size::TEXT, 0.0, palette.ink);
    let text_line = line_height(size::TEXT);
    let field_rect = Rect::from_min_max(
        pos2(
            inner.min.x,
            inner.center().y - measure.galley_baseline() + measure.baseline_in(text_line)
                - text_line / 2.0,
        ),
        inner.max,
    );
    let mut child = crate::shell::child(ui, field_rect, inner.intersect(ui.clip_rect()));
    let response = child.add(
        TextEdit::singleline(&mut text)
            .id(field_id)
            .font(look::body(size::TEXT))
            .text_color(palette.ink)
            .hint_text(words.sensor_search())
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .desired_width(field_rect.width()),
    );
    state.focus.stop(ui, &response, Ring::around(pick, 4.0));
    // A combo box of the sensors, labelled by the text before it.
    ui.ctx()
        .accesskit_node_builder(field_id, |node| node.set_role(egui::Role::EditableComboBox));
    crate::shell::access::field(&child, &response);

    if response.gained_focus() {
        // The whole name selected, so that typing replaces it.
        if let Some(mut edit) = TextEdit::load_state(ui.ctx(), field_id) {
            edit.cursor.set_char_range(Some(CCursorRange::two(
                CCursor::new(0),
                CCursor::new(text.chars().count()),
            )));
            edit.store(ui.ctx(), field_id);
        }
    }
    if response.changed() {
        kept.search = Some(text.clone());
        kept.open = true;
    }

    // The list.
    let mut picked = None;
    if kept.open {
        let shown = listed(source, kept.search.as_deref(), words);
        if let Some(value) = list(ui, id, pick, &shown, source, &mut kept, ctx) {
            picked = chosen(&value, source.sensor_id);
            kept.open = false;
        }
        // Read before the input is: the screen's size is the context's, which
        // the input's closure holds.
        let sheet = list_rect(pick, &shown, ui);
        let (escape, beside) = ui.input(|input| {
            (
                input.key_pressed(Key::Escape),
                input.pointer.any_pressed()
                    && input
                        .pointer
                        .interact_pos()
                        .is_some_and(|at| !pick.contains(at) && !sheet.contains(at)),
            )
        });
        if escape || beside {
            kept.open = false;
        }
        if !kept.open {
            kept.search = None;
            kept.highlighted = None;
            kept.scrolled = 0.0;
        }
    }
    ui.data_mut(|data| data.insert_temp(kept_id, kept));

    // What the sensor reads, under the picker.
    let line = line + PICK_HEIGHT + LINE_GAP;
    let body = form::body_line();
    let unit = words.unit("temperature", said.drawn);
    let figure = words.reading(said.drawn, "temperature");
    let mark = ValueMark::new(
        painter,
        said.measured,
        said.quality.as_ref(),
        false,
        source.now_ms,
        true,
        palette,
        words,
    );
    let mark_room = mark
        .as_ref()
        .map_or(0.0, |mark| mark.width() + look::SPACE[4]);
    let unit_text = Text::new(
        painter,
        &unit,
        Face::Mono,
        size::SMALL,
        0.0,
        palette.ink_faint,
    );
    let figure_text = Text::new(painter, &figure, Face::Mono, size::BODY, 0.0, palette.ink);
    let set_right = right - mark_room;
    let set_width = figure_text.width() + 3.0 + unit_text.width();
    let mut tags: Vec<(Tag, Option<&str>)> = Vec::new();
    if said.custom {
        tags.push((Tag::plain(painter, words.custom_tag(), palette), None));
    }
    if said.odd {
        let edge = look::mix_oklab(palette.warn, 0.45, palette.line);
        tags.push((
            Tag::new(painter, words.implausible(), palette.warn, edge),
            None,
        ));
    }
    if said.computed {
        // Not the service's reading, and said beside the number (ADR-0111).
        tags.push((Tag::plain(painter, words.computed_here(), palette), None));
    }
    if said.frozen {
        tags.push((
            Tag::plain(painter, words.source_still_mark(), palette),
            Some(words.source_still()),
        ));
    }
    let tags_width: f32 = tags
        .iter()
        .map(|(tag, _)| tag.width() + look::SPACE[4])
        .sum();
    let label_room = (set_right - set_width - look::SPACE[4] - tags_width - left).max(0.0);
    let label = Clipped::new(
        painter,
        &short(source.sensor_id),
        Face::Body,
        size::BODY,
        0.0,
        palette.ink_dim,
        label_room,
    );
    label.show(
        ui,
        id.with("id"),
        left,
        line + label.text.baseline_in(body),
        body,
        palette,
        state,
    );
    let mut x = left + label.width() + look::SPACE[4];
    for (index, (tag, says)) in tags.iter().enumerate() {
        tag.show(
            ui,
            id.with(("tag", index)),
            pos2(x, line + (body - tag.height()) / 2.0),
            *says,
            palette,
            state,
        );
        x += tag.width() + look::SPACE[4];
    }
    let unit_x = set_right - unit_text.width();
    let figure_x = unit_x - 3.0 - figure_text.width();
    let (ascent, _) = crate::shell::text::letters(Face::Mono, size::BODY);
    let (small_ascent, _) = crate::shell::text::letters(Face::Mono, size::SMALL);
    let why = figure_why(None, said.quality.as_ref(), source.now_ms, words);
    crate::components::hint::show(
        ui,
        id.with("figure"),
        &figure_text,
        figure_x,
        line + 2.0 + ascent,
        16.0,
        why.as_deref(),
        palette,
        state,
    );
    unit_text.paint_on_baseline(painter, unit_x, line + 5.0 + small_ascent);
    if let Some(mark) = mark {
        mark.show(
            ui,
            id.with("mark"),
            pos2(right - mark.width(), line + (body - mark.height()) / 2.0),
            palette,
            state,
        );
    }
    let mut y = line + body;
    if let Some((hint, tone)) = &said.hint {
        y += HINT_GAP;
        let colour = match tone {
            Tone::Faint => palette.ink_faint,
            Tone::Warn => palette.warn,
        };
        y += form::hint(ui, hint, left, width, y, colour);
    }
    (y + form::FIELD_Y, picked)
}

/// A group's heading (padded 3 px above and below, 8 px beside), an option
/// (padded 4 px and 8 px), and the space between two groups.
fn heading_height() -> f32 {
    line_height(size::SMALL) + 6.0
}

fn item_height() -> f32 {
    line_height(size::TEXT) + 2.0 * look::SPACE[1]
}

const GROUP_GAP: f32 = 2.0 * look::SPACE[1] + 1.0;

/// How tall the list's content is.
fn content_height(shown: &[Listed]) -> f32 {
    if shown.is_empty() {
        return line_height(size::TEXT) + 2.0 * look::SPACE[2];
    }
    let mut height = 0.0;
    for (index, group) in shown.iter().enumerate() {
        if index > 0 {
            height += GROUP_GAP;
        }
        #[expect(clippy::cast_precision_loss, reason = "a few sensors")]
        let options = group.options.len() as f32;
        height += heading_height() + item_height() * options;
    }
    height
}

/// The list's box: under the picker, at its right end.
fn list_rect(pick: Rect, shown: &[Listed], ui: &Ui) -> Rect {
    let screen = ui.ctx().content_rect();
    let width = LIST_WIDTH.min(screen.width() - 32.0);
    let height = (content_height(shown) + 2.0 * (look::SPACE[1] + 1.0))
        .min(LIST_HEIGHT.min(0.6 * screen.height()));
    Rect::from_min_size(
        pos2(pick.max.x - width, pick.max.y + LIST_OFFSET),
        vec2(width, height),
    )
}

/// Draws the list in a layer of its own; says the option chosen, by its
/// identifier.
#[expect(
    clippy::too_many_lines,
    reason = "the list, its options' readings and the frame's keyboard"
)]
fn list(
    ui: &Ui,
    id: Id,
    pick: Rect,
    shown: &[Listed],
    source: &Source<'_>,
    kept: &mut Pick,
    ctx: &Ctx<'_>,
) -> Option<String> {
    let palette: &Palette = ctx.palette;
    let words = ctx.words;
    let rect = list_rect(pick, shown, ui);
    let sheet = layer(ui, "sensor pick", Order::Foreground, rect);
    let painter = sheet.painter();
    shadow(painter, rect, look::RADIUS, &palette.shadow_pop);
    painter.rect_filled(rect, CornerRadius::same(6), palette.bg_panel);
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0, palette.line),
        StrokeKind::Inside,
    );
    let inner = rect.shrink(1.0 + look::SPACE[1]);
    let content = content_height(shown);
    let room = (content - inner.height()).max(0.0);
    let hovered = ui.input(|input| {
        input
            .pointer
            .hover_pos()
            .is_some_and(|at| rect.contains(at))
    });
    if hovered {
        let wheel = ui.input(|input| input.smooth_scroll_delta.y);
        kept.scrolled = (kept.scrolled - wheel).clamp(0.0, room);
    }
    kept.scrolled = kept.scrolled.clamp(0.0, room);
    let clipped = painter.with_clip_rect(inner.intersect(painter.clip_rect()));
    // The scroll bar's box: the options' height, to the edge at the right,
    // its strip there (`shell/scroll.rs`); the options give it what the 4 px
    // of padding leave it short of while the list scrolls.
    let boxed = Rect::from_min_max(inner.min, pos2(rect.max.x - 1.0, inner.max.y));
    let bar = scroll::Bar {
        id: id.with("bar"),
        layer: sheet.layer_id(),
        strip: scroll::strip(boxed, scroll::Axis::Down),
        clip: boxed.intersect(sheet.clip_rect()),
        axis: scroll::Axis::Down,
        length: inner.height(),
        most: room,
    };
    let inner = Rect::from_min_max(
        inner.min,
        pos2(
            inner.max.x
                - if room > 0.0 {
                    (scroll::ROOM - look::SPACE[1]).max(0.0)
                } else {
                    0.0
                },
            inner.max.y,
        ),
    );
    if shown.is_empty() {
        Text::new(
            &clipped,
            words.sensor_none_found(),
            Face::Body,
            size::TEXT,
            0.0,
            palette.ink_faint,
        )
        .paint_in_line(
            &clipped,
            pos2(inner.min.x + look::SPACE[3], inner.min.y + look::SPACE[2]),
            line_height(size::TEXT),
        );
        return None;
    }
    // The keys walk the options: down and up, Enter chooses.
    let all: Vec<&str> = shown
        .iter()
        .flat_map(|group| group.options.iter().map(|(value, _)| value.as_str()))
        .collect();
    let (down, up, enter) = ui.input(|input| {
        (
            input.key_pressed(Key::ArrowDown),
            input.key_pressed(Key::ArrowUp),
            input.key_pressed(Key::Enter),
        )
    });
    let at = kept
        .highlighted
        .as_deref()
        .and_then(|highlighted| all.iter().position(|each| *each == highlighted));
    if down || up {
        let next = match (at, down) {
            (None, true) => 0,
            (None, false) => all.len().saturating_sub(1),
            (Some(at), true) => (at + 1).min(all.len().saturating_sub(1)),
            (Some(at), false) => at.saturating_sub(1),
        };
        kept.highlighted = all.get(next).map(|each| (*each).to_owned());
    }
    let mut picked = None;
    if enter && let Some(highlighted) = kept.highlighted.clone() {
        picked = Some(highlighted);
    }
    let text_line = line_height(size::TEXT);
    let small = line_height(size::SMALL);
    let mut y = inner.min.y - kept.scrolled;
    for (index, group) in shown.iter().enumerate() {
        if index > 0 {
            y += look::SPACE[1];
            clipped.rect_filled(
                Rect::from_min_size(pos2(inner.min.x, y), vec2(inner.width(), 1.0)),
                0.0,
                palette.line_soft,
            );
            y += 1.0 + look::SPACE[1];
        }
        let heading = Clipped::new(
            &clipped,
            &group.heading,
            Face::Body,
            size::SMALL,
            0.0,
            palette.ink_faint,
            inner.width() - 2.0 * look::SPACE[3],
        );
        heading
            .text
            .paint_in_line(&clipped, pos2(inner.min.x + look::SPACE[3], y + 3.0), small);
        y += heading_height();
        for (value, name) in &group.options {
            let item =
                Rect::from_min_size(pos2(inner.min.x, y), vec2(inner.width(), item_height()));
            let visible = item.intersect(inner);
            let response =
                sheet.interact(visible, id.with(("option", value.as_str())), Sense::click());
            Told::new(egui::Role::ListBoxOption)
                .named(name)
                .selected(value == source.sensor_id)
                .on(&sheet, &response);

            if response.hovered() {
                kept.highlighted = Some(value.clone());
            }
            let selected = value == source.sensor_id;
            let lit = kept.highlighted.as_deref() == Some(value.as_str());
            if lit {
                clipped.rect_filled(item, CornerRadius::same(4), palette.bg_row_hot);
            }
            if selected {
                clipped.rect_filled(
                    Rect::from_min_size(item.min, vec2(2.0, item.height())),
                    0.0,
                    palette.accent,
                );
            }
            let ink = if selected || lit {
                palette.ink
            } else {
                palette.ink_dim
            };
            // Its reading at the right end, its mark before it, its name in
            // what is left.
            let reading = (source.reading)(value);
            let figure = Text::new(
                &clipped,
                &words.reading(reading, "temperature"),
                Face::Mono,
                size::TEXT,
                0.0,
                ink,
            );
            let unit = Text::new(
                &clipped,
                &words.unit("temperature", reading),
                Face::Mono,
                size::SMALL,
                0.0,
                palette.ink_faint,
            );
            let right = item.max.x - look::SPACE[3];
            let baseline = item.min.y + look::SPACE[1] + figure.baseline_in(text_line);
            unit.paint_on_baseline(&clipped, right - unit.width(), baseline);
            let figure_x = right - unit.width() - 3.0 - figure.width();
            figure.paint_on_baseline(&clipped, figure_x, baseline);
            let mut name_right = figure_x - look::SPACE[3];
            let sensor = source.sensors.iter().find(|each| &each.id == value);
            if sensor.is_some_and(|sensor| implausible(sensor, reading)) {
                let edge = look::mix_oklab(palette.warn, 0.45, palette.line);
                let tag = Tag::new(&clipped, words.implausible(), palette.warn, edge);
                let tag_x = name_right - tag.width();
                tag.paint(&clipped, pos2(tag_x, item.center().y - tag.height() / 2.0));
                name_right = tag_x - look::SPACE[3];
            }
            let shown_name = Clipped::new(
                &clipped,
                name,
                Face::Body,
                size::TEXT,
                0.0,
                ink,
                (name_right - item.min.x - look::SPACE[3]).max(0.0),
            );
            shown_name
                .text
                .paint_on_baseline(&clipped, item.min.x + look::SPACE[3], baseline);
            if response.clicked() {
                picked = Some(value.clone());
            }
            y += item_height();
        }
    }
    kept.scrolled = scroll::bar(&sheet, &bar, kept.scrolled, palette);
    picked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices::{KnownNames, Naming};
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn sensor(id: &str, name: &str) -> SensorInfo {
        SensorInfo {
            id: id.to_owned(),
            trust: None,
            kind: "temperature".to_owned(),
            name: name.to_owned(),
            wiring: None,
        }
    }

    fn sensors() -> Vec<SensorInfo> {
        vec![
            sensor("cpu/0/temp/package", "Prozessor"),
            sensor("storage/0/temperature", "Datenträger"),
            SensorInfo {
                kind: "fan".to_owned(),
                ..sensor("lpc/nct6779d/fan/0", "CPU-Lüfter")
            },
        ]
    }

    fn reading(id: &str) -> Option<f64> {
        match id {
            "cpu/0/temp/package" => Some(55.0),
            "lpc/nct6779d/temp/1" => Some(112.0),
            "lpc/nct6779d/temp/2" => Some(46.5),
            _ => None,
        }
    }

    fn no_quality(_: &str) -> Option<ValueQuality> {
        None
    }

    fn not_pending(_: &str) -> bool {
        false
    }

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    /// The section's facts on a sensor of a list, with the device of each
    /// identifier named after `system.info`.
    fn with<T>(
        id: &str,
        sensors: &[SensorInfo],
        pending: &dyn Fn(&str) -> bool,
        quality: &dyn Fn(&str) -> Option<ValueQuality>,
        frozen: &[String],
        then: impl FnOnce(&Source<'_>, &dyn Words) -> T,
    ) -> T {
        let speech = speech();
        let info = super::super::sensorpick::tests::info();
        let naming = Naming::new(Some(&info), KnownNames::default(), &*speech);
        let device = |id: &str| naming.of(id);
        let source = Source {
            sensor_id: id,
            sensors,
            pending,
            reading: &reading,
            quality,
            frozen,
            device: &device,
            now_ms: 0,
            computed: None,
        };
        then(&source, &*speech)
    }

    /// The field says the chosen sensor's
    /// name; the list offers the temperatures with what each reads; a
    /// stored sensor no longer reported is kept, in a group of its own.
    #[test]
    fn the_temperatures_are_offered_and_a_gone_one_kept() {
        let all = sensors();
        with(
            "cpu/0/temp/package",
            &all,
            &not_pending,
            &no_quality,
            &[],
            |source, words| {
                assert_eq!(said(source, words).label, "Prozessor");
                let options: Vec<String> = listed(source, None, words)
                    .iter()
                    .flat_map(|group| group.options.iter().map(|(id, _)| id.clone()))
                    .collect();
                assert_eq!(options, ["cpu/0/temp/package", "storage/0/temperature"]);
                assert!(said(source, words).hint.is_none());
            },
        );
        with(
            "storage/9/temperature",
            &all,
            &not_pending,
            &no_quality,
            &[],
            |source, words| {
                assert_eq!(said(source, words).label, short("storage/9/temperature"));
                let shown = listed(source, None, words);
                assert_eq!(shown[0].heading, words.sensor_gone_group());
                assert_eq!(shown[0].options[0].0, "storage/9/temperature");
            },
        );
        // The chosen sensor chosen again is no change; another is reported
        // by its identifier.
        assert_eq!(chosen("cpu/0/temp/package", "cpu/0/temp/package"), None);
        assert_eq!(
            chosen("storage/0/temperature", "cpu/0/temp/package").as_deref(),
            Some("storage/0/temperature")
        );
        assert_eq!(chosen("", "cpu/0/temp/package"), None);
    }

    /// Grouped by device and the made-up ones apart; found the way the
    /// palette finds; nothing found said.
    #[test]
    fn the_list_is_grouped_and_searched() {
        let mut all = sensors();
        all.push(sensor("lpc/nct6779d/temp/2", "CPUTIN"));
        all.push(sensor("custom/0", "Mittelwert"));
        all.push(sensor("lpc/nct6779d/temp/1", "SYSTIN"));
        let pending = |id: &str| id == "custom/0";
        with(
            "cpu/0/temp/package",
            &all,
            &pending,
            &no_quality,
            &[],
            |source, words| {
                let headings: Vec<String> = listed(source, None, words)
                    .iter()
                    .map(|group| group.heading.clone())
                    .collect();
                assert_eq!(
                    headings,
                    [
                        "Intel Core i7-3770K".to_owned(),
                        words.device_group("Datenträger", Some("storage/0")),
                        "Nuvoton NCT6779D".to_owned(),
                        words.custom_sensors().to_owned(),
                    ]
                );
                let found = |search: &str| -> Vec<String> {
                    listed(source, Some(search), words)
                        .iter()
                        .flat_map(|group| group.options.iter().map(|(id, _)| id.clone()))
                        .collect()
                };
                assert_eq!(found("systin"), ["lpc/nct6779d/temp/1"]);
                assert_eq!(found("temperature storage"), ["storage/0/temperature"]);
                assert_eq!(found("nichts dergleichen"), Vec::<String>::new());
                // A sensor not applied yet says so in its option.
                let custom = listed(source, Some("mittelwert"), words);
                assert_eq!(
                    custom[0].options[0].1,
                    format!("Mittelwert ({})", words.pending())
                );
            },
        );
    }

    /// A board input that reads like nothing is connected is marked, and
    /// why is said in the colour of a warning.
    #[test]
    fn an_implausible_input_is_marked_and_said() {
        let all = vec![
            sensor("lpc/nct6779d/temp/1", "SYSTIN"),
            sensor("lpc/nct6779d/temp/2", "CPUTIN"),
        ];
        with(
            "lpc/nct6779d/temp/1",
            &all,
            &not_pending,
            &no_quality,
            &[],
            |source, words| {
                let said = said(source, words);
                assert!(said.odd);
                assert_eq!(said.hint, Some((words.implausible_why(), Tone::Warn)));
            },
        );
        with(
            "lpc/nct6779d/temp/2",
            &all,
            &not_pending,
            &no_quality,
            &[],
            |source, words| {
                assert!(!said(source, words).odd);
            },
        );
    }

    /// A stale value: its last one drawn, and that the curve has none
    /// valid; a missing one: that the sensor reports none. A source the
    /// service lists as standing still is marked, and no other.
    #[test]
    fn a_stale_a_missing_and_a_still_source_are_said_apart() {
        let all = sensors();
        let stale = |id: &str| {
            (id == "storage/0/temperature").then_some(ValueQuality {
                index: 1,
                state: ValueState::Stale,
                last: Some(41.0),
                since: None,
            })
        };
        let name = short("storage/0/temperature");
        with(
            "storage/0/temperature",
            &all,
            &not_pending,
            &stale,
            &[],
            |source, words| {
                let said = said(source, words);
                assert_eq!(said.drawn, Some(41.0));
                assert_eq!(said.hint, Some((words.source_stale(&name), Tone::Faint)));
            },
        );
        let missing = |id: &str| {
            (id == "storage/0/temperature").then_some(ValueQuality {
                index: 1,
                state: ValueState::Missing,
                last: None,
                since: None,
            })
        };
        with(
            "storage/0/temperature",
            &all,
            &not_pending,
            &missing,
            &[],
            |source, words| {
                assert_eq!(
                    said(source, words).hint,
                    Some((words.source_gone(&name), Tone::Faint))
                );
            },
        );
        let still = ["cpu/0/temp/package".to_owned()];
        with(
            "cpu/0/temp/package",
            &all,
            &not_pending,
            &no_quality,
            &still,
            |source, words| {
                let said = said(source, words);
                assert!(said.frozen);
                assert_eq!(said.measured, Some(55.0));
            },
        );
        with(
            "storage/0/temperature",
            &all,
            &not_pending,
            &no_quality,
            &still,
            |source, words| {
                assert!(!said(source, words).frozen);
            },
        );
    }

    /// The section mounted alone (`a_section`), on the sensors of
    /// the file and what each reads; the sensors it reports kept.
    mod mounted {
        use super::*;
        use crate::pages::curve_editor::parameters::mounted::{COLUMN, Draw, Mounted, Panel};

        fn a_section(sensor_id: &str, unit: Option<&str>) -> Mounted<String> {
            let id = sensor_id.to_owned();
            let all = sensors();
            let mut draw: Box<Draw<'static, _>> = Box::new(
                move |ui: &Ui, ctx: &Ctx<'_>, state: &mut State, picked: &mut Vec<String>| {
                    let info = super::super::super::sensorpick::tests::info();
                    let naming = Naming::new(Some(&info), KnownNames::default(), ctx.words);
                    let device = |id: &str| naming.of(id);
                    let source = Source {
                        sensor_id: &id,
                        sensors: &all,
                        pending: &not_pending,
                        reading: &reading,
                        quality: &no_quality,
                        frozen: &[],
                        device: &device,
                        now_ms: 0,
                        computed: None,
                    };
                    let (_, chosen) = show(
                        ui,
                        Id::NULL.with("sensor"),
                        COLUMN,
                        20.0,
                        &source,
                        ctx,
                        state,
                    );
                    picked.extend(chosen);
                },
            );
            let locale = Locale::restore(Some("de"), unit, "de-DE");
            (Panel::open(locale, &mut draw), draw)
        }

        /// It "is a combobox under the label it
        /// had", which shows what is chosen while nobody searches.
        #[test]
        fn is_a_combobox_under_the_label_it_had() {
            let (panel, _) = a_section("cpu/0/temp/package", None);
            let field = panel.control(panel.speech().sensor_label());
            assert_eq!(field.role, egui::Role::EditableComboBox);
            assert_eq!(field.value.as_deref(), Some("Prozessor"));
        }

        /// "asks for nothing by itself when the sensor has gone": drawing
        /// the stray option is not choosing it.
        #[test]
        fn asks_for_nothing_by_itself_when_the_sensor_has_gone() {
            let (mut panel, mut draw) = a_section("storage/9/temperature", None);
            let list = panel.speech().sensor_list();
            panel.press(list, &mut draw);
            assert!(
                panel
                    .every()
                    .iter()
                    .any(|said| said.role == egui::Role::ListBoxOption),
                "the list is open"
            );
            assert_eq!(panel.asked, Vec::<String>::new());
        }

        /// It "reads the sensor in
        /// °F, the scale of the graph beside it": 55 °C is 131 °F.
        #[test]
        fn reads_the_sensor_in_fahrenheit_the_scale_of_the_graph_beside_it() {
            let (panel, _) = a_section("cpu/0/temp/package", Some("fahrenheit"));
            let texts = panel.texts().join(" ");
            assert!(texts.contains("131,0"), "{texts}");
            assert!(texts.contains("°F"), "{texts}");
            assert!(!texts.contains("°C"), "{texts}");
        }
    }
}
