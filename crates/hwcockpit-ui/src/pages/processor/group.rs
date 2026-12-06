// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One group of the cores.
//!
//! A head - the group's colour as a chip, its kind's glyph as the sensors
//! page draws it (`pages/sensors/glyphs.rs`) in a card head's size, ink and
//! gap (`pages/overview/head.rs`), its name with its sheet where it
//! has one, its unit and its count of cores, and under them what the cores
//! covered this hour -, and a body: the scale in a sentence, then the cores
//! as rows (the core's place, the class on the clock group, the figure, a
//! bar with the hour's reach behind it) or as a band (`band.rs`). A group
//! without a scale keeps its rows, without bars, while the others are bands.
//!
//! **Four rows the groups beside it share**:
//! the head's two lines, the sentence and the picture stand at one height in
//! every group of a row of groups, whatever each says, so the cores begin
//! at one height across them. The rows inherit the groups' one-pixel seam
//! between them, which the body's padding and the picture's margin take
//! back. [`Parts`] are a group's own heights;
//! the row of groups takes the most of each (`cores.rs`).

use egui::{Color32, CornerRadius, Id, Painter, Rect, Sense, Ui, pos2, vec2};

use super::band;
use crate::components::explain;
use crate::components::tag::Tag;
use crate::look::{Palette, SPACE, size};
use crate::pages::overview::head as card_head;
use crate::pages::sensors::glyphs;
use crate::processor::{Group, GroupRow};
use crate::shell::State;
use crate::shell::text::{Face, Text, baseline_in, line_height, wrapped};
use crate::shell::{radius, snapped};
use crate::words::{GroupShape, Words};

/// The head's padding (9 px above and below, 14 px beside) and the gap
/// between its two lines (3 px).
const HEAD_PAD: f32 = 9.0;
const SIDE: f32 = SPACE[6];
const HEAD_GAP: f32 = 3.0;

/// The seam between the groups, which the subgrid's rows inherit.
pub(super) const SEAM: f32 = 1.0;

/// The colour's chip: 9 px, a corner of 2.
const CHIP: f32 = 9.0;

/// A row of a core: its padding above and below (2 px), the gap
/// between its columns (10 px) and between the place and the class
/// (6 px).
const ROW_PAD: f32 = SPACE[0];
const COLUMN_GAP: f32 = SPACE[4];
const CORE_GAP: f32 = SPACE[2];

/// The bar: 6 px with a corner of 3.
const BAR: f32 = 6.0;

/// The most a group of rows takes where it stands among bands.
const ODD_WIDEST: f32 = 320.0;

/// The sentence's line, 1.5 times its size.
fn note_line() -> f32 {
    (size::SMALL * 1.5 * 64.0).floor() / 64.0
}

/// A group's own heights: the head's two lines, the sentence and the
/// picture.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Parts {
    pub(super) top: f32,
    pub(super) aside: f32,
    pub(super) note: f32,
    pub(super) picture: f32,
}

impl Parts {
    /// The most of each of two groups' heights.
    pub(super) fn max(self, other: Self) -> Self {
        Self {
            top: self.top.max(other.top),
            aside: self.aside.max(other.aside),
            note: self.note.max(other.note),
            picture: self.picture.max(other.picture),
        }
    }

    /// The head's height on these rows, its hairline included: where no
    /// group of the row states a range, the name's line spans both rows, and
    /// what stands between them is the seam the rows inherit with a pixel of
    /// margin either side, not the three pixels the head keeps between a
    /// name and its range.
    pub(super) fn head(self) -> f32 {
        let gap = if self.aside > 0.0 { HEAD_GAP } else { SEAM };
        HEAD_PAD + self.top + gap + self.aside + HEAD_PAD + 1.0
    }

    /// How tall a group comes out on these rows.
    pub(super) fn height(self) -> f32 {
        let head = self.head();
        head + SEAM
            + (SPACE[4] - SEAM)
            + self.note
            + SEAM
            + (SPACE[3] - SEAM)
            + self.picture
            + SPACE[5]
    }
}

/// Whether the group is drawn as a band.
fn banded(group: &Group, shape: GroupShape) -> bool {
    shape == GroupShape::Bands && group.scaled
}

/// The sentence under the head: the scale, and what the lighter part of a
/// bar is where the group draws bars as rows.
fn note_said(group: &Group, shape: GroupShape, words: &dyn Words) -> String {
    if group.scaled && shape == GroupShape::Rows {
        format!("{}\u{a0}· {}", group.scale, words.span_legend())
    } else {
        group.scale.clone()
    }
}

/// The aside's line: what the cores covered, in the body face with the
/// figures in the mono face, both on one baseline.
fn aside_line() -> (f32, f32) {
    let line = line_height(size::SMALL);
    let body = baseline_in(Face::Body, size::SMALL, line);
    let mono = baseline_in(Face::Mono, size::SMALL, line);
    let above = body.max(mono);
    let below = (line - body).max(line - mono);
    (above + below, above)
}

/// The rows' columns: the core's place with its class, and the figure.
struct Columns {
    core: f32,
    value: f32,
}

fn core_width(painter: &Painter, row: &GroupRow, palette: &Palette) -> f32 {
    let ident = Text::new(
        painter,
        &row.label,
        Face::Mono,
        size::SMALL,
        0.0,
        palette.ink_faint,
    );
    ident.width()
        + row.grade.as_ref().map_or(0.0, |grade| {
            CORE_GAP + grade_tag(painter, &grade.badge, palette).width()
        })
}

fn grade_tag(painter: &Painter, badge: &str, palette: &Palette) -> Tag {
    Tag::plain(painter, badge, palette).with_line(1.4)
}

fn columns(painter: &Painter, group: &Group, palette: &Palette) -> Columns {
    let zero = Text::new(painter, "0", Face::Mono, size::BODY, 0.0, palette.ink).width();
    #[expect(clippy::cast_precision_loss, reason = "a few characters")]
    let held = group.figures as f32 * zero;
    Columns {
        core: group
            .rows
            .iter()
            .map(|row| core_width(painter, row, palette))
            .fold(0.0, f32::max),
        value: group
            .rows
            .iter()
            .map(|row| {
                Text::new(
                    painter,
                    &row.figure,
                    Face::Mono,
                    size::BODY,
                    0.0,
                    palette.ink,
                )
                .width()
            })
            .fold(held, f32::max),
    }
}

/// A row's height: its line - the figure's, or a class's badge where that is
/// taller - and its padding.
fn row_height(group: &Group) -> f32 {
    let line = line_height(size::BODY);
    let badge = (size::SMALL * 1.4 * 64.0).floor() / 64.0 + 2.0;
    let tallest = if group.rows.iter().any(|row| row.grade.is_some()) {
        line.max(badge)
    } else {
        line
    };
    tallest + 2.0 * ROW_PAD
}

/// A group's own heights at a width.
pub(super) fn parts(
    painter: &Painter,
    width: f32,
    group: &Group,
    shape: GroupShape,
    palette: &Palette,
    words: &dyn Words,
) -> Parts {
    let inner = width - 2.0 * SIDE;
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let note = wrapped(
        painter,
        &note_said(group, shape, words),
        Face::Body,
        size::SMALL,
        palette.ink_faint,
        inner,
        0.0,
    )
    .len() as f32
        * note_line();
    let picture = if banded(group, shape) {
        band::height(painter, inner, group, palette, words)
    } else {
        #[expect(clippy::cast_precision_loss, reason = "a few dozen cores")]
        let rows = group.rows.len() as f32 * row_height(group);
        rows
    };
    let top = line_height(size::HEAD);
    Parts {
        top,
        aside: if group.range.is_some() {
            aside_line().0
        } else {
            0.0
        },
        note,
        picture,
    }
}

/// Draws the group in `rect` on the rows `parts` of its row of groups.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the group, its place, its rows and the frame's state"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    rect: Rect,
    parts: Parts,
    group: &Group,
    shape: GroupShape,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) {
    let painter = ui.painter();
    let tone = group.tone.colour(palette);
    painter.rect_filled(snapped(ui, rect), 0.0, palette.bg_panel);
    let left = rect.min.x + SIDE;
    let inner = rect.width() - 2.0 * SIDE;

    // The head: its band and hairline, the name's line and the aside.
    let head = parts.head();
    painter.rect_filled(
        snapped(ui, Rect::from_min_size(rect.min, vec2(rect.width(), head))),
        0.0,
        palette.bg_sunken,
    );
    painter.rect_filled(
        snapped(
            ui,
            Rect::from_min_size(
                pos2(rect.min.x, rect.min.y + head - 1.0),
                vec2(rect.width(), 1.0),
            ),
        ),
        0.0,
        palette.line_soft,
    );
    let name_line = line_height(size::HEAD);
    let top = rect.min.y + HEAD_PAD;
    let name = Text::new(
        painter,
        &group.name,
        Face::Semibold,
        size::HEAD,
        0.0,
        palette.ink,
    );
    let baseline = top + name.baseline_in(name_line);
    // The chip in the middle of the line.
    let chip = Rect::from_min_size(pos2(left, top + (name_line - CHIP) / 2.0), vec2(CHIP, CHIP));
    painter.rect_filled(snapped(ui, chip), CornerRadius::same(2), tone);
    let mut x = left + CHIP + SPACE[4];
    // The kind's glyph before the name, as a card's head draws it, the chip
    // before both (asked for on 2026-11-21).
    if let Some(icon) = glyphs::of_kind(group.key) {
        x = card_head::glyph(ui, icon, x, top + name_line / 2.0, palette);
    }
    name.paint_on_baseline(painter, x, baseline);
    // The group is a region named by its heading of the fourth level, what
    // is drawn in it under it.
    let named = Rect::from_min_size(
        pos2(x, baseline - name.baseline_in(name_line)),
        vec2(name.width(), name_line),
    );
    crate::shell::access::Told::heading(&group.name, 4).at(ui, id.with("heading"), named);
    // A region that holds its texts - its rows' names and figures -, as the
    // graphics page's groups are.
    crate::shell::access::Told::new(egui::Role::Region)
        .named(&group.name)
        .container()
        .keeps_texts()
        .at(ui, id.with("region"), rect);
    x += name.width() + SPACE[4];
    if let Some(says) = group.why.as_deref() {
        let glyph = explain::glyph(size::HEAD);
        explain::show(
            ui,
            id.with("why"),
            pos2(
                x,
                baseline - name.baseline_in(name_line) + (name_line - glyph) / 2.0,
            ),
            size::HEAD,
            &explain::Says::about(&*state.speech, says, &group.name),
            palette,
            &mut state.focus,
        );
        x += glyph + SPACE[4];
    }
    for (index, (word, ink)) in [
        (group.si.clone(), palette.accent),
        (words.core_count(group.rows.len()), palette.ink_faint),
    ]
    .into_iter()
    .enumerate()
    {
        let tag = Tag::new(painter, &word, ink, palette.line).tabular(painter);
        tag.show(
            ui,
            id.with(("tag", index)),
            pos2(x, baseline - tag.baseline()),
            None,
            palette,
            state,
        );
        x += tag.width() + SPACE[4];
    }
    if let Some(range) = &group.range {
        let (_, above) = aside_line();
        let aside_top = top + parts.top + HEAD_GAP;
        let said = Text::new(
            painter,
            &format!("{} ", words.over_the_hour()),
            Face::Body,
            size::SMALL,
            0.0,
            palette.ink_faint,
        );
        said.paint_on_baseline(painter, left, aside_top + above);
        Text::new(
            painter,
            range,
            Face::Mono,
            size::SMALL,
            0.0,
            palette.ink_faint,
        )
        .paint_on_baseline(painter, left + said.width(), aside_top + above);
    }

    // The body: the sentence, then the picture.
    let mut y = rect.min.y + head + SEAM + (SPACE[4] - SEAM);
    for text in wrapped(
        painter,
        &note_said(group, shape, words),
        Face::Body,
        size::SMALL,
        palette.ink_faint,
        inner,
        0.0,
    ) {
        text.paint_in_line(painter, pos2(left, y), note_line());
        y += note_line();
    }
    let picture_top =
        rect.min.y + head + SEAM + (SPACE[4] - SEAM) + parts.note + SEAM + (SPACE[3] - SEAM);
    if banded(group, shape) {
        band::show(
            ui,
            id.with("band"),
            left,
            picture_top,
            inner,
            group,
            palette,
            words,
            state,
        );
        return;
    }
    rows(ui, id, rect, picture_top, group, shape, palette, state);
}

/// The cores as rows: the place and the class, the figure, the bar.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the rows' place, the group and the frame's state"
)]
fn rows(
    ui: &Ui,
    id: Id,
    rect: Rect,
    top: f32,
    group: &Group,
    shape: GroupShape,
    palette: &Palette,
    state: &mut State,
) {
    let painter = ui.painter();
    let tone = group.tone.colour(palette);
    let width = if shape == GroupShape::Bands && !group.scaled {
        rect.width().min(ODD_WIDEST)
    } else {
        rect.width()
    };
    let columns = columns(painter, group, palette);
    let tall = row_height(group);
    let line = line_height(size::BODY);
    let left = rect.min.x + SIDE;
    let value_x = left + columns.core + COLUMN_GAP;
    let track_x = value_x + columns.value + COLUMN_GAP;
    let track_end = rect.min.x + width - SIDE;
    let count = group.rows.len();
    // The line of the throttling point, through every row.
    let mut throttle_spans: Vec<Rect> = Vec::new();
    for (index, row) in group.rows.iter().enumerate() {
        #[expect(clippy::cast_precision_loss, reason = "a few dozen cores")]
        let y = top + index as f32 * tall;
        let row_rect = Rect::from_min_size(pos2(rect.min.x, y), vec2(width, tall));
        if index % 2 == 1 {
            painter.rect_filled(snapped(ui, row_rect), 0.0, palette.bg_row);
        }
        let response = ui.interact(row_rect, id.with(("row", index)), Sense::hover());
        let silent = row.value.is_none();
        let baseline = y
            + ROW_PAD
            + (tall - 2.0 * ROW_PAD - line) / 2.0
            + baseline_in(Face::Mono, size::BODY, line);
        let ident = Text::new(
            painter,
            &row.label,
            Face::Mono,
            size::SMALL,
            0.0,
            palette.ink_faint,
        );
        // The place and the class are centred in the row, not on the
        // figure's baseline: the place's
        // line is the small mono type's.
        let small = line_height(size::SMALL);
        let core_tall = if row.grade.is_some() {
            small.max((size::SMALL * 1.4 * 64.0).floor() / 64.0 + 2.0)
        } else {
            small
        };
        let core_top = y + (tall - core_tall) / 2.0;
        ident.paint_on_baseline(
            painter,
            left,
            core_top + (core_tall - small) / 2.0 + ident.baseline_in(small),
        );
        if let Some(grade) = &row.grade {
            let tag = Tag::new(painter, &grade.badge, palette.ink_dim, palette.line).with_line(1.4);
            let middle = y + tall / 2.0;
            tag.show(
                ui,
                id.with(("grade", index)),
                pos2(left + ident.width() + CORE_GAP, middle - tag.height() / 2.0),
                Some(&grade.title),
                palette,
                state,
            );
        }
        let figure = Text::new(
            painter,
            &row.figure,
            Face::Mono,
            size::BODY,
            0.0,
            if silent {
                palette.ink_faint
            } else {
                palette.ink
            },
        );
        figure.paint_on_baseline(painter, value_x + columns.value - figure.width(), baseline);
        if group.scaled && track_end > track_x {
            let middle = y + tall / 2.0;
            let bar = Rect::from_min_max(
                pos2(track_x, middle - BAR / 2.0),
                pos2(track_end, middle + BAR / 2.0),
            );
            paint_bar(ui, bar, row, tone, palette);
            if let Some(mark) = &group.throttle {
                #[expect(clippy::cast_possible_truncation, reason = "a share in per cent")]
                let x = track_x + (track_end - track_x) * (mark.share / 100.0) as f32;
                let above = if index == 0 { ROW_PAD } else { 0.0 };
                let below = if index + 1 == count { ROW_PAD } else { 0.0 };
                throttle_spans.push(Rect::from_min_max(
                    pos2(x - 3.5, y + above),
                    pos2(x + 3.5, y + tall - below),
                ));
            }
        }
        // The throttling point's line has a reading of its own, over the
        // row's.
        let on_line = throttle_spans.last().is_some_and(|span| {
            span.min.y >= y - 0.5
                && ui
                    .input(|input| input.pointer.hover_pos())
                    .is_some_and(|at| span.contains(at))
        });
        if !on_line {
            state.tips.show_value(ui, &response, &row.about, palette);
        }
    }
    if let Some(mark) = &group.throttle {
        for (index, span) in throttle_spans.iter().enumerate() {
            // The line itself: a pixel of `ink_dim`, 3 px into its 7.
            let line =
                Rect::from_min_size(pos2(span.min.x + 3.0, span.min.y), vec2(1.0, span.height()));
            painter.rect_filled(snapped(ui, line), 0.0, palette.ink_dim);
            // A pixel of `Canvas` round it in a contrast theme, over a bar of
            // its own colour.
            crate::look::lifted(painter, snapped(ui, line), palette);
            let response = ui.interact(*span, id.with(("throttle", index)), Sense::hover());
            state.tips.show_value(ui, &response, &mark.said, palette);
        }
    }
}

/// A row's bar: the sunken field, the hour's reach in the group's colour at
/// 30 %, and the reading now in the colour itself.
fn paint_bar(ui: &Ui, bar: Rect, row: &GroupRow, tone: Color32, palette: &Palette) {
    let painter = ui.painter();
    let field = snapped(ui, bar);
    painter.rect_filled(field, radius(3.0), palette.bg_sunken);
    // The bar's edge in a contrast theme.
    crate::look::track_edge(painter, field, 3.0, palette);
    let clip = painter.with_clip_rect(field.intersect(painter.clip_rect()));
    #[expect(clippy::cast_possible_truncation, reason = "shares in per cent")]
    let along = |share: f64| bar.width() * (share / 100.0) as f32;
    if let Some((from, width)) = row.span {
        let reach = Rect::from_min_size(
            pos2(bar.min.x + along(from), bar.min.y),
            vec2(along(width), bar.height()),
        );
        // The tone at 30 % over nothing, mixed in Oklab; the reach in
        // `GrayText` in a contrast theme.
        let shade = match palette.forced {
            Some(system) => system.gray_text,
            None => Color32::from_rgba_unmultiplied(tone.r(), tone.g(), tone.b(), 77),
        };
        clip.rect_filled(reach, 0.0, shade);
    }
    if let Some(fill) = row.fill {
        let solid = Rect::from_min_size(bar.min, vec2(along(fill), bar.height()));
        clip.rect_filled(solid, radius(3.0), tone);
    }
}

#[cfg(test)]
mod tests {
    //! What one group answers:
    //! the head's two rows in either shape, and the one row where no core
    //! read anything this hour; the throttling point as a piece of one line
    //! in every row and as one more line over a band's columns, each with
    //! its reading for the pointer and no stop of the Tab key; the sentence
    //! with the span's legend in the rows and without it in a band. The
    //! four groups: four cores reading
    //! 50 on a scale of 0 to 100, the hour from 40 to 60.

    use egui::accesskit::Role;
    use egui::{Color32, Event, Rect, pos2, vec2};

    use super::*;
    use crate::charts::testing::{context, read, texts, told};
    use crate::look::DARK;
    use crate::preferences::Preferences;
    use crate::processor::{GroupMark, GroupRow, Ink, ScaleMark};
    use crate::words::Speech;
    use crate::words::locale::Locale;

    /// How many cores the made-up processor has.
    const CORES: usize = 4;

    /// How wide a group is drawn.
    const WIDE: f32 = 420.0;

    fn speech() -> Speech {
        Speech::new(Locale::restore(Some("de"), None, "de-DE"))
    }

    /// One core of one group, with a reading and the hour behind it.
    fn a_row(key: &str, core: usize) -> GroupRow {
        GroupRow {
            id: format!("cpu/0/{key}/core-{core}"),
            label: format!("#{}", core + 1),
            number: core + 1,
            grade: None,
            name: Some(format!("Kern {}", core + 1)),
            about: format!("Kern {}: 50", core + 1),
            value: Some(50.0),
            figure: "50".to_owned(),
            fill: Some(50.0),
            share: Some(50.0),
            span: Some((40.0, 20.0)),
        }
    }

    /// One group as `drawn_of` hands it over.
    fn a_group(key: &'static str, name: &str, si: &str) -> Group {
        Group {
            key,
            name: name.to_owned(),
            why: None,
            tone: Ink::Series(1),
            si: si.to_owned(),
            scaled: true,
            marks: vec![GroupMark {
                value: 50.0,
                share: 50.0,
                said: true,
                figure: "50".to_owned(),
            }],
            throttle: None,
            scale: format!("0 bis 100 {si}"),
            range: Some("40 – 60".to_owned()),
            figures: 3,
            rows: (0..CORES).map(|core| a_row(key, core)).collect(),
        }
    }

    /// The four groups, in the order the page draws them.
    fn four_groups(words: &dyn Words) -> Vec<Group> {
        vec![
            a_group("temperature", words.cpu_temperature(), "°C"),
            a_group("clock", words.cpu_clock(), "GHz"),
            a_group("load", words.cpu_load(), "%"),
            a_group("voltage", words.cpu_voltage(), "V"),
        ]
    }

    /// 92 °C on a scale from 30 to 110 (`MARK`).
    fn marked(group: Group) -> Group {
        Group {
            throttle: Some(ScaleMark {
                value: 92.0,
                share: 77.5,
                said: "Drosselpunkt 92 °C".to_owned(),
            }),
            ..group
        }
    }

    /// What one frame of a group drew.
    struct Drawn {
        shapes: Vec<egui::epaint::ClippedShape>,
        tree: egui_kittest::kittest::State,
        rect: Rect,
        parts: Parts,
    }

    impl Drawn {
        fn texts(&self) -> Vec<(String, Rect)> {
            texts(&self.shapes)
        }

        /// The texts on the line whose middle is at `middle`, left to right,
        /// one after the other.
        fn line_at(&self, middle: f32) -> String {
            let mut on: Vec<(String, Rect)> = self
                .texts()
                .into_iter()
                .filter(|(_, rect)| (rect.center().y - middle).abs() < 4.0)
                .collect();
            on.sort_by(|a, b| a.1.min.x.total_cmp(&b.1.min.x));
            on.into_iter()
                .map(|(text, _)| text)
                .collect::<Vec<_>>()
                .join(" ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        }

        /// The head's lines: the name's, and the aside's where there is one.
        fn head(&self) -> Vec<String> {
            let top = self.rect.min.y + HEAD_PAD;
            let mut lines = vec![self.line_at(top + self.parts.top / 2.0)];
            if self.parts.aside > 0.0 {
                lines.push(self.line_at(top + self.parts.top + HEAD_GAP + self.parts.aside / 2.0));
            }
            lines
        }

        /// Every one-pixel line painted in this colour, as a box.
        fn lines_of(&self, colour: Color32) -> Vec<Rect> {
            self.shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Rect(rect)
                        if rect.fill == colour
                            && (rect.rect.width() <= 1.01 || rect.rect.height() <= 1.01) =>
                    {
                        Some(rect.rect)
                    }
                    _ => None,
                })
                .collect()
        }

        /// Every box painted in the sunken ground of a row's bar, or of a
        /// band's lane where `lanes`; not the head's band.
        fn sunken_of(&self, lanes: bool) -> Vec<Rect> {
            self.shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Rect(rect)
                        if rect.fill == DARK.bg_sunken
                            && if lanes {
                                rect.rect.width() < WIDE / 2.0
                            } else {
                                rect.rect.height() <= BAR + 0.01
                            } =>
                    {
                        Some(rect.rect)
                    }
                    _ => None,
                })
                .collect()
        }

        fn sunken(&self) -> Vec<Rect> {
            self.sunken_of(false)
        }
    }

    /// Draws `group` in the shape at the top left, with these events in a
    /// frame before; says what it drew.
    fn drawn_with(group: &Group, shape: GroupShape, before: Vec<Event>) -> Drawn {
        let speech = speech();
        let ctx = context();
        let mut state = State::from_preferences(&Preferences::default());
        state.speech = speech;
        let mut place = (Rect::NOTHING, Parts::default());
        let mut draw = |ui: &Ui| {
            let painter = ui.painter();
            let parts = parts(painter, WIDE, group, shape, &DARK, &*speech);
            let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(WIDE, parts.height()));
            place = (rect, parts);
            show(
                ui,
                Id::NULL.with("group"),
                rect,
                parts,
                group,
                shape,
                &DARK,
                &*speech,
                &mut state,
            );
        };
        crate::charts::testing::frame(&ctx, 0.0, Vec::new(), &mut draw);
        let (shapes, tree) = told(&ctx, 0.5, before, &mut draw);
        Drawn {
            shapes,
            tree,
            rect: place.0,
            parts: place.1,
        }
    }

    fn drawn(group: &Group, shape: GroupShape) -> Drawn {
        drawn_with(group, shape, Vec::new())
    }

    /// "gives every head two rows: what the group is, then what it covered
    /// this hour", drawn as rows and as bands; and "draws the same two rows
    /// of a head after the switch is turned".
    #[test]
    fn gives_every_head_two_rows_what_the_group_is_then_what_it_covered_this_hour() {
        let speech = speech();
        for shape in [GroupShape::Rows, GroupShape::Bands] {
            for group in four_groups(&*speech) {
                let drawn = drawn(&group, shape);
                let head = drawn.head();
                assert_eq!(head.len(), 2, "{shape:?} {head:?}");
                // The first row: the name, the unit and how many cores
                // answer, and not the range.
                assert!(head[0].starts_with(&group.name), "{head:?}");
                assert!(head[0].contains(&group.si), "{head:?}");
                assert!(head[0].contains(&speech.core_count(CORES)), "{head:?}");
                assert!(!head[0].contains(speech.over_the_hour()), "{head:?}");
                // The second row: the range, and nothing of the first.
                assert_eq!(
                    head[1],
                    format!("{} 40 – 60", speech.over_the_hour()),
                    "{shape:?}"
                );
                // The name heads the group, a region named by it, as a
                // heading of the fourth level.
                let read = read(&drawn.tree);
                assert!(
                    read.iter()
                        .any(|(role, name, _)| *role == Role::Region && *name == group.name),
                    "{read:?}"
                );
                assert!(
                    read.iter()
                        .any(|(role, name, _)| *role == Role::Heading && *name == group.name),
                    "{read:?}"
                );
            }
        }
    }

    /// The level of the group's heading: a fourth, under the card's
    /// second and the band's third.
    #[test]
    fn heads_the_group_at_the_fourth_level() {
        fn level(node: &egui_kittest::kittest::AccessKitNode<'_>, name: &str) -> Option<usize> {
            node.children().find_map(|child| {
                if child.role() == Role::Heading && child.label().as_deref() == Some(name) {
                    child.level()
                } else {
                    level(&child, name)
                }
            })
        }
        let speech = speech();
        let group = a_group("load", speech.cpu_load(), "%");
        let drawn = drawn(&group, GroupShape::Rows);
        assert_eq!(level(&drawn.tree.root(), &group.name), Some(4));
    }

    /// The glyph before a group's name (asked for on 2026-11-21): every
    /// measurement the page groups the cores by has a glyph of its own, the
    /// sensors page's, and the name stands past the chip and the glyph's
    /// room - a card head's 12 px and 8 px.
    #[test]
    fn every_group_names_itself_after_its_chip_and_its_kind_s_glyph() {
        use crate::shell::icons::Icon;
        let keys = ["temperature", "clock", "load", "voltage", "power"];
        let icons: Vec<Option<Icon>> = keys.iter().map(|key| glyphs::of_kind(key)).collect();
        assert_eq!(
            icons,
            [
                Some(Icon::Temperature),
                Some(Icon::Clock),
                Some(Icon::Load),
                Some(Icon::Voltage),
                Some(Icon::Power),
            ]
        );
        let speech = speech();
        for group in four_groups(&*speech) {
            let drawn = drawn(&group, GroupShape::Rows);
            let name = drawn
                .texts()
                .into_iter()
                .find(|(text, _)| *text == group.name)
                .unwrap_or_else(|| panic!("{} in {:?}", group.name, drawn.texts()))
                .1;
            let after = SIDE + CHIP + SPACE[4] + card_head::GLYPH + card_head::GLYPH_GAP;
            // Give or take the letters' own bearing.
            assert!(
                (name.min.x - after).abs() <= 1.5,
                "{}: {name:?}",
                group.name
            );
        }
    }

    /// "draws the same two rows of a head after the switch is turned": the
    /// rows explain the lighter part of a bar; a band draws none.
    #[test]
    fn the_rows_explain_the_lighter_part_of_a_bar_and_a_band_does_not() {
        let speech = speech();
        let group = a_group("load", speech.cpu_load(), "%");
        let said = |shape| {
            drawn(&group, shape)
                .texts()
                .into_iter()
                .map(|(text, _)| text)
                .collect::<Vec<_>>()
                .join(" ")
        };
        let legend = speech.span_legend();
        let first = legend.split_whitespace().next().unwrap_or_default();
        assert!(
            said(GroupShape::Rows).contains(first),
            "{}",
            said(GroupShape::Rows)
        );
        assert!(!said(GroupShape::Bands).contains(first));
        assert!(note_said(&group, GroupShape::Rows, &*speech).ends_with(legend));
        assert!(!note_said(&group, GroupShape::Bands, &*speech).contains(legend));
    }

    /// "writes no second row where no core read anything this hour": no
    /// "letzte Stunde" over nothing, and the head's one row; the other
    /// groups are not touched by it.
    #[test]
    fn writes_no_second_row_where_no_core_read_anything_this_hour() {
        let speech = speech();
        let silent = Group {
            range: None,
            ..a_group("voltage", speech.cpu_voltage(), "V")
        };
        let quiet = drawn(&silent, GroupShape::Rows);
        assert!(quiet.parts.aside.abs() < f32::EPSILON);
        let head = quiet.head();
        assert_eq!(head.len(), 1);
        assert!(!head[0].contains(speech.over_the_hour()));
        assert!(
            quiet
                .texts()
                .iter()
                .all(|(text, _)| !text.contains(speech.over_the_hour()))
        );
        let load = drawn(&a_group("load", speech.cpu_load(), "%"), GroupShape::Rows);
        assert_eq!(load.head().len(), 2);
    }

    /// "is a piece of one line in every row, at the share of the scale it
    /// stands at": a pixel of the second ink through each row's bar at
    /// 77,5 % of it, its name for the pointer, and no stop of the Tab key.
    #[test]
    fn is_a_piece_of_one_line_in_every_row_at_the_share_of_the_scale_it_stands_at() {
        let speech = speech();
        let group = marked(a_group("temperature", speech.cpu_temperature(), "°C"));
        let drawn = drawn(&group, GroupShape::Rows);
        let bars = drawn.sunken();
        let pieces = drawn.lines_of(DARK.ink_dim);
        assert_eq!(bars.len(), CORES, "{bars:?}");
        assert_eq!(pieces.len(), CORES, "{pieces:?}");
        for (bar, piece) in bars.iter().zip(&pieces) {
            let at = bar.min.x + bar.width() * 0.775;
            assert!((piece.center().x - at).abs() <= 1.0, "{bar:?} {piece:?}");
            // Through the bar's row.
            assert!(piece.min.y <= bar.min.y && piece.max.y >= bar.max.y);
        }
        // Read out by nobody - the sentence over the rows names it - and no
        // control the keyboard stops at.
        assert!(
            read(&drawn.tree)
                .iter()
                .all(|(_, name, _)| !name.contains("Drosselpunkt"))
        );
        // Pointed at, it answers with its name.
        let over = pieces[1].center();
        let pointed = drawn_with(&group, GroupShape::Rows, vec![Event::PointerMoved(over)]);
        let said: Vec<String> = pointed.texts().into_iter().map(|(text, _)| text).collect();
        assert!(said.contains(&"Drosselpunkt 92 °C".to_owned()), "{said:?}");
        assert!(!said.contains(&"Kern 2: 50".to_owned()), "{said:?}");
    }

    /// "marks no other group".
    #[test]
    fn marks_no_other_group() {
        let speech = speech();
        for shape in [GroupShape::Rows, GroupShape::Bands] {
            for group in four_groups(&*speech).into_iter().skip(1) {
                assert_eq!(drawn(&group, shape).lines_of(DARK.ink_dim), []);
            }
        }
    }

    /// "is one more line over the columns of a band, without a figure":
    /// the band's line at 77,5 % of its height answers the pointer with its
    /// name and writes no figure; the rule's own line is the rule's, and
    /// answers with nothing of its own.
    #[test]
    fn is_one_more_line_over_the_columns_of_a_band_without_a_figure() {
        let speech = speech();
        let group = marked(a_group("temperature", speech.cpu_temperature(), "°C"));
        let drawn = drawn(&group, GroupShape::Bands);
        let lines = drawn.lines_of(DARK.ink_dim);
        assert_eq!(lines.len(), 1, "{lines:?}");
        let columns_of_lanes = drawn.sunken_of(true);
        let foot = columns_of_lanes
            .iter()
            .map(|lane| lane.max.y)
            .fold(f32::MIN, f32::max);
        let top = columns_of_lanes
            .iter()
            .map(|lane| lane.min.y)
            .fold(f32::MAX, f32::min);
        let share = (foot - lines[0].min.y) / (foot - top);
        assert!((share - 0.775).abs() < 0.02, "{share}");
        // No figure for it: the rule's own "50" alone.
        let figures: Vec<String> = drawn
            .texts()
            .into_iter()
            .map(|(text, _)| text)
            .filter(|text| text.chars().all(|c| c.is_ascii_digit()) && text.len() > 1)
            .collect();
        assert_eq!(figures, ["50"]);
        let pointed = drawn_with(
            &group,
            GroupShape::Bands,
            vec![Event::PointerMoved(lines[0].center())],
        );
        let said: Vec<String> = pointed.texts().into_iter().map(|(text, _)| text).collect();
        assert!(said.contains(&"Drosselpunkt 92 °C".to_owned()), "{said:?}");
        // The rule's line, between two columns_of_lanes: nothing answers there.
        let rule = foot - (foot - top) * 0.5;
        let gap = pos2(
            f32::midpoint(columns_of_lanes[0].max.x, columns_of_lanes[1].min.x),
            rule - 0.5,
        );
        let pointed = drawn_with(&group, GroupShape::Bands, vec![Event::PointerMoved(gap)]);
        let tips = pointed.texts().len();
        assert_eq!(tips, drawn.texts().len());
    }
}
