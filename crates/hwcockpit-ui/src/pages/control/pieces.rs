// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A line of words and marks laid out as a wrapping row on a common
//! baseline with a gap: the line under a box's name in the picture, the
//! name of an output's row with its badges, the marks of an opened row.
//! Each piece knows how wide it is and how far it reaches over
//! and under its baseline; the pieces flow into as many lines as the width
//! asks, each line as tall as its tallest piece.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{Color32, Id, Painter, Ui, pos2};

use crate::components::hint;
use crate::components::tag::Tag;
use crate::components::trust_tag::TrustTag;
use crate::components::value_mark::ValueMark;
use crate::look::Palette;
use crate::shell::State;
use crate::shell::text::{Face, Text, line_height};

/// One piece of a line.
pub(super) enum Piece {
    /// Words in a line box, with a sentence behind them where there is one.
    Words(Text, f32, Option<String>),
    /// A word in a frame, with its sentence.
    Tag(Tag, Option<String>),
    Trust(TrustTag),
    Mark(ValueMark),
    /// Words after room of `lead` in a box reaching `above` over their
    /// baseline and `below` under it: a row's name in its button, the
    /// chevron before it and the button as tall as a target.
    Lead {
        text: Text,
        lead: f32,
        above: f32,
        below: f32,
    },
    /// A word in a frame in a line box of its own (in the line of the
    /// body's type): reaching at least `above` and `below`.
    Raised(Tag, Option<String>, f32, f32),
}

impl Piece {
    /// Words of `size` in `ink`, in the line a line height of 1.45 gives them.
    pub(super) fn words(
        painter: &Painter,
        said: &str,
        face: Face,
        size: f32,
        ink: Color32,
        says: Option<String>,
    ) -> Self {
        Self::Words(
            Text::new(painter, said, face, size, 0.0, ink),
            line_height(size),
            says,
        )
    }

    fn width(&self) -> f32 {
        match self {
            Self::Words(text, ..) => text.width(),
            Self::Tag(tag, _) | Self::Raised(tag, ..) => tag.width(),
            Self::Trust(tag) => tag.width(),
            Self::Mark(mark) => mark.width(),
            Self::Lead { text, lead, .. } => lead + text.width(),
        }
    }

    /// How far it reaches over its baseline and under it.
    fn reach(&self) -> (f32, f32) {
        match self {
            Self::Words(text, line, says) => {
                let above = text.baseline_in(*line);
                (above, line - above + if says.is_some() { 1.0 } else { 0.0 })
            }
            // A word with a sentence behind it reaches a pixel lower: its
            // dotted line.
            Self::Tag(tag, says) => (
                tag.baseline(),
                tag.height() - tag.baseline() + if says.is_some() { 1.0 } else { 0.0 },
            ),
            Self::Trust(tag) => (tag.baseline(), tag.height() - tag.baseline() + 1.0),
            Self::Mark(mark) => (mark.baseline(), mark.height() - mark.baseline() + 1.0),
            Self::Lead { above, below, .. } => (*above, *below),
            Self::Raised(tag, says, above, below) => (
                tag.baseline().max(*above),
                (tag.height() - tag.baseline() + if says.is_some() { 1.0 } else { 0.0 })
                    .max(*below),
            ),
        }
    }
}

/// The pieces laid out: each one's left edge and baseline, and the height.
pub(super) struct Laid {
    pub(super) places: Vec<(f32, f32)>,
    pub(super) height: f32,
}

/// Lays `pieces` out from `left` and `top` in `width`, `gap.0` across and
/// `gap.1` between lines.
pub(super) fn lay(pieces: &[Piece], left: f32, top: f32, width: f32, gap: (f32, f32)) -> Laid {
    let mut lines: Vec<Vec<usize>> = Vec::new();
    let mut x = 0.0;
    for (index, piece) in pieces.iter().enumerate() {
        let wide = piece.width();
        match lines.last_mut() {
            Some(line) if x + gap.0 + wide <= width + 0.01 => {
                line.push(index);
                x += gap.0 + wide;
            }
            _ => {
                lines.push(vec![index]);
                x = wide;
            }
        }
    }
    let mut places = vec![(0.0, 0.0); pieces.len()];
    let mut y = top;
    for (number, line) in lines.iter().enumerate() {
        if number > 0 {
            y += gap.1;
        }
        let above = line
            .iter()
            .map(|at| pieces[*at].reach().0)
            .fold(0.0, f32::max);
        let below = line
            .iter()
            .map(|at| pieces[*at].reach().1)
            .fold(0.0, f32::max);
        let mut x = left;
        for (place, at) in line.iter().enumerate() {
            if place > 0 {
                x += gap.0;
            }
            places[*at] = (x, y + above);
            x += pieces[*at].width();
        }
        y += above + below;
    }
    Laid {
        places,
        height: y - top,
    }
}

/// Draws the pieces where [`lay`] put them.
pub(super) fn paint(
    ui: &Ui,
    id: Id,
    pieces: &[Piece],
    laid: &Laid,
    palette: &Palette,
    state: &mut State,
) {
    for (index, (piece, (x, baseline))) in pieces.iter().zip(&laid.places).enumerate() {
        let id = id.with(index);
        match piece {
            Piece::Words(text, line, says) => {
                hint::show(
                    ui,
                    id,
                    text,
                    *x,
                    *baseline,
                    *line,
                    says.as_deref(),
                    palette,
                    state,
                );
            }
            Piece::Tag(tag, says) | Piece::Raised(tag, says, ..) => {
                tag.show(
                    ui,
                    id,
                    pos2(*x, baseline - tag.baseline()),
                    says.as_deref(),
                    palette,
                    state,
                );
            }
            Piece::Trust(tag) => {
                tag.show(ui, id, pos2(*x, baseline - tag.baseline()), palette, state);
            }
            Piece::Mark(mark) => {
                mark.show(ui, id, pos2(*x, baseline - mark.baseline()), palette, state);
            }
            Piece::Lead { text, lead, .. } => {
                text.paint_on_baseline(ui.painter(), x + lead, *baseline);
            }
        }
    }
}
