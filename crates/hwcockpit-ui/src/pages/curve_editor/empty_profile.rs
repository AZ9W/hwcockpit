// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! An empty profile beside the cards on the left (ADR-0193; ADR-0275): nothing
//! stands on the workbench, so the offers take the editor's place.
//!
//! **Its head** says so and what a curve is for: that every fan stays with the
//! BIOS, or, on a machine with no output that can be driven - none at all, or
//! none but those this build only reads -, that there is no fan to control on
//! it (decided on 2026-11-21). **Under it the offers, as cards in a grid**
//! ([`grid`]): one per template of "Neue Kurve" - its name, its shape drawn
//! small from the template's points in the accent on a faint axis, and what it
//! is in a line -, the one the setup recommends accented, on a tinted ground
//! with the chosen card's edge (`card.rs`); "Fest anlegen", which follows no
//! temperature, its shape a level line at the duty a fixed curve starts at; and
//! the copy from another profile, its edge dashed and without a shape, switched
//! off where there is no other profile and where no other profile has a curve,
//! saying why in its tip as a switched-off button does (decided on 2026-11-21).
//! Three cards a row where each is at least 180 px wide, else two, else one, 8
//! px apart as the overview's outputs. A card is a button: it takes the
//! keyboard with the window's ring, Enter and Space press it, and it lights
//! under the pointer. The page makes what is asked ([`Offered`]). The cards are
//! drawn as the curves' cards and the custom sensors' are, one family
//! (`card.rs`).
//!
//! **Beside the grid, "Hier regelbar"** ([`outputs`]): every output this
//! machine has, by its name, with what it does now - its speed, else the
//! duty written, and "beim BIOS" where nothing drives it, in the words of
//! the page "Ausgänge" ([`doing_now`]) -, or, on a machine that reports
//! none, that curves can be made and looked at against a sensor and drive
//! nothing here. An output this build only reads, or one that waits, has a
//! tag beside its name in the words and the look of the page "Ausgänge",
//! its reason in the tag's tip; one that is driven has none (decided on
//! 2026-11-21). A third of the room from 900 px of room - the width from
//! which the page "Ausgänge" sets its lanes abreast (`ABREAST_FROM`) -, and
//! under the grid in a narrower room ([`laid`]).
//!
//! To a screen reader (`shell/access.rs`) the cards are a group
//! `NEW_FROM_TEMPLATE`, each a button named by its name and described by
//! its line; the copy, while it is switched off, by why.

use egui::{CursorIcon, Id, Painter, Pos2, Rect, Sense, Ui, pos2, vec2};
use hwcockpit_config::CurveDef;

use super::card::{
    self, CARD_GAP, CARD_PAD, Look, PART_GAP, SHAPE_FROM, SHAPE_HEIGHT, SHAPE_TO, faded,
};
use crate::components::clipped::Clipped;
use crate::components::panel;
use crate::components::tag::Tag;
use crate::components::tip::Side;
use crate::curves::making::{TEMPLATES, Template, blank, template_shape};
use crate::look::{self, Palette, size};
use crate::pages::control::ABREAST_FROM;
use crate::presets::RECOMMENDED;
use crate::shell::State;
use crate::shell::access::Told;
use crate::shell::focus::{Ring, activated};
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::words::Words;

/// The gap between the head's two sentences (4 px).
const HEAD_GAP: f32 = look::SPACE[1];

/// The most cards a row of offers holds.
const CARDS_MOST: usize = 3;

/// The gap between two outputs in "Hier regelbar" (8 px).
const OUTPUT_GAP: f32 = look::SPACE[3];

/// The gap between an output's name and its tag (6 px), as between the
/// name and the role's tag in a row of the page "Ausgänge".
const TAG_GAP: f32 = look::SPACE[2];

/// What an offer asks the page to make.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Offered {
    Template(Template),
    /// A fixed duty.
    Flat,
    /// "Kurve aus anderem Profil kopieren …".
    Copy,
}

/// An output as "Hier regelbar" lists it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Controllable {
    /// What it is called on screen.
    pub(crate) name: String,
    /// What it does now ([`doing_now`]); empty where nothing is known yet.
    pub(crate) now: String,
    /// Whether HardwareCockpit may write it (`ControlInfo::writable`).
    pub(crate) writable: bool,
    /// The tag beside its name and the sentence in its tip, where it is
    /// only read or waits; none where it is driven.
    pub(crate) tag: Option<(&'static str, String)>,
}

/// What the empty profile is handed besides its place.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Empty<'a> {
    /// The profile shown, which has no curve.
    pub(crate) shown: &'a super::profile_tabs::ProfileOffer,
    /// Why there is nothing to copy a curve from - no other profile, or
    /// none with a curve -, where that is so.
    pub(crate) copy_refused: Option<&'a str>,
    /// The outputs of this machine; none before the layout came.
    pub(crate) outputs: Option<&'a [Controllable]>,
}

/// Whether the machine has an output a curve could drive: one HardwareCockpit may
/// write, or, before the layout came, as far as anybody knows.
fn any_controllable(outputs: Option<&[Controllable]>) -> bool {
    outputs.is_none_or(|listed| listed.iter().any(|output| output.writable))
}

/// What an output does now, in the words of the page "Ausgänge": its speed
/// off its tachometer, else the duty the frame says is written, and where
/// the frame says nothing drives it, that it is with the BIOS - or its
/// device. `duty` is nothing before a frame has said, `Some(None)` for an
/// output nothing drives (`Reading::duty_of`).
#[expect(
    clippy::option_option,
    reason = "no frame yet, and an output nothing drives, are two answers"
)]
pub(crate) fn doing_now(
    speed: Option<f64>,
    duty: Option<Option<f64>>,
    control: &str,
    words: &dyn Words,
) -> String {
    let figure = |value: f64, kind: &str| {
        format!(
            "{} {}",
            words.reading(Some(value), kind),
            words.unit(kind, Some(value))
        )
    };
    let mut said = Vec::new();
    if let Some(rpm) = speed {
        said.push(figure(rpm, "speed"));
    } else if let Some(Some(duty)) = duty {
        said.push(figure(duty, "load"));
    }
    if duty == Some(None) {
        said.push(words.output_left(control));
    }
    said.join(" · ")
}

/// Where the offers and the outputs stand across a room from `left`,
/// `width` wide.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Laid {
    /// The grid's left edge and width.
    grid: (f32, f32),
    /// The panel's left edge and width.
    panel: (f32, f32),
    /// Whether the panel stands beside the grid rather than under it.
    beside: bool,
}

/// From [`ABREAST_FROM`] of room the panel takes a third of it on the
/// right and the grid the rest; below it both take the whole room, the
/// panel under the grid.
fn laid(left: f32, width: f32) -> Laid {
    if width >= ABREAST_FROM {
        let panel = (width - look::GAP) / 3.0;
        let grid = width - look::GAP - panel;
        Laid {
            grid: (left, grid),
            panel: (left + grid + look::GAP, panel),
            beside: true,
        }
    } else {
        Laid {
            grid: (left, width),
            panel: (left, width),
            beside: false,
        }
    }
}

/// One card of the grid: what it offers and what it shows.
struct Card {
    offered: Offered,
    /// Its name, which names the button.
    name: String,
    /// What it is, in a line; none for the copy.
    line: Option<String>,
    /// Its shape as degrees and per cent; none for the copy.
    shape: Option<Vec<[f32; 2]>>,
    /// The setup's recommended template.
    accented: bool,
    /// Switched off: the copy, where there is no other profile or none
    /// with a curve.
    off: bool,
    /// What a screen reader is told beyond its name; for a card switched
    /// off, why, which its tip says as well.
    described: Option<String>,
}

/// The duty a fixed curve starts at (`blank`), which its card draws as a
/// level line.
fn flat_level() -> Option<f32> {
    match blank("flat", "flat", "", "", None, None)? {
        CurveDef::Flat { percent, .. } => Some(percent),
        _ => None,
    }
}

/// The cards in the order they stand: the templates, the fixed duty, the
/// copy - switched off and saying why where `copy_refused` gives a reason.
fn cards(copy_refused: Option<&str>, words: &dyn Words) -> Vec<Card> {
    let mut cards: Vec<Card> = TEMPLATES
        .iter()
        .map(|template| {
            let (points, hysteresis) = template_shape(*template, false);
            let line = words.template_hint(template.word(), f64::from(hysteresis.celsius));
            Card {
                offered: Offered::Template(*template),
                name: words.template_name(template.word()).to_owned(),
                described: Some(line.clone()),
                line: Some(line),
                shape: Some(
                    points
                        .iter()
                        .map(|point| [point.celsius, point.percent])
                        .collect(),
                ),
                accented: *template == Template::Preset(RECOMMENDED),
                off: false,
            }
        })
        .collect();
    let line = words.curve_kind_hint("flat").to_owned();
    cards.push(Card {
        offered: Offered::Flat,
        name: words.new_of_kind("flat"),
        described: Some(line.clone()),
        line: Some(line),
        shape: flat_level().map(|level| vec![[SHAPE_FROM, level], [SHAPE_TO, level]]),
        accented: false,
        off: false,
    });
    cards.push(Card {
        offered: Offered::Copy,
        name: words.copy_curve_from_profile().to_owned(),
        line: None,
        shape: None,
        accented: false,
        off: copy_refused.is_some(),
        described: copy_refused.map(str::to_owned),
    });
    cards
}

/// A card's words broken into lines at its width, and how tall it stands.
struct Measured {
    names: Vec<Text>,
    lines: Vec<Text>,
    height: f32,
}

fn measure(painter: &Painter, card: &Card, width: f32, palette: &Palette) -> Measured {
    let inner = width - 2.0 * (CARD_PAD + 1.0);
    let names = wrapped(
        painter,
        &card.name,
        Face::Semibold,
        size::BODY,
        faded(card.off, palette.ink, palette),
        inner,
        0.0,
    );
    let lines = card.line.as_deref().map_or_else(Vec::new, |line| {
        wrapped(
            painter,
            line,
            Face::Body,
            size::NOTE,
            faded(card.off, palette.ink_dim, palette),
            inner,
            0.0,
        )
    });
    #[expect(clippy::cast_precision_loss, reason = "a few lines")]
    let mut height = 2.0 + 2.0 * CARD_PAD + names.len() as f32 * line_height(size::BODY);
    if card.shape.is_some() {
        height += PART_GAP + SHAPE_HEIGHT;
    }
    if !lines.is_empty() {
        #[expect(clippy::cast_precision_loss, reason = "a few lines")]
        let tall = lines.len() as f32 * line_height(size::NOTE);
        height += PART_GAP + tall;
    }
    Measured {
        names,
        lines,
        height,
    }
}

/// Draws one card in `rect`, as tall as its row; says whether it was
/// pressed.
fn offer(
    ui: &Ui,
    id: Id,
    rect: Rect,
    (card, measured): (&Card, &Measured),
    palette: &Palette,
    state: &mut State,
) -> bool {
    let painter = ui.painter();
    let sense = if card.off {
        Sense::hover()
    } else {
        Sense::click()
    };
    let mut response = ui.interact(rect, id, sense);
    if card.off {
        response = response.on_hover_cursor(CursorIcon::NotAllowed);
    } else {
        response = response.on_hover_cursor(CursorIcon::PointingHand);
        state
            .focus
            .stop(ui, &response, Ring::around(rect, look::RADIUS));
    }
    let mut told = Told::button(&card.name).disabled(card.off);
    if let Some(described) = &card.described {
        told = told.described(described);
    }
    told.on(ui, &response);
    // Switched off, it says why in its tip, as a small button switched off
    // does (`Minor::says`, "Quittieren" without the right to): no stop of
    // the keyboard, so the pointer's alone.
    if card.off {
        let keyboard = state.focus.visible(true);
        state.tips.show(
            ui,
            &response,
            card.described.as_deref(),
            Side::Top,
            palette,
            keyboard,
        );
    }

    // The copy is open and dashed as "+ Profil" over the list: no ground,
    // its edge in the accent under the pointer.
    card::frame(
        ui,
        rect,
        Look {
            hot: response.hovered(),
            accented: card.accented,
            chosen: false,
            open: card.offered == Offered::Copy,
            off: card.off,
        },
        palette,
    );

    let left = rect.min.x + 1.0 + CARD_PAD;
    let inner = rect.width() - 2.0 * (CARD_PAD + 1.0);
    let mut y = rect.min.y + 1.0 + CARD_PAD;
    let name_line = line_height(size::BODY);
    for text in &measured.names {
        text.paint_in_line(painter, pos2(left, y), name_line);
        y += name_line;
    }
    if let Some(points) = &card.shape {
        y += PART_GAP;
        card::shape(
            painter,
            Rect::from_min_size(pos2(left, y), vec2(inner, SHAPE_HEIGHT)),
            points,
            100.0,
            palette,
        );
        y += SHAPE_HEIGHT;
    }
    if !measured.lines.is_empty() {
        y += PART_GAP;
        let note = line_height(size::NOTE);
        for text in &measured.lines {
            text.paint_in_line(painter, pos2(left, y), note);
            y += note;
        }
    }
    !card.off && activated(ui, &response, false)
}

/// The cards in a grid across `(left, width)` from `top`, a row as tall as
/// its tallest card; says where the grid ends and what was asked.
#[expect(
    clippy::too_many_arguments,
    reason = "the grid's place, its cards and the frame's state"
)]
fn grid(
    ui: &Ui,
    id: Id,
    (left, width): (f32, f32),
    top: f32,
    cards: &[Card],
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> (f32, Option<Offered>) {
    let painter = ui.painter().clone();
    let (count, card_width) = card::columns(width, CARDS_MOST);
    let measured: Vec<Measured> = cards
        .iter()
        .map(|card| measure(&painter, card, card_width, palette))
        .collect();
    let rows: Vec<f32> = measured
        .chunks(count)
        .map(|row| row.iter().map(|card| card.height).fold(0.0, f32::max))
        .collect();
    #[expect(clippy::cast_precision_loss, reason = "a few rows")]
    let gaps = rows.len().saturating_sub(1) as f32 * CARD_GAP;
    let height = rows.iter().sum::<f32>() + gaps;
    // The offers are a group named `NEW_FROM_TEMPLATE`.
    Told::group(egui::Role::Group, words.new_from_template()).at(
        ui,
        id.with("offers group"),
        Rect::from_min_size(pos2(left, top), vec2(width, height)),
    );
    let mut offered = None;
    let mut y = top;
    let mut index = 0;
    for ((row, sizes), tall) in cards.chunks(count).zip(measured.chunks(count)).zip(&rows) {
        let mut x = left;
        for each in row.iter().zip(sizes) {
            let rect = Rect::from_min_size(pos2(x, y), vec2(card_width, *tall));
            if offer(ui, id.with(("offer", index)), rect, each, palette, state) {
                offered = Some(each.0.offered);
            }
            x += card_width + CARD_GAP;
            index += 1;
        }
        y += tall + CARD_GAP;
    }
    (top + height, offered)
}

/// One output of "Hier regelbar" from `at`, `room` wide: its name, its tag
/// beside it where it has one, and what it does now under it. Says how
/// tall it came out.
///
/// The tag is in the words and the look of the page "Ausgänge"
/// (`read_only_tag` beside a row's name in `pages/control/output_card.rs`
/// and `flow.rs`, what a row waits for under it in `cards.rs`), on the
/// name's baseline, its reason in its tip; the name gives up the room it
/// takes, cut short with "…" where it must.
fn output_line(
    ui: &Ui,
    id: Id,
    at: Pos2,
    room: f32,
    output: &Controllable,
    palette: &Palette,
    state: &mut State,
) -> f32 {
    let painter = ui.painter().clone();
    let body = line_height(size::BODY);
    let small = line_height(size::SMALL);
    let tag = output
        .tag
        .as_ref()
        .map(|(word, why)| (Tag::plain(&painter, word, palette), why));
    let tag_room = tag.as_ref().map_or(0.0, |(tag, _)| TAG_GAP + tag.width());
    let name = Clipped::new(
        &painter,
        &output.name,
        Face::Body,
        size::BODY,
        0.0,
        palette.ink,
        (room - tag_room).max(0.0),
    );
    name.text.paint_in_line(&painter, at, body);
    if let Some((tag, why)) = &tag {
        let baseline = at.y + name.text.baseline_in(body);
        tag.show(
            ui,
            id,
            pos2(at.x + name.width() + TAG_GAP, baseline - tag.baseline()),
            Some(why.as_str()),
            palette,
            state,
        );
    }
    let mut height = body;
    if !output.now.is_empty() {
        Clipped::new(
            &painter,
            &output.now,
            Face::Body,
            size::SMALL,
            0.0,
            palette.ink_dim,
            room,
        )
        .text
        .paint_in_line(&painter, pos2(at.x, at.y + body), small);
        height += small;
    }
    height
}

/// "Hier regelbar" across `(left, width)` from `top`: the band of a panel's
/// head, as the list's, then each output with what it does now - and the
/// tag of one only read or waiting beside its name -, or why there is none
/// to list. Says how tall it came out.
#[expect(
    clippy::too_many_arguments,
    reason = "the panel's place, its outputs and the frame's state"
)]
fn outputs(
    ui: &Ui,
    id: Id,
    (left, width): (f32, f32),
    top: f32,
    listed: Option<&[Controllable]>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> f32 {
    let painter = ui.painter().clone();
    let ground = panel::ground(ui);
    let inner_left = left + 1.0;
    let inner_width = width - 2.0;
    let head_top = top + 1.0;
    let head_line = line_height(size::TEXT);
    let head_bottom = head_top + 2.0 * look::SPACE[3] + head_line;
    panel::head(
        ui,
        None,
        inner_left,
        inner_width,
        head_top,
        head_bottom,
        palette,
    );
    Text::new(
        &painter,
        &words.controllable_here().to_uppercase(),
        Face::Semibold,
        size::TEXT,
        0.08 * size::TEXT,
        palette.ink_dim,
    )
    .paint_in_line(
        &painter,
        pos2(inner_left + look::SPACE[5], head_top + look::SPACE[3]),
        head_line,
    );
    let text_left = inner_left + look::SPACE[5];
    let room = inner_width - 2.0 * look::SPACE[5];
    let mut y = head_bottom + 1.0 + look::SPACE[3];
    match listed {
        Some(listed) if !listed.is_empty() => {
            for (index, output) in listed.iter().enumerate() {
                if index > 0 {
                    y += OUTPUT_GAP;
                }
                y += output_line(
                    ui,
                    id.with(("tag", index)),
                    pos2(text_left, y),
                    room,
                    output,
                    palette,
                    state,
                );
            }
        }
        // None at all - the notebook's case -, or not yet known.
        other => {
            let said = if other.is_some() {
                words.no_outputs_here()
            } else {
                words.loading()
            };
            let line = line_height(size::TEXT);
            for text in wrapped(
                &painter,
                said,
                Face::Body,
                size::TEXT,
                palette.ink_dim,
                room,
                0.0,
            ) {
                text.paint_in_line(&painter, pos2(text_left, y), line);
                y += line;
            }
        }
    }
    y += look::SPACE[3];
    let height = y + 1.0 - top;
    panel::frame(
        ui,
        ground,
        Rect::from_min_size(pos2(left, top), vec2(width, height)),
        palette,
    );
    height
}

/// Draws the empty profile across `place` from its top; says how tall it
/// came out and what was asked.
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    place: Rect,
    empty: &Empty<'_>,
    palette: &Palette,
    words: &dyn Words,
    state: &mut State,
) -> (f32, Option<Offered>) {
    let painter = ui.painter().clone();
    let left = place.min.x;
    let width = place.width();
    let line = line_height(size::BODY);
    let mut y = place.min.y;

    // The head: what it is, and what a curve is for.
    for (index, (said, face, ink)) in [
        (
            words.profile_has_no_curve(&empty.shown.name, any_controllable(empty.outputs)),
            Face::Semibold,
            palette.ink,
        ),
        (
            words.no_curves_why().to_owned(),
            Face::Body,
            palette.ink_dim,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        if index > 0 {
            y += HEAD_GAP;
        }
        for text in wrapped(&painter, &said, face, size::BODY, ink, width, 0.0) {
            text.paint_in_line(&painter, pos2(left, y), line);
            y += line;
        }
    }
    y += look::GAP;

    // The offers, and the outputs beside them or under them.
    let top = y;
    let laid = laid(left, width);
    let (grid_bottom, offered) = grid(
        ui,
        id,
        laid.grid,
        top,
        &cards(empty.copy_refused, words),
        palette,
        words,
        state,
    );
    let panel_top = if laid.beside {
        top
    } else {
        grid_bottom + look::GAP
    };
    let panel_height = outputs(
        ui,
        id.with("outputs"),
        laid.panel,
        panel_top,
        empty.outputs,
        palette,
        words,
        state,
    );
    let bottom = grid_bottom.max(panel_top + panel_height);
    (bottom - place.min.y, offered)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    /// From 900 px of room the outputs take a third of it on the right, a
    /// gap of 12 px from the grid; in a narrower room the panel stands under
    /// the grid, both as wide as the room - as at the window's opening
    /// size, where the room beside the cards is 574 px.
    #[test]
    fn the_outputs_stand_beside_the_offers_from_900_px_of_room_and_under_them_below() {
        let beside = laid(620.0, 980.0);
        assert!(beside.beside);
        assert!((beside.panel.1 - 322.67).abs() < 0.01);
        assert!((beside.grid.1 + look::GAP + beside.panel.1 - 980.0).abs() < 0.01);
        assert!((beside.panel.0 + beside.panel.1 - (620.0 + 980.0)).abs() < 0.01);
        let under = laid(635.0, 574.0);
        assert!(!under.beside);
        assert_eq!(under.grid, (635.0, 574.0));
        assert_eq!(under.panel, (635.0, 574.0));
        assert!(!laid(232.0, 899.0).beside);
    }

    /// The cards: the four templates with their lines and shapes, the
    /// recommended one accented; "Fest anlegen" a level line at the duty a
    /// fixed curve starts at; the copy last, without a shape, switched off
    /// and saying why where there is no other profile.
    #[test]
    fn the_cards_are_the_templates_the_fixed_duty_and_the_copy() {
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let made = cards(Some(speech.no_other_profile()), &*speech);
        let names: Vec<&str> = made.iter().map(|card| card.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Leise",
                "Ausgewogen",
                "Leistung",
                "Leer",
                "Fest anlegen",
                "Kurve aus anderem Profil kopieren …"
            ]
        );
        assert_eq!(
            made.iter().filter(|card| card.accented).count(),
            1,
            "one recommended"
        );
        assert!(made.first().is_some_and(|card| card.accented));
        assert_eq!(
            made.first().and_then(|card| card.line.as_deref()),
            Some("Dreht spät und sanft hoch – 4 K Hysterese.")
        );
        let flat = made.get(4).expect("the fixed duty");
        assert_eq!(flat.shape, Some(vec![[20.0, 50.0], [100.0, 50.0]]));
        let copy = made.last().expect("the copy");
        assert!(copy.off && copy.shape.is_none() && copy.line.is_none());
        assert_eq!(
            copy.described.as_deref(),
            Some("Es gibt kein anderes Profil.")
        );
        let open = cards(None, &*speech);
        assert!(
            open.last()
                .is_some_and(|card| !card.off && card.described.is_none())
        );
        // Where the other profiles have no curve, switched off as well,
        // with that reason (decided on 2026-11-21).
        let bare = cards(Some(speech.no_other_profile_curve()), &*speech);
        let copy = bare.last().expect("the copy");
        assert!(copy.off);
        assert_eq!(
            copy.described.as_deref(),
            Some("Kein anderes Profil hat eine Kurve.")
        );
    }

    /// An output as "Hier regelbar" lists it, written or only read.
    fn listed(name: &str, writable: bool) -> Controllable {
        Controllable {
            name: name.to_owned(),
            now: String::new(),
            writable,
            tag: None,
        }
    }

    /// The head says every fan stays with the BIOS where an output can be
    /// driven, and that there is no fan to control on a machine with no
    /// output, or with none but those this build only reads; before the
    /// layout came, as where there is one (decided on 2026-11-21).
    #[test]
    fn the_head_says_there_is_no_fan_to_control_where_no_output_can_be_driven() {
        let de = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let en = Speech::new(Locale::restore(Some("en"), None, "en-GB"));
        assert!(any_controllable(None));
        assert!(any_controllable(Some(&[
            listed("Pumpe", false),
            listed("Frontlüfter", true)
        ])));
        assert!(!any_controllable(Some(&[])));
        assert!(!any_controllable(Some(&[listed("Pumpe", false)])));
        assert_eq!(
            de.profile_has_no_curve("Leer", true),
            "„Leer“ hat noch keine Kurve – alle Lüfter bleiben beim BIOS."
        );
        assert_eq!(
            de.profile_has_no_curve("Leer", false),
            "„Leer“ hat noch keine Kurve – auf diesem Rechner gibt es keinen regelbaren Lüfter."
        );
        assert_eq!(
            en.profile_has_no_curve("Empty", false),
            "“Empty” has no curve yet – this machine has no fan that can be controlled."
        );
    }

    /// What an output does now: its speed where its tachometer reads, else
    /// the duty written; "beim BIOS" - or "beim Gerät" - where nothing
    /// drives it; nothing before a frame has said and nothing is read.
    #[test]
    fn says_what_an_output_does_now() {
        let de = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let en = Speech::new(Locale::restore(Some("en"), None, "en-GB"));
        let board = "lpc/nct6798d/pwm/0";
        let card = "gpu/nvidia/0/cooler/0";
        assert_eq!(
            doing_now(Some(877.0), Some(Some(32.0)), board, &*de),
            "877 rpm"
        );
        assert_eq!(doing_now(None, Some(Some(32.0)), board, &*de), "32,0 %");
        assert_eq!(
            doing_now(Some(640.0), Some(None), board, &*de),
            "640 rpm · beim BIOS"
        );
        assert_eq!(doing_now(None, Some(None), card, &*de), "beim Gerät");
        assert_eq!(doing_now(None, Some(None), board, &*en), "with the BIOS");
        assert_eq!(doing_now(None, None, board, &*de), "");
    }
}
