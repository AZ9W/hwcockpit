// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The side bar, with the button that folds it at its foot.
//!
//! The entries are the pages' glyphs and names (`route.rs`) in their
//! groups, and the reading beside an entry is worked out from the model. An
//! entry opens its page; the page on screen is marked.
//!
//! The entries take the height the button at the foot leaves, and scroll in
//! themselves where that is not enough - to
//! an entry the keyboard reaches out of sight as well (`scroll.rs`); the
//! button stays where it is.
//!
//! Folded to its glyphs where it was folded by hand or the window is narrower
//! than 1180 px, and the button at its foot only where the width leaves a
//! choice (ADR-0098). Folded, an entry shows its name in a tip at its right.
//! The curve editor's entry carries a dot on its glyph while its draft holds
//! changes not applied, and its tip says so.

use egui::{CornerRadius, CursorIcon, Key, Rect, Sense, Ui, pos2, vec2};

use super::access::Told;
use super::focus::{Landing, Ring, activated};
use super::icons::{self, Icon};
use super::route::Page;
use super::scroll::{self, Axis, Scroller};
use super::state::State;
use super::text::{Face, Text, line_height};
use super::{radius, snapped};
use crate::components::tip::Side;
use crate::look::{self, Palette, size};
use crate::model::Model;
use crate::words::Words;

/// The window's width under which the bar is folded whatever was chosen.
const LABELS_LEAST: f32 = 1180.0;

/// The bar's right gutter while it is open: as wide as the strip a
/// scroll bar stands in (`scroll::ROOM`), so that the entries are laid
/// out to one width whether the list scrolls or not and the fold button
/// at the foot ends where they end. Settled on 2026-11-23, after the
/// button had stood 2 px past them wherever the list scrolled. The left
/// side keeps the bar's own 8 px - nothing runs there.
const LANE: f32 = scroll::ROOM;

/// The row of the button at the bar's foot, under the entries: 4 px over
/// the button, 27 px of button, and under it as much as the button
/// stands from the side, which is the lane.
const FOOT: f32 = look::SPACE[1] + size::GLYPH + 2.0 * look::SPACE[2] + LANE;

/// The bar's width with its labels and folded.
const WIDTH_OPEN: f32 = 216.0;
const WIDTH_FOLDED: f32 = 56.0;

/// Whether a window this wide is too narrow for the labels: the bar is
/// folded then, and there is no choice to make.
pub(super) fn narrow(width: f32) -> bool {
    width < LABELS_LEAST
}

/// The bar's width, folded or not.
pub(super) fn width(folded: bool) -> f32 {
    if folded { WIDTH_FOLDED } else { WIDTH_OPEN }
}

/// Ctrl+B, wherever the focus is: folds the bar or opens it again, where the
/// width leaves the choice (ADR-0102). Ctrl with the letter and nothing
/// else, not on repeat:
/// Ctrl+Shift+B and Ctrl+Alt+B are other programs' keys, and a finger held
/// down folds once. Left in the input where the width leaves no choice.
pub(super) fn shortcut(ui: &Ui, state: &mut State, choosable: bool) {
    if choosable && super::keys::chord(ui, Key::B) {
        state.toggle_fold();
    }
}

/// One entry: the page, its glyph and name, and the reading beside it.
struct Entry {
    page: Page,
    icon: Icon,
    name: String,
    badge: Option<String>,
    /// Its page holds changes not applied: the curve editor's draft.
    unsaved: bool,
}

impl Entry {
    fn new(page: Page, words: &dyn Words, graphics: usize, badge: Option<String>) -> Self {
        let (icon, name) = page.mark(words, graphics);
        Self {
            page,
            icon,
            name,
            badge,
            unsaved: false,
        }
    }
}

/// The groups of the bar, under their labels, with what the model says.
fn groups(model: &Model, words: &dyn Words) -> Vec<(&'static str, Vec<Entry>)> {
    let graphics = model
        .info
        .as_ref()
        .map_or(&[][..], |info| info.graphics.as_slice());
    let count = graphics.len();
    let entry = |page: Page, badge: Option<String>| Entry::new(page, words, count, badge);
    let mut hardware = vec![entry(Page::Processor, processor_badge(model, words))];
    for (index, adapter) in graphics.iter().enumerate() {
        hardware.push(entry(
            Page::Graphics(index),
            graphics_badge(model, words, adapter),
        ));
    }
    if place(model, MEMORY_LOAD).is_some() {
        hardware.push(entry(
            Page::Memory,
            load_badge(words, reading(model, MEMORY_LOAD)),
        ));
    }
    if any_sensor(model, "storage/") {
        hardware.push(entry(
            Page::Drives,
            temperature_badge(words, warmest_drive(model)),
        ));
    }
    if any_sensor(model, "network/") {
        hardware.push(entry(
            Page::Network,
            throughput_badge(words, throughput(model)),
        ));
    }
    // The wireless card's own page (ADR-0278), where there is a wireless
    // card: the service reads a signal for one and for nothing else
    // (ADR-0157), so that sensor is the test. The badge is the signal.
    if let Some(id) = wireless_sensor(model) {
        hardware.push(entry(Page::Wireless, wireless_badge(model, words, &id)));
    }
    if let Some(battery) = model.info.as_ref().and_then(|info| info.batteries.first()) {
        let level = format!("{}/level/charge", battery.prefix);
        hardware.push(entry(
            Page::Battery,
            load_badge(words, reading(model, &level)),
        ));
    }
    vec![
        (
            words.nav_monitor(),
            vec![
                entry(Page::Overview, None),
                entry(Page::Sensors, None),
                entry(Page::Events, None),
            ],
        ),
        (words.nav_hardware(), hardware),
        (
            words.nav_rules(),
            vec![entry(Page::Curves, None), entry(Page::Control, None)],
        ),
        (
            words.nav_system(),
            vec![
                entry(Page::Service, None),
                entry(Page::Logs, None),
                entry(Page::Settings, None),
                entry(Page::Info, None),
            ],
        ),
    ]
}

/// The memory's load.
const MEMORY_LOAD: &str = "memory/0/load/used";

/// Where a sensor stands in the layout.
fn place(model: &Model, id: &str) -> Option<usize> {
    model.sensors.iter().position(|sensor| sensor.id == id)
}

/// A sensor's reading in the current frame.
fn reading(model: &Model, id: &str) -> Option<f64> {
    place(model, id).and_then(|at| model.now.get(at).copied().flatten())
}

/// Whether any sensor's identifier begins so.
fn any_sensor(model: &Model, road: &str) -> bool {
    model
        .sensors
        .iter()
        .any(|sensor| sensor.id.starts_with(road))
}

/// Whether this machine has a wireless card the service reads from,
/// which is what decides that the page is offered (ADR-0278): it reads
/// `network/<n>/signal` for a connected wireless interface and for
/// nothing else (ADR-0157).
fn wireless_sensor(model: &Model) -> Option<String> {
    model
        .sensors
        .iter()
        .map(|sensor| sensor.id.as_str())
        .find(|id| id.starts_with("network/") && id.ends_with("/signal"))
        .map(ToOwned::to_owned)
}

/// The signal itself, for the entry's badge - empty where the interface
/// is there but not connected, which is a badge of nothing and not a
/// missing entry.
fn wireless_badge(model: &Model, words: &dyn Words, id: &str) -> Option<String> {
    reading(model, id).map(|value| {
        format!(
            "{} {}",
            words.reading(Some(value), "signal"),
            words.unit("signal", Some(value))
        )
    })
}

/// The processor's temperature, or why there is none (ADR-0104).
fn processor_badge(model: &Model, words: &dyn Words) -> Option<String> {
    match model.info.as_ref().and_then(|info| info.processor.as_ref()) {
        None if model.connected => Some(words.nav_unreadable().to_owned()),
        None => None,
        Some(processor) => temperature_badge(words, reading(model, &processor.sensor)),
    }
}

/// The one reading a graphics unit is built round: its temperature where
/// it is a card and has one, else its load, else its temperature.
fn graphics_badge(
    model: &Model,
    words: &dyn Words,
    adapter: &hwcockpit_ipc::GraphicsInfo,
) -> Option<String> {
    let sensors = &adapter.sensors;
    let temperature = |id: &Option<String>| {
        id.as_deref()
            .and_then(|id| temperature_badge(words, reading(model, id)))
    };
    if !adapter.integrated && sensors.temperature.is_some() {
        return temperature(&sensors.temperature);
    }
    match &sensors.total {
        Some(total) => load_badge(words, reading(model, total)),
        None => temperature(&sensors.temperature),
    }
}

/// The warmest drive.
fn warmest_drive(model: &Model) -> Option<f64> {
    model
        .sensors
        .iter()
        .zip(&model.now)
        .filter(|(sensor, _)| {
            sensor.id.starts_with("storage/") && sensor.id.ends_with("/temp/composite")
        })
        .filter_map(|(_, value)| value.filter(|value| value.is_finite()))
        .reduce(f64::max)
}

/// What goes over every interface together.
fn throughput(model: &Model) -> Option<f64> {
    model
        .sensors
        .iter()
        .zip(&model.now)
        .filter(|(sensor, _)| {
            sensor.id.starts_with("network/")
                && (sensor.id.ends_with("/throughput/in") || sensor.id.ends_with("/throughput/out"))
        })
        .filter_map(|(_, value)| value.filter(|value| value.is_finite()))
        .reduce(|sum, value| sum + value)
}

/// Whole degrees in the unit chosen;
/// no badge rather than a dash where there is no reading.
fn temperature_badge(words: &dyn Words, celsius: Option<f64>) -> Option<String> {
    celsius
        .filter(|value| value.is_finite())
        .map(|value| words.nav_temperature(value))
}

/// Whole per cent.
fn load_badge(words: &dyn Words, percent: Option<f64>) -> Option<String> {
    percent
        .filter(|value| value.is_finite())
        .map(|value| words.nav_load(value))
}

/// A rate with the unit it is read in: `reading` and
/// `unit` of the kind `throughput`.
fn throughput_badge(words: &dyn Words, bytes: Option<f64>) -> Option<String> {
    let bytes = bytes.filter(|value| value.is_finite())?;
    let said = format!(
        "{} {}",
        words.reading(Some(bytes), "throughput"),
        words.unit("throughput", Some(bytes))
    );
    Some(said.trim().to_owned())
}

/// Draws the side bar into its rectangle: open with its labels, or folded
/// to its glyphs, with the button at its foot where `choosable`.
#[expect(
    clippy::too_many_lines,
    reason = "the groups and their entries in the document's order, each group a list"
)]
pub(super) fn show(
    ui: &Ui,
    rect: Rect,
    model: &Model,
    palette: &Palette,
    state: &mut State,
    folded: bool,
    choosable: bool,
) {
    let outer = ui;
    let painter = ui.painter().clone();
    painter.rect_filled(snapped(ui, rect), CornerRadius::ZERO, palette.bg_panel);
    let border = Rect::from_min_max(pos2(rect.max.x - 1.0, rect.min.y), rect.max);
    painter.rect_filled(snapped(ui, border), CornerRadius::ZERO, palette.line);

    // The groups: 12 px above and under, 8 px at the left, inside the
    // border, folded as well as open; all the height the button at the
    // foot leaves, and scrolled in itself where that is not enough.
    //
    // At the right, open, the gutter is the scroll bar's own lane: the
    // entries are laid out to one width whether the list scrolls or
    // not, and the fold button ends where they end. Folded, the padding
    // stays even - the glyphs are centred in the column, with no edge
    // to line up with - and the lane takes its 2 px from them while the
    // list scrolls, as every other scrolling box in the window.
    let left = rect.min.x + look::SPACE[3];
    let gutter = if folded { look::SPACE[3] } else { LANE };
    let width = rect.width() - 1.0 - look::SPACE[3] - gutter;
    let label_line = line_height(size::SMALL);
    let item_line = line_height(size::BODY);
    // Open, an entry is as tall as its words' line; folded, the words are
    // left to a screen reader alone and the glyph is left
    // to be as tall as an entry is: 27 px against 32.3, measured in the mock
    // on 2026-10-30.
    let item_height = if folded {
        size::GLYPH + 2.0 * look::SPACE[2]
    } else {
        item_line + 2.0 * look::SPACE[2]
    };
    let mut opened = None;
    let speech = state.speech;
    // The curve editor's draft, where it differs from what is stored
    // (`curves.dirty`).
    let unsaved = state.curve_editor.curves.dirty();
    let groups = groups(model, &*speech);
    let content = groups_height(&groups, folded, label_line, item_height);
    let view = Rect::from_min_max(
        rect.min,
        pos2(
            rect.max.x - 1.0,
            rect.max.y - if choosable { FOOT } else { 0.0 },
        ),
    );
    // The bar stands at the right inside the border. Where the gutter
    // is narrower than the lane - folded - the entries give it the rest
    // while the list scrolls, known from the groups' height before they
    // are drawn; open, the gutter is the lane and this takes nothing.
    let width = width - scroll::reserved(content, view.height(), gutter);
    let inside = scroll::inside(ui, ui.scope_id().with("groups"), view);
    let base = ui.scope_id();
    let scroller = Scroller::kept(
        &inside,
        ui.scope_id().with("entries"),
        view,
        content,
        Axis::Down,
        &mut state.focus,
    );
    let ui = &inside;
    let painter = ui.painter().clone();
    let mut y = rect.min.y + look::SPACE[5] - scroller.offset();
    for (index, (label, mut entries)) in groups.into_iter().enumerate() {
        for entry in &mut entries {
            entry.unsaved = entry.page == Page::Curves && unsaved;
        }
        if index > 0 {
            y += look::SPACE[4];
        }
        // The group's list, named by its label in the catalogue's words -
        // the capitals are the drawing's - and holding
        // its entries; the label drawn in it is not read a second time.
        let tall = groups_height(&[("", Vec::new())], folded, label_line, item_height)
            - 2.0 * look::SPACE[5]
            + entries
                .iter()
                .enumerate()
                .map(|(place, _)| {
                    item_height
                        + if !folded || place > 0 {
                            look::SPACE[0]
                        } else {
                            0.0
                        }
                })
                .sum::<f32>();
        Told::new(egui::Role::List).named(label).container().at(
            ui,
            base.with(("group", index)),
            Rect::from_min_size(pos2(left, y), vec2(width, tall)),
        );
        // The label: small capitals in all but name, letters 0.08 em apart;
        // not drawn folded, and the gap after it goes with it.
        if !folded {
            let label = Text::new(
                &painter,
                &label.to_uppercase(),
                Face::Body,
                size::SMALL,
                0.08 * size::SMALL,
                palette.ink_faint,
            );
            label.paint_in_line(
                &painter,
                pos2(left + look::SPACE[5], y + look::SPACE[1]),
                label_line,
            );
            y += label_line + 2.0 * look::SPACE[1];
        }
        for (place, entry) in entries.iter().enumerate() {
            if !folded || place > 0 {
                y += look::SPACE[0];
            }
            let item = Rect::from_min_size(pos2(left, y), vec2(width, item_height));
            if item_row(ui, base, item, entry, palette, item_line, folded, state) {
                opened = Some(entry.page);
            }
            y += item_height;
        }
    }
    let _ = scroller.end(ui, palette, &mut state.focus);
    let ui = outer;

    if choosable {
        fold(ui, rect, palette, state, folded);
    }

    // The page opened, with the focus on it.
    if let Some(page) = opened
        && state.go(page)
    {
        state.focus.land(ui, Landing::Title);
        ui.ctx().request_repaint();
    }
}

/// How tall the entries stand with their groups' labels and gaps, and
/// the groups' padding over and under them.
fn groups_height(
    groups: &[(&'static str, Vec<Entry>)],
    folded: bool,
    label_line: f32,
    item_height: f32,
) -> f32 {
    let mut y = look::SPACE[5];
    for (index, (_, entries)) in groups.iter().enumerate() {
        if index > 0 {
            y += look::SPACE[4];
        }
        if !folded {
            y += label_line + 2.0 * look::SPACE[1];
        }
        for place in 0..entries.len() {
            if !folded || place > 0 {
                y += look::SPACE[0];
            }
            y += item_height;
        }
    }
    y + look::SPACE[5]
}

/// One entry, a link: a stop for Tab, opened by a press or by
/// Enter. Says whether it was.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the entry, where it stands and the bar's own state"
)]
fn item_row(
    ui: &Ui,
    base: egui::Id,
    item: Rect,
    entry: &Entry,
    palette: &Palette,
    line: f32,
    folded: bool,
    state: &mut State,
) -> bool {
    let painter = ui.painter();
    // An item of its group's list, round the link.
    crate::shell::access::item(
        ui,
        base.with(("entry item", format!("{:?}", entry.page))),
        item,
    );
    let response = ui
        .interact(
            item,
            base.with(("entry", format!("{:?}", entry.page))),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand);
    state
        .focus
        .stop(ui, &response, Ring::around(item, look::RADIUS));
    let current = entry.page == state.route.page();
    // A link named by its label and ", ungespeicherte Änderungen" where its
    // page holds some, the current one told as the current page; the glyph
    // and the dot are hidden. Its badge - a reading that changes with every
    // frame of the service - is its description, so that the name of a link
    // the keyboard stands on stays what it is.
    let mut name = entry.name.clone();
    if entry.unsaved {
        name.push_str(", ");
        name.push_str(state.speech.unsaved_changes());
    }
    Told::link(&name)
        .described(entry.badge.as_deref().unwrap_or_default())
        .current_page(current)
        .on(ui, &response);
    let ink = palette.link(if current || response.hovered() {
        palette.ink
    } else {
        palette.ink_dim
    });
    let field = snapped(ui, item);
    if current && palette.forced.is_some() {
        // In a contrast theme the tint and the bar are `Canvas` on `Canvas`,
        // and the mark of the chosen one says it instead.
        crate::shell::focus::chosen(painter, field, look::RADIUS, palette);
    } else if current {
        // Tinted, and a bar at its left edge for whoever cannot tell the
        // tint from the panel.
        painter.rect_filled(
            field,
            radius(look::RADIUS),
            look::mix_oklab(palette.accent, 0.18, palette.bg_panel),
        );
        let bar = Rect::from_min_max(
            pos2(item.min.x, item.min.y + 8.0),
            pos2(item.min.x + 2.0, item.max.y - 8.0),
        );
        painter.rect_filled(snapped(ui, bar), CornerRadius::same(2), palette.accent);
    } else if response.hovered() {
        painter.rect_filled(field, radius(look::RADIUS), palette.bg_row_hot);
    }

    let glyph = size::GLYPH;
    let inner_top = item.min.y + look::SPACE[2];
    // Folded, the name in a tip at its right, for the pointer and a sighted
    // keyboard; open, nothing to say. With the unsaved changes where there are
    // some, since the dot on the glyph is all a pointer sees of them.
    let tip = if entry.unsaved {
        format!("{}, {}", entry.name, state.speech.unsaved_changes())
    } else {
        entry.name.clone()
    };
    let keyboard = state.focus.visible(true);
    state.tips.show(
        ui,
        &response,
        folded.then_some(tip.as_str()),
        Side::Right,
        palette,
        keyboard,
    );
    if folded {
        // The glyph alone, in the middle of the entry, no padding at the
        // sides.
        let at = Rect::from_min_size(
            pos2(item.center().x - glyph / 2.0, inner_top),
            vec2(glyph, glyph),
        );
        icons::paint(ui, entry.icon, at, ink);
        if entry.unsaved {
            unsaved_dot(ui, at, palette);
        }
        return activated(ui, &response, true);
    }

    // Inside its padding, 6 px and 12 px, the parts centred.
    let mut x = item.min.x + look::SPACE[5];
    let at = Rect::from_min_size(
        pos2(x, inner_top + (line - glyph) / 2.0),
        vec2(glyph, glyph),
    );
    icons::paint(ui, entry.icon, at, ink);
    if entry.unsaved {
        unsaved_dot(ui, at, palette);
    }
    x += glyph + look::SPACE[4];
    Text::new(painter, &entry.name, Face::Body, size::BODY, 0.0, ink).paint_in_line(
        painter,
        pos2(x, inner_top),
        line,
    );
    if let Some(badge) = &entry.badge {
        let colour = palette.link(if current {
            palette.ink_dim
        } else {
            palette.ink_faint
        });
        let badge = Text::new(painter, badge, Face::Mono, size::SMALL, 0.0, colour);
        let badge_line = line_height(size::SMALL);
        badge.paint_in_line(
            painter,
            pos2(
                item.max.x - look::SPACE[5] - badge.width(),
                inner_top + (line - badge_line) / 2.0,
            ),
            badge_line,
        );
    }
    activated(ui, &response, true)
}

/// The dot of unsaved changes at the glyph's upper corner: a border of 3 px
/// round nothing in `warn`, its box 2 px over the glyph's top and 3 px past its
/// right, so its middle on the glyph's right edge a pixel under its top, lifted
/// off the glyph by a ring of 1.5 px in `bg_panel`. On the glyph in the bar, so
/// that it stays where the bar is folded to its glyphs.
fn unsaved_dot(ui: &Ui, glyph: Rect, palette: &Palette) {
    let middle = pos2(glyph.max.x, glyph.min.y + 1.0);
    ui.painter()
        .circle_filled(middle, 3.0 + 1.5, palette.bg_panel);
    ui.painter().circle_filled(middle, 3.0, palette.warn);
}

/// The button that folds the bar and opens it again, at its foot: where
/// the entries' fields end while the bar is open - the lane's width from
/// the border, which is what they are laid out to -, in the middle of
/// its column while it is folded, and its two chevrons pointing the way
/// a press goes.
fn fold(ui: &Ui, rect: Rect, palette: &Palette, state: &mut State, folded: bool) {
    let glyph = size::GLYPH;
    let side = glyph + 2.0 * look::SPACE[2];
    let left = if folded {
        rect.min.x + ((rect.width() - 1.0) - side) / 2.0
    } else {
        rect.max.x - 1.0 - LANE - side
    };
    let button = Rect::from_min_size(pos2(left, rect.max.y - LANE - side), vec2(side, side));
    let response = ui
        .interact(button, ui.scope_id().with("fold"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    state
        .focus
        .stop(ui, &response, Ring::around(button, look::RADIUS));
    // Named for what a press does, with its key; deliberately
    // without saying whether the bar is open.
    let words = &*state.speech;
    let name = words.with_key(
        if folded {
            words.sidebar_unfold()
        } else {
            words.sidebar_fold()
        },
        words.sidebar_fold_key(),
    );
    Told::button(&name).on(ui, &response);
    // The same name for the pointer, off the glyph (`<Icon title>`): written
    // once and read twice, the key at both (ADR-0102).
    state
        .tips
        .show_title(ui, &response, Some(name.as_str()), palette);
    let ink = if response.hovered() {
        ui.painter().rect_filled(
            snapped(ui, button),
            radius(look::RADIUS),
            palette.bg_row_hot,
        );
        palette.ink
    } else {
        palette.ink_faint
    };
    icons::paint(
        ui,
        fold_glyph(folded),
        Rect::from_center_size(button.center(), vec2(glyph, glyph)),
        ink,
    );
    if activated(ui, &response, false) {
        state.toggle_fold();
        ui.ctx().request_repaint();
    }
}

/// The button's glyph, pointing the way a press goes: two chevrons to the
/// left while a press folds the bar, to the right while it opens it
/// (ADR-0127).
fn fold_glyph(folded: bool) -> Icon {
    if folded { Icon::Unfold } else { Icon::Fold }
}

#[cfg(test)]
mod tests {
    use egui::Modifiers;

    use super::*;
    use crate::words::Speech;

    /// "Is that press and no other": a plain "b"
    /// is typing, Ctrl+Shift+B and Ctrl+Alt+B are other programs' keys, a
    /// repeat is a finger held down, Ctrl+K is the palette's - none folds;
    /// Ctrl+B does, and the capital Caps Lock sends is the same key.
    #[test]
    fn ctrl_b_folds_and_no_other_press_does() {
        let ctx = egui::Context::default();
        // Ctrl as egui's Windows integration reports it.
        let ctrl = Modifiers {
            ctrl: true,
            command: true,
            ..Modifiers::NONE
        };
        let mut state = State::from_preferences(&crate::preferences::Preferences::default());
        let press = |key: Key, modifiers: Modifiers, repeat: bool| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat,
            modifiers,
        };
        let frame = |events: Vec<egui::Event>, state: &mut State| {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| shortcut(ui, state, true));
            output.textures_delta.clear();
        };
        // Each press let go of before the next: egui takes a second press of
        // a key still down for its repeat.
        let let_go = |key: Key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let before = state.folded;
        for (key, modifiers, repeat) in [
            (Key::B, Modifiers::NONE, false),
            (Key::B, ctrl.plus(Modifiers::SHIFT), false),
            (Key::B, ctrl.plus(Modifiers::ALT), false),
            (Key::K, ctrl, false),
        ] {
            frame(vec![press(key, modifiers, repeat), let_go(key)], &mut state);
            assert_eq!(state.folded, before, "{key:?} {modifiers:?} {repeat}");
        }
        frame(vec![press(Key::B, ctrl, false), let_go(Key::B)], &mut state);
        assert_eq!(state.folded, !before);
        // Held down, the key comes again as its repeat - egui marks a press
        // of a key still down as one - and folds once.
        frame(
            vec![
                press(Key::B, ctrl, false),
                press(Key::B, ctrl, false),
                press(Key::B, ctrl, false),
                let_go(Key::B),
            ],
            &mut state,
        );
        assert_eq!(state.folded, before);
        // Where the width leaves no choice, nothing is folded.
        let input = egui::RawInput {
            events: vec![press(Key::B, ctrl, false), let_go(Key::B)],
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| shortcut(ui, &mut state, false));
        output.textures_delta.clear();
        assert_eq!(state.folded, before);
    }

    #[test]
    fn badges_are_written_as_the_window_writes_them() {
        let words = Speech::default();
        let words = &*words;
        assert_eq!(
            temperature_badge(words, Some(44.4)).as_deref(),
            Some("44 °C")
        );
        assert_eq!(load_badge(words, Some(54.3)).as_deref(), Some("54 %"));
        assert_eq!(
            throughput_badge(words, Some(14.2 * 1024.0)).as_deref(),
            Some("14 KiB/s")
        );
        assert_eq!(
            throughput_badge(words, Some(2.44 * 1024.0 * 1024.0)).as_deref(),
            Some("2,4 MiB/s")
        );
        assert_eq!(temperature_badge(words, None), None);
    }

    // What the side bar is built on. Four of its cases
    // are the rule of ADR-0026 in four places - nothing measured is never a
    // nought.

    /// A model of these sensors, in this order, reading these values.
    fn layout_of(ids: &[&str], now: &[Option<f64>]) -> Model {
        Model {
            sensors: ids
                .iter()
                .map(|id| {
                    serde_json::from_value(
                        serde_json::json!({ "id": id, "kind": "temperature", "name": id }),
                    )
                    .expect("a sensor")
                })
                .collect(),
            now: now.to_vec(),
            ..Model::default()
        }
    }

    /// What the service says of itself, with these parts.
    fn info(extra: &serde_json::Value) -> hwcockpit_ipc::SystemInfo {
        let mut base = serde_json::json!({
            "service": "0.1.0",
            "protocol": 1,
            "driver": { "usable": true },
            "chips": [],
            "warnings": [],
        });
        if let (Some(base), Some(extra)) = (base.as_object_mut(), extra.as_object()) {
            base.extend(extra.clone());
        }
        serde_json::from_value(base).expect("a description")
    }

    fn processor(sensor: &str) -> serde_json::Value {
        serde_json::json!({
            "vendor": "intel", "brand": "Core", "family": 6, "model": 1,
            "sensor": sensor, "reading": "package",
            "module": { "name": "IntelMSR", "release": "PawnIO.Modules 0.2.3" },
        })
    }

    /// A graphics unit with these sensors.
    fn adapter(integrated: bool, sensors: &serde_json::Value) -> serde_json::Value {
        let mut sensors = sensors.clone();
        if let Some(sensors) = sensors.as_object_mut() {
            sensors
                .entry("engines")
                .or_insert_with(|| serde_json::json!([]));
        }
        serde_json::json!({
            "vendor": "intel", "name": "Graphics", "integrated": integrated,
            "prefix": "gpu/intel/0", "sensors": sensors,
        })
    }

    /// The entries under "Hardware", with their badges.
    fn hardware(model: &Model) -> Vec<(Page, Option<String>)> {
        let words = Speech::default();
        groups(model, &*words)
            .into_iter()
            .nth(1)
            .map(|(_, entries)| {
                entries
                    .into_iter()
                    .map(|entry| (entry.page, entry.badge))
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn the_processor_s_entry_reads_the_temperature_the_service_named() {
        let words = Speech::default();
        let mut model = layout_of(
            &["cpu/0/temp/package", "cpu/0/power/package"],
            &[Some(44.4), Some(30.0)],
        );
        model.info = Some(info(
            &serde_json::json!({ "processor": processor("cpu/0/temp/package") }),
        ));
        assert_eq!(place(&model, "cpu/0/temp/package"), Some(0));
        assert_eq!(processor_badge(&model, &*words).as_deref(), Some("44 °C"));
        // A named sensor the layout has not: no reading, and no dash.
        model.info = Some(info(
            &serde_json::json!({ "processor": processor("cpu/9/temp/package") }),
        ));
        assert_eq!(place(&model, "cpu/9/temp/package"), None);
        assert_eq!(processor_badge(&model, &*words), None);
    }

    #[test]
    fn the_processor_s_entry_says_why_where_the_service_reports_no_processor() {
        // The reading's place is none; the side bar says the
        // temperature cannot be read while there is a session (ADR-0104),
        // and nothing without one.
        let words = Speech::default();
        let mut model = layout_of(&["cpu/0/temp/package"], &[Some(44.0)]);
        model.info = Some(info(&serde_json::json!({})));
        assert_eq!(processor_badge(&model, &*words), None);
        model.connected = true;
        assert_eq!(
            processor_badge(&model, &*words).as_deref(),
            Some(words.nav_unreadable())
        );
    }

    #[test]
    fn a_graphics_unit_s_entry_reads_what_it_is_built_round() {
        let words = Speech::default();
        let mut model = layout_of(
            &[
                "gpu/intel/0/load/total",
                "gpu/nvidia/0/temp/core",
                "gpu/nvidia/0/load/total",
            ],
            &[Some(10.0), Some(61.0), Some(33.0)],
        );
        let both = serde_json::json!({
            "total": "gpu/nvidia/0/load/total",
            "temperature": "gpu/nvidia/0/temp/core",
        });
        // The graphics in a processor reporting both: the load.
        let integrated: hwcockpit_ipc::GraphicsInfo =
            serde_json::from_value(adapter(true, &both)).expect("an adapter");
        assert_eq!(
            graphics_badge(&model, &*words, &integrated).as_deref(),
            Some("33 %")
        );
        assert_eq!(
            crate::pages::overview::graphics::graphics_headline_of(&integrated),
            (Some("gpu/nvidia/0/load/total"), "load")
        );
        // An adapter that reports neither keeps its place, without a badge;
        // one that has a load beside it reads it.
        model.info = Some(info(&serde_json::json!({ "graphics": [
            adapter(true, &serde_json::json!({})),
            adapter(true, &serde_json::json!({ "total": "gpu/intel/0/load/total" })),
        ] })));
        let entries = hardware(&model);
        assert!(entries.contains(&(Page::Graphics(0), None)), "{entries:?}");
        assert!(
            entries.contains(&(Page::Graphics(1), Some("10 %".to_owned()))),
            "{entries:?}"
        );
        // None where the service reads no adapter.
        model.info = Some(info(&serde_json::json!({ "graphics": [] })));
        assert!(
            !hardware(&model)
                .iter()
                .any(|(page, _)| matches!(page, Page::Graphics(_)))
        );
    }

    #[test]
    fn the_memory_s_entry_stands_where_the_layout_reports_its_load() {
        let has = |model: &Model| {
            hardware(model)
                .iter()
                .any(|(page, _)| *page == Page::Memory)
        };
        assert!(has(&layout_of(&[MEMORY_LOAD], &[Some(54.3)])));
        assert!(!has(&layout_of(&["a/temp/0"], &[Some(54.3)])));
        assert!(!has(&Model::default()));
    }

    #[test]
    fn the_drives_and_the_network_are_asked_of_the_layout_by_the_road_their_identifiers_take() {
        let pages = |model: &Model| -> Vec<Page> {
            hardware(model).into_iter().map(|(page, _)| page).collect()
        };
        let both = pages(&layout_of(
            &["storage/0/temp/composite", "network/0/throughput/in"],
            &[None, None],
        ));
        assert!(both.contains(&Page::Drives) && both.contains(&Page::Network));
        for model in [
            layout_of(&["cpu/0/temp/package"], &[Some(50.0)]),
            Model::default(),
        ] {
            let neither = pages(&model);
            assert!(!neither.contains(&Page::Drives) && !neither.contains(&Page::Network));
        }
    }

    /// Two drives' composites, the first one's life and the processor.
    fn drives(now: &[Option<f64>]) -> Model {
        layout_of(
            &[
                "storage/0/temp/composite",
                "storage/1/temp/composite",
                "storage/0/load/life",
                "cpu/0/temp/package",
            ],
            now,
        )
    }

    #[test]
    fn the_warmest_drive_is_the_worst_of_their_composites_and_nothing_else() {
        // One entry stands for every drive.
        assert_eq!(
            warmest_drive(&drives(&[Some(40.0), Some(55.0), Some(99.0), Some(90.0)])),
            Some(55.0)
        );
        // The life of a drive and the processor never become its warmest.
        assert_eq!(
            warmest_drive(&drives(&[Some(40.0), Some(41.0), Some(99.0), Some(90.0)])),
            Some(41.0)
        );
        // A drive that said nothing is passed over.
        assert_eq!(
            warmest_drive(&drives(&[None, Some(38.0), Some(99.0), Some(90.0)])),
            Some(38.0)
        );
    }

    #[test]
    fn the_warmest_drive_is_nothing_where_no_drive_reads_not_a_nought() {
        // A nought would say the drives are at freezing point (ADR-0026).
        assert_eq!(
            warmest_drive(&drives(&[None, None, Some(99.0), Some(90.0)])),
            None
        );
        // Before the first frame.
        assert_eq!(warmest_drive(&drives(&[])), None);
        // A reading that arrived as NaN is no reading.
        assert_eq!(
            warmest_drive(&drives(&[
                Some(f64::NAN),
                Some(38.0),
                Some(99.0),
                Some(90.0)
            ])),
            Some(38.0)
        );
        assert_eq!(
            warmest_drive(&drives(&[Some(f64::NAN), None, Some(99.0), Some(90.0)])),
            None
        );
        // A machine with no drives.
        assert_eq!(
            warmest_drive(&layout_of(&["cpu/0/temp/package"], &[Some(90.0)])),
            None
        );
    }

    /// Two interfaces' throughput, the first one's data and the processor.
    fn lines(now: &[Option<f64>]) -> Model {
        layout_of(
            &[
                "network/0/throughput/in",
                "network/0/throughput/out",
                "network/1/throughput/in",
                "network/0/data/in",
                "cpu/0/temp/package",
            ],
            now,
        )
    }

    #[test]
    fn the_whole_network_adds_both_directions_of_every_line_and_nothing_else() {
        assert_eq!(
            throughput(&lines(&[
                Some(100.0),
                Some(200.0),
                Some(50.0),
                Some(9999.0),
                Some(60.0)
            ])),
            Some(350.0)
        );
        // `data/in` is bytes since the start, not a rate.
        assert_eq!(
            throughput(&lines(&[
                Some(1.0),
                Some(1.0),
                Some(1.0),
                Some(10_000_000.0),
                Some(60.0)
            ])),
            Some(3.0)
        );
        // What read is added and what did not is passed over.
        assert_eq!(
            throughput(&lines(&[
                Some(100.0),
                None,
                Some(50.0),
                Some(1.0),
                Some(60.0)
            ])),
            Some(150.0)
        );
    }

    #[test]
    fn the_whole_network_is_nothing_where_not_one_line_reads_and_a_nought_only_where_one_did() {
        // A nought would claim a quiet machine where nobody has measured yet
        // (ADR-0026).
        assert_eq!(
            throughput(&lines(&[None, None, None, Some(1.0), Some(60.0)])),
            None
        );
        assert_eq!(throughput(&lines(&[])), None);
        // Which is a true statement about a line nothing is going over.
        assert_eq!(
            throughput(&lines(&[Some(0.0), None, None, Some(1.0), Some(60.0)])),
            Some(0.0)
        );
    }

    /// "Akku" stands under "Hardware" only where the service reads a
    /// battery, with its charge level beside it (whether `batteries` has
    /// any), and "Netzwerk" where the layout has an
    /// interface's sensors.
    #[cfg(feature = "mock")]
    #[test]
    fn the_battery_s_entry_stands_only_where_there_is_a_battery() {
        use crate::mock::address::{Address, BatteryWord};
        let words = Speech::default();
        let hardware = |battery| -> Vec<(Page, bool)> {
            let model = crate::mock::model_at(
                "2026-10-12T07:06:00Z",
                5,
                100,
                Address {
                    battery,
                    ..Address::PLAIN
                },
                &*words,
            )
            .unwrap_or_default();
            groups(&model, &*words)
                .into_iter()
                .nth(1)
                .map(|(_, entries)| {
                    entries
                        .into_iter()
                        .map(|entry| (entry.page, entry.badge.is_some()))
                        .collect()
                })
                .unwrap_or_default()
        };
        let desktop = hardware(BatteryWord::None);
        assert!(desktop.contains(&(Page::Network, true)));
        assert!(desktop.iter().all(|(page, _)| *page != Page::Battery));
        for battery in [
            BatteryWord::Notebook,
            BatteryWord::Discharging,
            BatteryWord::Relative,
        ] {
            assert_eq!(hardware(battery).last(), Some(&(Page::Battery, true)));
        }
    }
    // The processor in the side bar (ADR-0104).

    /// A model of a service that answers, describes itself and has reported
    /// no processor and nothing else.
    fn answering() -> Model {
        Model {
            connected: true,
            info: Some(info(&serde_json::json!({}))),
            ..Model::default()
        }
    }

    /// "is listed even where its temperature cannot be read": the entry
    /// stands with the reason in words where the reading would be.
    #[test]
    fn the_processor_is_listed_even_where_its_temperature_cannot_be_read() {
        let words = Speech::default();
        let entries = hardware(&answering());
        assert_eq!(
            entries.first(),
            Some(&(Page::Processor, Some(words.nav_unreadable().to_owned())))
        );
        // A sentence and not a mark (ADR-0104 refused the dash by name).
        assert!(words.nav_unreadable().chars().any(char::is_alphabetic));
    }

    /// "carries no word while there is no connection": still listed, and
    /// without the word that would single the processor out for what the header
    /// says of the whole window.
    #[test]
    fn the_processor_carries_no_word_while_there_is_no_connection() {
        let model = Model {
            connected: false,
            ..answering()
        };
        assert_eq!(hardware(&model).first(), Some(&(Page::Processor, None)));
    }

    /// "says nothing of the devices whose absence it cannot read": no
    /// memory, drives, network, graphics or battery where none is reported,
    /// only the processor.
    #[test]
    fn says_nothing_of_the_devices_whose_absence_it_cannot_read() {
        let pages: Vec<Page> = hardware(&answering())
            .into_iter()
            .map(|(page, _)| page)
            .collect();
        assert_eq!(pages, [Page::Processor]);
    }

    /// "Points the way a press goes, and
    /// turns with its name (ADR-0127)": two chevrons to the left while a
    /// press folds, both to the right while it opens.
    #[test]
    fn the_button_s_glyph_points_the_way_a_press_goes() {
        assert_eq!(fold_glyph(false).pointing(), [-1.0, -1.0]);
        assert_eq!(fold_glyph(true).pointing(), [1.0, 1.0]);
    }

    // Where the choice and the width disagree, the
    // width wins, and what is stored is the choice.

    /// "folds where the window is too narrow, although nothing was chosen":
    /// and there is no choice to offer.
    #[test]
    fn folds_where_the_window_is_too_narrow_although_nothing_was_chosen() {
        let shape = crate::shell::Shape::at(1179.0, false);
        assert!(shape.folded);
        assert!(!shape.choosable);
    }

    /// "follows the width while the window stands open" and "gives the
    /// choice back when the window is wide again": the shape is asked of
    /// the width every frame, and what comes out of a narrow spell is what
    /// was chosen, not what the width left.
    #[test]
    fn follows_the_width_and_gives_the_choice_back() {
        use crate::shell::Shape;
        let mut state = State::from_preferences(&crate::preferences::Preferences::default());
        assert!(!Shape::at(1240.0, state.folded).folded);
        assert!(Shape::at(1100.0, state.folded).folded);
        assert!(!Shape::at(1240.0, state.folded).folded);
        assert!(Shape::at(1240.0, state.folded).choosable);
        state.toggle_fold();
        assert!(Shape::at(1240.0, state.folded).folded);
        assert!(Shape::at(1100.0, state.folded).folded);
        assert!(state.folded);
        assert!(Shape::at(1240.0, state.folded).folded);
    }

    /// "remembers what was chosen, and not what the bar looks like": a
    /// window that opens narrow stores nothing for the fold it draws, and a
    /// choice made there changes what is stored and nothing on screen.
    #[test]
    fn remembers_what_was_chosen_and_not_what_the_bar_looks_like() {
        use crate::shell::Shape;
        use crate::shell::state::Keep;
        let mut state = State::from_preferences(&crate::preferences::Preferences {
            sidebar_folded: Some(true),
            ..crate::preferences::Preferences::default()
        });
        assert!(Shape::at(1100.0, state.folded).folded);
        assert_eq!(state.take_kept(), Vec::new());
        state.toggle_fold();
        assert_eq!(state.take_kept(), [Keep::Folded(false)]);
        assert!(!state.folded);
        assert!(Shape::at(1100.0, state.folded).folded);
    }
}

/// The fold on the window against the made-up
/// service (`testing.rs`): the button at the bar's foot found by its name,
/// and its box and the bar's read from the bounds a screen reader is given,
/// at 1240 by 760 unless a case says otherwise.
#[cfg(test)]
#[cfg(feature = "mock")]
mod in_the_window {
    use egui::accesskit::Role;
    use egui::{Key, Rect};

    use crate::mock::address::Address;
    use crate::preferences::Preferences;
    use crate::testing::{Opening, Widget, Window};

    /// The button's two names, by what a press would do.
    const FOLDS: &str = "Seitenleiste einklappen (Strg+B)";
    const OPENS: &str = "Seitenleiste ausklappen (Strg+B)";

    fn bar(window: &Window) -> Rect {
        window.find(Role::Navigation, "Hauptnavigation").rect
    }

    /// The button, whichever of its two names it carries.
    fn fold(window: &Window) -> Option<Widget> {
        window
            .try_find(Role::Button, FOLDS)
            .or_else(|| window.try_find(Role::Button, OPENS))
    }

    /// The side bar's entries, in their order.
    fn entries(window: &Window) -> Vec<Widget> {
        let bar = bar(window);
        window
            .find_all(Role::Link)
            .into_iter()
            .filter(|link| bar.contains_rect(link.rect))
            .collect()
    }

    /// What a screen reader is told of that reaches past the window's
    /// right edge, which would make the page scroll sideways.
    fn past_the_right(window: &Window) -> Vec<Widget> {
        let right = window.size().x;
        window
            .find_all(Role::Link)
            .into_iter()
            .chain(window.find_all(Role::Button))
            .chain(window.find_all(Role::Heading))
            .filter(|widget| widget.rect.max.x > right + 0.5)
            .collect()
    }

    /// "the fold button stands at the foot of the open side bar, at its
    /// right edge": one of it, in the bar and not in the header; where the
    /// entries' fields end, to the pixel; under the last entry, as far
    /// from the bar's foot as from its side; the bar from the header to
    /// the status bar; 24 px at least.
    #[test]
    fn the_button_stands_at_the_foot_of_the_open_bar_at_its_right_edge() {
        let window = Window::open(Address::PLAIN);
        let bar = bar(&window);
        let button = window.find(Role::Button, FOLDS).rect;
        let buttons_in_bar: Vec<Widget> = window
            .find_all(Role::Button)
            .into_iter()
            .filter(|each| bar.contains_rect(each.rect))
            .collect();
        assert_eq!(buttons_in_bar.len(), 1, "{buttons_in_bar:#?}");
        let header = window.find(Role::Banner, "").rect;
        assert!(!header.intersects(button));
        let first = entries(&window)[0].rect;
        // Where the entries' fields end, scrolling or not: open, the
        // bar's right gutter is the scroll bar's lane (`LANE`), so the
        // entries are laid out to one width and the button stands at
        // that edge - as far from the side as from the foot.
        assert!(
            (button.max.x - first.max.x).abs() < 1e-3,
            "{button:?} {first:?}"
        );
        assert!(button.max.x < bar.max.x);
        assert!(button.min.x > bar.center().x);
        // And none of it moves as the bar stops scrolling: in a window
        // tall enough to hold every entry the fields are laid out to
        // the same width and the button stands at the same edge, which
        // is what the lane is for.
        let mut roomy = Window::open(Address::PLAIN);
        roomy.resize(1240.0, 1400.0);
        let fits = entries(&roomy)[0].rect;
        let stands = roomy.find(Role::Button, FOLDS).rect;
        assert!(
            (fits.width() - first.width()).abs() < 1e-3,
            "the fields keep one width: {fits:?} {first:?}"
        );
        assert!(
            (stands.max.x - fits.max.x).abs() < 1e-3,
            "{stands:?} {fits:?}"
        );
        // Under the entries that fit. Since the wireless page filled
        // the bar (ADR-0278) the last of them is below the button and
        // is reached by scrolling, which leaves the button where it
        // stands (`the_button_stays_at_the_foot_when_the_entries_do_not_fit`).
        assert!(button.min.y >= first.max.y);
        assert!(button.max.y <= bar.max.y);
        assert!(
            ((bar.max.y - button.max.y) - (bar.max.x - 1.0 - button.max.x)).abs() < 1e-3,
            "{bar:?} {button:?}"
        );
        let status = window.find(Role::ContentInfo, "Zustand des Dienstes").rect;
        assert_eq!(bar.max.y, status.min.y);
        assert_eq!(bar.min.y, header.max.y);
        assert!(button.width() >= 24.0 && button.height() >= 24.0);
    }

    /// "folded, the button stands at the foot of the column, in its
    /// middle": the bar 56 px, the button in the middle of the column left
    /// of its one-pixel edge and over the entries, at the height and the
    /// size it had.
    #[test]
    fn folded_the_button_stands_at_the_foot_of_the_column_in_its_middle() {
        let mut window = Window::open(Address::PLAIN);
        let wide = window.find(Role::Button, FOLDS).rect;
        window.press(Role::Button, FOLDS);
        let button = window.find(Role::Button, OPENS).rect;
        let bar = bar(&window);
        assert_eq!(bar.width(), 56.0);
        assert!((button.center().x - (bar.min.x + (bar.width() - 1.0) / 2.0)).abs() <= 0.5);
        let first = entries(&window)[0].rect;
        assert!(
            (button.center().x - first.center().x).abs() <= 0.5,
            "{first:?}"
        );
        assert_eq!(button.min.y, wide.min.y);
        assert!(button.max.y <= bar.max.y);
        assert_eq!(button.width(), wide.width());
    }

    /// "a click folds the side bar and a second opens it, and the page
    /// scrolls sideways in neither": named for what the next press does,
    /// the column narrower and back, the keyboard still on the button, the
    /// header as tall.
    #[test]
    fn a_click_folds_the_bar_and_a_second_opens_it() {
        let mut window = Window::open(Address::PLAIN);
        let before = bar(&window);
        let header = window.find(Role::Banner, "").rect;
        assert_eq!(past_the_right(&window), []);
        window.press(Role::Button, FOLDS);
        let folded = bar(&window);
        assert!(folded.width() < before.width() && folded.width() > 0.0);
        assert_ne!(entries(&window), []);
        assert_eq!(past_the_right(&window), []);
        let focused = window.focused().map(|widget| widget.name);
        assert_eq!(focused.as_deref(), Some(OPENS));
        assert_eq!(window.find(Role::Banner, "").rect.height(), header.height());
        window.press(Role::Button, OPENS);
        assert!(window.try_find(Role::Button, FOLDS).is_some());
        assert_eq!(bar(&window).width(), before.width());
        assert_eq!(past_the_right(&window), []);
    }

    /// "the button stays where it is beside the open strip with the log":
    /// the bar keeps its height and the button its place, left of the strip
    /// and level with its lower part.
    #[test]
    fn the_button_stays_where_it_is_beside_the_open_strip() {
        let mut window = Window::open(Address::PLAIN);
        let before = window.find(Role::Button, FOLDS).rect;
        let side = bar(&window);
        window.press(Role::Button, "Protokoll (Strg+J)");
        let strip = window.find(Role::Region, "Protokollleiste").rect;
        assert_eq!(bar(&window), side);
        assert_eq!(window.find(Role::Button, FOLDS).rect, before);
        assert!(strip.min.x >= side.max.x);
        assert!(before.min.y > strip.min.y);
        assert!(before.max.y <= strip.max.y);
    }

    /// "Tab reaches the fold button after the bar's last entry, as the
    /// bar's last stop": the skip link and the palette's field first; from
    /// the last entry Tab reaches the button, Enter folds the bar with the
    /// keyboard left on it, the next stop is out of the bar, and Shift+Tab
    /// walks back to the button and the last entry. (The ring is the
    /// pictures'.)
    #[test]
    fn tab_reaches_the_button_after_the_last_entry_and_enter_folds() {
        let mut window = Window::open(Address::PLAIN);
        let name = |window: &Window| window.focused().map(|widget| widget.name);
        window.key(Key::Tab);
        assert_eq!(name(&window).as_deref(), Some("Zum Inhalt"));
        window.key(Key::Tab);
        assert_eq!(name(&window).as_deref(), Some("Suchen oder Befehl …"));
        let last = entries(&window)
            .last()
            .map(|entry| entry.name.clone())
            .unwrap_or_default();
        for _ in 0..40 {
            if name(&window).as_deref() == Some(last.as_str()) {
                break;
            }
            window.key(Key::Tab);
        }
        assert_eq!(name(&window), Some(last.clone()));
        window.key(Key::Tab);
        assert_eq!(name(&window).as_deref(), Some(FOLDS));
        let open = bar(&window).width();
        window.key(Key::Enter);
        assert!(bar(&window).width() < open);
        assert_eq!(name(&window).as_deref(), Some(OPENS));
        window.key(Key::Tab);
        let after = window
            .focused()
            .unwrap_or_else(|| panic!("the keyboard is somewhere"));
        assert!(!bar(&window).contains_rect(after.rect), "{after:?}");
        window.key_with(egui::Modifiers::SHIFT, Key::Tab);
        assert_eq!(name(&window).as_deref(), Some(OPENS));
        window.key_with(egui::Modifiers::SHIFT, Key::Tab);
        assert_eq!(name(&window), Some(last));
    }

    /// "Ctrl+B folds the side bar and opens it again, as the button does".
    #[test]
    fn ctrl_b_folds_the_bar_and_opens_it_again() {
        let mut window = Window::open(Address::PLAIN);
        let before = bar(&window).width();
        window.ctrl(Key::B);
        assert!(window.try_find(Role::Button, OPENS).is_some());
        assert!(bar(&window).width() < before);
        window.ctrl(Key::B);
        assert!(window.try_find(Role::Button, FOLDS).is_some());
        assert_eq!(bar(&window).width(), before);
    }

    /// "below 1180 px there is no button and no foot kept for it": dragged
    /// to 1179 px, no button in the bar, the header as tall, and Ctrl+B
    /// changes nothing; at 1180 px the button is back and the bar open, the
    /// press at the narrow width having recorded nothing.
    #[test]
    fn below_1180_px_there_is_no_button_and_the_key_rests() {
        let mut window = Window::open(Address::PLAIN);
        let header = window.find(Role::Banner, "").rect.height();
        assert!(fold(&window).is_some());
        window.resize(1179.0, 760.0);
        assert_eq!(fold(&window), None);
        let side = bar(&window);
        assert!(
            window
                .find_all(Role::Button)
                .iter()
                .all(|button| !side.contains_rect(button.rect))
        );
        assert_eq!(window.find(Role::Banner, "").rect.height(), header);
        let folded = side.width();
        window.ctrl(Key::B);
        assert_eq!(bar(&window).width(), folded);
        window.resize(1180.0, 760.0);
        assert_eq!(
            fold(&window).map(|button| button.name).as_deref(),
            Some(FOLDS)
        );
        assert!(bar(&window).width() > folded);
    }

    // The side bar and its fold.

    /// The window opened with the bar folded by hand, as `ui.json` keeps
    /// it.
    fn folded_by_hand() -> Window {
        Opening {
            preferences: Preferences {
                sidebar_folded: Some(true),
                ..Preferences::default()
            },
            ..Opening::default()
        }
        .open()
    }

    /// The name of what has the keyboard.
    fn at(window: &Window) -> Option<String> {
        window.focused().map(|widget| widget.name)
    }

    /// Tab pressed until the keyboard is on `name`.
    fn tab_to(window: &mut Window, name: &str) {
        for _ in 0..20 {
            if at(window).as_deref() == Some(name) {
                return;
            }
            window.key(Key::Tab);
        }
        panic!("Tab reaches {name}; the keyboard is on {:?}", at(window));
    }

    /// Shift+Tab pressed until the keyboard is on `name`.
    fn back_to(window: &mut Window, name: &str) {
        for _ in 0..20 {
            if at(window).as_deref() == Some(name) {
                return;
            }
            window.key_with(egui::Modifiers::SHIFT, Key::Tab);
        }
        panic!(
            "Shift+Tab reaches {name}; the keyboard is on {:?}",
            at(window)
        );
    }

    /// How many times a text is painted.
    fn painted(window: &Window, text: &str) -> usize {
        window.texts().iter().filter(|each| *each == text).count()
    }

    /// The names of a group's entries, in their order.
    fn group(window: &Window, name: &str) -> Vec<String> {
        window
            .under(Role::List, name)
            .into_iter()
            .filter(|widget| widget.role == Role::Link)
            .map(|link| link.name)
            .collect()
    }

    /// "draws itself folded where that was chosen, and open where it was
    /// not", "is folded and opened by its button, as by the key", and
    /// `SidebarFold`'s "opens a bar that was left folded, and folds it
    /// again": from a stored fold, opened by the button under its other
    /// name, and folded again under the first.
    #[test]
    fn draws_itself_folded_where_that_was_chosen_and_its_button_turns_it() {
        let mut window = folded_by_hand();
        assert_eq!(bar(&window).width(), 56.0);
        assert!(window.try_find(Role::Button, FOLDS).is_none());
        window.press(Role::Button, OPENS);
        assert_eq!(bar(&window).width(), 216.0);
        window.press(Role::Button, FOLDS);
        assert_eq!(bar(&window).width(), 56.0);
    }

    /// "holds the one button that folds it, as the last thing in it, and
    /// none where the width has decided": the last thing read in the bar,
    /// in none of its lists, which hold every entry.
    #[test]
    fn the_button_is_the_last_thing_in_the_bar_and_in_none_of_its_lists() {
        let window = Window::open(Address::PLAIN);
        let nav = window.under(Role::Navigation, "Hauptnavigation");
        assert_eq!(nav.last().map(|last| last.name.as_str()), Some(FOLDS));
        let speech = window.state.speech;
        let lists = [
            speech.nav_monitor(),
            speech.nav_hardware(),
            speech.nav_rules(),
            speech.nav_system(),
        ];
        let listed: Vec<Widget> = lists
            .iter()
            .flat_map(|name| window.under(Role::List, name))
            .collect();
        assert!(listed.iter().all(|widget| widget.role != Role::Button));
        let links = nav
            .iter()
            .filter(|widget| widget.role == Role::Link)
            .count();
        let in_lists = listed
            .iter()
            .filter(|widget| widget.role == Role::Link)
            .count();
        assert_eq!(links, in_lists);
        assert!(links > 1);
    }

    /// "keeps naming its pages for a screen reader while it is folded".
    #[test]
    fn keeps_naming_its_pages_for_a_screen_reader_while_folded() {
        let window = folded_by_hand();
        assert!(window.try_find(Role::Link, "Übersicht").is_some());
        assert!(window.try_find(Role::Link, "Einstellungen").is_some());
    }

    /// The group "System" (ADR-0129): "lists the service first: Dienst,
    /// Protokoll, Einstellungen, Info", and "draws the service's entry with
    /// a glyph and no badge".
    #[test]
    fn the_group_system_lists_the_service_first_with_a_glyph_and_no_badge() {
        let window = Window::open(Address::PLAIN);
        assert_eq!(
            group(&window, "System"),
            ["Dienst", "Protokoll", "Einstellungen", "Info"]
        );
        // Named by its label alone: no reading after it. And its glyph
        // painted at the entry's left.
        let entry = window.find(Role::Link, "Dienst").rect;
        let glyph = Rect::from_min_size(
            egui::pos2(entry.min.x + crate::look::SPACE[5], entry.min.y),
            egui::vec2(crate::look::size::GLYPH, entry.height()),
        );
        let palette = window.state.palette();
        assert!(
            window
                .colours_in(glyph)
                .iter()
                .any(|colour| *colour != palette.bg_panel),
        );
    }

    /// "marks the service's page as the one on screen".
    #[test]
    fn marks_the_service_s_page_as_the_one_on_screen() {
        let mut window = Window::open(Address::PLAIN);
        window.press(Role::Link, "Dienst");
        assert!(window.find(Role::Link, "Dienst").current);
        assert!(!window.find(Role::Link, "Einstellungen").current);
    }

    /// The group "Regeln" (ADR-0193): "lists the profiles and their curves,
    /// then the outputs, and no page "Profile" any more", each without a
    /// badge.
    #[test]
    fn the_group_rules_lists_the_profiles_and_curves_then_the_outputs() {
        let window = Window::open(Address::PLAIN);
        assert_eq!(group(&window, "Regeln"), ["Profile & Kurven", "Ausgänge"]);
    }

    /// "is a tip on the link while the bar is folded": the keyboard on an
    /// entry paints its name beside it, and the link is not described by
    /// it as well.
    #[test]
    fn folded_an_entry_s_name_is_a_tip_on_its_link() {
        let mut window = folded_by_hand();
        let before = painted(&window, "Sensoren");
        tab_to(&mut window, "Sensoren");
        window.run(2);
        assert_eq!(painted(&window, "Sensoren"), before + 1);
        assert_eq!(window.find(Role::Link, "Sensoren").description, None);
    }

    /// "keeps an entry's name while its reading changes, and tells the
    /// reading as the link's description" (WCAG 2.2, 4.1.2; the tree sweep
    /// holds that a name is there, not that it stands still, so this holds
    /// it): the keyboard on the processor's entry, its temperature set to
    /// 44 and then 61 degrees - the link is named "Prozessor" both times,
    /// keeps the keyboard and is described by each reading; an entry
    /// without a reading is described by nothing.
    #[test]
    fn an_entry_keeps_its_name_while_its_reading_changes() {
        let mut window = Window::open(Address::PLAIN);
        tab_to(&mut window, "Prozessor");
        let sensor = window
            .model
            .info
            .as_ref()
            .and_then(|info| info.processor.as_ref())
            .map_or_else(
                || panic!("the made-up machine's processor"),
                |processor| processor.sensor.clone(),
            );
        let at = super::place(&window.model, &sensor)
            .unwrap_or_else(|| panic!("the processor's temperature in the layout"));
        let mut said = Vec::new();
        for celsius in [44.0, 61.0] {
            window.model.now[at] = Some(celsius);
            window.run(2);
            let link = window.find(Role::Link, "Prozessor");
            assert!(link.focused, "the keyboard stays on the entry: {link:?}");
            said.push(link.description);
        }
        assert_eq!(said, [Some("44 °C".to_owned()), Some("61 °C".to_owned())]);
        assert_eq!(window.find(Role::Link, "Sensoren").description, None);
    }

    /// "is not there while the bar is open and the label says it".
    #[test]
    fn open_an_entry_has_no_tip() {
        let mut window = Window::open(Address::PLAIN);
        let before = painted(&window, "Sensoren");
        tab_to(&mut window, "Sensoren");
        window.run(5);
        assert_eq!(painted(&window, "Sensoren"), before);
    }

    /// "is the key the button says it is", and "writes the choice down, as
    /// the button does": the key read out of the button's own words and
    /// pressed.
    #[test]
    fn the_key_is_the_one_the_button_says() {
        let mut window = Window::open(Address::PLAIN);
        let advertised = window.state.speech.sidebar_fold_key();
        let parts: Vec<&str> = advertised.split('+').collect();
        let key = parts
            .last()
            .and_then(|letter| Key::from_name(letter))
            .unwrap_or_else(|| panic!("a key in {advertised}"));
        let mut held = egui::Modifiers::NONE;
        if parts.contains(&"Strg") {
            held = held.plus(crate::testing::CTRL);
        }
        if parts.contains(&"Umschalt") {
            held = held.plus(egui::Modifiers::SHIFT);
        }
        if parts.contains(&"Alt") {
            held = held.plus(egui::Modifiers::ALT);
        }
        let _ = window.state.take_kept();
        window.key_with(held, key);
        assert_eq!(bar(&window).width(), 56.0, "the button offers {advertised}");
        assert!(
            window
                .state
                .take_kept()
                .contains(&crate::shell::state::Keep::Folded(true))
        );
    }

    /// The window on the curves page, read, with a draft that differs from
    /// what is stored: its first curve renamed.
    fn with_a_draft(window: &mut Window) {
        window.press(Role::Link, CURVES);
        window.answer_from_mock();
        let now = window.state.now;
        let curve = window
            .state
            .curve_editor
            .curves
            .draft()
            .and_then(|draft| draft.curves.first().map(|curve| curve.id().to_owned()))
            .unwrap_or_else(|| panic!("a curve"));
        window
            .state
            .curve_editor
            .curves
            .rename(&curve, "Ganz leise", now);
        window.run(2);
    }

    const CURVES: &str = "Profile & Kurven";
    const UNSAVED: &str = "Profile & Kurven, ungespeicherte Änderungen";

    /// "says nothing while the editor holds nothing unsaved".
    #[test]
    fn the_curves_say_nothing_while_nothing_is_unsaved() {
        let mut window = Window::open(Address::PLAIN);
        window.press(Role::Link, CURVES);
        window.answer_from_mock();
        assert!(window.try_find(Role::Link, CURVES).is_some());
        assert!(window.try_find(Role::Link, UNSAVED).is_none());
    }

    /// "marks the curves while a draft differs from what is stored, folded
    /// or not": the words after the entry's name, the dot on its glyph in
    /// the warning's colour, in the tip folded; gone once the draft is
    /// what is stored again.
    #[test]
    fn the_curves_are_marked_while_a_draft_differs_folded_or_not() {
        let mut window = Window::open(Address::PLAIN);
        with_a_draft(&mut window);
        let warn = window.state.palette().warn;
        let dotted = |window: &Window| {
            let entry = window.find(Role::Link, UNSAVED).rect;
            window.colours_in(entry).contains(&warn)
        };
        assert!(dotted(&window));
        window.press(Role::Button, FOLDS);
        assert!(dotted(&window));
        back_to(&mut window, UNSAVED);
        window.run(2);
        assert_eq!(painted(&window, UNSAVED), 1);
        let now = window.state.now;
        window.state.curve_editor.curves.undo(now);
        window.run(2);
        assert!(window.try_find(Role::Link, UNSAVED).is_none());
        assert!(window.try_find(Role::Link, CURVES).is_some());
    }

    /// "Is offered while there is room for
    /// the labels": named by what a press does and by nothing else - no
    /// state of being open or pressed.
    #[test]
    fn the_button_is_offered_while_there_is_room_and_named_by_what_it_does() {
        let window = Window::open(Address::PLAIN);
        let button = window.find(Role::Button, FOLDS);
        assert_eq!(button.expanded, None);
        assert_eq!(button.toggled, None);
        assert_eq!(button.popup, None);
    }

    /// "is named for the pointer too, and the two names stay one": the
    /// name, with its key, painted off the glyph for a pointer that rests
    /// on it, and turned with the press.
    #[test]
    fn the_button_is_named_for_the_pointer_too_and_both_names_turn() {
        let mut window = Window::open(Address::PLAIN);
        let key = window.state.speech.sidebar_fold_key();
        assert!(FOLDS.contains(key) && OPENS.contains(key));
        let rested = |window: &mut Window, name: &str| {
            let rect = window.find(Role::Button, name).rect;
            window.hover(egui::pos2(700.0, 400.0));
            window.hover(rect.center());
            let until = window.time() + 0.7;
            window.leap_to(until);
            window.run(1);
            window.texts().iter().any(|text| text == name)
        };
        assert!(rested(&mut window, FOLDS));
        window.press(Role::Button, FOLDS);
        assert!(rested(&mut window, OPENS));
    }

    /// "the side bar keeps no gap where the button once was, at its head" (a
    /// probe of boxes): the first group begins at the padding of the list it
    /// stands in, 12 px under the bar's top, open and folded - nothing stands
    /// in for the button that was a row at the head of the bar until
    /// 2026-10-10.
    #[test]
    #[expect(
        clippy::float_cmp_const,
        reason = "positions and sizes in whole or half points, which an f32 holds exactly; the test holds them exactly"
    )]
    fn the_side_bar_keeps_no_gap_at_its_head() {
        let mut window = Window::open(Address::PLAIN);
        for folded in [false, true] {
            let bar = window.find(Role::Navigation, "Hauptnavigation").rect;
            let first = window.find(Role::List, "Überwachen").rect;
            assert_eq!(
                first.min.y - bar.min.y,
                crate::look::SPACE[5],
                "folded {folded}"
            );
            if !folded {
                window.press(Role::Button, FOLDS);
                assert!(window.state.folded);
            }
        }
    }
}

/// The case [`in_the_window`] left: the
/// fold button with more entries than the bar has room for, on the window
/// against the made-up service (`testing.rs`). The list is made long by a
/// low window: 1240 by 520, the least height the
/// window takes, at a width that still has the button.
#[cfg(test)]
#[cfg(feature = "mock")]
mod a_long_list {
    use egui::accesskit::Role;
    use egui::{Rect, vec2};

    use crate::mock::address::Address;
    use crate::testing::{Widget, Window};

    const FOLDS: &str = "Seitenleiste einklappen (Strg+B)";
    const OPENS: &str = "Seitenleiste ausklappen (Strg+B)";

    fn bar(window: &Window) -> Rect {
        window.find(Role::Navigation, "Hauptnavigation").rect
    }

    /// The bar's entries, in their order, those scrolled out of it too.
    fn entries(window: &Window) -> Vec<Widget> {
        window
            .under(Role::Navigation, "Hauptnavigation")
            .into_iter()
            .filter(|widget| widget.role == Role::Link)
            .collect()
    }

    /// "the button stays at the foot when the entries do not fit, and they
    /// scroll under nothing": the entries reach past the bar's foot; the
    /// bar from the header to the status bar, the button in it and under
    /// the entries' list; scrolled to its end, the list has moved and the
    /// button has not, and the last entry ends above it; folded, the button
    /// keeps its height at the column's foot.
    #[test]
    fn the_button_stays_at_the_foot_when_the_entries_do_not_fit() {
        let mut window = Window::open(Address::PLAIN);
        window.resize(1240.0, 520.0);
        let side = bar(&window);
        let header = window.find(Role::Banner, "").rect;
        let status = window.find(Role::ContentInfo, "Zustand des Dienstes").rect;
        assert_eq!((side.min.y, side.max.y), (header.max.y, status.min.y));
        let button = window.find(Role::Button, FOLDS).rect;
        assert!(side.contains_rect(button), "{side:?} {button:?}");
        let all = entries(&window);
        let last = all.last().unwrap_or_else(|| panic!("entries")).clone();
        assert!(
            last.rect.max.y > button.min.y,
            "the entries do not fit: {last:?}"
        );
        let first = all[0].rect;

        window.wheel(side.center() - vec2(0.0, 60.0), vec2(0.0, -2000.0));
        window.run(4);
        let moved = entries(&window);
        assert!(moved[0].rect.min.y < first.min.y, "the list moved");
        assert_eq!(window.find(Role::Button, FOLDS).rect, button);
        assert_eq!(bar(&window), side, "the bar itself does not scroll");
        let end = window.find(Role::Link, &last.name).rect;
        assert!(end.max.y <= button.min.y, "{end:?} {button:?}");

        window.press(Role::Button, FOLDS);
        let folded = window.find(Role::Button, OPENS).rect;
        assert_eq!(folded.min.y, button.min.y);
        assert!(folded.max.y <= bar(&window).max.y);
    }
}
