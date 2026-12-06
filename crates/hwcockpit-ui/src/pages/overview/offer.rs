// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The offer of the setup, over everything else on the page, as the
//! window's setup store offers it or holds it back (`crate::setup`).
//!
//! Offered while nothing is regulated, nobody has said "Später" in this
//! window, and this session could set anything up at all; with the accent
//! down its left edge. Where the session
//! could not follow it the card says why instead of vanishing -
//! no output this build may write, or no right "Bedienen" - and offers
//! only to be hidden.
//!
//! "Einrichtung starten" opens the setup (`setup.reopen`), "Später" and
//! "Ausblenden" turn it down for this window (`setup.later`): both are the
//! window's one setup store (`crate::setup`), which the palette opens as well.

use egui::{CornerRadius, CursorIcon, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use super::head::{self, Head};
use super::{Cx, Overview, panel};
use crate::look::{self, Palette, mix_oklab, size};
use crate::shell::access::Told;
use crate::shell::focus::{Ring, activated};
use crate::shell::snapped;
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::words::Words;

/// The body's padding (10 px above, 12 px beside and below) and its gap
/// (8 px).
const PAD_TOP: f32 = look::SPACE[4];
const PAD_X: f32 = look::SPACE[5];
const PAD_BOTTOM: f32 = look::SPACE[5];
const GAP: f32 = look::SPACE[3];

/// The buttons: padded 5 px and 12 px, an edge, the body's type;
/// 8 px apart, 2 px further down than the gap.
const BUTTON_Y: f32 = 5.0;
const BUTTON_X: f32 = look::SPACE[5];
const BUTTON_GAP: f32 = look::SPACE[3];
const ACTIONS_TOP: f32 = look::SPACE[0];

/// The accent's edge down the left of an offer.
const ACCENT: f32 = 3.0;

/// Why the offer is withheld (`withheld`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Withheld {
    /// No output this build may write (ADR-0014).
    Writable,
    /// The session lacks the right "Bedienen".
    Operate,
}

/// Whether the card stands, and why it is withheld where it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Standing {
    /// The offer, to be taken up (`offered`).
    Offered,
    /// The reduced card (`withheld`).
    Withheld(Withheld),
}

impl Standing {
    fn withheld(self) -> Option<Withheld> {
        match self {
            Self::Offered => None,
            Self::Withheld(why) => Some(why),
        }
    }
}

/// What the card says: offered, withheld, or nothing (`setup.offered`,
/// `setup.withheld`).
fn standing(cx: &Cx<'_>, _overview: &Overview) -> Option<Standing> {
    let machine = crate::setup::Machine::of(cx.model);
    let setup = &cx.state.setup;
    if setup.offered(&machine) {
        return Some(Standing::Offered);
    }
    match setup.withheld(&machine)? {
        crate::setup::Withheld::Writable => Some(Standing::Withheld(Withheld::Writable)),
        crate::setup::Withheld::Operate => Some(Standing::Withheld(Withheld::Operate)),
    }
}

/// Whether the card is drawn at all (`setup.offered || setup.withheld`).
pub(crate) fn shown(cx: &Cx<'_>, overview: &Overview) -> bool {
    standing(cx, overview).is_some()
}

/// The card's sentences and buttons.
struct Said {
    offer: Option<&'static str>,
    note: &'static str,
    buttons: Vec<(&'static str, Kind)>,
}

/// A button's look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// The way in, in the accent.
    Primary,
    /// The way past, quieter.
    Ghost,
}

fn said(withheld: Option<Withheld>, words: &dyn Words) -> Said {
    match withheld {
        None => Said {
            offer: Some(words.setup_offer()),
            note: words.setup_what(),
            buttons: vec![
                (words.start_setup(), Kind::Primary),
                (words.setup_not_now(), Kind::Ghost),
            ],
        },
        Some(withheld) => Said {
            offer: (withheld != Withheld::Writable).then(|| words.setup_offer()),
            note: if withheld == Withheld::Writable {
                words.setup_no_writable()
            } else {
                words.setup_needs_operate()
            },
            buttons: vec![(words.setup_hide(), Kind::Ghost)],
        },
    }
}

/// The body laid out at a width: its lines and its height.
fn body(
    painter: &egui::Painter,
    width: f32,
    said: &Said,
    palette: &Palette,
) -> (Vec<Text>, Vec<Text>, f32) {
    let inner = width - 2.0 * PAD_X;
    let offer = said.offer.map_or_else(Vec::new, |offer| {
        wrapped(
            painter,
            offer,
            Face::Body,
            size::BODY,
            palette.ink,
            inner,
            0.0,
        )
    });
    let note = wrapped(
        painter,
        said.note,
        Face::Body,
        size::TEXT,
        palette.ink_dim,
        inner,
        0.0,
    );
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let mut height = PAD_TOP
        + line_height(size::TEXT) * note.len() as f32
        + GAP
        + ACTIONS_TOP
        + button_height()
        + PAD_BOTTOM;
    if !offer.is_empty() {
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        let lines = line_height(size::BODY) * offer.len() as f32;
        height += lines + GAP;
    }
    (offer, note, height)
}

fn button_height() -> f32 {
    line_height(size::BODY) + 2.0 * (BUTTON_Y + 1.0)
}

/// How tall the card comes out at `width`, its frame included.
pub(crate) fn height(ui: &Ui, width: f32, cx: &Cx<'_>, overview: &Overview) -> f32 {
    let Some(withheld) = standing(cx, overview).map(Standing::withheld) else {
        return 0.0;
    };
    let speech = cx.state.speech;
    let words: &dyn Words = &*speech;
    let painter = ui.painter();
    let inner = width - 2.0;
    let head = head::height(
        painter,
        inner,
        &Head {
            name: words.setup_heading(),
            ..Head::default()
        },
        &cx.palette,
    );
    let (_, _, body) = body(painter, inner, &said(withheld, words), &cx.palette);
    2.0 + head + body
}

/// Draws the card in `rect`.
#[expect(
    clippy::too_many_lines,
    reason = "the card's sentence and its buttons, in the document's order"
)]
pub(crate) fn show(ui: &Ui, rect: Rect, cx: &mut Cx<'_>, overview: &mut Overview) {
    let Some(withheld) = standing(cx, overview).map(Standing::withheld) else {
        return;
    };
    let speech = cx.state.speech;
    let words: &dyn Words = &*speech;
    let palette = cx.palette;
    let painter = ui.painter().clone();
    let inner = panel(ui, rect, &palette);
    let id = Id::NULL.with("overview-offer");
    // No glyph before the name (2026-11-21): the setup is about no device
    // and no kind of reading, and every glyph of the set would name a page
    // it is not.
    let placed = head::show(
        ui,
        id.with("head"),
        inner,
        &Head {
            name: words.setup_heading(),
            ..Head::default()
        },
        &palette,
        cx.state,
    );
    if withheld.is_none() {
        // The accent down the left edge, over the frame's own.
        let edge = Rect::from_min_size(rect.min, vec2(ACCENT, rect.height()));
        painter.rect_filled(
            snapped(ui, edge),
            CornerRadius {
                nw: 6,
                sw: 6,
                ne: 0,
                se: 0,
            },
            palette.accent,
        );
    }
    let said = said(withheld, words);
    let (offer, note, _) = body(&painter, inner.width(), &said, &palette);
    let left = inner.min.x + PAD_X;
    let mut y = inner.min.y + placed.height + PAD_TOP;
    for text in &offer {
        text.paint_in_line(&painter, pos2(left, y), line_height(size::BODY));
        y += line_height(size::BODY);
    }
    if !offer.is_empty() {
        y += GAP;
    }
    for text in &note {
        text.paint_in_line(&painter, pos2(left, y), line_height(size::TEXT));
        y += line_height(size::TEXT);
    }
    y += GAP + ACTIONS_TOP;
    let mut x = left;
    for (word, kind) in &said.buttons {
        let text = Text::new(
            &painter,
            word,
            Face::Body,
            size::BODY,
            0.0,
            if *kind == Kind::Ghost {
                palette.ink_dim
            } else {
                palette.ink
            },
        );
        let button = Rect::from_min_size(
            pos2(x, y),
            vec2(text.width() + 2.0 * (BUTTON_X + 1.0), button_height()),
        );
        let response = ui
            .interact(button, id.with(*word), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        cx.state
            .focus
            .stop(ui, &response, Ring::around(button, look::RADIUS));
        Told::button(text.text()).on(ui, &response);

        let hot = response.hovered();
        let boxed = snapped(ui, button);
        let (fill, edge, ink) = match kind {
            Kind::Primary => (
                Some(mix_oklab(
                    palette.accent,
                    if hot { 0.34 } else { 0.22 },
                    palette.bg_panel,
                )),
                palette.accent,
                palette.ink,
            ),
            Kind::Ghost => (
                None,
                if hot {
                    palette.line
                } else {
                    egui::Color32::TRANSPARENT
                },
                if hot { palette.ink } else { palette.ink_dim },
            ),
        };
        if let Some(fill) = fill {
            painter.rect_filled(boxed, crate::shell::radius(look::RADIUS), fill);
        }
        painter.rect_stroke(
            boxed,
            crate::shell::radius(look::RADIUS),
            Stroke::new(1.0, edge),
            StrokeKind::Inside,
        );
        Text::new(&painter, word, Face::Body, size::BODY, 0.0, ink).paint_in_line(
            &painter,
            pos2(button.min.x + 1.0 + BUTTON_X, button.min.y + 1.0 + BUTTON_Y),
            line_height(size::BODY),
        );
        if activated(ui, &response, false) {
            if *kind == Kind::Primary {
                cx.state.open_setup();
            } else {
                let state = &mut *cx.state;
                let mut desk = crate::setup::Desk {
                    calibrations: &mut state.calibrations,
                    identifications: &mut state.identifications,
                    requests: &mut state.requests,
                };
                state.setup.later(&mut desk);
            }
        }
        x = button.max.x + BUTTON_GAP;
    }
}
