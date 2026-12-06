// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! "Lüfter dieser Kurve" (ADR-0193): the first section of a curve's settings
//! under its graph (ADR-0275), and the place to work on fans.
//!
//! **Each fan with its live state** (`fan_rows_of` in `fans.rs`): its name,
//! under it whether it turns in the setup's marks ("dreht · 877 rpm", the
//! sentence why behind it) and the duty - written now in the running
//! profile, what the curve would ask in another -, and what it waits for, a
//! tag of the warning's colour each. Its bin at the far end hands it back to
//! its board in this profile (`Curves::release`).
//!
//! **"+" opens a selection** of every output the curve does not drive yet
//! (`offers_of` in `assigning.rs`), each with what it does in this profile -
//! "BIOS", or "folgt „Gehäuse“ – wird umgehängt" -, greyed with its reason
//! where this build only reads it, and what it will wait for. Several are
//! ticked, then "Hinzufügen" puts them on the curve as one step
//! (`Curves::assign`). The selection is a sheet in a layer of its own under
//! the "+", its right edge at the button's, 6 px under it;
//! Escape, a press beside it and the "+" again close it, and it opens with
//! nothing ticked. A box that may not be ticked takes no tick and still
//! stands where the pointer and the keyboard reach its reason (ADR-0051).
//!
//! **No "+" on a machine without an output HardwareCockpit may write**
//! (`crate::processor::nothing_to_control`), and the sentence that there is
//! none in place of "Mit „+“ kommen welche dazu".
//!
//! **The head is the band that folds the section** (`folds.rs`), its "+"
//! at the band's right end reaching into its padding, there while the
//! section is open; the field under it is padded 8 px above and below,
//! 12 px beside, and the next section's band has a line of `line` over it.
//!
//! Where the sheet would be taller than 480 px, or 70 % of the window's
//! height, the offers give way and scroll in themselves, the head and the
//! foot standing (`scroll.rs`).
//!
//! To a screen reader (`shell/access.rs`) the sheet is a dialog `ADD_FANS`, its
//! offers check boxes, one that may not be ticked marked unavailable.
//! **Not built yet**: its sentence as the box's description.

use egui::{
    CornerRadius, CursorIcon, Id, Key, Order, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

use super::assigning::Offer;
use super::fans::FanRow;
use super::form::{self, Column};
use super::parameters::Ctx;
use crate::components::tag::Tag;
use crate::look::{self, Palette, mix_oklab, mix_srgb, size};
use crate::shell::State;
use crate::shell::access::Told;
use crate::shell::focus::{Ring, activated};
use crate::shell::icons::{self, Icon};
use crate::shell::scroll::{self, Axis, Scroller};
use crate::shell::text::{Face, Text, line_height, wrapped};
use crate::shell::{layer, radius, shadow, snapped};

/// The sheet: at most 340 px wide and 480 high, padded 7, 6 under the "+".
const SHEET_WIDTH: f32 = 340.0;
const SHEET_HEIGHT: f32 = 480.0;
const SHEET_PAD: f32 = 7.0;
const SHEET_OFFSET: f32 = 6.0;

/// An offer's padding (5 px), the box's margin (3 px, 4 px at the left),
/// and the size of the line under its name
/// (`size::NOTE`).
const OFFER_PAD: f32 = 5.0;
const NOTE: f32 = 11.5;

/// A fan's name and its state, 2 px apart; fans 8 px apart.
const FAN_GAP: f32 = look::SPACE[0];
const FANS_GAP: f32 = look::SPACE[3];

/// What the section is handed.
pub(crate) struct Fans<'a> {
    /// The fans of the curve in its profile, with their live state.
    pub(crate) rows: &'a [FanRow],
    /// What the selection behind "+" offers.
    pub(crate) offers: &'a [Offer],
    /// How many outputs the machine reports.
    pub(crate) outputs: usize,
    /// Whether it reports any output HardwareCockpit may write.
    pub(crate) controllable: bool,
    /// Whether the service found a chip on the board.
    pub(crate) chip: bool,
}

/// What the section asks of the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Asked {
    /// One fan handed back to its board in this profile.
    Release(String),
    /// The ticked outputs put on the curve in this profile, as one step.
    Add(Vec<String>),
}

/// The selection: whether it is open, and what is ticked in it. Kept with the
/// window's state rather than in egui's memory, so that it outlasts a window
/// closed to the tray (ADR-0226).
type Sheet = crate::curve_picks::FanSheet;

/// What a row of the selection says under its name (`notes`).
fn notes(offer: &Offer, ctx: &Ctx<'_>) -> String {
    let words = ctx.words;
    let mut said = Vec::new();
    if let Some(follows) = &offer.follows {
        said.push(words.offer_moves(follows));
    } else if let hwcockpit_config::Mode::Manual { percent } = offer.mode {
        said.push(words.control_fixed(f64::from(percent)));
    } else {
        said.push(words.mode_auto(&offer.id));
    }
    if offer.read_only {
        said.push(words.offer_read_only().to_owned());
    }
    for wait in &offer.owed {
        said.push(words.offer_waits(*wait).to_owned());
    }
    said.join(" · ")
}

/// The duty part of a fan's state, where there is one (`duty`).
fn duty(row: &FanRow, ctx: &Ctx<'_>) -> Option<String> {
    row.now
        .map(|now| ctx.words.fan_now(now))
        .or_else(|| row.would.map(|would| ctx.words.fan_would(would)))
}

/// Only what is still offered and may be ticked: the draft may have changed
/// under an open selection (`add`).
fn added(ticked: &[String], offers: &[Offer]) -> Vec<String> {
    ticked
        .iter()
        .filter(|id| {
            offers
                .iter()
                .any(|offer| offer.id == **id && !offer.read_only)
        })
        .cloned()
        .collect()
}

/// A button drawn as a glyph alone in the frame of a minor button:
/// `TARGET` each way, the glyph at `size::SMALL` in its middle, `bg_row`
/// and the full ink under the pointer - the warning's ink for the bin
/// under the pointer. Says whether it was set off.
#[expect(
    clippy::too_many_arguments,
    reason = "the button's place, its glyph, its words and the frame's state"
)]
fn glyph_button(
    ui: &Ui,
    id: Id,
    rect: Rect,
    icon: Icon,
    label: &str,
    hot_ink: Option<egui::Color32>,
    palette: &Palette,
    state: &mut State,
) -> bool {
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    Told::button(label).on(ui, &response);
    state.focus.stop(ui, &response, Ring::around(rect, 4.0));
    let painter = ui.painter();
    let boxed = snapped(ui, rect);
    let hot = response.hovered();
    if hot {
        painter.rect_filled(boxed, radius(4.0), palette.bg_row);
    }
    painter.rect_stroke(
        boxed,
        radius(4.0),
        Stroke::new(1.0, palette.line),
        StrokeKind::Inside,
    );
    icons::paint(
        ui,
        icon,
        Rect::from_center_size(rect.center(), vec2(size::SMALL, size::SMALL)),
        match (hot, hot_ink) {
            (true, Some(ink)) => ink,
            (true, None) => palette.ink,
            (false, _) => palette.ink_dim,
        },
    );
    activated(ui, &response, false)
}

/// The room the "+" keeps at the right end of the section's band: the
/// button and the band's padding beside it.
pub(crate) const ADD_ROOM: f32 = look::TARGET + look::SPACE[5];

/// Draws the section's "+" in its band - from `top` to `head_bottom`, drawn
/// by the fold (`folds.rs`) - and the field under it across the column;
/// says where the field ends and what was asked.
#[expect(
    clippy::too_many_lines,
    reason = "the plus, the fans and the selection in the document's order"
)]
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    column: Column,
    (top, head_bottom): (f32, f32),
    fans: &Fans<'_>,
    ctx: &Ctx<'_>,
    state: &mut State,
) -> (f32, Option<Asked>) {
    let palette = ctx.palette;
    let words = ctx.words;
    let painter = ui.painter().clone();
    let mut asked = None;
    let mut sheet: Sheet = std::mem::take(&mut state.curve_picks.fans);
    if fans.controllable {
        let add = Rect::from_center_size(
            pos2(
                column.left + column.width - look::SPACE[5] - look::TARGET / 2.0,
                f32::midpoint(top, head_bottom),
            ),
            vec2(look::TARGET, look::TARGET),
        );
        if glyph_button(
            ui,
            id.with("add"),
            add,
            Icon::Plus,
            words.add_fans(),
            None,
            palette,
            state,
        ) {
            sheet.open = !sheet.open;
            // Nothing ticked each time it opens.
            sheet.ticked.clear();
        }
        if sheet.open
            && let Some(ticked) = selection(ui, id, add, fans, &mut sheet, ctx, state)
        {
            asked = Some(Asked::Add(ticked));
        }
    } else {
        sheet = Sheet::default();
    }
    state.curve_picks.fans = sheet;

    // The field: the fans, or why there are none.
    let left = column.inner_left();
    let width = column.inner_width();
    let right = left + width;
    let mut y = head_bottom + 1.0 + form::FIELD_Y;
    if fans.rows.is_empty() {
        let said = if fans.controllable {
            words.no_fans_yet()
        } else {
            words.no_output_to_control()
        };
        y += form::hint(ui, said, left, width, y, palette.ink_faint);
    } else {
        let body = form::body_line();
        let small = form::hint_line();
        for (index, row) in fans.rows.iter().enumerate() {
            if index > 0 {
                y += FANS_GAP;
            }
            let row_top = y;
            let bin = Rect::from_min_size(
                pos2(right - look::TARGET, row_top),
                vec2(look::TARGET, look::TARGET),
            );
            let name_room = (bin.min.x - look::SPACE[2] - left).max(0.0);
            crate::components::clipped::Clipped::new(
                &painter,
                &row.name,
                Face::Body,
                size::BODY,
                0.0,
                palette.ink,
                name_room,
            )
            .text
            .paint_in_line(&painter, pos2(left, y), body);
            let mut bottom = y + body;
            let now = duty(row, ctx);
            if row.spin.is_some() || now.is_some() {
                let state_top = bottom + FAN_GAP;
                let mut x = left;
                let mut line = small;
                if let Some((spin, rpm)) = row.spin {
                    let mark = Text::new(
                        &painter,
                        &words.spin_mark(spin, rpm),
                        Face::Body,
                        size::SMALL,
                        0.0,
                        palette.ink_dim,
                    );
                    let drawn = crate::components::hint::show(
                        ui,
                        id.with(("spin", index)),
                        &mark,
                        x,
                        state_top + mark.baseline_in(small),
                        small,
                        Some(words.spin_why(spin)),
                        palette,
                        state,
                    );
                    x = drawn.max.x;
                    line = drawn.height();
                }
                if let Some(now) = now {
                    // " ·" after the mark - a space and the dot -, and the duty
                    // straight after.
                    let said = if row.spin.is_some() {
                        format!(" ·{now}")
                    } else {
                        now
                    };
                    Text::new(
                        &painter,
                        &said,
                        Face::Body,
                        size::SMALL,
                        0.0,
                        palette.ink_dim,
                    )
                    .paint_in_line(&painter, pos2(x, state_top), small);
                }
                bottom = state_top + line;
            }
            for wait in &row.owed {
                let tag = Tag::new(
                    &painter,
                    words.offer_waits(*wait),
                    palette.warn,
                    mix_srgb(palette.warn, 0.5, palette.line),
                );
                let at = bottom + FAN_GAP;
                tag.paint(&painter, pos2(left, at));
                bottom = at + tag.height();
            }
            let label = words.release_fan(&row.name, &row.id);
            if glyph_button(
                ui,
                id.with(("bin", row.id.as_str())),
                bin,
                Icon::Trash,
                &label,
                Some(palette.warn),
                palette,
                state,
            ) {
                asked = Some(Asked::Release(row.id.clone()));
            }
            y = bottom.max(bin.max.y);
        }
    }
    (y + form::FIELD_Y, asked)
}

/// How tall the selection's content is, for these offers at `width`.
fn offer_heights(
    painter: &egui::Painter,
    offers: &[Offer],
    width: f32,
    ctx: &Ctx<'_>,
) -> Vec<(f32, Vec<Text>)> {
    let name_line = line_height(size::TEXT);
    let note_line = line_height(NOTE);
    offers
        .iter()
        .map(|offer| {
            let said = wrapped(
                painter,
                &notes(offer, ctx),
                Face::Body,
                NOTE,
                ctx.palette.ink_faint,
                width,
                0.0,
            );
            #[expect(clippy::cast_precision_loss, reason = "a few lines")]
            let lines = said.len().max(1) as f32;
            (2.0 * OFFER_PAD + 3.0 + name_line + note_line * lines, said)
        })
        .collect()
}

/// The selection under the "+", in a layer of its own; says the
/// outputs to put on the curve where "Hinzufügen" was pressed.
#[expect(
    clippy::too_many_lines,
    reason = "the sheet's head, its offers and its foot"
)]
fn selection(
    ui: &Ui,
    id: Id,
    add: Rect,
    fans: &Fans<'_>,
    sheet: &mut Sheet,
    ctx: &Ctx<'_>,
    state: &mut State,
) -> Option<Vec<String>> {
    let palette = ctx.palette;
    let words = ctx.words;
    let screen = ui.ctx().content_rect();
    let width = SHEET_WIDTH.min(screen.width() - 32.0);
    let inner_width = width - 2.0 * (SHEET_PAD + 1.0);
    let head_line = line_height(size::SMALL);
    let text_line = line_height(size::TEXT);
    let gap = look::SPACE[2];
    let check = crate::components::tick::BOX_SIDE;
    // The box and its margins, then the gap of the grid's columns.
    let words_x = OFFER_PAD + 4.0 + check + 3.0 + gap;
    let measure = ui.painter().clone();
    let none = if fans.outputs == 0 {
        Some(words.no_controls(fans.chip))
    } else if fans.offers.is_empty() {
        Some(words.nothing_to_add())
    } else {
        None
    };
    // The offers laid out in rows `row_width` wide: their heights, the
    // sentence where there are none, and how tall they come out together.
    let lay = |row_width: f32| {
        let said_width = row_width - words_x - OFFER_PAD;
        let heights = offer_heights(&measure, fans.offers, said_width, ctx);
        let none_lines = none.map(|said| {
            wrapped(
                &measure,
                said,
                Face::Body,
                size::SMALL,
                palette.ink_faint,
                row_width - 10.0,
                0.0,
            )
        });
        #[expect(clippy::cast_precision_loss, reason = "a few offers")]
        let list = match &none_lines {
            Some(lines) => head_line * lines.len() as f32,
            None => {
                heights.iter().map(|(height, _)| *height).sum::<f32>()
                    + (heights.len().saturating_sub(1)) as f32
            }
        };
        (heights, none_lines, list)
    };
    let (heights, none_lines, list) = lay(inner_width);
    let action = text_line + 2.0 * (5.0 + 1.0);
    let foot = 1.0 + gap + action;
    let fixed = 2.0 * (SHEET_PAD + 1.0) + look::SPACE[0] + head_line + gap + gap + foot;
    let height = (fixed + list).min(SHEET_HEIGHT.min(0.7 * screen.height()));
    // Where the offers scroll, their rows give the scroll bar what the
    // sheet's 7 px of padding leave it short of, and are laid out again at
    // that width (`scroll.rs`): known from the heights before anything is
    // drawn, the rows narrower only taller.
    let room = scroll::reserved(list, height - fixed, SHEET_PAD);
    let row_width = inner_width - room;
    let (heights, none_lines, list) = if room > 0.0 {
        lay(row_width)
    } else {
        (heights, none_lines, list)
    };
    let rect = Rect::from_min_size(
        pos2(add.max.x - width, add.max.y + SHEET_OFFSET),
        vec2(width, height),
    );
    let layer_ui = layer(ui, "fans of the curve", Order::Foreground, rect);
    let painter = layer_ui.painter().clone();
    shadow(&painter, rect, look::RADIUS, &palette.shadow_pop);
    painter.rect_filled(rect, radius(look::RADIUS), palette.bg_panel);
    painter.rect_stroke(
        rect,
        radius(look::RADIUS),
        Stroke::new(1.0, palette.line),
        StrokeKind::Inside,
    );
    let ground = layer_ui.interact(rect, id.with("sheet ground"), Sense::click());
    // A dialog named `ADD_FANS`; its ground says nothing.
    crate::shell::access::ground(&ground);
    Told::new(egui::Role::Dialog)
        .named(state.speech.add_fans())
        .layer(&layer_ui);
    let inner_left = rect.min.x + 1.0 + SHEET_PAD;
    let mut y = rect.min.y + 1.0 + SHEET_PAD;
    Text::new(
        &painter,
        words.add_fans(),
        Face::Body,
        size::SMALL,
        0.0,
        palette.ink_dim,
    )
    .paint_in_line(
        &painter,
        pos2(inner_left + 5.0, y + look::SPACE[0]),
        head_line,
    );
    y += look::SPACE[0] + head_line + gap;
    // The offers give way where the sheet is held to its tallest, and
    // scroll in themselves while the head and the foot stand
    // (`scroll.rs`).
    let clip = Rect::from_min_max(
        pos2(rect.min.x + 1.0, y),
        pos2(rect.max.x - 1.0, rect.max.y - 1.0 - SHEET_PAD - foot - gap),
    );
    let scroller = Scroller::kept(
        &layer_ui,
        id.with("offers"),
        clip,
        list,
        Axis::Down,
        &mut state.focus,
    );
    let offers_ui = scroll::inside(&layer_ui, id.with("offers box"), clip);
    let clipped = offers_ui.painter().clone();
    y -= scroller.offset();
    if let Some(lines) = &none_lines {
        for line in lines {
            line.paint_in_line(&clipped, pos2(inner_left + 5.0, y), head_line);
            y += head_line;
        }
    } else {
        for (index, (offer, (row_height, said))) in fans.offers.iter().zip(&heights).enumerate() {
            if index > 0 {
                y += 1.0;
            }
            let row = Rect::from_min_size(pos2(inner_left, y), vec2(row_width, *row_height));
            let response = offers_ui
                .interact(row, id.with(("offer", offer.id.as_str())), Sense::click())
                .on_hover_cursor(if offer.read_only {
                    CursorIcon::NotAllowed
                } else {
                    CursorIcon::PointingHand
                });
            // A check box named by the fan, its sentence under it read as
            // its description; one that may not be ticked marked unavailable.
            Told::new(egui::Role::CheckBox)
                .named(&offer.name)
                .checked(sheet.ticked.contains(&offer.id))
                .disabled(offer.read_only)
                .on(&offers_ui, &response);
            state
                .focus
                .stop(&offers_ui, &response, Ring::around(row, 4.0));
            if !offer.read_only && response.hovered() {
                clipped.rect_filled(row, CornerRadius::same(4), palette.bg_row_hot);
            }
            // A box that may not be ticked takes no tick.
            if activated(&offers_ui, &response, false) && !offer.read_only {
                if let Some(at) = sheet.ticked.iter().position(|each| *each == offer.id) {
                    sheet.ticked.remove(at);
                } else {
                    sheet.ticked.push(offer.id.clone());
                }
            }
            let square = Rect::from_min_size(
                pos2(row.min.x + OFFER_PAD + 4.0, row.min.y + OFFER_PAD + 3.0),
                vec2(check, check),
            );
            crate::components::tick::themed_box(
                &offers_ui,
                square,
                sheet.ticked.contains(&offer.id),
                if offer.read_only { 0.45 } else { 1.0 },
                palette,
            );
            let words_left = row.min.x + words_x;
            let name_top = row.min.y + OFFER_PAD + 3.0;
            Text::new(
                &clipped,
                &offer.name,
                Face::Body,
                size::TEXT,
                0.0,
                if offer.read_only {
                    palette.ink_faint
                } else {
                    palette.ink
                },
            )
            .paint_in_line(&clipped, pos2(words_left, name_top), text_line);
            let mut said_top = name_top + text_line;
            for line in said {
                line.paint_in_line(&clipped, pos2(words_left, said_top), line_height(NOTE));
                said_top += line_height(NOTE);
            }
            y += row_height;
        }
    }
    let _ = scroller.end(&offers_ui, palette, &mut state.focus);
    // The foot: a line of `line_soft`, and "Hinzufügen" at its right end.
    let foot_top = rect.max.y - 1.0 - SHEET_PAD - foot;
    painter.rect_filled(
        snapped(
            &layer_ui,
            Rect::from_min_size(pos2(inner_left, foot_top), vec2(inner_width, 1.0)),
        ),
        0.0,
        palette.line_soft,
    );
    let word = Text::new(
        &painter,
        words.add_word(),
        Face::Body,
        size::TEXT,
        0.0,
        palette.ink,
    );
    let button_width = word.width() + 2.0 * (look::SPACE[5] + 1.0);
    let button = Rect::from_min_size(
        pos2(
            inner_left + inner_width - button_width,
            foot_top + 1.0 + gap,
        ),
        vec2(button_width, action),
    );
    let enabled = !sheet.ticked.is_empty();
    let response = layer_ui.interact(
        button,
        id.with("add ticked"),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let response = if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response.on_hover_cursor(CursorIcon::NotAllowed)
    };
    Told::of_content(egui::Role::Button)
        .disabled(!enabled)
        .on(&layer_ui, &response);

    if enabled {
        state
            .focus
            .stop(&layer_ui, &response, Ring::around(button, look::RADIUS));
    }
    let fade = |colour: egui::Color32| {
        if enabled {
            colour
        } else {
            colour.gamma_multiply(0.45)
        }
    };
    let hot = enabled && response.hovered();
    let boxed = snapped(&layer_ui, button);
    painter.rect_filled(
        boxed,
        radius(look::RADIUS),
        fade(mix_oklab(
            palette.accent,
            if hot { 0.34 } else { 0.22 },
            palette.bg_panel,
        )),
    );
    painter.rect_stroke(
        boxed,
        radius(look::RADIUS),
        Stroke::new(1.0, fade(palette.accent)),
        StrokeKind::Inside,
    );
    Text::new(
        &painter,
        words.add_word(),
        Face::Body,
        size::TEXT,
        0.0,
        fade(palette.ink),
    )
    .paint_in_line(
        &painter,
        pos2(button.min.x + 1.0 + look::SPACE[5], button.min.y + 6.0),
        text_line,
    );
    let mut chosen = None;
    if enabled && activated(&layer_ui, &response, false) {
        let ticked = added(&sheet.ticked, fans.offers);
        if !ticked.is_empty() {
            chosen = Some(ticked);
            sheet.open = false;
        }
    }
    // Escape, or a press beside the sheet and the "+", closes it.
    let (escape, beside) = ui.input(|input| {
        (
            input.key_pressed(Key::Escape),
            input.pointer.any_pressed()
                && input
                    .pointer
                    .interact_pos()
                    .is_some_and(|at| !rect.contains(at) && !add.contains(at)),
        )
    });
    if escape || beside {
        sheet.open = false;
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::owed::Wait;
    use crate::words::Speech;
    use crate::words::locale::Locale;

    fn offer(id: &str, read_only: bool, owed: Vec<Wait>, follows: Option<&str>) -> Offer {
        Offer {
            id: id.to_owned(),
            name: id.to_owned(),
            mode: hwcockpit_config::Mode::Auto,
            follows: follows.map(str::to_owned),
            read_only,
            owed,
        }
    }

    /// What a row of the selection says - the curve it
    /// moves from, else what holds it -, why it may not be ticked, and what
    /// it waits for; only what is still offered and may be ticked is added.
    #[test]
    fn an_offer_says_what_it_does_and_what_it_waits_for() {
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let ctx = Ctx {
            palette: &look::DARK,
            words: &*speech,
            locale: *speech.locale(),
        };
        assert_eq!(
            notes(
                &offer("lpc/x/pwm/1", false, Vec::new(), Some("Leise")),
                &ctx
            ),
            "folgt „Leise“ – wird umgehängt"
        );
        assert_eq!(
            notes(&offer("gpu/amd/0/fan/0", true, Vec::new(), None), &ctx),
            "Gerät · nur lesend – HardwareCockpit schreibt diesen Ausgang nicht"
        );
        assert_eq!(
            notes(
                &offer("lpc/x/pwm/2", false, vec![Wait::Calibration], None),
                &ctx
            ),
            "BIOS · wartet auf Kalibrierung"
        );
        let offers = [
            offer("a", false, Vec::new(), None),
            offer("b", true, Vec::new(), None),
        ];
        assert_eq!(
            added(
                &["a".to_owned(), "b".to_owned(), "gone".to_owned()],
                &offers
            ),
            ["a"]
        );
    }

    /// The field is as tall as measured: a fan of 39.23
    /// px, 8 apart, a sentence of 15.94 without one, padded 8, under a band
    /// of 34.39 px and its line.
    #[test]
    fn the_section_is_as_tall_as_measured() {
        let speech = Speech::new(Locale::restore(Some("de"), None, "de-DE"));
        let ctx = egui::Context::default();
        look::apply(&ctx, true);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut state = State::default();
            let words = Ctx {
                palette: &look::DARK,
                words: &*speech,
                locale: *speech.locale(),
            };
            let column = Column {
                left: 0.0,
                width: 298.0,
            };
            let row = |id: &str| FanRow {
                id: id.to_owned(),
                name: id.to_owned(),
                spin: Some((crate::fan_header::Spin::Turns, Some(639.0))),
                now: Some(30.0),
                would: None,
                owed: Vec::new(),
            };
            let rows = [row("a"), row("b"), row("c")];
            let band = (0.0, 2.0 * look::SPACE[3] + line_height(size::TEXT));
            let fans = Fans {
                rows: &rows,
                offers: &[],
                outputs: 5,
                controllable: true,
                chip: true,
            };
            let (three, _) = show(
                ui,
                Id::NULL.with("three"),
                column,
                band,
                &fans,
                &words,
                &mut state,
            );
            assert!((three - (34.39 + 149.70)).abs() < 0.02, "{three}");
            let empty = Fans { rows: &[], ..fans };
            let (none, _) = show(
                ui,
                Id::NULL.with("none"),
                column,
                band,
                &empty,
                &words,
                &mut state,
            );
            // A head of 34.39 px and a sentence of 15.94: 66.33.
            assert!((none - 66.33).abs() < 0.02, "{none}");
            // One fan: 89.62, as measured less the line once under it.
            let one = Fans {
                rows: &rows[..1],
                ..empty
            };
            let (single, _) = show(
                ui,
                Id::NULL.with("one"),
                column,
                band,
                &one,
                &words,
                &mut state,
            );
            assert!((single - 89.62).abs() < 0.02, "{single}");
        });
        output.textures_delta.clear();
    }
}
