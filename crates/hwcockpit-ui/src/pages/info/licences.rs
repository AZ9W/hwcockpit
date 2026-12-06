// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Under which licences: the card "Lizenzen" of the info page (ADR-0095).
//!
//! An obligation and not a courtesy: HardwareCockpit's own licence first, then the
//! posts of `THIRD-PARTY-NOTICES` with what each of them *is* - shipped,
//! required, ported, or facts -, then the generated list of every package
//! (`third-party.md`, which the build writes; the page names it and does not
//! read it), and the sentence that says why none of this is a link. The
//! posts are the catalogue's (`info_notices`), held against the file by
//! `the_licences_are_the_posts_of_the_notices` below.
//!
//! **Every post says all four things**: its name, its licence as the badge in
//! the accent, what it is, and its sentence. From 800 px of the list's own
//! width four columns, the first three as wide as their longest entry with
//! 16 px between them and the sentence taking the rest; narrower, each
//! post is a line of its three short facts with its sentence under it.
//!
//! Measured on 2026-11-01 at 1240 by 1900: the
//! two sentences 10 under the head and 10 apart, the posts 10 under them, a
//! post 34.30 high - 6 above, 7 and a hairline below, its row of the body's
//! line -, the columns 240.27, 86.52 and 188.77 wide with 16 between them;
//! the two closing sentences 10 under the posts and 6 apart.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{Pos2, Ui, pos2};

use crate::components::tag::Tag;
use crate::look::{Palette, SPACE, size};
use crate::shell::snapped;
use crate::shell::text::{Face, Text, baseline_in, line_height, wrapped};
use crate::words::{Notice, Words};

use super::link::sentence;

/// From how wide a list the posts stand in four columns.
const COLUMNS_FROM: f32 = 800.0;

/// One post, its parts laid out.
struct Post {
    name: Text,
    licence: Tag,
    kind: Text,
}

fn post(ui: &Ui, notice: &Notice, palette: &Palette) -> Post {
    let painter = ui.painter();
    Post {
        name: Text::new(
            painter,
            notice.name,
            Face::Semibold,
            size::TEXT,
            0.0,
            palette.ink,
        ),
        licence: Tag::new(painter, notice.licence, palette.accent, palette.line).inline(),
        kind: Text::new(
            painter,
            notice.kind,
            Face::Body,
            size::TEXT,
            0.0,
            palette.ink_faint,
        ),
    }
}

/// Draws the card's body from `left` and `top` inside its edge, `width`
/// wide; says where it ends.
#[expect(
    clippy::too_many_lines,
    reason = "the card's sentences and posts in the document's order"
)]
pub(super) fn body(
    ui: &Ui,
    left: f32,
    top: f32,
    width: f32,
    words: &dyn Words,
    palette: &Palette,
) -> f32 {
    let painter = ui.painter().clone();
    let x = left + SPACE[6];
    let inner = width - 2.0 * SPACE[6];
    let mut y = top + SPACE[4];
    y = sentence(ui, words.info_own_licence(), x, y, inner, palette) + SPACE[4];
    y = sentence(ui, words.info_notices_lede(), x, y, inner, palette) + SPACE[4];

    let notices = words.info_notices();
    let posts: Vec<Post> = notices
        .iter()
        .map(|notice| post(ui, notice, palette))
        .collect();
    let text_line = line_height(size::TEXT);
    let text_above = baseline_in(Face::Body, size::TEXT, text_line);
    let note_line = line_height(size::NOTE);
    let note_above = baseline_in(Face::Body, size::NOTE, note_line);
    // The licence's span carries the body's line round its badge.
    let span_line = line_height(size::BODY);
    let span_above = baseline_in(Face::Body, size::BODY, span_line);
    let gap = SPACE[7];
    let count = posts.len();
    if inner >= COLUMNS_FROM {
        let first = posts
            .iter()
            .map(|post| post.name.width())
            .fold(0.0, f32::max);
        let second = posts
            .iter()
            .map(|post| post.licence.width())
            .fold(0.0, f32::max);
        let third = posts
            .iter()
            .map(|post| post.kind.width())
            .fold(0.0, f32::max);
        let lefts = [
            x,
            x + first + gap,
            x + first + gap + second + gap,
            x + first + gap + second + gap + third + gap,
        ];
        let note_width = (x + inner - lefts[3]).max(0.0);
        for (at, (post, notice)) in posts.iter().zip(notices).enumerate() {
            let notes = wrapped(
                &painter,
                notice.note,
                Face::Body,
                size::NOTE,
                palette.ink_dim,
                note_width,
                0.0,
            );
            let above = text_above.max(span_above).max(note_above);
            #[expect(clippy::cast_precision_loss, reason = "a line or two")]
            let notes_below = (notes.len() as f32 - 1.0) * note_line + (note_line - note_above);
            let below = (text_line - text_above)
                .max(span_line - span_above)
                .max(notes_below);
            let baseline = y + SPACE[2] + above;
            post.name.paint_on_baseline(&painter, lefts[0], baseline);
            post.licence
                .paint(&painter, pos2(lefts[1], baseline - post.licence.baseline()));
            post.kind.paint_on_baseline(&painter, lefts[2], baseline);
            let mut line_top = baseline - note_above;
            for note in &notes {
                note.paint_in_line(&painter, pos2(lefts[3], line_top), note_line);
                line_top += note_line;
            }
            y = baseline + below;
            if at + 1 < count {
                y += 7.0;
                hairline(ui, pos2(x, y), inner, palette);
                y += 1.0;
            }
        }
    } else {
        for (at, (post, notice)) in posts.iter().zip(notices).enumerate() {
            // The three short facts on one baseline where they fit, each
            // under the one before where they do not; the sentence under
            // them on a line of its own.
            y += SPACE[2];
            let pieces = [post.name.width(), post.licence.width(), post.kind.width()];
            let mut lefts = [x; 3];
            let mut rows = [0_usize; 3];
            let mut along = x;
            let mut row = 0;
            for (place, wide) in pieces.iter().enumerate() {
                if place > 0 && along + SPACE[3] + wide > x + inner + 0.01 {
                    row += 1;
                    along = x;
                } else if place > 0 {
                    along += SPACE[3];
                }
                lefts[place] = along;
                rows[place] = row;
                along += wide;
            }
            let above = text_above.max(span_above);
            let height = above + (text_line - text_above).max(span_line - span_above);
            for line in 0..=row {
                let baseline = y + above;
                if rows[0] == line {
                    post.name.paint_on_baseline(&painter, lefts[0], baseline);
                }
                if rows[1] == line {
                    post.licence
                        .paint(&painter, pos2(lefts[1], baseline - post.licence.baseline()));
                }
                if rows[2] == line {
                    post.kind.paint_on_baseline(&painter, lefts[2], baseline);
                }
                y += height + if line < row { SPACE[0] } else { 0.0 };
            }
            y += SPACE[0];
            for note in wrapped(
                &painter,
                notice.note,
                Face::Body,
                size::NOTE,
                palette.ink_dim,
                inner,
                0.0,
            ) {
                note.paint_in_line(&painter, pos2(x, y), note_line);
                y += note_line;
            }
            if at + 1 < count {
                y += 7.0;
                hairline(ui, pos2(x, y), inner, palette);
                y += 1.0;
            }
        }
    }

    y += SPACE[4];
    y = sentence(ui, words.info_packages(), x, y, inner, palette) + SPACE[2];
    y = sentence(ui, words.info_texts_local(), x, y, inner, palette);
    y + SPACE[5]
}

/// A hairline of `line_soft` under a post.
fn hairline(ui: &Ui, at: Pos2, width: f32, palette: &Palette) {
    ui.painter().rect_filled(
        snapped(ui, egui::Rect::from_min_size(at, egui::vec2(width, 1.0))),
        0.0,
        palette.line_soft,
    );
}

#[cfg(test)]
mod tests {
    //! That the page lists every post
    //! of `THIRD-PARTY-NOTICES` (ADR-0095), in the order of the file and
    //! about the same thing - the file in English, the page in the window's
    //! language, so the first word of each, lowercased and without its
    //! hyphens, is what the two have in common.

    use crate::words::Speech;

    /// The notices as they stand with the program, from the repository root.
    const FILE: &str = include_str!("../../../../../THIRD-PARTY-NOTICES");

    /// The heading of every numbered post: `1. PawnIO Modules - shipped …`.
    fn headings() -> Vec<&'static str> {
        FILE.lines()
            .filter_map(|line| {
                let (number, rest) = line.split_once(". ")?;
                (!number.is_empty() && number.bytes().all(|digit| digit.is_ascii_digit()))
                    .then_some(rest)
            })
            .collect()
    }

    /// What a heading and a page entry have in common: the thing they are
    /// about (`about`).
    fn about(name: &str) -> String {
        name.split([' ', '-'])
            .next()
            .unwrap_or_default()
            .to_lowercase()
    }

    #[test]
    fn the_licences_are_the_posts_of_the_notices() {
        let headings = headings();
        // If this fails, the file was reformatted and the rest measures
        // nothing.
        assert_ne!(headings, Vec::<&str>::new());
        for speech in [
            Speech::default(),
            crate::pages::info::facts::tests::english(),
        ] {
            let notices = speech.info_notices();
            assert_eq!(notices.len(), headings.len());
            let page: Vec<String> = notices.iter().map(|notice| about(notice.name)).collect();
            let file: Vec<String> = headings.iter().map(|heading| about(heading)).collect();
            assert_eq!(page, file);
            for notice in notices {
                assert!(!notice.kind.trim().is_empty(), "{}", notice.name);
                assert!(!notice.licence.trim().is_empty(), "{}", notice.name);
                assert!(!notice.note.trim().is_empty(), "{}", notice.name);
            }
        }
    }
}
