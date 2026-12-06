// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A line of text, put in its line box.
//!
//! Every line is set in a line box as tall as its line height, and the
//! frame lays the boxes out by hand (`shell/mod.rs`), so it places the
//! letters in them itself, as egui does not:
//!
//! - **The line box** is the font's size times the body's 1.45, kept in
//!   sixty-fourths of a pixel and rounded down
//!   ([`line_height`]): 17.390625 at 12 px, 20.296875 at 14.
//! - **The letters' box** is the font's ascent and descent at that size,
//!   each rounded to a whole pixel: 13 and 3 for Segoe UI Variable at 12 px.
//! - **Half the rest** goes above them, rounded down to a whole pixel. That
//!   is what the boxes of the frame's texts measured at every size it
//!   uses: at 12 px in a line of 17.39 the letters
//!   begin where the line does, at 11 px in Cascadia Mono in a line of 15.94
//!   one pixel below it.
//!
//! The baseline is the letters' box's top plus the ascent, and that is where
//! [`Text`] puts egui's baseline - egui's own idea of where the letters
//! begin plays no part.

use std::sync::Arc;

use egui::{Color32, FontId, Galley, Painter, Pos2, pos2};

use crate::look;

/// Which font a text is set in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Face {
    /// Segoe UI Variable at weight 400, `look::FONT`.
    Body,
    /// The same at weight 600.
    Semibold,
    /// The same at weight 700, `strong`.
    Bold,
    /// Cascadia Mono, `look::FONT_MONO`.
    Mono,
}

impl Face {
    fn font(self, size: f32) -> FontId {
        match self {
            Self::Body => look::body(size),
            Self::Semibold => look::semibold(size),
            Self::Bold => look::bold(size),
            Self::Mono => look::mono(size),
        }
    }

    /// Ascent and descent, in units of the em.
    ///
    /// Segoe UI Variable's `hhea`, 2210 and 514 of 2048, which are its
    /// `OS/2` window metrics as well. Cascadia Mono's typographic metrics,
    /// 1900 and 480 of 2048, because its `fsSelection` asks for them
    /// (`USE_TYPO_METRICS`); its window metrics say 2226 above the line.
    /// Read from the two files on 2026-10-30, and the sizes of the texts'
    /// boxes measured agree: 16 and 14 px at 12 px, 19 at 14 px,
    /// 13 at 11 px in Cascadia Mono.
    fn metrics(self) -> (f32, f32) {
        match self {
            Self::Body | Self::Semibold | Self::Bold => (2210.0 / 2048.0, 514.0 / 2048.0),
            Self::Mono => (1900.0 / 2048.0, 480.0 / 2048.0),
        }
    }
}

/// The height of a line box at a font size: 1.45 times the size
/// (`look::LINE_HEIGHT`), in sixty-fourths of a pixel, rounded down.
pub(crate) fn line_height(size: f32) -> f32 {
    (size * look::LINE_HEIGHT * 64.0).floor() / 64.0
}

/// How far the baseline of a face at a size lies under the top of a line
/// box this tall: half of what the letters' box leaves, rounded down, and
/// the ascent, each whole.
pub(crate) fn baseline_in(face: Face, size: f32, line: f32) -> f32 {
    let (ascent, descent) = face.metrics();
    let (ascent, descent) = ((size * ascent).round(), (size * descent).round());
    ((line - ascent - descent) / 2.0).floor() + ascent
}

/// The letters' box of a face at a size - its ascent and its descent, each
/// whole -, which is the box of a run of text in a line: 19 px for
/// the body's 14 px, 15 for its 11, 16 and 13 for the mono face's.
pub(crate) fn letters(face: Face, size: f32) -> (f32, f32) {
    let (ascent, descent) = face.metrics();
    ((size * ascent).round(), (size * descent).round())
}

/// A line of text, laid out once and painted where a line box says.
pub(crate) struct Text {
    galley: Arc<Galley>,
    face: Face,
    size: f32,
    spacing: f32,
    /// A line [`wrapped`] broke after a hyphen inside a word: the next line
    /// goes on with that word, with no space between them.
    run_on: bool,
}

impl Text {
    /// A line of text in a face, at a size and a spacing of its letters in points,
    /// in a colour.
    pub(crate) fn new(
        painter: &Painter,
        text: &str,
        face: Face,
        size: f32,
        spacing: f32,
        colour: Color32,
    ) -> Self {
        let mut job = egui::text::LayoutJob::single_section(
            text.to_owned(),
            egui::TextFormat {
                font_id: face.font(size),
                extra_letter_spacing: spacing,
                color: colour,
                ..egui::TextFormat::default()
            },
        );
        job.wrap.max_width = f32::INFINITY;
        Self {
            galley: painter.layout_job(job),
            face,
            size,
            spacing,
            run_on: false,
        }
    }

    /// The same, slanted: egui shears the upright face rather than take
    /// Segoe UI Variable's own italic.
    pub(crate) fn italic(
        painter: &Painter,
        text: &str,
        face: Face,
        size: f32,
        colour: Color32,
    ) -> Self {
        let mut job = egui::text::LayoutJob::single_section(
            text.to_owned(),
            egui::TextFormat {
                font_id: face.font(size),
                color: colour,
                italics: true,
                ..egui::TextFormat::default()
            },
        );
        job.wrap.max_width = f32::INFINITY;
        Self {
            galley: painter.layout_job(job),
            face,
            size,
            spacing: 0.0,
            run_on: false,
        }
    }

    /// The width it takes in a row. The letter spacing stands after every
    /// letter, the last one too, and egui puts it only between them.
    pub(crate) fn width(&self) -> f32 {
        let letters = self.galley.job.text.chars().count();
        if letters == 0 {
            return 0.0;
        }
        self.galley.size().x + self.spacing
    }

    /// The width it would take with its figures tabular, as the window sets
    /// them everywhere:
    /// egui shapes without OpenType features, and of Segoe UI Variable's
    /// figures only the "1" is narrower than the rest (test
    /// `segoe_ui_variables_own_one_is_narrower_than_its_other_figures` in
    /// `look.rs`). For placing what follows a moment or a count where it
    /// stands with tabular figures; the figures themselves stay as egui draws them.
    pub(crate) fn tabular_width(&self, painter: &Painter) -> f32 {
        let ones = self.text().chars().filter(|letter| *letter == '1').count();
        if ones == 0 || self.face == Face::Mono {
            return self.width();
        }
        let font = self.face.font(self.size);
        let (zero, one) = painter
            .ctx()
            .fonts_mut(|fonts| (fonts.glyph_width(&font, '0'), fonts.glyph_width(&font, '1')));
        #[expect(clippy::cast_precision_loss, reason = "a few figures")]
        let more = ones as f32 * (zero - one).max(0.0);
        self.width() + more
    }

    /// The words it says.
    pub(crate) fn text(&self) -> &str {
        &self.galley.job.text
    }

    /// The font's ascent at this size, in whole pixels.
    fn ascent(&self) -> f32 {
        (self.size * self.face.metrics().0).round()
    }

    /// How far the baseline lies under the top of a line box this tall.
    pub(crate) fn baseline_in(&self, line: f32) -> f32 {
        baseline_in(self.face, self.size, line)
    }

    /// Paints it in a line box of this height whose top left is `at`.
    pub(crate) fn paint_in_line(&self, painter: &Painter, at: Pos2, line: f32) {
        self.paint_on_baseline(painter, at.x, at.y + self.baseline_in(line));
    }

    /// How far egui puts the baseline under the top of the galley it lays
    /// out: where a galley of this face and size has to begin for its
    /// baseline to fall on the line box's - an egui text field's, say.
    pub(crate) fn galley_baseline(&self) -> f32 {
        self.galley
            .rows
            .first()
            .and_then(|row| row.glyphs.first().map(|glyph| row.pos.y + glyph.pos.y))
            .unwrap_or_else(|| self.ascent())
    }

    /// How far the ink of its letters rises over the baseline and hangs
    /// under it, from the alphabetic baseline.
    pub(crate) fn ink(&self) -> (f32, f32) {
        let own = self.galley_baseline();
        let bounds = self.galley.mesh_bounds;
        (own - bounds.min.y, bounds.max.y - own)
    }

    /// Paints it in a line box of this height whose top left is `at`, its
    /// words selectable by a drag over `response` and copied by Ctrl+C
    /// (egui's label selection).
    pub(crate) fn paint_selectable(
        &self,
        ui: &egui::Ui,
        response: &egui::Response,
        at: Pos2,
        line: f32,
    ) {
        let own = self.galley_baseline();
        egui::text_selection::LabelSelectionState::label_text_selection(
            ui,
            response,
            pos2(at.x, at.y + self.baseline_in(line) - own),
            Arc::clone(&self.galley),
            Color32::PLACEHOLDER,
            egui::Stroke::NONE,
        );
    }

    /// Paints it with its baseline at `baseline`, beginning at `x`; a line
    /// a screen reader reads as well, where nothing else says it
    /// (`access::text`).
    pub(crate) fn paint_on_baseline(&self, painter: &Painter, x: f32, baseline: f32) {
        let own = self.galley_baseline();
        painter.galley(
            pos2(x, baseline - own),
            Arc::clone(&self.galley),
            Color32::PLACEHOLDER,
        );
        let (ascent, descent) = letters(self.face, self.size);
        super::access::text(
            painter,
            egui::Rect::from_min_size(
                pos2(x, baseline - ascent),
                egui::vec2(self.width(), ascent + descent),
            ),
            self.text(),
            self.run_on,
        );
    }
}

/// A paragraph broken into lines as running text breaks: after a space, and
/// after a hyphen inside a word (UAX #14),
/// each line as long as fits, the space it ends on not counted. A word longer
/// than a line stands on a line of its own.
///
/// `first` is how much of the first line something else takes - the glyph
/// put before the words. Every line is laid out once, as a
/// [`Text`] of its own, so that each is put on its baseline as a single
/// line is.
pub(crate) fn wrapped(
    painter: &Painter,
    text: &str,
    face: Face,
    size: f32,
    colour: Color32,
    width: f32,
    first: f32,
) -> Vec<Text> {
    let measure = |line: &str| Text::new(painter, line, face, size, 0.0, colour);
    let mut lines = Vec::new();
    let mut line = String::new();
    for piece in pieces(text) {
        let room = if lines.is_empty() {
            width - first
        } else {
            width
        };
        let candidate = format!("{line}{piece}");
        if line.trim().is_empty() || measure(candidate.trim_end()).width() <= room + 0.01 {
            line = candidate;
        } else {
            // Broken after a hyphen, not at a space: the word goes on in
            // the next line, and what reads the lines as one sentence joins
            // them without a space (`access::live`).
            let mut broken = measure(line.trim_end());
            broken.run_on = !line.ends_with(char::is_whitespace);
            lines.push(broken);
            piece.clone_into(&mut line);
        }
    }
    if !line.trim().is_empty() || lines.is_empty() {
        lines.push(measure(line.trim_end()));
    }
    #[cfg(test)]
    #[cfg(feature = "mock")]
    wraps::note(&lines, width, first);
    lines
}

/// The paragraphs [`wrapped`] broke, each with the width it was given, for
/// the probe of the texts' widths (`testing/sweeps.rs`): the width a
/// paragraph was broken at is what the drawing code chose,
/// and nothing painted says it - a line ends before it by up to a word.
/// Kept per thread, as every test draws its window on its own.
#[cfg(test)]
#[cfg(feature = "mock")]
pub(crate) mod wraps {
    use std::cell::RefCell;

    /// One paragraph broken into lines.
    #[derive(Debug, Clone, PartialEq)]
    pub(crate) struct Wrap {
        /// Its lines, as each is painted.
        pub(crate) lines: Vec<String>,
        /// The width it was broken at, in points.
        pub(crate) width: f32,
        /// What something else took of its first line.
        pub(crate) first: f32,
    }

    thread_local! {
        static NOTED: RefCell<Vec<Wrap>> = const { RefCell::new(Vec::new()) };
    }

    pub(super) fn note(lines: &[super::Text], width: f32, first: f32) {
        let wrap = Wrap {
            lines: lines.iter().map(|line| line.text().to_owned()).collect(),
            width,
            first,
        };
        NOTED.with_borrow_mut(|noted| {
            if !noted.contains(&wrap) {
                noted.push(wrap);
            }
        });
    }

    /// Every paragraph broken on this thread since this was last asked.
    pub(crate) fn take() -> Vec<Wrap> {
        NOTED.with_borrow_mut(std::mem::take)
    }
}

/// The pieces a text may be broken between: each ends on the space or the
/// hyphen after which a line may end.
fn pieces(text: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((at, letter)) = chars.next() {
        let next = chars.peek().map(|(_, next)| *next);
        let breaks = match letter {
            ' ' => next != Some(' '),
            // Not before a figure, which reads as a minus sign there. After
            // one that begins a word as well - "Sensoren und -Lüfter"
            // (measured in step 1 of the setup on 2026-11-02, "und -" at a
            // line's end).
            '-' => next.is_some_and(char::is_alphabetic),
            _ => false,
        };
        if breaks {
            let end = at + letter.len_utf8();
            // On a character's boundary: `end` is the one after this one.
            if let Some(piece) = text.get(start..end) {
                pieces.push(piece);
            }
            start = end;
        }
    }
    if let Some(rest) = text.get(start..).filter(|rest| !rest.is_empty()) {
        pieces.push(rest);
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_breaks_after_its_spaces_and_hyphens() {
        assert_eq!(
            pieces("Oder von Hand: Windows-Dienste › HardwareCockpit"),
            vec![
                "Oder ",
                "von ",
                "Hand: ",
                "Windows-",
                "Dienste ",
                "› ",
                "HardwareCockpit"
            ]
        );
        assert_eq!(pieces("um -5 °C"), vec!["um ", "-5 ", "°C"]);
        assert_eq!(
            pieces("Sensoren und -Lüfter"),
            vec!["Sensoren ", "und ", "-", "Lüfter"]
        );
        assert_eq!(pieces(""), Vec::<&str>::new());
    }

    #[test]
    fn line_boxes_are_as_measured() {
        assert!((line_height(12.0) - 17.390_625).abs() < 1e-6);
        assert!((line_height(14.0) - 20.296_875).abs() < 1e-6);
        assert!((line_height(11.0) - 15.937_5).abs() < 1e-6);
    }
}
