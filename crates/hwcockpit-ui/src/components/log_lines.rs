// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The log's lines, as a list - the one list the log page and the strip at
//! the foot of the window both draw (ADR-0126).
//!
//! The rows, their four columns, the levels' colours and the mark of the
//! picked line are written here and nowhere else. It draws and asks
//! nothing: the rows come from whoever holds the feed (`logs/feed.rs`), and
//! what a press on one means is the caller's - the page puts the line into
//! the column beside the list, the strip opens the page on it.
//!
//! # Two sizes
//!
//! - [`Look::Framed`] is the page's: a sunken field with an edge of its own
//!   inside the card; its floor of two hundred pixels is
//!   the page's to keep.
//! - [`Look::Flush`] is the strip's: the same rows from one edge of the
//!   strip to the other under one hairline of `line_soft`, with no frame.
//!
//! `pinned` is the other thing the strip asks for and the page does not:
//! the newest line at the lower edge, and kept there as lines arrive while
//! the reader is there (`foot`).
//!
//! # A row
//!
//! 24 px - sixteen of line and four of padding at each end -, its columns
//! of the list's type - the time as wide as it is, the level 7.5 em, the
//! source up to 10.6 em, the message and the fields the rest -, 10 px apart,
//! each cut with an ellipsis where it ends; a bar of two pixels at its left,
//! transparent but on the picked line.
//!
//! The fields - the rest of the line, as the service wrote it
//! (`sensor="lpc/nct6779d/temp/1" celsius=31.5`) - stand after the message on
//! the same line, in the ink of the time and the source: `ink_faint`, and
//! `ink_dim` on the picked line, whose tint the faint one falls short on
//! (`look/contrast.rs`, `TINTED`). The message
//! comes first ([`shared`]): it takes its own width, but leaves the fields
//! [`FIELDS_EMS`] at the least, and the fields take what is left. Where the
//! row cannot give the fields that least without cutting the message under
//! it too, the fields are not drawn and the message takes the whole rest, as
//! it does on a line without fields. The picked line takes them apart in the
//! column beside the page's list (`pages/logs/line.rs`).
//!
//! The list scrolls by the wheel and by its scroll bar. A line the keys
//! reach is scrolled into sight in the frame egui says its control gained
//! the focus ([`into_sight`]), and only then: a line below the list's view
//! takes the press in an empty box there, and at 200 % and in the smallest
//! window the keyboard can stand on a line that stays below the view
//! (`docs/06-quality/accessibility.md`, G-23). The bar is the window's one
//! (`shell/scroll.rs`, [`scroll::bar`]): at the list's right inside its
//! edge, where the rows give it its strip while the list is longer than it
//! is - the rows' count says so before any is drawn, so a row is as wide in
//! one frame as in the next.

use egui::{
    Color32, CornerRadius, CursorIcon, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

use crate::logs::{Row, Tone, tone};
use crate::look::{self, Palette, size};
use crate::shell::access::Told;
use crate::shell::focus::{Focus, Ring, activated};
use crate::shell::scroll;
use crate::shell::text::{Face, Text};
use crate::shell::{radius, snapped};

/// How high one row is: `look::TARGET`.
pub(crate) const ROW: f32 = 24.0;

/// The width of the level's column and of the target's, in ems of the
/// list's type: the level's fixed, the target's at most.
const LEVEL_EMS: f32 = 7.5;
const TARGET_EMS: f32 = 10.6;

/// The least the fields are given beside a message, in ems of the list's
/// type: a name and a short value, `ms=212` or `drives=2`, whole - less than
/// that would be an ellipsis and a letter or two.
const FIELDS_EMS: f32 = 8.0;

/// The line a row's type stands in.
const LINE: f32 = 16.0;

/// How far from the lower edge still counts as at it (`AT_FOOT`): less than
/// a row, so a reader who scrolled up by one line has scrolled up.
const AT_FOOT: f32 = 4.0;

/// Which of the two sizes to draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Look {
    /// The page's: a field with an edge of its own.
    Framed,
    /// The strip's: edge to edge under a hairline.
    Flush,
}

/// How far the list is scrolled down, in points, and whether it is at its
/// lower end - where a pinned list stays as lines arrive (`foot`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Scroll {
    pub(crate) by: f32,
    pub(crate) at_foot: bool,
}

impl Scroll {
    /// A list that opens at its end, as the strip's does.
    pub(crate) const FOOT: Self = Self {
        by: 0.0,
        at_foot: true,
    };

    /// A list that opens at its oldest line, as the page's does.
    pub(crate) const TOP: Self = Self {
        by: 0.0,
        at_foot: false,
    };
}

impl Default for Scroll {
    fn default() -> Self {
        Self::FOOT
    }
}

/// What the list is to draw.
pub(crate) struct Lines<'a> {
    /// The lines, oldest first, as `sift` hands them.
    pub(crate) rows: &'a [Row],
    /// The picked line, by where it stands in the answer (`Row.at`).
    pub(crate) picked: Option<usize>,
    pub(crate) look: Look,
    /// Whether the newest line is kept at the lower edge.
    pub(crate) pinned: bool,
    /// What the list is named, where something names it: the strip's, where nothing beside it says
    /// what a press on a line does.
    pub(crate) says: Option<&'a str>,
}

/// How tall the list's content is, its edge included: what the page's grid
/// counts as the list's own height (its `max-content`).
pub(crate) fn content_height(count: usize, look: Look) -> f32 {
    #[expect(clippy::cast_precision_loss, reason = "at most five hundred rows")]
    let rows = count as f32 * ROW;
    match look {
        Look::Framed => rows + 2.0,
        Look::Flush => rows + 1.0,
    }
}

/// Draws the list into `rect` - its edge or its hairline included -,
/// scrolled as `scroll` says; brings the line `reveal` names to the middle
/// of the list, once. Each row's
/// control is pushed to `controls`. Says the line that was pressed, by
/// where it stands in the answer.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the list's place, its lines, its scroll and the frame's keyboard, and the rows in their order"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    rect: Rect,
    lines: &Lines<'_>,
    scroll: &mut Scroll,
    reveal: &mut Option<usize>,
    palette: &Palette,
    focus: &mut Focus,
    controls: &mut Vec<Id>,
) -> Option<usize> {
    let painter = ui.painter();
    let view = match lines.look {
        Look::Framed => {
            let boxed = snapped(ui, rect);
            painter.rect_filled(boxed, radius(look::RADIUS), palette.bg_sunken);
            painter.rect_stroke(
                boxed,
                radius(look::RADIUS),
                Stroke::new(1.0, palette.line),
                StrokeKind::Inside,
            );
            rect.shrink(1.0)
        }
        Look::Flush => {
            let rule = Rect::from_min_size(rect.min, vec2(rect.width(), 1.0));
            painter.rect_filled(snapped(ui, rule), CornerRadius::ZERO, palette.line_soft);
            let view = Rect::from_min_max(pos2(rect.min.x, rect.min.y + 1.0), rect.max);
            painter.rect_filled(snapped(ui, view), CornerRadius::ZERO, palette.bg_sunken);
            view
        }
    };

    // Where it is scrolled: at the foot while a pinned list's reader is
    // there, wherever the reader put it otherwise; the wheel over the list
    // moves it.
    #[expect(clippy::cast_precision_loss, reason = "at most five hundred rows")]
    let content = lines.rows.len() as f32 * ROW;
    let most = (content - view.height()).max(0.0);
    if lines.pinned && scroll.at_foot {
        scroll.by = most;
    }
    if let Some(at) = reveal.take()
        && let Some(index) = lines.rows.iter().position(|row| row.at == at)
    {
        #[expect(clippy::cast_precision_loss, reason = "at most five hundred rows")]
        let middle = index as f32 * ROW + ROW / 2.0;
        scroll_to(scroll, (middle - view.height() / 2.0).round(), most);
        ui.ctx().request_repaint();
    }
    if ui.rect_contains_pointer(view) {
        let delta = ui.input(|input| input.smooth_scroll_delta.y);
        if delta != 0.0 {
            scroll_to(scroll, scroll.by - delta, most);
        }
    }
    scroll.by = scroll.by.clamp(0.0, most);
    // The rows leave the scroll bar its strip while the list scrolls.
    let rows = Rect::from_min_max(
        view.min,
        pos2(
            view.max.x - if most > 0.0 { scroll::ROOM } else { 0.0 },
            view.max.y,
        ),
    );

    // The list, named where it is, its rows under it.
    if let Some(says) = lines.says {
        Told::new(egui::Role::List)
            .named(says)
            .container()
            .within(view)
            .at(ui, id.with("list"), rows);
    }
    let clipped = painter.with_clip_rect(view.intersect(ui.clip_rect()));
    // The rows scroll in the list: one out of sight is an item of the list
    // all the same (`access::view`).
    let _viewed = crate::shell::access::view(ui, view);
    let reader = crate::shell::access::on(ui.ctx());
    let mut pressed = None;
    for (index, row) in lines.rows.iter().enumerate() {
        #[expect(clippy::cast_precision_loss, reason = "at most five hundred rows")]
        let top = view.min.y + index as f32 * ROW - scroll.by;
        let rect = Rect::from_min_size(pos2(view.min.x, top), vec2(rows.width(), ROW));
        let hit = rect.intersect(view);
        let hit = if hit.is_positive() {
            hit
        } else {
            Rect::from_min_size(rect.min, egui::Vec2::ZERO)
        };
        let row_id = row_id(id, lines.rows, index);
        let response = ui
            .interact(hit, row_id, Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        controls.push(response.id);
        focus.stop(ui, &response, Ring::around(rect, 0.0));
        // Each line an item of the list, in sight or not.
        if lines.says.is_some() {
            Told::new(egui::Role::ListItem)
                .container()
                .keeps_texts()
                .within(view)
                .at(ui, row_id.with("item"), rect);
        }
        // A button named by its line - its moment, level, source, message and
        // fields, whole, where the row cuts them or leaves the fields out -,
        // the picked one told as the current one; its texts are not read a
        // second time. It stands where its row does, out of sight as well, for
        // the item it is in. Its name is written only where a screen reader
        // asked for the tree: five hundred of them, every frame, for nobody,
        // were five hundred strings made and thrown away.
        if reader {
            Told::button(&named(row))
                .current(lines.picked == Some(row.at))
                .within(view)
                .reaching(rect)
                .on(ui, &response);
        }
        if response.gained_focus() && into_sight(scroll, rect, view, most) {
            ui.ctx().request_repaint();
        }
        if activated(ui, &response, false) {
            pressed = Some(row.at);
        }
        if rect.max.y < view.min.y || rect.min.y > view.max.y {
            continue;
        }
        let picked = lines.picked == Some(row.at);
        if picked {
            // Tinted, and a bar of the accent at its edge. A tenth of the
            // accent and no more: a level of warning keeps 4.5:1 on it in the
            // light theme (`look/contrast.rs`, `TINTED`).
            clipped.rect_filled(
                rect,
                CornerRadius::ZERO,
                palette.tint(
                    look::mix_oklab(palette.accent, 0.1, palette.bg_sunken),
                    palette.bg_sunken,
                ),
            );
            clipped.rect_filled(
                Rect::from_min_size(rect.min, vec2(2.0, ROW)),
                CornerRadius::ZERO,
                palette.accent,
            );
            // The current line, marked so in a contrast theme.
            crate::shell::focus::chosen(&clipped, rect, 0.0, palette);
        } else if response.hovered() {
            clipped.rect_filled(rect, CornerRadius::ZERO, palette.bg_row_hot);
        }
        paint_row(&clipped, rect, row, picked, palette);
    }
    let by = scroll::bar(
        ui,
        &scroll::Bar {
            id: id.with("bar"),
            layer: ui.layer_id(),
            strip: scroll::strip(view, scroll::Axis::Down),
            clip: view.intersect(ui.clip_rect()),
            axis: scroll::Axis::Down,
            length: view.height(),
            most,
        },
        scroll.by,
        palette,
    );
    if (by - scroll.by).abs() > f32::EPSILON {
        scroll_to(scroll, by, most);
    }
    pressed
}

/// Scrolls a line reached by the keys into sight; says whether it moved
/// the list.
fn into_sight(scroll: &mut Scroll, row: Rect, view: Rect, most: f32) -> bool {
    if row.min.y < view.min.y {
        scroll_to(scroll, scroll.by - (view.min.y - row.min.y), most);
        true
    } else if row.max.y > view.max.y {
        scroll_to(scroll, scroll.by + (row.max.y - view.max.y), most);
        true
    } else {
        false
    }
}

/// Scrolls the list to `to`, within its bounds, and says whether it is at
/// its foot from then on.
fn scroll_to(scroll: &mut Scroll, to: f32, most: f32) {
    scroll.by = to.clamp(0.0, most);
    scroll.at_foot = most - scroll.by <= AT_FOOT;
}

/// The id a row's controls are kept under (`row_id`): what its line says, and
/// how many lines before it in the list say the same - not where it stands in
/// the answer. With the buffer full every answer moves the lines along, and a
/// row kept by its place handed the keyboard's focus and the pointer's hover to
/// another line on every reload (G-23). Lines that say the same say it in the
/// same millisecond, so only the run of rows of that moment is looked through.
fn row_id(id: Id, rows: &[Row], index: usize) -> Id {
    let Some(row) = rows.get(index) else {
        return id.with(("line", index));
    };
    let says = |other: &Row| {
        other.moment == row.moment
            && other.level == row.level
            && other.target == row.target
            && other.message == row.message
            && other.fields == row.fields
            && other.code == row.code
    };
    let before = rows
        .get(..index)
        .unwrap_or_default()
        .iter()
        .rev()
        .take_while(|other| other.moment == row.moment)
        .filter(|other| says(other))
        .count();
    id.with((
        "line",
        row.moment,
        row.level.as_str(),
        row.target.as_str(),
        row.message.as_str(),
        row.fields.as_str(),
        row.code.as_deref(),
        before,
    ))
}

#[cfg(test)]
thread_local! {
    /// How many rows' names [`named`] has written on this thread, for the
    /// case that holds them to a screen reader that asked.
    pub(crate) static NAMED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// What a row's button is named: everything the line says, whole, the
/// fields last where it has any.
fn named(row: &Row) -> String {
    #[cfg(test)]
    NAMED.with(|written| written.set(written.get() + 1));
    let said = format!("{} {} {} {}", row.time, row.word, row.target, row.message);
    if row.fields.is_empty() {
        said
    } else {
        format!("{said} {}", row.fields)
    }
}

/// How the room after the source is shared (`Shared`): what the message
/// may take, and what the fields get - nothing where they are not drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Shared {
    message: f32,
    fields: Option<f32>,
}

/// The room after the source shared between a message `message` wide and
/// the line's fields, where it has any, `gap` apart: the message its own
/// width, but at most what leaves the fields `least`; the fields what is
/// left. Where that would cut the message under `least` - or under its own
/// width, where it is narrower - the fields are not drawn and the message
/// has the whole room, as a line without fields has.
fn shared(room: f32, message: f32, fields: bool, gap: f32, least: f32) -> Shared {
    let alone = Shared {
        message: room,
        fields: None,
    };
    if !fields {
        return alone;
    }
    let most = room - gap - least;
    if most < message.min(least) {
        return alone;
    }
    let message = message.min(most);
    Shared {
        message,
        fields: Some(room - message - gap),
    }
}

/// A row's columns: the time, the level in its tone, the target, the
/// message and the fields, each cut with an ellipsis where its column ends;
/// the picked line's message and untoned level in the full ink, and its
/// time, target and fields in `ink_dim`: `ink_faint` falls short of 4.5:1 on
/// the picked line's tint in the light theme (`look/contrast.rs`, `TINTED`).
fn paint_row(painter: &egui::Painter, rect: Rect, row: &Row, picked: bool, palette: &Palette) {
    let ink = if picked { palette.ink } else { palette.ink_dim };
    let faint = if picked {
        palette.ink_dim
    } else {
        palette.ink_faint
    };
    let top = rect.min.y + look::SPACE[1];
    let gap = look::SPACE[4];
    // The bar's two pixels at the left, and 8 px.
    let mut x = rect.min.x + 2.0 + look::SPACE[3];
    let when = Text::new(painter, &row.time, Face::Mono, size::NOTE, 0.0, faint);
    when.paint_in_line(painter, pos2(x, top), LINE);
    x += when.width() + gap;
    let level_ink = match tone(&row.level) {
        Some(Tone::Bad) => palette.bad,
        Some(Tone::Warn) => palette.warn,
        None => ink,
    };
    let level_width = LEVEL_EMS * size::NOTE;
    cut(painter, &row.word, level_ink, level_width).paint_in_line(painter, pos2(x, top), LINE);
    x += level_width + gap;
    let target_width = TARGET_EMS * size::NOTE;
    cut(painter, &row.target, faint, target_width).paint_in_line(painter, pos2(x, top), LINE);
    x += target_width + gap;
    let end = rect.max.x - look::SPACE[3];
    let whole = Text::new(painter, &row.message, Face::Mono, size::NOTE, 0.0, ink).width();
    let room = shared(
        end - x,
        whole,
        !row.fields.is_empty(),
        gap,
        FIELDS_EMS * size::NOTE,
    );
    let message = cut(painter, &row.message, ink, room.message);
    message.paint_in_line(painter, pos2(x, top), LINE);
    if room.fields.is_some() {
        // Right after the message as drawn, and to the row's end.
        let x = x + message.width() + gap;
        cut(painter, &row.fields, faint, end - x).paint_in_line(painter, pos2(x, top), LINE);
    }
}

/// A cell's text in the list's type, cut where its column ends with an
/// ellipsis: as many letters as fit with it.
fn cut(painter: &egui::Painter, text: &str, colour: Color32, width: f32) -> Text {
    let laid = |text: &str| Text::new(painter, text, Face::Mono, size::NOTE, 0.0, colour);
    let whole = laid(text);
    if whole.width() <= width + 0.01 {
        return whole;
    }
    let letters: Vec<(usize, char)> = text.char_indices().collect();
    for count in (0..letters.len()).rev() {
        let end = letters.get(count).map_or(text.len(), |(at, _)| *at);
        let shortened = format!("{}…", text.get(..end).unwrap_or_default());
        let candidate = laid(&shortened);
        if candidate.width() <= width + 0.01 || count == 0 {
            return candidate;
        }
    }
    laid("…")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row of the list, said at `moment`, at the place `at`.
    fn a_row(at: usize, moment: u64, message: &str) -> Row {
        Row {
            at,
            time: String::new(),
            moment,
            level: "info".to_owned(),
            word: "Info".to_owned(),
            target: "hwcockpitd".to_owned(),
            message: message.to_owned(),
            fields: String::new(),
            code: None,
        }
    }

    /// G-23: a row is kept under what its line says, wherever it stands, and
    /// two lines that say the same in the same millisecond under ids of their
    /// own.
    #[test]
    fn a_row_is_kept_under_what_its_line_says_not_where_it_stands() {
        let id = Id::NULL.with("lines");
        let before = [a_row(0, 1, "a"), a_row(1, 2, "b"), a_row(2, 3, "c")];
        // One line more, the oldest gone: every line one place on.
        let after = [a_row(0, 2, "b"), a_row(1, 3, "c"), a_row(2, 4, "d")];
        assert_eq!(row_id(id, &before, 1), row_id(id, &after, 0));
        assert_eq!(row_id(id, &before, 2), row_id(id, &after, 1));
        assert_ne!(row_id(id, &before, 2), row_id(id, &after, 2));
        // The same line twice in one millisecond, and once more apart.
        let twice = [
            a_row(0, 5, "x"),
            a_row(1, 5, "y"),
            a_row(2, 5, "x"),
            a_row(3, 6, "x"),
        ];
        let ids: Vec<Id> = (0..twice.len()).map(|at| row_id(id, &twice, at)).collect();
        for (at, one) in ids.iter().enumerate() {
            for other in ids.get(at + 1..).unwrap_or_default() {
                assert_ne!(one, other);
            }
        }
        // The first of the two keeps its id when the other goes.
        let once = [a_row(0, 5, "x"), a_row(1, 5, "y")];
        assert_eq!(row_id(id, &twice, 0), row_id(id, &once, 0));
    }

    /// The list's own height is its rows and its edge: what the page's
    /// grid gives it before the rest is shared out.
    #[test]
    fn a_list_is_as_tall_as_its_rows_and_its_edge() {
        assert!((content_height(11, Look::Framed) - 266.0).abs() < f32::EPSILON);
        assert!((content_height(0, Look::Flush) - 1.0).abs() < f32::EPSILON);
    }

    /// The room the row's message and fields share, as `paint_row` hands
    /// it: 10 px apart, the fields' least 8 em of 11.5 px.
    fn share(room: f32, message: f32, fields: bool) -> Shared {
        shared(
            room,
            message,
            fields,
            look::SPACE[4],
            FIELDS_EMS * size::NOTE,
        )
    }

    #[test]
    fn a_line_without_fields_gives_its_message_the_whole_room() {
        assert_eq!(
            share(600.0, 150.0, false),
            Shared {
                message: 600.0,
                fields: None
            }
        );
        // Long or the room narrow: still the whole of it, and no gap.
        assert_eq!(
            share(80.0, 900.0, false),
            Shared {
                message: 80.0,
                fields: None
            }
        );
    }

    #[test]
    fn a_short_message_has_its_fields_right_after_it() {
        assert_eq!(
            share(600.0, 150.0, true),
            Shared {
                message: 150.0,
                fields: Some(440.0)
            }
        );
    }

    #[test]
    fn a_long_message_is_cut_where_it_leaves_the_fields_their_least() {
        let least = FIELDS_EMS * size::NOTE;
        assert_eq!(
            share(600.0, 900.0, true),
            Shared {
                message: 600.0 - 10.0 - least,
                fields: Some(least)
            }
        );
    }

    #[test]
    fn a_row_too_narrow_for_both_leaves_the_fields_out() {
        let least = FIELDS_EMS * size::NOTE;
        // The fields' least would cut the message under its own.
        assert_eq!(
            share(150.0, 900.0, true),
            Shared {
                message: 150.0,
                fields: None
            }
        );
        // Just enough for both at their least, and a hair less.
        let both = 2.0 * least + 10.0;
        assert_eq!(share(both, 900.0, true).fields, Some(least));
        assert_eq!(share(both - 0.5, 900.0, true).fields, None);
        // A message shorter than the least keeps its own width whole.
        assert_eq!(share(least + 10.0 + 40.0, 40.0, true).fields, Some(least));
        assert_eq!(share(least + 10.0 + 39.0, 40.0, true).fields, None);
    }

    #[test]
    fn a_row_s_button_is_named_by_its_fields_too() {
        let row = Row {
            at: 0,
            time: "07:06:00.000".to_owned(),
            moment: 0,
            level: "debug".to_owned(),
            word: "Debug".to_owned(),
            target: "hwcockpitd::control".to_owned(),
            message: "cycle took longer than usual".to_owned(),
            fields: "ms=212".to_owned(),
            code: None,
        };
        assert_eq!(
            named(&row),
            "07:06:00.000 Debug hwcockpitd::control cycle took longer than usual ms=212"
        );
        let without = Row {
            fields: String::new(),
            ..row
        };
        assert_eq!(
            named(&without),
            "07:06:00.000 Debug hwcockpitd::control cycle took longer than usual"
        );
    }

    #[test]
    fn a_scroll_knows_whether_it_is_at_the_foot() {
        let mut scroll = Scroll::TOP;
        scroll_to(&mut scroll, 100.0, 103.0);
        assert!(scroll.at_foot, "within a few pixels of the end");
        scroll_to(&mut scroll, 50.0, 103.0);
        assert!(!scroll.at_foot);
        scroll_to(&mut scroll, 500.0, 103.0);
        assert!((scroll.by - 103.0).abs() < f32::EPSILON);
    }
}
