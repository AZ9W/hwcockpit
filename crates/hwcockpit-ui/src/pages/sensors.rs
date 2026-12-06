// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Every reading this machine reports, on a page of its own (F-050).
//!
//! The list is the page - searched, narrowed to one kind, grouped, sorted -
//! and beside it, or under it in a narrow window, one sensor at a time in
//! full. What stays here is the page and its two cards, and the state the
//! pieces share ([`Sensors`]); every piece is a module of its own:
//! `tools.rs`, `table.rs`, `tree_grid.rs`, `cells.rs`, `sort_head.rs`,
//! `detail.rs`; the arithmetic behind them is `list.rs`, `tree.rs`,
//! `hour.rs`, the glyphs of the groups `glyphs.rs`, and the stores
//! `marks.rs` and `folds.rs`.
//!
//! # The search, the kind and the grouping live in the address
//!
//! `#/sensors?q=cpu+temp&kind=temperature&group=device`: "back" returns to the
//! page as it was left, and the side bar's link leads back to it. The defaults -
//! no search, every kind, the tree - are left out. A kind the address names
//! and this machine does not report is no filter.
//!
//! # Favourites, hidden sensors and the tree's folds are stored
//!
//! In `ui.json` (`sensor_favourites`, `sensor_hidden`, `sensor_tree`), read
//! as the window opens and written whole after every change. A hidden sensor
//! is missing from this list and from nothing else; while this machine has
//! one, the tools carry the switch that shows them again, which is state of
//! this page and gone when the page is left.
//!
//! # The picked sensor
//!
//! Its place and its identifier, and shown only while the table draws its
//! row (decided on 2026-10-24): whatever takes the row away lets go of the
//! pick - another grouping, a kind, a search, its device or kind folded, the
//! hiding of it.
//!
//! # The layout
//!
//! The title with its sentence beside it, then the two cards a gap apart: one
//! under the other, and from 1000 px of the page side by side, the detail 320
//! px and every pixel the page is wider than `PAGE_WIDTH`. The table's card has
//! a card's head - its name, how far the list reaches, and the tools as its
//! second row - and the table under it; the USB devices the service knows and
//! does not read stand under the table, and with them the board's embedded
//! controller and a notebook's fans while their switch is off.

// The page's cases that ask the drawn page, on the tests' window.
#[cfg(test)]
#[cfg(feature = "mock")]
mod cases;
pub(crate) mod cells;
pub(crate) mod detail;
pub(crate) mod folds;
pub(crate) mod glyphs;
pub(crate) mod hour;
pub(crate) mod list;
pub(crate) mod marks;
pub(crate) mod sort_head;
pub(crate) mod table;
pub(crate) mod tools;
pub(crate) mod tree;
pub(crate) mod tree_grid;

use hwcockpit_ipc::methods;
use std::collections::BTreeSet;

use egui::{Id, Rect, Ui, pos2, vec2};
use hwcockpit_ipc::SensorInfo;

use self::cells::Given;
use self::detail::{Detail, Hour};
use self::folds::FoldStore;
use self::list::{
    Column, Grouping, Pick, Row, Unread, blocks_of, favourites_first, found, hidden_among,
    kinds_of, rows_of, sorted, unhidden, unread_devices, unread_found,
};
use self::marks::Marks;
use self::tree::{Folds, drawn_at, lines_of, path_to, tree_of, with_all, with_fold};
use self::tree_grid::{Cursor, Grid};
use crate::components::panel;
use crate::devices::{Naming, known_names};
use crate::extremes::Completion;
use crate::look::{self, Palette, SPACE, size};
use crate::model::Model;
use crate::polled::Turn;
use crate::preferences::SensorMarks;
use crate::requests::{Answer, Reply};
use crate::shell::State;
use crate::shell::icons::{self, Icon};
use crate::shell::route::{Page, Route};
use crate::shell::snapped;
use crate::shell::state::Keep;
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::words::Words;

/// From this width of the page the two cards stand side by side.
const SIDE_BY_SIDE: f32 = 1000.0;

/// The detail's width up to the width a page is drawn for.
const DETAIL: f32 = 320.0;

/// What a press or a key on the page asks for, handed back by the pieces
/// and carried out once the page is drawn.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Event {
    /// The search typed.
    Query(String),
    /// The kind chosen; none is all of them.
    Kind(Option<String>),
    /// The grouping chosen.
    Grouping(Grouping),
    /// The hidden sensors shown again, or not.
    HiddenToo(bool),
    /// "Alle aufklappen" (`true`) or "Alle zuklappen".
    FoldAll(bool),
    /// A group of the tree opened or folded: the folds as they now are, and
    /// which keys.
    Fold(Folds, Vec<String>),
    /// A row picked.
    Pick(Pick),
    /// A star pressed.
    Favourite(String),
    /// An eye pressed.
    Hide(String),
    /// The hidden sensors shown again from the empty table.
    ShowHidden,
    /// The search and the kind taken back.
    Reset,
    /// A head of the flat table pressed.
    SortFlat(Column),
    /// A head of the tree pressed.
    SortTree(Column),
}

/// What the sensors page keeps from frame to frame.
#[derive(Debug)]
pub(crate) struct Sensors {
    /// The favourites and the hidden sensors.
    pub(crate) marks: Marks,
    /// What of the tree was opened and folded by hand.
    pub(crate) folds: FoldStore,
    /// The row somebody picked.
    pub(crate) picked: Option<Pick>,
    /// Whether the hidden sensors are shown again.
    pub(crate) hidden_too: bool,
    /// What the search field holds, as typed.
    pub(crate) typed: String,
    /// The flat table's column and direction; by kind to begin with.
    pub(crate) flat_sort: (Column, bool),
    /// The tree's column and direction; none to begin with.
    pub(crate) tree_sort: (Option<Column>, bool),
    /// Where the keyboard is in the tree.
    pub(crate) cursor: Cursor,
    /// The hour of the picked sensor.
    pub(crate) hour: Hour,
    /// The numbers the hour's questions are told apart by.
    asked: u64,
    /// What has been asked of the hour of the sensors the bridge's answer
    /// did not name.
    completion: Completion,
    /// The sensor the command palette asked for, until the page shows it.
    wanted: Option<String>,
    /// The row to bring into view once it is drawn.
    pub(crate) reveal: Option<String>,
    /// The place of the row whose eye was pressed from the keyboard, for
    /// the eye that takes its place.
    pub(crate) after_hide: Option<usize>,
    /// The keyboard to the first row once the hidden ones are shown from
    /// the empty table (`reveal`).
    first_row: bool,
}

impl Default for Sensors {
    fn default() -> Self {
        Self {
            marks: Marks::default(),
            folds: FoldStore::default(),
            picked: None,
            hidden_too: false,
            typed: String::new(),
            flat_sort: (Column::Kind, true),
            tree_sort: (None, true),
            cursor: Cursor::default(),
            hour: Hour::default(),
            asked: 0,
            completion: Completion::default(),
            wanted: None,
            reveal: None,
            after_hide: None,
            first_row: false,
        }
    }
}

impl Sensors {
    /// The page as the window opens, with the marks and the folds `ui.json`
    /// keeps.
    pub(crate) fn restored(marks: SensorMarks, tree: Option<Folds>) -> Self {
        Self {
            marks: Marks::restored(marks),
            folds: FoldStore::restored(tree),
            ..Self::default()
        }
    }

    /// The page opened anew - from another page, or in a window opened
    /// again from the tray: what was the page's goes - the pick, the two
    /// sorts, the switch for the hidden sensors, where the keyboard was. The
    /// marks and the folds are stores of their own and stay; so do what the
    /// hour's questions were asked under, which `crate::extremes` keeps for
    /// the window, and the sensor
    /// the command palette asked for on its way to this page (`seek`).
    pub(crate) fn reopen(&mut self) {
        let marks = std::mem::take(&mut self.marks);
        let folds = std::mem::take(&mut self.folds);
        let completion = std::mem::take(&mut self.completion);
        let wanted = self.wanted.take();
        *self = Self {
            marks,
            folds,
            asked: self.asked,
            completion,
            wanted,
            ..Self::default()
        };
    }

    /// The command palette asks for a sensor's row (`seek`); the page shows
    /// it when it is drawn.
    pub(crate) fn seek(&mut self, id: &str) {
        self.wanted = Some(id.to_owned());
    }

    /// An answer to the question for the picked sensor's hour.
    pub(crate) fn answered(&mut self, number: u64, answer: &Answer) {
        self.hour.answered(number, answer);
    }

    /// A question for the hour of the sensors the bridge did not name has
    /// landed: the layout it was asked for, where it is one this page asked.
    pub(crate) fn landed(&mut self, number: u64, failed: bool) -> Option<u64> {
        self.completion.landed(number, failed)
    }
}

/// The settings the page keeps in its address, read back (`params`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Settings {
    pub(crate) query: String,
    pub(crate) kind: Option<String>,
    pub(crate) grouping: Grouping,
}

impl Settings {
    /// What the address says.
    pub(crate) fn of(route: &Route) -> Self {
        Self {
            query: route.param(Page::Sensors, "q").unwrap_or_default(),
            kind: route.param(Page::Sensors, "kind"),
            grouping: Grouping::of(route.param(Page::Sensors, "group").as_deref()),
        }
    }
}

/// Writes the page's settings into its address (`keep`): the defaults as
/// nothing, so that they stay out of it.
fn keep(state: &mut State, query: &str, kind: Option<&str>, grouping: Grouping) {
    let group = if grouping == Grouping::Tree {
        ""
    } else {
        grouping.word()
    };
    state.keep(
        Page::Sensors,
        &[("q", query), ("kind", kind.unwrap_or("")), ("group", group)],
    );
}

/// Everything the page derives from the layout, the address and what it
/// keeps.
pub(crate) struct Listing<'a> {
    pub(crate) all: Vec<Row<'a>>,
    pub(crate) kinds: Vec<String>,
    pub(crate) query: String,
    /// The one kind the table is narrowed to - only one this machine
    /// reports.
    pub(crate) only_kind: Option<String>,
    pub(crate) grouping: Grouping,
    pub(crate) listed: Vec<Row<'a>>,
    pub(crate) hidden_count: usize,
    /// How many rows were found and are hidden.
    pub(crate) concealed: usize,
    /// A search or a kind holds the tree open.
    pub(crate) held: bool,
    pub(crate) favourites: BTreeSet<String>,
    pub(crate) hidden: BTreeSet<String>,
    /// The picked row, while it is still the picked one and drawn.
    pub(crate) chosen: Option<Row<'a>>,
}

impl<'a> Listing<'a> {
    /// The page's list of these sensors.
    pub(crate) fn of(
        sensors: &'a [SensorInfo],
        settings: &Settings,
        page: &Sensors,
        device: &Naming<'_>,
        words: &dyn Words,
    ) -> Self {
        let all = rows_of(sensors);
        let kinds = kinds_of(&all, words);
        let only_kind = settings.kind.clone().filter(|kind| kinds.contains(kind));
        let found = found(
            &all,
            &settings.query,
            only_kind.as_deref(),
            Some(device),
            words,
        );
        let favourites = page.marks.favourite_set();
        let hidden = page.marks.hidden_set();
        let hidden_count = hidden_among(&all, &hidden);
        let listed = unhidden(&found, &hidden, page.hidden_too);
        let held = !settings.query.trim().is_empty() || only_kind.is_some();
        let drawn = drawn_at(
            &listed,
            settings.grouping == Grouping::Tree,
            device,
            &favourites,
            &page.folds.folds,
            held,
            words,
        );
        let chosen = page.picked.as_ref().and_then(|pick| {
            let sensor = sensors.get(pick.at)?;
            (drawn.contains(&pick.at) && sensor.id == pick.id).then_some(Row {
                sensor,
                at: pick.at,
            })
        });
        Self {
            concealed: found.len() - listed.len(),
            all,
            kinds,
            query: settings.query.clone(),
            only_kind,
            grouping: settings.grouping,
            listed,
            hidden_count,
            held,
            favourites,
            hidden,
            chosen,
        }
    }
}

/// What the palette's way to a row changes (`show`): the search and the
/// kind that stand in its way taken off, the hidden ones shown, and in the
/// tree the way to it opened and kept open. Says the settings to keep
/// where they changed, and the folds to store where they did; nothing for a
/// sensor this machine does not report.
pub(crate) fn sought(
    page: &mut Sensors,
    id: &str,
    listing: &Listing<'_>,
    device: &Naming<'_>,
    words: &dyn Words,
) -> Option<(Option<Settings>, Option<Folds>)> {
    let row = listing.all.iter().find(|row| row.sensor.id == id)?;
    let kind_out = listing
        .only_kind
        .as_deref()
        .is_some_and(|kind| row.sensor.kind != kind);
    let search_out = found(&[*row], &listing.query, None, Some(device), words).is_empty();
    let query = if search_out {
        String::new()
    } else {
        listing.query.clone()
    };
    let kind = if kind_out {
        None
    } else {
        listing.only_kind.clone()
    };
    let settings = (kind_out || search_out).then(|| Settings {
        query: query.clone(),
        kind: kind.clone(),
        grouping: listing.grouping,
    });
    if listing.hidden.contains(id) {
        page.hidden_too = true;
    }
    let held = !query.trim().is_empty() || kind.is_some();
    let mut folds = None;
    if listing.grouping == Grouping::Tree && !held {
        let none = |_: usize| None;
        let tree = tree_of(
            &listing.all,
            device,
            &listing.favourites,
            None,
            true,
            &[],
            &none,
            words,
        );
        let path = path_to(&tree, id);
        let next = path.iter().fold(page.folds.folds.clone(), |folds, key| {
            with_fold(&folds, key, true)
        });
        if !path.is_empty() {
            folds = page.folds.change(next);
        }
    }
    page.reveal = Some(id.to_owned());
    Some((settings, folds))
}

/// Draws the page in its column, from its top; says how tall it came out.
pub(crate) fn show(ui: &Ui, column: Rect, model: &Model, state: &mut State) -> f32 {
    let mut page = std::mem::take(&mut state.sensors);
    let height = draw(ui, column, model, &mut page, state);
    state.sensors = page;
    height
}

#[expect(
    clippy::too_many_lines,
    reason = "the page's parts in the document's order"
)]
fn draw(ui: &Ui, column: Rect, model: &Model, page: &mut Sensors, state: &mut State) -> f32 {
    let base = state.palette();
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let title = crate::shell::title::lede(
        ui,
        column,
        words.sensors_page(),
        words.sensors_lede(),
        &base,
    );
    let top = column.min.y + title + look::GAP;
    let width = column.width();

    // The drives and the interfaces name their devices; asked for while the
    // page stands, as on the overview.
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
    let device = Naming::new(
        model.info.as_ref(),
        known_names(&drives, &interfaces, words),
        words,
    );
    let unread = unread_devices(model.info.as_ref(), words);

    if model.layout.is_none() || model.sensors.is_empty() {
        let height = nothing(
            ui,
            Rect::from_min_size(pos2(column.min.x, top), vec2(width, 0.0)),
            model,
            &unread,
            &base,
            state,
        );
        return top + height - column.min.y;
    }

    // The hour of the sensors the bridge's answer did not name, once.
    for (number, ids) in page.completion.ask(&model.extremes) {
        state.requests.ask::<methods::SensorsHistory>(
            &hwcockpit_ipc::HistoryRequest {
                ids,
                from: None,
                to: None,
            },
            Reply::Extremes(number),
        );
    }

    let settings = Settings::of(&state.route);
    // The palette's way to a row, before the list is worked out.
    if let Some(id) = page.wanted.take() {
        let listing = Listing::of(&model.sensors, &settings, page, &device, words);
        if let Some((settings, folds)) = sought(page, &id, &listing, &device, words) {
            if let Some(settings) = settings {
                keep(
                    state,
                    &settings.query,
                    settings.kind.as_deref(),
                    settings.grouping,
                );
            }
            if let Some(folds) = folds {
                state.remember(Keep::SensorTree(folds));
            }
        }
        ui.ctx().request_repaint();
    }
    let settings = Settings::of(&state.route);
    let listing = Listing::of(&model.sensors, &settings, page, &device, words);
    // A pick that shows nothing is let go of, so that it stays gone when
    // its row comes back.
    if listing.chosen.is_none() {
        page.picked = None;
    }
    // The search field follows the address where something else changed it.
    let field = Id::NULL
        .with("sensors")
        .with("tools")
        .with("search")
        .with("field");
    if page.typed != listing.query && !ui.ctx().memory(|memory| memory.has_focus(field)) {
        page.typed.clone_from(&listing.query);
    }
    let palette = if model.connected {
        base
    } else {
        Palette {
            ink: base.ink_dim,
            ..base
        }
    };

    // Two cards side by side from 1000 px of the page, else one under the
    // other.
    let (list_width, detail_at) = if width >= SIDE_BY_SIDE {
        let detail = DETAIL + (width - look::PAGE_WIDTH).max(0.0);
        let list = width - detail - look::GAP;
        (list, pos2(column.min.x + list + look::GAP, top))
    } else {
        (width, pos2(column.min.x, top))
    };

    let mut events = Vec::new();
    let list_height = list_card(
        ui,
        Rect::from_min_size(pos2(column.min.x, top), vec2(list_width, 0.0)),
        model,
        &listing,
        &device,
        &unread,
        page,
        &palette,
        state,
        &mut events,
    );
    let detail_top = if width >= SIDE_BY_SIDE {
        detail_at.y
    } else {
        top + list_height + look::GAP
    };
    // The picked sensor's hour, asked for once a pick.
    page.hour.follow(
        listing.chosen.map(|row| row.sensor.id.as_str()),
        &mut page.asked,
        &mut state.requests,
    );
    let detail_height = detail_card(
        ui,
        Rect::from_min_size(
            pos2(detail_at.x, detail_top),
            vec2(width - (detail_at.x - column.min.x), 0.0),
        ),
        model,
        &listing,
        page,
        &palette,
        state,
    );
    let bottom = if width >= SIDE_BY_SIDE {
        (top + list_height).max(detail_top + detail_height)
    } else {
        detail_top + detail_height
    };
    apply(events, &listing, &device, page, state);
    bottom - column.min.y
}

/// Carries out what was pressed.
fn apply(
    events: Vec<Event>,
    listing: &Listing<'_>,
    device: &Naming<'_>,
    page: &mut Sensors,
    state: &mut State,
) {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let query = listing.query.clone();
    let kind = listing.only_kind.clone();
    for event in events {
        match event {
            Event::Query(text) => keep(state, &text, kind.as_deref(), listing.grouping),
            Event::Kind(chosen) => keep(state, &query, chosen.as_deref(), listing.grouping),
            Event::Grouping(chosen) => keep(state, &query, kind.as_deref(), chosen),
            Event::Reset => keep(state, "", None, listing.grouping),
            Event::HiddenToo(on) => page.hidden_too = on,
            Event::ShowHidden => {
                page.hidden_too = true;
                page.first_row = true;
            }
            Event::FoldAll(open) => {
                let none = |_: usize| None;
                let tree = tree_of(
                    &listing.listed,
                    device,
                    &listing.favourites,
                    None,
                    true,
                    &[],
                    &none,
                    words,
                );
                if let Some(folds) = page.folds.change(with_all(&page.folds.folds, &tree, open)) {
                    state.remember(Keep::SensorTree(folds));
                }
            }
            Event::Fold(next, _) => {
                if let Some(folds) = page.folds.change(next) {
                    state.remember(Keep::SensorTree(folds));
                }
            }
            Event::Pick(pick) => page.picked = Some(pick),
            Event::Favourite(id) => {
                let marks = page.marks.toggle_favourite(&id);
                state.remember(Keep::SensorMarks(marks));
            }
            Event::Hide(id) => {
                let marks = page.marks.toggle_hidden(&id);
                state.remember(Keep::SensorMarks(marks));
                // Once the last hidden sensor is back, the switch that
                // showed them is put back to off.
                if hidden_among(&listing.all, &page.marks.hidden_set()) == 0 {
                    page.hidden_too = false;
                }
            }
            Event::SortFlat(column) => {
                page.flat_sort = if page.flat_sort.0 == column {
                    (column, !page.flat_sort.1)
                } else {
                    (column, true)
                };
            }
            Event::SortTree(column) => {
                // Ascending, descending, and the service's order again.
                page.tree_sort = match page.tree_sort {
                    (Some(now), true) if now == column => (Some(column), false),
                    (Some(now), false) if now == column => (None, true),
                    _ => (Some(column), true),
                };
            }
        }
    }
}

/// The table's card: its head with the tools, the table or the tree or the
/// sentence in their place, and the lines of what is not read; says how
/// tall it came out.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the card's parts in the document's order, and what they are drawn from"
)]
fn list_card(
    ui: &Ui,
    at: Rect,
    model: &Model,
    listing: &Listing<'_>,
    device: &Naming<'_>,
    unread: &[Unread],
    page: &mut Sensors,
    palette: &Palette,
    state: &mut State,
    events: &mut Vec<Event>,
) -> f32 {
    let painter = ui.painter();
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let id = Id::NULL.with("sensors");
    let left = at.min.x;
    let width = at.width();
    let inner_left = left + 1.0;
    let inner_width = width - 2.0;
    // The card's ground under everything, set once its height is known.
    let ground = panel::ground(ui);
    let head_ground = panel::ground(ui);

    // The head: the name and how far the list reaches, then the tools.
    let head_top = at.min.y + 1.0;
    let text_left = inner_left + SPACE[6];
    let text_width = inner_width - 2.0 * SPACE[6];
    let name_line = line_height(size::HEAD);
    let name = Text::new(
        painter,
        words.sensors_card(),
        Face::Semibold,
        size::HEAD,
        0.0,
        palette.ink,
    );
    let row_top = head_top + 9.0;
    let name_baseline = row_top + name.baseline_in(name_line);
    name.paint_on_baseline(painter, text_left, name_baseline);
    let aside = Text::new(
        painter,
        &words.sensors_shown(listing.listed.len(), listing.all.len()),
        Face::Body,
        size::SMALL,
        0.0,
        palette.ink_faint,
    );
    aside.paint_on_baseline(
        painter,
        text_left + text_width - aside.width(),
        name_baseline,
    );
    let tools_top = row_top + name_line + 3.0 + SPACE[1];
    let tools = tools::Tools {
        kinds: &listing.kinds,
        only_kind: listing.only_kind.as_deref(),
        grouping: listing.grouping,
        hidden_count: listing.hidden_count,
        hidden_too: page.hidden_too,
        held: listing.held,
    };
    let mut typed = std::mem::take(&mut page.typed);
    let tools_height = tools::show(
        ui,
        id.with("tools"),
        pos2(text_left, tools_top),
        text_width,
        &mut typed,
        &tools,
        palette,
        state,
        events,
    );
    page.typed = typed;
    let head_bottom = tools_top + tools_height + 9.0;
    panel::head(
        ui,
        Some(head_ground),
        inner_left,
        inner_width,
        head_top,
        head_bottom,
        palette,
    );
    let mut y = head_bottom + 1.0;

    // The table, the tree, or what stands in their place.
    let values = &model.now;
    let extents = |at: usize| model.extremes.of(at);
    let given = Given {
        values,
        qualities: &model.qualities,
        extents: &extents,
        now: model.clock.now_ms(),
        query: &listing.query,
        words,
    };
    let clip = Rect::from_min_max(
        pos2(inner_left, head_bottom),
        pos2(inner_left + inner_width, f32::INFINITY),
    );
    let inside = crate::shell::child(ui, ui.max_rect(), clip.intersect(ui.clip_rect()));
    if listing.listed.is_empty() {
        y += none(
            &inside,
            id.with("none"),
            inner_left,
            inner_width,
            y,
            listing.concealed > 0,
            page,
            palette,
            state,
            events,
        );
    } else if listing.grouping == Grouping::Tree {
        if page.first_row {
            page.first_row = false;
            page.cursor = Cursor::default();
            inside.memory_mut(|memory| memory.request_focus(id.with("tree")));
        }
        let (column, ascending) = page.tree_sort;
        let ordered_values: &[Option<f64>] = if column == Some(Column::Value) {
            values
        } else {
            &[]
        };
        let tree = tree_of(
            &listing.listed,
            device,
            &listing.favourites,
            column,
            ascending,
            ordered_values,
            &extents,
            words,
        );
        let lines = lines_of(&tree, &page.folds.folds, listing.held);
        let grid = Grid {
            lines: &lines,
            given: &given,
            chosen: listing.chosen.map(|row| row.at),
            favourites: &listing.favourites,
            hidden: &listing.hidden,
            held: listing.held,
        };
        y += tree_grid::show(
            &inside,
            id.with("tree"),
            inner_left,
            inner_width,
            y,
            &grid,
            page,
            palette,
            state,
            events,
        );
    } else {
        let (column, ascending) = page.flat_sort;
        let ordered = sorted(
            &listing.listed,
            Some(column),
            ascending,
            values,
            &extents,
            words,
        );
        let blocks = favourites_first(
            &blocks_of(&ordered, listing.grouping, column, ascending, device, words),
            &listing.favourites,
        );
        if page.first_row {
            page.first_row = false;
            if let Some(first) = blocks.iter().find_map(|block| block.rows.first()) {
                inside.memory_mut(|memory| {
                    memory.request_focus(id.with("table").with(("row", first.at)).with("pick"));
                });
            }
        }
        y += table::show(
            &inside,
            id.with("table"),
            inner_left,
            inner_width,
            y,
            &blocks,
            &given,
            listing.chosen.map(|row| row.at),
            &listing.favourites,
            &listing.hidden,
            page,
            palette,
            state,
            events,
        );
    }

    // The USB devices that are not read, after the table's search and kind.
    let lines = unread_found(unread, &listing.query, listing.only_kind.as_deref());
    y += unread_lines(
        &inside,
        id.with("unread"),
        inner_left,
        inner_width,
        y,
        &lines,
        model,
        palette,
        state,
    );

    let bottom = y + 1.0;
    let card = Rect::from_min_max(pos2(left, at.min.y), pos2(left + width, bottom));
    panel::frame(ui, ground, card, palette);
    bottom - at.min.y
}

/// The sentence in the table's place, and the one click that undoes what
/// emptied it: the search and the kind taken back, or the hidden
/// ones shown where what matched is hidden. Says how tall it came out.
#[expect(
    clippy::too_many_arguments,
    reason = "its place, which of the two it is, and the frame's state"
)]
fn none(
    ui: &Ui,
    id: Id,
    left: f32,
    width: f32,
    top: f32,
    concealed: bool,
    page: &mut Sensors,
    palette: &Palette,
    state: &mut State,
    events: &mut Vec<Event>,
) -> f32 {
    let painter = ui.painter();
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let (said, click) = if concealed {
        (words.sensors_all_hidden(), words.sensors_show_hidden())
    } else {
        (words.sensors_none_found(), words.sensors_reset())
    };
    let line = line_height(size::BODY);
    let text = Text::new(
        painter,
        said,
        Face::Body,
        size::BODY,
        0.0,
        palette.ink_faint,
    );
    let x = left + SPACE[5];
    let button_width = crate::components::row_button::width(painter, click);
    let room = width - 2.0 * SPACE[5];
    let tall = crate::components::row_button::height().max(line);
    let beside = text.width() + SPACE[4] + button_width <= room;
    let (button_at, height) = if beside {
        (
            pos2(
                x + text.width() + SPACE[4],
                top + SPACE[6] + (tall - crate::components::row_button::height()) / 2.0,
            ),
            tall,
        )
    } else {
        (
            pos2(x, top + SPACE[6] + line + SPACE[4]),
            line + SPACE[4] + crate::components::row_button::height(),
        )
    };
    let text_top = top + SPACE[6] + if beside { (tall - line) / 2.0 } else { 0.0 };
    text.paint_in_line(painter, pos2(x, text_top), line);
    let button_id = id.with("click");
    if page.after_hide.take().is_some() && concealed {
        // The last row went with a press: the keyboard to the way back.
        ui.memory_mut(|memory| memory.request_focus(button_id));
    }
    let response = crate::components::row_button::show(
        ui, button_id, button_at, click, false, None, palette, state,
    );
    if crate::shell::focus::activated(ui, &response, false) {
        events.push(if concealed {
            Event::ShowHidden
        } else {
            Event::Reset
        });
    }
    2.0 * SPACE[6] + height
}

/// The lines of what the service knows and does not read, under the table
/// or the sentence in its place: padded 8 px above and below and 14 px
/// beside, a soft rule over them, at `size::TEXT` in the faint ink,
/// 4 px apart; each USB device with its reason behind it, then the
/// embedded controller and the notebook's fans switched off. Nothing where
/// there is none. Says how tall it came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the block's place, its lines, and the frame's state"
)]
fn unread_lines(
    ui: &Ui,
    id: Id,
    left: f32,
    width: f32,
    top: f32,
    lines: &[Unread],
    model: &Model,
    palette: &Palette,
    state: &mut State,
) -> f32 {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let info = model.info.as_ref();
    let ec_off = info
        .and_then(|info| info.embedded_controller.as_ref())
        .is_some_and(|ec| ec.listed && ec.state == "off");
    let fans_off = info
        .and_then(|info| info.notebook_fans.as_ref())
        .is_some_and(|fans| !fans.listed && fans.state == "off");
    if lines.is_empty() && !ec_off && !fans_off {
        return 0.0;
    }
    let painter = ui.painter();
    painter.rect_filled(
        snapped(
            ui,
            Rect::from_min_max(pos2(left, top), pos2(left + width, top + 1.0)),
        ),
        0.0,
        palette.line_soft,
    );
    let line = line_height(size::TEXT);
    let x = left + SPACE[6];
    let room = width - 2.0 * SPACE[6];
    let mut y = top + 1.0 + SPACE[3];
    let mut first = true;
    let gap = |y: &mut f32, first: &mut bool| {
        if !*first {
            *y += SPACE[1];
        }
        *first = false;
    };
    for (index, unread) in lines.iter().enumerate() {
        gap(&mut y, &mut first);
        let text = Text::new(
            painter,
            &unread.line,
            Face::Body,
            size::TEXT,
            0.0,
            palette.ink_faint,
        );
        crate::components::hint::show(
            ui,
            id.with(index),
            &text,
            x,
            y + text.baseline_in(line),
            line,
            Some(unread.why),
            palette,
            state,
        );
        // The dotted line of the mark takes a pixel under the line.
        y += line + 1.0;
    }
    for (off, said) in [
        (ec_off, words.ec_off_note()),
        (fans_off, words.af_off_note()),
    ] {
        if !off {
            continue;
        }
        gap(&mut y, &mut first);
        for text in wrapped(
            painter,
            said,
            Face::Body,
            size::TEXT,
            palette.ink_faint,
            room,
            0.0,
        ) {
            text.paint_in_line(painter, pos2(x, y), line);
            y += line;
        }
    }
    y + SPACE[3] - top
}

/// The page where there is no list to show: the reason first - nothing
/// heard yet, nobody to hear, or nothing enumerated - and under it the lines
/// of what is not read, unfiltered. Says how tall it came out.
fn nothing(
    ui: &Ui,
    at: Rect,
    model: &Model,
    unread: &[Unread],
    palette: &Palette,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let ground = panel::ground(ui);
    let said = if model.connection.is_none() {
        words.loading()
    } else if model.connected {
        words.no_layout()
    } else {
        words.no_layout_offline()
    };
    let line = line_height(size::BODY);
    let pad = SPACE[5];
    let lines = wrapped(
        painter,
        said,
        Face::Body,
        size::BODY,
        palette.ink_faint,
        at.width() - 2.0 * (pad + 1.0),
        0.0,
    );
    let mut y = at.min.y + 1.0 + pad;
    for text in &lines {
        text.paint_in_line(painter, pos2(at.min.x + 1.0 + pad, y), line);
        y += line;
    }
    y += pad;
    if model.connection.is_some() {
        y += unread_lines(
            ui,
            Id::NULL.with("sensors").with("unread"),
            at.min.x + 1.0,
            at.width() - 2.0,
            y,
            unread,
            model,
            palette,
            state,
        );
    }
    let card = Rect::from_min_max(at.min, pos2(at.max.x, y + 1.0));
    panel::frame(ui, ground, card, palette);
    card.height()
}

/// The detail's card: the same head as the table's - the sensor's glyph
/// and the name of the theme - and the picked sensor under it; says how
/// tall it came out.
fn detail_card(
    ui: &Ui,
    at: Rect,
    model: &Model,
    listing: &Listing<'_>,
    page: &Sensors,
    palette: &Palette,
    state: &mut State,
) -> f32 {
    let painter = ui.painter();
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let ground = panel::ground(ui);
    let left = at.min.x + 1.0;
    let width = at.width() - 2.0;
    let head_top = at.min.y + 1.0;
    let line = line_height(size::HEAD);
    let head_bottom = head_top + 9.0 + line + 9.0;
    panel::head(ui, None, left, width, head_top, head_bottom, palette);
    // The glyph, one em, in the middle of the line, 8 px before the
    // name.
    let x = left + SPACE[6];
    let middle = head_top + 9.0 + line / 2.0;
    icons::paint(
        ui,
        Icon::Sensor,
        Rect::from_min_size(
            pos2(x, middle - size::HEAD / 2.0),
            vec2(size::HEAD, size::HEAD),
        ),
        palette.ink,
    );
    let name = Text::new(
        painter,
        words.sensor_detail(),
        Face::Semibold,
        size::HEAD,
        0.0,
        palette.ink,
    );
    name.paint_in_line(
        painter,
        pos2(x + size::HEAD + SPACE[3], head_top + 9.0),
        line,
    );
    let top = head_bottom + 1.0;
    let clip = Rect::from_min_max(pos2(left, top), pos2(left + width, f32::INFINITY))
        .intersect(ui.clip_rect());
    let detail = Detail {
        chosen: listing.chosen,
        values: &model.now,
        qualities: &model.qualities,
        framed: model.last_frame_at.is_some(),
        info: model.info.as_ref(),
        hour: &page.hour,
        now: model.clock.now_ms(),
        kept: crate::charts::spans::kept_of(model),
    };
    let height = detail::show(
        ui,
        Id::NULL.with("sensors").with("detail"),
        left,
        width,
        top,
        clip,
        &detail,
        palette,
        state,
    );
    let card = Rect::from_min_max(at.min, pos2(at.max.x, top + height + 1.0));
    panel::frame(ui, ground, card, palette);
    card.height()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::list::tests::{info, list, speech};
    use super::*;
    use crate::devices::KnownNames;
    use crate::preferences::SensorMarks;

    /// The page starts anew whenever it is opened: its pick, the tables'
    /// sorts and the switch for the hidden sensors went, the stores of marks
    /// and folds stayed - and a row the palette asked for on its way to the
    /// page is still looked for.
    #[test]
    fn the_page_opened_anew_lets_go_of_what_was_its_own() {
        let mut page = Sensors::restored(
            SensorMarks {
                favourites: vec!["cpu/0/temp/package".to_owned()],
                hidden: vec!["lpc/nct6779d/fan/1".to_owned()],
            },
            None,
        );
        page.picked = Some(Pick {
            at: 2,
            id: "lpc/nct6779d/temp/0".to_owned(),
        });
        page.hidden_too = true;
        page.flat_sort = (Column::Value, false);
        page.tree_sort = (Some(Column::Name), false);
        page.asked = 7;
        page.seek("lpc/nct6779d/fan/0");
        page.reopen();
        assert_eq!(page.picked, None);
        assert!(!page.hidden_too);
        assert_eq!(page.flat_sort, (Column::Kind, true));
        assert_eq!(page.tree_sort, (None, true));
        assert_eq!(page.marks.favourite_set().len(), 1);
        assert_eq!(page.marks.hidden_set().len(), 1);
        assert_eq!(page.asked, 7, "the hour's questions go on counting");
        assert_eq!(page.wanted.as_deref(), Some("lpc/nct6779d/fan/0"));
    }

    fn machine() -> Vec<SensorInfo> {
        list(&[
            ("lpc/nct6779d/fan/0", "speed", "Lüfter 1"),
            ("lpc/nct6779d/temp/0", "temperature", "SYSTIN"),
            ("lpc/nct6779d/fan/1", "speed", "Lüfter 2"),
            ("cpu/0/temp/package", "temperature", "CPU Package"),
        ])
    }

    fn settings(query: &str, kind: Option<&str>, grouping: Grouping) -> Settings {
        Settings {
            query: query.to_owned(),
            kind: kind.map(str::to_owned),
            grouping,
        }
    }

    struct Fixture {
        speech: crate::words::Speech,
        info: hwcockpit_ipc::SystemInfo,
        sensors: Vec<SensorInfo>,
    }

    impl Fixture {
        fn new() -> Self {
            Self {
                speech: speech(),
                info: info(&json!({
                    "chips": [{ "prefix": "lpc/nct6779d", "model": "NCT6779D", "writable": true, "trust": "read-verified" }],
                    "processor": {
                        "vendor": "intel", "brand": "Intel Core i7", "family": 6, "model": 58,
                        "sensor": "cpu/0/temp/package", "reading": "package",
                "module": { "name": "IntelMSR", "release": "PawnIO.Modules 0.2.3" },
                    },
                })),
                sensors: machine(),
            }
        }

        fn naming(&self) -> Naming<'_> {
            Naming::new(Some(&self.info), KnownNames::default(), &*self.speech)
        }

        fn listing<'a>(
            &'a self,
            settings: &Settings,
            page: &Sensors,
            naming: &Naming<'_>,
        ) -> Listing<'a> {
            Listing::of(&self.sensors, settings, page, naming, &*self.speech)
        }
    }

    #[expect(clippy::unnecessary_wraps, reason = "a pick as the page keeps it")]
    fn pick(at: usize, id: &str) -> Option<Pick> {
        Some(Pick {
            at,
            id: id.to_owned(),
        })
    }

    /// The page opens on the tree, its devices open and the chip's kinds
    /// folded; the processor's one kind open down to its sensor.
    #[test]
    fn the_tree_draws_the_processors_lone_kind_and_folds_the_chips() {
        let fixture = Fixture::new();
        let naming = fixture.naming();
        let picked = |at: usize, id: &str| Sensors {
            picked: pick(at, id),
            ..Sensors::default()
        };
        let tree = settings("", None, Grouping::Tree);
        let listing = fixture.listing(&tree, &picked(3, "cpu/0/temp/package"), &naming);
        assert_eq!(listing.chosen.map(|row| row.at), Some(3));
        assert_eq!(
            fixture
                .listing(&tree, &picked(0, "lpc/nct6779d/fan/0"), &naming)
                .chosen,
            None
        );
        assert!(!listing.held);
        assert_eq!(listing.kinds, ["temperature", "speed"]);
    }

    /// A kind the address names and this machine does not report is no
    /// filter.
    #[test]
    fn a_kind_this_machine_does_not_report_is_no_filter() {
        let fixture = Fixture::new();
        let naming = fixture.naming();
        let listing = fixture.listing(
            &settings("", Some("voltage"), Grouping::Kind),
            &Sensors::default(),
            &naming,
        );
        assert_eq!(listing.only_kind, None);
        assert_eq!(listing.listed.len(), 4);
    }

    /// The picked sensor is shown only while its row is drawn (decided on
    /// 2026-10-24): a kind that takes it away lets go of it.
    #[test]
    fn the_pick_shows_only_while_its_row_is_drawn() {
        let fixture = Fixture::new();
        let naming = fixture.naming();
        let page = Sensors {
            picked: pick(1, "lpc/nct6779d/temp/0"),
            ..Sensors::default()
        };
        let flat = fixture.listing(&settings("", None, Grouping::Kind), &page, &naming);
        assert_eq!(flat.chosen.map(|row| row.at), Some(1));
        let narrowed =
            fixture.listing(&settings("", Some("speed"), Grouping::Kind), &page, &naming);
        assert_eq!(narrowed.chosen, None);
        // In the tree the chip's kinds are folded: its row is not drawn.
        let tree = fixture.listing(&settings("", None, Grouping::Tree), &page, &naming);
        assert_eq!(tree.chosen, None);
        // A search that finds it opens the tree along it.
        let found = fixture.listing(&settings("systin", None, Grouping::Tree), &page, &naming);
        assert_eq!(found.chosen.map(|row| row.at), Some(1));
        // Another sensor in the pick's place is no pick.
        let moved = Sensors {
            picked: pick(1, "lpc/nct6779d/temp/9"),
            ..Sensors::default()
        };
        assert_eq!(
            fixture
                .listing(&settings("", None, Grouping::Kind), &moved, &naming)
                .chosen,
            None
        );
    }

    /// A hidden sensor leaves the list and is counted; what matches and is
    /// hidden is said apart from nothing matching.
    #[test]
    fn a_hidden_sensor_leaves_the_list_and_is_counted() {
        let fixture = Fixture::new();
        let naming = fixture.naming();
        let mut page = Sensors::default();
        let _ = page.marks.toggle_hidden("cpu/0/temp/package");
        let listing = fixture.listing(&settings("package", None, Grouping::Kind), &page, &naming);
        assert_eq!(listing.listed, []);
        assert_eq!(listing.concealed, 1);
        assert_eq!(listing.hidden_count, 1);
        page.hidden_too = true;
        let shown = fixture.listing(&settings("package", None, Grouping::Kind), &page, &naming);
        assert_eq!(shown.listed.len(), 1);
    }

    /// The palette asks for a sensor's row: a search that does not find it
    /// is emptied, a kind that is another one is taken off, a hidden one is
    /// shown, and in the tree the way to it is opened and kept.
    #[test]
    fn the_palettes_row_is_brought_back_by_the_least_that_brings_it() {
        let fixture = Fixture::new();
        let naming = fixture.naming();
        let mut page = Sensors::default();
        let _ = page.marks.toggle_hidden("lpc/nct6779d/fan/1");
        let listing = fixture.listing(
            &settings("cpu", Some("temperature"), Grouping::Tree),
            &page,
            &naming,
        );
        let (changed, folds) = sought(
            &mut page,
            "lpc/nct6779d/fan/1",
            &listing,
            &naming,
            &*fixture.speech,
        )
        .expect("a sensor of this machine");
        assert_eq!(changed, Some(settings("", None, Grouping::Tree)));
        assert!(page.hidden_too);
        let folds = folds.expect("the way opened");
        assert_eq!(
            folds.open,
            ["device:lpc/nct6779d", "kind:device:lpc/nct6779d|speed"]
        );
        assert_eq!(page.reveal.as_deref(), Some("lpc/nct6779d/fan/1"));
        // A kind that is its own and a search that finds it stay.
        let mut page = Sensors::default();
        let listing = fixture.listing(
            &settings("lüfter", Some("speed"), Grouping::Kind),
            &page,
            &naming,
        );
        let (changed, folds) = sought(
            &mut page,
            "lpc/nct6779d/fan/0",
            &listing,
            &naming,
            &*fixture.speech,
        )
        .expect("a sensor of this machine");
        assert_eq!((changed, folds), (None, None));
        // A sensor this machine does not report is not looked for.
        assert!(
            sought(
                &mut page,
                "gpu/9/temp/0",
                &listing,
                &naming,
                &*fixture.speech
            )
            .is_none()
        );
    }

    /// The address keeps the search, the kind and the grouping, the
    /// defaults left out.
    #[test]
    fn the_settings_are_read_from_the_address_and_written_without_defaults() {
        let mut state = State::default();
        keep(
            &mut state,
            "cpu temp",
            Some("temperature"),
            Grouping::Device,
        );
        assert_eq!(
            state.route.href(Page::Sensors),
            "#/sensors?q=cpu+temp&kind=temperature&group=device"
        );
        assert_eq!(
            Settings::of(&state.route),
            settings("cpu temp", Some("temperature"), Grouping::Device)
        );
        keep(&mut state, "", None, Grouping::Tree);
        assert_eq!(state.route.href(Page::Sensors), "#/sensors");
    }

    /// The tree's head pressed: ascending, descending, and the service's
    /// order again; the flat table's turns round and starts a new column
    /// ascending.
    #[test]
    fn the_heads_sort_as_their_tables_do() {
        let fixture = Fixture::new();
        let naming = fixture.naming();
        let mut page = Sensors::default();
        let mut state = State::default();
        let listing = fixture.listing(
            &settings("", None, Grouping::Tree),
            &Sensors::default(),
            &naming,
        );
        let mut presses = |page: &mut Sensors, event: Event| {
            apply(vec![event], &listing, &naming, page, &mut state);
        };
        presses(&mut page, Event::SortTree(Column::Value));
        assert_eq!(page.tree_sort, (Some(Column::Value), true));
        presses(&mut page, Event::SortTree(Column::Value));
        assert_eq!(page.tree_sort, (Some(Column::Value), false));
        presses(&mut page, Event::SortTree(Column::Value));
        assert_eq!(page.tree_sort, (None, true));
        assert_eq!(page.flat_sort, (Column::Kind, true));
        presses(&mut page, Event::SortFlat(Column::Kind));
        assert_eq!(page.flat_sort, (Column::Kind, false));
        presses(&mut page, Event::SortFlat(Column::Name));
        assert_eq!(page.flat_sort, (Column::Name, true));
    }

    /// The last hidden sensor brought back puts the switch back to off, and
    /// a press writes both lists whole.
    #[test]
    fn the_switch_goes_off_with_the_last_hidden_sensor() {
        let fixture = Fixture::new();
        let naming = fixture.naming();
        let mut page = Sensors::default();
        let mut state = State::default();
        let listing = fixture.listing(
            &settings("", None, Grouping::Kind),
            &Sensors::default(),
            &naming,
        );
        let mut press = |page: &mut Sensors, event: Event| {
            apply(vec![event], &listing, &naming, page, &mut state);
        };
        press(&mut page, Event::Hide("cpu/0/temp/package".to_owned()));
        press(&mut page, Event::HiddenToo(true));
        assert!(page.hidden_too);
        press(&mut page, Event::Hide("cpu/0/temp/package".to_owned()));
        assert!(!page.hidden_too);
        assert_eq!(page.marks.hidden, Vec::<String>::new());
        let kept = state.take_kept();
        assert!(kept.contains(&Keep::SensorMarks(SensorMarks::default())));
    }
}
