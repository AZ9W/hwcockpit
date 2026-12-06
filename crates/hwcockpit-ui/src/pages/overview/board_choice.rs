// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The list of the board's values to choose from (ADR-0159), in the frame
//! of the window's dialogs (`dialogs/shell.rs`).
//!
//! One group per kind - temperatures, fans, voltages - and a row per value:
//! its box, which puts it in the system state or takes it out, its glyph,
//! the field that names it, the chip's own name for the input, what cannot
//! be right about it and where its figure comes from, and its reading. A
//! tick or a name is stored at once, with `config.put` through the bridge's
//! desk; the bridge reads the stored
//! configuration again afterwards, and the list follows it. "Erstauswahl
//! wiederherstellen" takes the stored choice away, so that the window's
//! first choice stands again.
//!
//! **The frame is the window's dialog**: `bg_panel`
//! inside an edge of `line`, padded 16 px, 640 px wide and no wider
//! than the window less 32, in the middle of the window over the scrim and
//! no taller than the window less 48, the list giving way to it and
//! scrolling in itself - to a control the keyboard reaches out of sight as
//! well (`scroll.rs`); Escape, the button "Schließen" and a press on the
//! scrim close it. Laid out to the boxes measured at 1240 by 760 on
//! 2026-10-30: the frame at 24 and 712 high as it opens
//! (the list cut to 515.84), at 41.37 and 677.27 once a choice is stored and
//! the sentence about the first choice has gone; a group's heading inside
//! a heading's margins of 11 px, rows 25.39 high and 29.39 apart, the field's
//! name at 12 px.
//!
//! The keyboard stays inside while it stands - its boxes, its fields and
//! its buttons are the stops of its own order - and goes back to "Werte
//! wählen" as it closes (the shell's trap, `dialogs/shell.rs`).

use hwcockpit_config::Config;
use hwcockpit_ipc::{ConfigPut, ConfigResult, methods};
use std::collections::BTreeMap;

use egui::{
    Color32, CornerRadius, Id, Key, Rect, Sense, Stroke, StrokeKind, TextEdit, Ui, pos2, vec2,
};

use super::board::{
    BOARD_KINDS, Board, BoardValue, toggled_choice, with_board_choice, with_sensor_name,
};
use crate::components::hint;
use crate::dialogs::shell::{self, Action, Spec};
use crate::look::{self, Controls, Palette, size};
use crate::pages::overview::Cx;
use crate::requests::{Answer, Reply};
use crate::shell::access::Told;
use crate::shell::focus::{Ring, activated};
use crate::shell::icons::{self, Icon};
use crate::shell::scroll::{Axis, Scroller};
use crate::shell::snapped;
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::words::Words;

/// The dialog's width and how far it keeps from the
/// window's edges.
const WIDTH: f32 = 640.0;
const MARGIN: f32 = 16.0;

/// Its padding (16 px) and the gap between its parts (10 px).
const PAD: f32 = look::SPACE[7];
const GAP: f32 = look::SPACE[4];

/// The columns of a row: the box in its margins - 13 px, 4 px before it and
/// 3 after, measured 20 px of column -, the glyph, the field, the pin
/// (6 em), the notes (11 em) and the reading (7 em) at 14 px,
/// 8 px apart.
const CHECK: f32 = 13.0;
const CHECK_LEFT: f32 = 4.0;
const CHECK_COLUMN: f32 = CHECK_LEFT + CHECK + 3.0;
const PIN: f32 = 6.0 * size::BODY;
const NOTES: f32 = 11.0 * size::BODY;
const VALUE: f32 = 7.0 * size::BODY;
const COLUMN_GAP: f32 = look::SPACE[3];

/// The name's field's padding: 3 px above and below, 6 px beside.
const FIELD_Y: f32 = 3.0;
const FIELD_X: f32 = look::SPACE[2];

/// A change to the stored configuration, made to the configuration itself, so
/// that a field it names is the compiler's to check.
type Change = Box<dyn FnOnce(&mut Config)>;

/// What the list keeps from frame to frame.
#[derive(Debug, Clone, Default)]
pub(crate) struct Kept {
    /// Whether a change is on its way; a second waits for the first.
    pub(crate) saving: bool,
    /// Why the last change did not go through; cleared by the next.
    pub(crate) problem: Option<String>,
    /// The names being typed, by value, until they are stored.
    pub(crate) typed: BTreeMap<String, String>,
    /// How far the list is scrolled where the window is too short for it.
    pub(crate) scroll: f32,
}

/// What came of storing a change: nothing to say, or why it was refused.
pub(crate) fn answered(kept: &mut Kept, answer: &Answer, words: &dyn Words) {
    kept.saving = false;
    kept.problem = match answer {
        Ok(_) => None,
        Err(failure) => {
            let issues = failure
                .data
                .as_ref()
                .and_then(|data| data.get("issues"))
                .and_then(serde_json::Value::as_array)
                .map(|issues| {
                    issues
                        .iter()
                        .filter_map(|issue| {
                            issue.get("message").and_then(serde_json::Value::as_str)
                        })
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .unwrap_or_default();
            Some(words.store_refusal(&failure.said(), &issues))
        }
    };
}

/// Hands one change to the service (`store`): nothing while one is on its
/// way or where nothing may be changed.
fn store(kept: &mut Kept, cx: &mut Cx<'_>, locked: bool, change: impl FnOnce(&mut Config)) {
    if kept.saving || locked {
        return;
    }
    let Some(stored) = cx
        .model
        .profiles
        .as_ref()
        .and_then(|profiles| profiles.stored.as_ref())
    else {
        return;
    };
    // Changed as the configuration itself and handed over as the method's
    // parameters (ADR-0226): nothing is written out and read back on the way,
    // so nothing can fail to fit and go unsent.
    let params = payload(&stored.0, change);
    kept.saving = true;
    kept.problem = None;
    cx.state
        .requests
        .ask::<methods::ConfigPutStored>(&params, Reply::BoardStored);
}

/// What `config.put` is handed for a change to the stored configuration:
/// the configuration as it was read, changed, on the revision it was read
/// at - so that somebody else's store in between is refused as `conflict`
/// rather than overwritten (`stored.write`).
fn payload(stored: &ConfigResult, change: impl FnOnce(&mut Config)) -> ConfigPut {
    let mut config = stored.config.clone();
    change(&mut config);
    ConfigPut {
        base_revision: stored.revision,
        config,
        accept_warnings: false,
    }
}

/// The space a group takes over and under its heading: the heading's own
/// margin of an em at 11 px, and the group's 6 px under it.
const HEADING_MARGIN: f32 = size::SMALL;
const GROUP_GAP: f32 = look::SPACE[2];

/// The gap between the groups (12 px) and between the rows (4 px).
const GROUPS_GAP: f32 = look::SPACE[5];
const ROWS_GAP: f32 = look::SPACE[1];

/// The least height of the list where the window is too short for all of
/// it (8 times the body's size), and how far the dialog keeps from the
/// window's top and foot (48 px together).
const GROUPS_LEAST: f32 = 8.0 * 16.0;
const KEEP_CLEAR: f32 = 48.0;

/// A row's height: the field - a line of `size::TEXT`, 3 px above and below
/// and its edge - and at least `TARGET` (measured 25.39).
fn row_height() -> f32 {
    (line_height(size::TEXT) + 2.0 * (FIELD_Y + 1.0)).max(look::TARGET)
}

/// A group's height: its heading with its margins, the gap, and its rows.
fn group_height(rows: usize) -> f32 {
    #[expect(clippy::cast_precision_loss, reason = "a few dozen rows")]
    let rows = rows as f32;
    2.0 * HEADING_MARGIN
        + line_height(size::SMALL)
        + GROUP_GAP
        + rows * row_height()
        + (rows - 1.0).max(0.0) * ROWS_GAP
}

/// The list's height as tall as it is: its groups and the gaps between.
fn groups_height(counts: &[usize]) -> f32 {
    #[expect(clippy::cast_precision_loss, reason = "three groups")]
    let gaps = GROUPS_GAP * counts.len().saturating_sub(1) as f32;
    counts.iter().map(|count| group_height(*count)).sum::<f32>() + gaps
}

/// Where the dialog stands in a window this large, with `rest` - everything
/// but the list - and the list `groups` tall as it is: in the middle of the
/// window, and no taller than the window less 48, the list giving way and
/// scrolling in itself, down to its least. Says the frame and how tall the list is drawn.
fn frame_of(screen: Rect, width: f32, rest: f32, groups: f32) -> (Rect, f32) {
    let most = screen.height() - KEEP_CLEAR;
    let shown = if rest + groups > most {
        (most - rest).max(GROUPS_LEAST.min(groups))
    } else {
        groups
    };
    let height = rest + shown;
    let frame = Rect::from_min_size(
        pos2(
            screen.center().x - width / 2.0,
            screen.center().y - height / 2.0,
        ),
        vec2(width, height),
    );
    (frame, shown)
}

/// Draws the list over the window; says whether it still stands.
#[expect(
    clippy::too_many_lines,
    reason = "the dialog's parts in the document's order"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    kept: &mut Kept,
    board: &Board,
    locked: Option<&str>,
    palette: &Palette,
    cx: &mut Cx<'_>,
) -> bool {
    let speech = cx.state.speech;
    let words: &dyn Words = &*speech;
    let screen = ui.ctx().content_rect();
    let width = WIDTH.min(screen.width() - 2.0 * MARGIN);
    let inner = width - 2.0 * (PAD + 1.0);
    let painter = ui.painter().clone();

    // What it says, laid out to measure it: the heading, the sentences, the
    // list, why the last change was refused, the foot - 10 px apart.
    let heading = Text::new(
        &painter,
        words.board_choice(),
        Face::Semibold,
        size::HEAD,
        0.0,
        palette.ink,
    );
    let sentence =
        |said: &str, colour| wrapped(&painter, said, Face::Body, size::TEXT, colour, inner, 0.0);
    let mut hints: Vec<Vec<Text>> = vec![sentence(words.board_choice_hint(), palette.ink_dim)];
    if !board.kept {
        hints.push(sentence(words.board_first_choice(), palette.ink_dim));
    }
    if let Some(locked) = locked {
        hints.push(sentence(locked, palette.warn));
    }
    let groups: Vec<(&str, Vec<&BoardValue>)> = BOARD_KINDS
        .iter()
        .map(|kind| {
            (
                *kind,
                board
                    .values
                    .iter()
                    .filter(|value| value.kind == *kind)
                    .collect::<Vec<_>>(),
            )
        })
        .filter(|(_, values)| !values.is_empty())
        .collect();
    let problem = kept.problem.as_deref().map(|problem| {
        wrapped(
            &painter,
            problem,
            Face::Body,
            size::NOTE,
            palette.bad,
            inner,
            0.0,
        )
    });
    let text = line_height(size::TEXT);
    let note = line_height(size::NOTE);
    let foot = shell::action_height();
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let hints_height: f32 = hints
        .iter()
        .map(|lines| lines.len() as f32 * text + GAP)
        .sum();
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let problem_height = problem
        .as_ref()
        .map_or(0.0, |lines| lines.len() as f32 * note + GAP);
    let rest = 2.0 * (PAD + 1.0)
        + line_height(size::HEAD)
        + GAP
        + hints_height
        + GAP
        + problem_height
        + foot;
    let counts: Vec<usize> = groups.iter().map(|(_, values)| values.len()).collect();
    let natural = groups_height(&counts);
    let (frame, shown) = frame_of(screen, width, rest, natural);

    // The scrim, and the frame over it, in the window's one dialog frame.
    let mut dialog = shell::open(
        ui,
        id,
        Spec {
            width: WIDTH,
            alert: false,
            fractional: false,
        },
        frame.height() - 2.0 * (PAD + 1.0),
        palette,
        &mut cx.state.focus,
    );
    let painter = dialog.painter.clone();
    let left = dialog.inner.min.x;
    let mut y = dialog.inner.min.y;
    dialog.name(heading.text());
    dialog.describe(words.board_choice_hint());
    let sheet = &mut dialog.sheet;
    heading.paint_in_line(&painter, pos2(left, y), line_height(size::HEAD));
    y += line_height(size::HEAD) + GAP;
    for lines in &hints {
        for line in lines {
            line.paint_in_line(&painter, pos2(left, y), text);
            y += text;
        }
        y += GAP;
    }

    // The list, scrolled in itself where it is drawn shorter than it is.
    let list_rect = Rect::from_min_size(pos2(left, y), vec2(inner, shown));
    // A box that scrolls (`scroll.rs`): the wheel over it, and a control the
    // keyboard reaches in it brought into sight. It reaches into the frame's
    // right padding, whose 16 px hold its scroll bar beside the list; the
    // list itself is cut at its own box.
    let boxed = Rect::from_min_max(list_rect.min, pos2(list_rect.max.x + PAD, list_rect.max.y));
    let scroller = Scroller::open(
        sheet,
        id.with("list"),
        boxed,
        natural,
        kept.scroll,
        Axis::Down,
        &mut cx.state.focus,
    );
    kept.scroll = scroller.offset();
    let mut list = sheet.new_child(egui::UiBuilder::new().max_rect(list_rect));
    list.set_clip_rect(list_rect.intersect(sheet.clip_rect()));
    let list_painter = list.painter().clone();
    let field_width = inner - CHECK_COLUMN - size::BODY - PIN - NOTES - VALUE - 5.0 * COLUMN_GAP;
    let small = line_height(size::SMALL);
    let row = row_height();
    let mut pending: Option<Change> = None;
    let mut top = y - kept.scroll;
    for (kind, values) in &groups {
        Text::new(
            &list_painter,
            &words.board_group(kind).to_uppercase(),
            Face::Semibold,
            size::SMALL,
            0.08 * size::SMALL,
            palette.ink_faint,
        )
        .paint_in_line(&list_painter, pos2(left, top + HEADING_MARGIN), small);
        top += 2.0 * HEADING_MARGIN + small + GROUP_GAP;
        for value in values {
            let place = Rect::from_min_size(pos2(left, top), vec2(inner, row));
            let middle = place.center().y;
            // The box, with its margins round it (3 px, 4 at the left).
            let tick = Rect::from_min_size(
                pos2(left + CHECK_LEFT, middle - CHECK / 2.0),
                vec2(CHECK, CHECK),
            );
            let response = list.interact(
                tick.expand(3.0),
                id.with(("tick", &value.id)),
                if locked.is_none() {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            if locked.is_none() {
                cx.state
                    .focus
                    .trap_stop(&list, &response, Ring::around(tick, 2.0));
            }
            checkbox(
                &list_painter,
                &list,
                tick,
                value.chosen,
                &palette.controls,
                locked.is_some(),
            );
            Told::new(egui::Role::CheckBox)
                .named(&cx.state.speech.board_show(&value.name))
                .checked(value.chosen)
                .disabled(locked.is_some())
                .on(&list, &response);

            if locked.is_none() && activated(&list, &response, false) {
                let shown = board.chosen.clone();
                let all: Vec<BoardValue> = board.values.clone();
                let stored = board.stored.clone();
                let id = value.id.clone();
                let on = !value.chosen;
                pending = Some(Box::new(move |config: &mut Config| {
                    let refs: Vec<&BoardValue> = all.iter().collect();
                    let next = toggled_choice(&shown, &id, on, &refs, stored.as_deref());
                    with_board_choice(config, Some(&next));
                }));
            }
            let mut x = left + CHECK_COLUMN + COLUMN_GAP;
            // The glyph.
            icons::paint(
                &list,
                match value.kind {
                    "temperature" => Icon::Temperature,
                    "speed" => Icon::Speed,
                    _ => Icon::Voltage,
                },
                Rect::from_min_size(
                    pos2(x, middle - size::BODY / 2.0),
                    vec2(size::BODY, size::BODY),
                ),
                palette.ink_faint,
            );
            x += size::BODY + COLUMN_GAP;
            // The name's field, the hardware's name standing in it greyed:
            // 12 px, 3 px and 6 px inside its edge.
            let field = Rect::from_min_size(pos2(x, top), vec2(field_width.max(40.0), row));
            let boxed = snapped(&list, field);
            list_painter.rect_filled(boxed, CornerRadius::same(4), palette.bg_sunken);
            list_painter.rect_stroke(
                boxed,
                CornerRadius::same(4),
                Stroke::new(1.0, palette.line_strong),
                StrokeKind::Inside,
            );
            let typed = kept
                .typed
                .entry(value.id.clone())
                .or_insert_with(|| value.given.clone());
            let sample = Text::new(
                &list_painter,
                "Ag",
                Face::Body,
                size::TEXT,
                0.0,
                palette.ink,
            );
            let baseline = field.min.y + 1.0 + FIELD_Y + sample.baseline_in(text);
            let room = Rect::from_min_size(
                pos2(
                    field.min.x + 1.0 + FIELD_X,
                    baseline - sample.galley_baseline(),
                ),
                vec2(field.width() - 2.0 * (FIELD_X + 1.0), text),
            );
            let mut child = list.new_child(egui::UiBuilder::new().max_rect(room));
            let edit = child.add_enabled(
                locked.is_none(),
                TextEdit::singleline(typed)
                    .id(id.with(("name", &value.id)))
                    .frame(egui::Frame::NONE)
                    .margin(egui::Margin::ZERO)
                    .hint_text(
                        egui::RichText::new(&value.hardware)
                            .font(look::body(size::TEXT))
                            .color(palette.ink_faint),
                    )
                    .font(look::body(size::TEXT))
                    .text_color(palette.ink)
                    .desired_width(room.width())
                    .char_limit(64),
            );
            if locked.is_none() {
                cx.state
                    .focus
                    .trap_stop(&list, &edit, Ring::around(field, 4.0));
            }
            crate::components::number_field::name(
                &list,
                edit.id,
                &cx.state.speech.board_rename(&value.hardware),
            );
            // Read in its row, after the box - not where egui left it, ahead
            // of the whole list.
            crate::shell::access::field(&child, &edit);

            let committed = edit.lost_focus()
                || (edit.has_focus() && list.input(|input| input.key_pressed(Key::Enter)));
            if committed && typed.trim() != value.given && locked.is_none() {
                let id = value.id.clone();
                let name = typed.trim().to_owned();
                pending = Some(Box::new(move |config: &mut Config| {
                    with_sensor_name(config, &id, &name);
                }));
            }
            x += field.width() + COLUMN_GAP;
            // The pin, where the name it stands under is not the pin's.
            if let Some(pin) = value.pin.as_deref().filter(|pin| *pin != value.name) {
                Text::new(
                    &list_painter,
                    &format!("· {pin}"),
                    Face::Mono,
                    size::SMALL,
                    0.0,
                    palette.ink_dim,
                )
                .paint_in_line(&list_painter, pos2(x, middle - small / 2.0), small);
            }
            x += PIN + COLUMN_GAP;
            // What cannot be right, and where the figure comes from: each
            // with its dotted line, the two 2 px apart, in the middle
            // of the row.
            let marked = note + 1.0;
            let notes = usize::from(value.doubt.is_some()) + usize::from(value.divided);
            #[expect(clippy::cast_precision_loss, reason = "two notes")]
            let (lines, gaps) = (
                notes as f32 * marked,
                look::SPACE[0] * notes.saturating_sub(1) as f32,
            );
            let mut note_y = middle - f32::midpoint(lines, gaps);
            if let Some(doubt) = value.doubt {
                let said = Text::new(
                    &list_painter,
                    words.doubt_mark(doubt),
                    Face::Body,
                    size::NOTE,
                    0.0,
                    palette.warn,
                );
                let why = words.doubt_why(doubt);
                hint::show(
                    &list,
                    id.with(("doubt", &value.id)),
                    &said,
                    x,
                    note_y + said.baseline_in(note),
                    note,
                    Some(&why),
                    palette,
                    cx.state,
                );
                note_y += marked + look::SPACE[0];
            }
            if value.divided {
                let said = Text::new(
                    &list_painter,
                    words.board_divided(),
                    Face::Body,
                    size::NOTE,
                    0.0,
                    palette.ink_dim,
                );
                hint::show(
                    &list,
                    id.with(("divided", &value.id)),
                    &said,
                    x,
                    note_y + said.baseline_in(note),
                    note,
                    Some(words.board_divided_why()),
                    palette,
                    cx.state,
                );
            }
            // The reading, at the right end.
            let reading = Text::new(
                &list_painter,
                &super::figures::said(value.value, value.kind, words),
                Face::Mono,
                size::TEXT,
                0.0,
                palette.ink,
            );
            reading.paint_in_line(
                &list_painter,
                pos2(place.max.x - reading.width(), middle - text / 2.0),
                text,
            );
            top += row + ROWS_GAP;
        }
        top += GROUPS_GAP - ROWS_GAP;
    }
    kept.scroll = scroller.end(&list, palette, &mut cx.state.focus);
    y = list_rect.max.y + GAP;
    if let Some(lines) = &problem {
        // The problem is an alert.
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        crate::shell::access::live(
            sheet,
            Rect::from_min_size(pos2(left, y), vec2(inner, note * lines.len() as f32)),
            crate::shell::access::Tone::Alert,
        );
        for line in lines {
            line.paint_in_line(&painter, pos2(left, y), note);
            y += note;
        }
        y += GAP;
    }

    // The foot: the first choice back, where a choice is stored, and
    // "Schließen", at the right end, 8 px apart.
    let mut open = true;
    let mut actions = Vec::new();
    if board.kept {
        actions.push((
            id.with("restore"),
            Action::plain(words.board_restore()).disabled(locked.is_some()),
        ));
    }
    actions.push((id.with("close"), Action::plain(words.close())));
    match dialog.foot(y, &actions, palette, &mut cx.state.focus) {
        Some(index) if index + 1 == actions.len() => open = false,
        Some(_) => {
            pending = Some(Box::new(|config: &mut Config| {
                with_board_choice(config, None);
            }));
        }
        None => {}
    }
    if let Some(change) = pending {
        store(kept, cx, locked.is_some(), change);
    }
    if dialog.let_go(&cx.state.focus) {
        open = false;
    }
    if !open {
        kept.typed.clear();
        kept.problem = None;
        kept.scroll = 0.0;
    }
    open
}

/// The list's checkbox: 13 px with a corner of two, filled and ticked
/// where on (`checkbox` in `shell/log_strip.rs`, in the list's plain
/// colours); at 45 % where it may not be used.
///
/// Its plain colours are not the window's accent, which the strip with the log
/// uses: the field and edge unticked, and the fill and the tick ticked, in the
/// dark and in the light (read off the pictures of 2026-10-30; kept with the
/// theme's controls, `look::Controls`).
fn checkbox(
    painter: &egui::Painter,
    ui: &Ui,
    rect: Rect,
    on: bool,
    controls: &Controls,
    locked: bool,
) {
    let boxed = snapped(ui, rect);
    let [field, edge, fill, tick] = [controls.field, controls.edge, controls.check, controls.mark];
    let fade = |colour: Color32| {
        if locked {
            colour.gamma_multiply(0.45)
        } else {
            colour
        }
    };
    if on {
        painter.rect_filled(boxed, CornerRadius::same(2), fade(fill));
        let at = |x: f32, y: f32| boxed.min + vec2(x, y);
        painter.add(egui::Shape::line(
            vec![at(2.6, 6.6), at(5.4, 9.4), at(10.4, 2.9)],
            Stroke::new(1.8, fade(tick)),
        ));
    } else {
        painter.rect_filled(boxed, CornerRadius::same(2), fade(field));
        painter.rect_stroke(
            boxed,
            CornerRadius::same(2),
            Stroke::new(1.0, fade(edge)),
            StrokeKind::Inside,
        );
    }
}

#[cfg(test)]
mod tests {
    //! What a tick, a name and the way back to the first choice store - and
    //! the dialog laid out to the boxes measured.

    use hwcockpit_config::Config;
    use hwcockpit_ipc::ConfigResult;

    use super::*;
    use crate::pages::overview::board::BoardValue;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    const C: &str = "lpc/nct6779d";

    fn stored(overview: Option<Vec<String>>) -> ConfigResult {
        let mut config = Config::default();
        config.sensors.overview = overview;
        ConfigResult {
            revision: 23,
            config,
            withheld: Vec::new(),
            board: None,
        }
    }

    fn value(id: &str, chosen: bool) -> BoardValue {
        BoardValue {
            id: id.to_owned(),
            kind: "temperature",
            name: id.to_owned(),
            hardware: id.to_owned(),
            given: String::new(),
            pin: None,
            divided: false,
            value: None,
            doubt: None,
            chosen,
        }
    }

    #[test]
    fn a_tick_is_stored_as_the_whole_choice_on_the_revision_it_was_read_at() {
        let values = [
            value(&format!("{C}/temp/0"), false),
            value(&format!("{C}/temp/1"), true),
            value(&format!("{C}/temp/2"), true),
        ];
        let refs: Vec<&BoardValue> = values.iter().collect();
        let chosen = vec![format!("{C}/temp/1"), format!("{C}/temp/2")];
        let read = stored(None);
        let params = payload(&read, |config| {
            let next = toggled_choice(&chosen, &format!("{C}/temp/0"), true, &refs, None);
            with_board_choice(config, Some(&next));
        });
        assert_eq!(params.base_revision, 23);
        assert!(!params.accept_warnings);
        // A doubted value among the rest, in the list's order.
        assert_eq!(
            params.config.sensors.overview,
            Some(vec![
                format!("{C}/temp/0"),
                format!("{C}/temp/1"),
                format!("{C}/temp/2")
            ])
        );
        // Nothing else of the configuration changed on the way.
        let mut rest = params.config.clone();
        rest.sensors.overview = None;
        assert_eq!(rest, read.config);
        // And what is sent is written as the method's parameters, which the
        // service reads as the configuration it is.
        let written = serde_json::to_value(&params).expect("written");
        assert_eq!(written["base_revision"], 23);
        let back: Config =
            serde_json::from_value(written["config"].clone()).expect("a configuration");
        assert_eq!(back, params.config);
    }

    #[test]
    fn a_box_cleared_keeps_what_the_stored_choice_names_and_this_machine_lacks() {
        let values = [value(&format!("{C}/temp/1"), true)];
        let refs: Vec<&BoardValue> = values.iter().collect();
        let kept = vec![format!("{C}/temp/1"), format!("{C}/temp/9")];
        let read = stored(Some(kept.clone()));
        let params = payload(&read, |config| {
            let next = toggled_choice(
                &[format!("{C}/temp/1")],
                &format!("{C}/temp/1"),
                false,
                &refs,
                Some(&kept),
            );
            with_board_choice(config, Some(&next));
        });
        assert_eq!(
            params.config.sensors.overview,
            Some(vec![format!("{C}/temp/9")])
        );
    }

    #[test]
    fn a_name_is_stored_trimmed_and_a_blank_one_takes_it_away() {
        let read = stored(None);
        let named = payload(&read, |config| {
            with_sensor_name(config, &format!("{C}/temp/1"), "  CPU-Sockel ");
        });
        assert_eq!(
            named
                .config
                .sensors
                .names
                .get(&format!("{C}/temp/1"))
                .map(String::as_str),
            Some("CPU-Sockel")
        );
        let mut read = stored(None);
        read.config
            .sensors
            .names
            .insert(format!("{C}/fan/0"), "Heck".to_owned());
        let blank = payload(&read, |config| {
            with_sensor_name(config, &format!("{C}/fan/0"), "");
        });
        assert!(blank.config.sensors.names.is_empty());
        // And left out of what is written, as it was.
        let written = serde_json::to_value(&blank).expect("written");
        assert!(written["config"]["sensors"].get("names").is_none());
    }

    #[test]
    fn the_first_choice_is_restored_by_taking_the_stored_one_away() {
        let read = stored(Some(vec![format!("{C}/temp/1")]));
        let params = payload(&read, |config| with_board_choice(config, None));
        assert_eq!(params.config.sensors.overview, None);
        let written = serde_json::to_value(&params).expect("written");
        assert!(
            written["config"]
                .get("sensors")
                .is_none_or(|sensors| sensors.get("overview").is_none())
        );
    }

    /// A change is made to the configuration itself and is handed over whatever
    /// the configuration holds. Through its written form and back, a number
    /// that form cannot carry - which it writes as nothing - made the change
    /// fail to read back, and nothing was sent, and nothing said.
    #[test]
    fn a_change_is_handed_over_whatever_the_configuration_holds() {
        let mut read = stored(None);
        read.config
            .sensors
            .custom
            .push(hwcockpit_config::CustomSensor::Offset {
                id: "custom/versatz".to_owned(),
                name: "Versatz".to_owned(),
                sensor: format!("{C}/temp/1"),
                offset: hwcockpit_config::SensorOffset::Absolute { celsius: f32::NAN },
            });
        let written = serde_json::to_value(&read.config).expect("written");
        assert!(
            serde_json::from_value::<Config>(written).is_err(),
            "the written form does not carry it"
        );
        let params = payload(&read, |config| {
            with_sensor_name(config, &format!("{C}/temp/1"), "Sockel");
        });
        assert_eq!(params.base_revision, 23);
        assert_eq!(
            params
                .config
                .sensors
                .names
                .get(&format!("{C}/temp/1"))
                .map(String::as_str),
            Some("Sockel")
        );
        assert_eq!(params.config.sensors.custom.len(), 1);
    }

    #[test]
    fn a_refusal_is_said_and_an_answer_clears_it() {
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let mut kept = Kept {
            saving: true,
            ..Kept::default()
        };
        answered(
            &mut kept,
            &Err(crate::bridge::Failure::of(
                crate::bridge::FailureCode::Conflict,
            )),
            &*speech,
        );
        assert!(!kept.saving);
        assert_eq!(
            kept.problem.as_deref(),
            Some(speech.save_problem("conflict").as_str())
        );
        answered(&mut kept, &Ok(serde_json::Value::Null), &*speech);
        assert_eq!(kept.problem, None);
    }

    /// The boxes measured at 1240 by 760 on 2026-10-30: rows
    /// 25.39 high and 29.39 apart, a group of three 128.11 high and one of
    /// five 186.89.
    #[test]
    fn the_rows_and_groups_are_as_high_as_measured() {
        assert!((row_height() - 25.390_625).abs() < 1e-3);
        assert!((row_height() + ROWS_GAP - 29.390_625).abs() < 1e-3);
        assert!(
            (group_height(3) - 128.11).abs() < 0.01,
            "{}",
            group_height(3)
        );
        assert!(
            (group_height(5) - 186.89).abs() < 0.01,
            "{}",
            group_height(5)
        );
        assert!((groups_height(&[3, 5, 5]) - 525.89).abs() < 0.01);
    }

    /// The frame as it opens - too tall for the window, so the list gives
    /// way - and once a choice is stored and one sentence has gone.
    #[test]
    fn the_dialog_stands_in_the_middle_and_no_taller_than_the_window_less_48() {
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(1240.0, 760.0));
        let text = line_height(size::TEXT);
        let foot = shell::action_height();
        let head = 2.0 * (PAD + 1.0) + line_height(size::HEAD) + GAP + GAP + foot;
        let groups = groups_height(&[3, 5, 5]);
        let (open, shown) = frame_of(screen, WIDTH, head + 2.0 * (2.0 * text + GAP), groups);
        assert!((open.min.y - 24.0).abs() < 0.01, "{open:?}");
        assert!((open.height() - 712.0).abs() < 0.01);
        assert!((shown - 515.84).abs() < 0.01, "{shown}");
        assert!((open.min.x - 300.0).abs() < 0.01);
        let (stored, shown) = frame_of(screen, WIDTH, head + 2.0 * text + GAP, groups);
        assert!((stored.min.y - 41.37).abs() < 0.01, "{stored:?}");
        assert!((stored.height() - 677.27).abs() < 0.01);
        assert!((shown - groups).abs() < 1e-3);
    }
}
