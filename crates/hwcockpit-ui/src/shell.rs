// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The window's frame: the header across the top, which is the title bar
//! (ADR-0127), the status bar across the foot, and between them the side bar
//! beside the page and, while it is open, the strip with the log under the
//! page (ADR-0126).
//!
//! Laid out by hand, box by box, with lengths of its own, and not with
//! egui's own layout: the boxes have to come out where they were measured,
//! to the fraction of a pixel, and egui's spacing is its own.
//!
//! What it draws is the model's; what it keeps from frame to frame - the
//! page, the theme, the fold, the keyboard - is the frame's [`State`],
//! which the event loop owns and stores; what it knows of the window -
//! whether it is maximised - is handed in ([`Window`]), and what it asks of
//! the window goes out as egui's viewport commands, which the event loop
//! carries out (`app.rs`). The pictures draw the same function without a
//! window (`pictures.rs`), and their commands go nowhere.
//!
//! What changes with the window's width is decided here, before anything
//! is laid out: the header in two rows under 1120 px (`header::two_rows`)
//! and in more where its parts do not fit the lines, as tall as its lines
//! (`header::Bar`), the side bar folded under 1180 px (`sidebar::narrow`),
//! the status bar's facts by their own widths (`status_bar.rs`).

pub(crate) mod access;
mod alarm;
mod bands;
pub(crate) mod closing;
mod command_palette;
mod connection;
pub(crate) mod focus;
mod header;
pub(crate) mod icons;
pub(crate) mod keys;
pub(crate) mod light;
mod log_strip;
mod messages;
pub(crate) mod palette;
pub(crate) mod route;
pub(crate) mod scroll;
mod sealed;
mod sidebar;
pub(crate) mod start;
pub(crate) mod starting;
pub(crate) mod state;
mod status_bar;
mod status_zoom;
pub(crate) mod strip;
pub(crate) mod text;
pub(crate) mod theme;
pub(crate) mod title;
mod toast_stack;
pub(crate) mod toasts;
mod unreadable;
pub(crate) mod zoom;

use std::time::{Duration, Instant};

use egui::{
    CornerRadius, CursorIcon, Id, PointerButton, Rect, Sense, Stroke, StrokeKind, Ui,
    ViewportCommand, pos2, vec2,
};

use self::access::Told;
use self::focus::{Landing, Ring, activated};
pub(crate) use self::header::tip_line;
use self::start::Shown;
pub(crate) use self::state::State;
use self::text::{Face, Text, line_height};
use crate::look::{self, size};
use crate::model::Model;

/// What the frame knows of the window it is drawn in.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Window {
    /// Whether the window fills the screen's work area: the middle button
    /// restores it then, and the edges do not resize it.
    pub(crate) maximised: bool,
    /// How far the window reaches past the screen on every side, in points,
    /// while it is maximised (`overhang` in `app.rs`): the frame is drawn
    /// that far inside it, so that none of it is off the screen.
    pub(crate) overhang: f32,
    /// Whether the window is minimised: nothing asks of its own accord then
    /// (NF-004).
    pub(crate) hidden: bool,
}

/// What `main` keeps free under a control the keyboard brings into sight,
/// for its ring, below what lies over its foot.
const RING_ROOM: f32 = 8.0;

/// The status bar's height.
const STATUS_HEIGHT: f32 = 30.0;

/// The scroll bar's room `main` keeps beside the page whether it scrolls or
/// not: a classic Windows scroll bar's 15 px, measured on 2026-10-30. The
/// bar stands in it, the thumb in its middle (`scroll.rs`), so that showing
/// it moves nothing.
pub(crate) const GUTTER: f32 = 15.0;

/// Where `main`'s scroll bar stands: the gutter at its right, its whole
/// height.
pub(crate) fn gutter(main: Rect) -> Rect {
    Rect::from_min_max(pos2(main.max.x - GUTTER, main.min.y), main.max)
}

/// How far from the window's edge a press resizes it, in points.
const EDGE: f32 = 5.0;

/// The rectangles the frame laid out, for whoever draws into them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Regions {
    pub(crate) header: Rect,
    pub(crate) side: Rect,
    pub(crate) status: Rect,
    /// `main`: the page and its padding, under the header and beside the
    /// side bar.
    pub(crate) main: Rect,
    /// The column: where the page itself goes.
    pub(crate) column: Rect,
    /// The strip with the log under `main`, while it is open.
    pub(crate) strip: Option<Rect>,
}

/// How the frame stands at a width: whether the side bar is folded and
/// whether its fold can be chosen. The header's height is its content's
/// (`header::Bar`), handed to [`regions`] beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Shape {
    /// The side bar folded to its glyphs: by hand, or by the width.
    pub(crate) folded: bool,
    /// The width leaves the fold to a choice, and the button is drawn.
    pub(crate) choosable: bool,
}

impl Shape {
    /// The frame's shape in a window this wide, with the fold chosen.
    pub(crate) fn at(width: f32, folded_by_hand: bool) -> Self {
        let narrow = sidebar::narrow(width);
        Self {
            folded: folded_by_hand || narrow,
            choosable: !narrow,
        }
    }
}

/// The header's height where its group keeps a line of its own and the
/// field its place in the first row - the least it has in a window this
/// wide, and what it has in every frame its parts fit those lines
/// (`header::height`). For whatever lays out the frame without drawing it.
#[cfg(test)]
pub(crate) fn least_header(width: f32) -> f32 {
    header::height(header::two_rows(width))
}

/// The rectangles of the frame in a window of this size and shape: the
/// header `header` tall, the status bar as tall as it is, and the side bar
/// beside `main` between them.
pub(crate) fn regions(screen: Rect, shape: Shape, header: f32) -> Regions {
    regions_with(screen, shape, header, None)
}

/// The same with the strip with the log open at a height: under `main` and
/// beside the side bar, which keeps its full height; the page takes what the
/// strip leaves.
pub(crate) fn regions_with(screen: Rect, shape: Shape, header: f32, strip: Option<f32>) -> Regions {
    let status = Rect::from_min_max(pos2(screen.min.x, screen.max.y - STATUS_HEIGHT), screen.max);
    // No lower than the status bar, in a window lower than the header's
    // lines.
    let header = Rect::from_min_size(
        screen.min,
        vec2(screen.width(), header.min(status.min.y - screen.min.y)),
    );
    let side = Rect::from_min_max(
        pos2(screen.min.x, header.max.y),
        pos2(screen.min.x + sidebar::width(shape.folded), status.min.y),
    );
    let strip = strip.map(|height| {
        Rect::from_min_max(
            pos2(side.max.x, status.min.y - height),
            pos2(screen.max.x, status.min.y),
        )
    });
    let main = Rect::from_min_max(
        pos2(side.max.x, header.max.y),
        pos2(
            screen.max.x,
            strip.map_or(status.min.y, |strip| strip.min.y),
        ),
    );
    // `main`'s padding, the eighth space, inside its scroll bar's room; the
    // column as wide as that leaves and no wider than
    // [`look::PAGE_WIDTH_WIDE`], in the middle.
    let padding = look::SPACE[7];
    let inner = Rect::from_min_max(
        main.min + vec2(padding, padding),
        pos2(main.max.x - GUTTER - padding, main.max.y - padding),
    );
    let width = inner.width().min(look::PAGE_WIDTH_WIDE);
    let column = Rect::from_min_size(
        pos2(inner.min.x + (inner.width() - width) / 2.0, inner.min.y),
        vec2(width, inner.height()),
    );
    Regions {
        header,
        side,
        status,
        main,
        column,
        strip,
    }
}

/// The regions while the first-run setup holds the window: no side bar,
/// `main` from the window's left edge, and the column no wider than
/// [`look::PAGE_WIDTH`], the width the setup was drawn for.
pub(crate) fn without_side(regions: Regions) -> Regions {
    let left = regions.side.min.x;
    let main = Rect::from_min_max(pos2(left, regions.main.min.y), regions.main.max);
    let padding = look::SPACE[7];
    let inner = Rect::from_min_max(
        main.min + vec2(padding, padding),
        pos2(main.max.x - GUTTER - padding, main.max.y - padding),
    );
    let width = inner.width().min(look::PAGE_WIDTH);
    Regions {
        side: Rect::from_min_max(regions.side.min, pos2(left, regions.side.max.y)),
        main,
        column: Rect::from_min_size(
            pos2(inner.min.x + (inner.width() - width) / 2.0, inner.min.y),
            vec2(width, inner.height()),
        ),
        strip: None,
        ..regions
    }
}

/// Draws the frame round the page on screen, and returns where the page
/// goes.
///
/// Above the page, `main` holds the bands, the connection panel while there
/// is no connection (`connection.rs`) and the page's title where it has one
/// (`title.rs`).
///
/// While the window gets ready, its start screen stands over all of it, and
/// the frame behind is drawn only once the screen goes.
#[expect(
    clippy::too_many_lines,
    reason = "the frame's parts in the document's order, which is the order Tab walks"
)]
pub(crate) fn frame(ui: &mut Ui, model: &Model, state: &mut State, window: Window) -> Regions {
    let screen = ui.max_rect().shrink(window.overhang);
    let time = ui.input(|input| input.time);
    state.now = time;
    // The zoom's keys, from anywhere - over the start screen and the palette
    // as well (`shortcut`); a zoom that changed is written once it has stood
    // still.
    state.zoom.keys(ui);
    // Windows' window menu by its key, from anywhere as well - Windows
    // offers it over whatever a window of its own shows -, under the
    // header's first row (`keys::window_menu`, `App::paint` shows it).
    if keys::window_menu(ui) {
        state.ask_window_menu(header::window_menu_at(screen));
    }
    if let Some(delay) = state.zoom.settle(time) {
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(delay));
    }
    let shown = follow_start(ui, model, state, time);
    if shown == Shown::Standing
        && let Some(start) = &state.start
    {
        let palette = state.palette();
        start::show(
            ui,
            screen,
            start,
            shown,
            model,
            &palette,
            time,
            &*state.speech,
        );
        let bar = header::Bar::lay(ui.painter(), screen.width(), model, &palette, state);
        return regions(
            screen,
            Shape::at(screen.width(), state.folded),
            bar.height(),
        );
    }

    // Whether the window has room for the strip with the log, from its size
    // before anything is laid out.
    state.strip.measure(screen.size());

    // The wait after a start that worked ends with the connection, looked
    // at every `LOOK`.
    state.starting.follow(model.connected, Instant::now());
    if state.starting.waiting() {
        ui.ctx().request_repaint_after(starting::LOOK);
    }
    // Frames that stay away are said once they are three cycles late, as
    // the watchdog's timer went off.
    if let Some(due) = model.overdue_in() {
        ui.ctx().request_repaint_after(Duration::from_millis(due));
    }
    // The programs that deliver sensors of their own are read for the
    // window, wherever it stands.
    state.consents.follow(model, &mut state.requests);
    // The handover hears whether the session may hand over, and whether its
    // receipt is still true; the questions about the service look at the
    // connection while an answer waits on it.
    state.handover.follow(model, &mut state.toasts);
    if state.stopping.follow(model.connected, Instant::now()) {
        ui.ctx().request_repaint_after(crate::stopping::LOOK);
    }
    // The runs that drive a fan, and the setup that walks them, hear what the
    // service said; the setup holds the window while it is open, without the
    // side bar and the strip.
    crate::setup::follow(state, model);
    // The proof run, the third run that drives a fan (`proofs.start` in
    // ADR-0173).
    state.proofs.follow(model.proof.as_ref(), model.connected);
    // The profile in force, which a switch's "Rückgängig" goes back to
    // (`active_profile`).
    state.overview.band.switch.in_force = crate::pages::overview::profile_switch::in_force(
        model
            .profiles
            .as_ref()
            .and_then(|profiles| profiles.stored.as_ref())
            .map(|stored| &stored.0.config),
    );
    state.strip.held_by_setup(state.setup.open);
    let palette = state.palette();
    state.tips.begin();

    // The command palette first: Ctrl+K from anywhere, and while it is open
    // its keys before the frame's, and it over everything in a layer of its
    // own (`command_palette.rs`).
    let open = command_palette::show(
        ui,
        model,
        &palette,
        state,
        Shape::at(screen.width(), state.folded),
    );
    state.focus.begin(ui);

    // The window's keys and the mouse's own buttons, before anything is laid
    // out, so that this frame draws what they changed: Ctrl+B folds, and
    // rests while the palette is open, as it rests behind a dialog; the
    // buttons for back and forward step through the pages (`route.rs` says
    // why those and not Alt+Left).
    if !open && !state.setup.open && !state.focus.covered() {
        sidebar::shortcut(ui, state, Shape::at(screen.width(), state.folded).choosable);
    }
    let shape = Shape::at(screen.width(), state.folded);
    let (back, forward) = ui.input(|input| {
        (
            input.pointer.button_pressed(PointerButton::Extra1),
            input.pointer.button_pressed(PointerButton::Extra2),
        )
    });
    if (back || forward) && state.step(forward) {
        state.focus.land(ui, Landing::Title);
    }

    // The skip link is the first stop of all, though it is drawn last, over
    // the header.
    let skip = ui.scope_id().with("skip");
    state.focus.reserve(skip);

    let strip = follow_strip(ui, state, window, time, open || state.focus.covered());
    follow_logs(ui, state, window, time);
    // The header laid out before anything else, so that everything under it
    // takes the height its lines come to in this frame.
    let bar = header::Bar::lay(ui.painter(), screen.width(), model, &palette, state);
    let regions = regions_with(screen, shape, bar.height(), strip);
    let regions = if state.setup.open {
        without_side(regions)
    } else {
        regions
    };
    let painter = ui.painter().clone();
    // The window's ground, which `main` shows round the page.
    painter.rect_filled(ui.max_rect(), CornerRadius::ZERO, palette.bg);

    // The landmarks a screen reader steps through (`Banner`, `Navigation`,
    // `Main`, `ContentInfo`, the strip's `Region`): what is drawn in each
    // is read inside it (`access.rs`).
    landmarks(ui, regions, state);
    header::show(ui, regions.header, &bar, model, &palette, window, state);
    // Not while the setup is open, which is a shape of the window of its
    // own, without navigation.
    if !state.setup.open {
        sidebar::show(
            ui,
            regions.side,
            model,
            &palette,
            state,
            shape.folded,
            shape.choosable,
        );
    }
    let graphics = model.info.as_ref().map_or(0, |info| info.graphics.len());
    retitle(ui, state, graphics);
    state.focus.main_begins();
    state.hidden = window.hidden;
    // Where the toasts stand this frame, before `main` brings a control into
    // sight above them; they are drawn last.
    state.toast_top = toast_stack::top(ui, screen, &palette, state);
    page_in_main(ui, regions, model, &palette, state, graphics, open);
    // The bench's two dialogs, outside the pages - a run goes on whichever
    // page is open - and not over the setup.
    crate::dialogs::calibration::show(ui, model, &palette, state);
    crate::dialogs::proof::show(ui, model, &palette, state);
    // The import and the saved copies, outside the pages as well: what they
    // ask has to outlive the page it was started on.
    crate::dialogs::import::show(ui, model, &palette, state);
    crate::dialogs::backups::show(ui, model, &palette, state);
    // The questions drawn once outside the pages: about the service, and
    // when a program asks to deliver sensors - over whatever page is on
    // screen.
    crate::dialogs::service_stop::show(
        ui,
        crate::processor::nothing_to_control(model.status.as_ref()),
        &palette,
        state,
    );
    crate::dialogs::program::show(ui, &palette, state);
    // And the question when the window is closed with a curve draft unsaved:
    // over any page, since the draft is kept while the editor is closed.
    closing::show(ui, model, &palette, state);
    // A source on a clock that no page read in this frame stops asking, and
    // a running one is woken when its next question is due.
    state.inventory.settle();
    if let Some(due) = state.inventory.next_due() {
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64((due - time).max(0.0)));
    }
    // After `main` in the document as on the screen, so the keyboard reaches
    // it after the page and before the status bar.
    if let Some(strip) = regions.strip {
        log_strip::show(ui, strip, model, &palette, state);
    }
    status_bar::show(ui, regions.status, model, &palette, state);
    // The receipts over everything, after the frame in the document as on the
    // screen.
    toast_stack::show(ui, screen, &palette, state);
    if !window.maximised {
        edges(ui, screen);
    }
    skip_link(ui, skip, screen, &palette, state);
    state.tips.end(ui);
    state.focus.end(ui, &palette);
    // Where the focus stands on the page and on no control, the screen
    // reader's goes to the page's heading or to `main`.
    let landing = match state.focus.landed() {
        Some(Landing::Title) => vec![title::heading_id(ui), main_id(ui)],
        Some(Landing::Main) => vec![main_id(ui)],
        _ => Vec::new(),
    };
    access::focus_to(ui.ctx(), &landing);
    if let (Shown::Leaving(_), Some(start)) = (shown, &state.start) {
        start::show(
            ui,
            screen,
            start,
            shown,
            model,
            &palette,
            time,
            &*state.speech,
        );
    }
    regions
}

/// The window's title (WCAG 2.4.2): the page's name, the same word its region
/// is named with, or the setup's while that is open (`titled`). Given to
/// Windows when it changes, and not every frame.
fn retitle(ui: &Ui, state: &mut State, graphics: usize) {
    let titled = window_title(state, graphics);
    if titled != state.window_title {
        ui.ctx()
            .send_viewport_cmd(ViewportCommand::Title(titled.clone()));
        state.window_title = titled;
    }
}

/// What the window's title says now (`titled`).
fn window_title(state: &State, graphics: usize) -> String {
    let words = &*state.speech;
    if state.setup.open {
        words.page_title(words.setup_title())
    } else {
        words.page_title(&state.route.page().mark(words, graphics).1)
    }
}

/// A page opened anew - from another page, or after the window was opened
/// again: its scroll at its top, and what it kept goes.
fn opened_anew(state: &mut State, on_screen: route::Page) {
    state.scroll = (Some(on_screen), 0.0);
    // The events page asks once more as it opens.
    if on_screen == route::Page::Events {
        state.events.reopen();
    }
    // The sensors page lets go of its pick, its sorts and its switch for
    // the hidden sensors, which were its own.
    if on_screen == route::Page::Sensors {
        state.sensors.reopen();
    }
    // The service's page asks Windows and the service anew.
    if on_screen == route::Page::Service {
        state.service.reopen();
    }
    // A graphics unit's page opens with its line of rested engines
    // closed and its chart on the headline, each unit's anew.
    if matches!(on_screen, route::Page::Graphics(_)) {
        state.graphics = crate::pages::graphics::Graphics::default();
    }
    // The curve editor's page is built anew; its draft stays.
    if on_screen == route::Page::Curves {
        state.curve_editor.visit();
    }
    // The settings page asks Windows anew for what it shows.
    if on_screen == route::Page::Settings {
        state.settings.reopen();
    }
    // The info page asks its builds anew, and its clock starts again: left, it
    // asked nothing (ADR-0137).
    if on_screen == route::Page::Info {
        state.info.reopen();
    }
}

/// `main`: the connection panel while the connection is gone, the page's
/// title and the page, scrolled together.
///
/// The wheel over `main` scrolls it, no further than the page's foot and
/// `main`'s padding under it - and what the toasts cover of `main`'s foot
/// while they stand ([`under_toasts`]); a page opened anew starts at its
/// top. Where the page is longer than `main`, its scroll bar stands in the
/// gutter `main` keeps for it on every page ([`GUTTER`], [`gutter`]), drawn
/// and worked as every box's (`scroll::bar`).
#[expect(
    clippy::too_many_lines,
    reason = "the bands, the page in the page's order, and the box that scrolls round them"
)]
fn page_in_main(
    ui: &mut Ui,
    regions: Regions,
    model: &Model,
    palette: &look::Palette,
    state: &mut State,
    graphics: usize,
    palette_open: bool,
) {
    let on_screen = state.route.page();
    if state.scroll.0 != Some(on_screen) {
        opened_anew(state, on_screen);
    }
    // Held to a length no page reaches before it is drawn with: an offset
    // that asks for "the foot, wherever it is" (`f32::MAX`, the pictures'
    // `bottom`) would leave no precision in the positions it moves, and the
    // foot it is held to below would be lost with it. 2^14 px, where an f32
    // still keeps a five-hundredth of a pixel: at a million it kept a
    // sixteenth, and the lengths the pages add up there came out a fifth of
    // a pixel short (the memory page's 1692.5 as 1692.3, 2026-10-31).
    let offset = state.scroll.1.clamp(0.0, 16_384.0);
    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(regions.main));
    inside.set_clip_rect(regions.main.intersect(ui.clip_rect()));
    // What is scrolled out of `main`'s sight stays where it is drawn, for
    // the screen reader's tree (`access::view`).
    let _viewed = access::view(&inside, regions.main);
    // A box that scrolls, its rings cut at its edge (`scroll.rs`).
    let region = state.focus.region();
    state.focus.clip(&inside, inside.clip_rect());
    state.foot_room = None;
    let column = regions.column.translate(vec2(0.0, -offset));
    // The emergency over every page, first in the column.
    let mut page = column;
    page.min.y = alarm::show(&inside, column, model, palette, state);
    // The warnings over every page, in this order: the rule's lost source and a
    // bus another program holds, the configuration that could not be read
    // (`config_sealed`, ADR-0062), and readings that stopped while the
    // connection stands.
    let (before, overdue) = bands::standing(model, &*state.speech);
    // What those bands say, in the window's one status region, which stands
    // from the first frame to the last; the emergency and the lost connection
    // say themselves, as alerts. Worked out only where a screen reader asked
    // for the tree.
    if access::on(ui.ctx()) {
        access::announce(ui, &bands::notices(model, &*state.speech));
    }
    page.min.y = bands::show(&inside, page, &before, palette);
    page.min.y = sealed::show(&inside, page, model, palette, state);
    // A state file the service could not read, and the way out of it
    // (`state_unreadable`, ADR-0223).
    page.min.y = unreadable::show(&inside, page, model, palette, state);
    page.min.y = bands::show(&inside, page, overdue.as_slice(), palette);
    // The page dimmed as a whole while its readings have stopped with the
    // pipe still standing: its ink the second one. The pages dim themselves
    // for a lost connection.
    state.stale = overdue.is_some();
    // The connection panel over every page while the connection is gone,
    // `look::GAP` above the page; its clock ticks by the second.
    if !model.connected {
        let speech = state.speech;
        let bottom = connection::show(&inside, page, model, palette, state, &*speech);
        page.min.y = bottom + look::GAP;
        ui.ctx().request_repaint_after(Duration::from_secs(1));
    }
    // The setup names itself with its own heading.
    let title = if state.setup.open {
        None
    } else {
        title::show(&inside, page, on_screen, graphics, palette, &*state.speech)
    };
    state.focus.main(regions.main, title);
    // The `h1` of the two pages that name themselves for screen readers
    // alone.
    if !state.setup.open && matches!(on_screen, route::Page::Overview | route::Page::Curves) {
        let (_, name) = on_screen.mark(&*state.speech, graphics);
        // The curve editor is named after what stands on its workbench - the
        // curve, the custom sensor -, and by its own name where nothing does.
        let name = if matches!(on_screen, route::Page::Curves) {
            state.curve_editor.heading_of().unwrap_or(name)
        } else {
            name
        };
        Told::heading(&name, 1).at(
            &inside,
            title::heading_id(ui),
            Rect::from_min_size(page.min, vec2(1.0, 1.0)),
        );
    }
    // How far down the column what is drawn reaches, from the column's top.
    let above = page.min.y - column.min.y;
    let mut reach = title.map_or(above, |title| title.max.y - column.min.y);
    state.reveal = None;
    if state.setup.open {
        // In place of whatever page the address names.
        let height = crate::pages::setup_wizard::show(&inside, page, model, state);
        reach = reach.max(above + height);
    } else if on_screen == route::Page::Overview {
        let height = crate::pages::overview::show(&inside, page, model, state);
        reach = reach.max(above + height);
    } else if on_screen == route::Page::Sensors {
        let height = crate::pages::sensors::show(&inside, page, model, state);
        reach = reach.max(above + height);
    } else if on_screen == route::Page::Events {
        let height = crate::pages::events::show(&inside, page, model, state);
        reach = reach.max(above + height);
    } else if on_screen == route::Page::Processor {
        let height = crate::pages::processor::show(&inside, page, model, state);
        reach = reach.max(above + height);
    } else if let route::Page::Graphics(index) = on_screen {
        let height = crate::pages::graphics::show(&inside, page, model, state, index);
        reach = reach.max(above + height);
    } else if on_screen == route::Page::Memory {
        let height = crate::pages::memory::show(&inside, page, model, state);
        reach = reach.max(above + height);
    } else if on_screen == route::Page::Drives {
        let height = crate::pages::storage::show(&inside, page, model, state);
        reach = reach.max(above + height);
    } else if on_screen == route::Page::Network {
        let height = crate::pages::network::show(&inside, page, model, state);
        reach = reach.max(above + height);
    } else if on_screen == route::Page::Curves {
        let height = crate::pages::curve_editor::show(&inside, page, model, state);
        reach = reach.max(above + height);
    } else if on_screen == route::Page::Control {
        let height = crate::pages::control::show(&inside, page, model, state);
        reach = reach.max(above + height);
    } else if on_screen == route::Page::Service {
        let height = crate::pages::service::show(&inside, page, model, state);
        reach = reach.max(above + height);
    } else if on_screen == route::Page::Logs {
        // The one page that fills `main` rather than growing it: the card
        // takes the column's height and its list scrolls inside.
        let fills = Rect::from_min_max(page.min, pos2(page.max.x, column.max.y));
        let height = crate::pages::logs::show(&inside, fills, model, state);
        reach = reach.max(above + height);
        // Its heading is the card's name, where the focus lands.
        state.focus.main(regions.main, state.logs.heading);
    } else if on_screen == route::Page::Settings {
        let height = crate::pages::settings::show(&inside, page, model, state);
        reach = reach.max(above + height);
    } else if on_screen == route::Page::Info {
        let height = crate::pages::info::show(&inside, page, model, state);
        reach = reach.max(above + height);
    } else if on_screen == route::Page::Wireless {
        // Shown wherever the side bar offers it, and it says for itself
        // when there is no wireless card to hear with.
        let height = crate::pages::wireless::show(&inside, page, model, state);
        reach = reach.max(above + height);
    } else if on_screen == route::Page::Battery {
        // Shown whether or not the service reads a battery, as the pages
        // above are: the page says for itself what is missing.
        let height = crate::pages::battery::show(&inside, page, model, state);
        reach = reach.max(above + height);
    }
    // What follows the page - the dialogs, the strip, the status bar - is
    // not the page, and keeps its ink.
    state.stale = false;
    state.focus.unclip();
    // How far it may scroll: the foot of what was drawn, unscrolled, and
    // `main`'s padding under it, past `main`'s lower edge - in whole pixels:
    // the content's height less `main`'s, each rounded (measured on
    // 2026-10-30: 1554 less 678 for a content of 1554.21 in a `main` of
    // 677.61).
    let content = regions.column.min.y + reach + look::SPACE[7] - regions.main.min.y;
    // In sixty-fourths of a pixel first, so that a length that is whole and
    // a half is rounded up.
    let sixty_fourths = |length: f32| (length * 64.0).round() / 64.0;
    // And while toasts stand, further by what they cover of `main`'s foot
    // (`under_toasts`): a control at the page's foot that the keyboard
    // reaches is brought above them as any other (`wanted_offset`; WCAG 2.2,
    // 2.4.11), where at the foot alone it could stand wholly under them. A
    // page that leaves that room under its foot already does not scroll for
    // it; without toasts the foot is as far as it goes, and once they go a
    // page scrolled past its foot is held at it again.
    let most = (sixty_fourths(content).round() - sixty_fourths(regions.main.height()).round()
        + under_toasts(regions.main, state))
    .max(0.0);
    let wheel = if palette_open || !ui.rect_contains_pointer(regions.main) {
        0.0
    } else {
        ui.input(|input| input.smooth_scroll_delta.y)
    };
    let wanted = wanted_offset(&inside, regions.main, offset, region, state);
    let scrolled = (wanted - wheel).clamp(0.0, most);
    let scrolled = scroll::bar(
        &inside,
        &scroll::Bar {
            id: Id::NULL.with("main scroll bar"),
            layer: inside.layer_id(),
            strip: gutter(regions.main),
            clip: regions.main.intersect(ui.clip_rect()),
            axis: scroll::Axis::Down,
            length: regions.main.height(),
            most,
        },
        scrolled,
        palette,
    );
    if (scrolled - offset).abs() > f32::EPSILON {
        ui.ctx().request_repaint();
    }
    state.scroll.1 = scrolled;
}

/// Where `main` is to be scrolled for the next frame before the wheel: a place
/// a page asked to be brought into view, its middle to `main`'s, in whole
/// pixels; else the control the keyboard went to, brought just into sight above
/// the room `main` keeps free at its foot: what lies over it - the toasts from
/// the topmost one's box down (`toast_top`), or the setup's bar (`foot_room`),
/// whichever reaches higher - and 8 px for the ring ([`RING_ROOM`]), no more
/// than `main` shows (WCAG 2.2, 2.4.11).
fn wanted_offset(
    inside: &Ui,
    main: Rect,
    offset: f32,
    region: focus::Region,
    state: &mut State,
) -> f32 {
    let covered = under_toasts(main, state)
        .max(state.foot_room.unwrap_or(0.0))
        .max(0.0);
    let keep_free = (covered.round() + RING_ROOM).min(main.height().max(0.0));
    match state.reveal.take() {
        Some(rect) => (offset + rect.center().y - main.center().y).round(),
        None => state
            .focus
            .arrived_in(inside, region)
            .map_or(offset, |target| {
                scroll::brought(
                    offset,
                    (main.min.y, main.max.y - keep_free),
                    (target.min.y, target.max.y),
                )
            }),
    }
}

/// How much of `main`'s foot the toasts cover this frame, from the topmost
/// one's box down (`toast_top`), in whole pixels and no more than `main`
/// shows; nought while none stands. `main` keeps it free of a control the
/// keyboard reaches ([`wanted_offset`]), and scrolls past the page's foot
/// by it ([`page_in_main`]).
fn under_toasts(main: Rect, state: &State) -> f32 {
    state.toast_top.map_or(0.0, |top| {
        (main.max.y - top)
            .clamp(0.0, main.height().max(0.0))
            .round()
    })
}

/// Where the start screen stands (ADR-0156): followed with the model, gone
/// once it has faded, and the frame drawn again when its next step is due.
fn follow_start(ui: &Ui, model: &Model, state: &mut State, time: f64) -> Shown {
    if let Some(start) = &mut state.start {
        start.reduced = look::still(ui.ctx());
    }
    let shown = state
        .start
        .as_mut()
        .map_or(Shown::Gone, |start| start.follow(model, time));
    if let Some(start) = &state.start {
        if let Some(delay) = start.again_in(time) {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(delay));
        }
        if start.gone(time) {
            state.start = None;
        }
    }
    shown
}

/// The strip with the log, before it is laid out: Ctrl+J opens it and
/// closes it again, wherever the focus is, where it is offered and nothing
/// lies over the window (`shortcut`); a height that stood still long enough is
/// stored; the feed is held while the strip is open and let go when it
/// closes; and the clock of "Folgen" runs while it is on and the window is
/// not minimised. Says how high the strip is drawn, where it is open; asks
/// for the frame to be drawn again when something falls due.
fn follow_strip(
    ui: &Ui,
    state: &mut State,
    window: Window,
    time: f64,
    palette_open: bool,
) -> Option<f32> {
    // At rest while the palette lies over the window, as behind a dialog.
    if !palette_open && strip::chord(ui, state.strip.offered(state.route.page())) {
        if state.strip.open(state.route.page()) {
            state.strip.close_from(ui);
        } else {
            state.strip.toggle();
        }
    }
    let open = state.strip.open(state.route.page());
    state.strip.hold_feed(open);
    let following = state.strip.following();
    let settles = state.strip.settle(time);
    let turns = state
        .strip
        .feed_mut()
        .and_then(|feed| feed.follow(following, time, window.hidden));
    // Not while minimised: the window's own showing draws the next frame,
    // which pays what is owed.
    let turns = turns.filter(|_| !window.hidden);
    if let Some(delay) = [settles, turns].into_iter().flatten().reduce(f64::min) {
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(delay.max(0.0)));
    }
    #[expect(
        clippy::cast_precision_loss,
        reason = "a height of a few hundred points"
    )]
    open.then(|| state.strip.drawn() as f32)
}

/// The log page's feed, held while the page is on screen and let go when it
/// is left - its clock with it (ADR-0094) -, the line the strip
/// handed over taken as it stands, and the clock of its "Folgen" run while
/// it is on and the window not minimised (`LogFeed`).
fn follow_logs(ui: &Ui, state: &mut State, window: Window, time: f64) {
    let open = state.route.page() == route::Page::Logs;
    state.logs.hold(open, &mut state.wanted_line);
    // Not while minimised: the window's own showing draws the next frame,
    // which pays what is owed.
    if let Some(delay) = state
        .logs
        .follow(time, window.hidden)
        .filter(|_| !window.hidden)
    {
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(delay.max(0.0)));
    }
}

/// The node of `main`, where the focus lands after the skip link.
fn main_id(ui: &Ui) -> Id {
    ui.ctx().viewport_id().0.with("hwcockpit main")
}

/// The strip's region, for the controls that change it to point at: the
/// status bar's button, the service page's and the strip's own edge.
pub(crate) fn strip_id() -> Id {
    Id::NULL.with("hwcockpit log strip")
}

/// The window's landmarks, the frame's parts, as nodes that hold what is
/// drawn in them: the header's banner, the side bar's navigation
/// (`navigation`), `main`, the strip's region (`log_strip`) and the status
/// bar's content information (`status_bar`).
fn landmarks(ui: &Ui, regions: Regions, state: &State) {
    use egui::Role;
    let words = &*state.speech;
    // Side by side under the window, never one in another; what is scrolled
    // out of `main` is in it all the same, as it is seen through it.
    let landmark = |role: Role, name: &str, id: Id, rect: Rect| {
        Told::new(role)
            .named(name)
            .container()
            .keeps_texts()
            .stays()
            .at(ui, id, rect);
    };
    let scope = ui.scope_id().with("landmark");
    landmark(Role::Banner, "", scope.with("banner"), regions.header);
    if regions.side.width() > 0.0 {
        landmark(
            Role::Navigation,
            words.navigation(),
            scope.with("navigation"),
            regions.side,
        );
    }
    landmark(Role::Main, "", main_id(ui), regions.main);
    if let Some(strip) = regions.strip {
        landmark(Role::Region, words.log_strip(), strip_id(), strip);
    }
    landmark(
        Role::ContentInfo,
        words.status_bar(),
        scope.with("status"),
        regions.status,
    );
}

/// The link that skips the header and the side bar (WCAG 2.4.1): off the
/// window until it has the focus, then over the header's corner. It puts
/// the focus on `main`.
fn skip_link(ui: &Ui, id: Id, screen: Rect, palette: &look::Palette, state: &mut State) {
    let text = Text::new(
        ui.painter(),
        state.speech.skip_to_content(),
        Face::Body,
        size::TEXT,
        0.0,
        palette.link(palette.ink),
    );
    let line = line_height(size::TEXT);
    let size = vec2(
        text.width() + 2.0 * (look::SPACE[5] + 1.0),
        line + 2.0 * (look::SPACE[2] + 1.0),
    );
    let focused = ui.ctx().memory(|memory| memory.has_focus(id));
    // Twice its own height higher until it has the focus: off the window,
    // where no pointer reaches it.
    let top = if focused { 4.0 } else { 4.0 - 2.0 * size.y };
    let rect = Rect::from_min_size(screen.min + vec2(4.0, top), size);
    let response = ui.interact(rect, id, Sense::click());
    state
        .focus
        .reserved(ui, &response, Ring::around(rect, look::RADIUS));
    // A link to the page's content (`#content`), which stands before the frame
    // and in no landmark, and is read first.
    Told::link(state.speech.skip_to_content())
        .url("#content")
        .read_first()
        .on(ui, &response);
    if focused {
        let boxed = snapped(ui, rect);
        ui.painter()
            .rect_filled(boxed, radius(look::RADIUS), palette.bg_panel);
        ui.painter().rect_stroke(
            boxed,
            radius(look::RADIUS),
            Stroke::new(1.0, palette.link(palette.accent)),
            StrokeKind::Inside,
        );
        text.paint_in_line(
            ui.painter(),
            rect.min + vec2(1.0 + look::SPACE[5], 1.0 + look::SPACE[2]),
            line,
        );
    }
    if activated(ui, &response, true) {
        state.focus.land(ui, Landing::Main);
    }
}

/// The window's edges, which resize it: the header is the title bar, and
/// Windows' own frame is gone with it (`with_decorations(false)`, `app.rs`).
///
/// Laid over everything else, so that a press at the edge resizes the window
/// even where the header would take it for a drag. Not while the window is
/// maximised: there is nothing to pull.
fn edges(ui: &Ui, screen: Rect) {
    use egui::viewport::ResizeDirection as Direction;
    let (left, right, top, bottom) = (screen.min.x, screen.max.x, screen.min.y, screen.max.y);
    let strips = [
        (
            Direction::NorthWest,
            Rect::from_min_max(pos2(left, top), pos2(left + EDGE, top + EDGE)),
        ),
        (
            Direction::NorthEast,
            Rect::from_min_max(pos2(right - EDGE, top), pos2(right, top + EDGE)),
        ),
        (
            Direction::SouthWest,
            Rect::from_min_max(pos2(left, bottom - EDGE), pos2(left + EDGE, bottom)),
        ),
        (
            Direction::SouthEast,
            Rect::from_min_max(pos2(right - EDGE, bottom - EDGE), pos2(right, bottom)),
        ),
        (
            Direction::North,
            Rect::from_min_max(pos2(left + EDGE, top), pos2(right - EDGE, top + EDGE)),
        ),
        (
            Direction::South,
            Rect::from_min_max(pos2(left + EDGE, bottom - EDGE), pos2(right - EDGE, bottom)),
        ),
        (
            Direction::West,
            Rect::from_min_max(pos2(left, top + EDGE), pos2(left + EDGE, bottom - EDGE)),
        ),
        (
            Direction::East,
            Rect::from_min_max(pos2(right - EDGE, top + EDGE), pos2(right, bottom - EDGE)),
        ),
    ];
    for (direction, rect) in strips {
        let cursor = match direction {
            Direction::North | Direction::South => CursorIcon::ResizeVertical,
            Direction::East | Direction::West => CursorIcon::ResizeHorizontal,
            Direction::NorthWest | Direction::SouthEast => CursorIcon::ResizeNwSe,
            Direction::NorthEast | Direction::SouthWest => CursorIcon::ResizeNeSw,
        };
        let id = ui.scope_id().with(("edge", format!("{direction:?}")));
        let response = ui.interact(rect, id, Sense::drag()).on_hover_cursor(cursor);
        // The window's edge: nothing to read.
        access::ground(&response);
        if response.is_pointer_button_down_on() && ui.input(|input| input.pointer.primary_pressed())
        {
            ui.ctx()
                .send_viewport_cmd(ViewportCommand::BeginResize(direction));
        }
    }
}

/// The room `count` parts leave between them, `gap` apart.
pub(crate) fn gaps(count: usize, gap: f32) -> f32 {
    let between = u16::try_from(count.saturating_sub(1)).unwrap_or(u16::MAX);
    f32::from(between) * gap
}

/// A rectangle put on whole pixels, for a box's ground and border: each
/// edge to the nearest pixel.
pub(crate) fn snapped(ui: &Ui, rect: Rect) -> Rect {
    let ppp = ui.ctx().pixels_per_point();
    let round = |value: f32| (value * ppp).round() / ppp;
    Rect::from_min_max(
        pos2(round(rect.min.x), round(rect.min.y)),
        pos2(round(rect.max.x), round(rect.max.y)),
    )
}

/// A corner radius in whole points, as egui keeps them.
pub(crate) fn radius(points: f32) -> CornerRadius {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the window's radii are a few points"
    )]
    CornerRadius::same(points.round().clamp(0.0, 255.0) as u8)
}

/// A dotted line under a word that has an explanation behind it: squares of
/// one pixel with one between them.
///
/// The squares go into one mesh of their own: as rectangles, egui would
/// draw each as a line segment one pixel long and shorten it by a quarter
/// pixel at either end (`tessellate_rect` in epaint 0.38), which leaves
/// nothing of it.
pub(crate) fn dotted(ui: &Ui, from: f32, to: f32, y: f32, colour: egui::Color32) {
    let ppp = ui.ctx().pixels_per_point();
    let pixel = 1.0 / ppp;
    let y = (y * ppp).round() / ppp;
    let mut x = (from * ppp).round() / ppp;
    let mut mesh = egui::Mesh::default();
    while x + pixel <= to + 0.01 {
        mesh.add_colored_rect(Rect::from_min_size(pos2(x, y), vec2(pixel, pixel)), colour);
        x += 2.0 * pixel;
    }
    ui.painter().add(egui::Shape::mesh(mesh));
}

/// A layer of its own over the frame, for what lies over the page - a
/// popover, the palette and its scrim, the toasts - with a [`Ui`] to draw
/// and be pressed in it.
///
/// Registered as an area over `rect` for this pass, as egui 0.38 asks of a
/// layer shown without an [`egui::Area`] (`Areas::set_state`), so that the
/// pointer finds it over the frame; and moved to the top of its order, so
/// that of two layers of one order the one drawn later lies over the other,
/// whichever appeared first.
pub(crate) fn layer(ui: &Ui, name: &str, order: egui::Order, rect: Rect) -> Ui {
    let layer = egui::LayerId::new(order, Id::NULL.with(("hwcockpit layer", name)));
    ui.ctx().memory_mut(|memory| {
        let areas = memory.areas_mut();
        areas.set_state(
            layer,
            egui::AreaState {
                pivot_pos: Some(rect.min),
                pivot: egui::Align2::LEFT_TOP,
                size: Some(rect.size()),
                interactable: true,
                last_became_visible_at: None,
            },
        );
        areas.move_to_top(layer);
    });
    Ui::new(
        ui.ctx().clone(),
        layer.id,
        egui::UiBuilder::new().layer_id(layer).max_rect(rect),
    )
}

/// A [`Ui`] of its own over `rect` on the layer of `ui`, clipped to `clip`:
/// for what a drawing function that is handed a shared [`Ui`] needs a child
/// for - an egui text field, a card's body kept inside its edge.
pub(crate) fn child(ui: &Ui, rect: Rect, clip: Rect) -> Ui {
    let mut child = Ui::new(
        ui.ctx().clone(),
        ui.scope_id()
            .with(("child", rect.min.x.to_bits(), rect.min.y.to_bits())),
        egui::UiBuilder::new()
            .layer_id(ui.layer_id())
            .max_rect(rect),
    );
    child.set_clip_rect(clip);
    child
}

/// A shadow of layers under a box with this corner: each offset, spread - a
/// negative spread shrinks the box - and blurred over its blur radius
/// (the palette's `shadow_pop` and the tip's own).
pub(crate) fn shadow(painter: &egui::Painter, rect: Rect, corner: f32, layers: &[look::Shadow]) {
    for layer in layers {
        let shadow = rect
            .translate(vec2(f32::from(layer.x), f32::from(layer.y)))
            .expand(f32::from(layer.spread));
        if !shadow.is_positive() {
            continue;
        }
        painter.add(
            egui::epaint::RectShape::filled(
                shadow,
                radius((corner + f32::from(layer.spread)).max(0.0)),
                look::colour(layer.colour),
            )
            .with_blur_width(f32::from(layer.blur)),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::sensors::list::Column;
    use crate::preferences::Preferences;

    /// A page opened from the side bar is opened anew: the sensors page's
    /// sorts and switch go, the events page asks again (`opened_anew`;
    /// before, only a window opened from the tray did this).
    #[test]
    fn a_page_opened_from_another_starts_anew() {
        let mut state = State::from_preferences(&Preferences::default());
        state.sensors.hidden_too = true;
        state.sensors.flat_sort = (Column::Low, false);
        opened_anew(&mut state, route::Page::Sensors);
        assert!(!state.sensors.hidden_too);
        assert_eq!(state.sensors.flat_sort, (Column::Kind, true));
        assert_eq!(state.scroll, (Some(route::Page::Sensors), 0.0));
        // Opened on another page, the sensors page keeps what it holds
        // until it is opened itself.
        state.sensors.hidden_too = true;
        opened_anew(&mut state, route::Page::Overview);
        assert!(state.sensors.hidden_too);
    }

    /// "is one limit for the column, whichever page stands in it": the
    /// regions are laid out without the page, the column no wider than
    /// [`look::PAGE_WIDTH_WIDE`]; the one exception is no page, the first-run
    /// setup, at [`look::PAGE_WIDTH`].
    #[test]
    fn the_column_has_one_limit_whichever_page_stands_in_it() {
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(2560.0, 1400.0));
        let laid = regions(screen, Shape::at(2560.0, false), least_header(2560.0));
        assert!((laid.column.width() - look::PAGE_WIDTH_WIDE).abs() < f32::EPSILON);
        assert!((laid.column.width() - 1600.0).abs() < f32::EPSILON);
        let setup = without_side(laid);
        assert!((setup.column.width() - look::PAGE_WIDTH).abs() < f32::EPSILON);
        assert!((setup.column.width() - 1180.0).abs() < f32::EPSILON);
    }

    /// "the window's title": the page's name, as its region is named; the
    /// adapter counted where there is more than one; the setup's while that
    /// is open. Given to Windows once per change.
    #[test]
    fn the_window_s_title_names_the_page() {
        let mut state = State::from_preferences(&Preferences {
            last_page: Some("#/rules/control".to_owned()),
            ..Preferences::default()
        });
        assert_eq!(window_title(&state, 0), "Ausgänge – HardwareCockpit");
        state.go(route::Page::Service);
        assert_eq!(window_title(&state, 0), "Dienst – HardwareCockpit");
        state.go(route::Page::Overview);
        assert_eq!(
            window_title(&state, 0),
            format!("{} – HardwareCockpit", state.speech.overview())
        );
        state.go(route::Page::Graphics(1));
        assert_eq!(
            window_title(&state, 2),
            format!("{} – HardwareCockpit", state.speech.graphics_label(1, 2))
        );
        state.go(route::Page::Graphics(0));
        assert_eq!(
            window_title(&state, 1),
            format!("{} – HardwareCockpit", state.speech.graphics_label(0, 1))
        );
        state.setup.open = true;
        assert_eq!(
            window_title(&state, 1),
            format!("{} – HardwareCockpit", state.speech.setup_title())
        );
        state.setup.open = false;

        let ctx = egui::Context::default();
        let titles = |state: &mut State| {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| retitle(ui, state, 1));
            output.textures_delta.clear();
            output
                .viewport_output
                .values()
                .flat_map(|viewport| viewport.commands.clone())
                .filter_map(|command| match command {
                    ViewportCommand::Title(title) => Some(title),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(titles(&mut state).len(), 1);
        assert_eq!(titles(&mut state), Vec::<String>::new(), "unchanged");
        state.go(route::Page::Logs);
        assert_eq!(
            titles(&mut state),
            vec![format!("{} – HardwareCockpit", state.speech.logs_page())]
        );
    }
}

/// On the window against the made-up service: a sheet opened over the page
/// lies over it, at every point - what [`layer`] puts on a layer of its own
/// above the page. In a window of 1600 by 1100 on the overview in `limited`,
/// with the board's grid in place: egui paints a layer over the page
/// whatever lies under it. 1100 and not 900 since the band holds the cards
/// of the outputs in trouble (ADR-0241): the hour's chart stands under them,
/// and its marks must be in the window to be pressed.
#[cfg(test)]
#[cfg(feature = "mock")]
mod layering {
    use egui::accesskit::Role;

    use crate::mock::address::{Address, Scenario};
    use crate::testing::{Opening, Window};

    /// The overview in `limited` at 1600 by 1100.
    fn overview() -> Window {
        Opening::default()
            .address(Address {
                scenario: Scenario::Limited,
                ..Address::PLAIN
            })
            .size(1600.0, 1100.0)
            .open()
    }

    /// The sheet a button opens: its box, a press on the first button of
    /// that name after the text `after` having opened it, and the dialog
    /// read first once it stands.
    fn opened(window: &mut Window, after: &str, button: &str) -> egui::Rect {
        let read = window.widgets();
        let from = read
            .iter()
            .position(|each| each.name == after)
            .unwrap_or_else(|| panic!("{after:?} is read"));
        let at = read[from..]
            .iter()
            .find(|each| each.role == Role::Button && each.name == button)
            .unwrap_or_else(|| panic!("a button {button:?} after {after:?}"))
            .rect;
        window.press_at(at.center());
        window
            .find_all(Role::Dialog)
            .first()
            .unwrap_or_else(|| panic!("a sheet opened by {button:?}"))
            .rect
    }

    /// "<the header's list of alarms | an explanation | a history chart's
    /// choice of lines> is covered by nothing on the page": over a hundred
    /// points of each sheet asked, and at none of them is anything but the
    /// sheet on top. The explanation is the one beside the chart of
    /// temperatures, named by its topic, the chart's title.
    #[test]
    fn a_sheet_over_the_page_is_covered_by_nothing() {
        for (after, button) in [
            ("HardwareCockpit", "Meldungen anzeigen"),
            ("TEMPERATURVERLAUF (°C)", "Erklärung: Temperaturverlauf"),
            ("TEMPERATURVERLAUF (°C)", "Linien wählen"),
        ] {
            let mut window = overview();
            let rect = opened(&mut window, after, button);
            let (sampled, covered) = window.cover_of(rect);
            assert!(sampled > 100, "{button}: {sampled} points in {rect:?}");
            assert_eq!(covered, [], "{button}");
        }
    }

    /// "the probe does see a popover that lost its layer": the counter-check,
    /// in the shape egui allows - the same probe over a box reaching past
    /// the open list finds the page there, so its silence above says
    /// something.
    #[test]
    fn the_probe_does_see_the_page_beside_a_sheet() {
        let mut window = overview();
        let rect = opened(&mut window, "HardwareCockpit", "Meldungen anzeigen");
        let wider = rect
            .expand2(egui::vec2(0.0, 80.0))
            .translate(egui::vec2(0.0, 80.0));
        let (_, covered) = window.cover_of(wider);
        assert!(!covered.is_empty(), "{rect:?}");
        assert!(covered.iter().all(|at| !rect.contains(*at)), "{covered:?}");
    }
}
