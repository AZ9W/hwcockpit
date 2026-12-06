// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The overview as a grid of cards (F-050).
//!
//! How the machine stands comes first: the offer of the setup where there is
//! one, then the band of the system state across the page (ADR-0132) - with the
//! battery in it where there is one (ADR-0276) -, under it one card per piece
//! of hardware the service reads - the processor, each graphics adapter, the
//! memory - in a row they share in equal parts, then the hour behind it all,
//! and under the hour a card per drive and the interfaces' card, two to a row.
//! The battery has no card of its own (ADR-0276).
//!
//! **What stays here is the grid and everything that decides**: whether a
//! card exists at all, where it stands and how wide it is. Every card is a
//! module of its own (`offer.rs`, `state.rs`, `processor.rs`, `graphics.rs`, `memory.rs`,
//! `drives.rs`, `network.rs`); each says how tall it comes out
//! at a width ([`Cx`] is what it works that out from) and draws itself in
//! the rectangle it is given. The pieces every card draws are `head.rs`,
//! `hero.rs` and `metric.rs`; what every card works its figures out with is
//! `figures.rs`.
//!
//! **The grid**: twelve columns with
//! `GAP` between, by the page's width and not the window's. The offer, the
//! band and the hour across all twelve. The hardware's row a grid of its own
//! across the page: one card under the other below 700 px of the page, two
//! to a row from 700, all of them abreast from 900 where they are at most
//! three and from 1100 where they are four, never more than four to a row,
//! and the cards of a row stretched to one height. The tiles under the
//! hour six columns each from 700 px, so two fill a row, each as tall as
//! itself.
//!
//! **The page scrolls in `main`** (`shell.rs`): this draws from the top of
//! its column, however far that is scrolled, and says how tall it came out.

pub(crate) mod board;
pub(crate) mod board_choice;
pub(crate) mod cores;
pub(crate) mod drives;
pub(crate) mod figures;
pub(crate) mod graphics;
pub(crate) mod head;
pub(crate) mod held;
pub(crate) mod hero;
pub(crate) mod history_charts;
pub(crate) mod hours;
pub(crate) mod memory;
pub(crate) mod metric;
pub(crate) mod metrics;
pub(crate) mod network;
pub(crate) mod offer;
#[cfg(test)]
#[cfg(feature = "mock")]
mod pressed;
pub(crate) mod processor;
pub(crate) mod profile_switch;
pub(crate) mod state;
pub(crate) mod trouble;

use egui::{CornerRadius, Rect, Stroke, StrokeKind, Ui, pos2, vec2};
use hwcockpit_ipc::{DriveInfo, NetworkInfo};

use crate::look::{self, Palette, size};
use crate::model::Model;
use crate::polled::Turn;
use crate::requests::{Answer, Reply};
use crate::shell::State;
use crate::shell::snapped;
use crate::shell::text::{Face, Text, line_height};
use crate::shell::toasts::Toasts;
use crate::words::Words;

use self::figures::Lookup;

/// The memory's load, whose sensor says the service reports the machine's
/// memory at all.
pub(crate) const MEMORY_LOAD: &str = "memory/0/load/used";

/// From this width of the page the hardware's cards stand two to a row and
/// the tiles under the hour are six columns each.
const PAIRED_FROM: f32 = 700.0;

/// From this width all of the hardware's cards stand abreast where they are
/// at most [`EARLY`] (2026-10-12).
const EARLY_FROM: f32 = 900.0;

/// From this width four stand abreast.
const ABREAST_FROM: f32 = 1100.0;

/// The most cards that stand all abreast as early as [`EARLY_FROM`].
const EARLY: usize = 3;

/// The most cards one row of the hardware holds.
const ABREAST: usize = 4;

/// What the overview keeps from frame to frame.
#[derive(Debug, Clone, Default)]
pub(crate) struct Overview {
    /// The hour's window and pick.
    pub(crate) history: history_charts::History,
    /// What the band keeps: the board's choice open, the profile asked for
    /// (`state.rs`).
    pub(crate) band: state::Kept,
    /// Where the hour was drawn in the last frame, for the pictures that
    /// cut it out.
    pub(crate) hour_at: Option<Rect>,
}

impl Overview {
    /// The overview as the window opens, with the pick of its charts stored
    /// in `ui.json`.
    pub(crate) fn restored(chart_lines: Option<&str>) -> Self {
        Self {
            history: history_charts::History::restored(chart_lines),
            ..Self::default()
        }
    }

    /// An answer of the service to one of the overview's questions.
    pub(crate) fn answered(
        &mut self,
        reply: Reply,
        answer: &Answer,
        requests: &mut crate::requests::Requests,
        toasts: &mut Toasts,
        now: f64,
        words: &dyn Words,
    ) {
        state::answered(&mut self.band, reply, answer, requests, toasts, now, words);
    }
}

/// What a card works out what it draws from: the model, its lookups, the
/// colours - dimmed while what is on screen is no longer kept current -, the
/// service's clock, the frame's state, and the drives and interfaces the
/// window last asked for.
pub(crate) struct Cx<'a> {
    pub(crate) model: &'a Model,
    /// The three lookups of the layout and the frame.
    pub(crate) look: Lookup<'a>,
    /// The colours; `ink` is `ink_dim` while what is on screen is no
    /// longer kept current.
    pub(crate) palette: Palette,
    /// The moment of the page, by the window's clock, in milliseconds.
    pub(crate) now: u64,
    /// The frame's state: the keyboard, the tips, the questions, the route.
    pub(crate) state: &'a mut State,
    /// The drives as the service last described them (`drives`).
    pub(crate) drives: Vec<DriveInfo>,
    /// The network interfaces as it last described them (`interfaces`).
    pub(crate) interfaces: Vec<NetworkInfo>,
}

impl Cx<'_> {
    /// The catalogue the page speaks.
    pub(crate) fn words(&self) -> crate::words::Speech {
        self.state.speech
    }

    /// The span the overview's small hours are drawn over (ADR-0293): the
    /// processor's card, every graphics adapter's, every drive's, the
    /// network's and every held output's.
    pub(crate) fn small_span(&self) -> u32 {
        self.state.spans.shown(
            crate::charts::spans::key::OVERVIEW_SMALL,
            crate::charts::spans::kept_of(self.model),
        )
    }

    /// What a read of a source on a clock is told (`polled.rs`).
    pub(crate) fn turn(&self) -> Turn {
        Turn {
            now: self.state.now,
            connected: self.model.connected,
            renewed: self.model.layout.as_ref().map(|layout| layout.layout),
            hidden: self.state.hidden,
        }
    }
}

/// Draws a card's frame - `bg_panel` inside an edge of `line`
/// with the window's corner - and says the rectangle inside the edge.
pub(crate) fn panel(ui: &Ui, rect: Rect, palette: &Palette) -> Rect {
    let painter = ui.painter();
    let boxed = snapped(ui, rect);
    painter.rect_filled(boxed, crate::shell::radius(look::RADIUS), palette.bg_panel);
    painter.rect_stroke(
        boxed,
        crate::shell::radius(look::RADIUS),
        Stroke::new(1.0, palette.line),
        StrokeKind::Inside,
    );
    rect.shrink(1.0)
}

/// Draws the overview in its column, from its top; says how tall it came
/// out.
pub(crate) fn show(ui: &Ui, column: Rect, model: &Model, state: &mut State) -> f32 {
    let mut overview = std::mem::take(&mut state.overview);
    let height = draw(ui, column, model, &mut overview, state);
    state.overview = overview;
    height
}

#[expect(
    clippy::too_many_lines,
    reason = "the grid's rows in the document's order"
)]
fn draw(ui: &Ui, column: Rect, model: &Model, overview: &mut Overview, state: &mut State) -> f32 {
    let base = state.palette();
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    overview.hour_at = None;
    if model.layout.is_none() {
        return nothing_yet(ui, column, model, &base, words);
    }
    let palette = if model.connected {
        base
    } else {
        Palette {
            ink: base.ink_dim,
            ..base
        }
    };
    // The drives and the interfaces are asked for whatever the layout says:
    // the answer is what tells the page there are drives at all.
    let turn = Turn {
        now: state.now,
        connected: model.connected,
        renewed: model.layout.as_ref().map(|layout| layout.layout),
        hidden: state.hidden,
    };
    let drives = state.inventory.drives(turn, &mut state.requests).to_vec();
    let interfaces = state
        .inventory
        .interfaces(turn, &mut state.requests)
        .to_vec();
    let mut cx = Cx {
        model,
        look: Lookup::of(model),
        palette,
        now: model.clock.now_ms(),
        state,
        drives,
        interfaces,
    };
    let width = column.width();
    let left = column.min.x;
    let mut y = column.min.y;

    // 0. The offer of the setup, over everything else.
    if offer::shown(&cx, overview) {
        let height = offer::height(ui, width, &cx, overview);
        offer::show(
            ui,
            Rect::from_min_size(pos2(left, y), vec2(width, height)),
            &mut cx,
            overview,
        );
        y += height + look::GAP;
    }

    // 1. How the machine stands, across the whole width: worked out once
    // for its height, its drawing and the hour's charts.
    let band = {
        let speech = cx.state.speech;
        state::Band::of(&cx, &*speech)
    };
    let height = state::height(ui, width, &band, &cx);
    state::show(
        ui,
        Rect::from_min_size(pos2(left, y), vec2(width, height)),
        &band,
        &mut cx,
        overview,
    );
    y += height + look::GAP;

    // The label of the small hours of every card (ADR-0293), in a row of
    // its own over the hardware's cards.
    {
        let kept = crate::charts::spans::kept_of(cx.model);
        let palette = cx.palette;
        y += crate::components::span_label::small_row(
            ui,
            egui::Id::NULL.with("overview-small"),
            crate::charts::spans::key::OVERVIEW_SMALL,
            left,
            width,
            0.0,
            y - look::GAP,
            kept,
            &palette,
            cx.state,
            words,
        ) - look::GAP
            + look::SPACE[2];
    }

    // 2. to 4. The hardware's cards, in a row they share in equal parts.
    let mut hardware: Vec<Card> = Vec::new();
    if processor::shown(&cx) {
        hardware.push(Card::Processor);
    }
    hardware.extend((0..graphics::count(&cx)).map(Card::Graphics));
    if memory::shown(&cx) {
        hardware.push(Card::Memory);
    }
    if !hardware.is_empty() {
        let abreast = abreast_of(width, hardware.len());
        y = row_of(
            ui, &hardware, abreast, true, left, y, width, &mut cx, overview,
        );
    }

    // 5. The hour behind the band and the cards, across the whole width.
    let barred = band.barred();
    let hour_top = y;
    let speech = cx.state.speech;
    let height = history_charts::show(
        ui,
        Rect::from_min_max(pos2(left, y), pos2(column.max.x, column.max.y.max(y))),
        model,
        &mut overview.history,
        &cx.state.spans,
        &barred,
        &cx.palette,
        &mut cx.state.focus,
        &*speech,
    );
    // A pick of the sheet of lines, for the next start.
    if let Some(lines) = overview.history.take_remember() {
        cx.state
            .remember(crate::shell::state::Keep::ChartLines(lines));
    }
    // A span chosen at a chart's label, drawn from the next frame and kept
    // (ADR-0293).
    if let Some((key, minutes)) = overview.history.take_chosen() {
        cx.state.choose_span(key, minutes);
    }
    if height > 0.0 {
        overview.hour_at = Some(Rect::from_min_size(
            pos2(left, hour_top),
            vec2(width, height),
        ));
        y += height + look::GAP;
    }

    // 6. and 7. A card per drive and the interfaces' card: six columns each
    // from 700 px, in this order. The battery stands in the band, with no
    // card here (ADR-0276).
    let mut tiles: Vec<Card> = (0..drives::count(&cx)).map(Card::Drive).collect();
    if network::shown(&cx) {
        tiles.push(Card::Network);
    }
    if !tiles.is_empty() {
        let abreast = if width >= PAIRED_FROM { 2 } else { 1 };
        y = row_of(
            ui, &tiles, abreast, false, left, y, width, &mut cx, overview,
        );
    }
    (y - look::GAP - column.min.y).max(0.0)
}

/// How many of the hardware's `count` cards stand abreast on a page this
/// wide: one under the other below 700 px, two to a row from 700,
/// all of them from 900 where they are at most three and from 1100 where
/// they are four, never more than four.
fn abreast_of(width: f32, count: usize) -> usize {
    if width >= ABREAST_FROM {
        count.min(ABREAST)
    } else if width >= EARLY_FROM {
        if count <= EARLY { count } else { 2 }
    } else if width >= PAIRED_FROM {
        count.min(2)
    } else {
        1
    }
}

/// A card of the rows the grid lays out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Card {
    Processor,
    Graphics(usize),
    Memory,
    Drive(usize),
    Network,
}

impl Card {
    fn height(self, ui: &Ui, width: f32, cx: &Cx<'_>, overview: &Overview) -> f32 {
        match self {
            Self::Processor => processor::height(ui, width, cx, overview),
            Self::Graphics(index) => graphics::height(ui, index, width, cx, overview),
            Self::Memory => memory::height(ui, width, cx, overview),
            Self::Drive(index) => drives::height(ui, index, width, cx, overview),
            Self::Network => network::height(ui, width, cx, overview),
        }
    }

    fn show(self, ui: &Ui, rect: Rect, cx: &mut Cx<'_>, overview: &mut Overview) {
        match self {
            Self::Processor => processor::show(ui, rect, cx, overview),
            Self::Graphics(index) => graphics::show(ui, index, rect, cx, overview),
            Self::Memory => memory::show(ui, rect, cx, overview),
            Self::Drive(index) => drives::show(ui, index, rect, cx, overview),
            Self::Network => network::show(ui, rect, cx, overview),
        }
    }
}

/// Lays `cards` out `abreast` to a row, `GAP` apart each way, from `y`;
/// `stretch` makes the cards of a row one height (the hardware's row),
/// otherwise each is as tall as itself. Says where
/// the next row would begin.
#[expect(
    clippy::too_many_arguments,
    reason = "the cards, how they stand, where, and what they draw from"
)]
fn row_of(
    ui: &Ui,
    cards: &[Card],
    abreast: usize,
    stretch: bool,
    left: f32,
    mut y: f32,
    width: f32,
    cx: &mut Cx<'_>,
    overview: &mut Overview,
) -> f32 {
    let abreast = abreast.max(1);
    #[expect(clippy::cast_precision_loss, reason = "a handful of cards")]
    let each = (width - look::GAP * (abreast - 1) as f32) / abreast as f32;
    for row in cards.chunks(abreast) {
        let heights: Vec<f32> = row
            .iter()
            .map(|card| card.height(ui, each, cx, overview))
            .collect();
        let tallest = heights.iter().copied().fold(0.0, f32::max);
        for (at, (card, height)) in row.iter().zip(&heights).enumerate() {
            #[expect(clippy::cast_precision_loss, reason = "a handful of cards")]
            let x = left + at as f32 * (each + look::GAP);
            let own = *height;
            let height = if stretch { tallest } else { own };
            let rect = Rect::from_min_size(pos2(x, y), vec2(each, height));
            #[cfg(test)]
            #[cfg(feature = "mock")]
            noted::with(|noted| {
                noted.cards.push(noted::Card {
                    which: format!("{card:?}"),
                    rect,
                    own,
                });
            });
            card.show(ui, rect, cx, overview);
        }
        y += tallest + look::GAP;
    }
    y
}

/// The page before the service named any hardware: one panel with the
/// sentence that says why; says how tall it came out.
fn nothing_yet(ui: &Ui, column: Rect, model: &Model, palette: &Palette, words: &dyn Words) -> f32 {
    let said = if model.connection.is_none() {
        words.loading()
    } else if model.connected {
        words.no_layout()
    } else {
        // Nobody reported nothing; nobody reported at all.
        words.no_layout_offline()
    };
    let painter = ui.painter();
    let line = line_height(size::BODY);
    let pad = look::SPACE[5];
    let lines = crate::shell::text::wrapped(
        painter,
        said,
        Face::Body,
        size::BODY,
        palette.ink_faint,
        column.width() - 2.0 * (pad + 1.0),
        0.0,
    );
    #[expect(clippy::cast_precision_loss, reason = "a line or two")]
    let height = 2.0 * (pad + 1.0) + line * lines.len() as f32;
    let inner = panel(
        ui,
        Rect::from_min_size(column.min, vec2(column.width(), height)),
        palette,
    );
    let mut y = inner.min.y + pad;
    for text in &lines {
        text.paint_in_line(painter, pos2(inner.min.x + pad, y), line);
        y += line;
    }
    let _ = (CornerRadius::ZERO, Text::width);
    height
}

/// The boxes the overview laid out in a frame, for the probes of the band,
/// the hardware's cards, the memory's ring, a drive's second column and an
/// interface's hour (`testing/sweeps/overview.rs`):
/// nothing painted says where a part ends or how tall a card is of itself,
/// so the drawing code says it. Kept per thread, as every
/// test draws its window on its own.
#[cfg(test)]
#[cfg(feature = "mock")]
pub(crate) mod noted {
    use std::cell::RefCell;

    use egui::Rect;

    /// The band of the system state.
    #[derive(Debug, Clone, PartialEq)]
    pub(crate) struct Band {
        /// The band by its frame.
        pub(crate) rect: Rect,
        /// Its head inside the frame.
        pub(crate) head: Rect,
        /// Its parts in their order, each by its name (`warmest`,
        /// `battery`, `alarms`, `loop`, `running`).
        pub(crate) parts: Vec<(&'static str, Rect)>,
    }

    /// One card of a row of the grid.
    #[derive(Debug, Clone, PartialEq)]
    pub(crate) struct Card {
        /// Which card: `Processor`, `Graphics(0)`, `Memory`, `Drive(1)` ….
        pub(crate) which: String,
        /// Where it was drawn: as tall as its row where the row stretches.
        pub(crate) rect: Rect,
        /// How tall it is of itself.
        pub(crate) own: f32,
    }

    /// The memory's card inside its frame.
    #[derive(Debug, Clone, PartialEq)]
    pub(crate) struct Memory {
        /// Its width inside the frame, which its form follows.
        pub(crate) width: f32,
        /// The dial with its caption and the list of its parts.
        pub(crate) dial: Rect,
        pub(crate) parts: Rect,
        /// The ring's side and the programs' box.
        pub(crate) ringside: Rect,
        pub(crate) programs: Rect,
        /// How wide the ring is drawn, and the size of its figure.
        pub(crate) ring: f32,
        pub(crate) figure: f32,
    }

    /// The second column of a drive's card: its life and its activity
    /// (`drives.rs`).
    #[derive(Debug, Clone, PartialEq)]
    pub(crate) struct Second {
        /// The drive's prefix.
        pub(crate) drive: String,
        /// Where its content stands.
        pub(crate) rect: Rect,
        /// Whether it stands beside the ring and its rows.
        pub(crate) beside: bool,
    }

    /// The hour of a connected interface on the network card (`network.rs`,
    /// asked for on 2026-11-22).
    #[derive(Debug, Clone, PartialEq)]
    pub(crate) struct Hour {
        /// The interface's prefix.
        pub(crate) interface: String,
        /// Where its content stands: its heading and its chart.
        pub(crate) rect: Rect,
        /// Whether it stands beside the interface's name and rates.
        pub(crate) beside: bool,
    }

    /// What one frame laid out.
    #[derive(Debug, Clone, Default, PartialEq)]
    pub(crate) struct Noted {
        pub(crate) band: Option<Band>,
        pub(crate) cards: Vec<Card>,
        pub(crate) memory: Option<Memory>,
        pub(crate) seconds: Vec<Second>,
        pub(crate) hours: Vec<Hour>,
    }

    thread_local! {
        static NOTED: RefCell<Noted> = RefCell::new(Noted::default());
    }

    pub(crate) fn with(note: impl FnOnce(&mut Noted)) {
        NOTED.with_borrow_mut(note);
    }

    /// Everything laid out on this thread since this was last asked.
    pub(crate) fn take() -> Noted {
        NOTED.with_borrow_mut(std::mem::take)
    }
}

#[cfg(test)]
mod tests {
    //! The grid's own decision: how many of
    //! the hardware's cards share a row.

    use super::*;

    /// "opens with the state across the grid and puts the hardware's cards
    /// in a row of their own": one card, so one abreast - and one, not two,
    /// on a page of middle width.
    #[test]
    fn one_card_stands_alone_in_its_row_at_every_width() {
        for width in [600.0, 800.0, 1000.0, 1240.0] {
            assert_eq!(abreast_of(width, 1), 1, "{width}");
        }
        // Two to a row from 700, all of three from 900, four from 1100.
        assert_eq!(abreast_of(699.0, 3), 1);
        assert_eq!(abreast_of(700.0, 3), 2);
        assert_eq!(abreast_of(900.0, 3), 3);
        assert_eq!(abreast_of(900.0, 4), 2);
        assert_eq!(abreast_of(1100.0, 4), 4);
        assert_eq!(abreast_of(1100.0, 6), 4);
    }
}
