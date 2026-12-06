// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The command palette on screen: the scrim, the keyboard held inside, the
//! keys of a combo box over a list. `palette.rs`
//! holds what it lists and how it searches.
//!
//! Ctrl+K opens it from anywhere and closes it again, and so does the field
//! in the header; Escape and a press on the scrim close it. Its field keeps
//! the keyboard while it is open: what is typed is searched, the arrow keys
//! move the mark through the lines that can be run - round from either end,
//! Alt with them to the next group, Home and End to the ends - the pointer
//! moving over a line puts the mark there, and Enter or a press runs it.
//! Closing hands the keyboard back to what had it before; a page an entry
//! opened has the focus on its heading where nothing had it before.
//!
//! As measured in the mock on 2026-10-30 at 1240 by 760 with "temp" typed: the palette at 310,
//! 91.19, 620 wide and 524.98 high, its field 45.30, its list 420 from
//! 137.48, a heading 27.94 and a line 48.23 high, its foot 57.69.
//!
//! The palette rests the keys that change what is under it: Ctrl+B and
//! Ctrl+J wait while it is open (`shell::frame`); the zoom's keys do not.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{
    Color32, CursorIcon, Id, Key, Modifiers, Order, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

use super::focus::Landing;
use super::icons::{self, Icon};
use super::palette::{self, Entry, Frame, Shown};
use super::scroll;
use super::state::State;
use super::text::{Face, Text, line_height};
use super::{Shape, layer, radius, shadow};
use crate::look::{self, Palette, size};
use crate::model::Model;
use crate::words::Words;

/// The palette's width where the window has room, and its corner.
const WIDTH: f32 = 620.0;
const CORNER: f32 = 10.0;

/// The list's height at most, where the window has room.
const LIST_MOST: f32 = 420.0;

/// The identifier of the field the keyboard stays in.
fn field_id() -> Id {
    Id::NULL.with("hwcockpit palette field")
}

/// The height of a key's cap: a line of 1.5 at `size::CAPS`, an
/// edge above and two below.
fn cap_height() -> f32 {
    (size::CAPS * 1.5 * 64.0).floor() / 64.0 + 3.0
}

/// A line of the list as laid out.
struct Line<'a> {
    group: &'static str,
    entry: &'a Entry,
    /// Whether it is the first of its group, which brings the heading into
    /// view with it.
    first: bool,
    top: f32,
    height: f32,
}

/// The value a line is keyed and marked by: its group and its key, so that
/// an entry of "Zuletzt" is a line of its own.
fn value(group: &str, entry: &Entry) -> String {
    format!("{group}/{}", entry.key)
}

/// A heading's height: 8 px above, a line of `size::SMALL`, 4 px below.
fn heading_height() -> f32 {
    look::SPACE[3] + line_height(size::SMALL) + look::SPACE[1]
}

/// A line's height: its padding round the title and, where it has one, the
/// line under it.
fn line_of(entry: &Entry) -> f32 {
    let detail = if entry.detail.is_some() {
        line_height(size::SMALL)
    } else {
        0.0
    };
    2.0 * look::SPACE[2] + line_height(size::BODY) + detail
}

/// Opens and closes with Ctrl+K from anywhere (`shortcut`): Ctrl and the
/// letter, nothing else, not on repeat. Taken from the input where it acts.
fn chord(ui: &Ui) -> bool {
    super::keys::chord(ui, Key::K)
}

/// Opens the palette, noting what had the keyboard (`show`). The zoom's
/// field closes: its layer would be a second one over the window.
pub(super) fn open(ui: &Ui, state: &mut State) {
    let before = ui.ctx().memory(egui::Memory::focused);
    state.zoom_field = false;
    state.command_palette.show(before);
    // The keyboard in its field from now on, and off the page's heading,
    // which no longer shows it.
    state.focus.hand(ui, field_id());
}

/// Closes it, and hands the keyboard back to what had it (`restore`), at
/// the start of the next frame.
fn close(ui: &Ui, state: &mut State) {
    let before = state.command_palette.close();
    surrender(ui);
    state.command_palette.hand_back = before;
}

/// Takes the keyboard out of the palette's field.
fn surrender(ui: &Ui) {
    ui.ctx()
        .memory_mut(|memory| memory.surrender_focus(field_id()));
}

/// The palette, before the frame takes its keys: Ctrl+K, and while it is
/// open its own keys and its drawing over everything. Says whether it is
/// open, for the keys of the frame that rest behind it.
#[expect(
    clippy::too_many_lines,
    reason = "the keys of the command list, one after the other"
)]
pub(super) fn show(
    ui: &Ui,
    model: &Model,
    palette: &Palette,
    state: &mut State,
    shape: Shape,
) -> bool {
    if let Some(before) = state.command_palette.hand_back.take() {
        state.focus.hand(ui, before);
    }
    if chord(ui) {
        if state.command_palette.open {
            close(ui, state);
        } else if !state.setup.open && !state.focus.covered() && !state.transfer.busy() {
            // Not over the setup, which holds the window, nor over a dialog,
            // nor while an export or an import holds it from its first press
            // to its last receipt (`palette.unavailable`).
            open(ui, state);
        }
    }
    if !state.command_palette.open {
        return false;
    }
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let zoom = state.zoom.clone();
    let frame = Frame {
        page: state.route.page(),
        folded: shape.folded,
        choosable: shape.choosable,
        theme: state.theme,
        zoom: &zoom,
        resuming: state.handover.busy,
        calibrating: state
            .calibrations
            .run
            .as_ref()
            .filter(|run| run.under_way())
            .map(|run| run.control.clone()),
        identifying: state
            .identifications
            .run
            .as_ref()
            .filter(|_| state.identifications.busy())
            .map(|run| run.control.clone()),
    };
    let groups = palette::groups(model, &frame, &state.command_palette, words);

    // The keys of the field, before egui's text field sees them.
    let (escape, down, up, home, end, enter, alt, first) = ui.input_mut(|input| {
        let mut take = |key: Key| {
            let at = input
                .events
                .iter()
                .position(|event| matches!(event, egui::Event::Key { key: pressed, pressed: true, .. } if *pressed == key));
            at.map(|at| input.events.remove(at))
        };
        let modifiers = |event: &Option<egui::Event>| match event {
            Some(egui::Event::Key { modifiers, .. }) => *modifiers,
            _ => Modifiers::NONE,
        };
        let escape = take(Key::Escape).is_some();
        let down = take(Key::ArrowDown);
        let up = take(Key::ArrowUp);
        let home = take(Key::Home).is_some();
        let end = take(Key::End).is_some();
        let enter = take(Key::Enter).is_some();
        let alt = modifiers(&down).alt || modifiers(&up).alt;
        let first = modifiers(&up).command;
        // Tab stays in the field: the palette's whole keyboard is type,
        // arrow, Enter, Escape.
        while take(Key::Tab).is_some() {}
        (escape, down.is_some(), up.is_some(), home, end, enter, alt, first)
    });
    if escape {
        close(ui, state);
        return false;
    }

    // The lines the keys walk: those that can be run, in the list's order.
    let valid: Vec<(String, &'static str)> = groups
        .iter()
        .flat_map(|group| {
            group
                .entries
                .iter()
                .filter(|entry| !entry.disabled)
                .map(move |entry| (value(group.id, entry), group.id))
        })
        .collect();
    // A new query puts the mark on the first line again; a mark on a line
    // that is gone or locked goes there too.
    let query = state.command_palette.query.clone();
    if state.command_palette.chosen_for.as_deref() != Some(query.as_str()) {
        state.command_palette.chosen_for = Some(query);
        state.command_palette.selected = valid.first().map(|(value, _)| value.clone());
        state.command_palette.scroll = 0.0;
    } else if !valid
        .iter()
        .any(|(value, _)| Some(value) == state.command_palette.selected.as_ref())
    {
        state.command_palette.selected = valid.first().map(|(value, _)| value.clone());
    }
    let at = valid
        .iter()
        .position(|(value, _)| Some(value) == state.command_palette.selected.as_ref());
    let mut moved = false;
    if !valid.is_empty() && (down || up || home || end) {
        let count = valid.len();
        let to = if home || (up && first) {
            0
        } else if end {
            count - 1
        } else if alt {
            // To the first line of the next group or of the one before, and
            // by one line where there is none.
            let starts: Vec<usize> = (0..count)
                .filter(|index| *index == 0 || valid[*index].1 != valid[*index - 1].1)
                .collect();
            let here = at.and_then(|at| starts.iter().rposition(|start| *start <= at));
            let by_line = |at: Option<usize>| match (at, down) {
                (None, true) => 0,
                (None, false) => count - 1,
                (Some(at), true) => (at + 1) % count,
                (Some(at), false) => (at + count - 1) % count,
            };
            match (here, down) {
                (Some(here), true) if here + 1 < starts.len() => starts[here + 1],
                (Some(here), false) if here > 0 => starts[here - 1],
                _ => by_line(at),
            }
        } else {
            match (at, down) {
                (None, true) => 0,
                (None, false) => count - 1,
                (Some(at), true) => (at + 1) % count,
                (Some(at), false) => (at + count - 1) % count,
            }
        };
        state.command_palette.selected = valid.get(to).map(|(value, _)| value.clone());
        moved = true;
    }
    let mut run = None;
    if enter && let Some(selected) = &state.command_palette.selected {
        run = groups
            .iter()
            .flat_map(|group| group.entries.iter().map(move |entry| (group.id, entry)))
            .find(|(group, entry)| value(group, entry) == *selected)
            .map(|(_, entry)| entry.clone());
    }

    let pressed = draw(ui, model, palette, state, words, &groups, moved);
    let run = run.or(pressed);
    if let Some(entry) = run
        && let Some((what, before)) = state.command_palette.take(&entry)
    {
        surrender(ui);
        state.run(ui, what, shape.choosable);
        // Back where it was, unless the entry took the keyboard somewhere
        // of its own - a page's heading, where nothing had it before, or a
        // dialog it opened (`leads`), which gives it to the heading as it
        // closes.
        if matches!(entry.run, palette::Run::Stop | palette::Run::Backups) {
        } else if let Some(before) = before {
            state.command_palette.hand_back = Some(before);
        } else if matches!(
            entry.run,
            palette::Run::Go(_) | palette::Run::Control(_) | palette::Run::Sensor(_)
        ) {
            state.focus.land(ui, Landing::Title);
        }
    }
    state.command_palette.open
}

/// Draws the scrim and the palette over the window; says the entry a press
/// ran, where one did.
#[expect(
    clippy::too_many_lines,
    reason = "one dialog laid out from top to foot"
)]
fn draw(
    ui: &Ui,
    model: &Model,
    palette: &Palette,
    state: &mut State,
    words: &dyn Words,
    groups: &[Shown],
    moved: bool,
) -> Option<Entry> {
    let screen = ui.ctx().content_rect();
    let mut ui = layer(ui, "palette", Order::Foreground, screen);
    let painter = ui.painter().clone();

    // The scrim over the whole window, dimmed rather than blurred; a press
    // on it closes the palette.
    painter.rect_filled(screen, radius(0.0), look::colour(palette.scrim));
    let scrim = ui.interact(screen, ui.scope_id().with("scrim"), Sense::click());
    super::access::ground(&scrim);

    // Over the upper part of the window, where the eye is when the keys are
    // pressed; as wide as a sentence of results, never wider than the
    // window: 12 % of the window down, 620 px wide and at most the window
    // less 32 px, at most 76 % of the window high.
    let width = WIDTH.min(screen.width() - 32.0);
    let left = screen.center().x - width / 2.0;
    let top = screen.min.y + (screen.height() * 0.12 * 64.0).floor() / 64.0;

    // The field: 10 px above and below a line of the input with its own
    // 2 px, 14 px at the sides, a hairline under it.
    let input_line = line_height(size::HEAD);
    let field_height = 2.0 * look::SPACE[4] + input_line + 2.0 * look::SPACE[0] + 1.0;
    // Said above the list while there is no service.
    let offline = (!model.connected).then(|| {
        let room = width - 2.0 - 2.0 * look::SPACE[6] - 3.0 - size::TEXT - look::SPACE[3];
        super::text::wrapped(
            &painter,
            words.palette_offline(),
            Face::Body,
            size::TEXT,
            palette.ink_dim,
            room,
            0.0,
        )
    });
    #[expect(clippy::cast_precision_loss, reason = "a line or two")]
    let offline_height = offline.as_ref().map_or(0.0, |lines| {
        2.0 * look::SPACE[3] + line_height(size::TEXT) * lines.len() as f32 + 1.0
    });
    // The foot: the four hints in one row, the promise under them at the
    // right, as the row wraps at 620 px.
    let foot_height =
        1.0 + 2.0 * look::SPACE[3] + cap_height() + look::SPACE[2] + line_height(size::SMALL);

    // The list's lines, and how tall they are together.
    let mut lines: Vec<Line<'_>> = Vec::new();
    let mut content = look::SPACE[2];
    let mut headings: Vec<(f32, &'static str)> = Vec::new();
    for group in groups {
        headings.push((content, group.heading));
        content += heading_height();
        for (index, entry) in group.entries.iter().enumerate() {
            let height = line_of(entry);
            lines.push(Line {
                group: group.id,
                entry,
                first: index == 0,
                top: content,
                height,
            });
            content += height;
        }
    }
    let empty = groups.is_empty();
    if empty {
        content += 2.0 * 18.0 + line_height(size::BODY);
    }
    content += look::SPACE[2];
    let most = LIST_MOST.min(screen.height() * 0.56);
    let room = screen.height() * 0.76 - 2.0 - field_height - offline_height - foot_height;
    let list_height = content.min(most).min(room.max(0.0));
    let height = 2.0 + field_height + offline_height + list_height + foot_height;
    let boxed = Rect::from_min_size(pos2(left, top), vec2(width, height));

    shadow(&painter, boxed, CORNER, &palette.shadow_pop);
    painter.rect_filled(boxed, radius(CORNER), palette.bg_panel);
    // The box takes the pointer from the scrim.
    let ground = ui.interact(boxed, ui.scope_id().with("box"), Sense::click());
    super::access::ground(&ground);
    // The palette is a dialog named `PALETTE` (its `Command.List`).
    super::access::Told::new(egui::Role::Dialog)
        .named(state.speech.palette())
        .layer(&ui);
    let inner_left = boxed.min.x + 1.0;
    let inner_right = boxed.max.x - 1.0;

    // The field: the glyph, the input, the key that closes it.
    let field_top = boxed.min.y + 1.0;
    let field_middle = field_top + look::SPACE[4] + look::SPACE[0] + input_line / 2.0;
    icons::paint(
        &ui,
        Icon::Search,
        Rect::from_min_size(
            pos2(inner_left + look::SPACE[6], field_middle - size::HEAD / 2.0),
            vec2(size::HEAD, size::HEAD),
        ),
        palette.ink_faint,
    );
    let esc = Text::new(
        &painter,
        words.key_esc(),
        Face::Mono,
        size::CAPS,
        0.0,
        palette.ink_dim,
    );
    let esc_width = cap(
        &painter,
        &esc,
        pos2(inner_right - look::SPACE[6], field_middle),
        palette,
        true,
    );
    let input_left = inner_left + look::SPACE[6] + size::HEAD + look::SPACE[4];
    let input_right = inner_right - look::SPACE[6] - esc_width - look::SPACE[4];
    // The input's text on the field's baseline: egui puts it at the top
    // of its galley, so the field begins that far above the baseline.
    let measure = Text::new(&painter, "Ag", Face::Body, size::HEAD, 0.0, palette.ink);
    let baseline = field_top + look::SPACE[4] + look::SPACE[0] + measure.baseline_in(input_line);
    let input = Rect::from_min_max(
        pos2(input_left, baseline - measure.galley_baseline()),
        pos2(input_right, field_middle + input_line / 2.0 + 2.0),
    );
    let edit = egui::TextEdit::singleline(&mut state.command_palette.query)
        .id(field_id())
        .font(look::body(size::HEAD))
        .text_color(palette.ink)
        .hint_text(
            egui::RichText::new(words.palette_placeholder())
                .font(look::body(size::HEAD))
                .color(palette.ink_faint),
        )
        .frame(egui::Frame::NONE)
        .margin(egui::Margin::ZERO)
        .desired_width(input.width());
    let mut field_ui = ui.new_child(egui::UiBuilder::new().max_rect(input));
    let field = field_ui.add(edit);
    // The palette's field is a combo box of its list, named by the label
    // of the list (`PALETTE_SEARCH`).
    super::access::Told::new(egui::Role::EditableComboBox)
        .named(words.palette_search())
        .expanded(true)
        .keeps_texts()
        .on(&field_ui, &field);
    // The keyboard stays in the field while the palette is open.
    if !ui.ctx().memory(|memory| memory.has_focus(field_id())) {
        ui.ctx()
            .memory_mut(|memory| memory.request_focus(field_id()));
    }
    let rule = Rect::from_min_max(
        pos2(inner_left, field_top + field_height - 1.0),
        pos2(inner_right, field_top + field_height),
    );
    painter.rect_filled(rule, radius(0.0), palette.line);

    // Said where the service is missing: the glyph in `bad`, a bar of it
    // at the left, a softer hairline under it.
    let mut y = field_top + field_height;
    if let Some(offline) = &offline {
        let bar = Rect::from_min_size(pos2(inner_left, y), vec2(3.0, offline_height - 1.0));
        painter.rect_filled(bar, radius(0.0), palette.bad);
        let line = line_height(size::TEXT);
        let x = inner_left + 3.0 + look::SPACE[6];
        let top = y + look::SPACE[3];
        let glyph_top = top + offline[0].baseline_in(line) - size::TEXT + 0.14 * size::TEXT;
        icons::paint(
            &ui,
            Icon::Disconnected,
            Rect::from_min_size(pos2(x, glyph_top), vec2(size::TEXT, size::TEXT)),
            palette.bad,
        );
        let mut line_top = top;
        for text in offline {
            text.paint_in_line(
                &painter,
                pos2(x + size::TEXT + look::SPACE[3], line_top),
                line,
            );
            line_top += line;
        }
        let soft = Rect::from_min_max(
            pos2(inner_left, y + offline_height - 1.0),
            pos2(inner_right, y + offline_height),
        );
        painter.rect_filled(soft, radius(0.0), palette.line_soft);
        y += offline_height;
    }

    // The list, scrolled in itself.
    let view = Rect::from_min_max(pos2(inner_left, y), pos2(inner_right, y + list_height));
    let most_scroll = (content - list_height).max(0.0);
    let hovering = ui.input(|input| input.pointer.hover_pos());
    if hovering.is_some_and(|at| view.contains(at)) {
        let delta = ui.input(|input| input.smooth_scroll_delta.y);
        state.command_palette.scroll -= delta;
    }
    // The line the keys moved to is brought into view, the first of a group
    // with its heading.
    if moved
        && let Some(line) = lines
            .iter()
            .find(|line| Some(value(line.group, line.entry)) == state.command_palette.selected)
    {
        let from = if line.first {
            line.top - heading_height()
        } else {
            line.top
        };
        if from < state.command_palette.scroll {
            state.command_palette.scroll = from;
        } else if line.top + line.height > state.command_palette.scroll + list_height {
            state.command_palette.scroll = line.top + line.height - list_height;
        }
    }
    state.command_palette.scroll = state.command_palette.scroll.clamp(0.0, most_scroll);
    let scroll = state.command_palette.scroll;
    let clipped = painter.with_clip_rect(view);
    let x = view.min.x + look::SPACE[2];
    // The lines give the scroll bar what their 6 px at the right leave it
    // short of while the list scrolls (`scroll.rs`).
    let line_width = view.width()
        - 2.0 * look::SPACE[2]
        - if most_scroll > 0.0 {
            (scroll::ROOM - look::SPACE[2]).max(0.0)
        } else {
            0.0
        };
    if empty {
        let said = Text::new(
            &clipped,
            &words.palette_empty(state.command_palette.query.trim()),
            Face::Body,
            size::BODY,
            0.0,
            palette.ink_faint,
        );
        said.paint_in_line(
            &clipped,
            pos2(
                view.center().x - said.width() / 2.0,
                view.min.y + look::SPACE[2] + 18.0 - scroll,
            ),
            line_height(size::BODY),
        );
    }
    for (at, heading) in headings {
        let text = Text::new(
            &clipped,
            &heading.to_uppercase(),
            Face::Body,
            size::SMALL,
            0.08 * size::SMALL,
            palette.ink_faint,
        );
        text.paint_in_line(
            &clipped,
            pos2(
                x + look::SPACE[4],
                view.min.y + at - scroll + look::SPACE[3],
            ),
            line_height(size::SMALL),
        );
    }
    let pointer_moved = ui.input(|input| input.pointer.delta() != egui::Vec2::ZERO);
    let mut pressed = None;
    for line in &lines {
        let rect = Rect::from_min_size(
            pos2(x, view.min.y + line.top - scroll),
            vec2(line_width, line.height),
        );
        if rect.max.y < view.min.y || rect.min.y > view.max.y {
            continue;
        }
        let entry = line.entry;
        let key = value(line.group, entry);
        let response = ui
            .interact(
                rect.intersect(view),
                ui.scope_id().with(("line", &key)),
                Sense::click(),
            )
            .on_hover_cursor(if entry.disabled {
                CursorIcon::NotAllowed
            } else {
                CursorIcon::PointingHand
            });
        // An option of the list, named by its title and what is said beside
        // it, the highlighted one selected (`Command.Item`).
        let mut named = entry.title.clone();
        for more in [&entry.detail, &entry.target, &entry.aside]
            .into_iter()
            .flatten()
        {
            named.push_str(", ");
            named.push_str(more);
        }
        super::access::Told::new(egui::Role::ListBoxOption)
            .named(&named)
            .selected(state.command_palette.selected.as_deref() == Some(key.as_str()))
            .disabled(entry.disabled)
            .on(&ui, &response);

        // The pointer moving over a line puts the mark there.
        if response.hovered() && pointer_moved && !entry.disabled {
            state.command_palette.selected = Some(key.clone());
        }
        if response.clicked() && !entry.disabled {
            pressed = Some(entry.clone());
        }
        let selected = state.command_palette.selected.as_deref() == Some(key.as_str());
        paint_line(&ui, &clipped, rect, entry, selected, palette, words);
    }
    state.command_palette.scroll = scroll::bar(
        &ui,
        &scroll::Bar {
            id: ui.scope_id().with("list bar"),
            layer: ui.layer_id(),
            strip: scroll::strip(view, scroll::Axis::Down),
            clip: view.intersect(ui.clip_rect()),
            axis: scroll::Axis::Down,
            length: view.height(),
            most: most_scroll,
        },
        state.command_palette.scroll,
        palette,
    );

    // The foot.
    let foot_top = boxed.max.y - 1.0 - foot_height;
    let hairline = Rect::from_min_max(
        pos2(inner_left, foot_top),
        pos2(inner_right, foot_top + 1.0),
    );
    painter.rect_filled(hairline, radius(0.0), palette.line);
    foot(
        &painter,
        pos2(inner_left + look::SPACE[6], foot_top + 1.0 + look::SPACE[3]),
        inner_right - look::SPACE[6],
        palette,
        words,
    );

    painter.rect_stroke(
        boxed,
        radius(CORNER),
        Stroke::new(1.0, palette.line),
        StrokeKind::Inside,
    );

    if scrim.clicked() && hovering.is_some_and(|at| !boxed.contains(at)) {
        close(&ui, state);
        return None;
    }
    pressed
}

/// A key's cap with its text, centred on `at`'s height
/// and beginning at `at.x` - or ending there, where `from_right`. Says its
/// width.
fn cap(
    painter: &egui::Painter,
    text: &Text,
    at: egui::Pos2,
    palette: &Palette,
    from_right: bool,
) -> f32 {
    let width = (text.width() + 2.0 * 5.0 + 2.0).max(1.6 * size::CAPS);
    let height = cap_height();
    let left = if from_right { at.x - width } else { at.x };
    let rect = Rect::from_min_size(pos2(left, at.y - height / 2.0), vec2(width, height));
    cap_at(painter, text, rect, palette);
    width
}

/// A key's cap in its box: the edge, two pixels at the bottom, the field
/// inside it, and the text centred.
fn cap_at(painter: &egui::Painter, text: &Text, rect: Rect, palette: &Palette) {
    painter.rect_filled(rect, egui::CornerRadius::same(4), palette.line);
    let field = Rect::from_min_max(rect.min + vec2(1.0, 1.0), rect.max - vec2(1.0, 2.0));
    painter.rect_filled(field, egui::CornerRadius::same(3), palette.bg_sunken);
    let line = (size::CAPS * 1.5 * 64.0).floor() / 64.0;
    text.paint_in_line(
        painter,
        pos2(rect.center().x - text.width() / 2.0, rect.min.y + 1.0),
        line,
    );
}

/// One line of the list: the glyph, the title and the line under it, the
/// aside and the key (`[data-command-item]`).
#[expect(
    clippy::too_many_lines,
    reason = "one line's four columns, as its grid lays them out"
)]
fn paint_line(
    ui: &Ui,
    painter: &egui::Painter,
    rect: Rect,
    entry: &Entry,
    selected: bool,
    palette: &Palette,
    words: &dyn Words,
) {
    if selected {
        painter.rect_filled(
            rect,
            radius(look::RADIUS),
            palette.tint(
                look::mix_oklab(palette.accent, 0.18, palette.bg_panel),
                palette.bg_panel,
            ),
        );
    }
    let ink = if entry.disabled {
        palette.ink_faint
    } else if selected {
        palette.ink
    } else {
        palette.ink_dim
    };
    let inner = rect.shrink2(vec2(look::SPACE[4], look::SPACE[2]));
    let gap = look::SPACE[4];
    // The glyph, in its 22 px column.
    if painter.clip_rect().intersects(rect) {
        let glyph = Rect::from_min_size(
            pos2(inner.min.x, inner.center().y - size::GLYPH / 2.0),
            vec2(size::GLYPH, size::GLYPH),
        );
        if painter.clip_rect().contains_rect(glyph) {
            icons::paint(ui, entry.icon, glyph, palette.ink_faint);
        }
    }
    // The key at the end of the line, after the reason (ADR-0103).
    let mut right = inner.max.x;
    if let Some(shortcut) = entry.shortcut {
        let ink = if entry.disabled {
            palette.ink_faint
        } else {
            palette.ink_dim
        };
        let text = Text::new(painter, shortcut, Face::Mono, size::CAPS, 0.0, ink);
        let width = cap(painter, &text, pos2(right, inner.center().y), palette, true);
        right -= width;
    }
    right -= gap;
    if let Some(aside) = &entry.aside {
        let colour = if entry.aside_warns {
            palette.warn
        } else {
            palette.ink_faint
        };
        let face = if entry.aside_is_reading {
            Face::Mono
        } else {
            Face::Body
        };
        let text = Text::new(painter, aside, face, size::NOTE, 0.0, colour);
        let line = line_height(size::NOTE);
        text.paint_in_line(
            painter,
            pos2(right - text.width(), inner.center().y - line / 2.0),
            line,
        );
        right -= text.width();
    }
    right -= gap;
    let left = inner.min.x + 22.0 + gap;
    let room = (right - left).max(0.0);
    let title_line = line_height(size::BODY);
    let title = ellipsized(painter, &entry.title, Face::Body, size::BODY, ink, room);
    title.paint_in_line(painter, pos2(left, inner.min.y), title_line);
    if let Some(detail) = &entry.detail {
        let small = line_height(size::SMALL);
        let top = inner.min.y + title_line;
        let target = entry.target.as_deref().map(|target| {
            Text::new(
                painter,
                &words.palette_target(target),
                Face::Body,
                size::SMALL,
                0.0,
                palette.ink_faint,
            )
        });
        let target_room = target
            .as_ref()
            .map_or(0.0, |target| target.width() + look::SPACE[2]);
        let face = if entry.detail_is_id {
            Face::Mono
        } else {
            Face::Body
        };
        let said = ellipsized(
            painter,
            detail,
            face,
            size::SMALL,
            palette.ink_faint,
            (room - target_room).max(0.0),
        );
        said.paint_in_line(painter, pos2(left, top), small);
        if let Some(target) = target {
            target.paint_in_line(
                painter,
                pos2(left + said.width() + look::SPACE[2], top),
                small,
            );
        }
    }
}

/// A line cut with an ellipsis where it is wider than `room`
/// as many of its letters as fit, and "…".
fn ellipsized(
    painter: &egui::Painter,
    text: &str,
    face: Face,
    size: f32,
    colour: Color32,
    room: f32,
) -> Text {
    let whole = Text::new(painter, text, face, size, 0.0, colour);
    if whole.width() <= room + 0.01 {
        return whole;
    }
    let letters: Vec<char> = text.chars().collect();
    let (mut fits, mut over) = (0, letters.len());
    while over - fits > 1 {
        let middle = usize::midpoint(fits, over);
        let candidate: String = letters[..middle].iter().chain(['…'].iter()).collect();
        if Text::new(painter, &candidate, face, size, 0.0, colour).width() <= room + 0.01 {
            fits = middle;
        } else {
            over = middle;
        }
    }
    let cut: String = letters[..fits].iter().chain(['…'].iter()).collect();
    Text::new(painter, &cut, face, size, 0.0, colour)
}

/// The foot: the arrows, Enter, the two marks, each with what it does, and
/// the promise under them at the right end.
fn foot(painter: &egui::Painter, at: egui::Pos2, right: f32, palette: &Palette, words: &dyn Words) {
    let small = |said: &str| {
        Text::new(
            painter,
            said,
            Face::Body,
            size::SMALL,
            0.0,
            palette.ink_faint,
        )
    };
    let key = |said: &str| Text::new(painter, said, Face::Mono, size::CAPS, 0.0, palette.ink_dim);
    let space = Text::new(painter, "a a", Face::Body, size::SMALL, 0.0, palette.ink).width()
        - Text::new(painter, "aa", Face::Body, size::SMALL, 0.0, palette.ink).width();
    let height = cap_height();
    // Each hint on the baseline its key's text stands on.
    let baseline_in_cap = 1.0 + key("0").baseline_in((size::CAPS * 1.5 * 64.0).floor() / 64.0);
    let mut x = at.x;
    let hints: [(&[&str], &str); 4] = [
        (&["↑", "↓"], words.palette_select()),
        (&[words.key_enter()], words.palette_enter()),
        (&[">"], words.palette_only_actions()),
        (&["@"], words.palette_only_sensors()),
    ];
    for (keys, said) in hints {
        for (index, name) in keys.iter().enumerate() {
            if index > 0 {
                x += space;
            }
            let text = key(name);
            let width = (text.width() + 12.0).max(1.6 * size::CAPS);
            cap_at(
                painter,
                &text,
                Rect::from_min_size(pos2(x, at.y), vec2(width, height)),
                palette,
            );
            x += width;
        }
        x += space;
        let text = small(said);
        text.paint_on_baseline(painter, x, at.y + baseline_in_cap);
        x += text.width() + look::SPACE[6];
    }
    let safety = small(words.palette_safety());
    let line = line_height(size::SMALL);
    safety.paint_in_line(
        painter,
        pos2(right - safety.width(), at.y + height + look::SPACE[2]),
        line,
    );
}

#[cfg(test)]
#[cfg(feature = "mock")]
mod tests {
    use egui::Event;

    use super::super::route::Page;
    use super::*;
    use crate::mock::address::{Address, Boot, Scenario, StartWord};
    use crate::testing::{CTRL, Opening, Window};

    /// The made-up machine five seconds in, in a window of 1240 by 760
    /// (`testing.rs`), with the keys a frame each and what it has chosen.
    struct Harness {
        window: Window,
    }

    impl Harness {
        fn new() -> Self {
            Self::switched(Address::default())
        }

        /// The same, the made-up machine switched as `address` says.
        fn switched(address: Address) -> Self {
            Self {
                window: Opening::default()
                    .address(Address {
                        scenario: Scenario::Normal,
                        start: StartWord::Ok,
                        boot: Boot::Quick,
                        ..address
                    })
                    .open(),
            }
        }

        fn frame(&mut self, events: Vec<Event>) {
            self.window.frame(events);
        }

        fn key(&mut self, key: Key, modifiers: Modifiers) {
            self.window.key_with(modifiers, key);
        }

        fn selected(&self) -> Option<&str> {
            self.window.state.command_palette.selected.as_deref()
        }
    }

    /// Ctrl+K opens it with an empty field and the keyboard in it; what is
    /// typed is searched; the arrows walk the lines that can be run, round
    /// from either end; Tab stays; Enter runs and closes; Ctrl+K and Escape
    /// close.
    #[test]
    fn the_keys_open_search_walk_run_and_close_it() {
        let mut harness = Harness::new();
        harness.frame(Vec::new());
        harness.key(Key::K, CTRL);
        assert!(harness.window.state.command_palette.open);
        assert!(
            harness
                .window
                .ctx()
                .memory(|memory| memory.has_focus(field_id()))
        );
        harness.frame(vec![Event::Text("temp".to_owned())]);
        harness.frame(Vec::new());
        assert_eq!(harness.window.state.command_palette.query, "temp");
        assert_eq!(harness.selected(), Some("pages/page:hardware/cpu"));
        harness.key(Key::ArrowDown, Modifiers::NONE);
        harness.key(Key::ArrowDown, Modifiers::NONE);
        assert_eq!(
            harness.selected(),
            Some("sensors/sensor:0:lpc/nct6779d/temp/1")
        );
        harness.key(Key::ArrowUp, Modifiers::ALT);
        assert_eq!(harness.selected(), Some("pages/page:hardware/cpu"));
        harness.key(Key::ArrowUp, Modifiers::NONE);
        let last = harness.selected().map(str::to_owned);
        assert!(
            last.as_deref()
                .is_some_and(|value| value.starts_with("sensors/")),
            "{last:?}"
        );
        harness.key(Key::Home, Modifiers::NONE);
        assert_eq!(harness.selected(), Some("pages/page:hardware/cpu"));
        harness.key(Key::Tab, Modifiers::NONE);
        assert!(
            harness
                .window
                .ctx()
                .memory(|memory| memory.has_focus(field_id()))
        );
        harness.key(Key::Enter, Modifiers::NONE);
        assert!(!harness.window.state.command_palette.open);
        assert_eq!(harness.window.state.route.page(), Page::Processor);
        assert_eq!(
            harness.window.state.command_palette.recent,
            ["page:hardware/cpu"]
        );
        // Opened again, it is empty; Ctrl+K and Escape close it.
        harness.key(Key::K, CTRL);
        assert_eq!(harness.window.state.command_palette.query, "");
        harness.key(Key::K, CTRL);
        assert!(!harness.window.state.command_palette.open);
        harness.key(Key::K, CTRL);
        harness.key(Key::Escape, Modifiers::NONE);
        assert!(!harness.window.state.command_palette.open);
    }

    /// "ram" leads to the memory page as surely as "belegung" does
    /// (`PALETTE_WORDS.memory`), and Enter opens it.
    #[test]
    fn the_memory_s_words_lead_to_its_page() {
        let mut harness = Harness::new();
        harness.frame(Vec::new());
        harness.key(Key::K, CTRL);
        harness.frame(vec![Event::Text("ram".to_owned())]);
        harness.frame(Vec::new());
        assert_eq!(harness.selected(), Some("pages/page:hardware/memory"));
        harness.key(Key::Enter, Modifiers::NONE);
        assert_eq!(harness.window.state.route.page(), Page::Memory);
    }

    /// "ssd" leads to the drives' page (`PALETTE_WORDS.drives`), and Enter
    /// opens it.
    #[test]
    fn the_drives_words_lead_to_their_page() {
        let mut harness = Harness::new();
        harness.frame(Vec::new());
        harness.key(Key::K, CTRL);
        harness.frame(vec![Event::Text("ssd".to_owned())]);
        harness.frame(Vec::new());
        assert_eq!(harness.selected(), Some("pages/page:hardware/drives"));
        harness.key(Key::Enter, Modifiers::NONE);
        assert_eq!(harness.window.state.route.page(), Page::Drives);
    }

    /// "wlan" leads to the network page (`PALETTE_WORDS.network`), and
    /// Enter opens it.
    #[test]
    fn the_network_s_words_lead_to_its_page() {
        let mut harness = Harness::new();
        harness.frame(Vec::new());
        harness.key(Key::K, CTRL);
        harness.frame(vec![Event::Text("wlan".to_owned())]);
        harness.frame(Vec::new());
        assert_eq!(harness.selected(), Some("pages/page:hardware/network"));
        harness.key(Key::Enter, Modifiers::NONE);
        assert_eq!(harness.window.state.route.page(), Page::Network);
    }

    /// "batterie" leads to the battery's page where the machine has one
    /// (`PALETTE_WORDS.battery`), and Enter opens it; a desktop offers no
    /// such page.
    #[test]
    fn the_battery_s_words_lead_to_its_page_where_there_is_one() {
        use crate::mock::address::BatteryWord;
        let mut harness = Harness::switched(Address {
            battery: BatteryWord::Notebook,
            ..Address::default()
        });
        harness.frame(Vec::new());
        harness.key(Key::K, CTRL);
        harness.frame(vec![Event::Text("batterie".to_owned())]);
        harness.frame(Vec::new());
        assert_eq!(harness.selected(), Some("pages/page:hardware/battery"));
        harness.key(Key::Enter, Modifiers::NONE);
        assert_eq!(harness.window.state.route.page(), Page::Battery);
        let mut desktop = Harness::new();
        desktop.frame(Vec::new());
        desktop.key(Key::K, CTRL);
        desktop.frame(vec![Event::Text("batterie".to_owned())]);
        desktop.frame(Vec::new());
        assert_ne!(desktop.selected(), Some("pages/page:hardware/battery"));
    }

    /// While it is open, Ctrl+B and Ctrl+J rest; the zoom's keys do not.
    #[test]
    fn the_frame_s_keys_rest_behind_it_and_the_zoom_s_do_not() {
        let mut harness = Harness::new();
        harness.frame(Vec::new());
        harness.key(Key::K, CTRL);
        harness.key(Key::B, CTRL);
        harness.key(Key::J, CTRL);
        assert!(!harness.window.state.folded);
        assert!(
            !harness
                .window
                .state
                .strip
                .open(harness.window.state.route.page())
        );
        harness.key(Key::Plus, CTRL);
        assert_eq!(harness.window.state.zoom.percent(), 110);
        assert!(harness.window.state.command_palette.open);
    }

    /// The palette's field is named by `PALETTE_SEARCH` - not by the header's
    /// button that opens it -, in German and in English.
    #[test]
    fn the_field_is_named_by_what_is_searched_for() {
        let mut window = Opening::default().open();
        window.ctrl(Key::K);
        let field = window
            .focused()
            .unwrap_or_else(|| panic!("the field has the keyboard"));
        assert_eq!(field.role, egui::accesskit::Role::EditableComboBox);
        assert_eq!(field.name, "Seite, Sensor, Lüfter oder Befehl suchen");
        let mut english = Opening::default().english().open();
        english.ctrl(Key::K);
        let field = english
            .focused()
            .unwrap_or_else(|| panic!("the field has the keyboard"));
        assert_eq!(field.name, "Search for a page, sensor, fan or command");
    }

    /// The fold in the command palette:
    /// the cases that press the row.
    mod fold {
        use super::*;
        use crate::testing::Widget;

        /// "folds the bar when it is run, and turns its own title round":
        /// run from the palette, the bar folds; opened again, the row says
        /// the other thing under the same key, and stands in "Zuletzt".
        #[test]
        fn folds_the_bar_when_it_is_run_and_turns_its_own_title_round() {
            let mut window = Opening::default().open();
            window.ctrl(Key::K);
            let row = commands::entry(&window, "sidebar-fold");
            assert_eq!(row.title, "Seitenleiste einklappen");
            commands::run(&mut window, "actions/sidebar-fold");
            assert!(window.state.folded);
            window.ctrl(Key::K);
            let turned = commands::entry(&window, "sidebar-fold");
            assert_eq!(turned.title, "Seitenleiste ausklappen");
            assert_eq!(turned.key, row.key);
            assert_eq!(window.state.command_palette.recent, ["sidebar-fold"]);
        }

        /// "draws the button's glyph, the one that fits what running it
        /// would do": the row draws the glyph the side bar's button draws -
        /// `Fold` while open, `Unfold` once folded (`sidebar.rs`, the same
        /// two of `icons.rs`).
        #[test]
        fn draws_the_button_s_glyph_the_one_that_fits_what_running_it_would_do() {
            let mut window = Opening::default().open();
            let button: Widget = window.find(
                egui::accesskit::Role::Button,
                "Seitenleiste einklappen (Strg+B)",
            );
            assert!(button.rect.width() > 0.0);
            window.ctrl(Key::K);
            assert_eq!(commands::entry(&window, "sidebar-fold").icon, Icon::Fold);
            commands::run(&mut window, "actions/sidebar-fold");
            window.ctrl(Key::K);
            assert_eq!(commands::entry(&window, "sidebar-fold").icon, Icon::Unfold);
        }
    }

    /// Opening it: Ctrl+K rests while the
    /// window is held by something else.
    mod held {
        use super::*;

        /// "does not happen while %s": the setup, a calibration watched, an
        /// import under way, the question before the service is stopped.
        /// What holds the window, and how a case lays it over the window.
        type Hold = (&'static str, fn(&mut Window));

        #[test]
        fn does_not_happen_while_the_window_is_held() {
            let holds: [Hold; 4] = [
                ("the setup holds the window", |window| {
                    window.state.open_setup();
                }),
                ("a calibration is being watched", |window| {
                    window.state.calibrations.show("lpc/nct6779d/control/0");
                }),
                ("an import is under way", |window| {
                    window.state.transfer.storing = true;
                }),
                (
                    "the question before the service is stopped stands",
                    |window| {
                        window.state.stopping.ask(crate::stopping::Question::Stop);
                    },
                ),
            ];
            for (what, hold) in holds {
                let mut window = Opening::default().open();
                hold(&mut window);
                window.run(2);
                window.ctrl(Key::K);
                assert!(!window.state.command_palette.open, "{what}");
            }
        }

        /// "does not happen over a modal dialog of the window": the list of
        /// saved copies, a dialog of the window that traps the keyboard, as
        /// the curve editor's question does (`Focus::covered`).
        #[test]
        fn does_not_happen_over_a_modal_dialog_of_the_window() {
            let mut window = Opening::default()
                .address(Address {
                    rights: crate::mock::address::RightsWord::Manage,
                    ..Address::default()
                })
                .open();
            let state = &mut window.state;
            state.backups.show(&mut state.requests);
            window.answer_from_mock();
            window.run(2);
            assert!(window.state.focus.covered());
            window.ctrl(Key::K);
            assert!(!window.state.command_palette.open);
        }
    }

    /// The commands added to the palette, each found by the words somebody
    /// types for it, locked where the session could not carry it out, and doing
    /// what the button elsewhere does and no more - on the made-up machine,
    /// whose session may read and operate.
    mod commands {
        use super::*;
        use crate::mock::address::{BatteryWord, OutputsWord, RightsWord};

        /// The groups as the palette lists them now, for what is typed
        /// into it: the frame it builds them from, as `show` builds it.
        pub(super) fn listed(window: &Window) -> Vec<(&'static str, Entry)> {
            let state = &window.state;
            let frame = Frame {
                page: state.route.page(),
                folded: state.folded,
                choosable: window.size().x >= 1180.0,
                theme: state.theme,
                zoom: &state.zoom,
                resuming: state.handover.busy,
                calibrating: None,
                identifying: None,
            };
            palette::groups(
                &window.model,
                &frame,
                &state.command_palette,
                &*state.speech,
            )
            .into_iter()
            .flat_map(|group| {
                group
                    .entries
                    .into_iter()
                    .map(move |entry| (group.id, entry))
            })
            .collect()
        }

        /// Every row's value, `group/key`, in the list's order.
        fn values(window: &Window) -> Vec<String> {
            listed(window)
                .iter()
                .map(|(group, entry)| value(group, entry))
                .collect()
        }

        /// The row of one entry, outside "Zuletzt", if it is listed.
        fn row(window: &Window, key: &str) -> Option<Entry> {
            listed(window)
                .into_iter()
                .find(|(group, entry)| *group != "recent" && entry.key == key)
                .map(|(_, entry)| entry)
        }

        /// The same, where the case is about the row being there.
        pub(super) fn entry(window: &Window, key: &str) -> Entry {
            row(window, key).unwrap_or_else(|| panic!("no row {key} in the palette"))
        }

        /// The pages' keys, in their order.
        fn pages(window: &Window) -> Vec<String> {
            listed(window)
                .into_iter()
                .filter(|(group, _)| *group == "pages")
                .map(|(_, entry)| entry.key)
                .collect()
        }

        /// Where a page stands among them.
        fn at(pages: &[String], key: &str) -> usize {
            pages
                .iter()
                .position(|page| page == key)
                .unwrap_or_else(|| panic!("{key} in {pages:?}"))
        }

        /// The palette open over the made-up machine switched as `address`
        /// says.
        fn open(address: Address) -> Window {
            let mut window = Opening::default().address(address).open();
            window.ctrl(Key::K);
            window
        }

        /// The palette open over the made-up machine as it is.
        fn plain() -> Window {
            open(Address::PLAIN)
        }

        /// Typed into the field, as somebody does, and the list followed.
        fn search(window: &mut Window, text: &str) {
            text.clone_into(&mut window.state.command_palette.query);
            window.run(1);
        }

        /// What Enter runs: the first line that can be run.
        fn first(window: &Window) -> Option<String> {
            window.state.command_palette.selected.clone()
        }

        /// The line of `value` run with Enter, as a person who walked to it
        /// does.
        pub(super) fn run(window: &mut Window, value: &str) {
            window.run(1);
            window.state.command_palette.selected = Some(value.to_owned());
            window.key(Key::Enter);
            window.run(1);
        }

        /// The session's rights replaced, as a service granting these.
        fn granting(window: &mut Window, rights: &[hwcockpit_ipc::Right]) {
            if let Some(connection) = window.model.connection.as_mut() {
                connection.rights = rights.to_vec();
            }
            window.run(1);
        }

        /// The service's status saying it holds for this reason.
        fn holding(window: &mut Window, holding: &str) {
            if let Some(status) = window.model.status.as_mut() {
                status.regulating = false;
                status.holding = Some(holding.to_owned());
            }
            window.run(1);
        }

        /// The service's methods the window asked for since this was last
        /// asked.
        fn methods(window: &mut Window) -> Vec<&'static str> {
            window
                .asked()
                .into_iter()
                .map(|request| request.method)
                .collect()
        }

        // Everything to the BIOS.

        /// "hands everything over at once, with no question, and says so
        /// with the way back" (ADR-0244): run, it asks the service and
        /// nobody else, and the receipt offers "Regelung wieder aufnehmen".
        #[test]
        fn release_hands_everything_over_at_once_and_says_so_with_the_way_back() {
            let mut window = plain();
            let speech = window.state.speech;
            let release = entry(&window, "release-all");
            assert_eq!(release.title, speech.release_all());
            assert_eq!(
                release.detail.as_deref(),
                Some(speech.release_all_why_palette())
            );
            let _ = window.asked();
            run(&mut window, "actions/release-all");
            assert!(!window.state.command_palette.open);
            assert!(!window.state.focus.covered(), "no question first");
            let asked = window.asked();
            let sent: Vec<&str> = asked.iter().map(|request| request.method).collect();
            assert_eq!(sent, [crate::tray::handover_method(true)]);
            window.answer(asked[0].reply, &Ok(serde_json::json!({ "released": true })));
            assert!(
                window
                    .try_find(egui::accesskit::Role::Button, speech.resume_all())
                    .is_some(),
                "the receipt's way back"
            );
        }

        /// "offers to take everything back while it is with the BIOS, and
        /// does it at once": one of the two at a time; run, it asks the
        /// service and nobody else.
        #[test]
        fn resume_is_offered_while_everything_is_with_the_bios_and_done_at_once() {
            let mut window = plain();
            holding(&mut window, "released");
            assert!(row(&window, "release-all").is_none());
            let resume = entry(&window, "resume-all");
            assert_eq!(resume.title, window.state.speech.resume_all());
            let _ = window.asked();
            run(&mut window, "actions/resume-all");
            assert_eq!(methods(&mut window), [crate::tray::handover_method(false)]);
            assert!(!window.state.focus.covered(), "no question first");
        }

        /// "offers neither where the machine has no output to hand over
        /// (%s)".
        #[test]
        fn neither_is_offered_where_the_machine_has_no_output_to_hand_over() {
            for reason in ["no_control", "no_writable_control"] {
                let mut window = plain();
                holding(&mut window, reason);
                assert!(row(&window, "release-all").is_none(), "{reason}");
                assert!(row(&window, "resume-all").is_none(), "{reason}");
            }
            let window = open(Address {
                outputs: OutputsWord::None,
                ..Address::PLAIN
            });
            assert!(row(&window, "release-all").is_none());
        }

        /// "is locked without the right to operate, and says which".
        #[test]
        fn release_is_locked_without_the_right_to_operate_and_says_which() {
            let mut window = plain();
            granting(&mut window, &[hwcockpit_ipc::Right::Read]);
            let release = entry(&window, "release-all");
            assert!(release.disabled);
            assert_eq!(
                release.aside.as_deref(),
                Some(window.state.speech.needs_operate_right())
            );
            assert_eq!(window.state.command_palette.take(&release), None);
            assert!(!methods(&mut window).contains(&crate::tray::handover_method(true)));
        }

        /// "is found by %s".
        #[test]
        fn release_is_found_by_the_firmware_s_words() {
            for word in ["Firmware", "BIOS", "Notfall", "sicher", "zurück"] {
                let mut window = plain();
                search(&mut window, word);
                assert!(row(&window, "release-all").is_some(), "{word}");
            }
        }

        // Stopping the service (decided on 2026-10-11).

        /// "opens the question and sends nothing".
        #[test]
        fn stop_opens_the_question_and_sends_nothing() {
            let mut window = plain();
            let stop = entry(&window, "service-stop");
            assert_eq!(stop.title, "Dienst beenden …");
            assert_eq!(stop.title, window.state.speech.service_stop_button());
            assert_eq!(
                stop.detail.as_deref(),
                Some(window.state.speech.service_stop_why_palette())
            );
            assert!(!stop.disabled);
            let _ = window.asked();
            run(&mut window, "actions/service-stop");
            assert!(window.state.stopping.asking);
            assert!(!window.state.stopping.busy());
            assert!(!window.state.command_palette.open);
            assert_eq!(window.errands(), []);
            assert_eq!(methods(&mut window), Vec::<&str>::new());
        }

        /// "is found by %s"; "beenden" lists the end of the program first.
        #[test]
        fn stop_is_found_by_its_words() {
            for word in [
                "Dienst beenden",
                "beenden",
                "stoppen",
                "anhalten",
                "Service",
                "ausschalten",
            ] {
                let mut window = plain();
                search(&mut window, word);
                assert!(row(&window, "service-stop").is_some(), "{word}");
            }
            let mut window = plain();
            search(&mut window, "beenden");
            let values = values(&window);
            let quit = values.iter().position(|value| value == "actions/quit");
            let stop = values
                .iter()
                .position(|value| value == "actions/service-stop");
            assert!(quit.is_some() && quit < stop, "{values:?}");
            assert_eq!(first(&window).as_deref(), Some("actions/quit"));
            // The service's name finds its stop alone.
            search(&mut window, "Dienst beenden");
            assert!(row(&window, "quit").is_none());
            assert_eq!(first(&window).as_deref(), Some("actions/service-stop"));
        }

        // Ending the program (the tray's "Beenden"); over a curve draft not
        // stored it asks first, as the tray's does (`shell/closing.rs`).

        /// "ends the program as the tray's „Beenden“ does, asking nothing
        /// where nothing is unsaved and asking the service nothing", "needs
        /// neither the service nor a right".
        #[test]
        fn quit_ends_the_program_as_the_tray_does() {
            let mut window = plain();
            let quit = entry(&window, "quit");
            assert_eq!(quit.title, "HardwareCockpit beenden");
            assert_eq!(quit.title, window.state.speech.quit_app());
            assert_eq!(
                quit.detail.as_deref(),
                Some(window.state.speech.quit_app_why())
            );
            assert!(!quit.disabled);
            let _ = window.asked();
            run(&mut window, "actions/quit");
            assert!(!window.state.command_palette.open);
            assert!(!window.state.focus.covered(), "no question first");
            assert!(window.state.take_quit());
            assert!(!window.state.take_quit(), "asked once");
            assert_eq!(methods(&mut window), Vec::<&str>::new());
            let mut window = plain();
            window.model.connected = false;
            granting(&mut window, &[]);
            assert!(!entry(&window, "quit").disabled);
        }

        /// "is found by %s".
        #[test]
        fn quit_is_found_by_its_words() {
            for word in [
                "HardwareCockpit beenden",
                "beenden",
                "Programm",
                "Exit",
                "Infobereich",
            ] {
                let mut window = plain();
                search(&mut window, word);
                assert!(row(&window, "quit").is_some(), "{word}");
            }
        }

        // The settings page.

        /// "is found by the words of what is chosen there: %s", in German
        /// and in English, each language by the other's name as well.
        #[test]
        fn the_settings_page_is_found_by_the_language_and_the_unit() {
            for word in ["Sprache", "Language", "Fahrenheit", "Einheit", "°F", "°f"] {
                let mut window = plain();
                search(&mut window, word);
                assert!(row(&window, "page:settings").is_some(), "{word}");
            }
            for word in ["Language", "Sprache", "Fahrenheit", "Unit", "°F"] {
                let mut window = Opening::default().english().open();
                window.ctrl(Key::K);
                search(&mut window, word);
                assert!(row(&window, "page:settings").is_some(), "{word}");
            }
        }

        /// "leaves the board's names to the command that only hands the
        /// fans over": "Firmware" finds the handover alone, and "BIOS"
        /// lists it before the stop.
        #[test]
        fn the_board_s_names_are_left_to_the_command_that_only_hands_the_fans_over() {
            let mut window = plain();
            search(&mut window, "Firmware");
            assert!(row(&window, "release-all").is_some());
            assert!(row(&window, "service-stop").is_none());
            search(&mut window, "BIOS");
            let values = values(&window);
            let release = values
                .iter()
                .position(|value| value == "actions/release-all");
            let stop = values
                .iter()
                .position(|value| value == "actions/service-stop");
            assert!(release.is_some(), "{values:?}");
            assert!(stop.is_none() || release < stop, "{values:?}");
        }

        // The service's page (ADR-0129).

        /// "is found by %s".
        #[test]
        fn the_service_s_page_is_found_by_what_is_set_on_it() {
            for word in [
                "Dienst",
                "Service",
                "Starttyp",
                "Autostart",
                "Protokollstufe",
            ] {
                let mut window = plain();
                search(&mut window, word);
                assert!(row(&window, "page:system/service").is_some(), "{word}");
            }
        }

        /// "is the line Enter runs for its own name, and opens the page":
        /// ahead of the stop, and the settings page no longer found by it.
        #[test]
        fn the_service_s_page_is_the_line_enter_runs_for_its_own_name() {
            let mut window = plain();
            search(&mut window, "Dienst");
            assert_eq!(first(&window).as_deref(), Some("pages/page:system/service"));
            assert!(row(&window, "page:settings").is_none());
            window.key(Key::Enter);
            assert_eq!(window.state.route.page(), Page::Service);
            assert!(!window.state.command_palette.open);
        }

        /// "is listed first under System, as in the side bar".
        #[test]
        fn the_service_s_page_is_listed_first_under_system() {
            let window = plain();
            let pages = pages(&window);
            assert!(at(&pages, "page:system/service") > at(&pages, "page:rules/outputs"));
            assert!(at(&pages, "page:system/service") < at(&pages, "page:system/logs"));
            assert!(at(&pages, "page:system/logs") < at(&pages, "page:settings"));
            assert!(at(&pages, "page:settings") < at(&pages, "page:system/info"));
            let service = entry(&window, "page:system/service");
            assert_eq!(service.title, "Dienst");
            assert_eq!(service.detail.as_deref(), Some("System"));
        }

        /// "takes the log level's command to the service's page, where the
        /// level is set now".
        #[test]
        fn the_log_level_s_command_goes_to_the_service_s_page() {
            let mut window = plain();
            let level = entry(&window, "log-level");
            assert_eq!(level.detail.as_deref(), Some("Öffnet die Seite „Dienst“."));
            run(&mut window, "actions/log-level");
            assert_eq!(window.state.route.page(), Page::Service);
        }

        // The pages under "Regeln" (ADR-0193).

        /// "finds "Profile & Kurven" by %s, where the page "Profile" and the
        /// control page were found".
        #[test]
        fn profiles_and_curves_are_found_by_the_words_of_the_pages_they_took_in() {
            for word in ["Profilübersicht", "Zuordnung"] {
                let mut window = plain();
                search(&mut window, word);
                assert!(
                    row(&window, "page:rules/profiles-and-curves").is_some(),
                    "{word}"
                );
                assert!(row(&window, "page:rules/profiles").is_none(), "{word}");
            }
        }

        /// "finds "Ausgänge" by %s".
        #[test]
        fn the_outputs_are_found_by_their_words() {
            for word in ["Ausgänge", "Steuerung", "Erkennen"] {
                let mut window = plain();
                search(&mut window, word);
                assert!(row(&window, "page:rules/outputs").is_some(), "{word}");
            }
        }

        /// "leaves "Kalibrieren" to the command, so that Enter calibrates".
        #[test]
        fn calibrating_is_left_to_the_command() {
            let mut window = plain();
            search(&mut window, "Kalibrieren");
            assert!(row(&window, "page:rules/outputs").is_none());
            assert!(
                first(&window).is_some_and(|value| value.starts_with("actions/calibrate:")),
                "{:?}",
                first(&window)
            );
        }

        /// "lists the outputs behind the profiles and their curves, and no
        /// page of profiles".
        #[test]
        fn the_outputs_stand_behind_the_profiles_and_their_curves() {
            let mut window = plain();
            let pages = pages(&window);
            assert!(!pages.iter().any(|page| page == "page:rules/profiles"));
            assert!(
                at(&pages, "page:rules/outputs") > at(&pages, "page:rules/profiles-and-curves")
            );
            assert!(at(&pages, "page:rules/outputs") < at(&pages, "page:system/service"));
            assert_eq!(entry(&window, "page:rules/outputs").title, "Ausgänge");
            run(&mut window, "pages/page:rules/outputs");
            assert_eq!(window.state.route.page(), Page::Control);
            assert!(!window.state.command_palette.open);
        }

        // The saved copies.

        /// "opens the list".
        #[test]
        fn the_saved_copies_open_their_list() {
            let mut window = open(Address {
                rights: RightsWord::Manage,
                ..Address::PLAIN
            });
            let restore = entry(&window, "config-backups");
            assert_eq!(restore.title, window.state.speech.backups_earlier_palette());
            assert!(!restore.disabled);
            run(&mut window, "actions/config-backups");
            assert!(window.state.backups.open);
        }

        /// "is locked without the right to manage, and says which": the
        /// made-up session may read and operate.
        #[test]
        fn the_saved_copies_are_locked_without_the_right_to_manage() {
            let mut window = plain();
            let restore = entry(&window, "config-backups");
            assert!(restore.disabled);
            assert_eq!(
                restore.aside.as_deref(),
                Some(window.state.speech.needs_manage_right())
            );
            assert_eq!(window.state.command_palette.take(&restore), None);
            assert!(!window.state.backups.open);
        }

        /// "is where %s leads, and the import is not".
        #[test]
        fn backup_words_lead_to_the_saved_copies_and_not_to_the_import() {
            for word in ["Backup", "Sicherung", "wiederherstellen"] {
                let mut window = open(Address {
                    rights: RightsWord::Manage,
                    ..Address::PLAIN
                });
                search(&mut window, word);
                assert_eq!(
                    first(&window).as_deref(),
                    Some("actions/config-backups"),
                    "{word}"
                );
                assert!(row(&window, "config-import").is_none(), "{word}");
            }
        }

        /// "leaves %s to the import".
        #[test]
        fn file_words_are_left_to_the_import() {
            for word in ["importieren", "Datei"] {
                let mut window = plain();
                search(&mut window, word);
                assert!(row(&window, "config-import").is_some(), "{word}");
            }
        }

        // The theme, the info page and the zoom.

        /// "finds the dark theme by %s".
        #[test]
        fn the_dark_theme_is_found_by_its_words() {
            for word in ["dunkel", "Dark", "Nachtmodus"] {
                let mut window = plain();
                search(&mut window, word);
                assert!(row(&window, "theme:dark").is_some(), "{word}");
            }
        }

        /// "finds the info page by %s".
        #[test]
        fn the_info_page_is_found_by_its_words() {
            for word in ["Version", "Lizenz", "Lizenzen", "Treiber", "Info", "Über"] {
                let mut window = plain();
                search(&mut window, word);
                assert!(row(&window, "page:system/info").is_some(), "{word}");
            }
        }

        /// "lists the step down locked at the bottom of the list, and says
        /// why".
        #[test]
        fn the_step_down_is_locked_at_the_bottom_of_the_list_and_says_why() {
            let mut window = Opening {
                preferences: crate::preferences::Preferences {
                    zoom: Some(0.25),
                    ..crate::preferences::Preferences::default()
                },
                ..Opening::default()
            }
            .open();
            window.ctrl(Key::K);
            let out = entry(&window, "zoom-out");
            assert!(out.disabled);
            assert_eq!(
                out.aside.as_deref(),
                Some(window.state.speech.zoom_smallest())
            );
            assert_eq!(out.aside.as_deref(), Some("kleinste Stufe"));
            assert_eq!(
                entry(&window, "zoom-in").detail.as_deref(),
                Some("Auf 33 %")
            );
        }

        /// "finds all three by %s".
        #[test]
        fn the_zoom_s_three_are_found_by_its_words() {
            for word in [
                "Zoom",
                "größer",
                "kleiner",
                "Schriftgröße",
                "Skalierung",
                "vergrößern",
            ] {
                let mut window = plain();
                search(&mut window, word);
                for key in ["zoom-in", "zoom-out", "zoom-reset"] {
                    assert!(row(&window, key).is_some(), "{word}: {key}");
                }
            }
        }

        // The battery's page (ADR-0186).

        /// "is found by %s, and opens the page".
        #[test]
        fn the_battery_is_found_by_its_words_and_opens_its_page() {
            for word in ["Akku", "Ladestand", "Restlaufzeit"] {
                let mut window = open(Address {
                    battery: BatteryWord::Notebook,
                    ..Address::PLAIN
                });
                search(&mut window, word);
                assert!(row(&window, "page:hardware/battery").is_some(), "{word}");
                run(&mut window, "pages/page:hardware/battery");
                assert_eq!(window.state.route.page(), Page::Battery, "{word}");
            }
        }

        /// "is listed behind the network's place, under the hardware".
        #[test]
        fn the_battery_is_listed_behind_the_network_under_the_hardware() {
            let window = open(Address {
                battery: BatteryWord::Notebook,
                ..Address::PLAIN
            });
            let pages = pages(&window);
            assert!(at(&pages, "page:hardware/battery") > at(&pages, "page:hardware/cpu"));
            assert!(at(&pages, "page:hardware/battery") > at(&pages, "page:hardware/network"));
            assert!(
                at(&pages, "page:hardware/battery") < at(&pages, "page:rules/profiles-and-curves")
            );
            assert_eq!(
                entry(&window, "page:hardware/battery").detail.as_deref(),
                Some("Hardware")
            );
        }
    }
}

/// The palette on the window against the made-up
/// service (`testing.rs`): a sensor asked for in the palette from another
/// page, its row on the sensors page then, on the screen. The pages are
/// changed by the side bar; the palette is opened
/// with its key and asked with `@`, which asks for sensors only. What the
/// page does with the wish is held by the sensors page's own cases
/// (`pages/sensors/cases.rs`, "A sensor the palette asks for"); this is the
/// whole way once, at the size the window opens in.
#[cfg(test)]
#[cfg(feature = "mock")]
mod leads_to_a_row {
    use egui::Key;
    use egui::accesskit::{Role, Toggled};

    use crate::shell::route::Page;
    use crate::testing::{Opening, Widget, Window};

    /// A temperature of the board: no page of its own, so its row is its
    /// home.
    const SENSOR: &str = "CPUTIN";

    /// A page reached by its entry in the side bar, whose name begins with
    /// `entry`.
    fn go_to(window: &mut Window, entry: &str, page: Page) {
        let bar = window.find(Role::Navigation, "Hauptnavigation").rect;
        let link = window
            .find_all(Role::Link)
            .into_iter()
            .find(|link| bar.contains_rect(link.rect) && link.name.starts_with(entry))
            .unwrap_or_else(|| panic!("an entry {entry:?}"));
        window.press_at(link.rect.center());
        window.answer_from_mock();
        assert_eq!(window.state.route.page(), page);
    }

    /// The palette opened with its key, `@` and the sensor's name typed,
    /// the first hit - which names it - run with Enter.
    fn ask(window: &mut Window, name: &str) {
        window.ctrl(Key::K);
        let field = window
            .focused()
            .unwrap_or_else(|| panic!("the palette's field has the keyboard"));
        assert_eq!(field.role, Role::EditableComboBox);
        window.type_text(&format!("@{name}"));
        let first = window
            .find_all(Role::ListBoxOption)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("a hit for {name}"));
        assert!(first.name.contains(name), "{first:?}");
        window.key(Key::Enter);
        window.run(3);
        assert!(window.try_find(Role::Dialog, "Befehlspalette").is_none());
        window.answer_from_mock();
        window.run(3);
    }

    /// The sensor's row, by the button that carries its name, where one
    /// is drawn.
    fn row(window: &Window) -> Option<Widget> {
        window.try_find(Role::Button, SENSOR)
    }

    /// Whether a box stands wholly in the part of the page on the screen.
    fn in_sight(window: &Window, rect: egui::Rect) -> bool {
        let main = window.find(Role::Main, "").rect;
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, window.size());
        main.intersect(screen).contains_rect(rect)
    }

    /// The switch that shows the hidden sensors, one of them hidden.
    fn hidden_too(window: &Window) -> Option<Toggled> {
        let named = window.state.speech.sensors_hidden_too(1);
        window
            .try_find(Role::CheckBox, &named)
            .and_then(|switch| switch.toggled)
    }

    /// "the palette leads to the row of a hidden sensor, and leaves the
    /// sensor hidden": CPUTIN hidden on the sensors page, asked for from
    /// the overview; the sensors page shows the hidden ones, the row is on
    /// the screen, says it is hidden and offers the way back. Left and
    /// opened again, the page has it out of its list.
    #[test]
    fn it_leads_to_the_row_of_a_hidden_sensor_and_leaves_it_hidden() {
        let mut window = Opening::default().page("sensors").open();
        window.answer_from_mock();
        let speech = window.state.speech;
        window.press(Role::Button, speech.sensors_open_all());
        assert!(row(&window).is_some());
        window.press(Role::Button, &speech.sensor_hide(SENSOR));
        window.answer_from_mock();
        window.run(2);
        assert_eq!(row(&window), None);
        assert_eq!(hidden_too(&window), Some(Toggled::False));

        go_to(&mut window, "Übersicht", Page::Overview);
        ask(&mut window, SENSOR);

        assert_eq!(window.state.route.page(), Page::Sensors);
        assert_eq!(hidden_too(&window), Some(Toggled::True));
        let found = row(&window).unwrap_or_else(|| panic!("the row of {SENSOR}"));
        assert!(in_sight(&window, found.rect), "{found:?}");
        let line = window
            .painted()
            .into_iter()
            .filter(|(_, rect)| {
                rect.center().y >= found.rect.min.y && rect.center().y <= found.rect.max.y
            })
            .map(|(text, _)| text)
            .collect::<Vec<_>>();
        assert!(
            line.iter().any(|text| text == speech.sensor_hidden()),
            "{line:?}"
        );
        assert!(
            window
                .try_find(Role::Button, &speech.sensor_unhide(SENSOR))
                .is_some()
        );

        go_to(&mut window, "Übersicht", Page::Overview);
        go_to(&mut window, "Sensoren", Page::Sensors);
        assert_eq!(row(&window), None);
        assert_eq!(hidden_too(&window), Some(Toggled::False));
    }

    /// "the palette leads to a row the page's kept search left out, and
    /// empties that search": "drive" typed in the search, which the page's
    /// address keeps; asked for from the overview, the row is on the screen
    /// and the search emptied, in the field and in the address.
    #[test]
    fn it_leads_to_a_row_the_kept_search_left_out_and_empties_it() {
        let mut window = Opening::default().page("sensors").open();
        window.answer_from_mock();
        let search = window.find_all(Role::SearchInput);
        assert_eq!(search.len(), 1, "{search:#?}");
        window.press_at(search[0].rect.center());
        window.type_text("drive");
        window.run(2);
        assert_eq!(row(&window), None);
        assert_eq!(window.state.route.address(), "#/sensors?q=drive");

        go_to(&mut window, "Übersicht", Page::Overview);
        ask(&mut window, SENSOR);

        assert_eq!(window.state.route.page(), Page::Sensors);
        let found = row(&window).unwrap_or_else(|| panic!("the row of {SENSOR}"));
        assert!(in_sight(&window, found.rect), "{found:?}");
        let search = window.find_all(Role::SearchInput);
        assert_eq!(search[0].value.as_deref().unwrap_or_default(), "");
        assert_eq!(window.state.route.address(), "#/sensors");
    }
}
