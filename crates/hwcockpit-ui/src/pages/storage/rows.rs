// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the blocks of a drive's card share: the label in the capitals, a
//! note, the line of a name and its reading on one baseline with the hour's
//! mean after the figure, the bar of a share with the mark of a threshold,
//! the heading of a block with its remark at the far end and a row of a
//! name and a value over a hairline.

use egui::{Color32, CornerRadius, Id, Painter, Rect, Ui, pos2, vec2};
use hwcockpit_ipc::ValueQuality;

use crate::components::hint;
use crate::components::value_mark::ValueMark;
use crate::look::{Palette, SPACE, size};
use crate::pages::overview::drives::mono_ch;
use crate::processor::Fact as HourFact;
use crate::quality::figure_why;
use crate::shell::State;
use crate::shell::snapped;
use crate::shell::text::{Face, Text, baseline_in, line_height, wrapped};
use crate::words::Words;

/// A label's letters 0.08 em apart, at `size::CAPS`.
const CAPS_SPACING: f32 = 0.08 * size::CAPS;

/// The gap between a block's lines (2 px).
pub(crate) const BLOCK_GAP: f32 = SPACE[0];

/// The gap between a line's name and its reading, and between the figure
/// and the mean (10 px).
const LINE_GAP: f32 = SPACE[4];

/// A bar's height, and the room over it (8 px and 5 px).
pub(crate) const TRACK: f32 = 8.0;
pub(crate) const TRACK_TOP: f32 = 5.0;

/// A label in the capitals: `size::CAPS`, semibold, faint.
pub(crate) fn caps(painter: &Painter, text: &str, palette: &Palette) -> Text {
    Text::new(
        painter,
        &text.to_uppercase(),
        Face::Semibold,
        size::CAPS,
        CAPS_SPACING,
        palette.ink_faint,
    )
}

/// A note, broken into the lines of its column: `size::NOTE` in
/// the faint ink.
pub(crate) fn notes(painter: &Painter, text: &str, width: f32, palette: &Palette) -> Vec<Text> {
    wrapped(
        painter,
        text,
        Face::Body,
        size::NOTE,
        palette.ink_faint,
        width,
        0.0,
    )
}

/// Paints a note's lines from `x` and `top`; says how tall they came out.
pub(crate) fn paint_lines(painter: &Painter, lines: &[Text], x: f32, top: f32, line: f32) -> f32 {
    let mut y = top;
    for text in lines {
        text.paint_in_line(painter, pos2(x, y), line);
        y += line;
    }
    y - top
}

/// A note in its column, from `top`; says how tall it came out.
pub(super) fn note(
    painter: &Painter,
    text: &str,
    x: f32,
    top: f32,
    width: f32,
    palette: &Palette,
) -> f32 {
    paint_lines(
        painter,
        &notes(painter, text, width, palette),
        x,
        top,
        line_height(size::NOTE),
    )
}

/// How far a box reaches over its baseline and under it.
#[derive(Debug, Clone, Copy, Default)]
struct Reach {
    above: f32,
    below: f32,
}

impl Reach {
    fn of_line(face: Face, type_size: f32, line: f32) -> Self {
        let above = baseline_in(face, type_size, line);
        Self {
            above,
            below: line - above,
        }
    }

    fn max(self, other: Self) -> Self {
        Self {
            above: self.above.max(other.above),
            below: self.below.max(other.below),
        }
    }

    fn height(self) -> f32 {
        self.above + self.below
    }
}

/// What stands at the far end of a line: the figure in the gauge's mono
/// type with its unit and the mark of a stale value, or the sentence of a
/// missing one.
pub(super) enum Figure<'a> {
    /// A figure, its unit, and what the frame says of a value no longer
    /// valid.
    Value {
        figure: String,
        unit: String,
        quality: Option<&'a ValueQuality>,
    },
    /// A figure that stands as it is, in one string: the two amounts moved.
    Plain(String),
    /// No valid value: the sentence, with what the frame says behind it.
    Missing(Option<&'a ValueQuality>),
}

/// A line laid out: the name at its start, the figure and the hour's mean
/// at its far end, on one baseline.
pub(super) struct Line<'a> {
    label: Text,
    says: Option<&'a str>,
    figure: Text,
    unit: Option<Text>,
    mark: Option<ValueMark>,
    /// The sentence of a missing figure.
    missing: Option<String>,
    facts: Vec<(Text, Text)>,
    reach: Reach,
}

/// The gauge's figure's line, 1.25 times its size.
fn gauge_line() -> f32 {
    (size::GAUGE * 1.25 * 64.0).floor() / 64.0
}

impl<'a> Line<'a> {
    /// The line of `label`, with `says` behind it, and `figure` with the
    /// hour's `facts` after it.
    #[expect(
        clippy::too_many_arguments,
        reason = "the line's name, its figure, its facts and how they are said"
    )]
    pub(super) fn new(
        painter: &Painter,
        label: &str,
        says: Option<&'a str>,
        figure: &Figure<'a>,
        facts: &[HourFact],
        now: u64,
        palette: &Palette,
        words: &dyn Words,
    ) -> Self {
        let label = caps(painter, label, palette);
        let mut reach = Reach::of_line(Face::Semibold, size::CAPS, line_height(size::CAPS));
        if says.is_some() {
            // The dotted line under a name with a sentence behind it.
            reach.below += 1.0;
        }
        let gauge = gauge_line();
        let mono = |text: &str| Text::new(painter, text, Face::Mono, size::GAUGE, 0.0, palette.ink);
        let (figure_text, unit, mark, missing) = match figure {
            Figure::Value {
                figure,
                unit,
                quality,
            } => {
                reach = reach.max(Reach::of_line(Face::Mono, size::GAUGE, gauge));
                let unit = (!unit.is_empty()).then(|| {
                    Text::new(
                        painter,
                        unit,
                        Face::Body,
                        size::TEXT,
                        0.0,
                        palette.ink_faint,
                    )
                });
                let mark =
                    ValueMark::new(painter, None, *quality, false, now, true, palette, words);
                if let Some(mark) = &mark {
                    reach = reach.max(Reach {
                        above: mark.baseline(),
                        below: mark.height() - mark.baseline(),
                    });
                }
                (mono(figure), unit, mark, None)
            }
            Figure::Plain(said) => {
                reach = reach.max(Reach::of_line(Face::Mono, size::GAUGE, gauge));
                (mono(said), None, None, None)
            }
            Figure::Missing(quality) => {
                let text = Text::new(
                    painter,
                    words.no_reading(),
                    Face::Body,
                    size::TEXT,
                    0.0,
                    palette.ink_faint,
                );
                let why = figure_why(None, *quality, now, words);
                let mut missing = Reach::of_line(Face::Body, size::TEXT, line_height(size::TEXT));
                // The words carry their dotted line where a sentence is
                // behind them.
                missing.below += 1.0;
                reach = reach.max(missing);
                let mark =
                    ValueMark::new(painter, None, *quality, false, now, true, palette, words);
                (text, None, mark, Some(why.unwrap_or_default()))
            }
        };
        let facts = facts_texts(painter, facts, palette);
        if !facts.is_empty() {
            reach = reach.max(Reach::of_line(
                Face::Body,
                size::SMALL,
                line_height(size::SMALL),
            ));
        }
        Self {
            label,
            says,
            figure: figure_text,
            unit,
            mark,
            missing,
            facts,
            reach,
        }
    }

    /// The figure's width: the figure, the blank of the mono type and its
    /// unit, the blank and the mark.
    fn figure_width(&self) -> f32 {
        let blank = mono_ch(size::GAUGE);
        let mut width = self.figure.width();
        if let Some(unit) = &self.unit {
            width += blank + unit.width();
        }
        if let Some(mark) = &self.mark {
            width += if self.missing.is_some() { 0.0 } else { blank } + mark.width();
        }
        width
    }

    /// The reading's width: the figure, and the mean after it.
    fn reading_width(&self) -> f32 {
        let facts = facts_width(&self.facts);
        if self.facts.is_empty() {
            self.figure_width()
        } else {
            self.figure_width() + LINE_GAP + facts
        }
    }

    /// Whether the name and the reading share one line at `width`.
    fn one_line(&self, width: f32) -> bool {
        self.label.width() + LINE_GAP + self.reading_width() <= width + 0.01
    }

    /// How tall it comes out at `width`.
    pub(super) fn height(&self, width: f32) -> f32 {
        if self.one_line(width) {
            self.reach.height()
        } else {
            // The reading on a line of its own, 2 px under the name.
            self.reach.height() * 2.0 + BLOCK_GAP
        }
    }

    /// Draws it from `x` and `top`, `width` wide; says how tall it came out.
    #[expect(
        clippy::too_many_arguments,
        reason = "the line, its place and the frame's state"
    )]
    pub(super) fn show(
        &self,
        ui: &Ui,
        id: Id,
        x: f32,
        top: f32,
        width: f32,
        palette: &Palette,
        state: &mut State,
    ) -> f32 {
        let painter = ui.painter();
        let one = self.one_line(width);
        let baseline = top + self.reach.above;
        hint::show(
            ui,
            id.with("label"),
            &self.label,
            x,
            baseline,
            line_height(size::CAPS),
            self.says,
            palette,
            state,
        );
        let (reading_baseline, reading_x) = if one {
            (baseline, x + width - self.reading_width())
        } else {
            (baseline + self.reach.height() + BLOCK_GAP, x)
        };
        let mut at = reading_x;
        if let Some(why) = &self.missing {
            let says = (!why.is_empty()).then_some(why.as_str());
            hint::show(
                ui,
                id.with("missing"),
                &self.figure,
                at,
                reading_baseline,
                line_height(size::TEXT),
                says,
                palette,
                state,
            );
            at += self.figure.width();
        } else {
            self.figure.paint_on_baseline(painter, at, reading_baseline);
            at += self.figure.width();
            if let Some(unit) = &self.unit {
                at += mono_ch(size::GAUGE);
                unit.paint_on_baseline(painter, at, reading_baseline);
                at += unit.width();
            }
        }
        if let Some(mark) = &self.mark {
            if self.missing.is_none() {
                at += mono_ch(size::GAUGE);
            }
            mark.show(
                ui,
                id.with("mark"),
                pos2(at, reading_baseline - mark.baseline()),
                palette,
                state,
            );
        }
        if !self.facts.is_empty() {
            paint_facts(
                painter,
                reading_x + self.reading_width() - facts_width(&self.facts),
                reading_baseline,
                &self.facts,
            );
        }
        self.height(width)
    }
}

/// The hour's facts as pairs of a name and a value: the name in
/// the faint ink, the value in the mono face in the dim one, at
/// `size::SMALL`.
pub(super) fn facts_texts(
    painter: &Painter,
    facts: &[HourFact],
    palette: &Palette,
) -> Vec<(Text, Text)> {
    facts
        .iter()
        .map(|fact| {
            (
                Text::new(
                    painter,
                    &fact.name,
                    Face::Body,
                    size::SMALL,
                    0.0,
                    palette.ink_faint,
                ),
                Text::new(
                    painter,
                    &fact.value,
                    Face::Mono,
                    size::SMALL,
                    0.0,
                    palette.ink_dim,
                ),
            )
        })
        .collect()
}

/// The width of the facts on one line: each pair 4 px apart within,
/// 10 px between pairs.
pub(super) fn facts_width(facts: &[(Text, Text)]) -> f32 {
    let pairs: f32 = facts
        .iter()
        .map(|(name, value)| name.width() + SPACE[1] + value.width())
        .sum();
    #[expect(clippy::cast_precision_loss, reason = "three facts at the most")]
    let gaps = facts.len().saturating_sub(1) as f32 * LINE_GAP;
    pairs + gaps
}

/// Paints the facts from `x` on a baseline.
pub(super) fn paint_facts(painter: &Painter, x: f32, baseline: f32, facts: &[(Text, Text)]) {
    let mut at = x;
    for (name, value) in facts {
        name.paint_on_baseline(painter, at, baseline);
        at += name.width() + SPACE[1];
        value.paint_on_baseline(painter, at, baseline);
        at += value.width() + LINE_GAP;
    }
}

/// The facts broken into lines where the next does not fit, at `width`.
pub(super) fn facts_lines(facts: Vec<(Text, Text)>, width: f32) -> Vec<Vec<(Text, Text)>> {
    let mut lines: Vec<Vec<(Text, Text)>> = Vec::new();
    let mut used = 0.0;
    for pair in facts {
        let wide = pair.0.width() + SPACE[1] + pair.1.width();
        match lines.last_mut() {
            Some(line) if used + LINE_GAP + wide <= width + 0.01 => {
                used += LINE_GAP + wide;
                line.push(pair);
            }
            _ => {
                used = wide;
                lines.push(vec![pair]);
            }
        }
    }
    lines
}

/// A bar of a share: `ground` behind, `fill` over the share of
/// it from the left, both rounded to their ends, and the mark of a
/// threshold at `limit` per cent, 2 px in `warn`. Drawn from
/// `x` and `top`, `width` wide.
#[expect(
    clippy::too_many_arguments,
    reason = "the bar's place, its share, its colours and its mark"
)]
pub(crate) fn track(
    ui: &Ui,
    x: f32,
    top: f32,
    width: f32,
    share: f64,
    fill: Color32,
    ground: Color32,
    limit: Option<f64>,
    palette: &Palette,
) {
    let painter = ui.painter();
    let round = CornerRadius::same(4);
    let bar = snapped(ui, Rect::from_min_size(pos2(x, top), vec2(width, TRACK)));
    // In a contrast theme a track of `line` is the scale's length: its
    // ground `Canvas`, its edge `GrayText`, on the spare blocks' bar and the
    // temperature's.
    if palette.forced.is_some() && ground == palette.line {
        painter.rect_filled(bar, round, palette.bg);
        crate::look::track_edge(painter, bar, 4.0, palette);
    } else {
        painter.rect_filled(bar, round, ground);
    }
    #[expect(clippy::cast_possible_truncation, reason = "a share of a bar")]
    let filled = width * (share / 100.0) as f32;
    if filled > 0.0 {
        let fill_rect = Rect::from_min_size(bar.min, vec2(filled.min(bar.width()), TRACK));
        painter.rect_filled(fill_rect, round, fill);
    }
    if let Some(limit) = limit {
        #[expect(clippy::cast_possible_truncation, reason = "a share of a bar")]
        let at = x + width * (limit / 100.0) as f32;
        let mark = Rect::from_min_size(pos2(at - 1.0, top), vec2(2.0, TRACK));
        // Clipped by the bar's round ends.
        let mark = mark.intersect(bar);
        // The limit: a mark, `Highlight` in a contrast theme - with a pixel
        // of `Canvas` round it where the bar under it is `Highlight` too.
        painter.rect_filled(mark, CornerRadius::same(1), palette.mark(palette.warn));
        if palette
            .forced
            .is_some_and(|system| fill == system.highlight)
        {
            crate::look::lifted(painter, mark, palette);
        }
    }
}

/// The heading of a block with its remark at the far end: the heading in
/// small semibold capitals, the remark out of them; the heading with its
/// sentence behind it where it has one. Says how tall it came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the heading, its remark, its place and the frame's state"
)]
pub(super) fn sub(
    ui: &Ui,
    id: Id,
    heading: &str,
    says: Option<&str>,
    when: &str,
    x: f32,
    top: f32,
    width: f32,
    palette: &Palette,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    let line = line_height(size::SMALL);
    let heading = Text::new(
        painter,
        &heading.to_uppercase(),
        Face::Semibold,
        size::SMALL,
        0.06 * size::SMALL,
        palette.ink_faint,
    );
    let when = Text::new(
        painter,
        when,
        Face::Body,
        size::SMALL,
        0.0,
        palette.ink_faint,
    );
    let baseline = top + heading.baseline_in(line);
    hint::show(
        ui,
        id.with("sub"),
        &heading,
        x,
        baseline,
        line,
        says,
        palette,
        state,
    );
    when.paint_on_baseline(painter, x + width - when.width(), baseline);
    line + if says.is_some() { 1.0 } else { 0.0 }
}

/// The height of a row of a name and a value over a hairline:
/// padded 3 above and below, the line of `size::TEXT` and the pixel the
/// mono face reaches under it, and the hairline.
pub(super) fn row_height() -> f32 {
    3.0 + line_height(size::TEXT) + 1.0 + 3.0 + 1.0
}

/// The baseline of a row's line under the row's top.
pub(super) fn row_baseline() -> f32 {
    3.0 + baseline_in(Face::Body, size::TEXT, line_height(size::TEXT))
}

/// The hairline under a row from `x`, `width` wide, the row beginning at
/// `top`.
pub(super) fn row_rule(ui: &Ui, x: f32, top: f32, width: f32, palette: &Palette) {
    let rule = Rect::from_min_size(pos2(x, top + row_height() - 1.0), vec2(width, 1.0));
    ui.painter()
        .rect_filled(snapped(ui, rule), CornerRadius::ZERO, palette.line_soft);
}
