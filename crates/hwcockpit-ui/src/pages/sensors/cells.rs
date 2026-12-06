// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The cells of one sensor's row: the star, the name, the kind where the table
//! has a column for it, the value, the lowest and the highest of the hour, and
//! the eye (F-050; ADR-0194) - and the columns both tables lay them in.
//!
//! The flat table (`table.rs`) and the tree (`tree_grid.rs`) draw a sensor's
//! row alike; the row around the cells - its ground, its place, what the
//! keyboard does in it - is each table's own.
//!
//! - **The star** in a cell of its own in front of the name, outlined or
//!   filled, in the faint ink and the accent for a favourite; **the eye** at
//!   the far end, open, or struck through and in the full ink on a hidden
//!   sensor shown again. Each as wide as its column ([`MARK`]), and the
//!   glyph at `size::BODY` in its middle, 3 px above and below.
//! - **The name** is the control that picks the row, and it covers the row
//!   but the star's column: the pointer anywhere on the row
//!   underlines it. The words a search found are underlined in the accent
//!   and set in the weight of 600. In the tree in by as far as its group's
//!   name begins (`tree_grid.rs`). "ausgeblendet" beside a hidden one.
//! - **The value** right-aligned in the mono face, its unit after it at
//!   `size::SMALL` in the faint ink, and the tags to the left of the number
//!   (8 px apart, the first nearest the number): a stale value's
//!   "Stand" and the trust mark (ADR-0117, ADR-0043). The sentence behind a
//!   dash hangs off the dash.
//! - **The lowest and the highest of the hour** likewise, a dash where the
//!   hour holds nothing.
//!
//! Every cell stands on the row's baseline, and the row is as tall as its
//! tallest cell: a line of the mono face reaches a pixel further below its
//! baseline than one of Segoe UI Variable, so a row with a figure is 24.39 px
//! where the line box alone is 17.39 and the padding six (measured in the
//! mock on 2026-10-30).

use egui::{Color32, CursorIcon, Id, Rect, Sense, Stroke, Ui, pos2, vec2};
use hwcockpit_ipc::ValueQuality;

use super::list::{Column, Row, segments_of};
use crate::components::tip::Side;
use crate::components::trust_tag::TrustTag;
use crate::components::value_mark::ValueMark;
use crate::extremes::Extent;
use crate::look::{Palette, SPACE, size};
use crate::quality::{Mark, figure_why, last_of, mark_of, mark_text};
use crate::shell::access::{self, Told};
use crate::shell::focus::Ring;
use crate::shell::icons::{self, Icon};
use crate::shell::text::{Face, Text, baseline_in, line_height};
use crate::shell::{State, dotted, tip_line};
use crate::words::Words;

/// How wide the two columns of the marks are.
pub(crate) const MARK: f32 = 30.0;

/// How far in each level of the tree stands: the chevron's width.
pub(crate) const TREE_STEP: f32 = 18.0;

/// The table's type, which the held widths are counted in (`em`).
const EM: f32 = size::TEXT;

/// What a line of a face at a size reaches above and below its baseline
/// in a line box of its own (a line height of 1.45): the box that stands
/// with the others on the row's baseline.
pub(crate) fn reach(face: Face, size: f32) -> (f32, f32) {
    let line = line_height(size);
    let above = baseline_in(face, size, line);
    (above, line - above)
}

/// The left edges of a table's columns, and its right edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Columns {
    pub(crate) star: f32,
    pub(crate) name: f32,
    /// The kind's, in the flat groupings only.
    pub(crate) kind: Option<f32>,
    pub(crate) value: f32,
    pub(crate) low: f32,
    pub(crate) high: f32,
    pub(crate) eye: f32,
    pub(crate) right: f32,
}

impl Columns {
    /// The columns of a table from `left`, `width` wide: the marks' at
    /// either end, the columns after the name held at their width
    /// (`ROOM`), and the name taking what is left.
    pub(crate) fn of(left: f32, width: f32, kind: bool) -> Self {
        let held = |column: Column| column.room().unwrap_or_default() * EM;
        let right = left + width;
        let eye = right - MARK;
        let high = eye - held(Column::High);
        let low = high - held(Column::Low);
        let value = low - held(Column::Value);
        let kind = kind.then(|| value - held(Column::Kind));
        Self {
            star: left,
            name: left + MARK,
            kind,
            value,
            low,
            high,
            eye,
            right,
        }
    }

    /// The span of a column of the table.
    pub(crate) fn span(&self, column: Column) -> (f32, f32) {
        match column {
            Column::Name => (self.name, self.kind.unwrap_or(self.value)),
            Column::Kind => (self.kind.unwrap_or(self.value), self.value),
            Column::Value => (self.value, self.low),
            Column::Low => (self.low, self.high),
            Column::High => (self.high, self.eye),
        }
    }
}

/// What a row of a sensor is drawn from.
pub(crate) struct Given<'a> {
    pub(crate) values: &'a [Option<f64>],
    pub(crate) qualities: &'a std::collections::BTreeMap<usize, ValueQuality>,
    pub(crate) extents: &'a dyn Fn(usize) -> Option<Extent>,
    /// The moment of the page, by the window's clock, in milliseconds.
    pub(crate) now: u64,
    pub(crate) query: &'a str,
    pub(crate) words: &'a dyn Words,
}

/// A figure and its unit, as a column of numbers sets them.
struct Figure {
    number: Text,
    /// The unit after a blank of the mono face; none where there is none.
    unit: Option<Text>,
    /// The blank between them.
    blank: f32,
}

impl Figure {
    fn new(
        painter: &egui::Painter,
        value: Option<f64>,
        kind: &str,
        ink: Color32,
        palette: &Palette,
        words: &dyn Words,
    ) -> Self {
        let number = Text::new(
            painter,
            &words.reading(value, kind),
            Face::Mono,
            size::TEXT,
            0.0,
            ink,
        );
        let said = words.unit(kind, value);
        let unit = (!said.is_empty()).then(|| {
            Text::new(
                painter,
                &said,
                Face::Body,
                size::SMALL,
                0.0,
                palette.ink_faint,
            )
        });
        let blank = if unit.is_some() {
            Text::new(painter, "0", Face::Mono, size::TEXT, 0.0, ink).width()
        } else {
            0.0
        };
        Self {
            number,
            unit,
            blank,
        }
    }

    fn width(&self) -> f32 {
        self.number.width() + self.blank + self.unit.as_ref().map_or(0.0, Text::width)
    }
}

/// A sensor's row, laid out before it is drawn: what it says, and how far
/// its cells reach round the row's baseline.
pub(crate) struct Prepared<'a> {
    row: Row<'a>,
    /// The name's pieces, marked where the search found them.
    name: Vec<(Text, bool)>,
    gone: Option<Text>,
    kind: Option<Text>,
    value: Figure,
    why: Option<String>,
    /// The word of a missing or unknown value, for a screen reader alone
    /// after its dash ("fehlt").
    alone: Option<String>,
    mark: Option<ValueMark>,
    trust: Option<TrustTag>,
    low: Figure,
    high: Figure,
    starred: bool,
    hidden: bool,
    /// The stop of this line the tree's keyboard is on, where the tree
    /// has it (`Prepared::keyboard_on`).
    keyboard: Option<usize>,
    /// How far the cells reach above and below the row's baseline.
    above: f32,
    below: f32,
}

/// What a press on a row's controls did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Pressed {
    pub(crate) star: bool,
    pub(crate) pick: bool,
    pub(crate) eye: bool,
}

/// Where a row's stops stand, in the order the keyboard walks them in the
/// tree: the star, the name, the value, the lowest, the highest, the eye.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Stops {
    pub(crate) boxes: [Rect; 6],
}

/// The padding above and below a row's cells (3 px).
const PAD: f32 = 3.0;

impl<'a> Prepared<'a> {
    /// The row of `row` as the table draws it: `kind` where it has a column
    /// for the kind, `starred` and `hidden` as the marks say.
    pub(crate) fn new(
        painter: &egui::Painter,
        row: Row<'a>,
        given: &Given<'_>,
        kind: bool,
        starred: bool,
        hidden: bool,
        palette: &Palette,
    ) -> Self {
        let words = given.words;
        let sensor = row.sensor;
        let name = segments_of(&sensor.name, given.query)
            .into_iter()
            .map(|piece| {
                let face = if piece.hit {
                    Face::Semibold
                } else {
                    Face::Body
                };
                (
                    Text::new(painter, &piece.text, face, size::TEXT, 0.0, palette.ink),
                    piece.hit,
                )
            })
            .collect();
        let gone = hidden.then(|| {
            Text::new(
                painter,
                words.sensor_hidden(),
                Face::Body,
                size::SMALL,
                0.0,
                palette.ink_faint,
            )
        });
        let kind = kind.then(|| {
            Text::new(
                painter,
                words.kind_label(&sensor.kind),
                Face::Body,
                size::TEXT,
                0.0,
                palette.ink,
            )
        });
        let value = given.values.get(row.at).copied().flatten();
        let quality = given.qualities.get(&row.at);
        // A stale value is drawn as its last one.
        let shown = value.or_else(|| last_of(quality));
        let figure = Figure::new(painter, shown, &sensor.kind, palette.ink, palette, words);
        let why = figure_why(value, quality, given.now, words);
        let alone = mark_of(value, quality, false)
            .filter(|mark| !matches!(mark, Mark::Stale(_)))
            .map(|mark| mark_text(mark, given.now, words));
        let mark = ValueMark::new(
            painter, value, quality, false, given.now, true, palette, words,
        );
        let trust = TrustTag::new(painter, sensor.trust.as_deref(), true, None, palette, words);
        let extent = (given.extents)(row.at);
        let low = Figure::new(
            painter,
            extent.map(|extent| extent.low),
            &sensor.kind,
            palette.ink,
            palette,
            words,
        );
        let high = Figure::new(
            painter,
            extent.map(|extent| extent.high),
            &sensor.kind,
            palette.ink,
            palette,
            words,
        );
        // The cells' reach round the baseline: the name, the figures in the
        // mono face, the units, and the tags.
        let mut reaches = vec![reach(Face::Body, size::TEXT), reach(Face::Mono, size::TEXT)];
        if gone.is_some() || figure.unit.is_some() {
            reaches.push(reach(Face::Body, size::SMALL));
        }
        if let Some(mark) = &mark {
            reaches.push((mark.baseline(), mark.height() - mark.baseline()));
        }
        if let Some(trust) = &trust {
            reaches.push((trust.baseline(), trust.height() - trust.baseline()));
        }
        let above = reaches.iter().map(|(above, _)| *above).fold(0.0, f32::max);
        let below = reaches.iter().map(|(_, below)| *below).fold(0.0, f32::max);
        Self {
            row,
            name,
            gone,
            kind,
            value: figure,
            why,
            alone,
            mark,
            trust,
            low,
            high,
            starred,
            hidden,
            keyboard: None,
            above,
            below,
        }
    }

    /// How tall the row stands.
    pub(crate) fn height(&self) -> f32 {
        2.0 * PAD + self.above + self.below
    }

    /// The same with the tree's keyboard on this line's `stop`, or none: a
    /// stale value's tag is the cell's stop there, and its sentence opens
    /// while the keyboard is on it (the tree's cells take the focus one at a
    /// time).
    pub(crate) fn keyboard_on(mut self, stop: Option<usize>) -> Self {
        self.keyboard = stop;
        self
    }

    /// Draws the cells in the row `rect`, the name `indent` in from the
    /// name's column; the pointer on the row underlines the name.
    /// `grid` is the tree, which is one stop of the keyboard: its controls
    /// are none of their own. Says what was pressed, and where the stops
    /// stand.
    #[expect(
        clippy::too_many_arguments,
        clippy::too_many_lines,
        reason = "the row's cells in the order of the document, and the frame's state"
    )]
    pub(crate) fn show(
        &self,
        ui: &Ui,
        id: Id,
        rect: Rect,
        columns: &Columns,
        indent: f32,
        grid: bool,
        palette: &Palette,
        state: &mut State,
    ) -> (Pressed, Stops) {
        let painter = ui.painter();
        let speech = state.speech;
        let words: &dyn Words = &*speech;
        let name_of = self.row.sensor.name.clone();
        let baseline = rect.min.y + PAD + self.above;
        let line = line_height(size::TEXT);
        let mut pressed = Pressed::default();
        let middle = rect.center().y;
        let cell =
            |from: f32, to: f32| Rect::from_min_max(pos2(from, rect.min.y), pos2(to, rect.max.y));

        // The row's cells, in the document's order, what is drawn in each
        // read inside it: a cell round the star and the eye, a row head round
        // the name, a cell round the kind and each figure - grid cells in the
        // tree, whose table is a tree grid.
        let data = if grid {
            egui::Role::GridCell
        } else {
            egui::Role::Cell
        };
        let mut parts = vec![
            ("star", data, cell(columns.star, columns.name)),
            (
                "name",
                egui::Role::RowHeader,
                cell(columns.name, columns.span(Column::Name).1),
            ),
        ];
        if columns.kind.is_some() {
            let (from, to) = columns.span(Column::Kind);
            parts.push(("kind", data, cell(from, to)));
        }
        for (key, column) in [
            ("value", Column::Value),
            ("low", Column::Low),
            ("high", Column::High),
        ] {
            let (from, to) = columns.span(column);
            parts.push((key, data, cell(from, to)));
        }
        parts.push(("eye", data, cell(columns.eye, columns.right)));
        // The name's cell is named by what it holds, as a row head is: the
        // name, and "ausgeblendet" behind it.
        let head = if self.gone.is_some() {
            format!("{name_of} {}", words.sensor_hidden())
        } else {
            name_of.clone()
        };
        for (key, role, at) in parts {
            if role == egui::Role::RowHeader {
                Told::new(role).named(&head).container().keeps_texts().at(
                    ui,
                    id.with(("cell", key)),
                    at,
                );
            } else {
                access::part(ui, id.with(("cell", key)), role, at);
            }
        }

        // The star: 30 wide, 20 tall, the glyph at the body's size in its
        // middle.
        let star = Rect::from_min_max(
            pos2(columns.star, middle - 10.0),
            pos2(columns.name, middle + 10.0),
        );
        // The name's button over the row but the star's column; the controls
        // drawn after it lie over it and win the pointer.
        let cover = Rect::from_min_max(pos2(columns.name, rect.min.y), rect.max);
        let pick = ui
            .interact(cover, id.with("pick"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let left = columns.name + indent;
        let name_right = left + self.name.iter().map(|(text, _)| text.width()).sum::<f32>();
        let name_box = Rect::from_min_max(
            pos2(left, baseline - Self::name_above()),
            pos2(name_right, baseline - Self::name_above() + line),
        );
        // In the name's cell, and covering its words alone: the figures
        // the row's press reaches over are read in their own cells.
        Told::button(&name_of).standing(name_box).on(ui, &pick);
        let star_response = ui
            .interact(star, id.with("star"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let star_name = if self.starred {
            words.favourite_unmark(&name_of)
        } else {
            words.favourite_mark(&name_of)
        };
        Told::button(&star_name)
            .checked(self.starred)
            .on(ui, &star_response);
        if !grid {
            state
                .focus
                .stop(ui, &star_response, Ring::around(star, crate::look::RADIUS));
            state.focus.stop(ui, &pick, Ring::around(name_box, 0.0));
        }
        pressed.star = star_response.clicked();
        pressed.pick = pick.clicked();
        let glyph = Rect::from_center_size(star.center(), vec2(size::BODY, size::BODY));
        let (icon, ink) = if self.starred {
            (Icon::Starred, palette.accent)
        } else if star_response.hovered() {
            (Icon::Star, palette.ink)
        } else {
            (Icon::Star, palette.ink_faint)
        };
        icons::paint(ui, icon, glyph, ink);

        // The name, its found words marked; underlined in full while the
        // pointer is on the row.
        let mut x = left;
        for (text, hit) in &self.name {
            text.paint_on_baseline(painter, x, baseline);
            if *hit {
                // Underlined 2 px thick, 2 px under the text, in the accent.
                painter.rect_filled(
                    Rect::from_min_size(pos2(x, baseline + 3.0), vec2(text.width(), 2.0)),
                    0.0,
                    palette.accent,
                );
            }
            x += text.width();
        }
        if pick.hovered() {
            painter.line_segment(
                [pos2(left, baseline + 1.5), pos2(name_right, baseline + 1.5)],
                Stroke::new(1.0, palette.ink),
            );
        }
        if let Some(gone) = &self.gone {
            gone.paint_on_baseline(
                painter,
                name_right + blank(painter, Face::Body, size::TEXT) + SPACE[2],
                baseline,
            );
        }
        if let (Some(kind), Some(at)) = (&self.kind, columns.kind) {
            kind.paint_on_baseline(painter, at, baseline);
        }

        // The value, read down its right edge; the tags to its left.
        let (value_left, value_right) = columns.span(Column::Value);
        let edge = value_right - SPACE[5];
        let figure_left = edge - self.value.width();
        let value_box = Self::paint_figure(
            ui,
            id.with("value"),
            &self.value,
            figure_left,
            baseline,
            line,
            self.why.as_deref(),
            grid,
            palette,
            state,
        );
        // A missing value's word after its dash, told and not drawn: it
        // takes no room in the row, and hides nothing there.
        if let Some(alone) = &self.alone {
            Told::new(egui::Role::Label).named(alone).keeps_texts().at(
                ui,
                id.with("alone"),
                value_box,
            );
        }
        let mut mark_box = None;
        let mut tag_right = figure_left - SPACE[3];
        if let Some(mark) = &self.mark {
            let at = pos2(tag_right - mark.width(), baseline - mark.baseline());
            // In the tree no stop of Tab's: the grid walks to it with the
            // arrows, as the value's cell.
            mark_box = Some(if grid {
                mark.show_here(
                    ui,
                    id.with("mark"),
                    at,
                    self.keyboard == Some(2),
                    palette,
                    state,
                )
            } else {
                mark.show(ui, id.with("mark"), at, palette, state)
            });
            tag_right = at.x - SPACE[3];
        }
        if let Some(trust) = &self.trust {
            let at = pos2(tag_right - trust.width(), baseline - trust.baseline());
            trust.show(ui, id.with("trust"), at, palette, state);
        }

        // The lowest and the highest of the hour.
        let (low_left, low_right) = columns.span(Column::Low);
        Self::paint_figure(
            ui,
            id.with("low"),
            &self.low,
            low_right - SPACE[5] - self.low.width(),
            baseline,
            line,
            None,
            true,
            palette,
            state,
        );
        let (high_left, high_right) = columns.span(Column::High);
        Self::paint_figure(
            ui,
            id.with("high"),
            &self.high,
            high_right - SPACE[5] - self.high.width(),
            baseline,
            line,
            None,
            true,
            palette,
            state,
        );

        // The eye, at the far end, over the name's button.
        let eye = Rect::from_min_max(
            pos2(columns.eye, middle - 10.0),
            pos2(columns.right, middle + 10.0),
        );
        let eye_response = ui
            .interact(eye, id.with("eye"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let eye_name = if self.hidden {
            words.sensor_unhide(&name_of)
        } else {
            words.sensor_hide(&name_of)
        };
        Told::button(&eye_name).on(ui, &eye_response);
        if !grid {
            state
                .focus
                .stop(ui, &eye_response, Ring::around(eye, crate::look::RADIUS));
        }
        pressed.eye = eye_response.clicked();
        let (icon, ink) = if self.hidden {
            (Icon::Hidden, palette.ink)
        } else if eye_response.hovered() {
            (Icon::Shown, palette.ink)
        } else {
            (Icon::Shown, palette.ink_faint)
        };
        icons::paint(
            ui,
            icon,
            Rect::from_center_size(eye.center(), vec2(size::BODY, size::BODY)),
            ink,
        );

        let stops = Stops {
            boxes: [
                star,
                name_box,
                if let (true, Some(tag)) = (grid, mark_box) {
                    tag
                } else if self.why.is_some() {
                    value_box
                } else {
                    cell(value_left, value_right)
                },
                cell(low_left, low_right),
                cell(high_left, high_right),
                eye,
            ],
        };
        (pressed, stops)
    }

    /// How far the name's line box reaches above the baseline.
    fn name_above() -> f32 {
        reach(Face::Body, size::TEXT).0
    }

    /// Draws a figure from `x` on the baseline, with its sentence behind the
    /// number where it has one - a stop of its own outside the tree. Says
    /// the number's box.
    #[expect(
        clippy::too_many_arguments,
        reason = "the figure, its place, its sentence and the frame's state"
    )]
    fn paint_figure(
        ui: &Ui,
        id: Id,
        figure: &Figure,
        x: f32,
        baseline: f32,
        line: f32,
        says: Option<&str>,
        grid: bool,
        palette: &Palette,
        state: &mut State,
    ) -> Rect {
        let painter = ui.painter();
        figure.number.paint_on_baseline(painter, x, baseline);
        if let Some(unit) = &figure.unit {
            unit.paint_on_baseline(painter, x + figure.number.width() + figure.blank, baseline);
        }
        let top = baseline - reach(Face::Mono, size::TEXT).0;
        let words = Rect::from_min_size(pos2(x, top), vec2(figure.number.width(), line + 1.0));
        if let Some(says) = says.filter(|says| !says.is_empty()) {
            let response = ui
                .interact(words, id, Sense::click())
                .on_hover_cursor(CursorIcon::Help);
            // The figure, what is behind it its description.
            Told::of_content(egui::Role::Button)
                .described(says)
                .on(ui, &response);

            if !grid {
                state.focus.stop(ui, &response, Ring::around(words, 0.0));
            }
            let keyboard = state.focus.visible(true);
            state
                .tips
                .show(ui, &response, Some(says), Side::Top, palette, keyboard);
            dotted(
                ui,
                x,
                x + figure.number.width(),
                top + line,
                tip_line(palette, response.hovered()),
            );
        }
        words
    }
}

/// The width of a blank in a face at a size: the white space between two
/// pieces of a line.
pub(crate) fn blank(painter: &egui::Painter, face: Face, size: f32) -> f32 {
    let with = Text::new(painter, "a a", face, size, 0.0, Color32::PLACEHOLDER).width();
    let without = Text::new(painter, "aa", face, size, 0.0, Color32::PLACEHOLDER).width();
    with - without
}

/// A depth as a length.
pub(crate) fn depth_f32(depth: usize) -> f32 {
    f32::from(u16::try_from(depth).unwrap_or(u16::MAX))
}

/// The bar of the accent at the picked row's edge, before its head: 2
/// wide, 2 in from the row's top and foot, its corners round.
pub(crate) fn here_bar(ui: &Ui, row: Rect, palette: &Palette) {
    let bar = Rect::from_min_max(
        pos2(row.min.x, row.min.y + 2.0),
        pos2(row.min.x + 2.0, row.max.y - 2.0),
    );
    ui.painter()
        .rect_filled(bar, egui::CornerRadius::same(1), palette.accent);
    // The current row, in a contrast theme.
    crate::shell::focus::chosen(ui.painter(), row, 0.0, palette);
}

/// The ground of a row: striped every other row, lit under the pointer,
/// tinted where it is the picked one.
pub(crate) fn ground(
    ui: &Ui,
    row: Rect,
    striped: bool,
    hovered: bool,
    here: bool,
    palette: &Palette,
) {
    let fill = if here {
        // A background, `Canvas` in a contrast theme (`Palette::tint`).
        Some(palette.tint(
            crate::look::mix_oklab(palette.accent, 0.16, palette.bg_panel),
            palette.bg_panel,
        ))
    } else if hovered {
        Some(palette.bg_row_hot)
    } else if striped {
        Some(palette.bg_row)
    } else {
        None
    };
    if let Some(fill) = fill {
        ui.painter()
            .rect_filled(crate::shell::snapped(ui, row), 0.0, fill);
    }
}
