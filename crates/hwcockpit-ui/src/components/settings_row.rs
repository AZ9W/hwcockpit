// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A row of a settings card, with its sentences - the name and what it
//! means at one side, the control at the other, and under the control why it
//! cannot be used where it cannot.
//!
//! **The row**: padded 12 and 14, a hairline of `line_soft` over every row
//! after the first. **The words**: the name at the body's size in the full
//! ink, with the quiet word beside it for what holds when nobody chose (the
//! tag 8 px after it, in the middle of the line); the sentences under it at
//! `size::TEXT` in `ink_dim`, each 4 px under the one before - or in `warn`
//! where the setting does not decide right now. **The control**: beside
//! the words, which take the rest less 20 px, where the row is as wide as
//! 24 em of the body, 20 and 300; under the words, 12 px lower and as wide
//! as the row, where it is not - its control then no wider than 300. The
//! sentences under the control 6 px under it, each 6 px under the one
//! before.
//!
//! **Three shapes of the control's column** ([`Shape`]): 300 px beside the
//! words (the plain shape, and a list beside the button that applies it -
//! [`paired`]); or as wide as the control and the sentences under it ask,
//! up to 300, the control at the column's right end - and under the words
//! at their left edge. With `foot`, the column stands level with the end of
//! the words rather than their top.
//!
//! The control is the caller's: [`lay`] says where it goes and how tall the
//! row came out, the caller draws the control there, and [`paint`] draws
//! the words.

use egui::{Color32, Pos2, Rect, Ui, pos2, vec2};

use crate::components::tag::Tag;
use crate::look::{Palette, SPACE, size};
use crate::shell::snapped;
use crate::shell::text::{Face, Text, line_height, wrapped};

/// The row's padding above and below (12 px) and beside (14 px).
const PAD_Y: f32 = SPACE[5];
const PAD_X: f32 = SPACE[6];

/// The gap between the words and the control beside them.
const COLUMN_GAP: f32 = 20.0;

/// The control's width beside the words, and its widest under them.
pub(crate) const CONTROL: f32 = 300.0;

/// The words' least width beside the control: 24 em of the body.
const WORDS_LEAST: f32 = 24.0 * size::BODY;

/// The gap between a list and the button that applies it (8 px).
pub(crate) const PAIRED_GAP: f32 = SPACE[3];

/// The ink a sentence is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ink {
    /// `ink_dim`, a sentence to be read.
    Dim,
    /// `warn`, a setting something else decides right now.
    Warn,
    /// `bad`, what the service found wrong with a value.
    Bad,
}

/// A sentence under the name or under the control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Hint<'a> {
    pub(crate) says: &'a str,
    pub(crate) ink: Ink,
    /// With the mark of a warning before it, an em of its type on the
    /// line's baseline (0.14 em below it), a space after it.
    pub(crate) marked: bool,
}

impl<'a> Hint<'a> {
    /// A sentence in the dimmer ink.
    pub(crate) const fn of(says: &'a str) -> Self {
        Self {
            says,
            ink: Ink::Dim,
            marked: false,
        }
    }

    /// A sentence in the colour of caution with the mark before it, for a
    /// setting something else decides right now (`overridden`).
    pub(crate) const fn overridden(says: &'a str) -> Self {
        Self {
            says,
            ink: Ink::Warn,
            marked: true,
        }
    }

    /// What the service found wrong, in the colour of a refusal; with the
    /// mark of a warning where the card puts one before it
    /// (the emergency rule's finding has one, the approved accounts'
    /// answer to a name has none).
    pub(crate) const fn finding(says: &'a str, marked: bool) -> Self {
        Self {
            says,
            ink: Ink::Bad,
            marked,
        }
    }

    fn colour(&self, palette: &Palette) -> Color32 {
        match self.ink {
            Ink::Dim => palette.ink_dim,
            Ink::Warn => palette.warn,
            Ink::Bad => palette.bad,
        }
    }
}

/// What a row says.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Words<'a> {
    pub(crate) label: &'a str,
    /// The quiet word beside the name, where there is one.
    pub(crate) tag: Option<&'a str>,
    /// The sentences under the name.
    pub(crate) about: &'a [Hint<'a>],
    /// The sentence under the control, where it cannot be used.
    pub(crate) below: Option<&'a str>,
    /// How tall what the caller draws under the sentences in the words'
    /// column stands, 4 px under them - the detailed report's ticks;
    /// nought for nothing.
    pub(crate) more: f32,
}

/// How wide the control's column stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Shape {
    /// 300 px beside the words - a row of [`paired`] controls among them.
    Full,
    /// As wide as the control - this wide - and the sentences under it,
    /// up to 300, the control at its right end; level with the
    /// end of the words where `foot`.
    Single { width: f32, foot: bool },
}

/// A row laid out.
pub(crate) struct Laid {
    /// The hairline over it, where it is not the first.
    rule: Option<Rect>,
    label: (Text, Pos2),
    tag: Option<(Tag, Pos2)>,
    lines: Vec<(Text, Pos2)>,
    /// The marks before the marked sentences, by where they stand, and in
    /// which colour.
    marks: Vec<(Pos2, Color32)>,
    /// Where the control goes.
    pub(crate) control: Rect,
    /// Where the caller's own content under the sentences goes, where the
    /// row has room for some ([`Words::more`]).
    pub(crate) more: Option<Pos2>,
    /// How tall the row is, its hairline included.
    pub(crate) height: f32,
    /// Where the row's parts stand, for the probes of the settings' rows
    /// ([`rows`]).
    #[cfg(test)]
    #[cfg(feature = "mock")]
    noted: rows::Row,
}

/// The mark's room before a marked sentence: an em of its type and a space.
fn lead(painter: &egui::Painter) -> f32 {
    size::TEXT
        + Text::new(
            painter,
            " ",
            Face::Body,
            size::TEXT,
            0.0,
            Color32::PLACEHOLDER,
        )
        .width()
}

/// How wide a sentence stands unbroken, its mark included: what it asks of
/// a column that is as wide as its content (`max-content`).
fn unbroken(painter: &egui::Painter, hint: &Hint<'_>) -> f32 {
    let text = Text::new(
        painter,
        hint.says,
        Face::Body,
        size::TEXT,
        0.0,
        Color32::PLACEHOLDER,
    );
    text.width() + if hint.marked { lead(painter) } else { 0.0 }
}

/// Lays sentences out from `left` and `top` in lines of `width`, each
/// `gap` under the one before; says where they end.
#[expect(
    clippy::too_many_arguments,
    reason = "where the sentences go, how far apart, and where they are kept"
)]
fn sentences(
    painter: &egui::Painter,
    hints: &[Hint<'_>],
    left: f32,
    top: f32,
    width: f32,
    gap: f32,
    palette: &Palette,
    lines: &mut Vec<(Text, Pos2)>,
    marks: &mut Vec<(Pos2, Color32)>,
) -> f32 {
    let line = line_height(size::TEXT);
    let lead = lead(painter);
    let mut y = top;
    for (index, hint) in hints.iter().enumerate() {
        if index > 0 {
            y += gap;
        }
        let ink = hint.colour(palette);
        let first = if hint.marked {
            let baseline = y + crate::shell::text::baseline_in(Face::Body, size::TEXT, line);
            marks.push((pos2(left, baseline + 0.14 * size::TEXT - size::TEXT), ink));
            lead
        } else {
            0.0
        };
        for (at, text) in wrapped(
            painter,
            hint.says,
            Face::Body,
            size::TEXT,
            ink,
            width,
            first,
        )
        .into_iter()
        .enumerate()
        {
            let x = if at == 0 { left + first } else { left };
            lines.push((text, pos2(x, y)));
            y += line;
        }
    }
    y
}

/// Lays a row out from `left` and `top`, `width` wide - the card's inside
/// -, with a control `control_height` tall in a column of 300; `first`
/// where no row stands over it.
#[expect(
    clippy::too_many_arguments,
    reason = "its place, its words and its control's height"
)]
pub(crate) fn lay(
    ui: &Ui,
    left: f32,
    top: f32,
    width: f32,
    first: bool,
    words: &Words<'_>,
    control_height: f32,
    palette: &Palette,
) -> Laid {
    let below: Vec<Hint<'_>> = words.below.map(Hint::of).into_iter().collect();
    lay_shaped(
        ui,
        left,
        top,
        width,
        first,
        &words.label_only(),
        &below,
        Shape::Full,
        control_height,
        palette,
    )
}

impl Words<'_> {
    /// The same without the sentence under the control, for
    /// [`lay_shaped`], which takes those apart.
    fn label_only(&self) -> Self {
        Self {
            below: None,
            ..*self
        }
    }
}

/// How wide the words' column of a row `width` wide stands beside a single
/// control `control` wide with nothing under it (`Shape::Single`): what the
/// caller's own content under the sentences is laid out in.
pub(crate) fn words_width(width: f32, control: f32) -> f32 {
    let inner = width - 2.0 * PAD_X;
    if inner >= WORDS_LEAST + COLUMN_GAP + CONTROL {
        inner - COLUMN_GAP - control.min(CONTROL)
    } else {
        inner
    }
}

/// Lays a row out in a [`Shape`], with every sentence `below` the control
/// - the reasons, a reading, a finding.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "its place, its words, its control's column and height; the words and the column laid out in one"
)]
pub(crate) fn lay_shaped(
    ui: &Ui,
    left: f32,
    top: f32,
    width: f32,
    first: bool,
    words: &Words<'_>,
    below: &[Hint<'_>],
    shape: Shape,
    control_height: f32,
    palette: &Palette,
) -> Laid {
    let painter = ui.painter();
    let rule = (!first).then(|| Rect::from_min_size(pos2(left, top), vec2(width, 1.0)));
    let top = if first { top } else { top + 1.0 };
    let inner_left = left + PAD_X;
    let inner = width - 2.0 * PAD_X;
    let beside = inner >= WORDS_LEAST + COLUMN_GAP + CONTROL;
    // The control's column beside the words: 300, or as wide as the control
    // and the sentences under it ask, up to 300.
    let (column, control_width, foot) = match shape {
        Shape::Full => (CONTROL, CONTROL, false),
        Shape::Single { width, foot } => {
            let asked = below
                .iter()
                .map(|hint| unbroken(painter, hint))
                .fold(width, f32::max);
            (asked.min(CONTROL), width.min(CONTROL), foot)
        }
    };
    let words_width = if beside {
        inner - COLUMN_GAP - column
    } else {
        inner
    };
    let mut y = top + PAD_Y;
    // The name and its tag in the middle of the line.
    let body = line_height(size::BODY);
    let label = Text::new(
        painter,
        words.label,
        Face::Body,
        size::BODY,
        0.0,
        palette.ink,
    );
    let tag = words.tag.map(|word| {
        let tag = Tag::plain(painter, word, palette);
        let at = pos2(
            inner_left + label.width() + SPACE[3],
            y + (body - tag.height()) / 2.0,
        );
        (tag, at)
    });
    let label = (label, pos2(inner_left, y));
    y += body;
    let mut lines = Vec::new();
    let mut marks = Vec::new();
    if !words.about.is_empty() {
        y = sentences(
            painter,
            words.about,
            inner_left,
            y + SPACE[1],
            words_width,
            SPACE[1],
            palette,
            &mut lines,
            &mut marks,
        );
    }
    let more = (words.more > 0.0).then(|| {
        let at = pos2(inner_left, y + SPACE[1]);
        y = at.y + words.more;
        at
    });
    let words_bottom = y;
    // How tall the column is: the control, and the sentences under it.
    let line = line_height(size::TEXT);
    let sentences_height = |column: f32| -> f32 {
        below
            .iter()
            .map(|hint| {
                let first = if hint.marked { lead(painter) } else { 0.0 };
                #[expect(clippy::cast_precision_loss, reason = "a few lines")]
                let count = wrapped(
                    painter,
                    hint.says,
                    Face::Body,
                    size::TEXT,
                    Color32::PLACEHOLDER,
                    column,
                    first,
                )
                .len() as f32;
                SPACE[2] + count * line
            })
            .sum()
    };
    let (column_left, control_left, control_top, column_width) = if beside {
        let column_left = inner_left + inner - column;
        let control_left = match shape {
            Shape::Full => column_left,
            Shape::Single { .. } => inner_left + inner - control_width,
        };
        let column_height = control_height + sentences_height(column);
        let control_top = if foot {
            top + PAD_Y + (words_bottom - top - PAD_Y).max(column_height) - column_height
        } else {
            top + PAD_Y
        };
        (column_left, control_left, control_top, column)
    } else {
        let control_top = words_bottom + SPACE[5];
        (inner_left, inner_left, control_top, inner)
    };
    let control = Rect::from_min_size(
        pos2(control_left, control_top),
        vec2(
            if beside {
                control_width
            } else {
                control_width.min(inner)
            },
            control_height,
        ),
    );
    let mut bottom = control.max.y;
    if !below.is_empty() {
        bottom = sentences(
            painter,
            below,
            column_left,
            bottom + SPACE[2],
            column_width,
            SPACE[2],
            palette,
            &mut lines,
            &mut marks,
        );
    }
    let bottom = bottom.max(words_bottom) + PAD_Y;
    Laid {
        rule,
        #[cfg(test)]
        #[cfg(feature = "mock")]
        noted: rows::Row {
            label: label.0.text().to_owned(),
            words: Rect::from_min_max(label.1, pos2(inner_left + words_width, words_bottom)),
            right: inner_left + inner,
            column: Rect::from_min_max(
                pos2(column_left, control.min.y),
                pos2(column_left + column_width, bottom - PAD_Y),
            ),
            control,
        },
        label,
        tag,
        lines,
        marks,
        control,
        more,
        height: bottom - (if first { top } else { top - 1.0 }),
    }
}

/// Lays sentences out from `left` and `top` in lines of `width`, each
/// 4 px under the one before, and draws them: a card's sentences outside a
/// row (the emergency rule's and the approved accounts'). Says where they
/// end.
pub(crate) fn paint_sentences(
    ui: &Ui,
    hints: &[Hint<'_>],
    left: f32,
    top: f32,
    width: f32,
    palette: &Palette,
) -> f32 {
    let mut lines = Vec::new();
    let mut marks = Vec::new();
    let bottom = sentences(
        ui.painter(),
        hints,
        left,
        top,
        width,
        SPACE[1],
        palette,
        &mut lines,
        &mut marks,
    );
    let painter = ui.painter();
    for (text, at) in &lines {
        text.paint_in_line(painter, *at, line_height(size::TEXT));
    }
    for (at, colour) in &marks {
        crate::shell::icons::paint(
            ui,
            crate::shell::icons::Icon::Warning,
            Rect::from_min_size(*at, vec2(size::TEXT, size::TEXT)),
            *colour,
        );
    }
    bottom
}

impl Laid {
    /// The box of the row's name: where a press on the label of a control
    /// lands.
    pub(crate) fn label_box(&self) -> Rect {
        let (label, at) = &self.label;
        Rect::from_min_size(*at, vec2(label.width(), line_height(size::BODY)))
    }
}

/// Draws a row's words and the hairline over it.
pub(crate) fn paint(ui: &Ui, laid: &Laid, palette: &Palette) {
    #[cfg(test)]
    #[cfg(feature = "mock")]
    rows::note(&laid.noted);
    let painter = ui.painter();
    if let Some(rule) = laid.rule {
        painter.rect_filled(snapped(ui, rule), 0.0, palette.line_soft);
    }
    let (label, at) = &laid.label;
    label.paint_in_line(painter, *at, line_height(size::BODY));
    if let Some((tag, at)) = &laid.tag {
        tag.paint(painter, *at);
    }
    for (text, at) in &laid.lines {
        text.paint_in_line(painter, *at, line_height(size::TEXT));
    }
    for (at, colour) in &laid.marks {
        crate::shell::icons::paint(
            ui,
            crate::shell::icons::Icon::Warning,
            Rect::from_min_size(*at, vec2(size::TEXT, size::TEXT)),
            *colour,
        );
    }
}

/// The list and the button beside it in a control of `paired` controls: the
/// list takes what the button leaves, the two in the middle of the row.
/// Says the list's box and the button's top left.
pub(crate) fn paired(control: Rect, list_height: f32, button: egui::Vec2) -> (Rect, Pos2) {
    let tall = control.height();
    let list_width = (control.width() - PAIRED_GAP - button.x).max(0.0);
    let list = Rect::from_min_size(
        pos2(control.min.x, control.min.y + (tall - list_height) / 2.0),
        vec2(list_width, list_height),
    );
    let at = pos2(
        control.min.x + list_width + PAIRED_GAP,
        control.min.y + (tall - button.y) / 2.0,
    );
    (list, at)
}

/// The rows [`paint`] drew, each with where its parts stand, for the probes
/// of the settings' rows (`testing/sweeps/rows.rs`): what stands in a row's
/// control column is what a person presses, and nothing painted says which
/// column a control stands in, so the row says it. Kept per thread, as every test draws its
/// window on its own.
#[cfg(test)]
#[cfg(feature = "mock")]
pub(crate) mod rows {
    use std::cell::RefCell;

    use egui::Rect;

    /// One row as it was laid out.
    #[derive(Debug, Clone, PartialEq)]
    pub(crate) struct Row {
        /// Its name.
        pub(crate) label: String,
        /// The words' column, from where the name begins to where the last
        /// sentence under it ends.
        pub(crate) words: Rect,
        /// The right edge of the row's content box.
        pub(crate) right: f32,
        /// The control's column, from the control's top to the last
        /// sentence under it.
        pub(crate) column: Rect,
        /// Where the control was laid.
        pub(crate) control: Rect,
    }

    thread_local! {
        static NOTED: RefCell<Vec<Row>> = const { RefCell::new(Vec::new()) };
    }

    pub(super) fn note(row: &Row) {
        NOTED.with_borrow_mut(|noted| noted.push(row.clone()));
    }

    /// Every row drawn on this thread since this was last asked.
    pub(crate) fn take() -> Vec<Row> {
        NOTED.with_borrow_mut(std::mem::take)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Measured on 2026-10-31: the start type's
    /// row in a card of 482.5 px - its words over a list of 300, 12 under
    /// them -, and the level's in a card of the page's whole width.
    #[test]
    fn the_control_stands_beside_the_words_only_where_both_fit() {
        let ctx = crate::charts::testing::context();
        crate::charts::testing::frame(&ctx, 0.0, Vec::new(), |ui| {
            let palette = crate::look::DARK;
            let hints = [Hint::of("Ein Satz.")];
            let words = Words {
                label: "Starttyp",
                tag: None,
                about: &hints,
                below: None,
                more: 0.0,
            };
            let narrow = lay(ui, 233.0, 225.58, 480.5, true, &words, 31.0, &palette);
            assert!((narrow.control.min.x - 247.0).abs() < 0.01);
            assert!((narrow.control.width() - 300.0).abs() < 0.01);
            let words_bottom =
                225.58 + 12.0 + line_height(size::BODY) + 4.0 + line_height(size::TEXT);
            assert!((narrow.control.min.y - (words_bottom + 12.0)).abs() < 0.01);
            assert!((narrow.height - (narrow.control.max.y + 12.0 - 225.58)).abs() < 0.01);
            let wide = lay(ui, 233.0, 225.58, 975.0, false, &words, 31.0, &palette);
            assert!((wide.control.min.x - (233.0 + 975.0 - 14.0 - 300.0)).abs() < 0.01);
            assert!((wide.control.min.y - (226.58 + 12.0)).abs() < 0.01);
        });
    }

    /// The settings page's rows in a card of 975 px, measured in the mock
    /// on 2026-10-31: the theme's three buttons, 169.38 wide, end at the
    /// row's right edge with the words 757.63 wide beside them; the exit's
    /// field with its reading under it widens its column to the reading's
    /// 183.27 and stands at its right end, the row 68.39 high.
    #[test]
    fn a_single_control_ends_at_the_row_s_edge_and_widens_for_its_sentences() {
        let ctx = crate::charts::testing::context();
        crate::charts::testing::frame(&ctx, 0.0, Vec::new(), |ui| {
            let palette = crate::look::DARK;
            let hints = [Hint::of("Ein Satz.")];
            let words = Words {
                label: "Thema",
                tag: None,
                about: &hints,
                below: None,
                more: 0.0,
            };
            let theme = lay_shaped(
                ui,
                233.0,
                188.53,
                975.0,
                true,
                &words,
                &[],
                Shape::Single {
                    width: 169.38,
                    foot: false,
                },
                25.39,
                &palette,
            );
            assert!((theme.control.min.x - 1024.62).abs() < 0.01);
            assert!((theme.control.min.y - 200.53).abs() < 0.01);
            assert!((theme.height - 65.69).abs() < 0.01, "{}", theme.height);
            let reading = [Hint::of("unter dem Eintritt, also unter 95 °C")];
            let exit = lay_shaped(
                ui,
                233.0,
                818.98,
                975.0,
                false,
                &words,
                &reading,
                Shape::Single {
                    width: 89.39,
                    foot: false,
                },
                20.0,
                &palette,
            );
            assert!((exit.control.min.x - 1104.61).abs() < 0.01);
            assert!((exit.height - 68.39).abs() < 0.05, "{}", exit.height);
        });
    }
}
