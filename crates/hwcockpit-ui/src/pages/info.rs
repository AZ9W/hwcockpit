// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What this program is, which builds it is made of, and under which
//! licences (ADR-0095, ADR-0128): the head band (`band.rs`), the list of
//! builds (`table.rs`), the connection (`link.rs`), the files
//! (`places.rs`), the Windows (`windows.rs`), what the emergency rules watch
//! and what they do not (`watched.rs`, NF-014), what HardwareCockpit can do to the
//! hardware, to be read again (`notice.rs`, ADR-0286), the licences
//! (`licences.rs`), and what they are drawn from (`facts.rs`, `parts.rs`,
//! `held.rs`).
//!
//! # Everything at once
//!
//! The head band, the list of builds across the page, the connection to the
//! service and the files side by side from a page of 760 px - one under the
//! other below it -, each as tall as their row, the Windows under them as
//! wide as both, what the emergency rules watch under it as wide (NF-014),
//! and the licences across the page. A page and not a dialog,
//! scrolled in `main` like every other.
//!
//! # It opens no folder, and it goes nowhere
//!
//! The paths are text with a button that copies them; nothing opens Explorer, and **no network**: no address, no
//! search for updates, nothing fetched when the page is opened. The update check of ADR-0005 is planned and not
//! built, and not before 1.0 (ADR-0227) - the band's promise says so -, and this page neither shows nor starts
//! one. What the page asks as it opens is Windows, twice: which build the window is and which the command line
//! beside it is (`Errand::WindowBuild`, `Errand::CliBuild`), both answered on this machine.
//!
//! # One thing is asked again and again
//!
//! How much memory the window holds (ADR-0137): asked when the page opens
//! and every five seconds while it is shown and the window not minimised
//! ([`Polled`], as the service's page asks Windows about the service); the
//! page left, the clock is gone ([`Info::reopen`]). A question that failed
//! is an answer of its own: the row then says its figure is missing, not the
//! figure of five seconds before. The service's own figure needs no
//! question: it comes with the status.
//!
//! # Where the service is silent, so is this page
//!
//! The service's build, the protocol, the driver, the rights of this session
//! and the Windows come from the service; while it is gone those say "nicht
//! verbunden" and nothing else - not the answer from before the outage,
//! which the model still holds. What is the window's own stands either way.
//!
//! # The layout
//!
//! Measured on 2026-11-01 at 1240 by 1900: the
//! band from 68.39, 115.17 high; the list from 195.56, 366.77 high; the two
//! cards from 574.33, 482.50 wide with 12 between them and 426.72 high; the
//! Windows from 1013.05, 247.23 high; the licences from 1272.28, 416.13
//! high. At 1700 the same, the cards 712.50 wide.
//!
//! The marks open their sheets (`explain.rs`).
//!
//! A dash where the service reports no figure is a stop that says why, with
//! "fehlt" behind it for a screen reader (`value_missing`).
//!
//! To a screen reader the band and each card are regions named by their
//! headings, the band's of the first level and the cards' of the second
//! (`settings::card_region`), their texts and
//! controls read under them.
//!
//! The list of builds is a table to a screen reader in either of its
//! forms, named by its card's heading: its heads, each row's head and its
//! cells, the one across a program's three columns spanning them
//! (`table.rs`).

mod band;
pub(crate) mod facts;
pub(crate) mod held;
mod licences;
mod link;
mod notice;
pub(crate) mod parts;
mod places;
mod table;
mod watched;
mod windows;

use egui::{Id, Rect, Ui, pos2, vec2};
use hwcockpit_ipc::Right;

use self::held::{HELD_EVERY, MemoryHeld, WindowHeld};
use self::parts::{CliBuild, Known, foot_of, parts_of, report_of, verdict_of};
use crate::components::{copy_text, panel};
use crate::look::{self, Palette};
use crate::memory::Held;
use crate::model::Model;
use crate::polled::{Polled, Turn};
use crate::requests::{Answer, Errand, Reply, Requests};
use crate::service::ProgramBuild;
use crate::shell::State;
use crate::words::Words;

/// From how wide a page the two cards stand side by side.
pub(crate) const TWO_COLUMNS: f32 = 760.0;

/// What the info page keeps from frame to frame.
#[derive(Debug)]
pub(crate) struct Info {
    /// Which build this window is, once Windows has said (`mine`).
    mine: Option<ProgramBuild>,
    /// Which build the command line beside it is (`cli`).
    cli: CliBuild,
    /// Whether the two were asked for since the page opened.
    recalled: bool,
    /// The clock that asks what the window holds, and its last answer.
    clock: Polled<WindowHeld>,
    /// The question the clock has out, by its number, and its round.
    in_clock: Option<(u64, u64)>,
    /// Counts the questions about the memory, across the page's openings, so
    /// that an answer to a question of before lands nowhere.
    asks: u64,
    /// The moment the Windows' uptime is reckoned to, in seconds since 1970:
    /// taken once, when the page is made - it does not tick.
    opened_at: Option<u64>,
}

impl Default for Info {
    fn default() -> Self {
        Self {
            mine: None,
            cli: CliBuild::Asking,
            recalled: false,
            clock: Polled::new(HELD_EVERY, None),
            in_clock: None,
            asks: 0,
            opened_at: None,
        }
    }
}

impl Info {
    /// The page opened anew - from another page, or in a window opened again
    /// from the tray: what it kept goes, and the clock with it. The numbers go on.
    pub(crate) fn reopen(&mut self) {
        let asks = self.asks;
        *self = Self {
            asks,
            ..Self::default()
        };
    }

    /// Whether this answer is one of the page's.
    pub(crate) fn asks(reply: Reply) -> bool {
        matches!(
            reply,
            Reply::InfoBuild | Reply::CliBuild | Reply::MemoryHeld(_)
        )
    }

    /// What the page does on every frame before it is drawn: the two builds
    /// asked for once, the memory on the clock, the uptime's moment taken.
    pub(crate) fn follow(&mut self, now_ms: u64, now: f64, hidden: bool, requests: &mut Requests) {
        if !self.recalled {
            self.recalled = true;
            requests.run(Errand::WindowBuild, Reply::InfoBuild);
            requests.run(Errand::CliBuild, Reply::CliBuild);
        }
        self.opened_at.get_or_insert(now_ms / 1000);
        // Not tied to the connection: Windows answers it either way.
        let turn = Turn {
            now,
            connected: true,
            renewed: None,
            hidden,
        };
        if let Some(round) = self.clock.read(turn) {
            self.asks += 1;
            requests.run(Errand::MemoryHeld, Reply::MemoryHeld(self.asks));
            self.in_clock = Some((self.asks, round));
        }
    }

    /// Takes an answer to one of the page's questions: a build that does not
    /// come leaves nothing to name and says nothing of it; a memory that does
    /// not come is a missing figure.
    pub(crate) fn answered(&mut self, reply: Reply, answer: &Answer) {
        match reply {
            Reply::InfoBuild => {
                if let Some(mine) = answer
                    .as_ref()
                    .ok()
                    .and_then(|value| serde_json::from_value(value.clone()).ok())
                {
                    self.mine = Some(mine);
                }
            }
            Reply::CliBuild => {
                if let Some(cli) = answer.as_ref().ok().and_then(|value| {
                    serde_json::from_value::<Option<ProgramBuild>>(value.clone()).ok()
                }) {
                    self.cli = cli.map_or(CliBuild::Unnamed, CliBuild::Named);
                }
            }
            Reply::MemoryHeld(number) => {
                let Some((asked, round)) = self.in_clock else {
                    return;
                };
                if asked != number {
                    return;
                }
                self.in_clock = None;
                let held = answer
                    .as_ref()
                    .ok()
                    .and_then(|value| serde_json::from_value::<Held>(value.clone()).ok())
                    .map(|window| MemoryHeld { window });
                self.clock.landed(round, Some(Some(held)));
            }
            _ => {}
        }
    }

    /// The last answer about what the window holds.
    fn held(&self) -> &WindowHeld {
        self.clock.value()
    }
}

/// Draws the page in its column, from its top; says how tall it came out.
pub(crate) fn show(ui: &Ui, column: Rect, model: &Model, state: &mut State) -> f32 {
    let mut page = std::mem::take(&mut state.info);
    let height = draw(ui, column, model, &mut page, state);
    state.info = page;
    height
}

/// A card beside another whose height is its row's: its ground reserved,
/// its head and body drawn; says the ground and how tall its content came
/// out.
fn cell(
    ui: &Ui,
    left: f32,
    top: f32,
    width: f32,
    name: &str,
    palette: &Palette,
    body: impl FnOnce(f32, f32, f32) -> f32,
) -> (egui::layers::ShapeIdx, f32) {
    let ground = panel::ground(ui);
    let under = crate::pages::settings::card_head(ui, left, top, width, name, None, palette);
    let end = body(left + 1.0, under, width - 2.0);
    (ground, end + 1.0 - top)
}

#[expect(
    clippy::too_many_lines,
    reason = "the page's cards in the document's order, and what they are drawn from"
)]
fn draw(ui: &Ui, column: Rect, model: &Model, page: &mut Info, state: &mut State) -> f32 {
    let palette = state.palette();
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let id = Id::NULL.with("info");
    page.follow(
        model.clock.now_ms(),
        state.now,
        state.hidden,
        &mut state.requests,
    );
    if let Some(due) = page.clock.next_due() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(
                (due - state.now).max(0.0),
            ));
    }
    let connected = model.connected;
    let rights: Vec<Right> = if connected {
        model
            .connection
            .as_ref()
            .map(|connection| connection.rights.clone())
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let schema = model
        .profiles
        .as_ref()
        .and_then(|profiles| profiles.stored.as_ref())
        .map(|stored| stored.0.config.schema_version);
    let known = Known {
        connected,
        problem: model
            .connection
            .as_ref()
            .and_then(|connection| connection.problem),
        info: model.info.as_ref(),
        mine: page.mine.as_ref(),
        cli: &page.cli,
        schema,
        held: page.held(),
        service_held: model
            .status
            .as_ref()
            .map(|status| status.process_memory_bytes),
    };
    let parts = parts_of(&known, words);
    let foot = foot_of(&known, words);
    let verdict = verdict_of(&parts, words);

    let left = column.min.x;
    let width = column.width();
    let mut y = column.min.y;

    // The head band.
    let (band_height, report) = band::show(
        ui,
        id.with("band"),
        left,
        y,
        width,
        page.mine.as_ref(),
        verdict.as_ref(),
        &palette,
        state,
    );
    if report {
        copy_text::copy(ui, state, report_of(&parts, words));
    }
    y += band_height + look::GAP;

    // The list of builds.
    y += table::show(
        ui,
        id.with("parts"),
        left,
        y,
        width,
        &table::List {
            parts: &parts,
            foot: &foot,
        },
        &palette,
        state,
    ) + look::GAP;

    // The connection and the files, side by side where there is room.
    let two = width >= TWO_COLUMNS;
    let half = if two {
        (width - look::GAP) / 2.0
    } else {
        width
    };
    let row_top = y;
    let (link_ground, link_height) = cell(
        ui,
        left,
        y,
        half,
        words.info_api(),
        &palette,
        |inside, top, inside_width| {
            link::body(
                ui,
                id.with("link"),
                inside,
                top,
                inside_width,
                &link::Link {
                    connected,
                    protocol: model
                        .info
                        .as_ref()
                        .filter(|_| connected)
                        .map(|info| info.protocol),
                    held: &rights,
                },
                &palette,
                state,
            )
        },
    );
    let places_left = if two { left + half + look::GAP } else { left };
    let places_top = if two {
        row_top
    } else {
        row_top + link_height + look::GAP
    };
    let log_folder = model
        .info
        .as_ref()
        .and_then(|info| info.logging.directory.as_deref());
    let (places_ground, places_height) = cell(
        ui,
        places_left,
        places_top,
        half,
        words.info_places(),
        &palette,
        |inside, top, inside_width| {
            places::body(
                ui,
                id.with("places"),
                inside,
                top,
                inside_width,
                log_folder,
                &palette,
                state,
            )
        },
    );
    let (link_frame, places_frame) = if two {
        let row = link_height.max(places_height);
        (row, row)
    } else {
        (link_height, places_height)
    };
    let link_rect = Rect::from_min_size(pos2(left, row_top), vec2(half, link_frame));
    panel::frame(ui, link_ground, link_rect, &palette);
    crate::pages::settings::card_region(ui, words.info_api(), link_rect);
    let places_rect = Rect::from_min_size(pos2(places_left, places_top), vec2(half, places_frame));
    panel::frame(ui, places_ground, places_rect, &palette);
    crate::pages::settings::card_region(ui, words.info_places(), places_rect);
    y = places_top + places_frame + look::GAP;

    // The Windows, as wide as both.
    let now = page.opened_at.unwrap_or_default();
    y += crate::pages::settings::card(
        ui,
        left,
        y,
        width,
        words.info_windows(),
        &palette,
        |inside, top, inside_width| {
            windows::body(
                ui,
                id.with("windows"),
                inside,
                top,
                inside_width,
                connected,
                model.info.as_ref().and_then(|info| info.windows.as_ref()),
                now,
                &palette,
                state,
            )
        },
    ) + look::GAP;

    // What the emergency rules watch on this machine and what they do not,
    // as wide as both (NF-014, ADR-0253).
    y += crate::pages::settings::card(
        ui,
        left,
        y,
        width,
        words.watched_title(),
        &palette,
        |inside, top, inside_width| {
            watched::body(
                ui,
                id.with("watched"),
                inside,
                top,
                inside_width,
                model,
                &palette,
                state,
            )
        },
    ) + look::GAP;

    // What HardwareCockpit can do to the hardware, to be read again (ADR-0286).
    y += crate::pages::settings::card(
        ui,
        left,
        y,
        width,
        words.info_notice(),
        &palette,
        |inside, top, inside_width| notice::body(ui, inside, top, inside_width, words, &palette),
    ) + look::GAP;

    // The licences.
    y += crate::pages::settings::card(
        ui,
        left,
        y,
        width,
        words.info_licences(),
        &palette,
        |inside, top, inside_width| licences::body(ui, inside, top, inside_width, words, &palette),
    );
    y - column.min.y
}

#[cfg(test)]
mod tests;
// The page's cases that ask the drawn page, on the tests' window.
#[cfg(test)]
#[cfg(feature = "mock")]
mod cases;
