// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The curves of the profile shown as cards (ADR-0275; ADR-0193): each curve
//! told by its shape, beside the editor of the chosen one.
//!
//! **The head**: "Kurven" in a section heading's capitals and "+" at its right
//! end. **Under it a card per curve**, in a grid of two columns at most
//! ([`COLUMNS`]) - beside the editor as below it -, each at least 180 px wide,
//! 8 px apart, a row as tall as its tallest card; where the profile has none,
//! "Noch keine Kurve angelegt." in their place.
//!
//! **A card**: the curve's name - a press anywhere on the card puts it on the
//! workbench - and its menu "⋯" at the right end; under them its kind and the
//! output now in the curve's unit; the mark of a curve the service warned about
//! ("Gefährlich", ADR-0039) on a line of its own; its shape drawn small
//! (`card.rs`) with a dot where it stands now - its sensor's reading and its
//! value -, or for a kind without a line over the temperature, that it has
//! none; and the fans that follow it there as small tags, or "kein Lüfter".
//! What the curve reads from stays in the editor. The chosen card carries the
//! accent's edge.
//!
//! **"+" over the cards** (`components::menu`, ADR-0193): "Neue Kurve" - a
//! graph from one of the setup's templates, each with what it does and the
//! hysteresis it brings, or a curve of another kind, each with what it does -
//! and "Aus anderem Profil kopieren …". **Each card's menu "⋯"**: "Umbenennen",
//! "Duplizieren", "In anderes Profil kopieren …" and "Löschen …". An entry that
//! cannot be used now says why on its second line and stays reachable
//! (ADR-0051). The cards own nothing: they say what was asked ([`Asked`]) and
//! the page does it.
//!
//! **The tips**: the warning mark says what the service warned about in a
//! tip; a name cut short has its whole in the system's tip
//! ([`crate::components::tip::Tips::show_title`]).
//!
//! To a screen reader (`shell/access.rs`) a card is a button named by its
//! curve's name and described by the sentence of its fans (`fans_listed`),
//! the chosen one marked current; the rest of the card is read beside it,
//! the fans' tags and "kein Lüfter" hidden behind that sentence. Its menu
//! is named by `curve_menu`, the "+" `ADD_CURVE`.

use egui::{CursorIcon, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use hwcockpit_config::CurveDef;

use super::MenuOf;
use super::card::{self, CARD_GAP, CARD_PAD, Look, PART_GAP, SHAPE_HEIGHT};
use super::plotting::{self, KINDS};
use crate::components::clipped::Clipped;
use crate::components::menu::{self, Align, Menu, Opening, Part, Spec};
use crate::components::tag::Tag;
use crate::curves::making::{TEMPLATES, Template, template_shape};
use crate::look::{self, Palette, mix_oklab, size};
use crate::shell::State;
use crate::shell::access::Told;
use crate::shell::focus::{Ring, activated};
use crate::shell::icons::{self, Icon};
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::shell::{radius, snapped};
use crate::words::Words;

/// The most cards a row of the left area holds, beside the editor and over it
/// alike: two (ADR-0275). The custom sensors' cards stand in the same grid
/// (`custom_sensors.rs`).
pub(crate) const COLUMNS: usize = 2;

/// What the cards ask of the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Asked {
    /// A card pressed: its curve on the workbench.
    Choose(String),
    /// A new graph out of a template.
    New(Template),
    /// A new curve of another kind.
    Create(&'static str),
    /// "Aus anderem Profil kopieren …": the dialogue.
    CopyFrom,
    /// A curve's menu: "Umbenennen", "Duplizieren", "In anderes Profil
    /// kopieren …", "Löschen …".
    Rename(String),
    Duplicate(String),
    CopyTo(String),
    Delete(String),
}

/// The menus' frame - 300 px wide, or the window's width less 32 px, and at
/// most 520 px or 70 % of its height tall -, lined up with their button's
/// end.
fn menu_spec(screen: Rect) -> Spec {
    Spec {
        width: 300.0,
        align: Align::End,
        most: Some((0.7 * screen.height()).min(520.0)),
    }
}

/// The kinds besides the graph, which the templates make (`others`).
fn others() -> impl Iterator<Item = &'static str> {
    KINDS.into_iter().filter(|kind| *kind != "graph")
}

/// What "+" offers (`offers`, `others`): the templates under "Neue Kurve ·
/// Graph", each with the line that says what it is and the hysteresis it
/// brings - read off the template itself -, the other kinds each with what
/// it does, and the copy from another profile, said why it waits where
/// there is none.
pub(crate) fn add_menu(copy_refused: Option<&str>, words: &dyn Words) -> Vec<Part> {
    let mut parts = vec![
        Part::Group,
        Part::Heading(format!(
            "{} · {}",
            words.new_curve(),
            words.curve_kind("graph")
        )),
    ];
    for template in TEMPLATES {
        let kelvin = f64::from(template_shape(template, false).1.celsius);
        parts.push(Part::entry(
            words.template_name(template.word()),
            Some(words.template_hint(template.word(), kelvin)),
        ));
    }
    parts.extend([
        Part::Close,
        Part::Group,
        Part::Heading(words.other_kinds().to_owned()),
    ]);
    for kind in others() {
        parts.push(Part::entry(
            words.curve_kind(kind),
            Some(words.curve_kind_hint(kind).to_owned()),
        ));
    }
    parts.extend([
        Part::Close,
        Part::Rule,
        Part::refusable(words.copy_from_profile(), copy_refused),
    ]);
    parts
}

/// What "+" asks for the entry chosen, by its place among the entries.
fn add_chosen(at: usize) -> Option<Asked> {
    let templates = TEMPLATES.len();
    if at < templates {
        return TEMPLATES.get(at).copied().map(Asked::New);
    }
    let kinds: Vec<&'static str> = others().collect();
    if let Some(kind) = kinds.get(at - templates) {
        return Some(Asked::Create(kind));
    }
    (at == templates + kinds.len()).then_some(Asked::CopyFrom)
}

/// A curve's menu.
pub(crate) fn row_menu(
    copy_refused: Option<&str>,
    delete_refused: Option<&str>,
    words: &dyn Words,
) -> Vec<Part> {
    vec![
        Part::refusable(words.curve_rename(), None),
        Part::refusable(words.duplicate_curve(), None),
        Part::refusable(words.copy_to_profile(), copy_refused),
        Part::refusable(words.curve_delete_ask(), delete_refused),
    ]
}

/// What a curve's menu asks for the entry chosen.
fn row_chosen(at: usize, curve: &str) -> Option<Asked> {
    let curve = curve.to_owned();
    match at {
        0 => Some(Asked::Rename(curve)),
        1 => Some(Asked::Duplicate(curve)),
        2 => Some(Asked::CopyTo(curve)),
        3 => Some(Asked::Delete(curve)),
        _ => None,
    }
}

/// What the cards are handed besides themselves: why nothing can be copied
/// between profiles, why a curve cannot be deleted, and which menu stands.
pub(crate) struct Menus<'a> {
    pub(crate) copy_refused: Option<&'a str>,
    pub(crate) delete_refused: &'a dyn Fn(&str) -> Option<String>,
    pub(crate) open: &'a mut Option<(MenuOf, Menu)>,
}

/// The gap between the head and the cards (8 px).
const HEAD_GAP: f32 = look::SPACE[3];

/// The menu "⋯" in a card's corner: 6 px from its right edge, as a row's
/// was; the gap of 2 px between a card's lines.
const MORE_RIGHT: f32 = look::SPACE[2];
const LINE_GAP: f32 = look::SPACE[0];

/// The value's unit, 2 px after the figure.
const UNIT_GAP: f32 = look::SPACE[0];

/// The menu's glyph: 13.33 px, the size of a button's own type.
const MORE_GLYPH: f32 = 13.333;

/// The fans' tags, 2 px and 4 px apart: the lines they wrap
/// into, and the tags in a line.
const FAN_ROW_GAP: f32 = look::SPACE[0];
const FAN_GAP: f32 = look::SPACE[1];

/// How far an axis of revolutions is rounded up on a card (500 rpm).
const RPM_STEP: f32 = 500.0;

/// Where each of the fans' tags stands in their lines, from the line's
/// start, wrapped at `width`; and how many lines they take.
fn fan_places(widths: &[f32], width: f32) -> (Vec<(usize, f32)>, usize) {
    let mut places = Vec::new();
    let (mut line, mut x) = (0, 0.0);
    for (index, wide) in widths.iter().enumerate() {
        if index > 0 && x + wide > width + 0.01 {
            line += 1;
            x = 0.0;
        }
        places.push((line, x));
        x += wide + FAN_GAP;
    }
    (places, if widths.is_empty() { 0 } else { line + 1 })
}

/// One curve as its card shows it.
pub(crate) struct Card<'a> {
    pub(crate) curve: &'a CurveDef,
    /// The output now, in the curve's unit; none without a reading.
    pub(crate) output: Option<f64>,
    /// Its sensor's reading now, in °C; none for a kind that reads none or
    /// without a reading.
    pub(crate) reading: Option<f64>,
    /// The names of the fans that follow it in its profile.
    pub(crate) fans: Vec<String>,
    /// What the service warned about it, in sentences; nothing where it did
    /// not warn.
    pub(crate) warned: Option<String>,
}

/// A curve's shape as its card draws it: its points in °C and the curve's
/// unit - a graph's points, a linear curve's two ends, a trigger's rising
/// branch, a fixed curve's one value across -, and how high its axis
/// reaches: a hundred in percent; in revolutions the highest it asks for
/// or puts out now, rounded up to 500. Nothing for a kind without a line
/// over the temperature (`plotting::drawn`).
#[expect(
    clippy::cast_possible_truncation,
    reason = "a temperature and a duty drawn at a card's size"
)]
fn shape_of(curve: &CurveDef, output: Option<f64>) -> Option<(Vec<[f32; 2]>, f32)> {
    let points: Vec<[f32; 2]> = plotting::drawn(Some(curve))
        .iter()
        .map(|[celsius, value]| [*celsius as f32, *value as f32])
        .collect();
    if points.is_empty() {
        return None;
    }
    let top = if crate::curves::math::in_rpm(Some(curve)) {
        let highest = points
            .iter()
            .map(|point| point[1])
            .chain(output.map(|value| value as f32))
            .fold(0.0, f32::max);
        ((highest / RPM_STEP).ceil() * RPM_STEP).max(RPM_STEP)
    } else {
        100.0
    };
    Some((points, top))
}

/// Where the dot stands on a card's shape: the curve's sensor's reading and
/// its value now, where it reads a sensor, has a line and both are known.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a temperature and a duty drawn at a card's size"
)]
fn dot_of(card: &Card<'_>) -> Option<[f32; 2]> {
    card.curve.sensor()?;
    if plotting::drawn(Some(card.curve)).is_empty() {
        return None;
    }
    Some([card.reading? as f32, card.output? as f32])
}

/// A card's parts laid out at its width, and how tall it stands.
struct Laid {
    tags: Vec<Tag>,
    places: Vec<(usize, f32)>,
    fans_height: f32,
    warn: Option<Tag>,
    note: Vec<Text>,
    height: f32,
}

/// The first line's height: the name's line, as tall as the menu's button.
fn first_line() -> f32 {
    line_height(size::BODY).max(look::TARGET)
}

fn lay(
    painter: &egui::Painter,
    card: &Card<'_>,
    width: f32,
    palette: &Palette,
    words: &dyn Words,
) -> Laid {
    let inner = width - 2.0 * (CARD_PAD + 1.0);
    let small = line_height(size::SMALL);
    let tags: Vec<Tag> = card
        .fans
        .iter()
        .map(|fan| Tag::new(painter, fan, palette.ink_dim, palette.line))
        .collect();
    let (places, lines) = fan_places(&tags.iter().map(Tag::width).collect::<Vec<_>>(), inner);
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let fans_height = if card.fans.is_empty() {
        small
    } else {
        let tag = Tag::plain(painter, "Ag", palette).height();
        tag * lines as f32 + FAN_ROW_GAP * (lines as f32 - 1.0)
    };
    let warn = card.warned.as_ref().map(|_| {
        Tag::new(
            painter,
            words.curve_dangerous(),
            palette.warn,
            mix_oklab(palette.warn, 0.45, palette.line),
        )
    });
    let note = if shape_of(card.curve, card.output).is_none() {
        wrapped(
            painter,
            words.card_no_shape(),
            Face::Body,
            size::NOTE,
            palette.ink_faint,
            inner - 2.0 * look::SPACE[3],
            0.0,
        )
    } else {
        Vec::new()
    };
    let mut height = 2.0 + 2.0 * CARD_PAD + first_line() + LINE_GAP + line_height(size::BODY);
    if let Some(tag) = &warn {
        height += LINE_GAP + tag.height();
    }
    height += PART_GAP + SHAPE_HEIGHT + PART_GAP + fans_height;
    Laid {
        tags,
        places,
        fans_height,
        warn,
        note,
        height,
    }
}

/// The section's head across `(left, width)` from `top`: "Kurven" and "+",
/// with the menu of "+" while it stands. Says where it ends and what was
/// asked.
#[expect(
    clippy::too_many_arguments,
    reason = "the head's place, the menus and the frame's state"
)]
fn head(
    ui: &Ui,
    id: Id,
    (left, width): (f32, f32),
    top: f32,
    menus: &mut Menus<'_>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> (f32, Option<Asked>) {
    let painter = ui.painter().clone();
    let line = line_height(size::TEXT);
    Text::new(
        &painter,
        &words.curves_heading().to_uppercase(),
        Face::Semibold,
        size::TEXT,
        0.08 * size::TEXT,
        palette.ink_dim,
    )
    .paint_in_line(
        &painter,
        pos2(left, top + (look::TARGET - line) / 2.0),
        line,
    );
    // "+", a glyph in the small button's frame.
    let add = Rect::from_min_size(
        pos2(left + width - look::TARGET, top),
        vec2(look::TARGET, look::TARGET),
    );
    let response = ui
        .interact(add, id.with("add"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let add_open = menus
        .open
        .as_ref()
        .is_some_and(|(of, _)| *of == MenuOf::Add);
    state.focus.stop(
        ui,
        &response,
        menu::trigger_ring(add_open, Ring::around(add, 4.0)),
    );
    Told::button(state.speech.add_curve())
        .expanded(add_open)
        .popup(egui::accesskit::HasPopup::Menu)
        .on(ui, &response);

    let boxed = snapped(ui, add);
    painter.rect_filled(
        boxed,
        radius(4.0),
        if response.hovered() {
            palette.bg_row
        } else {
            palette.bg_panel
        },
    );
    painter.rect_stroke(
        boxed,
        radius(4.0),
        Stroke::new(1.0, palette.line),
        StrokeKind::Inside,
    );
    icons::paint(
        ui,
        Icon::Plus,
        Rect::from_center_size(add.center(), vec2(size::SMALL, size::SMALL)),
        if response.hovered() {
            palette.ink
        } else {
            palette.ink_dim
        },
    );
    let mut asked = None;
    match menu::opening(ui, &response, add_open) {
        Some(Opening::Pressed) if add_open => *menus.open = None,
        Some(Opening::Pressed) => *menus.open = Some((MenuOf::Add, Menu::pressed())),
        Some(Opening::Keyed) => *menus.open = Some((MenuOf::Add, Menu::keyed())),
        None => {}
    }
    if let Some((MenuOf::Add, kept)) = menus.open.as_mut() {
        let parts = add_menu(menus.copy_refused, words);
        let shown = menu::show(
            ui,
            id.with("add menu"),
            add,
            &response,
            &parts,
            menu_spec(ui.ctx().content_rect()),
            kept,
            palette,
            &mut state.focus,
        );
        if let Some(at) = shown.chosen {
            asked = add_chosen(at);
        }
        if shown.closed {
            *menus.open = None;
        }
    }
    (top + look::TARGET, asked)
}

/// Draws the section across `place` from its top: the head, and the cards
/// in their grid; says how tall it came out and what was asked.
#[expect(
    clippy::too_many_arguments,
    reason = "the section's place, its cards, their menus and the frame's state"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    place: Rect,
    cards: &[Card<'_>],
    chosen: Option<&str>,
    menus: &mut Menus<'_>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> (f32, Option<Asked>) {
    let painter = ui.painter().clone();
    let left = place.min.x;
    let width = place.width();
    let (head_bottom, mut asked) = head(
        ui,
        id,
        (left, width),
        place.min.y,
        menus,
        palette,
        words,
        state,
    );
    let mut y = head_bottom + HEAD_GAP;
    if cards.is_empty() {
        let line = line_height(size::TEXT);
        for text in wrapped(
            &painter,
            words.no_curves(),
            Face::Body,
            size::TEXT,
            palette.ink_faint,
            width,
            0.0,
        ) {
            text.paint_in_line(&painter, pos2(left, y), line);
            y += line;
        }
        return (y - place.min.y, asked);
    }
    let (count, card_width) = card::columns(width, COLUMNS);
    let laid: Vec<Laid> = cards
        .iter()
        .map(|each| lay(&painter, each, card_width, palette, words))
        .collect();
    for (row, sizes) in cards.chunks(count).zip(laid.chunks(count)) {
        let tall = sizes.iter().map(|each| each.height).fold(0.0, f32::max);
        let mut x = left;
        for (each, laid) in row.iter().zip(sizes) {
            let rect = Rect::from_min_size(pos2(x, y), vec2(card_width, tall));
            if let Some(said) = one(
                ui, id, rect, each, laid, chosen, menus, palette, words, state,
            ) {
                asked = Some(said);
            }
            x += card_width + CARD_GAP;
        }
        y += tall + CARD_GAP;
    }
    (y - CARD_GAP - place.min.y, asked)
}

/// Draws one card in `rect`, as tall as its row; says what it asked.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the card's place, its curve, its menu and the frame's state, in the order drawn"
)]
fn one(
    ui: &Ui,
    id: Id,
    rect: Rect,
    each: &Card<'_>,
    laid: &Laid,
    chosen: Option<&str>,
    menus: &mut Menus<'_>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> Option<Asked> {
    let painter = ui.painter().clone();
    let curve = each.curve;
    let here = Some(curve.id()) == chosen;
    let mut asked = None;
    let response = ui
        .interact(rect, id.with(("card", curve.id())), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    state
        .focus
        .stop(ui, &response, Ring::around(rect, look::RADIUS));
    // Named by the curve's name alone, described by the line of its fans,
    // the chosen one marked current. The rest of the card is read beside it.
    let listed = words.fans_listed(&each.fans.iter().map(String::as_str).collect::<Vec<_>>());
    Told::button(curve.name())
        .described(&listed)
        .current(here)
        .keeps_texts()
        .on(ui, &response);
    let hot = response.hovered();
    card::frame(
        ui,
        rect,
        Look {
            hot,
            chosen: here,
            ..Look::default()
        },
        palette,
    );
    let ground = if hot {
        palette.bg_row_hot
    } else {
        palette.bg_panel
    };
    let left = rect.min.x + 1.0 + CARD_PAD;
    let inner = rect.width() - 2.0 * (CARD_PAD + 1.0);
    let right = left + inner;
    let body = line_height(size::BODY);
    let small = line_height(size::SMALL);

    // The first line: the name, and the menu at the far end.
    let first = first_line();
    let row_top = rect.min.y + 1.0 + CARD_PAD;
    let more = Rect::from_min_size(
        pos2(rect.max.x - 1.0 - MORE_RIGHT - look::TARGET, row_top),
        vec2(look::TARGET, look::TARGET),
    );
    let name_room = (more.min.x - look::SPACE[3] - left).max(0.0);
    let name = Clipped::new(
        &painter,
        curve.name(),
        Face::Semibold,
        size::BODY,
        0.0,
        palette.ink,
        name_room,
    );
    let name_top = row_top + (first - body) / 2.0;
    name.text
        .paint_in_line(&painter, pos2(left, name_top), body);
    // Said by the button's name, and not again as a text.
    let name_box = Rect::from_min_size(pos2(left, name_top), vec2(name.width(), body));
    crate::shell::access::hidden(ui, name_box);
    // A name cut short has its whole as its `title` (`clipped`).
    if name.cut {
        let named = ui.interact(name_box, id.with(("name", curve.id())), Sense::hover());
        state
            .tips
            .show_title(ui, &named, Some(curve.name()), palette);
    }

    // The second line: the kind, and the value now at the far end.
    let second = row_top + first + LINE_GAP;
    let rpm = curve.output() == hwcockpit_config::Output::Rpm;
    let kind = if rpm { "speed" } else { "load" };
    let figure = Text::new(
        &painter,
        &crate::words::shared::reading(words.locale(), each.output, kind),
        Face::Mono,
        size::BODY,
        0.0,
        palette.ink,
    );
    let unit = Text::new(
        &painter,
        &crate::words::shared::unit(words.locale(), kind, each.output),
        Face::Body,
        size::SMALL,
        0.0,
        palette.ink_faint,
    );
    let value_width = figure.width() + UNIT_GAP + unit.width();
    let baseline = second + figure.baseline_in(body);
    figure.paint_on_baseline(&painter, right - value_width, baseline);
    unit.paint_on_baseline(&painter, right - unit.width(), baseline);
    let kind_word = Clipped::new(
        &painter,
        words.curve_kind(crate::curves::math::kind_of(curve)),
        Face::Body,
        size::SMALL,
        0.0,
        palette.ink_dim,
        (inner - value_width - look::SPACE[3]).max(0.0),
    );
    kind_word.text.paint_on_baseline(&painter, left, baseline);
    let mut y = second + body;

    // The mark of a curve the service warned about, on a line of its own.
    if let (Some(tag), Some(why)) = (&laid.warn, &each.warned) {
        y += LINE_GAP;
        // What the service warned about, in the tip of the mark's word.
        tag.show(
            ui,
            id.with(("warned", curve.id())),
            pos2(left, y),
            Some(why),
            palette,
            state,
        );
        y += tag.height();
    }

    // The shape, and where the curve stands on it now.
    y += PART_GAP;
    let shape_box = Rect::from_min_size(pos2(left, y), vec2(inner, SHAPE_HEIGHT));
    if let Some((points, top)) = shape_of(curve, each.output) {
        card::shape(&painter, shape_box, &points, top, palette);
        if let Some(point) = dot_of(each) {
            card::dot(&painter, shape_box, point, top, ground, palette);
        }
    } else {
        card::axis(&painter, shape_box, palette);
        let note = line_height(size::NOTE);
        #[expect(clippy::cast_precision_loss, reason = "a line or two")]
        let tall = note * laid.note.len() as f32;
        let mut line_top = shape_box.center().y - tall / 2.0;
        for text in &laid.note {
            text.paint_in_line(
                &painter,
                pos2(shape_box.min.x + look::SPACE[3], line_top),
                note,
            );
            line_top += note;
        }
    }
    y += SHAPE_HEIGHT + PART_GAP;

    // The fans that follow it, or "kein Lüfter": for the eye alone; a
    // screen reader is told the sentence of the line in their place, which
    // describes the button.
    let fans_place = Rect::from_min_size(pos2(left, y), vec2(inner, laid.fans_height));
    crate::shell::access::hidden(ui, fans_place);
    Told::new(egui::Role::Label)
        .named(&listed)
        .at(ui, id.with(("fans", curve.id())), fans_place);
    if each.fans.is_empty() {
        Text::italic(
            &painter,
            words.no_fan(),
            Face::Body,
            size::SMALL,
            palette.ink_faint,
        )
        .paint_in_line(&painter, pos2(left, y), small);
    } else {
        for (tag, (line, x)) in laid.tags.iter().zip(&laid.places) {
            #[expect(clippy::cast_precision_loss, reason = "a few lines")]
            let at = y + (tag.height() + FAN_ROW_GAP) * *line as f32;
            tag.paint(&painter, pos2(left + x, at));
        }
    }

    // The menu "⋯", over the card's surface.
    let trigger = ui
        .interact(more, id.with(("menu", curve.id())), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let which = MenuOf::Row(curve.id().to_owned());
    let open = menus.open.as_ref().is_some_and(|(of, _)| *of == which);
    state.focus.stop(
        ui,
        &trigger,
        menu::trigger_ring(open, Ring::around(more, look::RADIUS)),
    );
    Told::button(&state.speech.curve_menu(curve.name()))
        .expanded(open)
        .popup(egui::accesskit::HasPopup::Menu)
        .on(ui, &trigger);
    if trigger.hovered() || open {
        painter.rect_filled(snapped(ui, more), radius(look::RADIUS), palette.bg_sunken);
    }
    icons::paint(
        ui,
        Icon::More,
        Rect::from_center_size(more.center(), vec2(MORE_GLYPH, MORE_GLYPH)),
        if trigger.hovered() || open {
            palette.ink
        } else {
            palette.ink_faint
        },
    );
    match menu::opening(ui, &trigger, open) {
        Some(Opening::Pressed) if open => *menus.open = None,
        Some(Opening::Pressed) => *menus.open = Some((which.clone(), Menu::pressed())),
        Some(Opening::Keyed) => *menus.open = Some((which.clone(), Menu::keyed())),
        None => {}
    }
    if let Some((of, kept)) = menus.open.as_mut()
        && *of == which
    {
        let refused = (menus.delete_refused)(curve.id());
        let parts = row_menu(menus.copy_refused, refused.as_deref(), words);
        let shown = menu::show(
            ui,
            id.with(("card menu", curve.id())),
            more,
            &trigger,
            &parts,
            menu_spec(ui.ctx().content_rect()),
            kept,
            palette,
            &mut state.focus,
        );
        if let Some(at) = shown.chosen {
            asked = row_chosen(at, curve.id());
        }
        if shown.closed {
            *menus.open = None;
        }
    }
    if activated(ui, &response, false) {
        asked = Some(Asked::Choose(curve.id().to_owned()));
    }
    asked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn curve(json: serde_json::Value) -> CurveDef {
        serde_json::from_value(json).expect("a curve")
    }

    /// A graph is drawn by its points on an axis to a hundred per cent, in
    /// revolutions on one to the highest it asks for rounded up to 500; a fixed
    /// curve by its one value across; a combination, a sync curve and an auto
    /// curve not at all (ADR-0275).
    #[test]
    fn a_card_draws_the_shape_of_the_kinds_that_have_one() {
        let graph = curve(serde_json::json!({
            "type": "graph", "id": "g", "name": "G", "profile": "p",
            "sensor": "cpu/0/temp/package", "points": [[30, 20], [70, 80]]
        }));
        assert_eq!(
            shape_of(&graph, Some(35.0)),
            Some((vec![[30.0, 20.0], [70.0, 80.0]], 100.0))
        );
        let rpm = curve(serde_json::json!({
            "type": "graph", "id": "r", "name": "R", "profile": "p", "output": "rpm",
            "sensor": "cpu/0/temp/package", "points": [[30, 600], [70, 1720]]
        }));
        assert_eq!(
            shape_of(&rpm, Some(900.0)).map(|(_, top)| top),
            Some(2000.0)
        );
        let flat = curve(serde_json::json!({
            "type": "flat", "id": "f", "name": "F", "profile": "p", "percent": 40
        }));
        assert!(shape_of(&flat, Some(40.0)).is_some_and(|(points, _)| points.len() == 2));
        let mix = curve(serde_json::json!({
            "type": "mix", "id": "m", "name": "M", "profile": "p",
            "operation": "max", "curves": ["a", "b"]
        }));
        assert_eq!(shape_of(&mix, None), None);
    }

    /// The dot stands at the sensor's reading and the value now, for a kind
    /// that reads a sensor and has a line; not for a fixed curve, which
    /// reads none, nor without a reading.
    #[test]
    fn the_dot_stands_at_the_reading_and_the_value_now() {
        let graph = curve(serde_json::json!({
            "type": "graph", "id": "g", "name": "G", "profile": "p",
            "sensor": "cpu/0/temp/package", "points": [[30, 20], [70, 80]]
        }));
        let card = |curve, reading, output| Card {
            curve,
            output,
            reading,
            fans: Vec::new(),
            warned: None,
        };
        assert_eq!(
            dot_of(&card(&graph, Some(45.0), Some(42.5))),
            Some([45.0, 42.5])
        );
        assert_eq!(dot_of(&card(&graph, None, None)), None);
        let flat = curve(serde_json::json!({
            "type": "flat", "id": "f", "name": "F", "profile": "p", "percent": 40
        }));
        assert_eq!(dot_of(&card(&flat, None, Some(40.0))), None);
    }

    /// The fans' tags wrap into lines where the card is too narrow for them.
    #[test]
    fn the_fans_tags_wrap() {
        let (places, lines) = fan_places(&[65.08, 87.61, 70.0], 218.0);
        assert_eq!(lines, 2);
        assert_eq!(places[1], (0, 65.08 + FAN_GAP));
        assert_eq!(places[2], (1, 0.0));
        assert_eq!(fan_places(&[], 218.0).1, 0);
    }

    /// On the page "Profile & Kurven" of the made-up machine: the cards hold
    /// the curves of "Leise", the profile that runs - "CPU" followed by the
    /// processor's fan, "Grafikkarte · Abluft" by nothing, "Gehäuse" taken
    /// by the mix "Gehäuse oder Grafik".
    #[cfg(feature = "mock")]
    mod in_the_window {
        use egui::accesskit::Role;
        use egui_kittest::kittest::Queryable;

        use super::*;
        use crate::curves::copying::curves_in;
        use crate::presets::Preset;
        use crate::requests::Reply;
        use crate::testing::{Opening, Widget, Window};

        fn editor() -> Window {
            Opening::default()
                .page("rules/profiles-and-curves")
                .size(1240.0, 1200.0)
                .open()
        }

        /// The curves of the profile shown, in the cards' order: each
        /// identifier and name.
        fn listed(window: &Window) -> Vec<(String, String)> {
            let editor = &window.state.curve_editor;
            let shown = editor.picked.as_deref().unwrap_or("leise");
            curves_in(editor.curves.draft(), Some(shown))
                .iter()
                .map(|curve| (curve.id().to_owned(), curve.name().to_owned()))
                .collect()
        }

        /// A card's button, by its curve's name: a button described by the
        /// sentence of its fans.
        fn card(window: &Window, name: &str) -> Option<Widget> {
            let speech = window.state.speech;
            let none = speech.fans_listed(&[]);
            let some = speech.fans_listed(&["\u{0}"]);
            let (lead, _) = some.split_once('\u{0}').unwrap_or_default();
            window.find_all(Role::Button).into_iter().find(|widget| {
                widget.name == name
                    && widget
                        .description
                        .as_deref()
                        .is_some_and(|said| said == none || said.starts_with(lead))
            })
        }

        fn card_of(window: &Window, name: &str) -> Widget {
            card(window, name).unwrap_or_else(|| panic!("no card {name}: {:#?}", window.spoken()))
        }

        fn name_of(window: &Window, id: &str) -> String {
            listed(window)
                .into_iter()
                .find(|(each, _)| each == id)
                .map_or_else(|| panic!("no curve {id}"), |(_, name)| name)
        }

        fn chosen(window: &Window) -> Option<String> {
            window.state.curve_editor.curves.chosen.clone()
        }

        /// "names every curve it was given": each a button by its name alone.
        #[test]
        fn names_every_curve_it_was_given() {
            let window = editor();
            let curves = listed(&window);
            assert!(curves.len() > 3, "{curves:?}");
            for (_, name) in &curves {
                assert!(
                    card(&window, name).is_some(),
                    "{name}: {:#?}",
                    window.spoken()
                );
            }
        }

        /// "marks the one that is open and no other": current to a screen
        /// reader, and the accent's edge round its card alone.
        #[test]
        fn marks_the_one_that_is_open_and_no_other() {
            let window = editor();
            let open = chosen(&window).expect("a curve on the workbench");
            let current: Vec<String> = listed(&window)
                .iter()
                .filter_map(|(_, name)| card(&window, name))
                .filter(|widget| widget.current)
                .map(|widget| widget.name)
                .collect();
            assert_eq!(current, [name_of(&window, &open)]);
            let accent = window.state.palette().accent;
            let edged: Vec<String> = listed(&window)
                .iter()
                .filter_map(|(_, name)| card(&window, name))
                .filter(|widget| {
                    window.drawn().iter().any(|drawn| {
                        drawn.edge == Some(accent)
                            && (drawn.line - 2.0).abs() < 0.01
                            && widget.rect.expand(1.0).contains_rect(drawn.rect)
                            && drawn.rect.width() > widget.rect.width() - 2.0
                    })
                })
                .map(|widget| widget.name)
                .collect();
            assert_eq!(edged, [name_of(&window, &open)]);
        }

        /// "reports the identifier of the curve that was picked, not its
        /// place".
        #[test]
        fn reports_the_identifier_of_the_curve_that_was_picked_not_its_place() {
            let mut window = editor();
            let name = name_of(&window, "gpu-air");
            let at = card_of(&window, &name).rect.center();
            window.press_at(at);
            assert_eq!(chosen(&window).as_deref(), Some("gpu-air"));
        }

        /// A card takes the keyboard and Enter puts its curve on the workbench,
        /// as a press does; Space does too (ADR-0275).
        #[test]
        fn a_card_with_the_keyboard_opens_its_editor() {
            let mut window = editor();
            let name = name_of(&window, "gpu-air");
            window.get_by_role_and_label(Role::Button, &name).focus();
            window.step();
            window.key(egui::Key::Enter);
            window.run(2);
            assert_eq!(chosen(&window).as_deref(), Some("gpu-air"));
            assert_eq!(window.state.curve_editor.heading_of(), Some(name));
            let other = name_of(&window, "steady-35");
            window.get_by_role_and_label(Role::Button, &other).focus();
            window.step();
            window.key(egui::Key::Space);
            window.run(2);
            assert_eq!(chosen(&window).as_deref(), Some("steady-35"));
        }

        /// "says in a word that a curve is wrong, not only in a colour": the
        /// running check warns about one curve, and its card alone carries
        /// "Gefährlich".
        #[test]
        fn says_in_a_word_that_a_curve_is_wrong_not_only_in_a_colour() {
            let mut window = editor();
            let checked = window
                .asked()
                .into_iter()
                .find(|request| request.method == "config.validate")
                .expect("the running check");
            let at = window
                .state
                .curve_editor
                .curves
                .draft()
                .and_then(|draft| {
                    draft
                        .curves
                        .iter()
                        .position(|curve| curve.id() == "steady-35")
                })
                .expect("the curve");
            window.answer(
                checked.reply,
                &Ok(serde_json::json!({ "ok": true, "issues": [{
                    "path": format!("curves[{at}].points"), "message": "the curve falls",
                    "level": "warn", "code": "curve_falls"
                }] })),
            );
            window.run(2);
            let word = window.state.speech.curve_dangerous();
            let marks: Vec<String> = window
                .find_all(Role::Button)
                .into_iter()
                .filter(|widget| widget.name == word)
                .filter_map(|mark| {
                    listed(&window)
                        .into_iter()
                        .filter_map(|(_, name)| card(&window, &name))
                        .find(|card| card.rect.contains_rect(mark.rect))
                        .map(|card| card.name)
                })
                .collect();
            assert_eq!(marks, [name_of(&window, "steady-35")]);
            assert!(matches!(checked.reply, Reply::CurvesChecked(_)));
        }

        /// "says where the profile has no curve, and still offers the +".
        #[test]
        fn says_where_the_profile_has_no_curve_and_still_offers_the_plus() {
            let mut window = editor();
            let now = window.state.now;
            let empty = window
                .state
                .curve_editor
                .curves
                .add_profile("Leer", None, now)
                .expect("a profile");
            // Its tab pressed.
            crate::pages::curve_editor::show_profile(&mut window.state.curve_editor, &empty);
            window.run(2);
            assert_eq!(listed(&window), Vec::<(String, String)>::new());
            let speech = window.state.speech;
            assert!(
                window.texts().iter().any(|text| text == speech.no_curves()),
                "{:?}",
                window.texts()
            );
            assert!(window.try_find(Role::Button, speech.add_curve()).is_some());
        }

        /// The texts painted in the card of `name`: from its name to the
        /// next card's.
        fn painted_in(window: &Window, name: &str, next: &str) -> Vec<String> {
            let texts = window.texts();
            let from = texts
                .iter()
                .position(|text| text == name)
                .unwrap_or_else(|| panic!("{name} in {texts:?}"));
            let to = texts
                .iter()
                .skip(from + 1)
                .position(|text| text == next)
                .map_or(texts.len(), |at| from + 1 + at);
            texts[from + 1..to].to_vec()
        }

        /// "lists the fans that follow a curve as chips, and kein Lüfter
        /// where none does".
        #[test]
        fn lists_the_fans_that_follow_a_curve_as_chips_and_kein_luefter_where_none_does() {
            let window = editor();
            let curves = listed(&window);
            let names = |id: &str| -> Vec<String> {
                window
                    .state
                    .curve_editor
                    .curves
                    .follows(id)
                    .iter()
                    .map(|control| crate::pages::curve_editor::control_name(&window.model, control))
                    .collect()
            };
            let no_fan = window.state.speech.no_fan();
            for pair in curves.windows(2) {
                let ((id, name), (_, next)) = (&pair[0], &pair[1]);
                let painted = painted_in(&window, name, next);
                let fans = names(id);
                if fans.is_empty() {
                    assert!(
                        painted.iter().any(|text| text == no_fan),
                        "{name}: {painted:?}"
                    );
                } else {
                    assert!(
                        !painted.iter().any(|text| text == no_fan),
                        "{name}: {painted:?}"
                    );
                    let chips: Vec<String> = painted
                        .iter()
                        .filter(|text| fans.contains(text))
                        .cloned()
                        .collect();
                    assert_eq!(chips, fans, "{name}");
                }
            }
            assert!(names("setup-leise-cpu").len() == 1 && names("gpu-air").is_empty());
        }

        /// A card shows its curve's name and kind, its value now in per cent,
        /// its shape drawn small in the accent with a dot where it stands now,
        /// and its fans as chips - and not what it reads from (ADR-0275).
        #[test]
        fn a_card_shows_name_kind_value_shape_with_its_dot_and_the_fans_chips() {
            let window = editor();
            let speech = window.state.speech;
            let name = name_of(&window, "setup-leise-cpu");
            let button = card_of(&window, &name);
            let inside: Vec<crate::testing::Drawn> = window
                .drawn()
                .into_iter()
                .filter(|drawn| button.rect.contains_rect(drawn.rect))
                .collect();
            let texts: Vec<&str> = inside
                .iter()
                .filter_map(|drawn| drawn.text.as_deref())
                .collect();
            assert!(texts.contains(&name.as_str()), "{texts:?}");
            assert!(texts.contains(&speech.curve_kind("graph")), "{texts:?}");
            assert!(texts.contains(&"%"), "{texts:?}");
            let output = {
                let editor = &window.state.curve_editor;
                let listed = curves_in(editor.curves.draft(), Some("leise"));
                let sensors = &window.model.sensors;
                crate::curves::derivations::output_of("setup-leise-cpu", &listed, |id| {
                    crate::curves::derivations::reading_of(id, sensors, &window.model.now).flatten()
                })
            };
            let figure = crate::words::shared::reading(speech.locale(), output, "load");
            assert!(
                output.is_some() && texts.contains(&figure.as_str()),
                "{texts:?}"
            );
            let fan = crate::pages::curve_editor::control_name(
                &window.model,
                &window.state.curve_editor.curves.follows("setup-leise-cpu")[0],
            );
            assert!(texts.contains(&fan.as_str()), "{texts:?}");
            // Not the sensor it reads from.
            assert!(
                !texts.iter().any(|text| text.contains("temp/package")),
                "{texts:?}"
            );
            let palette = window.state.palette();
            assert!(
                inside
                    .iter()
                    .any(|drawn| drawn.text.is_none() && drawn.ink == Some(palette.accent)),
                "the shape in the accent"
            );
            assert!(
                inside
                    .iter()
                    .any(|drawn| drawn.fill == Some(palette.ink) && drawn.rect.width() < 10.0),
                "the dot"
            );
        }

        /// "says a curve without fans once to the eye and once to a screen
        /// reader": the sentence for a screen reader, the word for the eye
        /// hidden from it.
        #[test]
        fn says_a_curve_without_fans_once_to_the_eye_and_once_to_a_screen_reader() {
            let window = editor();
            let speech = window.state.speech;
            let name = name_of(&window, "gpu-air");
            let said = speech.fans_listed(&[]);
            let button = card_of(&window, &name);
            let sentence = window
                .find_all(Role::Label)
                .into_iter()
                .find(|label| label.name == said && button.rect.contains_rect(label.rect));
            assert!(sentence.is_some(), "{:#?}", window.spoken());
            assert!(window.texts().iter().any(|text| text == speech.no_fan()));
            assert!(
                !window
                    .find_all(Role::Label)
                    .iter()
                    .any(|label| label.name == speech.no_fan()),
                "{:#?}",
                window.spoken()
            );
        }

        /// "ties them to the curve's button, so a screen reader hears them
        /// with it" - and the button is named by the curve alone.
        #[test]
        fn ties_them_to_the_curve_s_button_so_a_screen_reader_hears_them_with_it() {
            let window = editor();
            let fan = crate::pages::curve_editor::control_name(
                &window.model,
                &window.state.curve_editor.curves.follows("setup-leise-cpu")[0],
            );
            let name = name_of(&window, "setup-leise-cpu");
            let button = card_of(&window, &name);
            assert_eq!(button.name, name);
            assert_eq!(
                button.description,
                Some(window.state.speech.fans_listed(&[&fan]))
            );
            assert!(button.description.is_some_and(|said| said.contains(&fan)));
        }

        /// The menu of "+", opened.
        fn add_menu_of(window: &mut Window) -> Vec<Widget> {
            let add = window.state.speech.add_curve();
            window.press(Role::Button, add);
            window.find_all(Role::MenuItem)
        }

        /// "offers the templates, the other kinds and a copy from another
        /// profile" - the second entry makes a graph out of "Ausgewogen".
        #[test]
        fn offers_the_templates_the_other_kinds_and_a_copy_from_another_profile() {
            let mut window = editor();
            let speech = window.state.speech;
            let items = add_menu_of(&mut window);
            let words: Vec<&str> = items.iter().map(|item| item.name.as_str()).collect();
            assert!(
                words[0].contains(speech.template_name("leise")),
                "{words:?}"
            );
            assert!(
                words
                    .iter()
                    .any(|word| word.contains(speech.curve_kind("flat")))
            );
            assert!(
                !words
                    .iter()
                    .any(|word| word.contains(speech.curve_kind("graph")))
            );
            assert!(
                words
                    .last()
                    .is_some_and(|word| word.contains(speech.copy_from_profile()))
            );
            assert_eq!(
                add_chosen(1),
                Some(Asked::New(Template::Preset(Preset::Ausgewogen)))
            );
            let before = listed(&window).len();
            window.press_at(items[1].rect.center());
            assert_eq!(window.state.curve_editor.menu, None);
            assert_eq!(listed(&window).len(), before + 1);
            assert!(matches!(
                window.state.curve_editor.curves.curve(),
                Some(CurveDef::Graph { .. })
            ));
        }

        /// "makes a curve of another kind".
        #[test]
        fn makes_a_curve_of_another_kind() {
            let mut window = editor();
            let flat = window.state.speech.curve_kind("flat");
            let items = add_menu_of(&mut window);
            let at = items
                .iter()
                .position(|item| item.name.contains(flat))
                .expect("the fixed duty");
            assert_eq!(add_chosen(at), Some(Asked::Create("flat")));
            let before = listed(&window).len();
            window.press_at(items[at].rect.center());
            assert_eq!(listed(&window).len(), before + 1);
            assert!(matches!(
                window.state.curve_editor.curves.curve(),
                Some(CurveDef::Flat { .. })
            ));
        }

        /// "keeps the copy from another profile reachable and says why it
        /// waits where there is none": the other two profiles taken out.
        #[test]
        fn keeps_the_copy_from_another_profile_reachable_and_says_why_it_waits_where_there_is_none()
        {
            let mut window = editor();
            let now = window.state.now;
            for profile in ["ausgewogen", "leistung"] {
                assert!(
                    window
                        .state
                        .curve_editor
                        .curves
                        .remove_profile(profile, now)
                );
            }
            window.run(2);
            let why = window.state.speech.no_other_profile();
            let items = add_menu_of(&mut window);
            let copy = items.last().expect("the copy").clone();
            assert!(copy.disabled);
            assert_eq!(copy.description.as_deref(), Some(why));
            window.press_at(copy.rect.center());
            assert!(window.state.curve_editor.copying.is_none());
        }

        /// A card's menu, opened.
        fn card_menu_of(window: &mut Window, name: &str) -> Vec<Widget> {
            let menu = window.state.speech.curve_menu(name);
            window.press(Role::Button, &menu);
            window.find_all(Role::MenuItem)
        }

        /// "offers Umbenennen, Duplizieren, In anderes Profil kopieren and
        /// Löschen, for that curve": "Löschen …" asks about that curve.
        #[test]
        fn offers_umbenennen_duplizieren_in_anderes_profil_kopieren_and_loeschen_for_that_curve() {
            let mut window = editor();
            let speech = window.state.speech;
            let name = name_of(&window, "steady-35");
            let items = card_menu_of(&mut window, &name);
            let words: Vec<&str> = items.iter().map(|item| item.name.as_str()).collect();
            assert!(!items[3].disabled);
            assert_eq!(
                words,
                [
                    speech.curve_rename(),
                    speech.duplicate_curve(),
                    speech.copy_to_profile(),
                    speech.curve_delete_ask()
                ]
            );
            window.press_at(items[3].rect.center());
            assert_eq!(
                window
                    .state
                    .curve_editor
                    .deleting_curve
                    .as_ref()
                    .map(CurveDef::id),
                Some("steady-35")
            );
        }

        /// "says why a curve a mix takes cannot be deleted, and asks
        /// nothing".
        #[test]
        fn says_why_a_curve_a_mix_takes_cannot_be_deleted_and_asks_nothing() {
            let mut window = editor();
            let name = name_of(&window, "setup-leise-case");
            let why = window.state.speech.curve_in_mix(&["Gehäuse oder Grafik"]);
            let items = card_menu_of(&mut window, &name);
            let remove = items[3].clone();
            assert!(remove.disabled);
            assert_eq!(remove.description.as_deref(), Some(why.as_str()));
            window.press_at(remove.rect.center());
            assert_eq!(window.state.curve_editor.deleting_curve, None);
            assert!(!window.state.curve_editor.curves.dirty());
        }

        /// "hands the curve over for each of the others": "Umbenennen" puts
        /// it on the workbench, "Duplizieren" makes its copy, "In anderes
        /// Profil kopieren …" opens the dialogue with it.
        #[test]
        fn hands_the_curve_over_for_each_of_the_others() {
            for (at, id) in [(0, "rename"), (1, "duplicate"), (2, "copy to")] {
                assert_eq!(
                    row_chosen(at, "gpu-air"),
                    Some(match id {
                        "rename" => Asked::Rename("gpu-air".to_owned()),
                        "duplicate" => Asked::Duplicate("gpu-air".to_owned()),
                        _ => Asked::CopyTo("gpu-air".to_owned()),
                    })
                );
                let mut window = editor();
                let name = name_of(&window, "gpu-air");
                let before = listed(&window).len();
                let items = card_menu_of(&mut window, &name);
                window.press_at(items[at].rect.center());
                let editor = &window.state.curve_editor;
                match at {
                    0 => assert_eq!(chosen(&window).as_deref(), Some("gpu-air")),
                    1 => {
                        assert_eq!(listed(&window).len(), before + 1);
                        assert_eq!(
                            editor.curves.curve().map(CurveDef::name),
                            Some(window.state.speech.copy_of(&name).as_str())
                        );
                    }
                    _ => assert!(editor.copying.is_some()),
                }
            }
        }
    }
}
