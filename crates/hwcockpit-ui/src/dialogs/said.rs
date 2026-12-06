// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the import's dialog and the list of saved copies share (`import.rs`,
//! `backups.rs`): a paragraph that begins with a glyph standing in its first
//! line, the window's banner round paragraphs of that kind, and why the service
//! refused a file - every issue in the window's language with where it is in
//! words, and the service's English with its paths folded under "Technische
//! Details". The folded details are the curve editor's as well, under what the
//! service refused of a curve (`pages/curve_editor/curve_findings.rs`).

use egui::{
    Color32, CornerRadius, CursorIcon, Id, Painter, Rect, Sense, Shape, Stroke, StrokeKind, Ui,
    pos2, vec2,
};
use hwcockpit_config::{Config, Issue};

use crate::bridge::Failure;
use crate::look::{self, Palette, SPACE, size};
use crate::shell::focus::{Focus, Ring, activated};
use crate::shell::icons::{self, Icon};
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::shell::{radius, snapped};
use crate::words::issues::{issue_place, issue_said, technical_details};
use crate::words::locale::Locale;

/// Where an inline glyph stands under its line's baseline, in em; the
/// glyph is an em of the type wide.
const GLYPH_DROP: f32 = 0.14;

/// A banner's left edge, its other edges, and its padding (8 px above and
/// below, 12 px beside).
const EDGE_LEFT: f32 = 3.0;
const EDGE: f32 = 1.0;
const PAD_Y: f32 = SPACE[3];
const PAD_X: f32 = SPACE[5];

/// The room a banner leaves its paragraphs.
pub(super) fn banner_room(width: f32) -> f32 {
    width - EDGE_LEFT - EDGE - 2.0 * PAD_X
}

/// A paragraph in lines, the first beginning with a glyph and a space where
/// it has one.
pub(super) struct Inline {
    glyph: Option<(Icon, Color32)>,
    lines: Vec<Text>,
    /// The glyph's em and the space after it.
    em: f32,
    space: f32,
    line: f32,
}

impl Inline {
    /// `text` in a face, at a size and in a colour, `width` wide, after
    /// `glyph` in its own colour.
    pub(super) fn new(
        painter: &Painter,
        glyph: Option<(Icon, Color32)>,
        text: &str,
        face: Face,
        font: f32,
        colour: Color32,
        width: f32,
    ) -> Self {
        let space = Text::new(painter, " ", face, font, 0.0, colour).width();
        let first = glyph.map_or(0.0, |_| font + space);
        Self {
            glyph,
            lines: wrapped(painter, text, face, font, colour, width, first),
            em: font,
            space,
            line: line_height(font),
        }
    }

    /// How tall it stands.
    pub(super) fn height(&self) -> f32 {
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        let lines = self.lines.len() as f32;
        lines * self.line
    }

    /// Paints it from `at` on `ui`'s layer; says how tall it stood.
    pub(super) fn paint(&self, ui: &Ui, painter: &Painter, at: egui::Pos2) -> f32 {
        let mut y = at.y;
        for (index, text) in self.lines.iter().enumerate() {
            let mut x = at.x;
            if index == 0
                && let Some((glyph, colour)) = self.glyph
            {
                let baseline = y + text.baseline_in(self.line);
                icons::paint(
                    ui,
                    glyph,
                    Rect::from_min_size(
                        pos2(x, baseline + GLYPH_DROP * self.em - self.em),
                        vec2(self.em, self.em),
                    ),
                    colour,
                );
                x += self.em + self.space;
            }
            text.paint_in_line(painter, pos2(x, y), self.line);
            y += self.line;
        }
        self.height()
    }
}

/// Which edge a banner has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Edge {
    Plain,
    Warn,
    Bad,
}

/// The window's banner from `top`, `width` wide and `inner` high inside its
/// padding: the ground, the edge in `line`, 3 px of it at the
/// left in the banner's colour. Says where its content begins.
pub(super) fn banner(
    ui: &Ui,
    left: f32,
    top: f32,
    width: f32,
    inner: f32,
    edge: Edge,
    palette: &Palette,
) -> egui::Pos2 {
    let painter = ui.painter();
    let height = inner + 2.0 * (PAD_Y + EDGE);
    let rect = Rect::from_min_size(pos2(left, top), vec2(width, height));
    // A bad one says what went wrong as it appears, as an alert.
    if matches!(edge, Edge::Bad) {
        crate::shell::access::live(ui, rect, crate::shell::access::Tone::Alert);
    }
    let boxed = snapped(ui, rect);
    painter.rect_filled(boxed, radius(look::RADIUS), palette.bg_panel);
    painter.rect_stroke(
        boxed,
        radius(look::RADIUS),
        Stroke::new(EDGE, palette.line),
        StrokeKind::Inside,
    );
    let colour = match edge {
        Edge::Plain => palette.line,
        Edge::Warn => palette.warn,
        Edge::Bad => palette.bad,
    };
    painter.rect_filled(
        snapped(ui, Rect::from_min_size(rect.min, vec2(EDGE_LEFT, height))),
        CornerRadius {
            nw: 6,
            sw: 6,
            ne: 0,
            se: 0,
        },
        colour,
    );
    pos2(left + EDGE_LEFT + PAD_X, top + EDGE + PAD_Y)
}

/// A banner's height round content `inner` high.
pub(super) fn banner_height(inner: f32) -> f32 {
    inner + 2.0 * (PAD_Y + EDGE)
}

/// The issues of a refusal, each on its lines: where it is in words in the
/// dimmer ink, then what it is.
pub(super) struct Issues {
    lines: Vec<Vec<(f32, Text)>>,
    /// The list's indent on the left (18 px in the import's, none in the
    /// saved copies').
    indent: f32,
    gap: f32,
    line: f32,
}

impl Issues {
    /// Every issue of `failure`, its place read off `config` where that is at
    /// hand, `width` wide less `indent`, in the issues' type (12 px).
    pub(super) fn of(
        painter: &Painter,
        failure: &Failure,
        config: Option<&Config>,
        indent: f32,
        width: f32,
        locale: &Locale,
        palette: &Palette,
    ) -> Self {
        let font = size::TEXT;
        let room = width - indent;
        let lines = issues_of(failure)
            .iter()
            .map(|issue| {
                let place =
                    issue_place(&issue.path, config, locale).map(|place| format!("{place}:"));
                let mut row: Vec<(f32, Text)> = Vec::new();
                let mut first = 0.0;
                if let Some(place) = &place {
                    let text = Text::new(painter, place, Face::Body, font, 0.0, palette.ink_dim);
                    first = text.width() + SPACE[2];
                    row.push((0.0, text));
                }
                let said = wrapped(
                    painter,
                    &issue_said(issue, locale),
                    Face::Body,
                    font,
                    palette.ink,
                    room,
                    first,
                );
                // The place and the first line of the sentence share a
                // line; each line after it is one of its own, marked by
                // where it begins.
                let mut lines = Vec::new();
                for (index, text) in said.into_iter().enumerate() {
                    if index == 0 {
                        row.push((first, text));
                        lines.push(std::mem::take(&mut row));
                    } else {
                        lines.push(vec![(0.0, text)]);
                    }
                }
                lines
            })
            .collect::<Vec<_>>();
        let lines = lines.into_iter().flatten().collect();
        Self {
            lines,
            indent,
            gap: SPACE[1],
            line: line_height(font),
        }
    }

    /// Whether there is anything to list.
    pub(super) fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// How tall it stands.
    pub(super) fn height(&self) -> f32 {
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        let count = self.lines.len() as f32;
        count * self.line + crate::shell::gaps(self.lines.len(), self.gap)
    }

    /// Paints it from `at`.
    pub(super) fn paint(&self, painter: &Painter, at: egui::Pos2) {
        let mut y = at.y;
        for line in &self.lines {
            for (x, text) in line {
                text.paint_in_line(painter, pos2(at.x + self.indent + x, y), self.line);
            }
            y += self.line + self.gap;
        }
    }
}

/// The issues a refusal came with: none where it carried
/// none, or none that read.
pub(super) fn issues_of(failure: &Failure) -> Vec<Issue> {
    failure
        .data
        .as_ref()
        .and_then(|data| data.get("issues"))
        .and_then(|issues| serde_json::from_value(issues.clone()).ok())
        .unwrap_or_default()
}

/// What the parser said of a file that is not JSON, if it said anything.
pub(super) fn parser_said(failure: &Failure) -> Option<String> {
    failure
        .data
        .as_ref()?
        .get("message")?
        .as_str()
        .map(str::to_owned)
}

/// The service's or the parser's own English, folded under "Technische
/// Details" until asked for (11 px in the faint ink; what was said in
/// a sunken box in the mono face, at 12 px in the dialogs and at the note's
/// size over a curve).
pub(crate) struct Details {
    summary: Text,
    said: Vec<Vec<(f32, Text)>>,
    open: bool,
    id: Id,
    /// The size of the lines in the box.
    font: f32,
}

/// The summary's marker, a triangle, and the room it takes before the
/// words.
const MARKER: f32 = 6.0;
const MARKER_ROOM: f32 = 11.0;

/// The room the box keeps round its lines (6 px above and below, 8 px
/// beside) and between them (4 px), and the room over it (6 px).
const SAID_Y: f32 = SPACE[2];
const SAID_X: f32 = SPACE[3];
const SAID_GAP: f32 = SPACE[1];
const SAID_ABOVE: f32 = SPACE[2];

#[cfg(test)]
impl Details {
    /// What it holds, for the tests: whether it stands open, its summary,
    /// and its lines one after another.
    pub(super) fn read(&self) -> (bool, &str, String) {
        let said: Vec<&str> = self
            .said
            .iter()
            .flatten()
            .map(|(_, text)| text.text())
            .collect();
        (self.open, self.summary.text(), said.join(" "))
    }
}

impl Details {
    /// The details `id` of these lines - each an issue's path in the faint
    /// ink and its message, or the parser's sentence -, `width` wide.
    pub(super) fn new(
        ui: &Ui,
        id: Id,
        lines: &[(Option<String>, String)],
        width: f32,
        locale: &Locale,
        palette: &Palette,
    ) -> Self {
        Self::sized(ui, id, lines, width, size::TEXT, locale, palette)
    }

    /// The same with the lines in the box at `font`.
    pub(crate) fn sized(
        ui: &Ui,
        id: Id,
        lines: &[(Option<String>, String)],
        width: f32,
        font: f32,
        locale: &Locale,
        palette: &Palette,
    ) -> Self {
        let painter = ui.painter();
        let room = width - 2.0 * SAID_X;
        let said = lines
            .iter()
            .flat_map(|(path, message)| {
                let mut row: Vec<(f32, Text)> = Vec::new();
                let mut first = 0.0;
                if let Some(path) = path.as_deref().filter(|path| !path.is_empty()) {
                    let text = Text::new(painter, path, Face::Mono, font, 0.0, palette.ink_faint);
                    first = text.width() + SPACE[2];
                    row.push((0.0, text));
                }
                let mut lines = Vec::new();
                for (index, text) in wrapped(
                    painter,
                    message,
                    Face::Mono,
                    font,
                    palette.ink_dim,
                    room,
                    first,
                )
                .into_iter()
                .enumerate()
                {
                    if index == 0 {
                        row.push((first, text));
                        lines.push(std::mem::take(&mut row));
                    } else {
                        lines.push(vec![(0.0, text)]);
                    }
                }
                lines
            })
            .collect();
        Self {
            summary: Text::new(
                painter,
                technical_details(locale),
                Face::Body,
                size::SMALL,
                0.0,
                palette.ink_faint,
            ),
            said,
            open: ui.data(|data| data.get_temp::<bool>(id).unwrap_or(false)),
            id,
            font,
        }
    }

    /// How tall it stands, folded or open.
    pub(crate) fn height(&self) -> f32 {
        let summary = line_height(size::SMALL);
        if !self.open {
            return summary;
        }
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        let lines = self.said.len() as f32;
        summary
            + SAID_ABOVE
            + 2.0 * SAID_Y
            + lines * line_height(self.font)
            + crate::shell::gaps(self.said.len(), SAID_GAP)
    }

    /// Draws it from `at`, `width` wide: the summary a stop of the dialog's
    /// that a press or Enter opens and folds.
    pub(crate) fn show(
        &self,
        ui: &Ui,
        at: egui::Pos2,
        width: f32,
        palette: &Palette,
        focus: &mut Focus,
    ) {
        let painter = ui.painter();
        let line = line_height(size::SMALL);
        let hit = Rect::from_min_size(at, vec2(MARKER_ROOM + self.summary.width(), line));
        let response = ui
            .interact(hit, self.id.with("summary"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        focus.stop(ui, &response, Ring::around(hit, 0.0));
        if activated(ui, &response, false) {
            ui.data_mut(|data| data.insert_temp(self.id, !self.open));
            ui.ctx().request_repaint();
        }
        let triangle = Rect::from_min_size(
            pos2(at.x, at.y + (line - MARKER) / 2.0),
            vec2(MARKER, MARKER),
        );
        let corners = if self.open {
            vec![
                triangle.left_top(),
                triangle.right_top(),
                pos2(triangle.center().x, triangle.bottom()),
            ]
        } else {
            vec![
                triangle.left_top(),
                triangle.left_bottom(),
                pos2(triangle.right(), triangle.center().y),
            ]
        };
        painter.add(Shape::convex_polygon(
            corners,
            palette.ink_faint,
            Stroke::NONE,
        ));
        self.summary
            .paint_in_line(painter, pos2(at.x + MARKER_ROOM, at.y), line);
        if !self.open {
            return;
        }
        let top = at.y + line + SAID_ABOVE;
        let rect = Rect::from_min_size(
            pos2(at.x, top),
            vec2(width, self.height() - line - SAID_ABOVE),
        );
        painter.rect_filled(snapped(ui, rect), radius(4.0), palette.bg_sunken);
        let text_line = line_height(self.font);
        let mut y = top + SAID_Y;
        for row in &self.said {
            for (x, text) in row {
                text.paint_in_line(painter, pos2(at.x + SAID_X + x, y), text_line);
            }
            y += text_line + SAID_GAP;
        }
    }
}
