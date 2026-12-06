// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The wireless card and what it hears (ADR-0278).
//!
//! **The page of a device, not of the neighbourhood.** The side bar's
//! group *Hardware* means one page per detected device
//! (`04-design/information-architecture.md`, 2); the card is the device,
//! and the networks in range are what it hears. The page is there where
//! the service reads a signal, which it does for a wireless interface and
//! for nothing else (ADR-0157).
//!
//! **It searches on a press and never otherwise** (ADR-0278): a search lets the
//! driver send probe requests and makes the connection it measures slower, so
//! opening the page costs nothing and the empty state says why it is empty.
//! While one runs the page asks to be drawn again every fifth of a second,
//! which is how the result arrives - the search is a thread of its own
//! (`hwcockpit_ui_core::wireless::Searcher`).
//!
//! **Nothing of the neighbourhood outlives the page.** Leaving it forgets
//! the list; what outlives it is one pair of channel and band for this
//! machine's own connection (ADR-0280), which is not this page's to store.
//!
//! **One card, from the top down:** a button per wireless card where the
//! machine has more than one, each keeping its own search; the head with
//! what the search says and the button that starts one; a picture of the
//! occupancy for each band that has anything in it, side by side
//! (`picture.rs`); the networks as a table (`table.rs`); what is known
//! about the picked network under it (`detail.rs`); and this connection's
//! signal over its hour at the foot (`hour.rs`). Where `--mock-wifi=`
//! sets one, a search answers from a made-up neighbourhood
//! (`mock/wireless.rs`) instead of the radio, which is how the tests and
//! the kept pictures draw the page without a card and without
//! transmitting.

// What is known about the picked network, under the table (ADR-0281).
mod detail;
// This connection's signal over the last hour (ADR-0284).
mod hour;
// The occupancy of one band, the page's picture (ADR-0278).
mod picture;
// The networks as a table (ADR-0278, the second look).
mod table;

use std::time::Duration;

use egui::{Id, Pos2, Rect, Ui, pos2, vec2};
use hwcockpit_ui_core::wireless::{Band, Remembered, Search, Searcher, Source, from_the_radio};

use crate::components::minor::Minor;
use crate::components::panel;
use crate::look::{self, Palette, SPACE, size};
use crate::model::Model;
use crate::pages::network::parts::paint_lines;
use crate::shell::State;
use crate::shell::access::Told;
use crate::shell::state::Keep;
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::words::Words;

/// What one card keeps between frames: its own search and the band its
/// list is showing. Both are the page's own and go when the window does.
#[derive(Debug)]
pub(crate) struct Card {
    /// The search, and what it found.
    pub(crate) searcher: Searcher,
    /// Which column the table sorts by, and whether downwards.
    pub(crate) sort: (table::Column, bool),
    /// Where the picked network stands in the search's own list, where
    /// one is picked. It dies with the search that found it: the list
    /// that comes back from the next search is another one, and the
    /// same place in it is another network (ADR-0280 - nothing of the
    /// neighbourhood outlives the page).
    pub(crate) picked: Option<usize>,
    /// When the standing search finished: the clock it was, for the
    /// head to name, and the window's own seconds, for how long ago
    /// that was. Both, because the one cannot be had from the other -
    /// the window counts in its own seconds and the clock is the
    /// machine's.
    pub(crate) found_at: Option<(u64, f64)>,
}

impl Default for Card {
    fn default() -> Self {
        Self {
            searcher: Searcher::default(),
            // Strongest first, which is the order somebody reads a
            // neighbourhood in.
            sort: (table::Column::Signal, true),
            picked: None,
            found_at: None,
        }
    }
}

/// What the page keeps: a card's search for each card, which card is
/// shown, and where answers come from.
///
/// **One search per card** (decided 2026-11-22): a machine with two
/// wireless cards shows a tab for each, and what one of them found is
/// not what the other would find - they stand in the same room but hear
/// with different aerials, and each tab keeps its own list and its own
/// band.
#[derive(Default)]
pub(crate) struct Wireless {
    /// By the card's own description, which is what the protocol gives
    /// the window (`NetworkInfo::adapter`) and what the binding gives
    /// the search (`Found::description`).
    cards: std::collections::BTreeMap<String, Card>,
    /// The card shown, where somebody picked one. Otherwise the first
    /// the service lists.
    pub(crate) card: Option<String>,
    /// A search put in front of the page by a picture, before any card
    /// is known. Taken by the first card that is shown.
    held: Option<Search>,
    /// A pick put in front of the page the same way, so that a picture
    /// can be taken of the detail under the table.
    held_pick: Option<usize>,
    /// Where a search's answer comes from, where it is not the radio:
    /// the made-up neighbourhood of `--mock-wifi=` (`mock/wireless.rs`),
    /// which is how the page is drawn and shot without a card and
    /// without transmitting.
    pub(crate) source: Option<Source>,
}

impl Wireless {
    /// The card's own state, made on the first frame that shows it.
    fn card_mut(&mut self, card: &str) -> &mut Card {
        self.cards.entry(card.to_owned()).or_default()
    }

    /// What a search of that card answers from: the made-up
    /// neighbourhood where one is set, the radio otherwise.
    fn source_for(&self, card: &str) -> Source {
        self.source
            .clone()
            .unwrap_or_else(|| from_the_radio(Some(card.to_owned())))
    }

    /// Puts a search in front of whichever card the page shows, without
    /// a thread having run: how a picture stands in front of a search
    /// that is already done (`pictures.rs`). Held apart from the cards,
    /// because a picture is taken before the service has said which
    /// cards there are.
    /// Picks a network of the held search before a frame is drawn, so
    /// that a picture can be taken of the page with its detail open
    /// (`pictures.rs`). It travels with the held search onto whichever
    /// card the page shows.
    #[cfg(test)]
    #[cfg(feature = "mock")]
    pub(crate) fn pick(&mut self, index: usize) {
        self.held_pick = Some(index);
    }

    #[cfg(test)]
    #[cfg(feature = "mock")]
    pub(crate) fn hold(&mut self, search: Search) {
        self.held = Some(search);
    }

    /// Which card the page shows: the one picked, where it is still
    /// there, and the first the service lists otherwise. Nothing while
    /// the service has not named any - the page then holds one card
    /// without a name, and the radio searches with the first it finds.
    fn shown_card(&self, cards: &[String]) -> Option<String> {
        self.card
            .as_ref()
            .filter(|picked| cards.contains(picked))
            .or_else(|| cards.first())
            .cloned()
    }
}

impl std::fmt::Debug for Wireless {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Wireless")
            .field("cards", &self.cards)
            .field("card", &self.card)
            .finish_non_exhaustive()
    }
}

/// The wireless cards the service reports, by their own descriptions and
/// in the order it lists them - the page's tabs where there is more than
/// one (decided 2026-11-22).
fn cards_of(state: &mut State, model: &Model) -> Vec<String> {
    let turn = crate::polled::Turn {
        now: state.now,
        connected: model.connected,
        renewed: model.layout.as_ref().map(|layout| layout.layout),
        hidden: state.hidden,
    };
    state
        .inventory
        .interfaces(turn, &mut state.requests)
        .iter()
        .filter(|link| link.medium == "wireless")
        .map(|link| link.adapter.clone())
        .collect()
}

/// Keeps where this machine's own connection was seen, against the
/// card's own description (ADR-0280): one pair per card, no name of a
/// network and no address. Written only where a search found our own
/// connection and what it found is not already stored.
///
/// **Against the card that searched**, which with two of them is the
/// tab that is shown and not whichever the service lists first.
fn remember_band(card: &str, search: &Search, state: &mut State) {
    let Some(seen) = Remembered::of(search) else {
        return;
    };
    // Nothing is kept against a card the service has not named yet:
    // the band would have nowhere to be read back from.
    if card.is_empty() {
        return;
    }
    let kept = crate::preferences::SeenBand {
        adapter: card.to_owned(),
        channel: seen.channel,
        band: seen.band.code().to_owned(),
    };
    let mut bands = state.wireless_bands.clone().unwrap_or_default();
    if bands.contains(&kept) {
        return;
    }
    bands.retain(|had| had.adapter != kept.adapter);
    bands.push(kept);
    state.wireless_bands = Some(bands.clone());
    state.remember(Keep::WirelessBands(bands));
}

/// The sensor prefix of the shown card's interface, where the service
/// lists it as connected - what the hour of its signal is read by
/// (ADR-0284).
fn prefix_of(state: &mut State, model: &Model, card: &str) -> Option<String> {
    let turn = crate::polled::Turn {
        now: state.now,
        connected: model.connected,
        renewed: model.layout.as_ref().map(|layout| layout.layout),
        hidden: state.hidden,
    };
    state
        .inventory
        .interfaces(turn, &mut state.requests)
        .iter()
        .find(|link| link.medium == "wireless" && link.adapter == card && link.connected)
        .map(|link| link.prefix.clone())
}

/// The rate the shown card has negotiated, where the service says.
///
/// A reading of **this connection** and not of the neighbourhood, which is why
/// it stands only on our own network in the detail box. It is the same
/// `link_in` the network page shows (ADR-0035).
fn negotiated(state: &mut State, model: &Model, card: &str) -> Option<u64> {
    let turn = crate::polled::Turn {
        now: state.now,
        connected: model.connected,
        renewed: model.layout.as_ref().map(|layout| layout.layout),
        hidden: state.hidden,
    };
    state
        .inventory
        .interfaces(turn, &mut state.requests)
        .iter()
        .find(|link| link.medium == "wireless" && link.adapter == card && link.connected)
        .and_then(|link| link.link_in)
}

/// Whether the service reads a signal, which it does for a wireless
/// interface and for nothing else (ADR-0157) - the same test the side bar
/// and the command palette make.
fn has_wireless(model: &Model) -> bool {
    model
        .sensors
        .iter()
        .any(|sensor| sensor.id.starts_with("network/") && sensor.id.ends_with("/signal"))
}

/// What the page says of where the search stands.
fn said(search: &Search, words: &dyn Words) -> String {
    match search {
        Search::Never => words.wireless_never().to_owned(),
        Search::Running => words.wireless_running().to_owned(),
        Search::Withheld => words.wireless_withheld().to_owned(),
        Search::Failed => words.wireless_failed().to_owned(),
        Search::Found(networks) if networks.is_empty() => words.wireless_none().to_owned(),
        Search::Found(networks) => words.wireless_found(networks.len()),
    }
}

/// Draws the page and says how tall it came out.
pub(crate) fn show(ui: &Ui, column: Rect, model: &Model, state: &mut State) -> f32 {
    let palette = state.palette();
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let heading = (size::GAUGE * 1.25 * 64.0).floor() / 64.0;
    let top = column.min.y + heading + look::GAP;
    if !has_wireless(model) {
        let said = words.wireless_absent();
        return heading + look::GAP + panel::sentence(ui, column, top, said, &palette);
    }
    // The service names the cards in its own time; until it has, there
    // is the one card the sensor says is there, with no name yet. That
    // is not "no card" - the page has already said so above.
    let cards = cards_of(state, model);
    let card = state.wireless.shown_card(&cards).unwrap_or_default();
    // A search a picture put in front of the page goes to whichever
    // card is shown, and keeps going there while that card has
    // searched for nothing itself: the first frames of a page stand
    // before the service has named its cards, and the held search
    // would otherwise be left on the nameless one.
    if let Some(held) = state.wireless.held.clone()
        && state.wireless.card_mut(&card).searcher.standing() == Search::Never
    {
        state.wireless.card_mut(&card).searcher.hold(held);
        let pick = state.wireless.held_pick;
        state.wireless.card_mut(&card).picked = pick;
    }
    let search = state.wireless.card_mut(&card).searcher.standing();
    // The first frame an answer stands in is the hour it is noted at:
    // the search itself is a thread and carries no clock of its own.
    if matches!(search, Search::Found(_)) && state.wireless.card_mut(&card).found_at.is_none() {
        // By the service's clock, which is the one every other hour on
        // screen is read from - and the one a made-up machine fixes, so
        // that a picture of this page comes out the same twice.
        let clock = model.last_frame_at;
        let now = state.now;
        state.wireless.card_mut(&card).found_at = clock.map(|clock| (clock, now));
    }
    remember_band(&card, &search, state);
    // While one runs, the page brings itself back until the thread has
    // put its answer - which is how the result arrives without a wake of
    // the window's own.
    if matches!(search, Search::Running) {
        ui.ctx().request_repaint_after(Duration::from_millis(200));
    }
    let negotiated = negotiated(state, model, &card);
    // This connection's signal over the last hour: already on record,
    // nothing searched for it (ADR-0284).
    let speech = state.speech;
    // Over the span chosen at the label over it (ADR-0293).
    let kept = crate::charts::spans::kept_of(model);
    let span = state
        .spans
        .shown(crate::charts::spans::key::WIRELESS_SMALL, kept);
    let hour = prefix_of(state, model, &card)
        .and_then(|prefix| hour::chart_of(&prefix, model, span, &*speech));
    heading
        + look::GAP
        + body(
            ui,
            column,
            top,
            &Shown {
                search: &search,
                cards: &cards,
                card: &card,
                negotiated,
                found_at: state.wireless.card_mut(&card).found_at,
                hour: hour.as_ref(),
                kept,
            },
            state,
        )
}

/// The page's one card: the wireless cards where there is more than
/// one, what the search says, the button that starts one, the bands and
/// what stands in the one shown. Says how tall it came out.
pub(crate) struct Shown<'a> {
    pub(crate) search: &'a Search,
    pub(crate) cards: &'a [String],
    pub(crate) card: &'a str,
    pub(crate) negotiated: Option<u64>,
    pub(crate) found_at: Option<(u64, f64)>,
    /// This connection's signal over the last hour, where the record
    /// holds one (ADR-0284).
    pub(crate) hour: Option<&'a crate::charts::hourchart::HourChart>,
    /// The setting `history_minutes`: how far back the hour's label may
    /// reach (ADR-0293).
    pub(crate) kept: Option<u32>,
}

fn body(ui: &Ui, column: Rect, top: f32, shown: &Shown, state: &mut State) -> f32 {
    let Shown {
        search,
        cards,
        card,
        found_at,
        hour,
        ..
    } = *shown;
    let palette = state.palette();
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let painter = ui.painter();
    let pad = SPACE[5];
    let inner = column.width() - 2.0 * (pad + 1.0);
    let line = line_height(size::BODY);
    let body = |said: &str| {
        wrapped(
            painter,
            said,
            Face::Body,
            size::BODY,
            palette.ink,
            inner,
            0.0,
        )
    };
    // With a list to show, the head is one line with the button at its
    // right end, as the drawing of 2026-11-22 has it. Without one, the
    // page has something to explain instead, and that wraps.
    let listing_stands = matches!(search, Search::Found(networks) if !networks.is_empty());
    let state_lines = if listing_stands {
        Vec::new()
    } else {
        body(&said(search, words))
    };
    // One picture per band that has anything in it, side by side: the
    // window is wide and 2.4 GHz is a fifth of it (the second look of
    // 2026-11-22, variant A). A band with nothing found is not drawn -
    // 6 GHz is empty almost everywhere.
    let bands: Vec<Band> = Band::all()
        .into_iter()
        .filter(|band| !search.in_band(*band).is_empty())
        .collect();
    let listed = table::sorted(
        &match search {
            Search::Found(networks) => networks.iter().enumerate().collect::<Vec<_>>(),
            _ => Vec::new(),
        },
        state.wireless.card_mut(card).sort.0,
        state.wireless.card_mut(card).sort.1,
    );
    // The picked network, where the pick still points at one: the detail
    // under the table speaks of it and the picture rings its shape.
    let picked = state.wireless.card_mut(card).picked;
    let chosen = picked.and_then(|index| search.at(index));
    let keys = search.keys(palette.keys.len());

    // A row of the cards, where the machine has more than one.
    let several = cards.len() > 1;
    let height = reckoned(&Standing {
        pad,
        inner,
        line,
        state_lines: state_lines.len(),
        head_only: listing_stands,
        several,
        rows: listed.len(),
        detail: chosen.map(detail::facts_of),
        pictures: (!bands.is_empty()).then(picture::height),
        hour: hour.is_some().then(hour::height),
    });

    let ground = panel::ground(ui);
    let whole = Rect::from_min_size(pos2(column.min.x, top), vec2(column.width(), height));
    panel::frame(ui, ground, whole, &palette);

    let left = column.min.x + pad + 1.0;
    let mut y = top + 1.0 + pad;
    if several {
        y += which_card(ui, pos2(left, y), cards, card, &palette, state);
        y += SPACE[3];
    }
    if !listing_stands {
        y += paint_lines(painter, &state_lines, left, y, line);
        y += SPACE[3];
    }
    y += head(
        ui,
        Rect::from_min_size(pos2(left, y), vec2(inner, Minor::height())),
        search,
        card,
        found_at,
        state,
    );

    drawn_below(
        ui,
        pos2(left, y),
        inner,
        shown,
        &Below {
            bands: &bands,
            hour,
            listed: &listed,
            chosen,
            marked: Marked {
                picked,
                keys: &keys,
            },
        },
        state,
    );
    height
}

/// What the pictures and the table are needed to draw.
struct Below<'a> {
    bands: &'a [Band],
    /// This connection's signal over the last hour, where the record
    /// holds one (ADR-0284).
    hour: Option<&'a crate::charts::hourchart::HourChart>,
    listed: &'a [(usize, &'a hwcockpit_ui_core::wireless::Network)],
    chosen: Option<&'a hwcockpit_ui_core::wireless::Network>,
    marked: Marked<'a>,
}

/// The pictures, the table and the picked network's box, in that order;
/// says how tall they came out together.
fn drawn_below(
    ui: &Ui,
    at: Pos2,
    inner: f32,
    shown: &Shown,
    below: &Below,
    state: &mut State,
) -> f32 {
    let palette = state.palette();
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let Shown {
        search,
        card,
        negotiated,
        ..
    } = *shown;
    let Below {
        bands,
        hour,
        listed,
        chosen,
        ref marked,
    } = *below;
    let left = at.x;
    let mut y = at.y;
    if !bands.is_empty() {
        y += SPACE[3];
        let row = Rect::from_min_size(pos2(left, y), vec2(inner, picture::height()));
        spectra(ui, row, search, bands, marked, &palette, words);
        y += picture::height();
    }

    if !listed.is_empty() {
        y += SPACE[3];
        let place = Rect::from_min_size(pos2(left, y), vec2(inner, table::height(listed.len())));
        listing(ui, place, listed, card, marked, &palette, state);
        y += table::height(listed.len());
    }

    // The picked network's readings under the table. Drawn from the
    // pick this frame came in with, so that the box and the ring in the
    // picture say the same thing: a press taken this frame shows in the
    // next one.
    if let Some(network) = chosen {
        y += SPACE[3];
        let tall = detail::height(inner, detail::facts_of(network));
        let place = Rect::from_min_size(pos2(left, y), vec2(inner, tall));
        let known = detail::Known {
            search,
            picked: marked.picked.unwrap_or_default(),
            negotiated,
            key: marked
                .picked
                .and_then(|index| marked.keys.get(index).copied())
                .and_then(|slot| palette.keys.get(slot).copied())
                .unwrap_or(palette.ink),
        };
        detail::show(ui, place, network, &known, &palette, words);
        Told::group(egui::Role::Group, &detail::speech(network, &known, words)).on(
            ui,
            &ui.interact(
                place,
                Id::NULL.with("wireless-detail"),
                egui::Sense::hover(),
            ),
        );
        y += tall;
    }

    // This connection's own hour, the whole width, at the foot of the
    // card (ADR-0284; put here on 2026-11-23). Under the table and
    // under the picked network's box, not between them: the box is the
    // table's own row opened out and belongs against it, while the hour
    // is a reading of this card and of nothing the search found.
    if let Some(chart) = hour {
        y += SPACE[3];
        let place = Rect::from_min_size(pos2(left, y), vec2(inner, hour::height()));
        hour::show(ui, place, chart, shown.kept, state);
        y += hour::height();
    }
    y - at.y
}

/// What the card holds this frame, as the heights are reckoned from it.
struct Standing {
    pad: f32,
    inner: f32,
    line: f32,
    state_lines: usize,
    /// Whether the head is one line with the button in it, which is
    /// what a card with a list to show has.
    head_only: bool,
    several: bool,
    /// The row of the bands' pictures over the table, and this
    /// connection's hour under it: each as tall as it stands, nothing
    /// where it is not drawn (ADR-0284).
    pictures: Option<f32>,
    hour: Option<f32>,
    rows: usize,
    /// How many readings the picked network's box holds, where one is
    /// picked: our own carries one the rest do not.
    detail: Option<usize>,
}

/// How tall the card comes out. Reckoned before anything is drawn,
/// because the frame is painted first and everything else into it.
fn reckoned(standing: &Standing) -> f32 {
    #[expect(clippy::cast_precision_loss, reason = "a page of lines, not millions")]
    let lines = standing.line * standing.state_lines as f32;
    let said = if standing.head_only {
        0.0
    } else {
        lines + SPACE[3]
    };
    let cards = if standing.several {
        Minor::height() + SPACE[3]
    } else {
        0.0
    };
    let pictures = standing.pictures.map_or(0.0, |tall| SPACE[3] + tall);
    let hour = standing.hour.map_or(0.0, |tall| SPACE[3] + tall);
    let table = if standing.rows == 0 {
        0.0
    } else {
        SPACE[3] + table::height(standing.rows)
    };
    let detail = standing.detail.map_or(0.0, |facts| {
        SPACE[3] + detail::height(standing.inner, facts)
    });
    2.0f32.mul_add(standing.pad + 1.0, cards + said)
        + Minor::height()
        + pictures
        + table
        + detail
        + hour
}

/// Which network is picked, and which key each one takes - what the
/// picture and the table both need to say the same thing (ADR-0282).
pub(crate) struct Marked<'a> {
    pub(crate) picked: Option<usize>,
    pub(crate) keys: &'a [usize],
}

/// The table, and what a press in it did: a head sorts by its column,
/// a row picks its network.
fn listing(
    ui: &Ui,
    place: Rect,
    listed: &[(usize, &hwcockpit_ui_core::wireless::Network)],
    card: &str,
    marked: &Marked,
    palette: &Palette,
    state: &mut State,
) {
    let touched = table::show(
        ui,
        place,
        listed,
        state.wireless.card_mut(card).sort,
        marked,
        palette,
        state,
    );
    if let Some(column) = touched.sort_by {
        let sort = &mut state.wireless.card_mut(card).sort;
        // The same head again turns the order round; another head sorts
        // by itself, downwards, which is what a reader wants of a
        // number and of a signal.
        *sort = if sort.0 == column {
            (column, !sort.1)
        } else {
            (column, true)
        };
    }
    state.wireless.card_mut(card).picked = touched.picked;
}

/// One picture per band that has anything in it, side by side: the
/// window is wide and 2.4 GHz is a fifth of it (the second look of
/// 2026-11-22, variant A). A band with nothing found is not drawn -
/// 6 GHz is empty almost everywhere.
fn spectra(
    ui: &Ui,
    place: Rect,
    search: &Search,
    bands: &[Band],
    marked: &Marked,
    palette: &Palette,
    words: &dyn Words,
) {
    // Two bands share the width two to three, as the narrow one needs
    // less; three share it evenly.
    let gap = SPACE[3];
    #[expect(clippy::cast_precision_loss, reason = "three at most")]
    let shares: Vec<f32> = match bands.len() {
        1 => vec![1.0],
        2 => vec![0.4, 0.6],
        count => vec![1.0 / count as f32; count],
    };
    #[expect(clippy::cast_precision_loss, reason = "three at most")]
    let room = place.width() - gap * (bands.len() as f32 - 1.0);
    let mut x = place.min.x;
    for (band, share) in bands.iter().zip(shares) {
        let wide = room * share;
        let one = Rect::from_min_size(pos2(x, place.min.y), vec2(wide, picture::height()));
        picture::show(
            ui,
            one,
            search,
            *band,
            picture::Showing {
                picked: marked.picked,
                keys: marked.keys,
            },
            palette,
            words,
        );
        x += wide + gap;
    }
}

/// The card's head: what was found and when, on the left; the card's
/// own name and the button that searches, at the right.
///
/// The name of the card stands here where the machine has one, because
/// a reading of the neighbourhood is a reading of **that aerial** and
/// says nothing about any other. Where there are several, the row of
/// cards above says it already.
fn head(
    ui: &Ui,
    place: Rect,
    search: &Search,
    card: &str,
    found_at: Option<(u64, f64)>,
    state: &mut State,
) -> f32 {
    let palette = state.palette();
    let tall = Minor::height();
    let button = searching(
        ui,
        pos2(place.max.x, place.min.y),
        search,
        card,
        &palette,
        state,
    );
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let painter = ui.painter();
    let mut right = place.max.x - button;
    if !card.is_empty() {
        let name = Text::new(
            painter,
            card,
            Face::Body,
            size::TEXT,
            0.0,
            palette.ink_faint,
        );
        right -= SPACE[5] + name.width();
        name.paint_in_line(
            &painter.with_clip_rect(Rect::from_min_max(
                pos2(right, place.min.y),
                pos2(place.max.x - button - SPACE[3], place.max.y),
            )),
            pos2(right, place.min.y + (tall - line_height(size::TEXT)) / 2.0),
            line_height(size::TEXT),
        );
    }
    if let Search::Found(networks) = search
        && !networks.is_empty()
    {
        let said = found_at.map_or_else(
            || words.wireless_found(networks.len()),
            |(clock, when)| {
                words.wireless_searched_at(
                    networks.len(),
                    &words
                        .locale()
                        .moment(clock, crate::words::locale::Moment::ShortTime),
                    &words.hour_began(state.now - when),
                )
            },
        );
        let text = Text::new(painter, &said, Face::Body, size::BODY, 0.0, palette.ink);
        text.paint_in_line(
            &painter.with_clip_rect(Rect::from_min_max(
                place.min,
                pos2((right - SPACE[3]).max(place.min.x), place.max.y),
            )),
            pos2(
                place.min.x,
                place.min.y + (tall - line_height(size::BODY)) / 2.0,
            ),
            line_height(size::BODY),
        );
    }
    tall
}

/// The one button that transmits, drawn from the right edge back.
/// Dimmed while a search runs, so that a second press is not offered
/// rather than silently ignored. Says how wide it came out.
fn searching(
    ui: &Ui,
    right: Pos2,
    search: &Search,
    card: &str,
    palette: &Palette,
    state: &mut State,
) -> f32 {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let button = Minor::new(ui.painter(), words.wireless_search(), palette);
    let at = pos2(right.x - button.width(), right.y);
    if button.show(
        ui,
        Id::NULL.with("wireless-search"),
        at,
        !matches!(*search, Search::Running),
        palette,
        state,
    ) {
        let source = state.wireless.source_for(card);
        let holding = state.wireless.card_mut(card);
        // The pick and the hour belong to the list about to be replaced.
        holding.picked = None;
        holding.found_at = None;
        holding
            .searcher
            .start(&source, &hwcockpit_ui_core::wake::nobody());
    }
    button.width()
}

/// A button per wireless card, where the machine has more than one
/// (decided 2026-11-22). Each keeps its own search and its own band:
/// two aerials in one room do not hear the same thing, and one list for
/// both would be a lie about whichever searched last.
fn which_card(
    ui: &Ui,
    at: Pos2,
    cards: &[String],
    shown: &str,
    palette: &Palette,
    state: &mut State,
) -> f32 {
    let mut x = at.x;
    for card in cards {
        let button = Minor::new(ui.painter(), card, palette).pressed(card == shown);
        if button.show(
            ui,
            Id::NULL.with(("wireless-card", card)),
            pos2(x, at.y),
            true,
            palette,
            state,
        ) {
            state.wireless.card = Some(card.clone());
        }
        x += button.width() + SPACE[2];
    }
    Minor::height()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn network(name: &str, connected: bool) -> hwcockpit_ui_core::wireless::Network {
        hwcockpit_ui_core::wireless::Network {
            name: name.to_owned(),
            band: Some(Band::Five),
            channel: Some(116),
            megahertz: 5580,
            signal_dbm: -53,
            standard: "wifi6",
            secured: true,
            width_mhz: Some(80),
            connected,
            quality: 70,
            busy_percent: Some(12),
            clients: Some(2),
            streams: Some(2),
            top_rate: Some(12008),
        }
    }

    /// Each state says why it is what it is, and none of them is empty -
    /// a page that shows nothing has to say why (ADR-0104).
    #[test]
    fn every_state_of_the_search_says_something() {
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let words: &dyn Words = &*speech;
        for search in [
            Search::Never,
            Search::Running,
            Search::Withheld,
            Search::Failed,
            Search::Found(Vec::new()),
            Search::Found(vec![network("Heimnetz", false)]),
        ] {
            assert!(!said(&search, words).is_empty(), "{search:?}");
        }
        assert_eq!(
            said(&Search::Found(vec![network("Heimnetz", false)]), words),
            "1 Netz gefunden"
        );
    }

    /// The whole chain in the made-up window: the page opens on "noch
    /// nicht gesucht", a press answers from the made-up neighbourhood,
    /// and the list names our own connection. Nothing transmits - the
    /// source is `mock/wireless.rs` (ADR-0278).
    #[cfg(feature = "mock")]
    #[test]
    fn a_press_searches_the_made_up_neighbourhood_and_lists_what_it_found() {
        use crate::mock::address::{Address, WifiWord};
        use crate::testing::Opening;
        use egui::accesskit::Role;

        let mut window = Opening::default()
            .address(Address {
                wifi: WifiWord::Connected,
                ..Address::PLAIN
            })
            .page("hardware/wireless")
            .open();
        window.run(2);
        let opened = window.texts();
        assert!(
            opened
                .iter()
                .any(|said| said.contains("Noch nicht gesucht")),
            "{opened:?}"
        );

        window.press(Role::Button, "Jetzt suchen");
        for _ in 0..40 {
            window.run(2);
            if window.texts().iter().any(|said| said.contains("gefunden")) {
                break;
            }
        }
        let texts = window.texts();
        let said = |word: &str| texts.iter().any(|line| line.contains(word));
        assert!(
            texts
                .iter()
                .any(|line| line.starts_with("15 Netze · gesucht ")),
            "{texts:?}"
        );
        assert!(said("diese Verbindung"), "{texts:?}");
        assert!(said("5 GHZ · 6"), "{texts:?}");
    }

    /// A press on a row picks its network: the detail under the table
    /// then says every reading of it, and a second press takes the pick
    /// back. The pick is held by where the network stands in the
    /// search's own list, so sorting by another column keeps it.
    #[cfg(feature = "mock")]
    #[test]
    fn a_press_on_a_row_opens_the_network_s_detail_and_a_second_closes_it() {
        use crate::mock::address::{Address, WifiWord};
        use crate::testing::Opening;
        use egui::accesskit::Role;

        // Tall enough that the whole list stands in the window: a row
        // under the fold cannot be pressed where it is not drawn.
        let mut window = Opening::default()
            .address(Address {
                wifi: WifiWord::Connected,
                ..Address::PLAIN
            })
            .page("hardware/wireless")
            .size(1400.0, 1600.0)
            .open();
        window.run(2);
        window.press(Role::Button, "Jetzt suchen");
        for _ in 0..40 {
            window.run(2);
            if window.texts().iter().any(|said| said.contains("gefunden")) {
                break;
            }
        }

        // The row of a network that is not ours, found by what it says.
        let row = |window: &crate::testing::Window| {
            window
                .widgets()
                .into_iter()
                .find(|widget| {
                    widget.role == Role::Button && widget.name.starts_with("Netz: Hinterhaus,")
                })
                .unwrap_or_else(|| panic!("no row for Hinterhaus"))
        };
        assert!(
            !window
                .widgets()
                .iter()
                .any(|widget| widget.role == Role::Group && widget.name.starts_with("Hinterhaus.")),
            "nothing is picked until somebody presses"
        );

        window.press_at(row(&window).rect.center());
        window.run(2);
        let detail = window
            .widgets()
            .into_iter()
            .find(|widget| widget.role == Role::Group && widget.name.starts_with("Hinterhaus."))
            .unwrap_or_else(|| panic!("no detail after the press"));
        // Every reading of the row is in the box, the ones a narrow
        // page would have dropped from the table included.
        for said in [
            "Steht auf: Kanal 11 · 40 MHz",
            "2,4 GHz, 2.442–2.482 MHz",
            "Auf diesem Kanal: 3 Netze (Laden, Hinterhaus 5)",
        ] {
            assert!(detail.name.contains(said), "{said} in {:?}", detail.name);
        }

        // Sorted by another column the pick holds: it is the network
        // that is picked, not the place in the table.
        window.press(Role::ColumnHeader, "Kanal");
        window.run(2);
        assert!(
            window
                .widgets()
                .iter()
                .any(|widget| widget.role == Role::Group && widget.name.starts_with("Hinterhaus.")),
            "the pick survives sorting by another column"
        );

        window.press_at(row(&window).rect.center());
        window.run(2);
        assert!(
            !window
                .widgets()
                .iter()
                .any(|widget| widget.role == Role::Group && widget.name.starts_with("Hinterhaus.")),
            "the same row again takes the pick back"
        );
    }

    /// Each card keeps its own sort, and the head pressed again turns
    /// the order round rather than sorting by it twice.
    #[test]
    fn each_card_keeps_its_own_sort() {
        let mut page = Wireless::default();
        assert_eq!(
            page.card_mut("Karte A").sort,
            (table::Column::Signal, true),
            "strongest first until somebody says otherwise"
        );
        page.card_mut("Karte A").sort = (table::Column::Channel, false);
        assert_eq!(
            page.card_mut("Karte B").sort,
            (table::Column::Signal, true),
            "the other card keeps its own"
        );
    }

    /// The page shows the card picked while it is there, and the first
    /// the service lists otherwise - a card unplugged does not leave the
    /// page showing nothing.
    #[test]
    fn the_card_shown_is_the_one_picked_while_it_is_there() {
        let cards = vec!["Karte A".to_owned(), "Karte B".to_owned()];
        let mut page = Wireless::default();
        assert_eq!(page.shown_card(&cards).as_deref(), Some("Karte A"));
        page.card = Some("Karte B".to_owned());
        assert_eq!(page.shown_card(&cards).as_deref(), Some("Karte B"));
        assert_eq!(
            page.shown_card(&["Karte A".to_owned()]).as_deref(),
            Some("Karte A"),
            "the picked card is gone"
        );
        assert_eq!(page.shown_card(&[]), None, "no card at all");
    }

    /// Each card searches on its own: what one found is not the other's.
    #[test]
    fn each_card_keeps_its_own_search() {
        let mut page = Wireless::default();
        page.card_mut("Karte A")
            .searcher
            .hold(Search::Found(vec![network("Heimnetz", true)]));
        assert!(matches!(
            page.card_mut("Karte A").searcher.standing(),
            Search::Found(_)
        ));
        assert_eq!(page.card_mut("Karte B").searcher.standing(), Search::Never);
    }
}
