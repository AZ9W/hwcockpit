// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The window while Windows forces its own colours: every page the side bar
//! leads to stays readable.
//!
//! The probes read what the tests' window painted ([`Window::drawn`]): each
//! shape's fill, edge or ink over the fills painted before it under its
//! middle ([`ground`]), each colour as egui blends it. Two colours count as
//! two where a channel differs by an eighth of its range ([`APART`]).
//!
//! The light contrast theme is Windows' "high contrast white", the dark one
//! "high contrast black", each in fixed colours (`look::CONTRAST_WHITE`,
//! `look::CONTRAST_BLACK`); the window looked at "as everybody sees it" is
//! the same window in the light or the dark theme.
//!
//! # What stands for what
//!
//! - **A text** is a painted text; its colour is its letters'
//!   ([`Drawn::ink`]). No plate of `Canvas` stands behind a text in the
//!   mode, so the text is asked against what is painted under it.
//! - **A mark** is a rectangle or a circle filled with a colour of its own,
//!   that holds no text and no glyph painted after it - a dot, a swatch, a
//!   bar, a track, a line - and is no control. Noted where it stood apart
//!   from its ground without an edge in the window as everybody sees it,
//!   it is asked again in the contrast theme by what is painted where it
//!   was: a fill, an edge or a line apart from the ground there - or the
//!   outline in `Highlight` of the chosen one it stands in, which takes the
//!   place of the bar or the tint that said "chosen".
//! - **A control** is what a screen reader is told is a button, a field, a
//!   switch, a tab, a radio, a check box, a list's option or a menu's item
//!   ([`controls_of`]): noted where the rectangle painted on its box
//!   stood apart from its ground by its fill alone, it still has a fill or
//!   an edge apart from its ground in the contrast theme.
//! - **A drawing** is a line, a path, a mesh or a glyph: noted where it
//!   stood apart from its ground, it is asked again by what is painted
//!   where it was.
//! - **The focus**: each of the first [`STOPS`] stops of the Tab key from
//!   the window's start has a line in `Highlight` round or in it that was
//!   not there before the keyboard came - also where it is the chosen one,
//!   whose own outline is `Highlight` as well.
//!
//! A shape is found where it was by its box, within [`NEAR`] points: the
//! window lays out the same in every theme, a line two points wide in place
//! of one and a track's outline a point outside it aside.

use egui::accesskit::Role;
use egui::{Color32, Key, Rect};

use super::{
    Case, Drawn, Opening, Window, command, open_a_curve, open_an_output, pick, the_panel_stands,
};
use crate::components::radio;
use crate::look::{self, System};
use crate::mock::address::{Address, Scenario};

mod marks;

/// The two contrast themes asked: "high contrast white" with the
/// light theme, "high contrast black" with the dark.
const SYSTEMS: [System; 2] = [look::CONTRAST_WHITE, look::CONTRAST_BLACK];

/// How far apart two painted colours have to be in the contrast theme to
/// count as two: an eighth of a channel's range.
const APART: u8 = 32;

/// How far apart they have to be in the window as everybody sees it for a
/// shape to count as seen there: a track in the sunken ground is a few
/// steps off the panel.
const SEEN: u8 = 8;

/// How far a shape's box may stand from where it stood in the other theme
/// and still be the same shape.
const NEAR: f32 = 2.5;

/// How tall the window is made for the colours to be asked of the whole
/// page, what lies below the window's start size as well.
const TALL: f32 = 2400.0;

/// How many stops of the Tab key are asked.
const STOPS: usize = 40;

/// The roles of a control.
const CONTROLS: [Role; 10] = [
    Role::Button,
    Role::TextInput,
    Role::SearchInput,
    Role::ComboBox,
    Role::Tab,
    Role::RadioButton,
    Role::Switch,
    Role::CheckBox,
    Role::ListBoxOption,
    Role::MenuItem,
];

/// Whether two colours stand apart by `by` in a channel.
pub(super) fn apart(one: Color32, other: Color32, by: u8) -> bool {
    let (one, other) = (one.to_array(), other.to_array());
    (0..3).any(|at| one[at].abs_diff(other[at]) >= by)
}

/// `top` painted over the opaque `under`, as egui blends its premultiplied
/// colours.
pub(super) fn over(top: Color32, under: Color32) -> Color32 {
    let keep = 255 - u16::from(top.a());
    let mix = |top: u8, under: u8| {
        let mixed = u16::from(top) + (u16::from(under) * keep + 127) / 255;
        u8::try_from(mixed.min(255)).unwrap_or(u8::MAX)
    };
    Color32::from_rgb(
        mix(top.r(), under.r()),
        mix(top.g(), under.g()),
        mix(top.b(), under.b()),
    )
}

fn area(rect: Rect) -> f32 {
    rect.width().max(0.0) * rect.height().max(0.0)
}

/// The fills the shape at `at` stands on, the nearest first: those painted
/// before it under its middle, each at least as large as it is, down to the
/// first opaque one.
fn layers_under(drawn: &[Drawn], at: usize) -> Vec<usize> {
    let Some(shape) = drawn.get(at) else {
        return Vec::new();
    };
    let point = shape.rect.center();
    let least = area(shape.rect);
    let mut layers = Vec::new();
    for (index, under) in drawn[..at].iter().enumerate().rev() {
        let Some(fill) = under.fill else {
            continue;
        };
        if fill.a() == 0
            || under.picture
            || !under.rect.contains(point)
            || !under.clip.contains(point)
            || area(under.rect) < least
        {
            continue;
        }
        layers.push(index);
        if fill.a() == 255 {
            break;
        }
    }
    layers
}

/// What the shape at `at` stands on: [`layers_under`] painted one over the
/// other on the window's ground `base`.
pub(super) fn ground(drawn: &[Drawn], at: usize, base: Color32) -> Color32 {
    layers_under(drawn, at)
        .iter()
        .rev()
        .filter_map(|index| drawn.get(*index).and_then(|under| under.fill))
        .fold(base, |under, top| over(top, under))
}

/// Whether the shape at `at` lies in the border of a box drawn as two fills,
/// the outer one the border's colour and the inner one its ground - a
/// callout's frame and the bar on its edge: a border not asked of a mark,
/// the mode keeping it in `CanvasText`.
fn in_a_border(drawn: &[Drawn], at: usize) -> bool {
    let (Some(shape), Some(outer)) = (drawn.get(at), layers_under(drawn, at).last().copied())
    else {
        return false;
    };
    let Some(frame) = drawn.get(outer) else {
        return false;
    };
    let point = shape.rect.center();
    drawn[outer + 1..at].iter().any(|inner| {
        inner.fill.is_some_and(|fill| fill.a() == 255)
            && !inner.picture
            && frame.rect.contains_rect(inner.rect)
            && area(inner.rect) >= 0.5 * area(frame.rect)
            && !inner.rect.contains(point)
    })
}

/// Whether two boxes are one box, within `by` points at each edge.
fn near(one: Rect, other: Rect, by: f32) -> bool {
    (one.min - other.min).abs().max_elem() <= by && (one.max - other.max).abs().max_elem() <= by
}

/// Whether a shape can be seen in a window of `size`: at least a point of
/// it inside the box it is cut off at and inside the window.
fn shown(drawn: &Drawn, screen: Rect) -> bool {
    let seen = drawn.rect.intersect(drawn.clip).intersect(screen);
    seen.width() >= 0.99 && seen.height() >= 0.99
}

/// What a shape is, for finding it in the other theme: a text, a
/// rectangle or circle with a fill, a picture, or a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Text,
    Filled,
    Picture,
    Line,
}

fn kind(drawn: &Drawn) -> Kind {
    if drawn.text.is_some() {
        Kind::Text
    } else if drawn.picture {
        Kind::Picture
    } else if drawn.fill.is_some() {
        Kind::Filled
    } else {
        Kind::Line
    }
}

/// The colour a shape shows itself by, over its ground: its fill (a
/// picture's tint), else its ink.
fn colour_of(drawn: &Drawn) -> Option<Color32> {
    match kind(drawn) {
        Kind::Filled | Kind::Picture => drawn.fill,
        Kind::Text | Kind::Line => drawn.ink,
    }
}

/// One look at a window: what it painted, what each shape stands on, and
/// the window's box.
struct Look {
    drawn: Vec<Drawn>,
    grounds: Vec<Color32>,
    screen: Rect,
}

impl Look {
    fn of(window: &Window) -> Self {
        let drawn = window.drawn();
        let base = window.state.ground_palette().bg;
        let grounds = (0..drawn.len())
            .map(|at| ground(&drawn, at, base))
            .collect();
        Self {
            drawn,
            grounds,
            screen: Rect::from_min_size(egui::Pos2::ZERO, window.size()),
        }
    }

    fn ground(&self, at: usize) -> Color32 {
        self.grounds
            .get(at)
            .copied()
            .unwrap_or(Color32::TRANSPARENT)
    }

    /// Whether anything painted where `rect` is stands apart from its
    /// ground by its fill, its edge or its line - or an outline in
    /// `highlight` holds it, the mark of the chosen one; with `within`, one
    /// that stands inside it as well, the chosen row's button whose box is
    /// its name.
    fn stands_at(&self, rect: Rect, highlight: Color32, within: bool) -> bool {
        self.drawn.iter().enumerate().any(|(at, each)| {
            if !shown(each, self.screen) {
                return false;
            }
            let ground = self.ground(at);
            let by = |colour: Option<Color32>| {
                colour.is_some_and(|colour| apart(over(colour, ground), ground, APART))
            };
            let chosen = each.edge == Some(highlight)
                && (each.rect.contains_rect(rect) || (within && rect.contains_rect(each.rect)));
            (alike(each, rect) && (by(colour_of(each)) || by(each.edge))) || chosen
        })
    }
}

/// Whether a shape stands where `rect` stood: the same box within [`NEAR`],
/// or for a line or a glyph a box no more than 24 points larger or smaller
/// whose middle is no more than 8 away - a stroke two points wide in place
/// of a ring's 18, along an arc whose box it moves.
fn alike(drawn: &Drawn, rect: Rect) -> bool {
    near(drawn.rect, rect, NEAR)
        || (matches!(kind(drawn), Kind::Line | Kind::Picture)
            && (drawn.rect.center() - rect.center()).length() <= 8.0
            && (drawn.rect.size() - rect.size()).abs().max_elem() <= 24.0)
}

/// What one look at a page in a contrast theme found, each as a line to
/// read.
#[derive(Debug, Default)]
struct Found {
    /// How many of each were asked, so that a page nothing was asked of
    /// fails.
    asked: [usize; 4],
    texts: Vec<String>,
    marks: Vec<String>,
    controls: Vec<String>,
    drawings: Vec<String>,
    /// Colours of the window's own, which the mode would not paint.
    foreign: Vec<String>,
}

fn named(drawn: &Drawn) -> String {
    format!(
        "{} at {:.1},{:.1} {:.1}x{:.1}",
        drawn.text.as_deref().unwrap_or("a shape"),
        drawn.rect.min.x,
        drawn.rect.min.y,
        drawn.rect.width(),
        drawn.rect.height()
    )
}

/// Every whole colour painted in the contrast theme that is no system
/// colour, nor one at the opacity a switched-off control keeps (0.45,
/// `components/bar_button.rs` and `components/choice.rs`): the mode makes
/// every ground `Canvas` and every text and border a system colour and
/// leaves the opacity, so a mix of two colours, a tint of the window's own,
/// is what it never paints. Nothing replaces a colour here, and a mix
/// left in the drawing code is a shape the forced palette would have drawn
/// otherwise.
fn foreign(forced: &Look, system: System) -> Vec<String> {
    let system_colours = [
        system.canvas,
        system.canvas_text,
        system.link_text,
        system.gray_text,
        system.highlight,
        system.highlight_text,
        system.button_face,
        system.button_text,
    ];
    let mut found = Vec::new();
    for (at, shape) in forced.drawn.iter().enumerate() {
        if !shown(shape, forced.screen) {
            continue;
        }
        let ground = forced.ground(at);
        for colour in [colour_of(shape), shape.edge, shape.ink]
            .into_iter()
            .flatten()
        {
            let faded = |of: &Color32| {
                let mixed = look::mix_srgb(*of, 0.45, ground).to_array();
                (0..3).all(|channel| mixed[channel].abs_diff(colour.to_array()[channel]) <= 2)
            };
            if colour.a() == 255
                && !system_colours.contains(&colour)
                && !system_colours.iter().any(faded)
            {
                found.push(format!("{}: {:?}", named(shape), colour.to_array()));
            }
        }
    }
    found
}

/// The window looked at as everybody sees it and in the contrast theme: what
/// stood apart in the first and does not in the second, `controls` the boxes
/// of the controls a screen reader is told of in the first.
fn compared(seen: &Look, forced: &Look, controls: &[Rect], system: System) -> Found {
    let mut found = Found {
        foreign: foreign(forced, system),
        ..Found::default()
    };

    // Text, by its letters against what it stands on.
    for (at, text) in forced.drawn.iter().enumerate() {
        let (Some(words), Some(ink)) = (&text.text, text.ink) else {
            continue;
        };
        if words.trim().is_empty() || !shown(text, forced.screen) {
            continue;
        }
        found.asked[0] += 1;
        let ground = forced.ground(at);
        if !apart(over(ink, ground), ground, APART) {
            found.texts.push(format!(
                "{}: {:?} on {:?}",
                named(text),
                ink.to_array(),
                ground.to_array()
            ));
        }
    }

    for (at, shape) in seen.drawn.iter().enumerate() {
        if !shown(shape, seen.screen) {
            continue;
        }
        let Some(colour) = colour_of(shape) else {
            continue;
        };
        let ground = seen.ground(at);
        // A wash - a fill under a whole colour - is a drawing's, asked at
        // the eighth a drawing's colours are.
        let least = if colour.a() < 255 { APART } else { SEEN };
        let stood = apart(over(colour, ground), ground, least);
        let edged = shape
            .edge
            .is_some_and(|edge| apart(over(edge, ground), ground, SEEN));
        match kind(shape) {
            Kind::Text => {}
            Kind::Filled => {
                if !stood || edged {
                    continue;
                }
                // A row a screen reader is told is a button, whose box holds
                // framed parts of its own - a tag, a field -, is a row's
                // ground and not the button's: the button is its name, the
                // row round it (the outputs' rows).
                let framed = seen.drawn[at + 1..].iter().any(|later| {
                    kind(later) == Kind::Filled
                        && later.edge.is_some()
                        && shape.rect.contains_rect(later.rect)
                        && !near(later.rect, shape.rect, NEAR)
                });
                if framed {
                    continue;
                }
                if controls
                    .iter()
                    .any(|control| near(*control, shape.rect, NEAR))
                {
                    found.asked[2] += 1;
                    if !forced.stands_at(shape.rect, system.highlight, true) {
                        found.controls.push(named(shape));
                    }
                    continue;
                }
                // A box with words or a glyph on it is a card, a row or a
                // button's ground, not a mark.
                let holds = seen.drawn[at + 1..].iter().any(|later| {
                    matches!(kind(later), Kind::Text | Kind::Picture)
                        && shape.rect.contains(later.rect.center())
                });
                if holds || in_a_border(&seen.drawn, at) {
                    continue;
                }
                found.asked[1] += 1;
                if !forced.stands_at(shape.rect, system.highlight, false) {
                    found.marks.push(format!(
                        "{}: {:?} on {:?}",
                        named(shape),
                        colour.to_array(),
                        ground.to_array()
                    ));
                }
            }
            Kind::Picture | Kind::Line => {
                if !apart(over(colour, ground), ground, APART) {
                    continue;
                }
                found.asked[3] += 1;
                if !forced.stands_at(shape.rect, system.highlight, false) {
                    found.drawings.push(named(shape));
                }
            }
        }
    }
    found
}

/// The boxes of the controls a screen reader is told of.
fn controls_of(window: &Window) -> Vec<Rect> {
    window
        .widgets()
        .into_iter()
        .filter(|widget| CONTROLS.contains(&widget.role) && widget.rect.is_positive())
        .map(|widget| widget.rect)
        .collect()
}

/// The lines painted round or in a box that stand apart from their ground,
/// an edge, a stroke or a ring, each by its box rounded to a tenth and its
/// colour: what marks the stop that has the keyboard.
fn lines_round(look: &Look, rect: Rect) -> Vec<([i32; 4], [u8; 4])> {
    let reach = rect.expand(6.0);
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a window's coordinates in tenths"
    )]
    let tenths = |value: f32| (value * 10.0).round() as i32;
    let mut lines = Vec::new();
    for (at, each) in look.drawn.iter().enumerate() {
        if each.text.is_some() || !shown(each, look.screen) || !each.rect.intersects(reach) {
            continue;
        }
        let Some(colour) = each.edge.or(each.ink) else {
            continue;
        };
        let ground = look.ground(at);
        if apart(over(colour, ground), ground, APART) {
            lines.push((
                [
                    tenths(each.rect.min.x),
                    tenths(each.rect.min.y),
                    tenths(each.rect.max.x),
                    tenths(each.rect.max.y),
                ],
                colour.to_array(),
            ));
        }
    }
    lines
}

/// The first [`STOPS`] stops of the Tab key from the window's start, each
/// asked whether a line stands round or in it that did not stand there in
/// the frame before the keyboard came to it; says how many were asked and
/// those that looked the same.
fn unseen_stops(window: &mut Window) -> (usize, Vec<String>) {
    let mut unseen = Vec::new();
    let mut stops = 0;
    let mut previous = window.focused();
    let mut before = Look::of(window);
    for _ in 0..STOPS {
        window.key(Key::Tab);
        let Some(mut stop) = window.focused() else {
            break;
        };
        if previous.as_ref() == Some(&stop) {
            break;
        }
        stops += 1;
        let mut now = Look::of(window);
        let new = |now: &Look, stop: &crate::testing::Widget| {
            let without = lines_round(&before, stop.rect);
            lines_round(now, stop.rect)
                .into_iter()
                .any(|line| !without.contains(&line))
        };
        if !new(&now, &stop) {
            // A stop outside the part of the page in sight is scrolled
            // there in the frame after (`Focus::mark`), its ring with it.
            window.step();
            if let Some(scrolled) = window.focused() {
                stop = scrolled;
            }
            now = Look::of(window);
            if !new(&now, &stop) {
                unseen.push(format!(
                    "{:?} {:?}: {:?}",
                    stop.role,
                    stop.name,
                    lines_round(&now, stop.rect)
                ));
            }
        }
        previous = Some(stop);
        before = now;
    }
    (stops, unseen)
}

/// `<page>: text, marks, controls, drawings and the focus stay visible`, in
/// one contrast theme.
fn stays_visible(case: &Case, system: System) {
    let mut before = case.open_in(Opening {
        dark: system.dark(),
        ..Opening::default()
    });
    let mut after = case.open_in(Opening::default().forced(system));
    let theme = if system.dark() { "black" } else { "white" };
    // The whole page is asked, what lies below the window as well: the
    // window is made as tall as the pages are.
    before.resize(1240.0, TALL);
    after.resize(1240.0, TALL);
    let found = compared(
        &Look::of(&before),
        &Look::of(&after),
        &controls_of(&before),
        system,
    );
    after.resize(1240.0, 760.0);
    assert!(
        found.asked[0] > 0,
        "{} ({theme}): lines of text asked",
        case.name
    );
    assert!(
        found.asked[1] + found.asked[2] + found.asked[3] > 0,
        "{} ({theme}): marks, controls and drawings asked",
        case.name
    );
    let (stops, unseen) = unseen_stops(&mut after);
    assert!(
        stops > 5,
        "{} ({theme}): stops of the Tab key asked",
        case.name
    );
    let faults = [
        ("text the colour of its ground", &found.texts),
        ("marks that became their ground", &found.marks),
        ("controls that lost their box", &found.controls),
        ("drawings that became their ground", &found.drawings),
        ("colours the mode does not paint", &found.foreign),
        (
            "stops that look the same with the keyboard as without",
            &unseen,
        ),
    ];
    let said: Vec<String> = faults
        .iter()
        .filter(|(_, lines)| !lines.is_empty())
        .map(|(what, lines)| format!("{what}: {lines:#?}"))
        .collect();
    assert!(said.is_empty(), "{} ({theme}): {said:#?}", case.name);
}

/// A test of a case in each contrast theme: white over the light theme,
/// black over the dark.
macro_rules! in_both {
    ($white:ident, $black:ident, $case:expr) => {
        #[test]
        fn $white() {
            stays_visible(&$case, look::CONTRAST_WHITE);
        }

        #[test]
        fn $black() {
            stays_visible(&$case, look::CONTRAST_BLACK);
        }
    };
}

in_both!(
    the_overview_stays_visible_in_high_contrast_white,
    the_overview_stays_visible_in_high_contrast_black,
    Case::page("the overview", "overview")
);
in_both!(
    the_sensors_page_stays_visible_in_high_contrast_white,
    the_sensors_page_stays_visible_in_high_contrast_black,
    Case::page("the sensors page", "sensors")
);
in_both!(
    the_events_page_stays_visible_in_high_contrast_white,
    the_events_page_stays_visible_in_high_contrast_black,
    Case::page("the events page", "events")
);
in_both!(
    the_processor_page_stays_visible_in_high_contrast_white,
    the_processor_page_stays_visible_in_high_contrast_black,
    Case::page("the processor page", "hardware/cpu")
);
in_both!(
    the_graphics_page_stays_visible_in_high_contrast_white,
    the_graphics_page_stays_visible_in_high_contrast_black,
    Case::page("the graphics page", "hardware/gpu/0")
);
in_both!(
    the_memory_page_stays_visible_in_high_contrast_white,
    the_memory_page_stays_visible_in_high_contrast_black,
    Case::page("the memory page", "hardware/memory")
);
in_both!(
    the_drives_page_stays_visible_in_high_contrast_white,
    the_drives_page_stays_visible_in_high_contrast_black,
    Case::page("the drives page", "hardware/drives")
);
in_both!(
    the_network_page_stays_visible_in_high_contrast_white,
    the_network_page_stays_visible_in_high_contrast_black,
    Case::page("the network page", "hardware/network")
);
in_both!(
    the_profiles_and_curves_page_stays_visible_in_high_contrast_white,
    the_profiles_and_curves_page_stays_visible_in_high_contrast_black,
    Case::page("the profiles and curves page", "rules/profiles-and-curves")
);
in_both!(
    the_outputs_page_stays_visible_in_high_contrast_white,
    the_outputs_page_stays_visible_in_high_contrast_black,
    Case::page("the outputs' page", "rules/outputs")
);
in_both!(
    the_control_page_with_an_output_open_stays_visible_in_high_contrast_white,
    the_control_page_with_an_output_open_stays_visible_in_high_contrast_black,
    Case {
        ready: open_an_output,
        height: 1600.0,
        ..Case::page("the control page with an output open", "rules/outputs")
    }
);
in_both!(
    the_service_s_page_stays_visible_in_high_contrast_white,
    the_service_s_page_stays_visible_in_high_contrast_black,
    Case::page("the service's page", "system/service")
);
in_both!(
    the_log_page_stays_visible_in_high_contrast_white,
    the_log_page_stays_visible_in_high_contrast_black,
    Case::page("the log page", "system/logs")
);
in_both!(
    the_settings_page_stays_visible_in_high_contrast_white,
    the_settings_page_stays_visible_in_high_contrast_black,
    Case::page("the settings page", "settings")
);
in_both!(
    the_info_page_stays_visible_in_high_contrast_white,
    the_info_page_stays_visible_in_high_contrast_black,
    Case::page("the info page", "system/info")
);
in_both!(
    the_curve_editor_with_a_curve_open_stays_visible_in_high_contrast_white,
    the_curve_editor_with_a_curve_open_stays_visible_in_high_contrast_black,
    Case {
        ready: open_a_curve,
        ..Case::page(
            "the curve editor with a curve open",
            "rules/profiles-and-curves",
        )
    }
);
// The battery in the band (ADR-0276): its label a link, its bar, "Kritisch"
// and the time left (`--mock-battery=critical`).
in_both!(
    the_overview_with_a_battery_stays_visible_in_high_contrast_white,
    the_overview_with_a_battery_stays_visible_in_high_contrast_black,
    Case {
        address: Address {
            battery: crate::mock::address::BatteryWord::Critical,
            ..Address::PLAIN
        },
        ..Case::page("the overview with a battery", "overview")
    }
);

/// The states beyond the pages the sweep opens where the drawing code mixed
/// a tint of its own: each paints only the mode's colours ([`foreign`]) in
/// both contrast themes, its text apart from what it stands on.
fn paints_only_the_mode_s_colours(case: &Case) {
    for system in SYSTEMS {
        let theme = if system.dark() { "black" } else { "white" };
        let mut window = case.open_in(Opening::default().forced(system));
        window.resize(1240.0, case.height.max(760.0));
        let look = Look::of(&window);
        let found = foreign(&look, system);
        assert!(found.is_empty(), "{} ({theme}): {found:#?}", case.name);
    }
}

/// The setup opened from the palette, at its first step.
fn the_setup(window: &mut Window) {
    command(window, "Einrichtung", "Einrichtung");
}

/// The setup at its second step, the outputs' calibration.
fn the_setup_s_second_step(window: &mut Window) {
    the_setup(window);
    window.press(Role::Button, "Weiter");
    let _ = window.answer_from_mock();
}

/// The setup at its third step, the presets (`the_setup_s_third_step` of
/// the sweeps).
fn the_setup_s_third_step(window: &mut Window) {
    the_setup_s_second_step(window);
    for _ in 0..12 {
        if window.try_find(Role::Button, "Überspringen").is_none() {
            break;
        }
        window.press(Role::Button, "Überspringen");
        let _ = window.answer_from_mock();
    }
    window.press(Role::Button, "Weiter");
    let _ = window.answer_from_mock();
    assert!(
        window
            .texts()
            .iter()
            .any(|text| text == "Wie soll dein Rechner klingen?")
    );
}

#[test]
fn an_emergency_paints_its_band_tag_and_light_in_the_mode_s_colours() {
    paints_only_the_mode_s_colours(&Case {
        address: Address {
            scenario: Scenario::Emergency,
            ..Address::PLAIN
        },
        ..Case::page("the overview in an emergency", "overview")
    });
}

#[test]
fn the_processor_at_its_throttling_point_paints_its_tag_in_the_mode_s_colours() {
    paints_only_the_mode_s_colours(&Case {
        address: Address {
            scenario: Scenario::Throttling,
            ..Address::PLAIN
        },
        ..Case::page("the processor page at the throttling point", "hardware/cpu")
    });
}

#[test]
fn the_connection_panel_paints_its_button_in_the_mode_s_colours() {
    paints_only_the_mode_s_colours(&Case {
        address: Address {
            scenario: Scenario::Offline,
            ..Address::PLAIN
        },
        seconds: 8,
        ready: the_panel_stands,
        ..Case::page("the connection panel", "overview")
    });
}

#[test]
fn a_picked_sensor_s_row_is_painted_in_the_mode_s_colours() {
    paints_only_the_mode_s_colours(&Case {
        ready: |window| pick(window, "CPUTIN"),
        height: 1200.0,
        ..Case::page("the sensors page with a sensor picked", "sensors")
    });
}

#[test]
fn the_setup_paints_its_steps_and_buttons_in_the_mode_s_colours() {
    paints_only_the_mode_s_colours(&Case {
        ready: the_setup,
        height: 2000.0,
        ..Case::page("the setup's first step", "overview")
    });
}

#[test]
fn the_setup_s_second_step_paints_its_rows_in_the_mode_s_colours() {
    paints_only_the_mode_s_colours(&Case {
        ready: the_setup_s_second_step,
        height: 2000.0,
        ..Case::page("the setup's second step", "overview")
    });
}

#[test]
fn the_setup_s_presets_paint_their_ground_and_tag_in_the_mode_s_colours() {
    paints_only_the_mode_s_colours(&Case {
        ready: the_setup_s_third_step,
        height: 2000.0,
        ..Case::page("the setup's third step", "overview")
    });
}

/// Each radio button as it is drawn in the mode (`components/radio.rs`): its
/// ground 13 points across and as each shape at its middle, by colour - the
/// ground and the ring, and the dot where it is checked. Measured on
/// 2026-11-08 in a contrast theme: on `Canvas`, the ring in `CanvasText`,
/// checked ring and dot in `Highlight`, switched off the ring in
/// `GrayText`.
fn radios_in(window: &Window, within: Rect) -> Vec<Vec<(Option<Color32>, Option<Color32>)>> {
    let drawn = window.drawn();
    let shown = |colour: Option<Color32>| colour.filter(|colour| colour.a() > 0);
    drawn
        .iter()
        .filter(|shape| {
            kind(shape) == Kind::Filled
                && within.contains_rect(shape.rect)
                && shown(shape.fill).is_some()
                && (shape.rect.width() - radio::SIZE).abs() < 0.6
                && (shape.rect.height() - radio::SIZE).abs() < 0.6
        })
        .map(|ground| {
            drawn
                .iter()
                .filter(|shape| {
                    (shape.rect.center() - ground.rect.center()).length() < 0.01
                        && shape.rect.width() <= radio::SIZE + 0.6
                        && shape.text.is_none()
                })
                .map(|shape| (shown(shape.fill), shown(shape.ink)))
                .collect::<Vec<_>>()
        })
        // A ground with a ring at its middle: not the 13 points of
        // something else.
        .filter(|parts| parts.iter().any(|(_, ink)| ink.is_some()))
        .collect()
}

#[test]
fn the_radio_is_drawn_in_the_mode_s_colours() {
    for system in SYSTEMS {
        // The dialogue "Neues Profil": its first radio checked, the second
        // not.
        let mut window = Opening::default()
            .forced(system)
            .page("rules/profiles-and-curves")
            .size(1240.0, 760.0)
            .open();
        let _ = window.answer_from_mock();
        window.run(2);
        let new = window.state.speech.new_profile();
        window.press(Role::Button, new);
        window.run(2);
        let dialog = window.find(Role::Dialog, new).rect;
        assert_eq!(
            radios_in(&window, dialog),
            [
                vec![
                    (Some(system.canvas), None),
                    (None, Some(system.highlight)),
                    (Some(system.highlight), None),
                ],
                vec![
                    (Some(system.canvas), None),
                    (None, Some(system.canvas_text))
                ],
            ],
            "{system:?}"
        );
        // The saved copies: the damaged one switched off, its ring in
        // `GrayText`.
        let mut window = Opening::default()
            .forced(system)
            .address(Address {
                rights: crate::mock::address::RightsWord::Manage,
                ..Address::PLAIN
            })
            .page("settings")
            .size(1240.0, 760.0)
            .open();
        let _ = window.answer_from_mock();
        window.state.backups.show(&mut window.state.requests);
        let _ = window.answer_from_mock();
        window.run(2);
        let rings: Vec<Option<Color32>> = radios_in(&window, Rect::EVERYTHING)
            .into_iter()
            .map(|parts| parts.iter().find_map(|(_, ink)| *ink))
            .collect();
        assert_eq!(rings.last(), Some(&Some(system.gray_text)), "{rings:?}");
        assert!(
            rings[..rings.len() - 1]
                .iter()
                .all(|ring| *ring == Some(system.canvas_text)),
            "{rings:?}"
        );
    }
}

/// The probe's counter-check: the overview with every colour of the
/// contrast theme turned to its ground, as a mode would leave it that
/// forced every colour to `Canvas` - the text, the marks and the drawings
/// that stood apart are each found gone.
#[test]
fn the_probe_does_see_a_page_whose_colours_all_became_their_ground() {
    let case = Case::page("the overview", "overview");
    let system = look::CONTRAST_BLACK;
    let before = case.open_in(Opening {
        dark: true,
        ..Opening::default()
    });
    let after = case.open_in(Opening::default().forced(system));
    let mut forced = Look::of(&after);
    for shape in &mut forced.drawn {
        let canvas = |colour: Color32| Color32::from_rgba_premultiplied(0, 0, 0, colour.a());
        shape.fill = shape.fill.map(canvas);
        shape.edge = shape.edge.map(canvas);
        shape.ink = shape.ink.map(canvas);
    }
    forced.grounds = vec![system.canvas; forced.drawn.len()];
    let found = compared(&Look::of(&before), &forced, &controls_of(&before), system);
    assert!(!found.texts.is_empty(), "texts");
    assert!(!found.marks.is_empty(), "marks");
    assert!(!found.drawings.is_empty(), "drawings");
}
