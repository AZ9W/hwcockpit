// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The first-run setup, in place of the pages.
//!
//! Its own shape of the window, without the side bar (`shell.rs`,
//! `without_side`): four steps in a row, and nothing to wander off to in
//! between. The header and the banners about the service stay above it.
//! This frame draws the step indicator and the look every step shares - the
//! stage's heading and opening sentences, the banners, the panels with a
//! heading in a band, the lists of findings, the buttons and the bar at the
//! foot that stays in view while a long step scrolls, held at the foot of
//! `main`. The steps are modules beside this one
//! (`hardware.rs`, `calibrate.rs`, `preset.rs`, `done.rs`); what they do is
//! the window's setup store (`crate::setup`), and what a press asks of it
//! comes back here as a [`Did`], carried out with the bench and the desk.
//!
//! Each step's heading takes the keyboard as the step appears, without a
//! ring (`arrive`, `Landing::Heading`), so Tab starts at the top of the
//! step: the button that had it went with the step before.
//!
//! To a screen reader the setup is a region headed by its heading of the
//! second level, the step by one of the third, each panel a region headed
//! by one of the fourth; the presets, the progress and the refusals are
//! told. **Not built yet:** the step list as a list (its counted label, the
//! states behind the bullets), and the controls' descriptions.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
mod calibrate;
// The setup's cases that ask the drawn step, on the tests' window.
#[cfg(test)]
#[cfg(feature = "mock")]
mod cases;
mod done;
mod hardware;
mod notice;
mod preset;

use egui::{
    Color32, CornerRadius, CursorIcon, Id, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Ui,
    pos2, vec2,
};
use hwcockpit_config::FanRole;

use crate::components::panel;
use crate::look::{self, Palette, SPACE, mix_oklab, size};
use crate::model::Model;
use crate::presets::Preset;
use crate::setup::{Desk, Machine};
use crate::shell::access::Told;
use crate::shell::focus::{Landing, Ring, activated};
use crate::shell::icons::{self, Icon};
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::shell::{State, radius, snapped};
use crate::words::Words;

/// What the setup's steps keep from frame to frame.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SetupPage {
    /// The name typed into "Welcher Lüfter dreht gerade?", and the output it
    /// is for: rebuilt for every fan.
    pub(crate) name: Option<(String, String)>,
    /// The step whose heading took the keyboard as it appeared (`arrive`).
    arrived: Option<u8>,
}

/// What a press in a step asks of the setup.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Did {
    Later,
    /// "Verstanden" on the notice before the first step (ADR-0286).
    Understood,
    Forward,
    Back,
    MeasureAll,
    MeasureOne(String),
    Identify(String),
    Skip(String),
    Include(String),
    Stop,
    SpinAgain,
    Role(String, Option<FanRole>),
    Tachometer(String, String),
    Name(String, String),
    /// That no pump hangs on a port: stored by a session with the right to
    /// manage, said by the command line run elevated for one without it
    /// (ADR-0263).
    RuleOut(String),
    Preset(Preset),
    Sensor(String),
    CaseSensor(String),
    PumpCurve(bool),
    WithoutPreset,
    Save,
    Again,
    Finish,
}

/// The body's line, and the lines of the smaller types.
pub(super) fn line(at: f32) -> f32 {
    line_height(at)
}

/// The step's own title: 18 px, semibold, a little tighter.
const TITLE: f32 = 18.0;

/// The gap between the stage's parts (16 px).
pub(super) const STAGE_GAP: f32 = SPACE[7];

/// Two panels side by side above 840 px of window, one under the other
/// below.
pub(super) fn two_columns(ui: &Ui) -> bool {
    ui.ctx().content_rect().width() > 840.0
}

/// A paragraph broken to `width`, and how tall it stands.
pub(super) fn paragraph(
    painter: &Painter,
    text: &str,
    face: Face,
    at: f32,
    colour: Color32,
    width: f32,
) -> (Vec<Text>, f32) {
    let lines = wrapped(painter, text, face, at, colour, width, 0.0);
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let height = line(at) * lines.len() as f32;
    (lines, height)
}

/// Paints the lines of a paragraph from `at`; says how tall they stood.
pub(super) fn paint(painter: &Painter, lines: &[Text], at: Pos2, size: f32) -> f32 {
    let mut y = at.y;
    for text in lines {
        text.paint_in_line(painter, pos2(at.x, y), line(size));
        y += line(size);
    }
    y - at.y
}

/// A paragraph drawn at once; says how tall it stood.
#[expect(
    clippy::too_many_arguments,
    reason = "the paragraph, its type and its place"
)]
pub(super) fn say(
    painter: &Painter,
    text: &str,
    face: Face,
    at: f32,
    colour: Color32,
    left: f32,
    top: f32,
    width: f32,
) -> f32 {
    let (lines, _) = paragraph(painter, text, face, at, colour, width);
    paint(painter, &lines, pos2(left, top), at)
}

/// One run of a line made of several, each in a look of its own.
pub(super) struct Run<'a> {
    pub(super) text: &'a str,
    pub(super) face: Face,
    pub(super) colour: Color32,
}

/// Runs of one size flowed into lines of `width`, as inline text flows:
/// each line a list of its pieces with where they begin.
pub(super) fn flow(
    painter: &Painter,
    runs: &[Run<'_>],
    at: f32,
    width: f32,
) -> Vec<Vec<(Text, f32)>> {
    let mut lines: Vec<Vec<(Text, f32)>> = vec![Vec::new()];
    let mut x = 0.0;
    let mut first = true;
    for run in runs {
        for word in run.text.split(' ').filter(|word| !word.is_empty()) {
            let piece = if first {
                word.to_owned()
            } else {
                format!(" {word}")
            };
            let text = Text::new(painter, &piece, run.face, at, 0.0, run.colour);
            let bare = Text::new(painter, word, run.face, at, 0.0, run.colour);
            if !first && x + text.width() > width + 0.01 {
                lines.push(Vec::new());
                x = 0.0;
                let wide = bare.width();
                if let Some(last) = lines.last_mut() {
                    last.push((bare, 0.0));
                }
                x += wide;
            } else {
                let wide = text.width();
                if let Some(last) = lines.last_mut() {
                    last.push((text, x));
                }
                x += wide;
            }
            first = false;
        }
    }
    lines
}

/// Paints flowed lines from `at`; says how tall they stood.
pub(super) fn paint_flow(
    painter: &Painter,
    lines: &[Vec<(Text, f32)>],
    at: Pos2,
    size: f32,
) -> f32 {
    let mut y = at.y;
    for pieces in lines {
        for (text, x) in pieces {
            text.paint_in_line(painter, pos2(at.x + x, y), line(size));
        }
        y += line(size);
    }
    y - at.y
}

/// How a button looks: plain, primary, ghost, and the table's quiet ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Look {
    Plain,
    Primary,
    Ghost,
    /// Padded 1 px above and below and 8 px beside, at `size::NOTE`.
    Small,
}

impl Look {
    fn size(self) -> f32 {
        if self == Self::Small {
            size::NOTE
        } else {
            size::BODY
        }
    }

    fn pad(self) -> (f32, f32) {
        if self == Self::Small {
            (SPACE[3], 1.0)
        } else {
            (SPACE[5], 5.0)
        }
    }
}

/// How large a button stands with this word.
pub(super) fn button_size(painter: &Painter, word: &str, look: Look) -> egui::Vec2 {
    let text = Text::new(
        painter,
        word,
        Face::Body,
        look.size(),
        0.0,
        Color32::PLACEHOLDER,
    );
    let (x, y) = look.pad();
    vec2(
        text.width() + 2.0 * (x + 1.0),
        line(look.size()) + 2.0 * (y + 1.0),
    )
}

/// The height of a button of the body's size.
pub(super) fn button_height() -> f32 {
    line(size::BODY) + 2.0 * 6.0
}

/// Draws a button with its top left at `at`; says whether it was pressed
/// while it could be. Switched off it stands at 45 % and takes no press and
/// no focus.
#[expect(
    clippy::too_many_arguments,
    reason = "its place, its word, its look and the frame's state"
)]
pub(super) fn button(
    ui: &Ui,
    id: Id,
    at: Pos2,
    word: &str,
    look: Look,
    enabled: bool,
    palette: &Palette,
    state: &mut State,
) -> bool {
    let painter = ui.painter();
    let rect = Rect::from_min_size(at, button_size(painter, word, look));
    let response = if enabled {
        let response = ui
            .interact(rect, id, Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        state
            .focus
            .stop(ui, &response, Ring::around(rect, look::RADIUS));
        response
    } else {
        ui.interact(rect, id, Sense::hover())
            .on_hover_cursor(CursorIcon::NotAllowed)
    };
    // Named by its word, which it says once: its painted word is no text
    // of its own beside it.
    Told::button(word).disabled(!enabled).on(ui, &response);

    let hot = enabled && response.hovered();
    let fade = |colour: Color32| {
        if enabled {
            colour
        } else {
            colour.gamma_multiply(0.45)
        }
    };
    let (ground, edge, ink) = match look {
        Look::Plain | Look::Small => (
            Some(palette.bg_sunken),
            if hot { palette.ink_faint } else { palette.line },
            palette.ink,
        ),
        // The tint a background, `Canvas` in a contrast theme
        // (`Palette::tint`).
        Look::Primary => (
            Some(palette.tint(
                mix_oklab(
                    palette.accent,
                    if hot { 0.34 } else { 0.22 },
                    palette.bg_panel,
                ),
                palette.bg_panel,
            )),
            palette.accent,
            palette.ink,
        ),
        Look::Ghost => (
            None,
            if hot {
                palette.line
            } else {
                Color32::TRANSPARENT
            },
            if hot { palette.ink } else { palette.ink_dim },
        ),
    };
    let boxed = snapped(ui, rect);
    if let Some(ground) = ground {
        painter.rect_filled(boxed, radius(look::RADIUS), fade(ground));
    }
    painter.rect_stroke(
        boxed,
        radius(look::RADIUS),
        Stroke::new(1.0, fade(edge)),
        StrokeKind::Inside,
    );
    let (x, y) = look.pad();
    Text::new(painter, word, Face::Body, look.size(), 0.0, fade(ink)).paint_in_line(
        painter,
        pos2(rect.min.x + 1.0 + x, rect.min.y + 1.0 + y),
        line(look.size()),
    );
    enabled && activated(ui, &response, false)
}

/// The stage's title and its opening sentences; says how tall they stood
/// with the gap after them. The title is the step's heading of the third
/// level, under the setup's.
pub(super) fn stage_head(
    ui: &Ui,
    left: f32,
    top: f32,
    width: f32,
    title: &str,
    ledes: &[&str],
    palette: &Palette,
) -> f32 {
    let painter = ui.painter();
    let mut y = top;
    let spacing = -0.01 * TITLE;
    let mut widest: f32 = 0.0;
    for text in wrapped_spaced(painter, title, width, spacing, palette.ink) {
        text.paint_in_line(painter, pos2(left, y), line(TITLE));
        widest = widest.max(text.width());
        y += line(TITLE);
    }
    Told::heading(title, 3).at(
        ui,
        Id::NULL.with("setup stage heading"),
        Rect::from_min_max(pos2(left, top), pos2(left + widest, y)),
    );
    for lede in ledes {
        y += STAGE_GAP;
        y += say(
            painter,
            lede,
            Face::Body,
            size::BODY,
            palette.ink_dim,
            left,
            y,
            width,
        );
    }
    y - top
}

/// The title broken to `width` with its letter spacing.
fn wrapped_spaced(
    painter: &Painter,
    title: &str,
    width: f32,
    spacing: f32,
    colour: Color32,
) -> Vec<Text> {
    wrapped(painter, title, Face::Semibold, TITLE, colour, width, 0.0)
        .into_iter()
        .map(|text| Text::new(painter, text.text(), Face::Semibold, TITLE, spacing, colour))
        .collect()
}

/// Which edge a banner has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Edge {
    Plain,
    Warn,
    Bad,
}

/// The room a banner leaves its words: its edges, its padding, and the
/// glyph with its gap where it has one.
pub(super) fn banner_room(width: f32, glyph: bool) -> f32 {
    width - 3.0 - 1.0 - 2.0 * SPACE[5] - if glyph { size::BODY + SPACE[3] } else { 0.0 }
}

/// Draws a banner's frame round content `inner` tall from `top`, the glyph
/// beside the words where `glyph`; says where the words begin and how tall
/// the banner stood.
#[expect(
    clippy::too_many_arguments,
    reason = "its place, its content's height, its kind"
)]
pub(super) fn banner(
    ui: &Ui,
    left: f32,
    top: f32,
    width: f32,
    inner: f32,
    edge: Edge,
    glyph: bool,
    palette: &Palette,
) -> (Pos2, f32) {
    let painter = ui.painter();
    let height = inner + 2.0 * SPACE[3] + 2.0;
    let rect = Rect::from_min_size(pos2(left, top), vec2(width, height));
    // A bad one says what went wrong as it appears, an alert.
    if matches!(edge, Edge::Bad) {
        crate::shell::access::live(ui, rect, crate::shell::access::Tone::Alert);
    }
    let boxed = snapped(ui, rect);
    painter.rect_filled(boxed, radius(look::RADIUS), palette.bg_panel);
    painter.rect_stroke(
        boxed,
        radius(look::RADIUS),
        Stroke::new(1.0, palette.line),
        StrokeKind::Inside,
    );
    let colour = match edge {
        Edge::Plain => palette.line,
        Edge::Warn => palette.warn,
        Edge::Bad => palette.bad,
    };
    painter.rect_filled(
        snapped(ui, Rect::from_min_size(rect.min, vec2(3.0, height))),
        CornerRadius {
            nw: 6,
            sw: 6,
            ne: 0,
            se: 0,
        },
        colour,
    );
    let mut x = left + 3.0 + SPACE[5];
    let y = top + 1.0 + SPACE[3];
    if glyph {
        icons::paint(
            ui,
            Icon::Warning,
            Rect::from_min_size(pos2(x, y + 0.2 * size::BODY), vec2(size::BODY, size::BODY)),
            colour,
        );
        x += size::BODY + SPACE[3];
    }
    (pos2(x, y), height)
}

/// A banner of sentences: the first in the ink, the rest dimmer 4 px
/// under it, the first strong where `strong`; says how tall
/// it stood.
#[expect(
    clippy::too_many_arguments,
    reason = "its place, its sentences, its kind"
)]
pub(super) fn sentences(
    ui: &Ui,
    left: f32,
    top: f32,
    width: f32,
    said: &[(&str, bool)],
    edge: Edge,
    glyph: bool,
    palette: &Palette,
) -> f32 {
    let painter = ui.painter().clone();
    let room = banner_room(width, glyph);
    let laid: Vec<(Vec<Text>, f32)> = said
        .iter()
        .enumerate()
        .map(|(at, (text, strong))| {
            let colour = if at == 0 {
                palette.ink
            } else {
                palette.ink_dim
            };
            let face = if *strong { Face::Bold } else { Face::Body };
            paragraph(&painter, text, face, size::BODY, colour, room)
        })
        .collect();
    let inner: f32 = laid.iter().map(|(_, height)| height).sum::<f32>()
        + crate::shell::gaps(laid.len(), SPACE[1]);
    let (at, height) = banner(ui, left, top, width, inner, edge, glyph, palette);
    let mut y = at.y;
    for (index, (lines, _)) in laid.iter().enumerate() {
        if index > 0 {
            y += SPACE[1];
        }
        y += paint(&painter, lines, pos2(at.x, y), size::BODY);
    }
    height
}

/// A panel's heading in its band: the glyph, if any, in its
/// colour, then the words in capitals; says how tall the band stood with its
/// line.
pub(super) fn panel_head(
    ui: &Ui,
    left: f32,
    top: f32,
    width: f32,
    glyph: Option<(Icon, Color32)>,
    words: &str,
    palette: &Palette,
) -> f32 {
    let painter = ui.painter();
    let height = 2.0 * SPACE[3] + line(size::TEXT);
    panel::head(
        ui,
        None,
        left + 1.0,
        width - 2.0,
        top + 1.0,
        top + 1.0 + height,
        palette,
    );
    let mut x = left + 1.0 + SPACE[5];
    let y = top + 1.0 + SPACE[3];
    if let Some((icon, colour)) = glyph {
        icons::paint(
            ui,
            icon,
            Rect::from_min_size(
                pos2(x, y + (line(size::TEXT) - size::TEXT) / 2.0),
                vec2(size::TEXT, size::TEXT),
            ),
            colour,
        );
        x += size::TEXT + SPACE[2];
    }
    let said = Text::new(
        painter,
        &words.to_uppercase(),
        Face::Semibold,
        size::TEXT,
        0.08 * size::TEXT,
        palette.ink_dim,
    );
    said.paint_in_line(painter, pos2(x, y), line(size::TEXT));
    // The panel's heading, named by its words as written, not in capitals.
    Told::heading(words, 4).at(
        ui,
        Id::NULL.with(("setup panel heading", words)),
        Rect::from_min_size(pos2(x, y), vec2(said.width(), line(size::TEXT))),
    );
    1.0 + height + 1.0
}

/// A panel with a heading is a region named by it, what is drawn in it read
/// inside it.
/// Told once its frame is known.
pub(super) fn panel_region(ui: &Ui, name: &str, rect: Rect) {
    Told::new(egui::Role::Region)
        .named(name)
        .container()
        .keeps_texts()
        .at(ui, Id::NULL.with(("setup panel", name)), rect);
}

/// One finding of a list: a glyph, and the paragraphs
/// beside it - the first in the body's type, strong where it says so, the
/// rest at `size::TEXT`, dimmer, 2 px under it.
pub(super) struct Item<'a> {
    pub(super) glyph: Icon,
    pub(super) colour: Color32,
    pub(super) lines: Vec<ItemLine<'a>>,
}

/// One paragraph of a finding.
pub(super) struct ItemLine<'a> {
    pub(super) text: &'a str,
    pub(super) strong: bool,
    /// Set in the mono face at `size::SMALL`.
    pub(super) detail: bool,
}

impl<'a> ItemLine<'a> {
    pub(super) fn strong(text: &'a str) -> Self {
        Self {
            text,
            strong: true,
            detail: false,
        }
    }

    pub(super) fn plain(text: &'a str) -> Self {
        Self {
            text,
            strong: false,
            detail: false,
        }
    }

    pub(super) fn detail(text: &'a str) -> Self {
        Self {
            text,
            strong: false,
            detail: true,
        }
    }
}

/// The padding of a finding (10 px above and below, 12 px beside) and the
/// gap after its
/// glyph (10 px).
pub(super) const ITEM_Y: f32 = SPACE[4];
pub(super) const ITEM_X: f32 = SPACE[5];
pub(super) const ITEM_GAP: f32 = SPACE[4];

/// The room a finding leaves its words in a panel this wide.
pub(super) fn item_room(width: f32) -> f32 {
    width - 2.0 - 2.0 * ITEM_X - size::BODY - ITEM_GAP
}

/// The face, size and colour of a finding's paragraph.
pub(super) fn item_type(
    index: usize,
    item_line: &ItemLine<'_>,
    palette: &Palette,
) -> (Face, f32, Color32) {
    if item_line.detail {
        (Face::Mono, size::TEXT, palette.ink_dim)
    } else if index == 0 {
        (
            if item_line.strong {
                Face::Bold
            } else {
                Face::Body
            },
            size::BODY,
            palette.ink,
        )
    } else {
        (
            if item_line.strong {
                Face::Bold
            } else {
                Face::Body
            },
            size::TEXT,
            palette.ink_dim,
        )
    }
}

/// How tall a finding stands at `width`.
pub(super) fn item_height(
    painter: &Painter,
    item: &Item<'_>,
    width: f32,
    palette: &Palette,
) -> f32 {
    let room = item_room(width);
    let words: f32 = item
        .lines
        .iter()
        .enumerate()
        .map(|(index, item_line)| {
            let (face, at, colour) = item_type(index, item_line, palette);
            paragraph(painter, item_line.text, face, at, colour, room).1
                + if index > 0 { SPACE[0] } else { 0.0 }
        })
        .sum();
    2.0 * ITEM_Y + words.max(line(size::BODY))
}

/// Draws a finding from `top`; `first` has no line above it. Says how tall
/// it stood.
pub(super) fn item(
    ui: &Ui,
    left: f32,
    top: f32,
    width: f32,
    item: &Item<'_>,
    first: bool,
    palette: &Palette,
) -> f32 {
    let painter = ui.painter();
    if !first {
        painter.rect_filled(
            snapped(
                ui,
                Rect::from_min_size(pos2(left + 1.0, top), vec2(width - 2.0, 1.0)),
            ),
            0.0,
            palette.line_soft,
        );
    }
    let border = if first { 0.0 } else { 1.0 };
    let x = left + 1.0 + ITEM_X;
    let y = top + border + ITEM_Y;
    icons::paint(
        ui,
        item.glyph,
        Rect::from_min_size(pos2(x, y + 0.2 * size::BODY), vec2(size::BODY, size::BODY)),
        item.colour,
    );
    let words_x = x + size::BODY + ITEM_GAP;
    let room = item_room(width);
    let mut at = y;
    for (index, item_line) in item.lines.iter().enumerate() {
        if index > 0 {
            at += SPACE[0];
        }
        let (face, size_of, colour) = item_type(index, item_line, palette);
        at += say(
            painter,
            item_line.text,
            face,
            size_of,
            colour,
            words_x,
            at,
            room,
        );
    }
    border + item_height(painter, item, width, palette)
}

/// One part of the bar at the foot: a button, or the hint between them.
pub(super) enum Part<'a> {
    Button {
        id: &'static str,
        word: &'a str,
        look: Look,
        enabled: bool,
        did: Did,
    },
    Hint(String),
}

/// The bar's padding above and below (10 px) and its gaps (8 px between
/// rows, 12 px between parts), and the hint's least width (16 em).
const BAR_Y: f32 = SPACE[4];
const BAR_ROW_GAP: f32 = SPACE[3];
const BAR_GAP: f32 = SPACE[5];
const HINT_BASIS: f32 = 16.0 * size::BODY;

/// The bar's parts laid out in rows that wrap: each with
/// its place in the row and its width, and the rows' heights.
fn bar_rows(painter: &Painter, parts: &[Part<'_>], width: f32) -> Vec<Vec<(usize, f32, f32)>> {
    let base = |part: &Part<'_>| match part {
        Part::Button { word, look, .. } => button_size(painter, word, *look).x,
        Part::Hint(_) => HINT_BASIS,
    };
    let mut rows: Vec<Vec<(usize, f32)>> = vec![Vec::new()];
    let mut used = 0.0;
    for (index, part) in parts.iter().enumerate() {
        let wide = base(part);
        let row_empty = rows.last().is_none_or(Vec::is_empty);
        let needed = if row_empty {
            wide
        } else {
            used + BAR_GAP + wide
        };
        if !row_empty && needed > width + 0.01 {
            rows.push(Vec::new());
            used = wide;
        } else {
            used = needed;
        }
        if let Some(row) = rows.last_mut() {
            row.push((index, wide));
        }
    }
    rows.into_iter()
        .map(|row| {
            let taken: f32 = row.iter().map(|(_, wide)| wide).sum::<f32>()
                + crate::shell::gaps(row.len(), BAR_GAP);
            let grow = (width - taken).max(0.0);
            let mut x = 0.0;
            row.into_iter()
                .map(|(index, wide)| {
                    let wide = if matches!(parts[index], Part::Hint(_)) {
                        wide + grow
                    } else {
                        wide
                    };
                    let placed = (index, x, wide);
                    x += wide + BAR_GAP;
                    placed
                })
                .collect()
        })
        .collect()
}

/// How tall the bar stands at `width`.
pub(super) fn bar_height(
    painter: &Painter,
    parts: &[Part<'_>],
    width: f32,
    palette: &Palette,
) -> f32 {
    let rows = bar_rows(painter, parts, width);
    let heights: f32 = rows
        .iter()
        .map(|row| row_height(painter, parts, row, palette))
        .sum();
    1.0 + 2.0 * BAR_Y + heights + crate::shell::gaps(rows.len(), BAR_ROW_GAP)
}

fn row_height(
    painter: &Painter,
    parts: &[Part<'_>],
    row: &[(usize, f32, f32)],
    palette: &Palette,
) -> f32 {
    row.iter()
        .map(|(index, _, wide)| match &parts[*index] {
            Part::Button { .. } => button_height(),
            Part::Hint(text) => {
                paragraph(
                    painter,
                    text,
                    Face::Body,
                    size::NOTE,
                    palette.ink_faint,
                    *wide,
                )
                .1
            }
        })
        .fold(0.0, f32::max)
}

/// What the bar covers: itself where it stands in the flow; held above
/// `main`'s foot, also `main`'s padding beneath it down to the lower edge,
/// which the step scrolls under as well and would show through otherwise.
fn covered(bar: Rect, natural: f32, lower_edge: f32) -> Rect {
    if bar.min.y < natural {
        Rect::from_min_max(bar.min, pos2(bar.max.x, lower_edge.max(bar.max.y)))
    } else {
        bar
    }
}

/// Draws the bar at the foot of a step: from `natural`, or
/// held at the foot of `main` while the step scrolls under it; says what
/// was pressed.
pub(super) fn bar(
    ui: &Ui,
    left: f32,
    natural: f32,
    width: f32,
    parts: &[Part<'_>],
    palette: &Palette,
    state: &mut State,
) -> Vec<Did> {
    let painter = ui.painter().clone();
    let height = bar_height(&painter, parts, width, palette);
    // The room it takes at `main`'s foot, for what the keyboard reaches.
    state.foot_room = Some(height);
    // Held `main`'s padding above its foot, inside the scrolled area's
    // padding.
    let foot = ui.clip_rect().max.y - SPACE[7];
    let top = natural.min(foot - height);
    let region = state.focus.region();
    let rect = Rect::from_min_size(pos2(left, top), vec2(width, height));
    painter.rect_filled(
        covered(rect, natural, ui.clip_rect().max.y),
        0.0,
        palette.bg,
    );
    painter.rect_filled(
        snapped(ui, Rect::from_min_size(rect.min, vec2(width, 1.0))),
        0.0,
        palette.line,
    );
    let mut did = Vec::new();
    let mut y = top + 1.0 + BAR_Y;
    for row in bar_rows(&painter, parts, width) {
        let tall = row_height(&painter, parts, &row, palette);
        for (index, x, wide) in row {
            match &parts[index] {
                Part::Button {
                    id,
                    word,
                    look,
                    enabled,
                    did: then,
                } => {
                    let at = pos2(left + x, y + (tall - button_height()) / 2.0);
                    if button(
                        ui,
                        Id::NULL.with(("setup bar", *id)),
                        at,
                        word,
                        *look,
                        *enabled,
                        palette,
                        state,
                    ) {
                        did.push(then.clone());
                    }
                }
                Part::Hint(text) => {
                    let (lines, high) = paragraph(
                        &painter,
                        text,
                        Face::Body,
                        size::NOTE,
                        palette.ink_faint,
                        wide,
                    );
                    paint(
                        &painter,
                        &lines,
                        pos2(left + x, y + (tall - high) / 2.0),
                        size::NOTE,
                    );
                }
            }
        }
        y += tall + BAR_ROW_GAP;
    }
    // A button the keyboard reaches here is brought into sight by the
    // bar's place in the flow, not where it sticks.
    state.focus.shift_arrival(region, vec2(0.0, natural - top));
    did
}

/// The indicator's bullet (22 px) and the line between two steps.
const BULLET: f32 = 22.0;

#[expect(
    clippy::too_many_lines,
    reason = "the name and each step's bullet, its line and its word, in the row's order"
)]
/// Draws the head of the setup: its name and the four steps, with
/// the line under them; says how tall it stood.
fn top(
    ui: &Ui,
    left: f32,
    top: f32,
    width: f32,
    step: u8,
    palette: &Palette,
    words: &dyn Words,
) -> f32 {
    let painter = ui.painter();
    let row = BULLET.max(line(size::TEXT));
    let name = Text::new(
        painter,
        &words.setup_title().to_uppercase(),
        Face::Semibold,
        size::TEXT,
        0.08 * size::TEXT,
        palette.ink_dim,
    );
    let named = pos2(left, top + (row - line(size::TEXT)) / 2.0);
    name.paint_in_line(painter, named, line(size::TEXT));
    // `SETUP_TITLE`, the setup's heading.
    Told::heading(words.setup_title(), 2).at(
        ui,
        Id::NULL.with("setup heading"),
        Rect::from_min_size(named, vec2(name.width(), line(size::TEXT))),
    );
    let mut x = left + name.width() + 20.0;
    for (index, label) in words.setup_steps().iter().enumerate() {
        #[expect(clippy::cast_possible_truncation, reason = "four steps")]
        let number = index as u8 + 1;
        if index > 0 {
            painter.rect_filled(
                snapped(
                    ui,
                    Rect::from_min_size(pos2(x, top + row / 2.0 - 0.5), vec2(BULLET, 1.0)),
                ),
                0.0,
                palette.line,
            );
            x += BULLET + SPACE[3];
        }
        // In a contrast theme a border is `CanvasText` and a background
        // `Canvas`, the bullets of the steps done and of the current one
        // mixed with them.
        let (edge, ground, ink, label_ink, face) = match number.cmp(&step) {
            std::cmp::Ordering::Less => (
                if palette.forced.is_some() {
                    palette.line
                } else {
                    mix_oklab(palette.good, 0.45, palette.bg_sunken)
                },
                palette.bg_sunken,
                palette.good,
                palette.ink_dim,
                Face::Body,
            ),
            std::cmp::Ordering::Equal => (
                palette.accent,
                palette.tint(
                    mix_oklab(palette.accent, 0.22, palette.bg_panel),
                    palette.bg_panel,
                ),
                palette.ink,
                palette.ink,
                Face::Semibold,
            ),
            std::cmp::Ordering::Greater => (
                palette.line,
                palette.bg_sunken,
                palette.ink_faint,
                palette.ink_faint,
                Face::Body,
            ),
        };
        let begins = x;
        let bullet = Rect::from_min_size(pos2(x, top + (row - BULLET) / 2.0), vec2(BULLET, BULLET));
        painter.circle_filled(bullet.center(), BULLET / 2.0, ground);
        painter.circle_stroke(bullet.center(), BULLET / 2.0 - 0.5, Stroke::new(1.0, edge));
        if number < step {
            icons::paint(
                ui,
                Icon::Check,
                Rect::from_center_size(bullet.center(), vec2(size::NOTE, size::NOTE)),
                ink,
            );
        } else {
            let digit = Text::new(
                painter,
                &number.to_string(),
                Face::Mono,
                size::NOTE,
                0.0,
                ink,
            );
            digit.paint_in_line(
                painter,
                pos2(
                    bullet.center().x - digit.width() / 2.0,
                    bullet.center().y - line(size::NOTE) / 2.0,
                ),
                line(size::NOTE),
            );
        }
        x += BULLET + SPACE[3];
        let text = Text::new(painter, label, face, size::DETAIL, 0.0, label_ink);
        text.paint_in_line(
            painter,
            pos2(x, top + (row - line(size::DETAIL)) / 2.0),
            line(size::DETAIL),
        );
        if number == step {
            // The current step, in a contrast theme.
            let step = Rect::from_min_max(pos2(begins, top), pos2(x + text.width(), top + row));
            crate::shell::focus::chosen(painter, snapped(ui, step), 0.0, palette);
        }
        x += text.width() + SPACE[3];
    }
    let height = row + SPACE[4];
    painter.rect_filled(
        snapped(
            ui,
            Rect::from_min_size(pos2(left, top + height), vec2(width, 1.0)),
        ),
        0.0,
        palette.line,
    );
    height + 1.0
}

/// Draws the setup in the column, from its top; says how tall it came out.
pub(crate) fn show(ui: &Ui, column: Rect, model: &Model, state: &mut State) -> f32 {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let palette = state.palette();
    let left = column.min.x;
    let width = column.width();
    // Before the first step, and no step itself: what HardwareCockpit can do to the
    // hardware, until this account has read it (ADR-0286). Nought stands
    // for it where the steps count from one.
    let noticed = state.notice_due();
    let step = if noticed { 0 } else { state.setup.step() };
    let mut y = column.min.y;
    if !noticed {
        y += top(ui, left, y, width, step, &palette, words) + look::GAP;
    }
    // The step's heading takes the keyboard as it appears - the first step's
    // once the layout has come and it is drawn (`arrive`).
    let heading = step != 1 || model.layout.is_some();
    if heading && state.setup_page.arrived != Some(step) {
        state.setup_page.arrived = Some(step);
        state.focus.land(ui, Landing::Heading);
    }
    let machine = Machine::of(model);
    let (height, did) = match step {
        0 => notice::show(ui, left, y, width, &palette, words, state),
        1 => match model.layout.as_ref() {
            Some(_) => hardware::show(ui, left, y, width, model, &machine, &palette, words, state),
            None => (loading(ui, left, y, width, &palette, words), Vec::new()),
        },
        2 => calibrate::show(ui, left, y, width, model, &machine, &palette, words, state),
        3 => preset::show(ui, left, y, width, &machine, &palette, words, state),
        _ => done::show(ui, left, y, width, &machine, &palette, words, state),
    };
    // The setup, a region named by its heading, every step drawn in it.
    Told::new(egui::Role::Region)
        .named(words.setup_title())
        .container()
        .keeps_texts()
        .at(
            ui,
            Id::NULL.with("setup region"),
            Rect::from_min_max(column.min, pos2(column.max.x, y + height)),
        );
    let was_open = state.setup.open;
    for did in did {
        carry_out(did, &machine, state);
    }
    // Closed: the page the address names comes back at its top, as it was
    // mounted anew.
    if was_open && !state.setup.open {
        state.scroll = (None, 0.0);
        state.setup_page.arrived = None;
    }
    y + height - column.min.y
}

/// "Laden …" in a panel while the layout has not come.
fn loading(ui: &Ui, left: f32, top: f32, width: f32, palette: &Palette, words: &dyn Words) -> f32 {
    panel::sentence(
        ui,
        Rect::from_min_size(pos2(left, top), vec2(width, 0.0)),
        top,
        words.loading(),
        palette,
    )
}

/// Carries out what a press asked, with the bench and the desk.
fn carry_out(did: Did, machine: &Machine<'_>, state: &mut State) {
    if did == Did::Understood {
        // Read, and stored for this account; the first step comes at its
        // top, its heading taking the keyboard as any step's does.
        state.notice_understood();
        state.scroll = (None, 0.0);
        return;
    }
    let mut desk = Desk {
        calibrations: &mut state.calibrations,
        identifications: &mut state.identifications,
        requests: &mut state.requests,
    };
    let setup = &mut state.setup;
    match did {
        // Carried out above, with the whole state.
        Did::Understood => {}
        Did::Later => setup.later(&mut desk),
        Did::Finish => setup.finish(&mut desk),
        Did::Forward => setup.forward(machine),
        Did::Back => setup.back(),
        Did::MeasureAll => setup.measure_all(machine, &mut desk),
        Did::MeasureOne(control) => setup.measure_one(&control, machine, &mut desk),
        Did::Identify(control) => setup.identify(&control, machine, &mut desk),
        Did::Skip(control) => setup.skip(&control),
        Did::Include(control) => setup.include(&control),
        Did::Stop => setup.stop(&mut desk),
        Did::SpinAgain => setup.spin_again(machine, &mut desk),
        Did::Role(control, role) => setup.choose_role(&control, role, machine, &mut desk),
        Did::Tachometer(control, sensor) => setup.choose_tachometer(&control, &sensor),
        Did::Name(control, name) => setup.name(&control, &name, machine, &mut desk),
        Did::RuleOut(control) => {
            desk.calibrations
                .rule_out_pump(&control, machine.manage, desk.requests);
        }
        Did::Preset(preset) => setup.preset = preset,
        Did::Sensor(sensor) => setup.choose_sensor(&sensor),
        Did::CaseSensor(sensor) => setup.choose_case_sensor(&sensor),
        Did::PumpCurve(on) => setup.choose_pump_curve(on),
        Did::WithoutPreset => setup.without_preset(machine, &mut desk),
        Did::Save => setup.save(machine, &mut desk),
        Did::Again => {
            setup.reopen();
            state.setup_page = SetupPage::default();
        }
    }
}

/// Where a picture finds the setup, after the presses that lead there
/// (`pictures.rs`).
#[cfg(test)]
#[cfg(feature = "mock")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pictured {
    /// Opened from the palette by an account that has not read the notice:
    /// the notice before the first step (ADR-0286).
    Notice,
    /// Opened from the palette: the hardware.
    Hardware,
    /// "Weiter": the measuring step, before anything is measured.
    Calibrate,
    /// "Lüfter kalibrieren" pressed at the press's moment: the rear case fan
    /// measured, the words of its run so far heard.
    Measuring,
    /// The same once the run has ended and the next port was refused for
    /// want of an answer about a pump.
    Measured,
    /// The two waiting ports skipped and "Weiter": the presets.
    Preset,
    /// "Übernehmen und weiter" pressed on the presets: the summary.
    Done,
}

/// The output the setup measures first on the made-up machine: the rear
/// case fan, the one stored without a calibration.
#[cfg(test)]
#[cfg(feature = "mock")]
pub(crate) const MEASURED_FIRST: &str = "lpc/nct6779d/control/2";

/// The output after it, which nobody ruled a pump out for.
#[cfg(test)]
#[cfg(feature = "mock")]
const MEASURED_NEXT: &str = "lpc/nct6779d/control/4";

/// Puts the window's setup where the picture finds it: opened, walked to
/// its step, the words of the workbench taken in as the window took them.
#[cfg(test)]
#[cfg(feature = "mock")]
pub(crate) fn pictured(
    state: &mut State,
    model: &Model,
    what: Pictured,
    workbench: &[(&'static str, serde_json::Value)],
) {
    // Every picture of a step is one of an account that has read the notice.
    if what != Pictured::Notice {
        state.notice_read = crate::setup::NOTICE;
    }
    state.open_setup();
    let machine = Machine::of(model);
    match what {
        Pictured::Notice | Pictured::Hardware => {}
        Pictured::Calibrate => state.setup.stand(2, &[], &[], None, None),
        Pictured::Measuring => {
            state.setup.stand(
                2,
                &[MEASURED_FIRST, MEASURED_NEXT],
                &[MEASURED_NEXT],
                Some(MEASURED_FIRST),
                None,
            );
            state
                .calibrations
                .begin(MEASURED_FIRST, "lpc/nct6779d/fan/2", &mut state.requests);
            let asked = state.requests.take();
            for request in asked
                .into_iter()
                .filter(|request| request.method != "calibration.start")
            {
                state.requests.put_back(request);
            }
            state.calibrations.answered(
                crate::requests::Reply::CalibrationStarted,
                &Ok(serde_json::json!({})),
                &mut state.requests,
            );
            for (method, word) in workbench {
                if *method == "calibration.progress"
                    && let Ok(progress) =
                        serde_json::from_value::<hwcockpit_ipc::CalibrationProgress>(word.clone())
                {
                    state
                        .calibrations
                        .follow(Some(&progress), true, model.config_changes);
                }
            }
            let _ = state.calibrations.take_ended();
        }
        Pictured::Measured => {
            state.setup.stand(2, &[], &[], None, Some(MEASURED_FIRST));
            state.setup.failed.insert(
                MEASURED_NEXT.to_owned(),
                crate::setup::PortFailure {
                    problem: None,
                    refusal: Some(crate::bridge::Failure {
                        data: Some(serde_json::json!({ "reason": "pump_not_ruled_out" })),
                        ..crate::bridge::Failure::of(crate::bridge::FailureCode::Unsupported)
                    }),
                },
            );
        }
        Pictured::Preset | Pictured::Done => {
            state.setup.stand(3, &[], &[], None, None);
            state.setup.skip(MEASURED_FIRST);
            state.setup.skip(MEASURED_NEXT);
            if what == Pictured::Done {
                carry_out(Did::Save, &machine, state);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use egui::{Rect, pos2};

    use super::covered;

    /// Held above `main`'s foot, the bar covers `main`'s padding beneath it
    /// as well, down to the lower edge: what scrolls under it does not show
    /// between the bar and the edge. In the flow it covers itself alone.
    #[test]
    fn a_held_bar_covers_down_to_the_lower_edge_and_one_in_the_flow_only_itself() {
        let bar = Rect::from_min_max(pos2(24.0, 900.0), pos2(1200.0, 952.0));
        assert_eq!(
            covered(bar, 1400.0, 976.0),
            Rect::from_min_max(pos2(24.0, 900.0), pos2(1200.0, 976.0))
        );
        assert_eq!(covered(bar, 900.0, 976.0), bar);
    }
}
