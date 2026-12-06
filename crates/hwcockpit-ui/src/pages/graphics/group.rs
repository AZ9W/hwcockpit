// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The frame of one group of a graphics unit's card; and the rows of a name
//! and what stands against it over a hairline, which three of its blocks
//! draw - the coolers, the other readings and the telemetry.
//!
//! A head - the group's colour as a chip where it has one, its glyph where
//! it has one in a card head's size, ink and gap (`pages/overview/head.rs`),
//! its name, the unit and the count as badges, and under them what its parts
//! covered this hour -, and a body: the sentence its picture is read against,
//! then the picture, which the block draws (ADR-0134).
//!
//! **Four rows the groups abreast share**,
//! as the processor's groups share them (`pages/processor/group.rs`): the
//! head's two lines, the sentence and the picture stand at one height in
//! every group of a row. Where no group of the row states a range, the
//! head's one line takes both of its rows and the gap between them with
//! them - measured on 2026-10-31: a head of 39.30 px under the coolers and
//! the other sensors, 59.23 under the engines beside the memory.

use egui::{Color32, CornerRadius, Id, Painter, Rect, Ui, pos2, vec2};

use crate::components::hint;
use crate::components::tag::Tag;
use crate::components::trust_tag::TrustTag;
use crate::components::value_mark::ValueMark;
use crate::look::{Palette, SPACE, size};
use crate::pages::overview::head as card_head;
use crate::shell::State;
use crate::shell::icons::Icon;
use crate::shell::snapped;
use crate::shell::text::{Face, Text, baseline_in, line_height, wrapped};
use crate::words::Words;

/// The head's padding (9 px above and below, 14 px beside) and the gap
/// between its two lines (3 px).
const HEAD_PAD: f32 = 9.0;
pub(super) const SIDE: f32 = SPACE[6];
const HEAD_GAP: f32 = 3.0;

/// The seam between the groups, which the shared rows inherit.
pub(super) const SEAM: f32 = 1.0;

/// The colour's chip: 9 px, a corner of 2.
const CHIP: f32 = 9.0;

/// The gap between the parts of the picture (8 px).
pub(super) const PICTURE_GAP: f32 = SPACE[3];

/// The line of a sentence at `size::SMALL`, 1.5 times its size.
pub(super) fn note_line() -> f32 {
    (size::SMALL * 1.5 * 64.0).floor() / 64.0
}

/// What a group's frame says.
pub(super) struct Frame<'a> {
    pub(super) name: &'a str,
    /// The glyph before its name (asked for on 2026-11-21): the kind's, as
    /// the sensors page draws it, where the group shows one kind of reading.
    pub(super) glyph: Option<Icon>,
    /// The colour of its bars, and of the chip beside its name.
    pub(super) tone: Option<Color32>,
    /// What it is measured in, as the first badge.
    pub(super) unit: Option<&'a str>,
    /// How many parts it lists, as the second.
    pub(super) count: Option<String>,
    /// What its parts covered this hour, as the head's second line.
    pub(super) range: Option<String>,
    /// The sentence over the picture, the legend of a bar's lighter part
    /// behind it.
    pub(super) note: Option<String>,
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

    /// The head's height on these rows, its hairline included: the one line
    /// takes both rows where no group of the row has a second.
    fn head(self) -> f32 {
        let lines = if self.aside > 0.0 {
            self.top + HEAD_GAP + self.aside
        } else {
            self.top
        };
        HEAD_PAD + lines + HEAD_PAD + 1.0
    }

    /// Where the picture begins under the group's top.
    fn picture_top(self) -> f32 {
        self.head() + SEAM + (SPACE[4] - SEAM) + self.note + SEAM + (SPACE[3] - SEAM)
    }

    /// How tall a group comes out on these rows.
    pub(super) fn height(self) -> f32 {
        self.picture_top() + self.picture + SPACE[5]
    }
}

/// The aside's line: the body face with the figures in the mono face, both
/// on one baseline.
fn aside_line() -> (f32, f32) {
    let line = line_height(size::SMALL);
    let body = baseline_in(Face::Body, size::SMALL, line);
    let mono = baseline_in(Face::Mono, size::SMALL, line);
    let above = body.max(mono);
    let below = (line - body).max(line - mono);
    (above + below, above)
}

/// The width the picture is drawn in, inside the body's padding.
pub(super) fn inner(width: f32) -> f32 {
    width - 2.0 * SIDE
}

/// A group's own heights at a width, with its picture's height.
pub(super) fn parts(
    painter: &Painter,
    width: f32,
    frame: &Frame<'_>,
    picture: f32,
    palette: &Palette,
) -> Parts {
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let note = frame.note.as_deref().map_or(0.0, |note| {
        wrapped(
            painter,
            note,
            Face::Body,
            size::SMALL,
            palette.ink_faint,
            inner(width),
            0.0,
        )
        .len() as f32
            * note_line()
    });
    Parts {
        top: line_height(size::HEAD),
        aside: if frame.range.is_some() {
            aside_line().0
        } else {
            0.0
        },
        note,
        picture,
    }
}

/// Draws the frame in `rect` on the rows `parts` of its row of groups; says
/// where its picture begins.
#[expect(
    clippy::too_many_arguments,
    reason = "the frame, its place, its rows and the frame's state"
)]
#[expect(
    clippy::too_many_lines,
    reason = "the head with its name as a heading and region, then the four parts"
)]
pub(super) fn show(
    ui: &Ui,
    id: Id,
    rect: Rect,
    parts: Parts,
    frame: &Frame<'_>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    painter.rect_filled(snapped(ui, rect), 0.0, palette.bg_panel);
    let left = rect.min.x + SIDE;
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
        frame.name,
        Face::Semibold,
        size::HEAD,
        0.0,
        palette.ink,
    );
    let baseline = top + name.baseline_in(name_line);
    let mut x = left;
    if let Some(tone) = frame.tone {
        // In the middle of the line.
        let chip = Rect::from_min_size(pos2(x, top + (name_line - CHIP) / 2.0), vec2(CHIP, CHIP));
        painter.rect_filled(snapped(ui, chip), CornerRadius::same(2), tone);
        x += CHIP + SPACE[4];
    }
    // The glyph before the name, as a card's head draws it.
    if let Some(icon) = frame.glyph {
        x = card_head::glyph(ui, icon, x, top + name_line / 2.0, palette);
    }
    name.paint_on_baseline(painter, x, baseline);
    // The group is a region named by its heading.
    let named = Rect::from_min_size(
        pos2(x, baseline - name.baseline_in(name_line)),
        vec2(name.width(), name_line),
    );
    crate::shell::access::Told::heading(frame.name, 3).at(ui, id.with("heading"), named);
    crate::shell::access::Told::new(egui::Role::Region)
        .named(frame.name)
        .container()
        .keeps_texts()
        .at(ui, id.with("region"), rect);
    x += name.width() + SPACE[4];
    let mut tags = Vec::new();
    if let Some(unit) = frame.unit {
        tags.push(Tag::new(painter, unit, palette.accent, palette.line));
    }
    if let Some(count) = &frame.count {
        tags.push(Tag::plain(painter, count, palette).tabular(painter));
    }
    for (index, tag) in tags.iter().enumerate() {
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
    if let Some(range) = &frame.range {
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
        .paint_on_baseline(
            painter,
            left + said.tabular_width(painter),
            aside_top + above,
        );
    }

    // The body: the sentence, then the picture.
    let mut y = rect.min.y + head + SEAM + (SPACE[4] - SEAM);
    if let Some(note) = &frame.note {
        for text in wrapped(
            painter,
            note,
            Face::Body,
            size::SMALL,
            palette.ink_faint,
            inner(rect.width()),
            0.0,
        ) {
            text.paint_in_line(painter, pos2(left, y), note_line());
            y += note_line();
        }
    }
    rect.min.y + parts.picture_top()
}

/// The sentence over a group's picture, with the legend of a bar's lighter
/// part behind it where the group draws bars (`{note}&nbsp;&middot;
/// {legend}`).
pub(super) fn note_with_legend(note: Option<String>, words: &dyn Words) -> Option<String> {
    note.map(|note| format!("{note}\u{a0}· {}", words.span_legend()))
}

/// One row of a name and what stands against it, over a hairline:
/// the name with the trust's mark after it where it has one,
/// and at the far end the value - a figure in the mono face at
/// `size::DETAIL` or words in the body face - with its sentence behind it
/// where it has one, its unit and the mark of a stale reading.
pub(super) struct Detail {
    pub(super) name: Text,
    pub(super) trust: Option<TrustTag>,
    pub(super) value: Text,
    /// Whether the value is words, in the body face, rather than a figure.
    pub(super) words: bool,
    /// The sentence behind the value.
    pub(super) why: Option<String>,
    pub(super) unit: Option<Text>,
    pub(super) stale: Option<ValueMark>,
}

/// A row's padding above and below (5 px and 6 px), and the gap between the
/// name and the value (14 px) and between the name and its mark (6 px).
const DETAIL_TOP: f32 = 5.0;
const DETAIL_BOTTOM: f32 = SPACE[2];
const DETAIL_APART: f32 = SPACE[6];
const MARK_GAP: f32 = SPACE[2];

impl Detail {
    /// A name and a figure in the mono face at `size::DETAIL`.
    pub(super) fn figure(painter: &Painter, name: &str, figure: &str, palette: &Palette) -> Self {
        Self {
            name: Text::new(
                painter,
                name,
                Face::Body,
                size::BODY,
                0.0,
                palette.ink_faint,
            ),
            trust: None,
            value: Text::new(painter, figure, Face::Mono, size::DETAIL, 0.0, palette.ink),
            words: false,
            why: None,
            unit: None,
            stale: None,
        }
    }

    /// A name and words in the body face, in the second ink.
    pub(super) fn words(painter: &Painter, name: &str, said: &str, palette: &Palette) -> Self {
        Self {
            value: Text::new(painter, said, Face::Body, size::BODY, 0.0, palette.ink_dim),
            words: true,
            ..Self::figure(painter, name, "", palette)
        }
    }

    /// The same with a unit after the figure, in the body face at
    /// `size::SMALL`.
    pub(super) fn with_unit(mut self, painter: &Painter, unit: &str, palette: &Palette) -> Self {
        if !unit.is_empty() {
            self.unit = Some(Text::new(
                painter,
                unit,
                Face::Body,
                size::SMALL,
                0.0,
                palette.ink_faint,
            ));
        }
        self
    }

    /// The width of the white space between the figure and its unit: one
    /// character of the value's face.
    fn blank(&self, painter: &Painter) -> f32 {
        if self.words {
            Text::new(painter, "0", Face::Body, size::BODY, 0.0, Color32::BLACK).width() / 2.0
        } else {
            Text::new(painter, "0", Face::Mono, size::DETAIL, 0.0, Color32::BLACK).width()
        }
    }

    /// How far the row reaches over and under its baseline.
    fn reach(&self) -> (f32, f32) {
        let body = line_height(size::BODY);
        let name_above = baseline_in(Face::Body, size::BODY, body);
        let mut above = name_above;
        let mut below = body - name_above;
        let (face, value_size) = if self.words {
            (Face::Body, size::BODY)
        } else {
            (Face::Mono, size::DETAIL)
        };
        let line = line_height(value_size);
        let value_above = baseline_in(face, value_size, line);
        // A value with a sentence behind it: its mark's dotted edge a pixel
        // under its line.
        let tip = if self.why.is_some() { 1.0 } else { 0.0 };
        above = above.max(value_above);
        below = below.max(line - value_above + tip);
        for (mark_above, mark_below) in [
            self.trust
                .as_ref()
                .map(|mark| (mark.baseline(), mark.height() - mark.baseline())),
            self.stale
                .as_ref()
                .map(|mark| (mark.baseline(), mark.height() - mark.baseline())),
        ]
        .into_iter()
        .flatten()
        {
            above = above.max(mark_above);
            below = below.max(mark_below);
        }
        (above, below)
    }

    /// How wide the value is, with its unit and its mark.
    fn value_width(&self, painter: &Painter) -> f32 {
        let blank = self.blank(painter);
        self.value.tabular_width(painter)
            + self.unit.as_ref().map_or(0.0, |unit| blank + unit.width())
            + self.stale.as_ref().map_or(0.0, |mark| blank + mark.width())
    }

    /// How wide the name is, with its mark.
    fn name_width(&self, painter: &Painter) -> f32 {
        self.name.tabular_width(painter)
            + self
                .trust
                .as_ref()
                .map_or(0.0, |mark| MARK_GAP + mark.width())
    }

    /// Whether the value goes on a line of its own under the name.
    fn wraps(&self, painter: &Painter, width: f32) -> bool {
        self.name_width(painter) + DETAIL_APART + self.value_width(painter) > width + 0.01
    }

    /// How tall the row comes out at a width, its padding and hairline
    /// included unless it is the last of a list that leaves them off.
    pub(super) fn height(&self, painter: &Painter, width: f32, closed: bool) -> f32 {
        let (above, below) = self.reach();
        let content = if self.wraps(painter, width) {
            2.0 * (above + below) + SPACE[0]
        } else {
            above + below
        };
        if closed {
            DETAIL_TOP + content
        } else {
            DETAIL_TOP + content + DETAIL_BOTTOM + 1.0
        }
    }

    /// Draws the row from `top` across `width`; says how tall it came out.
    #[expect(
        clippy::too_many_arguments,
        reason = "the row's place, how it ends and the frame's state"
    )]
    pub(super) fn show(
        &self,
        ui: &Ui,
        id: Id,
        left: f32,
        top: f32,
        width: f32,
        closed: bool,
        palette: &Palette,
        state: &mut State,
    ) -> f32 {
        let painter = ui.painter();
        let (above, below) = self.reach();
        let baseline = top + DETAIL_TOP + above;
        self.name.paint_on_baseline(painter, left, baseline);
        if let Some(mark) = &self.trust {
            mark.show(
                ui,
                id.with("trust"),
                pos2(
                    left + self.name.tabular_width(painter) + MARK_GAP,
                    baseline - mark.baseline(),
                ),
                palette,
                state,
            );
        }
        let wraps = self.wraps(painter, width);
        let (mut x, value_baseline) = if wraps {
            (left, baseline + below + SPACE[0] + above)
        } else {
            (left + width - self.value_width(painter), baseline)
        };
        let line = line_height(if self.words { size::BODY } else { size::DETAIL });
        hint::show(
            ui,
            id.with("value"),
            &self.value,
            x,
            value_baseline,
            line,
            self.why.as_deref(),
            palette,
            state,
        );
        x += self.value.tabular_width(painter);
        let blank = self.blank(painter);
        if let Some(unit) = &self.unit {
            x += blank;
            unit.paint_on_baseline(painter, x, value_baseline);
            x += unit.width();
        }
        if let Some(mark) = &self.stale {
            x += blank;
            mark.show(
                ui,
                id.with("stale"),
                pos2(x, value_baseline - mark.baseline()),
                palette,
                state,
            );
        }
        let height = self.height(painter, width, closed);
        if !closed {
            painter.rect_filled(
                snapped(
                    ui,
                    Rect::from_min_size(pos2(left, top + height - 1.0), vec2(width, 1.0)),
                ),
                0.0,
                palette.line_soft,
            );
        }
        height
    }
}
