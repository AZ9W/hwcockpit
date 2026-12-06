// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The header, which is the window's title bar (ADR-0127), with the
//! window's buttons and the theme switch, an enclosed choice.
//!
//! From left to right: the emblem, the brand, the palette's button, the
//! free stretch, and the group of the rest - the connection, the rights,
//! the light, a rule and the theme switch - with the window's three buttons
//! in the corner. One row from 1120 px on; under that the group moves to a
//! second row of its own, at its right end, and the buttons stay in the
//! corner of the first (ADR-0127). Under 411 px the brand is left out, its
//! column and gap with it, and the palette's field moves up to the emblem:
//! the window is never narrower than 640 px (`LEAST_SIZE` in `app.rs`),
//! which is under 411 points only at a zoom of 175 % and more (`zoom.rs`),
//! and 128 points at 500 % - narrower than the window's three buttons (138),
//! which then begin 10 points left of the window. Down to 138 points, 690 px
//! at 500 %, everything of the bar stays inside the window
//! (`in_a_narrow_window_the_bar_wraps_and_every_control_stays_inside`).
//!
//! A right click on the bar where nothing else takes it opens Windows'
//! window menu there, and Alt+Space under the first row (`window_menu_at`,
//! `keys::window_menu`): move, size, minimise, maximise, close.
//!
//! **In a narrow window the bar takes more lines** ([`Bar`]): where the
//! group is wider than the window less its padding, its parts wrap among
//! themselves - the connection, the rights, the light, the theme switch with
//! its rule - each line ending at the right end, as the one line of the
//! group does; the rule is left out where the switch begins a line. A part
//! wider than that alone is cut with an ellipsis: the rights' value with its
//! whole behind it (`components/clipped.rs`), the light's word, which its
//! description says whole. Where the first row leaves the field, with no
//! brand beside it, less than 24 points, the field takes a line of its own
//! under the first, and the emblem with it where the first row has no room
//! for that either. The buttons keep the first row's corner. The bar is as
//! tall as its lines, and the frame lays out everything under it from that
//! height (`shell.rs`).
//!
//! The palette's field opens the command palette (`command_palette.rs`);
//! "verbunden" says in a tip as whom and to which service
//! (`components/tip.rs`). The light opens the list of alarms and warnings
//! under it (`messages.rs`); a press on it, as on every part of the group
//! but its gaps, does not move the window, as only the bar itself, its gaps,
//! the emblem and the brand move it. The theme switch chooses (`theme.rs`).

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{
    Color32, CornerRadius, CursorIcon, Key, Rect, Sense, Stroke, StrokeKind, Ui, ViewportCommand,
    pos2, vec2,
};

use super::access::{self, Told};
use super::command_palette;
use super::focus::{Ring, activated};
use super::icons::{self, Icon};
use super::light::{self, Tone};
use super::state::State;
use super::text::{Face, Text, baseline_in, line_height};
use super::theme::ThemeChoice;
use super::{Window, dotted, gaps, radius, snapped};
use crate::components::clipped::Clipped;
use crate::components::tip::Side;
use crate::look::{self, Palette, size};
use crate::model::Model;
use crate::words::{Words, shared};

/// `look::GAP`, between the bar's parts and between the parts of the rest.
const GAP: f32 = look::GAP;

/// The palette button's width where there is room.
const FIND_WIDTH: f32 = 240.0;

/// The least the palette's button gives way to for the free stretch.
const FIND_LEAST: f32 = 168.0;

/// One of the window's buttons.
const BUTTON_WIDTH: f32 = 46.0;

/// One button of the theme switch: 11 px either side of a glyph of
/// `size::GLYPH`.
const OPTION_WIDTH: f32 = 11.0 + size::GLYPH + 11.0;

/// The track's own padding and border round its buttons.
const TRACK_INSET: f32 = 2.0 + 1.0;

/// How far a glyph standing in a line hangs under its baseline, in ems.
const ICON_DROP: f32 = 0.14;

/// The height of one button of the theme switch.
fn option_height() -> f32 {
    2.0 * look::SPACE[1] + line_height(size::TEXT)
}

/// The height of the theme switch, the tallest part of the rest.
fn track_height() -> f32 {
    option_height() + 2.0 * TRACK_INSET
}

/// The window's width under which the header takes two rows (measured as
/// ADR-0127 says).
const ONE_ROW_LEAST: f32 = 1120.0;

/// The width under which the brand is left out (the first row's least with
/// the brand, 410.21875 px, rounded up).
const BRAND_LEAST: f32 = 411.0;

/// Where the emblem begins: the bar's padding and the emblem's own margin.
const EMBLEM_LEFT: f32 = look::SPACE[7] + look::SPACE[1];

/// The emblem's box, 16 by 16.
const EMBLEM: f32 = 16.0;

/// The free stretch the first row keeps at the least, to take the window by.
const STRETCH_LEAST: f32 = 24.0;

/// The free stretch the first row of two keeps while the palette's button
/// has `FIND_LEAST` beside it.
const STRETCH_KEPT: f32 = 120.0;

/// The least the palette's field is drawn at in the first row without the
/// brand; narrower, it takes a line of its own.
const FIELD_LEAST: f32 = 24.0;

/// What a control of the bar senses: a press, and a drag that begins on it,
/// which is kept from the bar under it. egui hands a press on a widget that
/// senses clicks alone, laid over one that senses drags, to both (egui
/// 0.38's `hit_test.rs` and its test `buttons_on_window`), so a drag from
/// the palette's field would move the window; the bar moves it only from a
/// press on the bar itself and its bare marks.
fn control() -> Sense {
    Sense::click_and_drag()
}

/// The same for words of the bar that are no control and no stop for Tab:
/// the rights, the word "getrennt".
fn words() -> Sense {
    Sense::CLICK | Sense::DRAG
}

/// Whether a window this wide draws the header in two rows.
pub(super) fn two_rows(width: f32) -> bool {
    width < ONE_ROW_LEAST
}

/// The height of a key in the palette's field: a line of 1.5 at
/// `size::CAPS`, an edge above and two below.
fn key_line() -> f32 {
    (size::CAPS * 1.5 * 64.0).floor() / 64.0
}

/// The palette's field: as tall as a key, its padding and its border.
fn find_height() -> f32 {
    key_line() + 3.0 + 2.0 * 3.0 + 2.0
}

/// The first row of two: the field and its margins, 10 px above and below
/// (46.75 px as measured).
fn first_row_height() -> f32 {
    find_height() + 2.0 * look::SPACE[4]
}

/// The bar's height where the group keeps a line of its own and the field
/// its place in the first row, the least it has at a width. One row: the
/// rest's margin above and below the track, and the border under the bar
/// (52.39 px). Two: the first row, then the group with 2 px above it and
/// 10 px below, and the border (91.14 px). A bar of more lines is
/// [`Bar::height`].
pub(super) fn height(two_rows: bool) -> f32 {
    if two_rows {
        first_row_height() + look::SPACE[0] + track_height() + look::SPACE[4] + 1.0
    } else {
        2.0 * look::SPACE[4] + track_height() + 1.0
    }
}

/// Where Windows' window menu opens for its key, Alt+Space: at the window's
/// left edge under the row of the emblem - the bar in one row, its first row
/// in two -, as Windows opens it under a title bar of its own.
pub(super) fn window_menu_at(screen: Rect) -> egui::Pos2 {
    let row = if two_rows(screen.width()) {
        first_row_height()
    } else {
        height(false)
    };
    pos2(screen.min.x, screen.min.y + row)
}

/// One part of the group, as the group's lines hold them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Link,
    Rights,
    Light,
    /// The theme switch, with the rule before it where something stands
    /// before it in its line.
    Switch,
}

/// The header laid out at a window's width before anything is drawn: in
/// which line each part stands, and from that how tall the bar is. The
/// frame lays out what is under the bar from [`Bar::height`] and draws the
/// bar with [`show`] in the same frame.
pub(super) struct Bar {
    /// The bar in one row (`two_rows`).
    one_row: bool,
    /// The brand, where the window is wide enough for it (`BRAND_LEAST`).
    brand: Option<Text>,
    /// The palette's field on a line of its own under the first row.
    field_below: bool,
    /// The emblem on the field's line as well: the first row has no room
    /// for it beside the window's buttons and the stretch.
    emblem_below: bool,
    /// The group of the rest, its words cut to the window where one alone is
    /// wider.
    group: Rest,
    /// The group's lines, each with its parts from left to right: one in one
    /// row, one or more under the first row in two.
    lines: Vec<Vec<Part>>,
}

impl Bar {
    /// The bar in a window `width` wide, for this model.
    pub(super) fn lay(
        painter: &egui::Painter,
        width: f32,
        model: &Model,
        palette: &Palette,
        state: &State,
    ) -> Self {
        let one_row = !two_rows(width);
        // The room a line of the group has: the window less the bar's
        // padding at either end.
        let room = width - 2.0 * look::SPACE[7];
        let speech = state.speech;
        let group = Rest::new(
            painter,
            model,
            palette,
            &*speech,
            state.messages.acknowledged(),
            room,
        );
        let brand = (width >= BRAND_LEAST).then(|| {
            Text::new(
                painter,
                shared::BRAND,
                Face::Semibold,
                size::GLYPH,
                0.1 * size::GLYPH,
                palette.ink,
            )
        });
        // Where the brand stands, `BRAND_LEAST` is the width at which the
        // first row still has room for the field; without it, the field
        // keeps the first row while it gets `FIELD_LEAST` there.
        let buttons_left = width - 3.0 * BUTTON_WIDTH;
        let field_below = !one_row
            && brand.is_none()
            && buttons_left - GAP - STRETCH_LEAST - GAP - field_left() < FIELD_LEAST;
        let emblem_below = field_below && EMBLEM_LEFT + EMBLEM + STRETCH_LEAST > buttons_left;
        let lines = if one_row {
            vec![group.parts()]
        } else {
            group.lines(room)
        };
        Self {
            one_row,
            brand,
            field_below,
            emblem_below,
            group,
            lines,
        }
    }

    /// How tall the bar is: one row; or the first row, the field's line
    /// where it has one, and every line of the group with 2 px above it,
    /// then 10 px and the border.
    pub(super) fn height(&self) -> f32 {
        if self.one_row {
            return height(false);
        }
        let mut height = first_row_height();
        if self.field_below {
            height += first_row_height();
        }
        for _ in &self.lines {
            height += look::SPACE[0];
            height += track_height();
        }
        height + look::SPACE[4] + 1.0
    }
}

/// Where the palette's field begins without the brand: a gap after the
/// emblem - in the first row, and on a line of its own.
fn field_left() -> f32 {
    EMBLEM_LEFT + EMBLEM + GAP
}

/// Draws the header into its rectangle, as [`Bar::lay`] laid it out.
pub(super) fn show(
    ui: &mut Ui,
    rect: Rect,
    bar: &Bar,
    model: &Model,
    palette: &Palette,
    window: Window,
    state: &mut State,
) {
    let painter = ui.painter().clone();
    painter.rect_filled(snapped(ui, rect), CornerRadius::ZERO, palette.bg_panel);
    let border = Rect::from_min_max(pos2(rect.min.x, rect.max.y - 1.0), rect.max);
    painter.rect_filled(snapped(ui, border), CornerRadius::ZERO, palette.line);

    // The bar itself moves the window and a double click on it maximises it;
    // everything that is pressed for something else is laid over it below,
    // and takes the press from it. No stop for Tab: it is the bar, not a
    // control. It reaches over every line, so the free parts of each take
    // the window.
    let content = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.max.y - 1.0));
    let response = ui.interact(
        content,
        ui.scope_id().with("title bar"),
        Sense::CLICK | Sense::DRAG,
    );
    // The bar is no control - a press on it moves the window: nothing to
    // read.
    access::ground(&response);
    title_bar(ui, &response, window, state);

    // The row the title bar's parts stand in: the whole bar in one row, the
    // first of two otherwise; and the field's line under it where it has
    // one.
    let row = if bar.one_row {
        content
    } else {
        Rect::from_min_size(content.min, vec2(content.width(), first_row_height()))
    };
    let field_row = if bar.field_below {
        Rect::from_min_size(
            pos2(content.min.x, row.max.y),
            vec2(content.width(), first_row_height()),
        )
    } else {
        row
    };
    // Each part centred in its row.
    let centred = |row: Rect, height: f32| row.min.y + (row.height() - height) / 2.0;

    // The emblem, after the bar's padding and its own margin.
    let emblem_row = if bar.emblem_below { field_row } else { row };
    let mut x = rect.min.x + look::SPACE[7] + look::SPACE[1];
    icons::emblem(
        ui,
        Rect::from_min_size(pos2(x, centred(emblem_row, EMBLEM)), vec2(EMBLEM, EMBLEM)),
    );
    x += EMBLEM + GAP;

    // The brand: `size::GLYPH`, semibold, letters 0.1 em apart; left
    // out in a window too narrow for the first row with it.
    if let Some(brand) = &bar.brand {
        let line = line_height(size::GLYPH);
        brand.paint_in_line(&painter, pos2(x, centred(row, line)), line);
        x += brand.width() + GAP;
    }

    // The window's buttons in the corner, and the rest before them in one
    // row or under the first row in two.
    let buttons_left = rect.max.x - 3.0 * BUTTON_WIDTH;
    let group = &bar.group;
    // The group's lines: the one line before the buttons in one row; in two,
    // each ending 16 px from the window's right edge, under the first row
    // and the field's line, 2 px apart.
    let mut placed: Vec<(f32, f32, &[Part])> = Vec::new();
    if bar.one_row {
        let left = buttons_left - GAP - group.width();
        placed.push((left, centred(row, track_height()), &bar.lines[0][..]));
    } else {
        let right = rect.max.x - look::SPACE[7];
        let mut top = field_row.max.y + look::SPACE[0];
        for line in &bar.lines {
            let width = group.line_width(line);
            // Inside the window where the line is wider than its room.
            let left = (right - width)
                .max(rect.min.x + ((rect.width() - width) / 2.0).clamp(0.0, look::SPACE[7]));
            placed.push((left, top, &line[..]));
            top += track_height() + look::SPACE[0];
        }
    }
    let rest_left = placed.first().map_or(buttons_left, |line| line.0);

    // The palette's button: 240 px where there is room, narrower down to its
    // least before the free stretch goes under 24 px. In two rows it shares
    // the first with the buttons alone: it gives way down to its least for
    // a stretch of 120 px, then the stretch gives way down to 24 px, and
    // after that the button may give way to nothing; on a line of its own
    // it ends at the bar's padding.
    let find_width = if bar.one_row {
        let room = rest_left - GAP - STRETCH_LEAST - GAP - x;
        FIND_WIDTH.min(room).max(FIND_LEAST)
    } else if bar.field_below {
        x = rect.min.x + field_left();
        (rect.max.x - look::SPACE[7] - x).clamp(0.0, FIND_WIDTH)
    } else {
        let most = (buttons_left - GAP - STRETCH_LEAST - GAP - x).max(0.0);
        (buttons_left - STRETCH_KEPT - x)
            .max(FIND_LEAST.min(most))
            .min(FIND_WIDTH)
    };

    // In the document's order, which is the order Tab walks: the field, the
    // group, the window's buttons.
    find(
        ui,
        x,
        find_width,
        |height| centred(field_row, height),
        palette,
        state,
    );
    let mut light = Rect::NOTHING;
    for (left, top, parts) in placed {
        if let Some(rect) = group.show_line(ui, pos2(left, top), parts, palette, state) {
            light = rect;
        }
    }
    window_buttons(
        ui,
        Rect::from_min_max(pos2(buttons_left, row.min.y), pos2(rect.max.x, row.max.y)),
        palette,
        window,
        state,
    );
    // The list under the light, over everything while it stands - opened
    // first where a press on a notification asked for it (ADR-0245).
    state.open_asked_alarms();
    super::messages::show(ui, light, model, palette, state);
}

/// What a press on the bar itself asks of Windows, as on a title bar of
/// Windows' own: a drag moves the window, a double click maximises it or
/// gives it back its size, and a right click opens Windows' window menu
/// where it was made (`App::paint` shows it) - each only where nothing laid
/// over the bar took the press.
fn title_bar(ui: &Ui, response: &egui::Response, window: Window, state: &mut State) {
    if response.drag_started() {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if response.double_clicked() {
        ui.ctx()
            .send_viewport_cmd(ViewportCommand::Maximized(!window.maximised));
    }
    if response.secondary_clicked()
        && let Some(at) = response
            .interact_pointer_pos()
            .or_else(|| response.hover_pos())
    {
        state.ask_window_menu(at);
    }
}

/// The palette's button: a press, Enter or Space opens the
/// palette.
#[expect(
    clippy::too_many_lines,
    reason = "the field, its glyph, its words cut to the room and its keys"
)]
fn find(
    ui: &Ui,
    left: f32,
    width: f32,
    centred: impl Fn(f32) -> f32,
    palette: &Palette,
    state: &mut State,
) {
    let painter = ui.painter();
    let speech = state.speech;
    let key_line = key_line();
    let key_height = key_line + 3.0;
    let height = find_height();
    let rect = Rect::from_min_size(pos2(left, centred(height)), vec2(width, height));
    // Off while the setup holds the window, the calibration's dialog is
    // open, an export or an import holds it or a question about the service
    // is asked, at 45 %: the palette would not open over any of them
    // (`palette.unavailable`).
    let off = state.setup.open
        || state.calibrations.open.is_some()
        || state.transfer.busy()
        || state.stopping.asking;
    let response = if off {
        ui.interact(rect, ui.scope_id().with("palette"), Sense::DRAG)
            .on_hover_cursor(CursorIcon::NotAllowed)
    } else {
        let response = ui
            .interact(rect, ui.scope_id().with("palette"), control())
            .on_hover_cursor(CursorIcon::PointingHand);
        state
            .focus
            .stop(ui, &response, Ring::around(rect, look::RADIUS));
        response
    };
    // Named by its words, the keys beside them hidden, the shortcut said as
    // the keys that work it.
    Told::button(speech.palette_open())
        .shortcut("Control+K")
        .disabled(off)
        .on(ui, &response);
    if !off && activated(ui, &response, false) {
        command_palette::open(ui, state);
    }
    let faded = |colour: Color32| {
        if off {
            colour.gamma_multiply(0.45)
        } else {
            colour
        }
    };
    let palette = &Palette {
        line_strong: faded(palette.line_strong),
        line: faded(palette.line),
        ink_dim: faded(palette.ink_dim),
        ..*palette
    };
    let (fill, ink) = if response.hovered() && !off {
        (palette.bg_row_hot, palette.ink_dim)
    } else {
        (faded(palette.bg_sunken), faded(palette.ink_faint))
    };
    let edge = snapped(ui, rect);
    painter.rect_filled(edge, radius(look::RADIUS), fill);
    painter.rect_stroke(
        edge,
        radius(look::RADIUS),
        Stroke::new(1.0, palette.line_strong),
        StrokeKind::Inside,
    );

    // Inside its padding, `3px 5px 3px 9px`, the parts centred.
    let inner = Rect::from_min_max(
        rect.min + vec2(1.0 + 9.0, 1.0 + 3.0),
        rect.max - vec2(1.0 + 5.0, 1.0 + 3.0),
    );
    let middle = |height: f32| inner.min.y + (inner.height() - height) / 2.0;
    // Nothing of it past its edge: a field narrowed
    // to little more than its keys cuts them.
    let clipped = painter.with_clip_rect(rect.shrink(1.0).intersect(painter.clip_rect()));
    let painter = &clipped;
    let glyph = size::TEXT;
    icons::paint(
        ui,
        Icon::Search,
        Rect::from_min_size(pos2(inner.min.x, middle(glyph)), vec2(glyph, glyph)),
        ink,
    );
    let words_x = inner.min.x + glyph + look::SPACE[3];
    let line = line_height(size::TEXT);

    // The keys at its right end, three points apart.
    let keys: Vec<Text> = speech
        .palette_keys()
        .iter()
        .map(|key| Text::new(painter, key, Face::Mono, size::CAPS, 0.0, palette.ink_dim))
        .collect();
    let widths: Vec<f32> = keys
        .iter()
        .map(|key| (key.width() + 2.0 * 5.0 + 2.0).max(1.6 * size::CAPS))
        .collect();
    let total: f32 = widths.iter().sum::<f32>() + gaps(widths.len(), 3.0);
    // The words before them, ending in an ellipsis where the field is
    // narrower than they are; the keys stay whole and go on past
    // the field's start where it is narrower still.
    let room = (inner.max.x - total - look::SPACE[3] - words_x).max(0.0);
    let what = Clipped::new(
        painter,
        speech.palette_open(),
        Face::Body,
        size::TEXT,
        0.0,
        ink,
        room,
    );
    // Not even the ellipsis where the room has gone.
    if what.width() <= room + 0.01 {
        what.text
            .paint_in_line(painter, pos2(words_x, middle(line)), line);
    }
    let mut x = (inner.max.x - total).max(words_x + look::SPACE[3]);
    let top = middle(key_height);
    for (key, width) in keys.iter().zip(widths) {
        let cap = snapped(
            ui,
            Rect::from_min_size(pos2(x, top), vec2(width, key_height)),
        );
        // The edge, two pixels at the bottom like a key's cap, and the field
        // inside it.
        painter.rect_filled(cap, CornerRadius::same(4), palette.line);
        let field = Rect::from_min_max(cap.min + vec2(1.0, 1.0), cap.max - vec2(1.0, 2.0));
        painter.rect_filled(field, CornerRadius::same(3), palette.bg_sunken);
        // Centred in it.
        let left = x + (width - key.width()) / 2.0;
        key.paint_in_line(painter, pos2(left, top + 1.0), key_line);
        x += width + 3.0;
    }
}

/// The rest: the connection, the rights, the light, the rule and the theme
/// switch, `look::GAP` apart, centred on the track.
struct Rest {
    connected: bool,
    /// The sentence behind "verbunden" (`summary`): the account, the
    /// service's version and the protocol, only while there is a connection.
    summary: Option<String>,
    link: Text,
    link_colour: Color32,
    /// The term and the value, the value cut where the two are wider than a
    /// line of the group.
    rights: Option<(Text, Clipped)>,
    light: light::Light,
    /// The light's word, cut where the light is wider than a line of the
    /// group.
    light_word: Clipped,
}

impl Rest {
    /// The group, its words cut to `room` where one part alone is wider.
    fn new(
        painter: &egui::Painter,
        model: &Model,
        palette: &Palette,
        words: &dyn Words,
        acknowledged: &std::collections::BTreeSet<u64>,
        room: f32,
    ) -> Self {
        let connected = model.connected;
        // The connection in `ink_faint`, connected in `good`.
        let link_colour = if connected {
            palette.good
        } else {
            palette.ink_faint
        };
        let said = if connected {
            words.link_up()
        } else {
            words.link_down()
        };
        let link = Text::new(painter, said, Face::Body, size::TEXT, 0.0, link_colour);
        // `system.info` names the version it was built as; the greeting the
        // version that answered - all there is before the info has come.
        let summary = model
            .connection
            .as_ref()
            .filter(|_| connected)
            .map(|connection| {
                let version = model
                    .info
                    .as_ref()
                    .map(|info| info.service.as_str())
                    .or(connection.server.as_deref())
                    .unwrap_or(shared::MISSING);
                let protocol = model.info.as_ref().map_or_else(
                    || shared::MISSING.to_owned(),
                    |info| info.protocol.to_string(),
                );
                words.connected_as(
                    connection.user.as_deref().unwrap_or(shared::MISSING),
                    version,
                    &protocol,
                )
            });
        // Only while there is a connection.
        let rights = model
            .connection
            .as_ref()
            .filter(|_| connected)
            .map(|connection| {
                let named = if connection.rights.is_empty() {
                    shared::MISSING.to_owned()
                } else {
                    connection
                        .rights
                        .iter()
                        .map(|right| words.right(*right))
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                let term = Text::new(
                    painter,
                    words.fact_rights(),
                    Face::Body,
                    size::SMALL,
                    0.04 * size::SMALL,
                    palette.ink_faint,
                );
                let value = Clipped::new(
                    painter,
                    &named,
                    Face::Body,
                    size::TEXT,
                    0.0,
                    palette.ink_dim,
                    room - term.width() - look::SPACE[2],
                );
                (term, value)
            });
        let light = light::light_of(model, acknowledged, words);
        let light_word = Clipped::new(
            painter,
            &light.word,
            Face::Body,
            size::TEXT,
            0.0,
            light_ink(&light, palette),
            room - Self::light_frame(),
        );
        Self {
            connected,
            summary,
            link,
            link_colour,
            rights,
            light,
            light_word,
        }
    }

    fn link_width(&self) -> f32 {
        size::TEXT + look::SPACE[2] + self.link.width()
    }

    fn rights_width(&self) -> Option<f32> {
        self.rights
            .as_ref()
            .map(|(term, value)| term.width() + look::SPACE[2] + value.width())
    }

    /// The light without its word: its border and padding, its glyph and
    /// the gap after it.
    fn light_frame() -> f32 {
        2.0 * (1.0 + 9.0) + size::TEXT + look::SPACE[2]
    }

    fn light_width(&self) -> f32 {
        Self::light_frame() + self.light_word.width()
    }

    fn track_width() -> f32 {
        2.0 * TRACK_INSET + 3.0 * OPTION_WIDTH + 2.0 * look::SPACE[0]
    }

    /// The parts there are, in their order.
    fn parts(&self) -> Vec<Part> {
        let mut parts = vec![Part::Link];
        if self.rights.is_some() {
            parts.push(Part::Rights);
        }
        parts.extend([Part::Light, Part::Switch]);
        parts
    }

    /// How wide a line of these parts is, `look::GAP` apart, with the rule
    /// before the switch where it does not begin the line.
    fn line_width(&self, line: &[Part]) -> f32 {
        let mut present: Vec<f32> = Vec::new();
        for (at, part) in line.iter().enumerate() {
            match part {
                Part::Link => present.push(self.link_width()),
                Part::Rights => present.extend(self.rights_width()),
                Part::Light => present.push(self.light_width()),
                Part::Switch => {
                    if at > 0 {
                        present.push(1.0);
                    }
                    present.push(Self::track_width());
                }
            }
        }
        present.iter().sum::<f32>() + gaps(present.len(), GAP)
    }

    /// How wide the whole group is on one line.
    fn width(&self) -> f32 {
        self.line_width(&self.parts())
    }

    /// The parts on lines no wider than `room`: each part on the line
    /// before while it fits there, on a new line otherwise.
    fn lines(&self, room: f32) -> Vec<Vec<Part>> {
        let mut lines: Vec<Vec<Part>> = Vec::new();
        for part in self.parts() {
            match lines.last_mut() {
                Some(line)
                    if self.line_width(&[line.as_slice(), &[part]].concat()) <= room + 0.01 =>
                {
                    line.push(part);
                }
                _ => lines.push(vec![part]),
            }
        }
        lines
    }

    /// Draws one line of the group from `at`, its top; says where the light
    /// stands where the line holds it.
    fn show_line(
        &self,
        ui: &Ui,
        at: egui::Pos2,
        line: &[Part],
        palette: &Palette,
        state: &mut State,
    ) -> Option<Rect> {
        let centre = at.y + track_height() / 2.0;
        let mut x = at.x;
        let mut light = None;
        for (index, part) in line.iter().enumerate() {
            match part {
                Part::Link => {
                    self.link_show(ui, x, centre, palette, state);
                    x += self.link_width() + GAP;
                }
                Part::Rights => {
                    self.rights_show(ui, x, centre, palette, state);
                    x += self.rights_width().unwrap_or(0.0) + GAP;
                }
                Part::Light => {
                    light = Some(self.light_show(ui, x, centre, palette, state));
                    x += self.light_width() + GAP;
                }
                Part::Switch => {
                    let height = track_height();
                    // The rule between what is true of the machine and of
                    // the window, where both stand in the line.
                    if index > 0 {
                        let rule = Rect::from_min_size(pos2(x, at.y), vec2(1.0, height));
                        ui.painter().rect_filled(
                            snapped(ui, rule),
                            CornerRadius::ZERO,
                            palette.line,
                        );
                        x += 1.0 + GAP;
                    }
                    track(
                        ui,
                        Rect::from_min_size(pos2(x, at.y), vec2(Self::track_width(), height)),
                        palette,
                        state,
                    );
                    x += Self::track_width() + GAP;
                }
            }
        }
        light
    }

    /// The connection: a glyph and the word, the word with its dotted line
    /// while there is a sentence behind it - a button then, and a stop for
    /// Tab, and its tip says the sentence.
    fn link_show(&self, ui: &Ui, x: f32, centre: f32, palette: &Palette, state: &mut State) {
        let painter = ui.painter();
        let line = line_height(size::TEXT);
        let link_height = line + if self.connected { 1.0 } else { 0.0 };
        let top = centre - link_height / 2.0;
        icons::paint(
            ui,
            if self.connected {
                Icon::Connected
            } else {
                Icon::Disconnected
            },
            Rect::from_min_size(
                pos2(x, top + (link_height - size::TEXT) / 2.0),
                vec2(size::TEXT, size::TEXT),
            ),
            self.link_colour,
        );
        let word_x = x + size::TEXT + look::SPACE[2];
        self.link.paint_in_line(painter, pos2(word_x, top), line);
        let word = Rect::from_min_size(pos2(word_x, top), vec2(self.link.width(), link_height));
        if self.connected {
            let response = ui
                .interact(word, ui.scope_id().with("link"), control())
                .on_hover_cursor(CursorIcon::Help);
            state.focus.stop(ui, &response, Ring::around(word, 0.0));
            // The word, and the sentence behind it as its description.
            Told::button(self.link.text())
                .described(self.summary.as_deref().unwrap_or_default())
                .on(ui, &response);
            let keyboard = state.focus.visible(true);
            state.tips.show(
                ui,
                &response,
                self.summary.as_deref(),
                Side::Top,
                palette,
                keyboard,
            );
            dotted(
                ui,
                word_x,
                word_x + self.link.width(),
                top + line,
                tip_line(palette, response.hovered()),
            );
        } else {
            // The word alone: no button, but the press is still not the
            // bar's.
            let _ = ui.interact(word, ui.scope_id().with("link"), words());
        }
    }

    /// The rights, term and value on one baseline; a value cut short has
    /// its whole behind it.
    fn rights_show(&self, ui: &Ui, x: f32, centre: f32, palette: &Palette, state: &mut State) {
        let Some((term, value)) = &self.rights else {
            return;
        };
        let painter = ui.painter();
        let line = line_height(size::TEXT);
        let small = line_height(size::SMALL);
        let above = term.baseline_in(small).max(value.text.baseline_in(line));
        let below = (small - term.baseline_in(small)).max(line - value.text.baseline_in(line));
        let top = centre - f32::midpoint(above, below);
        let baseline = top + above;
        term.paint_on_baseline(painter, x, baseline);
        let value_x = x + term.width() + look::SPACE[2];
        // Words and not the bar: a press on them does not move the window.
        let width = self.rights_width().unwrap_or(0.0);
        let words = Rect::from_min_size(pos2(x, top), vec2(width, above + below));
        if value.cut {
            // Under the value's own stop, which takes the pointer for its
            // tip.
            let _ = ui.interact(words, ui.scope_id().with("rights"), self::words());
            let _ = value.show(
                ui,
                ui.scope_id().with("rights value"),
                value_x,
                baseline,
                line,
                palette,
                state,
            );
        } else {
            value.text.paint_on_baseline(painter, value_x, baseline);
            let _ = ui.interact(words, ui.scope_id().with("rights"), self::words());
        }
    }

    /// The light, which opens the list of alarms and warnings under it;
    /// says where it stands.
    fn light_show(
        &self,
        ui: &Ui,
        x: f32,
        centre: f32,
        palette: &Palette,
        state: &mut State,
    ) -> Rect {
        let painter = ui.painter();
        let line = line_height(size::TEXT);
        let light_height = line + 2.0 * 3.0 + 2.0;
        let rect = Rect::from_min_size(
            pos2(x, centre - light_height / 2.0),
            vec2(self.light_width(), light_height),
        );
        let response = ui
            .interact(rect, ui.scope_id().with("light"), control())
            .on_hover_cursor(CursorIcon::PointingHand);
        state
            .focus
            .stop(ui, &response, Ring::around(rect, look::RADIUS));
        // Named for what a press does, the word it shows as its
        // description - whole, where it is cut on the screen; the list it
        // opens is a dialog.
        Told::button(state.speech.messages_open())
            .described(&self.light.word)
            .expanded(state.messages.open)
            .popup(egui::accesskit::HasPopup::Dialog)
            .on(ui, &response);
        // A press opens the list under it, and closes it again.
        if activated(ui, &response, false) {
            state.messages.open = !state.messages.open;
        }
        let (fill, edge) = light_field(&self.light, palette, response.hovered());
        let boxed = snapped(ui, rect);
        painter.rect_filled(boxed, radius(look::RADIUS), fill);
        painter.rect_stroke(
            boxed,
            radius(look::RADIUS),
            Stroke::new(1.0, edge),
            StrokeKind::Inside,
        );
        let inner_top = rect.min.y + 1.0 + 3.0;
        let glyph_x = rect.min.x + 1.0 + 9.0;
        icons::paint(
            ui,
            self.light.icon,
            Rect::from_min_size(
                pos2(glyph_x, inner_top + (line - size::TEXT) / 2.0),
                vec2(size::TEXT, size::TEXT),
            ),
            light_glyph(&self.light, palette),
        );
        self.light_word.text.paint_in_line(
            painter,
            pos2(glyph_x + size::TEXT + look::SPACE[2], inner_top),
            line,
        );
        rect
    }
}

/// The dotted line under a word with a sentence behind it: `ink_faint`,
/// `ink_dim` under the pointer.
pub(crate) fn tip_line(palette: &Palette, hovered: bool) -> Color32 {
    if hovered {
        palette.ink_dim
    } else {
        palette.ink_faint
    }
}

/// The light's ink, by its tone.
fn light_ink(light: &light::Light, palette: &Palette) -> Color32 {
    match light.tone {
        Tone::Neutral => palette.ink_dim,
        Tone::Good => palette.good,
        Tone::Warn => palette.warn,
        Tone::Bad => palette.ink,
    }
}

/// The light's glyph: in `bad` where the word is in `ink`, in the word's
/// colour otherwise.
fn light_glyph(light: &light::Light, palette: &Palette) -> Color32 {
    match light.tone {
        Tone::Bad => palette.bad,
        _ => light_ink(light, palette),
    }
}

/// The light's field and edge, hovered or not.
fn light_field(light: &light::Light, palette: &Palette, hovered: bool) -> (Color32, Color32) {
    let field = if hovered {
        palette.bg_row_hot
    } else {
        palette.bg_sunken
    };
    match light.tone {
        Tone::Neutral | Tone::Good => (field, palette.line),
        Tone::Warn => (field, look::mix_srgb(palette.warn, 0.45, palette.line)),
        // Filled for the emergency, outlined for an alarm; either keeps its
        // ground under the pointer as well.
        Tone::Bad if light.outline => (palette.bg_sunken, palette.bad),
        // The fill a background, `Canvas` in a contrast theme
        // (`Palette::tint`).
        Tone::Bad => (
            palette.tint(
                look::mix_srgb(palette.bad, 0.2, palette.bg_sunken),
                palette.bg_sunken,
            ),
            palette.bad,
        ),
    }
}

/// Where the theme switch's arrow keys lead from the button `at`: left and
/// right round from either end, Home and End to the first and the last.
fn arrowed(ui: &Ui, at: ThemeChoice) -> Option<ThemeChoice> {
    ui.input(|input| {
        let index = ThemeChoice::ALL.iter().position(|theme| *theme == at)?;
        let last = ThemeChoice::ALL.len() - 1;
        let to = if input.key_pressed(Key::ArrowRight) {
            if index == last { 0 } else { index + 1 }
        } else if input.key_pressed(Key::ArrowLeft) {
            if index == 0 { last } else { index - 1 }
        } else if input.key_pressed(Key::Home) {
            0
        } else if input.key_pressed(Key::End) {
            last
        } else {
            return None;
        };
        ThemeChoice::ALL.get(to).copied()
    })
}

/// The theme switch, an enclosed choice (`theme.rs`).
///
/// A press or Enter or Space on a button chooses its theme. Tab stops at
/// one button of the three - the chosen one, or the one the arrow keys last
/// went to - and the arrow keys left and right move between them, round
/// from either end, Home and End to the first and the last, without
/// choosing (measured on 2026-10-30; up and down do nothing there).
fn track(ui: &Ui, rect: Rect, palette: &Palette, state: &mut State) {
    let painter = ui.painter();
    let boxed = snapped(ui, rect);
    painter.rect_filled(boxed, radius(look::RADIUS), palette.bg_panel);
    painter.rect_stroke(
        boxed,
        radius(look::RADIUS),
        Stroke::new(1.0, palette.line),
        StrokeKind::Inside,
    );
    let id_of = |theme: ThemeChoice| ui.scope_id().with(("theme", theme.word()));
    let options: Vec<(ThemeChoice, Rect)> = ThemeChoice::ALL
        .into_iter()
        .zip(0_u8..)
        .map(|(theme, index)| {
            let left =
                rect.min.x + TRACK_INSET + f32::from(index) * (OPTION_WIDTH + look::SPACE[0]);
            (
                theme,
                Rect::from_min_size(
                    pos2(left, rect.min.y + TRACK_INSET),
                    vec2(OPTION_WIDTH, option_height()),
                ),
            )
        })
        .collect();
    let responses: Vec<egui::Response> = options
        .iter()
        .map(|(theme, option)| {
            ui.interact(*option, id_of(*theme), control())
                .on_hover_cursor(CursorIcon::PointingHand)
        })
        .collect();

    // The stop first, then the other two as standing at it.
    let mut focused = None;
    for ((theme, option), response) in options.iter().zip(&responses) {
        if *theme == state.theme_stop && state.focus.stop(ui, response, Ring::around(*option, 4.0))
        {
            focused = Some(*theme);
        }
    }
    for ((theme, option), response) in options.iter().zip(&responses) {
        if *theme != state.theme_stop
            && state.focus.member(ui, response, Ring::around(*option, 4.0))
        {
            focused = Some(*theme);
        }
    }
    if let Some(to) = focused.and_then(|at| arrowed(ui, at)) {
        state.theme_stop = to;
        state.focus.give(ui, id_of(to));
    }

    // A radio group named by its question, each button by its theme's
    // name, for a screen reader alone.
    if let (Some(first), Some(last)) = (options.first(), options.last()) {
        Told::group(egui::Role::RadioGroup, state.speech.appearance_theme()).at(
            ui,
            ui.scope_id().with("theme group"),
            first.1.union(last.1),
        );
    }
    let line = line_height(size::TEXT);
    for ((theme, option), response) in options.iter().zip(&responses) {
        let (theme, option) = (*theme, *option);
        if activated(ui, response, false) {
            state.choose_theme(theme);
        }
        let on = theme == state.theme;
        let name = state.speech.theme_name(theme.word());
        Told::new(egui::Role::RadioButton)
            .named(name)
            .checked(on)
            .on(ui, response);
        // The word for the pointer as well, off the glyph that is all the
        // button draws (ADR-0099).
        state.tips.show_title(ui, response, Some(name), palette);
        if on {
            // Raised and ringed.
            let field = snapped(ui, option);
            painter.rect_filled(field, CornerRadius::same(4), palette.bg_row_hot);
            painter.rect_stroke(
                field,
                CornerRadius::same(4),
                Stroke::new(1.0, look::mix_oklab(palette.line, 0.5, palette.ink_faint)),
                StrokeKind::Inside,
            );
            super::focus::chosen(painter, field, 4.0, palette);
        }
        let ink = if on || response.hovered() {
            palette.ink
        } else {
            palette.ink_dim
        };
        // The glyph stands in a line of the button's text, hanging under
        // its baseline; the glyph has no line of its own, so the button's
        // line decides.
        let baseline = option.min.y + look::SPACE[1] + baseline_in(Face::Body, size::TEXT, line);
        let bottom = baseline + ICON_DROP * size::GLYPH;
        icons::paint(
            ui,
            theme.icon(),
            Rect::from_min_size(
                pos2(option.min.x + 11.0, bottom - size::GLYPH),
                vec2(size::GLYPH, size::GLYPH),
            ),
            ink,
        );
    }
}

/// Minimise, maximise or restore, and close: the
/// last stops of the bar for Tab, each ringed inside itself, each named for
/// a screen reader and, off its glyph, for the pointer.
fn window_buttons(ui: &Ui, rect: Rect, palette: &Palette, window: Window, state: &mut State) {
    let painter = ui.painter();
    // A group named `window_buttons`.
    Told::group(egui::Role::Group, state.speech.window_buttons()).at(
        ui,
        ui.scope_id().with("window buttons"),
        rect,
    );
    let middle = if window.maximised {
        Icon::Restore
    } else {
        Icon::Maximise
    };
    for (index, icon) in [Icon::Minimise, middle, Icon::Close]
        .into_iter()
        .enumerate()
    {
        #[expect(clippy::cast_precision_loss, reason = "three buttons")]
        let left = rect.min.x + index as f32 * BUTTON_WIDTH;
        let button = Rect::from_min_size(pos2(left, rect.min.y), vec2(BUTTON_WIDTH, rect.height()));
        let response = ui.interact(
            button,
            ui.scope_id().with(("window button", index)),
            control(),
        );
        state.focus.stop(ui, &response, Ring::inside(button));
        let name = match icon {
            Icon::Minimise => state.speech.window_minimise(),
            Icon::Close => state.speech.window_close(),
            Icon::Restore => state.speech.window_restore(),
            _ => state.speech.window_maximise(),
        };
        Told::button(name).on(ui, &response);
        // And for the pointer, off the glyph (ADR-0099).
        state.tips.show_title(ui, &response, Some(name), palette);
        let close = icon == Icon::Close;
        let (fill, ink) = if close && response.hovered() {
            (palette.bad, palette.bg_panel)
        } else if response.is_pointer_button_down_on() {
            (palette.line, palette.ink)
        } else if response.hovered() {
            (palette.bg_row_hot, palette.ink)
        } else {
            (Color32::TRANSPARENT, palette.ink_dim)
        };
        if fill != Color32::TRANSPARENT {
            painter.rect_filled(snapped(ui, button), CornerRadius::ZERO, fill);
        }
        let glyph = size::GLYPH;
        icons::paint(
            ui,
            icon,
            Rect::from_center_size(button.center(), vec2(glyph, glyph)),
            ink,
        );
        if activated(ui, &response, false) {
            let command = match icon {
                Icon::Minimise => ViewportCommand::Minimized(true),
                Icon::Close => ViewportCommand::Close,
                _ => ViewportCommand::Maximized(!window.maximised),
            };
            ui.ctx().send_viewport_cmd(command);
        }
    }
}

/// The header and the window's buttons on the window against the made-up
/// service (`testing.rs`): the bar read as a screen reader is told it,
/// pressed, dragged and keyed, at 1240 by 760 unless a case says otherwise.
#[cfg(test)]
#[cfg(feature = "mock")]
mod in_the_window {
    use egui::accesskit::{Role, Toggled};
    use egui::{Key, Pos2, Rect, ViewportCommand, pos2, vec2};

    use super::Icon;
    use crate::look;
    use crate::mock::address::{Address, DriverWord, Scenario};
    use crate::preferences::Preferences;
    use crate::shell::light::{Tone, light_of};
    use crate::shell::theme::ThemeChoice;
    use crate::testing::{Opening, Widget, Window};

    const LIGHT: &str = "Meldungen anzeigen";
    const PALETTE: &str = "Suchen oder Befehl …";
    const BUTTONS: [&str; 3] = ["Minimieren", "Maximieren", "Schließen"];

    fn on(scenario: Scenario) -> Window {
        Window::open(Address {
            scenario,
            ..Address::PLAIN
        })
    }

    /// What the bar holds, in the order it is read.
    fn bar(window: &Window) -> Vec<Widget> {
        window.under(Role::Banner, "")
    }

    fn names(widgets: &[Widget]) -> Vec<&str> {
        widgets.iter().map(|widget| widget.name.as_str()).collect()
    }

    /// Every text painted, joined: a sentence a panel breaks over lines
    /// reads whole here.
    fn painted(window: &Window) -> String {
        window.texts().join(" ")
    }

    /// The light's word, which is its description.
    fn light_word(window: &Window) -> String {
        window
            .find(Role::Button, LIGHT)
            .description
            .unwrap_or_default()
    }

    /// The light's tone, as the bar draws it.
    fn tone(window: &Window) -> Tone {
        light_of(
            &window.model,
            window.state.messages.acknowledged(),
            &*window.state.speech,
        )
        .tone
    }

    /// What the list under the light says, opened by a press: its lines,
    /// joined.
    fn listed(window: &mut Window) -> String {
        window.press(Role::Button, LIGHT);
        assert!(window.state.messages.open);
        let said: Vec<String> = window
            .under(Role::Dialog, window.state.speech.messages())
            .into_iter()
            .map(|widget| widget.name)
            .collect();
        said.join(" ")
    }

    /// Whether a drag from this point asks Windows to move the window.
    fn moves(window: &mut Window, from: Pos2) -> bool {
        let _ = window.take_commands();
        window.drag(from, from + vec2(30.0, 0.0));
        window
            .take_commands()
            .iter()
            .any(|command| matches!(command, ViewportCommand::StartDrag))
    }

    /// Where the emblem stands: before the brand, `look::GAP` from it.
    fn emblem(brand: Rect) -> Rect {
        Rect::from_center_size(
            pos2(brand.min.x - look::GAP - 8.0, brand.center().y),
            vec2(16.0, 16.0),
        )
    }

    /// The window's own buttons, in the order they are read.
    fn window_buttons(window: &Window) -> Vec<Widget> {
        window
            .under(Role::Group, "Fenster")
            .into_iter()
            .filter(|widget| widget.role == Role::Button)
            .collect()
    }

    /// The name of what has the keyboard.
    fn at(window: &Window) -> Option<String> {
        window.focused().map(|widget| widget.name)
    }

    /// Tab pressed until the keyboard is on `name`.
    fn tab_to(window: &mut Window, name: &str) {
        for _ in 0..12 {
            if at(window).as_deref() == Some(name) {
                return;
            }
            window.key(Key::Tab);
        }
        panic!("Tab reaches {name}; the keyboard is on {:?}", at(window));
    }

    /// The texts painted once the pointer has rested on a box for as long
    /// as a `title` takes to open.
    fn rested_on(window: &mut Window, rect: Rect) -> Vec<String> {
        // From elsewhere: a `title` keeps quiet after a press until the
        // pointer has left.
        window.hover(pos2(600.0, 500.0));
        window.hover(rect.center());
        let until = window.time() + 0.7;
        window.leap_to(until);
        window.run(1);
        window.texts()
    }

    // the bar across the top of the window

    /// "names the window as text and not as a heading".
    #[test]
    fn names_the_window_as_text_and_not_as_a_heading() {
        let window = Window::open(Address::PLAIN);
        let bar = bar(&window);
        assert_eq!(
            bar.first().map(|first| (first.role, first.name.as_str())),
            Some((Role::Label, "HardwareCockpit"))
        );
        assert!(
            bar.iter().all(|widget| widget.role != Role::Heading),
            "{bar:#?}"
        );
    }

    /// "names the rights in the bar while there is a service": the
    /// term and its value both, beside "verbunden".
    #[test]
    fn names_the_rights_in_the_bar_while_there_is_a_service() {
        let window = Window::open(Address::PLAIN);
        let speech = window.state.speech;
        let rights: Vec<&str> = window
            .model
            .connection
            .as_ref()
            .map(|connection| {
                connection
                    .rights
                    .iter()
                    .map(|right| speech.right(*right))
                    .collect()
            })
            .unwrap_or_default();
        assert_ne!(rights.join(", "), "");
        let bar = bar(&window);
        let term = bar
            .iter()
            .position(|widget| widget.role == Role::Label && widget.name == speech.fact_rights())
            .unwrap_or_else(|| panic!("the term in {bar:#?}"));
        assert_eq!(
            bar.get(term + 1).map(|value| value.name.clone()),
            Some(rights.join(", "))
        );
        assert!(window.try_find(Role::Button, speech.link_up()).is_some());
    }

    /// "keeps the service, the protocol and the account out of the bar":
    /// none of the three in a word the bar draws, and one term.
    #[test]
    fn keeps_the_service_the_protocol_and_the_account_out_of_the_bar() {
        let window = Window::open(Address::PLAIN);
        let user = window
            .model
            .connection
            .as_ref()
            .and_then(|connection| connection.user.clone())
            .unwrap_or_else(|| panic!("an account"));
        let version = window
            .model
            .info
            .as_ref()
            .map_or_else(|| panic!("a description"), |info| info.service.clone());
        let labels: Vec<Widget> = bar(&window)
            .into_iter()
            .filter(|widget| widget.role == Role::Label)
            .collect();
        for label in &labels {
            assert!(
                !label.name.contains(&user) && !label.name.contains(&version),
                "{label:?}"
            );
        }
        let terms = labels
            .iter()
            .filter(|label| label.name == window.state.speech.fact_rights())
            .count();
        assert_eq!(terms, 1);
    }

    /// "says the account, the service and the protocol behind the word, to
    /// the keyboard and a screen reader": "verbunden" is a stop for
    /// Tab, its tip opens as the keyboard comes to it, and the word is
    /// described by the same sentence.
    #[test]
    fn says_the_account_the_service_and_the_protocol_behind_the_word() {
        let mut window = Window::open(Address::PLAIN);
        let speech = window.state.speech;
        let user = window
            .model
            .connection
            .as_ref()
            .and_then(|connection| connection.user.clone())
            .unwrap_or_else(|| panic!("an account"));
        let info = window
            .model
            .info
            .clone()
            .unwrap_or_else(|| panic!("a description"));
        let said = speech.connected_as(&user, &info.service, &info.protocol.to_string());
        tab_to(&mut window, speech.link_up());
        window.run(3);
        assert!(painted(&window).contains(&said), "{:?}", window.texts());
        assert_eq!(
            window
                .find(Role::Button, speech.link_up())
                .description
                .as_deref(),
            Some(said.as_str())
        );
    }

    /// "says only that it is disconnected, and prints no dashes for what
    /// nobody could ask": the word alone and no button, no rights, no
    /// sentence behind it.
    #[test]
    fn says_only_that_it_is_disconnected_and_prints_no_dashes() {
        let window = on(Scenario::Offline);
        assert!(!window.model.connected);
        let speech = window.state.speech;
        let bar = bar(&window);
        assert!(
            bar.iter()
                .any(|widget| widget.role == Role::Label && widget.name == speech.link_down()),
            "{bar:#?}"
        );
        assert!(window.try_find(Role::Button, speech.link_down()).is_none());
        assert!(bar.iter().all(|widget| widget.name != speech.fact_rights()));
        assert!(
            bar.iter()
                .all(|widget| !widget.name.starts_with('–') && !widget.name.starts_with('—')),
            "{bar:#?}"
        );
        assert!(
            bar.iter()
                .filter(|widget| widget.role != Role::Button || widget.name != LIGHT)
                .all(|widget| widget.description.is_none()),
            "{bar:#?}"
        );
    }

    /// "says there is no connection in the list, asks nothing and lists no
    /// old warning".
    #[test]
    fn says_there_is_no_connection_in_the_list_and_asks_nothing() {
        let mut window = on(Scenario::Offline);
        let speech = window.state.speech;
        // A description from before the break, with a warning in it.
        if let Some(info) = window.model.info.as_mut() {
            info.warnings = vec!["driver_missing".to_owned()];
        }
        window.run(2);
        let _ = window.asked();
        let listed = listed(&mut window);
        assert!(listed.contains(speech.messages_disconnected()), "{listed}");
        assert!(
            !listed.contains(&speech.warning("driver_missing")),
            "{listed}"
        );
        assert_eq!(window.asked(), []);
    }

    /// "draws the choice the store holds, not the one last pressed here":
    /// dark as the settings page left it, and following a choice made there
    /// while the bar stands.
    #[test]
    fn draws_the_choice_the_store_holds() {
        let mut window = Opening {
            preferences: Preferences {
                theme: Some("dark".to_owned()),
                ..Preferences::default()
            },
            ..Opening::default()
        }
        .open();
        let toggled = |window: &Window, name: &str| window.find(Role::RadioButton, name).toggled;
        assert_eq!(toggled(&window, "Dunkel"), Some(Toggled::True));
        assert_eq!(toggled(&window, "Hell"), Some(Toggled::False));
        window.state.choose_theme(ThemeChoice::Light);
        window.run(2);
        assert_eq!(toggled(&window, "Hell"), Some(Toggled::True));
        assert_eq!(toggled(&window, "Dunkel"), Some(Toggled::False));
    }

    /// "keeps the word for the pointer and for anything that reads the
    /// page": each of the three named by its word, the glyph no node of its
    /// own, and the word painted off the glyph for a pointer resting on it.
    #[test]
    fn keeps_the_word_for_the_pointer_and_for_anything_that_reads_the_page() {
        let mut window = Window::open(Address::PLAIN);
        let group = window.under(Role::RadioGroup, "Thema");
        assert_eq!(names(&group), ["System", "Hell", "Dunkel"]);
        assert!(group.iter().all(|widget| widget.role == Role::RadioButton));
        for name in ["System", "Hell", "Dunkel"] {
            let button = window.find(Role::RadioButton, name).rect;
            assert!(
                rested_on(&mut window, button)
                    .iter()
                    .any(|text| text == name),
                "{name}"
            );
        }
    }

    // the left end of the bar (ADR-0127)

    /// "draws no button that folds the side bar, at either width".
    #[test]
    fn draws_no_button_that_folds_the_side_bar_at_either_width() {
        let mut window = Window::open(Address::PLAIN);
        for width in [1240.0, 1100.0] {
            window.resize(width, 760.0);
            let bar = bar(&window);
            assert!(
                bar.iter()
                    .all(|widget| !widget.name.contains("Seitenleiste")),
                "{width}: {bar:#?}"
            );
        }
    }

    /// "begins with the application's icon, then the brand, then the
    /// palette's field - at either width": the emblem painted before the
    /// brand, the brand read first, the field after it and the bar's first
    /// stop for Tab.
    #[test]
    fn begins_with_the_icon_then_the_brand_then_the_palette_s_field() {
        for width in [1240.0, 1100.0] {
            let mut window = Opening::default().size(width, 760.0).open();
            let bar = bar(&window);
            assert_eq!(names(&bar[..2]), ["HardwareCockpit", PALETTE], "{width}");
            let brand = bar[0].rect;
            assert!(
                !window.colours_in(emblem(brand).shrink(4.0)).is_empty(),
                "{width}"
            );
            window.key(Key::Tab);
            window.key(Key::Tab);
            assert_eq!(at(&window).as_deref(), Some(PALETTE), "{width}");
        }
    }

    /// "shows the icon as a picture with no name of its own, and no
    /// control": nothing but the bar itself is told where it stands, and a
    /// press on it is the bar's.
    #[test]
    fn shows_the_icon_as_a_picture_with_no_name_and_no_control() {
        let mut window = Window::open(Address::PLAIN);
        let brand = window.find(Role::Label, "HardwareCockpit").rect;
        let icon = emblem(brand);
        let told: Vec<Widget> = bar(&window)
            .into_iter()
            .filter(|widget| widget.rect.intersects(icon))
            .collect();
        assert_eq!(told, [], "{told:#?}");
        assert!(moves(&mut window, icon.center()));
    }

    // The emblem's box: the probes that measure it.

    /// The emblem as it is painted: the one picture in the bar before the
    /// brand, 16 by 16.
    fn painted_emblem(window: &Window) -> Rect {
        let bar = window.find(Role::Banner, "").rect;
        let brand = window.find(Role::Label, "HardwareCockpit").rect;
        let pictures: Vec<Rect> = window
            .drawn()
            .into_iter()
            .filter(|drawn| {
                drawn.picture && bar.contains_rect(drawn.rect) && drawn.rect.max.x <= brand.min.x
            })
            .map(|drawn| drawn.rect)
            .collect();
        assert_eq!(pictures.len(), 1, "{pictures:#?}");
        pictures[0]
    }

    /// The middle of the brand's line box: its letters' box, which is what
    /// a screen reader is told (`Text::paint_on_baseline`), less half the
    /// rest of the line, rounded down, above it (`shell/text.rs`).
    fn brand_middle(brand: Rect) -> f32 {
        let line = crate::shell::text::line_height(look::size::GLYPH);
        brand.min.y - ((line - brand.height()) / 2.0).floor() + line / 2.0
    }

    /// How far the emblem's middle may stand from the brand's: half a
    /// point, and the half a point the emblem is put
    /// on whole pixels by (`icons::emblem`).
    const ON_ONE_LINE: f32 = 1.0;

    /// Where the glyph of the side bar's first entry begins.
    fn first_glyph(window: &Window) -> f32 {
        let entry = window.find(Role::Link, "Übersicht").rect;
        window
            .drawn()
            .into_iter()
            .filter(|drawn| drawn.picture && entry.contains_rect(drawn.rect))
            .map(|drawn| drawn.rect.min.x)
            .fold(f32::INFINITY, f32::min)
    }

    /// "The application's icon stands in the header, over
    /// the side bar's column of glyphs, and the brand right of it": 16 by
    /// 16 inside the bar, in the row's order emblem, brand, field, on the
    /// brand's line, and its left edge where the glyphs of the bar under it
    /// begin, open and folded. (A picture and no control:
    /// `shows_the_icon_as_a_picture_with_no_name_and_no_control`.)
    #[test]
    fn the_icon_stands_over_the_side_bar_s_column_of_glyphs() {
        let mut window = Window::open(Address::PLAIN);
        let bar = window.find(Role::Banner, "").rect;
        let icon = painted_emblem(&window);
        let brand = window.find(Role::Label, "HardwareCockpit").rect;
        let field = window.find(Role::Button, PALETTE).rect;
        assert_eq!(icon.size(), vec2(16.0, 16.0), "{icon:?}");
        assert!(bar.contains_rect(icon), "{icon:?}");
        assert!(icon.max.x <= brand.min.x, "{icon:?} {brand:?}");
        assert!(brand.max.x <= field.min.x, "{brand:?} {field:?}");
        assert!(
            (icon.center().y - brand_middle(brand)).abs() <= ON_ONE_LINE,
            "{icon:?} {brand:?}"
        );
        assert_eq!(icon.min.x, first_glyph(&window));
        window.press(Role::Button, "Seitenleiste einklappen (Strg+B)");
        assert!(window.state.folded);
        assert_eq!(painted_emblem(&window).min.x, first_glyph(&window));
    }

    /// "The brand stands right of the icon at every width,
    /// and the header is as tall at each": the emblem a step in from the
    /// bar's padding, the brand a gap after it, and neither moving at 1600,
    /// 1180, 1179, 1120, 1119 and 760, on one line with each other.
    #[test]
    #[expect(
        clippy::float_cmp_const,
        reason = "positions and sizes in whole or half points, which an f32 holds exactly; the test holds them exactly"
    )]
    fn the_brand_stands_right_of_the_icon_at_every_width() {
        let mut window = Window::open(Address::PLAIN);
        let icon = painted_emblem(&window);
        let brand = window.find(Role::Label, "HardwareCockpit").rect;
        assert_eq!(icon.min.x, look::SPACE[7] + look::SPACE[1]);
        assert_eq!(brand.min.x, icon.max.x + look::GAP);
        for width in [1600.0, 1180.0, 1179.0, 1120.0, 1119.0, 760.0] {
            window.resize(width, 760.0);
            let now = painted_emblem(&window);
            let named = window.find(Role::Label, "HardwareCockpit").rect;
            assert_eq!(now.min.x, icon.min.x, "the icon at {width}");
            assert_eq!(named.min.x, brand.min.x, "the brand at {width}");
            assert!(
                (now.center().y - brand_middle(named)).abs() <= ON_ONE_LINE,
                "at {width}: {now:?} {named:?}"
            );
        }
    }

    // the bar as the window's title bar (ADR-0127)

    /// "draws the window's three buttons after everything else in it": the
    /// last three things read in the bar, after the theme switch, and the
    /// last three stops for Tab.
    #[test]
    fn draws_the_window_s_three_buttons_after_everything_else_in_it() {
        let mut window = Window::open(Address::PLAIN);
        let bar = bar(&window);
        assert!(bar.len() > 3);
        assert_eq!(names(&bar[bar.len() - 3..]), BUTTONS);
        let theme = bar
            .iter()
            .position(|widget| widget.name == "Dunkel")
            .unwrap_or_else(|| panic!("the theme switch in {bar:#?}"));
        assert!(theme < bar.len() - 3);
        tab_to(&mut window, "System");
        for name in BUTTONS {
            window.key(Key::Tab);
            assert_eq!(at(&window).as_deref(), Some(name));
        }
    }

    /// The bar, the icon, the name, the free stretch and the group move the
    /// window, each by itself: a drag from the brand, the emblem, the free
    /// stretch or a gap of the group moves the window; one from a control,
    /// from the rights or from the list under the light does not.
    #[test]
    fn moves_the_window_from_the_bar_and_from_no_control() {
        let mut window = Window::open(Address::PLAIN);
        let find = |window: &Window, role: Role, name: &str| window.find(role, name).rect;
        let brand = find(&window, Role::Label, "HardwareCockpit");
        let palette = find(&window, Role::Button, PALETTE);
        let link = find(&window, Role::Button, "verbunden");
        let rights = find(&window, Role::Label, "Rechte");
        let light = find(&window, Role::Button, LIGHT);
        let stretch = pos2(
            f32::midpoint(palette.max.x, link.min.x - 30.0),
            palette.center().y,
        );
        let gap = pos2(light.min.x - look::GAP / 2.0, light.center().y);
        for (what, from) in [
            ("the brand", brand.center()),
            ("the emblem", emblem(brand).center()),
            ("the free stretch", stretch),
            ("a gap of the group", gap),
        ] {
            assert!(moves(&mut window, from), "{what}");
        }
        for (what, from) in [
            ("the palette's field", palette.center()),
            ("verbunden", link.center()),
            ("the rights", rights.center()),
            ("the light", light.center()),
            ("a theme", find(&window, Role::RadioButton, "Hell").center()),
            (
                "a window button",
                find(&window, Role::Button, "Minimieren").center(),
            ),
        ] {
            assert!(!moves(&mut window, from), "{what}");
        }
        // The list under the light stands over the bar, and a drag from it
        // does not move the window.
        window.press(Role::Button, LIGHT);
        let none = find(&window, Role::Label, window.state.speech.alarms_none());
        assert!(!moves(&mut window, none.center()));
    }

    // the alarm list under the light (ADR-0105)

    /// "says there is no alarm where the service holds none".
    #[test]
    fn says_there_is_no_alarm_where_the_service_holds_none() {
        let mut window = Window::open(Address::PLAIN);
        let alarms = window
            .model
            .status
            .as_ref()
            .map(|status| status.alarms.len());
        assert_eq!(alarms, Some(0));
        let listed = listed(&mut window);
        assert!(
            listed.contains(window.state.speech.alarms_none()),
            "{listed}"
        );
    }

    /// "says of the emergency which fans are at 100 %": the light says the
    /// emergency in red, and its entry is worded as ADR-0105 decided it.
    #[test]
    fn says_of_the_emergency_which_fans_are_at_100_per_cent() {
        let mut window = on(Scenario::Emergency);
        let speech = window.state.speech;
        assert_eq!(light_word(&window), speech.state_emergency());
        assert_eq!(tone(&window), Tone::Bad);
        let listed = listed(&mut window);
        assert!(
            listed.contains(&speech.alarm_title("emergency", None)),
            "{listed}"
        );
        assert!(listed.contains(speech.emergency_action()), "{listed}");
        assert!(!listed.contains("regelt das BIOS"), "{listed}");
    }

    /// ADR-0245: a press on the emergency's notification opens the
    /// header's list of alarms while an alarm is open - over the page the
    /// window is on, which stays, the list's first button holding the
    /// keyboard as when the light is pressed -, and a second hearing of the
    /// same press leaves it open.
    #[test]
    fn a_pressed_notification_opens_the_alarm_list_while_an_alarm_is_open() {
        use crate::notify::Press;
        use crate::shell::route::Page;

        let mut window = Opening::default()
            .address(Address {
                scenario: Scenario::Emergency,
                ..Address::PLAIN
            })
            .page("hardware/cpu")
            .open();
        assert!(!window.state.messages.open);
        window
            .state
            .notification_pressed(Press::Alarms, &window.model);
        window.run(2);
        let name = window.state.speech.messages();
        assert!(window.state.messages.open, "the list stands");
        let listed: Vec<String> = window
            .under(Role::Dialog, name)
            .into_iter()
            .map(|widget| widget.name)
            .collect();
        let listed = listed.join(" ");
        assert!(
            listed.contains(&window.state.speech.alarm_title("emergency", None)),
            "{listed}"
        );
        assert_eq!(window.state.route.page(), Page::Processor, "the page stays");
        assert_eq!(
            window.find(Role::Button, LIGHT).expanded,
            Some(true),
            "the light says its list is open"
        );
        assert!(
            window
                .focused()
                .is_some_and(|focused| window.under(Role::Dialog, name).contains(&focused)),
            "the keyboard is in the list: {:?}",
            window.focused()
        );

        // Heard twice, as an installed HardwareCockpit may hear one press on
        // screen: the list stays open, and stays closed once closed.
        window
            .state
            .notification_pressed(Press::Alarms, &window.model);
        window.run(2);
        assert!(window.state.messages.open);
        window.key(Key::Escape);
        window.run(2);
        assert!(!window.state.messages.open, "Escape closes it");
        window.run(2);
        assert!(!window.state.messages.open, "and nothing opens it again");
    }

    /// ADR-0245: a window opened anew by the press - which begins with
    /// its start screen, and forgets the list it had - comes up with the
    /// list open.
    #[test]
    fn a_window_opened_by_a_press_comes_up_with_the_alarm_list_open() {
        use crate::notify::Press;

        let mut window = on(Scenario::Emergency);
        window
            .state
            .notification_pressed(Press::Alarms, &window.model);
        // As the event loop opens it round the press (`App::open`).
        window.state.reopen();
        assert!(window.state.start.is_some(), "the start screen stands");
        let gone = window.time() + 4.0;
        window.run_to(gone);
        assert!(window.state.start.is_none(), "the start screen has gone");
        assert!(window.state.messages.open, "the list stands");
        assert!(
            window
                .find(Role::Dialog, window.state.speech.messages())
                .rect
                .is_positive(),
            "and is drawn"
        );
    }

    /// ADR-0245 and ADR-0106: once no alarm is open, a press about the
    /// alarms leads to the Events page; the lost service's press leads there
    /// whatever is open. The list stays shut.
    #[test]
    fn a_pressed_notification_leads_to_the_events_page_once_no_alarm_is_open() {
        use crate::notify::Press;
        use crate::shell::route::Page;

        let mut quiet = Window::open(Address::PLAIN);
        assert!(
            crate::alarms::listed(&quiet.model, quiet.state.messages.acknowledged()).is_empty(),
            "nothing open in the plain machine"
        );
        quiet
            .state
            .notification_pressed(Press::Alarms, &quiet.model);
        quiet.run(2);
        assert_eq!(quiet.state.route.page(), Page::Events);
        assert!(!quiet.state.messages.open);

        let mut alarmed = on(Scenario::Emergency);
        alarmed
            .state
            .notification_pressed(Press::Events, &alarmed.model);
        alarmed.run(2);
        assert_eq!(alarmed.state.route.page(), Page::Events);
        assert!(!alarmed.state.messages.open, "the lost service's press");
    }

    /// "neither lights nor lists anything for a rule that holds with
    /// nothing to move" (ADR-0139).
    #[test]
    fn neither_lights_nor_lists_anything_for_a_rule_with_nothing_to_move() {
        let mut window = Window::open(Address::PLAIN);
        if let Some(status) = window.model.status.as_mut() {
            status.regulating = false;
            status.holding = Some("nothing_assigned".to_owned());
            status.emergency = false;
            "active".clone_into(&mut status.emergency_state);
            status.emergency_controls = Some(0);
            status.alarms.clear();
        }
        window.run(2);
        let speech = window.state.speech;
        assert_ne!(light_word(&window), speech.state_emergency());
        assert_ne!(tone(&window), Tone::Bad);
        let listed = listed(&mut window);
        assert!(listed.contains(speech.alarms_none()), "{listed}");
        assert!(!listed.contains("Notfall"), "{listed}");
    }

    // the warnings under the alarms

    /// "carry the reason the overview gives, from the same words": a code
    /// with a reason has it under its sentence, one without has none.
    #[test]
    fn the_warnings_carry_the_reason_the_overview_gives() {
        let mut window = Window::open(Address::PLAIN);
        if let Some(info) = window.model.info.as_mut() {
            info.warnings = vec!["unguarded".to_owned(), "something_new".to_owned()];
        }
        window.run(2);
        let speech = window.state.speech;
        let why = speech
            .warning_why("unguarded")
            .unwrap_or_else(|| panic!("a reason"));
        assert_eq!(speech.warning_why("something_new"), None);
        let listed = listed(&mut window);
        assert!(listed.contains(&speech.warning("unguarded")), "{listed}");
        assert_eq!(listed.matches(why).count(), 1, "{listed}");
        assert!(
            listed.contains(&speech.warning("something_new")),
            "{listed}"
        );
    }

    /// "carry the button that installs the driver beside the driver's
    /// warning, with its versions" (ADR-0013, F-046): one button, in the
    /// driver's row and above the next warning.
    #[test]
    fn the_driver_s_warning_carries_the_button_that_installs_it() {
        let mut window = Window::open(Address {
            driver: DriverWord::Outdated,
            ..Address::PLAIN
        });
        // A second warning after the driver's.
        if let Some(info) = window.model.info.as_mut() {
            info.warnings.push("unguarded".to_owned());
        }
        window.run(2);
        let speech = window.state.speech;
        let (driver, warnings) = window.model.info.as_ref().map_or_else(
            || panic!("a description"),
            |info| (info.driver.clone(), info.warnings.clone()),
        );
        let versions = speech.driver_versions(
            driver.installed.as_deref().unwrap_or_default(),
            driver.minimum.as_deref().unwrap_or_default(),
        );
        assert_eq!(
            warnings.first().map(String::as_str),
            Some("driver_outdated")
        );
        assert!(warnings.len() > 1, "{warnings:?}");
        let listed = listed(&mut window);
        assert!(
            listed.contains(&speech.warning("driver_outdated")),
            "{listed}"
        );
        assert!(listed.contains(&versions), "{listed}");
        // In the list, and not the overview's beside its own warning.
        let sheet = window.under(Role::Dialog, speech.messages());
        let renew: Vec<&Widget> = sheet
            .iter()
            .filter(|widget| widget.role == Role::Button && widget.name == speech.driver_renew())
            .collect();
        assert_eq!(renew.len(), 1, "{renew:#?}");
        let second = speech.warning(&warnings[1]);
        let next = sheet
            .iter()
            .find(|widget| {
                widget.role == Role::Label
                    && !widget.name.is_empty()
                    && second.starts_with(&widget.name)
            })
            .unwrap_or_else(|| panic!("the second warning"));
        assert!(renew[0].rect.max.y <= next.rect.min.y, "{renew:?} {next:?}");
    }

    // the window's three buttons

    /// "are three, named as Windows names its own, in its order", one group
    /// named "Fenster".
    #[test]
    fn are_three_named_as_windows_names_its_own_in_its_order() {
        let window = Window::open(Address::PLAIN);
        assert_eq!(names(&window_buttons(&window)), BUTTONS);
        let speech = window.state.speech;
        assert_eq!(
            [
                speech.window_minimise(),
                speech.window_maximise(),
                speech.window_restore(),
                speech.window_close()
            ],
            ["Minimieren", "Maximieren", "Verkleinern", "Schließen"]
        );
        assert_eq!(speech.window_buttons(), "Fenster");
    }

    /// "carry the name for the pointer as well, on the glyph": each one's
    /// name painted under a pointer that rests on it; each a glyph of its
    /// own.
    #[test]
    fn carry_the_name_for_the_pointer_as_well() {
        let mut window = Window::open(Address::PLAIN);
        for name in BUTTONS {
            let button = window.find(Role::Button, name).rect;
            assert!(
                rested_on(&mut window, button)
                    .iter()
                    .any(|text| text == name),
                "{name}"
            );
        }
        let glyphs = [Icon::Minimise, Icon::Maximise, Icon::Restore, Icon::Close];
        for (index, glyph) in glyphs.iter().enumerate() {
            assert!(!glyphs[index + 1..].contains(glyph));
        }
    }

    /// "are buttons in the document's order, none of them kept from the
    /// keyboard".
    #[test]
    fn are_buttons_in_the_document_s_order_none_kept_from_the_keyboard() {
        let mut window = Window::open(Address::PLAIN);
        assert!(
            window_buttons(&window)
                .iter()
                .all(|button| !button.disabled)
        );
        tab_to(&mut window, "Minimieren");
        window.key(Key::Tab);
        assert_eq!(at(&window).as_deref(), Some("Maximieren"));
        window.key(Key::Tab);
        assert_eq!(at(&window).as_deref(), Some("Schließen"));
    }

    /// A press on one of them, and what the window asked of Windows for it.
    fn pressed(window: &mut Window, name: &str) -> Vec<ViewportCommand> {
        let _ = window.take_commands();
        window.press(Role::Button, name);
        window
            .take_commands()
            .into_iter()
            .filter(|command| !matches!(command, ViewportCommand::Title(_)))
            .collect()
    }

    /// "minimise the window with one command".
    #[test]
    fn minimise_the_window_with_one_command() {
        let mut window = Window::open(Address::PLAIN);
        assert_eq!(
            pressed(&mut window, "Minimieren"),
            [ViewportCommand::Minimized(true)]
        );
    }

    /// "maximise the window with one command": egui has no command that
    /// turns the state round, so the press asks for the other of the two
    /// the window stands in.
    #[test]
    fn maximise_the_window_with_one_command() {
        let mut window = Window::open(Address::PLAIN);
        assert_eq!(
            pressed(&mut window, "Maximieren"),
            [ViewportCommand::Maximized(true)]
        );
        window.maximise(true);
        assert_eq!(
            pressed(&mut window, "Verkleinern"),
            [ViewportCommand::Maximized(false)]
        );
    }

    /// "ask for the window to be closed, and do not destroy it": a close
    /// request, which goes through where nothing is unsaved.
    #[test]
    fn ask_for_the_window_to_be_closed_and_do_not_destroy_it() {
        let mut window = Window::open(Address::PLAIN);
        let _ = window.take_closes();
        assert_eq!(pressed(&mut window, "Schließen"), [ViewportCommand::Close]);
        assert_eq!(window.take_closes(), [true]);
    }

    /// "is asked of the window at the start", "follows the window when its
    /// size changes, both ways" and "follows a press of the button itself,
    /// once the window reports its new size": the middle button named and
    /// drawn by what Windows says of the window, read every frame - a window
    /// opened maximised says so before anything is pressed, and a press
    /// renames nothing until Windows reports the window maximised.
    #[test]
    fn the_middle_button_follows_the_window_both_ways() {
        let mut window = Window::open(Address::PLAIN);
        window.maximise(true);
        assert_eq!(
            names(&window_buttons(&window)),
            ["Minimieren", "Verkleinern", "Schließen"]
        );
        window.maximise(false);
        assert_eq!(names(&window_buttons(&window)), BUTTONS);
        let _ = pressed(&mut window, "Maximieren");
        assert_eq!(names(&window_buttons(&window))[1], "Maximieren");
        window.maximise(true);
        assert_eq!(names(&window_buttons(&window))[1], "Verkleinern");
        let restore = window.find(Role::Button, "Verkleinern").rect;
        assert!(
            rested_on(&mut window, restore)
                .iter()
                .any(|text| text == "Verkleinern")
        );
    }

    /// The window on the curves page, read, with a draft that differs from
    /// what is stored: its first curve renamed.
    fn with_a_draft(window: &mut Window) {
        window.press(Role::Link, "Profile & Kurven");
        window.answer_from_mock();
        let now = window.state.now;
        let curve = window
            .state
            .curve_editor
            .curves
            .draft()
            .and_then(|draft| draft.curves.first().map(|curve| curve.id().to_owned()))
            .unwrap_or_else(|| panic!("a curve"));
        window
            .state
            .curve_editor
            .curves
            .rename(&curve, "Ganz leise", now);
        window.run(2);
        assert!(window.state.curve_editor.curves.dirty());
    }

    /// "reaches the question: the press is a close request, and the window
    /// holds it back": over an unsaved curve draft the close is held, and
    /// the question names the curve.
    #[test]
    fn the_close_reaches_the_question_and_the_window_holds_it_back() {
        let mut window = Window::open(Address::PLAIN);
        with_a_draft(&mut window);
        let _ = window.take_closes();
        assert_eq!(pressed(&mut window, "Schließen"), [ViewportCommand::Close]);
        assert_eq!(window.take_closes(), [false]);
        assert!(window.state.closing.asking);
        assert_eq!(window.state.closing.names, ["Ganz leise"]);
    }

    /// "lets the window go at once where nothing is unsaved, by the request
    /// and not by itself": one close request, let go, and no question.
    #[test]
    fn the_close_lets_the_window_go_where_nothing_is_unsaved() {
        let mut window = Window::open(Address::PLAIN);
        window.press(Role::Link, "Profile & Kurven");
        window.answer_from_mock();
        assert!(window.state.curve_editor.curves.draft().is_some());
        assert!(!window.state.curve_editor.curves.dirty());
        let _ = window.take_closes();
        assert_eq!(pressed(&mut window, "Schließen"), [ViewportCommand::Close]);
        assert_eq!(window.take_closes(), [true]);
        assert!(!window.state.closing.asking);
    }
}

/// The header as the window's title bar (ADR-0127) on the window against
/// the made-up service (`testing.rs`): what a press on it asks Windows for,
/// read off the viewport's commands, and where the keyboard walks it. The
/// first three cases run at 1240 by 760, at 760 by 520 and at the least
/// size, 640 by 520 (`LEAST_SIZE` in `app.rs`); the window is opened at the
/// first and made smaller afterwards.
///
/// A drag from a point either sends `StartDrag` or does not (`moves`). The
/// boxes of the three buttons, the heights of the bar and the widths it is
/// held to at other sizes are the pictures'.
#[cfg(test)]
#[cfg(feature = "mock")]
mod as_the_title_bar {
    use egui::accesskit::Role;
    use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, ViewportCommand, pos2, vec2};

    use crate::look;
    use crate::mock::address::{Address, Scenario};
    use crate::testing::{Opening, Widget, Window};

    const BUTTONS: [&str; 3] = ["Minimieren", "Maximieren", "Schließen"];
    const PALETTE: &str = "Suchen oder Befehl …";

    /// The sizes the bar is held to: as the window opens, its least until
    /// 2026-11-14, and its least since.
    const SIZES: [(f32, f32); 3] = [(1240.0, 760.0), (760.0, 520.0), crate::app::LEAST_SIZE];

    /// The window opened as it opens and made this size.
    fn at(size: (f32, f32)) -> Window {
        let mut window = Window::open(Address::PLAIN);
        window.resize(size.0, size.1);
        window
    }

    fn banner(window: &Window) -> Rect {
        window.find(Role::Banner, "").rect
    }

    /// The group of the window's three buttons.
    fn buttons(window: &Window) -> Rect {
        window.find(Role::Group, "Fenster").rect
    }

    /// Whether a drag from this point asks Windows to move the window: the
    /// pointer pressed there, moved 30 points on and let go of, a frame
    /// each - fewer than `Window::drag` takes, for the many points asked.
    fn moves(window: &mut Window, from: Pos2) -> bool {
        let button = |pressed: bool, at: Pos2| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let to = from + vec2(30.0, 0.0);
        let _ = window.take_commands();
        window.frame(vec![Event::PointerMoved(from), button(true, from)]);
        window.frame(vec![Event::PointerMoved(to)]);
        window.frame(vec![button(false, to), Event::PointerGone]);
        window
            .take_commands()
            .iter()
            .any(|command| matches!(command, ViewportCommand::StartDrag))
    }

    /// The longest stretch of the bar's first row, across its middle, on
    /// which nothing the bar holds stands: from the window's left edge to
    /// the window's buttons, between what a screen reader is told of there.
    /// Its left end and its width.
    fn free_stretch(window: &Window) -> (f32, f32) {
        let buttons = buttons(window);
        let y = buttons.center().y;
        let mut taken: Vec<Rect> = window
            .under(Role::Banner, "")
            .into_iter()
            .map(|widget| widget.rect)
            .filter(|rect| rect.min.y <= y && rect.max.y >= y && rect.max.x <= buttons.min.x)
            .collect();
        taken.sort_by(|a, b| a.min.x.total_cmp(&b.min.x));
        let (mut best, mut from) = ((0.0, 0.0), 0.0_f32);
        for rect in taken.iter().chain(std::iter::once(&buttons)) {
            if rect.min.x - from > best.1 {
                best = (from, rect.min.x - from);
            }
            from = from.max(rect.max.x);
        }
        best
    }

    /// The name of what has the keyboard.
    fn at_keyboard(window: &Window) -> Option<String> {
        window.focused().map(|widget| widget.name)
    }

    /// "a stretch of at least 120 px in the first row is left to take the
    /// window by", at both sizes: 120 points at least, in the row of the
    /// three and ending before them, and a press anywhere along it moves
    /// the window - nothing lies over it.
    #[test]
    fn a_stretch_of_120_px_in_the_first_row_takes_the_window() {
        for size in SIZES {
            let mut window = at(size);
            let buttons = buttons(&window);
            let (from, width) = free_stretch(&window);
            assert!(width >= 120.0, "{size:?}: {from} + {width}");
            assert!(from + width <= buttons.min.x, "{size:?}");
            for share in [0.02, 0.25, 0.5, 0.75, 0.98] {
                let x = from + width * share;
                assert!(
                    moves(&mut window, pos2(x, buttons.center().y)),
                    "{size:?}: at {x}"
                );
            }
        }
    }

    /// A press of the pointer's right button at a point, a frame each.
    fn right_click(window: &mut Window, at: Pos2) {
        let button = |pressed: bool| Event::PointerButton {
            pos: at,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        window.frame(vec![Event::PointerMoved(at)]);
        window.frame(vec![button(true)]);
        window.frame(vec![button(false)]);
        window.frame(vec![Event::PointerGone]);
    }

    /// "a right click on the bar where nothing else takes it, and
    /// Alt+Space, open Windows' window menu", at every size: a right click on
    /// the free stretch and on the brand asks for it where it was made, one
    /// on the palette's field, the light or a window button asks nothing;
    /// Alt+Space asks for it at the window's left edge under the first row,
    /// inside the bar; the space alone, and Alt with another key, ask
    /// nothing.
    #[test]
    fn a_right_click_on_the_bar_and_alt_space_open_the_window_menu() {
        for size in SIZES {
            let mut window = at(size);
            let _ = window.state.take_window_menu();
            let three = buttons(&window);
            let (from, width) = free_stretch(&window);
            let brand = window.find(Role::Label, "HardwareCockpit").rect;
            for (what, point) in [
                (
                    "the free stretch",
                    pos2(from + width / 2.0, three.center().y),
                ),
                ("the brand", brand.center()),
            ] {
                right_click(&mut window, point);
                assert_eq!(
                    window.state.take_window_menu(),
                    Some(point),
                    "{size:?}: {what}"
                );
            }
            let light = window.find(Role::Button, "Meldungen anzeigen").rect;
            for (what, point) in [
                ("the palette's field", field(&window).center()),
                ("the light", light.center()),
                ("close", three.right_center() - vec2(10.0, 0.0)),
            ] {
                right_click(&mut window, point);
                assert_eq!(window.state.take_window_menu(), None, "{size:?}: {what}");
            }
            window.key_with(Modifiers::ALT, Key::Space);
            let at = window
                .state
                .take_window_menu()
                .unwrap_or_else(|| panic!("{size:?}: Alt+Space"));
            assert!(at.x.abs() < 0.01, "{size:?}: {at:?}");
            assert!(
                at.y >= three.max.y - 0.01 && at.y <= banner(&window).max.y,
                "{size:?}: {at:?} under {three:?}"
            );
            window.key(Key::Space);
            window.key_with(Modifiers::ALT, Key::Enter);
            assert_eq!(window.state.take_window_menu(), None, "{size:?}");
        }
    }

    /// Alt+Space with the keyboard in a field - the palette's - opens the
    /// window menu and types nothing: the space egui-winit reports beside
    /// the key goes with it. A space typed afterwards is the field's.
    #[test]
    fn alt_space_types_no_space_where_a_field_has_the_keyboard() {
        let mut window = at(SIZES[0]);
        window.ctrl(Key::K);
        window.run(2);
        assert!(window.state.command_palette.open, "the palette is open");
        let space = |modifiers: Modifiers, pressed: bool| Event::Key {
            key: Key::Space,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        window.frame(vec![
            Event::ModifiersChanged(Modifiers::ALT),
            space(Modifiers::ALT, true),
            Event::Text(" ".to_owned()),
        ]);
        window.frame(vec![
            space(Modifiers::ALT, false),
            Event::ModifiersChanged(Modifiers::NONE),
        ]);
        assert!(window.state.take_window_menu().is_some());
        assert_eq!(window.state.command_palette.query, "");
        window.type_text("a");
        assert_eq!(window.state.command_palette.query, "a");
    }

    /// "no control of the bar moves the window, and what is marked for it
    /// does", at both sizes: a drag from any control in the bar - eight at
    /// least - sends nothing, nor one from the words that are no control,
    /// the rights; one from the brand, the emblem before it, the free
    /// stretch and a gap of the group does. No region takes a subtree: a
    /// control laid over the bar takes the press for itself.
    #[test]
    fn no_control_of_the_bar_moves_the_window_and_the_bar_does() {
        let controls = [
            Role::Button,
            Role::Link,
            Role::RadioButton,
            Role::CheckBox,
            Role::ComboBox,
            Role::TextInput,
        ];
        for size in SIZES {
            let mut window = at(size);
            let bar = banner(&window);
            let pressable: Vec<Widget> = window
                .under(Role::Banner, "")
                .into_iter()
                .filter(|widget| controls.contains(&widget.role))
                .collect();
            assert!(pressable.len() >= 8, "{size:?}: {pressable:#?}");
            for control in &pressable {
                assert!(
                    !moves(&mut window, control.rect.center()),
                    "{size:?}: {control:?}"
                );
            }
            let rights = window.find(Role::Label, "Rechte").rect;
            assert!(!moves(&mut window, rights.center()), "{size:?}: the rights");
            let brand = window.find(Role::Label, "HardwareCockpit").rect;
            let emblem = pos2(brand.min.x - look::GAP - 8.0, brand.center().y);
            let (from, width) = free_stretch(&window);
            let light = window.find(Role::Button, "Meldungen anzeigen").rect;
            let gap = pos2(light.min.x - look::GAP / 2.0, light.center().y);
            for (what, from) in [
                ("the brand", brand.center()),
                ("the emblem", emblem),
                (
                    "the free stretch",
                    pos2(from + width / 2.0, brand.center().y),
                ),
                ("a gap of the group", gap),
            ] {
                assert!(bar.contains(from), "{size:?}: {what}");
                assert!(moves(&mut window, from), "{size:?}: {what}");
            }
        }
    }

    /// "Tab goes through the bar and ends on minimise, maximise, close", at
    /// both sizes: the skip link first, then six stops in the bar at least,
    /// the palette's field before the last three, which are the window's
    /// three in their order; the next stop is out of the bar, and Shift+Tab
    /// from it is on "Schließen" again. (The ring inside the button is the
    /// pictures'.)
    #[test]
    fn tab_goes_through_the_bar_and_ends_on_the_window_s_three() {
        for size in SIZES {
            let mut window = at(size);
            let bar = banner(&window);
            window.key(Key::Tab);
            assert_eq!(
                at_keyboard(&window).as_deref(),
                Some("Zum Inhalt"),
                "{size:?}"
            );
            let mut stops = Vec::new();
            for _ in 0..20 {
                window.key(Key::Tab);
                let on = window
                    .focused()
                    .unwrap_or_else(|| panic!("{size:?}: the keyboard is somewhere"));
                if !bar.contains_rect(on.rect) {
                    break;
                }
                stops.push(on.name);
            }
            assert!(stops.len() >= 6, "{size:?}: {stops:?}");
            assert!(
                stops[..stops.len() - 3].iter().any(|stop| stop == PALETTE),
                "{size:?}: {stops:?}"
            );
            assert_eq!(stops[stops.len() - 3..], BUTTONS, "{size:?}");
            window.key_with(Modifiers::SHIFT, Key::Tab);
            assert_eq!(
                at_keyboard(&window).as_deref(),
                Some("Schließen"),
                "{size:?}"
            );
        }
    }

    /// "the list of alarms, open in the bar, moves nothing": in `limited`,
    /// a drag from anything the open list holds, and from two of its
    /// corners and its middle, sends nothing.
    #[test]
    fn the_list_of_alarms_open_in_the_bar_moves_nothing() {
        let mut window = Window::open(Address {
            scenario: Scenario::Limited,
            ..Address::PLAIN
        });
        window.press(Role::Button, "Meldungen anzeigen");
        let name = window.state.speech.messages();
        let sheet = window.find(Role::Dialog, name).rect;
        let inside = window.under(Role::Dialog, name);
        assert!(inside.len() > 3, "{inside:#?}");
        let mut points: Vec<(String, Pos2)> = inside
            .into_iter()
            .map(|widget| (widget.name, widget.rect.center()))
            .collect();
        let inner = sheet.shrink(6.0);
        points.extend(
            [inner.left_top(), inner.center(), inner.right_bottom()]
                .map(|at| ("the sheet".to_owned(), at)),
        );
        for (what, from) in points {
            assert!(window.state.messages.open, "the list stands for {what}");
            assert!(!moves(&mut window, from), "{what} at {from:?}");
        }
    }

    /// "the middle button says what a press would do, and changes with the
    /// window": "Maximieren"; a press asks for the window maximised, and
    /// once Windows says it is (as the mock answers) the button
    /// that was pressed is "Verkleinern", with the keyboard still on it; a
    /// second press asks for it restored, and it is "Maximieren" again. (The
    /// glyph's change is held by `are_three_named_as_windows_names_its_own…`
    /// and the pointer's name by `the_middle_button_follows_the_window…`.)
    #[test]
    fn the_middle_button_says_what_a_press_would_do() {
        let mut window = Window::open(Address::PLAIN);
        let middle = |window: &Window| {
            window
                .under(Role::Group, "Fenster")
                .into_iter()
                .filter(|widget| widget.role == Role::Button)
                .nth(1)
                .unwrap_or_else(|| panic!("the middle button"))
        };
        assert_eq!(middle(&window).name, "Maximieren");
        let _ = window.take_commands();
        window.press(Role::Button, "Maximieren");
        assert!(
            window
                .take_commands()
                .contains(&ViewportCommand::Maximized(true))
        );
        window.maximise(true);
        let pressed = middle(&window);
        assert_eq!(pressed.name, "Verkleinern");
        assert!(pressed.focused, "{:?}", window.focused());
        window.press(Role::Button, "Verkleinern");
        assert!(
            window
                .take_commands()
                .contains(&ViewportCommand::Maximized(false))
        );
        window.maximise(false);
        assert_eq!(middle(&window).name, "Maximieren");
    }

    /// "the close button's fill carries its cross", in the light and the
    /// dark theme: under the pointer the close button is painted in the
    /// alarm's colour with its cross in the panel's, at 4.5:1 at least;
    /// minimise under the pointer has the quiet ground of the other two.
    #[test]
    fn the_close_button_s_fill_carries_its_cross() {
        for dark in [false, true] {
            let mut window = Opening {
                dark,
                ..Opening::default()
            }
            .open();
            let palette = window.state.palette();
            let close = window.find(Role::Button, "Schließen").rect;
            window.hover(close.center());
            window.run(1);
            let painted = window.colours_in(close.shrink(1.0));
            assert!(
                painted.contains(&palette.bad) && painted.contains(&palette.bg_panel),
                "dark {dark}: {painted:?}"
            );
            let ratio = look::contrast::contrast(palette.bad, palette.bg_panel);
            assert!(ratio >= 4.5, "dark {dark}: {ratio}");
            let minimise = window.find(Role::Button, "Minimieren").rect;
            window.hover(minimise.center());
            window.run(1);
            let quiet = window.colours_in(minimise.shrink(1.0));
            assert!(
                quiet.contains(&palette.bg_row_hot) && !quiet.contains(&palette.bad),
                "dark {dark}: {quiet:?}"
            );
        }
    }

    // The bar's boxes: the probes that measure and press nothing.

    /// The width of one title bar button of Windows 11 at 100 % (`BUTTON`).
    const BUTTON: f32 = 46.0;

    /// How far two edges may be apart and still be one edge.
    const SAME: f32 = 0.5;

    /// A length to the hundredth of a point, as the bar's heights are
    /// written down.
    fn hundredths(length: f32) -> f32 {
        (length * 100.0).round() / 100.0
    }

    /// The window's three buttons, in their order.
    fn three(window: &Window) -> Vec<Rect> {
        window
            .under(Role::Group, "Fenster")
            .into_iter()
            .filter(|widget| widget.role == Role::Button)
            .map(|widget| widget.rect)
            .collect()
    }

    /// The palette's field.
    fn field(window: &Window) -> Rect {
        window.find(Role::Button, PALETTE).rect
    }

    /// The group of the bar's other parts: from the word of the
    /// connection to the outer edge of the theme switch's track, the
    /// smallest ground painted round its three choices.
    fn rest(window: &Window) -> Rect {
        let first = window.find(Role::Button, "verbunden").rect;
        let theme = window.find(Role::RadioGroup, "Thema").rect;
        let track = window
            .drawn()
            .into_iter()
            .filter(|drawn| drawn.fill.is_some_and(|fill| fill.a() > 0))
            .map(|drawn| drawn.rect)
            .filter(|rect| rect.expand(0.5).contains_rect(theme))
            .min_by(|a, b| a.area().total_cmp(&b.area()))
            .unwrap_or(theme);
        first.union(track)
    }

    /// What the window paints or tells of past its right edge, the frame
    /// and the page, each with where it ends.
    fn past_the_edge(window: &Window) -> Vec<String> {
        let edge = window.size().x + SAME;
        let painted = window
            .drawn()
            .into_iter()
            .filter(|drawn| drawn.rect.is_positive() && drawn.rect.max.x > edge)
            .map(|drawn| format!("{:?} to {}", drawn.text, drawn.rect.max.x));
        let told = window
            .widgets()
            .into_iter()
            .filter(|widget| widget.rect.is_positive() && widget.rect.max.x > edge)
            .map(|widget| {
                format!(
                    "{:?} {:?} to {}",
                    widget.role, widget.name, widget.rect.max.x
                )
            });
        painted.chain(told).collect()
    }

    /// "the three buttons stand in the window's corner, 46 px wide and as
    /// high as the first row", at both sizes: in Windows' order, each 46
    /// wide from the window's top, side by side to the window's right
    /// edge, as high as one another and reaching under the palette's
    /// field, which stands in their middle; and nothing of the bar lies
    /// over them.
    #[test]
    fn the_three_buttons_stand_in_the_window_s_corner() {
        for size in SIZES {
            let window = at(size);
            let names: Vec<String> = window
                .under(Role::Group, "Fenster")
                .into_iter()
                .filter(|widget| widget.role == Role::Button)
                .map(|widget| widget.name)
                .collect();
            assert_eq!(names, BUTTONS, "{size:?}");
            let [minimise, maximise, close] = three(&window)[..] else {
                panic!("{size:?}: three buttons");
            };
            for one in [minimise, maximise, close] {
                assert!((one.width() - BUTTON).abs() < 0.01, "{size:?}: {one:?}");
                assert!(one.min.y.abs() < 0.01, "{size:?}: {one:?}");
                assert!((one.height() - minimise.height()).abs() < 0.01, "{size:?}");
            }
            assert!((maximise.min.x - minimise.max.x).abs() < 0.01, "{size:?}");
            assert!((close.min.x - maximise.max.x).abs() < 0.01, "{size:?}");
            assert!((close.max.x - size.0).abs() < 0.01, "{size:?}");
            let field = field(&window);
            assert!(minimise.max.y >= field.max.y, "{size:?}: {field:?}");
            assert!(
                (field.center().y - minimise.height() / 2.0).abs() <= SAME,
                "{size:?}: {field:?} against {minimise:?}"
            );
            for one in [minimise, maximise, close] {
                let (sampled, covered) = window.cover_of(one);
                assert!(sampled > 0, "{size:?}");
                assert_eq!(covered, [], "{size:?}: {one:?}");
            }
        }
    }

    /// "the bar is as high as it was, and nothing scrolls sideways", at
    /// 760 by 520 - the 1240 by 760 of it is the regions test's
    /// (`pictures.rs`): from the window's top, as wide as the window, 91.14
    /// high to the hundredth.
    #[test]
    fn the_bar_is_as_high_as_it_was_at_the_least_size() {
        let window = at(SIZES[1]);
        let bar = banner(&window);
        assert!(bar.min.y.abs() < 0.01, "{bar:?}");
        assert!((bar.width() - 760.0).abs() < 0.01, "{bar:?}");
        assert!((hundredths(bar.height()) - 91.14).abs() < 0.001, "{bar:?}");
        assert_eq!(past_the_edge(&window), Vec::<String>::new());
    }

    /// The thresholds behind the two rows, as plain functions (the
    /// inventory of 2026-11-04): two rows below 1120 and one from there,
    /// 91.14 and 52.39 high to the hundredth.
    #[test]
    fn the_rows_and_heights_are_as_measured() {
        assert!(super::two_rows(1119.0));
        assert!(super::two_rows(1119.99));
        assert!(!super::two_rows(1120.0));
        assert!(!super::two_rows(1240.0));
        assert!((hundredths(super::height(false)) - 52.39).abs() < 0.001);
        assert!((hundredths(super::height(true)) - 91.14).abs() < 0.001);
    }

    /// "the bar folds to two rows below 1120 px, and stays one row from
    /// there on": one row of 52.39 down to 1120, the group left of the
    /// three and a stretch of 24 left to take the window by; two rows of
    /// 91.14 from 1119, the group under the three and 16 points from the
    /// window's right edge, the three in their corner; nothing past the
    /// edge at any of them.
    #[test]
    fn the_bar_folds_to_two_rows_below_1120() {
        let mut window = Window::open(Address::PLAIN);
        for width in [1240.0, 1180.0, 1179.0, 1120.0] {
            window.resize(width, 760.0);
            let bar = banner(&window);
            assert!(
                (hundredths(bar.height()) - 52.39).abs() < 0.001,
                "{width}: {bar:?}"
            );
            assert!(rest(&window).max.x <= buttons(&window).min.x, "{width}");
            assert_eq!(past_the_edge(&window), Vec::<String>::new(), "{width}");
            assert!(free_stretch(&window).1 >= 24.0, "{width}");
        }
        for width in [1119.0, 900.0, 760.0] {
            window.resize(width, 760.0);
            let bar = banner(&window);
            let three = buttons(&window);
            let rest = rest(&window);
            assert!(
                (hundredths(bar.height()) - 91.14).abs() < 0.001,
                "{width}: {bar:?}"
            );
            assert!(rest.min.y >= three.max.y, "{width}: {rest:?}");
            assert!(
                (rest.max.x - (width - 16.0)).abs() <= SAME,
                "{width}: {rest:?}"
            );
            assert!((three.max.x - width).abs() < 0.01, "{width}");
            assert!(three.min.y.abs() < 0.01, "{width}");
            assert_eq!(past_the_edge(&window), Vec::<String>::new(), "{width}");
        }
    }

    /// "the widest the bar's content gets still fits": the session of a
    /// window run as administrator (`--mock-rights=manage`, three rights)
    /// with every output handed to the BIOS while the rule holds
    /// (`throttling`, the light's longest word) - the made-up service has
    /// both. One row of 52.39 as the
    /// window opens with the three in their corner and a stretch of 24;
    /// one row down to 1120 with the field 168 wide at least; and at no
    /// width the bar wider than the window or the three out of their
    /// corner.
    #[test]
    fn the_widest_the_bar_s_content_gets_still_fits() {
        let mut window = Window::open(Address {
            scenario: Scenario::Throttling,
            rights: crate::mock::address::RightsWord::Manage,
            ..Address::PLAIN
        });
        assert!(
            window
                .try_find(Role::Label, "Lesen, Bedienen, Verwalten")
                .is_some(),
            "{:#?}",
            window.under(Role::Banner, "")
        );
        assert!(
            window
                .texts()
                .iter()
                .any(|text| text == "BIOS steuert alle Ausgänge"),
            "the light's longest word"
        );
        let bar = banner(&window);
        assert!((hundredths(bar.height()) - 52.39).abs() < 0.001, "{bar:?}");
        assert!((buttons(&window).max.x - 1240.0).abs() < 0.01);
        assert!(free_stretch(&window).1 >= 24.0);
        for width in [1180.0, 1179.0, 1120.0] {
            window.resize(width, 760.0);
            let bar = banner(&window);
            assert!(
                (hundredths(bar.height()) - 52.39).abs() < 0.001,
                "{width}: {bar:?}"
            );
            assert!(
                field(&window).width() >= 168.0,
                "{width}: {:?}",
                field(&window)
            );
        }
        for width in [1180.0, 1179.0, 1120.0, 1119.0, 760.0, 380.0] {
            window.resize(width, 760.0);
            let three = buttons(&window);
            assert!((three.max.x - width).abs() < 0.01, "{width}");
            assert!(three.min.y.abs() < 0.01, "{width}");
            assert_eq!(past_the_edge(&window), Vec::<String>::new(), "{width}");
            let rest = rest(&window);
            assert!(rest.max.x <= width, "{width}: {rest:?}");
            assert!(rest.min.x >= 0.0, "{width}: {rest:?}");
        }
    }

    /// The roles of what a press does something with.
    const CONTROLS: [Role; 6] = [
        Role::Button,
        Role::Link,
        Role::RadioButton,
        Role::CheckBox,
        Role::ComboBox,
        Role::TextInput,
    ];

    /// The bar's widgets on lines: those whose middles stand within two
    /// points of one another's, from the top, each line from the left.
    fn lines_of(widgets: &[Widget]) -> Vec<Vec<Rect>> {
        let mut rects: Vec<Rect> = widgets.iter().map(|widget| widget.rect).collect();
        rects.sort_by(|a, b| a.center().y.total_cmp(&b.center().y));
        let mut lines: Vec<Vec<Rect>> = Vec::new();
        for rect in rects {
            match lines.last_mut() {
                Some(line) if (line[0].center().y - rect.center().y).abs() <= 2.0 => {
                    line.push(rect);
                }
                _ => lines.push(vec![rect]),
            }
        }
        for line in &mut lines {
            line.sort_by(|a, b| a.min.x.total_cmp(&b.min.x));
        }
        lines
    }

    /// "in a narrow window the bar wraps into further lines, and every
    /// control stays inside the window and apart": at 380 px (760 at
    /// 200 %), at 320 (the least window at 200 %), at 240, at 152 (760 at
    /// 500 %) and at 138, as wide as the window's three - the least window
    /// at 500 % is 128, narrower than they are -, with the widest content
    /// and the plain one. Every control
    /// and every word of the bar inside the window and the bar, no two
    /// controls over one another, the three in their corner; the bar
    /// taller than its two rows by whole lines of the group where it wraps,
    /// and the page and the side bar beginning under it; a drag from the
    /// free part of every line moves the window, one from a control does
    /// not.
    #[test]
    fn in_a_narrow_window_the_bar_wraps_and_every_control_stays_inside() {
        let widest = Address {
            scenario: Scenario::Throttling,
            rights: crate::mock::address::RightsWord::Manage,
            ..Address::PLAIN
        };
        let step = super::track_height() + look::SPACE[0];
        for address in [widest, Address::PLAIN] {
            let mut window = Window::open(address);
            for width in [380.0, 320.0, 240.0, 152.0, 138.0] {
                window.resize(width, 760.0);
                let said = format!("{width}, {:?}", address.scenario);
                let bar = banner(&window);
                let inside = Rect::from_min_max(Pos2::ZERO, pos2(width, bar.max.y));
                let widgets: Vec<Widget> = window
                    .under(Role::Banner, "")
                    .into_iter()
                    .filter(|widget| !matches!(widget.role, Role::Group | Role::RadioGroup))
                    .collect();
                for widget in &widgets {
                    assert!(
                        inside.expand(SAME).contains_rect(widget.rect),
                        "{said}: {widget:?}"
                    );
                }
                let controls: Vec<&Widget> = widgets
                    .iter()
                    .filter(|widget| CONTROLS.contains(&widget.role))
                    .collect();
                assert!(controls.len() >= 8, "{said}: {controls:#?}");
                for (at, one) in controls.iter().enumerate() {
                    for other in &controls[at + 1..] {
                        let both = one.rect.intersect(other.rect);
                        assert!(
                            both.width() <= 0.0 || both.height() <= 0.0,
                            "{said}: {one:?} over {other:?}"
                        );
                    }
                }
                let three = buttons(&window);
                assert!((three.max.x - width).abs() < 0.01, "{said}");
                assert!(three.min.y.abs() < 0.01, "{said}");
                // Whole lines of the group over the two rows, the field's
                // line where it has one.
                let field_line = if field(&window).min.y >= three.max.y {
                    super::first_row_height()
                } else {
                    0.0
                };
                let more = (bar.height() - super::height(true) - field_line) / step;
                assert!((more - more.round()).abs() < 0.001, "{said}: {bar:?}");
                if width < 600.0 && address.rights == widest.rights {
                    assert!(more >= 1.0, "{said}: {bar:?}");
                }
                let main = window.find(Role::Main, "").rect;
                let side = window.find(Role::Navigation, "Hauptnavigation").rect;
                assert!((main.min.y - bar.max.y).abs() < 0.01, "{said}: {main:?}");
                assert!((side.min.y - bar.max.y).abs() < 0.01, "{said}: {side:?}");
                // The free part of every line, left of what it holds.
                for line in lines_of(&widgets) {
                    let free = line[0].min.x;
                    if free >= 8.0 {
                        let from = pos2(free / 2.0, line[0].center().y);
                        assert!(moves(&mut window, from), "{said}: left of {line:?}");
                    }
                }
                for control in &controls {
                    assert!(
                        !moves(&mut window, control.rect.center()),
                        "{said}: {control:?}"
                    );
                }
            }
        }
    }

    /// "at 1180 px the bar keeps one line and its height", with the widest
    /// content: 52.39 high to the hundredth, and every control of it on the
    /// line through the bar's middle.
    #[test]
    fn at_1180_the_bar_keeps_one_line_and_its_height() {
        let mut window = Window::open(Address {
            scenario: Scenario::Throttling,
            rights: crate::mock::address::RightsWord::Manage,
            ..Address::PLAIN
        });
        window.resize(1180.0, 760.0);
        let bar = banner(&window);
        assert!((hundredths(bar.height()) - 52.39).abs() < 0.001, "{bar:?}");
        let controls: Vec<Widget> = window
            .under(Role::Banner, "")
            .into_iter()
            .filter(|widget| CONTROLS.contains(&widget.role))
            .collect();
        assert!(controls.len() >= 8, "{controls:#?}");
        let middle = buttons(&window).center().y;
        for control in &controls {
            assert!(
                (control.rect.center().y - middle).abs() <= 1.0,
                "{control:?} against {middle}"
            );
        }
    }

    /// The field, the three and the stretch in a narrow window: the three
    /// in their corner, 138 wide, nothing of the frame or the page past the
    /// edge, the field ending before the three and 24 wide at least, and a
    /// stretch of 24 left.
    fn narrow_and_whole(window: &Window, width: f32) {
        let three = buttons(window);
        assert!((three.max.x - width).abs() < 0.01, "{width}");
        assert!(three.min.y.abs() < 0.01, "{width}");
        assert!((three.width() - 3.0 * BUTTON).abs() < 0.01, "{width}");
        assert_eq!(past_the_edge(window), Vec::<String>::new(), "{width}");
        let field = field(window);
        assert!(field.max.x <= three.min.x, "{width}: {field:?}");
        assert!(field.width() >= 24.0, "{width}: {field:?}");
        assert!(free_stretch(window).1 >= 24.0, "{width}");
    }

    /// "at 380 px, which is 760 at 200 %, the three keep their corner and
    /// nothing is pushed sideways": and nothing of the bar lies over them.
    #[test]
    fn at_380_the_three_keep_their_corner() {
        let window = at((380.0, 760.0));
        narrow_and_whole(&window, 380.0);
        for one in three(&window) {
            assert_eq!(window.cover_of(one).1, [], "{one:?}");
        }
    }

    /// "at 310 px, which is 1240 at 400 %, the name gives way and nothing
    /// is pushed sideways": at 411, the least it is drawn at, the brand
    /// whole on one line and the row inside the window; one point less and
    /// at 310 the brand gone, and the rest whole - of the page under the
    /// bar as well, whose charts' heads wrap in a column this narrow.
    #[test]
    fn at_310_the_name_gives_way() {
        let mut window = at((411.0, 760.0));
        let painted: Vec<_> = window
            .drawn()
            .into_iter()
            .filter(|drawn| drawn.text.as_deref() == Some("HardwareCockpit"))
            .collect();
        // Whole, on one line: one text of its own, not broken.
        assert_eq!(painted.len(), 1, "{painted:#?}");
        assert!(painted[0].rect.max.x <= 411.0, "{painted:#?}");
        assert_eq!(past_the_edge(&window), Vec::<String>::new());
        assert!((buttons(&window).max.x - 411.0).abs() < 0.01);
        for width in [410.0, 310.0] {
            window.resize(width, 760.0);
            assert!(
                window.try_find(Role::Label, "HardwareCockpit").is_none(),
                "{width}"
            );
            narrow_and_whole(&window, width);
        }
    }
}
