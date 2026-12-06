// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The bands over the workbench: the warning band over a curve, what the
//! service refused, and the banners of the page - a part changed here and
//! elsewhere with its two answers ([`choice`], ADR-0243), a change made
//! elsewhere with its "Neu laden", a take-back that failed, and the profile
//! shown that does not run with its "aktivieren".
//!
//! Each is a banner: padded 8 px above and below and 12 px beside, an edge
//! of `line`, 3 px of it at the left in the
//! band's colour, on `bg_panel`; the warning's glyph at the size of the
//! type, 8 px before the sentences.
//!
//! A refusal by the service's checks lists every issue in the window's language
//! with its place in words, named from the document that was refused
//! (`issue_said`, `issue_place`), and keeps the service's English with its
//! paths folded under "Technische Details", as the import does
//! (`dialogs/said.rs`).

use egui::{Color32, CursorIcon, Id, Rect, Sense, Ui, pos2, vec2};
use hwcockpit_config::Config;

use crate::bridge::{Failure, FailureCode};
use crate::curves::editor::issues_of;
use crate::dialogs::said::Details;
use crate::look::{self, Palette, size};
use crate::shell::access::Told;
use crate::shell::focus::{Focus, Ring, activated};
use crate::shell::icons::{self, Icon};
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::shell::{radius, snapped};
use crate::words::Words;
use crate::words::issues::{issue_place, issue_said};

/// The banner's padding (8 px and 12 px), the glyph's gap
/// (8 px) and the gap between the sentences (3 px).
const PAD_Y: f32 = look::SPACE[3];
const PAD_X: f32 = look::SPACE[5];
const GLYPH_GAP: f32 = look::SPACE[3];
const SENTENCE_GAP: f32 = 3.0;

/// How far the list of issues and the details stand in (22 px).
const ISSUES_INDENT: f32 = 22.0;

/// Draws a banner's frame in `rect`, its left edge in `edge`.
pub(crate) fn frame(ui: &Ui, rect: Rect, edge: Color32, palette: &Palette) {
    let painter = ui.painter();
    let boxed = snapped(ui, rect);
    painter.rect_filled(boxed, radius(look::RADIUS), palette.line);
    let inner = Rect::from_min_max(
        pos2(boxed.min.x + 3.0, boxed.min.y + 1.0),
        pos2(boxed.max.x - 1.0, boxed.max.y - 1.0),
    );
    painter.rect_filled(inner, radius(look::RADIUS - 1.0), palette.bg_panel);
    painter.rect_filled(
        Rect::from_min_size(boxed.min, vec2(3.0, boxed.height())),
        egui::CornerRadius {
            nw: 6,
            sw: 6,
            ne: 0,
            se: 0,
        },
        edge,
    );
}

/// The warning band: the glyph once, the lead where
/// the service found something, then the sentences under one another. Says
/// how tall it came out; nothing where there is nothing to say.
pub(crate) fn findings(
    ui: &Ui,
    place: Rect,
    lead: bool,
    said: &[String],
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    if said.is_empty() {
        return 0.0;
    }
    let painter = ui.painter();
    let line = line_height(size::BODY);
    let text_left = place.min.x + 3.0 + PAD_X + size::BODY + GLYPH_GAP;
    let room = place.max.x - 1.0 - PAD_X - text_left;
    let mut blocks: Vec<Vec<Text>> = Vec::new();
    if lead {
        blocks.push(wrapped(
            painter,
            words.curve_warning_lead(),
            Face::Body,
            size::BODY,
            palette.ink,
            room,
            0.0,
        ));
    }
    for sentence in said {
        blocks.push(wrapped(
            painter,
            sentence,
            Face::Body,
            size::BODY,
            palette.ink,
            room,
            0.0,
        ));
    }
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let content: f32 = blocks
        .iter()
        .map(|lines| lines.len() as f32 * line)
        .sum::<f32>()
        + SENTENCE_GAP * blocks.len().saturating_sub(1) as f32;
    let height = content + 2.0 * (PAD_Y + 1.0);
    // The findings are said as they come, a status region: keyed by
    // what they say, so a finding that stands is not read again.
    crate::shell::access::live(
        ui,
        Rect::from_min_size(place.min, vec2(place.width(), height)),
        crate::shell::access::Tone::Status,
    );
    frame(
        ui,
        Rect::from_min_size(place.min, vec2(place.width(), height)),
        palette.warn,
        palette,
    );
    let mut y = place.min.y + 1.0 + PAD_Y;
    glyph(
        ui,
        place.min.x + 3.0 + PAD_X,
        y,
        blocks.first().and_then(|lines| lines.first()),
        palette.warn,
    );
    for lines in &blocks {
        for text in lines {
            text.paint_in_line(painter, pos2(text_left, y), line);
            y += line;
        }
        y += SENTENCE_GAP;
    }
    height
}

/// The warning's glyph on the first line's baseline: one em high, its foot
/// on the baseline of the line beside it.
fn glyph(ui: &Ui, left: f32, top: f32, first: Option<&Text>, ink: Color32) {
    let line = line_height(size::BODY);
    let baseline = first.map_or(line * 0.75, |text| text.baseline_in(line));
    // The glyph stands on the baseline with its foot.
    let foot = top + baseline;
    icons::paint(
        ui,
        Icon::Warning,
        Rect::from_min_size(pos2(left, foot - size::BODY), vec2(size::BODY, size::BODY)),
        ink,
    );
}

/// A banner of one sentence, and a word at its end that is a button:
/// the change made elsewhere with "Neu
/// laden", the profile that does not run with its "aktivieren", the
/// take-back that failed without one. Says how tall it came out and whether
/// the word was pressed.
#[expect(
    clippy::too_many_arguments,
    reason = "the banner, its words and the frame's keyboard"
)]
pub(crate) fn banner(
    ui: &Ui,
    id: Id,
    place: Rect,
    edge: Color32,
    said: &str,
    word: Option<(&str, bool)>,
    palette: &Palette,
    focus: &mut Focus,
) -> (f32, bool) {
    let (height, pressed, _) = banner_word(ui, id, place, edge, said, word, None, palette, focus);
    (height, pressed)
}

/// A banner laid out as a row of its parts: the gap between
/// the sentence and its word, and how far a mark set on their baseline
/// lowers the line - its box of `TARGET` reaches higher above the
/// baseline than the line does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Gapped {
    pub(crate) gap: f32,
    pub(crate) raised: f32,
}

/// The same, saying where the word stands as well: the profile that does
/// not run has the mark that says why after it, while it cannot be pressed.
#[expect(
    clippy::too_many_arguments,
    reason = "the banner, its words and the frame's keyboard"
)]
pub(crate) fn banner_word(
    ui: &Ui,
    id: Id,
    place: Rect,
    edge: Color32,
    said: &str,
    word: Option<(&str, bool)>,
    gapped: Option<Gapped>,
    palette: &Palette,
    focus: &mut Focus,
) -> (f32, bool, Option<Rect>) {
    let painter = ui.painter();
    let line = line_height(size::BODY);
    let text_left = place.min.x + 3.0 + PAD_X + size::BODY + GLYPH_GAP;
    let room = place.max.x - 1.0 - PAD_X - text_left;
    let link_text = word.map(|(said, enabled)| {
        Text::new(
            painter,
            said,
            Face::Body,
            size::BODY,
            0.0,
            if enabled {
                palette.link(palette.accent)
            } else {
                palette.ink_faint
            },
        )
    });
    // A space in the sentence's flow, or the gap of a row of parts.
    let space = gapped.map_or_else(
        || {
            Text::new(painter, "a b", Face::Body, size::BODY, 0.0, palette.ink).width()
                - Text::new(painter, "ab", Face::Body, size::BODY, 0.0, palette.ink).width()
        },
        |gapped| gapped.gap,
    );
    let lines = wrapped(
        painter,
        said,
        Face::Body,
        size::BODY,
        palette.ink,
        room,
        0.0,
    );
    let last_width = lines.last().map_or(0.0, Text::width);
    let link_on_new_line = link_text
        .as_ref()
        .is_some_and(|text| last_width + space + text.width() > room);
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let content = line * (lines.len() as f32 + if link_on_new_line { 1.0 } else { 0.0 });
    let raised = gapped.map_or(0.0, |gapped| gapped.raised);
    let height = content + 2.0 * (PAD_Y + 1.0) + raised;
    // A bad banner is an alert as it appears, a warning a status.
    let tone = if edge == palette.bad {
        Some(crate::shell::access::Tone::Alert)
    } else if edge == palette.warn {
        Some(crate::shell::access::Tone::Status)
    } else {
        None
    };
    if let Some(tone) = tone {
        crate::shell::access::live(
            ui,
            Rect::from_min_size(place.min, vec2(place.width(), height)),
            tone,
        );
    }
    frame(
        ui,
        Rect::from_min_size(place.min, vec2(place.width(), height)),
        edge,
        palette,
    );
    let mut y = place.min.y + 1.0 + PAD_Y + raised;
    glyph(ui, place.min.x + 3.0 + PAD_X, y, lines.first(), edge);
    for text in &lines {
        text.paint_in_line(painter, pos2(text_left, y), line);
        y += line;
    }
    let mut pressed = false;
    let mut placed = None;
    if let (Some(text), Some((_, enabled))) = (link_text, word) {
        let at = if link_on_new_line {
            pos2(text_left, y)
        } else {
            pos2(text_left + last_width + space, y - line)
        };
        let rect = Rect::from_min_size(at, vec2(text.width(), line));
        placed = Some(rect);
        text.paint_in_line(painter, at, line);
        if enabled {
            let underline = at.y + text.baseline_in(line) + 2.0;
            painter.line_segment(
                [pos2(at.x, underline), pos2(at.x + text.width(), underline)],
                egui::Stroke::new(1.0, palette.link(palette.accent)),
            );
            let response = ui
                .interact(rect, id, Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            focus.stop(ui, &response, Ring::around(rect, 2.0));
            Told::link(text.text()).on(ui, &response);

            pressed = activated(ui, &response, true);
        } else {
            // Off, and still read, as a `disabled` button is: no stop of
            // the keyboard, nothing a press does.
            let response = ui.interact(rect, id, Sense::hover());
            Told::link(text.text()).disabled(true).on(ui, &response);
        }
    }
    (height, pressed, placed)
}

/// Which of a banner's two words was pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Chosen {
    First,
    Second,
}

/// A banner of one sentence with two words under it that are buttons, 12 px
/// apart (`SPACE[5]`): a part changed here and elsewhere with "Meine
/// behalten" and "Gespeicherte übernehmen" (ADR-0243). A status as it
/// appears, as a warning banner is; each word a link the keyboard stops at,
/// in the order they stand. Says how tall it came out and which word was
/// pressed.
#[expect(
    clippy::too_many_arguments,
    reason = "the banner, its words and the frame's keyboard"
)]
pub(crate) fn choice(
    ui: &Ui,
    id: Id,
    place: Rect,
    edge: Color32,
    said: &str,
    words: [&str; 2],
    palette: &Palette,
    focus: &mut Focus,
) -> (f32, Option<Chosen>) {
    let painter = ui.painter();
    let line = line_height(size::BODY);
    let text_left = place.min.x + 3.0 + PAD_X + size::BODY + GLYPH_GAP;
    let room = place.max.x - 1.0 - PAD_X - text_left;
    let lines = wrapped(
        painter,
        said,
        Face::Body,
        size::BODY,
        palette.ink,
        room,
        0.0,
    );
    let ink = palette.link(palette.accent);
    let answers = words.map(|word| Text::new(painter, word, Face::Body, size::BODY, 0.0, ink));
    let gap = look::SPACE[5];
    // The two side by side where they fit, the second under the first where
    // they do not.
    let side_by_side = answers[0].width() + gap + answers[1].width() <= room;
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let content = line * (lines.len() as f32 + if side_by_side { 1.0 } else { 2.0 }) + SENTENCE_GAP;
    let height = content + 2.0 * (PAD_Y + 1.0);
    let whole = Rect::from_min_size(place.min, vec2(place.width(), height));
    crate::shell::access::live(ui, whole, crate::shell::access::Tone::Status);
    frame(ui, whole, edge, palette);
    let mut y = place.min.y + 1.0 + PAD_Y;
    glyph(ui, place.min.x + 3.0 + PAD_X, y, lines.first(), edge);
    for text in &lines {
        text.paint_in_line(painter, pos2(text_left, y), line);
        y += line;
    }
    y += SENTENCE_GAP;
    let mut chosen = None;
    let mut x = text_left;
    for (index, text) in answers.into_iter().enumerate() {
        if index == 1 && !side_by_side {
            x = text_left;
            y += line;
        }
        let at = pos2(x, y);
        let rect = Rect::from_min_size(at, vec2(text.width(), line));
        text.paint_in_line(painter, at, line);
        let underline = at.y + text.baseline_in(line) + 2.0;
        painter.line_segment(
            [pos2(at.x, underline), pos2(at.x + text.width(), underline)],
            egui::Stroke::new(1.0, ink),
        );
        let response = ui
            .interact(rect, id.with(index), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        focus.stop(ui, &response, Ring::around(rect, 2.0));
        Told::link(text.text()).on(ui, &response);
        if activated(ui, &response, true) {
            chosen = Some(if index == 0 {
                Chosen::First
            } else {
                Chosen::Second
            });
        }
        x += text.width() + gap;
    }
    (height, chosen)
}

/// What the service refused: the sentence of its code, and for a refusal by
/// its checks each issue it raised - where it is in words, in the faint ink,
/// then what it is, in the window's language - and their English folded
/// under the details.
/// `refused` is the document the places are named from. Says how tall it
/// came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the banner, what was refused and the frame's keyboard"
)]
#[expect(
    clippy::too_many_lines,
    reason = "the sentence, the issues and the details, in the order they stand"
)]
pub(crate) fn refused(
    ui: &Ui,
    id: Id,
    place: Rect,
    trouble: &Failure,
    refused: Option<&Config>,
    palette: &Palette,
    words: &dyn Words,
    focus: &mut Focus,
) -> f32 {
    let painter = ui.painter();
    let locale = words.locale();
    let line = line_height(size::BODY);
    let note = line_height(size::NOTE);
    let text_left = place.min.x + 3.0 + PAD_X + size::BODY + GLYPH_GAP;
    let room = place.max.x - 1.0 - PAD_X - text_left;
    let lines = wrapped(
        painter,
        &words.save_problem(&trouble.said()),
        Face::Body,
        size::BODY,
        palette.ink,
        room,
        0.0,
    );
    // The issues: 4 px above them, 22 px in, 4 px apart.
    let issue_left = place.min.x + 3.0 + PAD_X + ISSUES_INDENT;
    let issue_room = place.max.x - 1.0 - PAD_X - issue_left;
    let issues = if trouble.code == FailureCode::ValidationFailed {
        issues_of(trouble)
    } else {
        Vec::new()
    };
    let space = Text::new(painter, " ", Face::Body, size::NOTE, 0.0, palette.ink_dim).width();
    let issue_lines: Vec<Vec<Vec<(f32, Text)>>> = issues
        .iter()
        .map(|issue| {
            let mut row: Vec<(f32, Text)> = Vec::new();
            let mut first = 0.0;
            if let Some(at) = issue_place(&issue.path, refused, locale) {
                let text = Text::new(
                    painter,
                    &format!("{at}:"),
                    Face::Body,
                    size::NOTE,
                    0.0,
                    palette.ink_faint,
                );
                // 6 px after the place, and a space before the sentence.
                first = text.width() + look::SPACE[2] + space;
                row.push((0.0, text));
            }
            let mut lines = Vec::new();
            for (index, text) in wrapped(
                painter,
                &issue_said(issue, locale),
                Face::Body,
                size::NOTE,
                palette.ink_dim,
                issue_room,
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
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let issues_height: f32 = if issue_lines.is_empty() {
        0.0
    } else {
        look::SPACE[1]
            + issue_lines
                .iter()
                .map(|lines| lines.len() as f32 * note)
                .sum::<f32>()
            + look::SPACE[1] * issue_lines.len().saturating_sub(1) as f32
    };
    // The details: 6 px above them, 22 px in, their box at the note's
    // size.
    let details = (!issues.is_empty()).then(|| {
        let said: Vec<(Option<String>, String)> = issues
            .iter()
            .map(|issue| (Some(issue.path.clone()), issue.message.clone()))
            .collect();
        Details::sized(
            ui,
            id.with("details"),
            &said,
            issue_room,
            size::NOTE,
            locale,
            palette,
        )
    });
    let details_height = details
        .as_ref()
        .map_or(0.0, |details| look::SPACE[2] + details.height());
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let height = lines.len() as f32 * line + issues_height + details_height + 2.0 * (PAD_Y + 1.0);
    // What the service refused, said as it appears, an alert: the sentence
    // and the issues with their places.
    crate::shell::access::live(
        ui,
        Rect::from_min_size(place.min, vec2(place.width(), height - details_height)),
        crate::shell::access::Tone::Alert,
    );
    frame(
        ui,
        Rect::from_min_size(place.min, vec2(place.width(), height)),
        palette.bad,
        palette,
    );
    let mut y = place.min.y + 1.0 + PAD_Y;
    glyph(ui, place.min.x + 3.0 + PAD_X, y, lines.first(), palette.bad);
    for text in &lines {
        text.paint_in_line(painter, pos2(text_left, y), line);
        y += line;
    }
    if !issue_lines.is_empty() {
        y += look::SPACE[1];
        for (index, lines) in issue_lines.iter().enumerate() {
            if index > 0 {
                y += look::SPACE[1];
            }
            for row in lines {
                for (x, text) in row {
                    text.paint_in_line(painter, pos2(issue_left + x, y), note);
                }
                y += note;
            }
        }
    }
    if let Some(details) = &details {
        y += look::SPACE[2];
        details.show(ui, pos2(issue_left, y), issue_room, palette, focus);
    }
    height
}
