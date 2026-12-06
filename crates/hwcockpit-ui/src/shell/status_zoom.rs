// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The zoom at the right end of the status bar: the button that says it,
//! while it
//! is not 100 %, and the field a press on it opens (decided on 2026-10-11).
//!
//! The button is set as the bar sets a fact - the faint label, the figure in
//! the mono face - and framed, as the one of them that can be pressed. A
//! press, Enter or Space opens the field over it: one row of a step down,
//! the figure, a step up and the way back to 100 %, each the same call the
//! palette and the keys make (`zoom.rs`). The field keeps the keyboard to
//! itself while it is open - Tab goes round its three buttons, from the
//! field itself on, which is where the keyboard stands as it opens - and
//! Escape or a press beside it closes it, Escape with the keyboard back on
//! the button. When the zoom is 100 % again the button and the field go
//! together, and a keyboard that was on either lands on the page's heading.
//!
//! The button's tip says what a press is for, and keeps quiet from the
//! moment the field opens until the pointer comes to the button anew or the
//! keyboard has left it (`hushed`). The field's two steps say their names
//! with their keys in their caption under the pointer.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use egui::{
    Color32, CornerRadius, CursorIcon, Id, Key, Order, Rect, Sense, Stroke, StrokeKind, Ui, pos2,
    vec2,
};

use super::access::Told;
use super::focus::{Landing, Ring, Step, activated};
use super::icons::{self, Icon};
use super::state::State;
use super::text::{Face, Text, line_height};
use super::{layer, radius, shadow, snapped};
use crate::components::tip::Side;
use crate::look::{self, Palette, size};
use crate::words::Words;

/// The button's margin before it, which the strip's button halves.
pub(super) const MARGIN: f32 = look::SPACE[7];

/// The field's gap to the button.
const OFFSET: f32 = 6.0;

/// The identifiers of the button, the field and its three buttons, the same
/// in every frame: what had the keyboard is asked of them when they go.
fn button_id() -> Id {
    Id::NULL.with("hwcockpit zoom button")
}

fn field_id() -> Id {
    Id::NULL.with("hwcockpit zoom field")
}

fn part_id(index: usize) -> Id {
    Id::NULL.with(("hwcockpit zoom field part", index))
}

/// The button's two halves, and the space between them in the button's own
/// type.
struct Halves {
    label: Text,
    figure: Text,
    space: f32,
}

impl Halves {
    fn new(
        painter: &egui::Painter,
        words: &dyn Words,
        percent: u32,
        figure: Color32,
        palette: &Palette,
    ) -> Self {
        let label = Text::new(
            painter,
            words.zoom(),
            Face::Body,
            size::SMALL,
            0.04 * size::SMALL,
            palette.ink_faint,
        );
        let figure = Text::new(
            painter,
            &words.zoom_percent(percent),
            Face::Mono,
            size::TEXT,
            0.0,
            figure,
        );
        let spaced = Text::new(painter, "a a", Face::Body, size::BODY, 0.0, palette.ink).width();
        let tight = Text::new(painter, "aa", Face::Body, size::BODY, 0.0, palette.ink).width();
        Self {
            label,
            figure,
            space: spaced - tight,
        }
    }

    /// The button's width: its edge and padding round the two.
    fn width(&self) -> f32 {
        2.0 * (1.0 + look::SPACE[3])
            + self.label.width()
            + look::SPACE[1]
            + self.space
            + self.figure.width()
    }
}

/// How wide the button is at this zoom, for the room the bar keeps for it.
pub(super) fn width(
    painter: &egui::Painter,
    words: &dyn Words,
    percent: u32,
    palette: &Palette,
) -> f32 {
    Halves::new(painter, words, percent, palette.ink_dim, palette).width()
}

/// Where the zoom is 100 % again: the field closes, and a keyboard that was
/// on the button or in the field lands on the page's heading.
pub(super) fn gone(ui: &Ui, state: &mut State) {
    state.zoom_field = false;
    let focused = ui.ctx().memory(egui::Memory::focused);
    let ours = [button_id(), field_id(), part_id(0), part_id(1), part_id(2)];
    if focused.is_some_and(|id| ours.contains(&id)) {
        state.focus.land(ui, Landing::Title);
    }
}

/// Draws the button with its right edge at `right`, centred in the bar's
/// content, and the field over it while it is open.
pub(super) fn show(
    ui: &Ui,
    content: Rect,
    right: f32,
    percent: u32,
    palette: &Palette,
    state: &mut State,
) {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let painter = ui.painter().clone();
    let open = state.zoom_field;
    let height = look::TARGET;
    let probe = Halves::new(&painter, words, percent, palette.ink_dim, palette);
    let rect = Rect::from_min_size(
        pos2(
            right - probe.width(),
            content.min.y + (content.height() - height) / 2.0,
        ),
        vec2(probe.width(), height),
    );
    let response = ui
        .interact(rect, button_id(), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let focused = state.focus.stop(ui, &response, Ring::flush(rect, 4.0));
    // "Zoom 100 %, ändern", the field a dialog it opens.
    Told::button(&words.zoom_name(percent))
        .expanded(state.zoom_field)
        .popup(egui::accesskit::HasPopup::Dialog)
        .on(ui, &response);
    let mut opened = false;
    if activated(ui, &response, false) {
        if state.zoom_field {
            state.zoom_field = false;
        } else {
            state.zoom_field = true;
            state.zoom_hushed = true;
            opened = true;
        }
    }
    // The tip keeps quiet while the field is open, and until the pointer
    // arrives anew or the keyboard has left the button.
    if !state.zoom_field
        && (response.hovered() && ui.input(|input| input.pointer.delta() != egui::Vec2::ZERO)
            || !focused && !response.hovered())
    {
        state.zoom_hushed = false;
    }
    let says = (!state.zoom_hushed).then(|| words.zoom_change());
    let keyboard = state.focus.visible(true);
    state
        .tips
        .show(ui, &response, says, Side::Top, palette, keyboard);

    let hovered = response.hovered();
    let open = open || state.zoom_field;
    let (edge, figure) = if open {
        (palette.accent, palette.ink)
    } else if hovered {
        (palette.ink_faint, palette.ink)
    } else {
        (palette.line, palette.ink_dim)
    };
    let boxed = snapped(ui, rect);
    if hovered {
        painter.rect_filled(boxed, CornerRadius::same(4), palette.bg_row_hot);
    }
    painter.rect_stroke(
        boxed,
        CornerRadius::same(4),
        Stroke::new(1.0, edge),
        StrokeKind::Inside,
    );
    let halves = Halves::new(&painter, words, percent, figure, palette);
    // Both halves on the line of the button's own type, centred in it.
    let line = line_height(size::BODY);
    let baseline = rect.min.y
        + 1.0
        + (height - 2.0 - line) / 2.0
        + super::text::baseline_in(Face::Body, size::BODY, line);
    let x = rect.min.x + 1.0 + look::SPACE[3];
    halves.label.paint_on_baseline(&painter, x, baseline);
    halves.figure.paint_on_baseline(
        &painter,
        x + halves.label.width() + look::SPACE[1] + halves.space,
        baseline,
    );

    if state.zoom_field {
        field(ui, rect, percent, palette, state, opened);
    }
}

/// One of the field's three buttons: where it is, what it draws, and
/// whether it is offered.
struct Part {
    rect: Rect,
    offered: bool,
}

/// The field over the button, its right edge on the button's.
#[expect(
    clippy::too_many_lines,
    reason = "one row of four, laid out and pressed from left to right"
)]
fn field(ui: &Ui, button: Rect, percent: u32, palette: &Palette, state: &mut State, opened: bool) {
    let speech = state.speech;
    let words: &dyn Words = &*speech;
    let probe = ui.painter().clone();
    // A step: a small button round a glyph of `size::GLYPH`.
    let step = 2.0 * (1.0 + look::SPACE[3]) + size::GLYPH;
    // The figure as wide as its longest, "500 %": five of the mono face's
    // figures, and its padding.
    let figure_width = 5.0
        * Text::new(&probe, "0", Face::Mono, size::TEXT, 0.0, palette.ink).width()
        + 2.0 * look::SPACE[1];
    let back = Text::new(
        &probe,
        &words.zoom_percent(100),
        Face::Mono,
        size::SMALL,
        0.0,
        palette.ink_dim,
    );
    let back_width = 2.0 * (1.0 + look::SPACE[3]) + back.width();
    let inset = 1.0 + look::SPACE[2];
    let width = 2.0 * inset
        + step
        + look::SPACE[1]
        + figure_width
        + look::SPACE[1]
        + step
        + look::SPACE[1]
        + look::SPACE[2]
        + back_width;
    let height = 2.0 * inset + look::TARGET;
    // Above the button, as floating-ui puts it: on whole pixels, kept in the
    // window.
    let screen = ui.ctx().content_rect();
    let left = (button.max.x - width).round().clamp(
        screen.min.x + 8.0,
        (screen.max.x - 8.0 - width).max(screen.min.x),
    );
    let top = (button.min.y - OFFSET - height).round();
    let sheet = Rect::from_min_size(pos2(left, top), vec2(width, height));

    let ui = layer(ui, "zoom field", Order::Foreground, sheet);
    let painter = ui.painter().clone();
    shadow(&painter, sheet, look::RADIUS, &palette.shadow_pop);
    painter.rect_filled(sheet, radius(look::RADIUS), palette.bg_panel);
    painter.rect_stroke(
        sheet,
        radius(look::RADIUS),
        Stroke::new(1.0, palette.line),
        StrokeKind::Inside,
    );
    // The field itself takes the keyboard as it opens, and is no stop of
    // Tab's; a press on it is a press inside.
    let whole = ui.interact(sheet, field_id(), Sense::click());
    // A dialog named `zoom`, holding its three buttons.
    Told::new(egui::Role::Dialog)
        .named(words.zoom())
        .container()
        .keeps_texts()
        .on(&ui, &whole);
    // As it opens, the keyboard goes to the field itself: after
    // it is made, since egui takes the focus from a widget the press that
    // opened it was not on.
    if opened {
        state.focus.hand(&ui, field_id());
    }

    let top = sheet.min.y + inset;
    let mut x = sheet.min.x + inset;
    let minus = Part {
        rect: Rect::from_min_size(pos2(x, top), vec2(step, look::TARGET)),
        offered: state.zoom.smaller().is_some(),
    };
    x += step + look::SPACE[1];
    let now = Rect::from_min_size(pos2(x, top), vec2(figure_width, look::TARGET));
    x += figure_width + look::SPACE[1];
    let plus = Part {
        rect: Rect::from_min_size(pos2(x, top), vec2(step, look::TARGET)),
        offered: state.zoom.larger().is_some(),
    };
    x += step + look::SPACE[1] + look::SPACE[2];
    let reset = Part {
        rect: Rect::from_min_size(pos2(x, top), vec2(back_width, look::TARGET)),
        offered: state.zoom.resettable(),
    };

    // Tab goes round the three, from the field on; Escape closes and puts
    // the keyboard back on the button.
    let ids = [part_id(0), part_id(1), part_id(2)];
    let focused = ui.ctx().memory(egui::Memory::focused);
    let inside = focused.is_some_and(|id| id == field_id() || ids.contains(&id));
    if inside && let Some(step) = state.focus.take_step() {
        let at = focused.and_then(|id| ids.iter().position(|part| *part == id));
        let to = match (at, step) {
            (None, Step::Next) => 0,
            (None, Step::Previous) => 2,
            (Some(at), Step::Next) => (at + 1) % 3,
            (Some(at), Step::Previous) => (at + 2) % 3,
        };
        state.focus.give(&ui, ids[to]);
    }
    if ui.input(|input| input.key_pressed(Key::Escape)) {
        state.zoom_field = false;
        if inside {
            state.focus.give(&ui, button_id());
        }
        return;
    }
    let now_time = ui.input(|input| input.time);
    let line = line_height(size::TEXT);
    for (index, part) in [&minus, &plus, &reset].into_iter().enumerate() {
        let response = ui
            .interact(part.rect, ids[index], Sense::click())
            .on_hover_cursor(if part.offered {
                CursorIcon::PointingHand
            } else {
                CursorIcon::NotAllowed
            });
        state
            .focus
            .held(&ui, &response, Ring::around(part.rect, 4.0));
        // Each with its key, refused where it has nothing to do.
        let (name, key) = match index {
            0 => (words.zoom_out(), words.zoom_out_key()),
            1 => (words.zoom_in(), words.zoom_in_key()),
            _ => (words.zoom_reset(), words.zoom_reset_key()),
        };
        let named = words.with_key(name, key);
        Told::button(&named)
            .disabled(!part.offered)
            .on(&ui, &response);
        // The two steps are a glyph alone: their name for the pointer as
        // well, as the glyph's caption (ADR-0099). The way back draws its
        // word.
        if index < 2 {
            state.tips.show_title(&ui, &response, Some(&named), palette);
        }
        let hovered = response.hovered() && part.offered;
        let boxed = snapped(&ui, part.rect);
        if hovered {
            painter.rect_filled(boxed, CornerRadius::same(4), palette.bg_row);
        }
        // Not offered: as faint as a small button switched off.
        let faint = |colour: Color32| {
            if part.offered {
                colour
            } else {
                colour.gamma_multiply(0.4)
            }
        };
        painter.rect_stroke(
            boxed,
            CornerRadius::same(4),
            Stroke::new(1.0, faint(palette.line)),
            StrokeKind::Inside,
        );
        let ink = faint(if hovered {
            palette.ink
        } else {
            palette.ink_dim
        });
        if index == 2 {
            let text = Text::new(
                &painter,
                &words.zoom_percent(100),
                Face::Mono,
                size::SMALL,
                0.0,
                ink,
            );
            let small = line_height(size::SMALL);
            text.paint_in_line(
                &painter,
                pos2(
                    part.rect.min.x + 1.0 + look::SPACE[3],
                    part.rect.center().y - small / 2.0,
                ),
                small,
            );
        } else {
            icons::paint(
                &ui,
                if index == 0 { Icon::Minus } else { Icon::Plus },
                Rect::from_center_size(part.rect.center(), vec2(size::GLYPH, size::GLYPH)),
                ink,
            );
        }
        if activated(&ui, &response, false) && part.offered {
            match index {
                0 => state.zoom.step_down(now_time),
                1 => state.zoom.step_up(now_time),
                _ => state.zoom.reset(now_time),
            };
        }
    }
    // The figure, between the two things that move it.
    let figure = Text::new(
        &painter,
        &words.zoom_percent(percent),
        Face::Mono,
        size::TEXT,
        0.0,
        palette.ink,
    );
    figure.paint_in_line(
        &painter,
        pos2(
            now.center().x - figure.width() / 2.0,
            now.center().y - line / 2.0,
        ),
        line,
    );

    // A press beside the field and its button closes it.
    let pressed_beside = ui.input(|input| {
        input.pointer.any_pressed()
            && input
                .pointer
                .interact_pos()
                .is_some_and(|at| !sheet.contains(at) && !button.contains(at))
    });
    if pressed_beside {
        state.zoom_field = false;
    }
    let _ = whole;
}

#[cfg(test)]
#[cfg(feature = "mock")]
mod tests {
    use egui::Modifiers;
    use egui::accesskit::{HasPopup, Role};

    use super::*;
    use crate::shell::zoom::Zoom;
    use crate::testing::{Opening, Window};

    /// The made-up machine in a window of 1240 by 760 at a zoom
    /// (`testing.rs`).
    fn at(zoom: f64) -> Window {
        Opening::default().zoom(zoom).open()
    }

    /// The same in English.
    fn english_at(zoom: f64) -> Window {
        Opening::default().zoom(zoom).english().open()
    }

    /// What egui's focus is on.
    fn focused(window: &Window) -> Option<Id> {
        window.ctx().memory(egui::Memory::focused)
    }

    /// The bar's button, where it is drawn: the one named by the zoom that
    /// opens a dialog.
    fn button(window: &Window) -> Rect {
        window
            .find_all(Role::Button)
            .into_iter()
            .find(|button| {
                button.popup == Some(HasPopup::Dialog) && button.name.starts_with("Zoom")
            })
            .unwrap_or_else(|| panic!("the zoom's button is drawn"))
            .rect
    }

    /// The keyboard brought to the bar's button with Shift+Tab from where
    /// nothing has it, as somebody reaches the end of the window.
    fn reached(window: &mut Window) {
        for _ in 0..6 {
            if focused(window) == Some(button_id()) {
                return;
            }
            window.key_with(Modifiers::SHIFT, Key::Tab);
        }
        panic!("the zoom's button is reached from the end of the window");
    }

    /// Whether a text is painted, after the time a tip takes to open.
    fn painted(window: &mut Window, text: &str) -> bool {
        window.run(5);
        window.texts().iter().any(|painted| painted == text)
    }

    /// The field opened by a press on the bar's button.
    fn opened(window: &mut Window) {
        let button = button(window);
        window.press_at(button.center());
        assert!(window.state.zoom_field);
    }

    /// The two steps, a glyph each, say their name to the pointer as their
    /// glyph's caption.
    #[test]
    fn the_steps_say_their_names_to_the_pointer() {
        let mut window = at(1.1);
        opened(&mut window);
        let speech = window.state.speech;
        let field = window.find(Role::Dialog, speech.zoom()).rect;
        let steps: Vec<(Rect, String)> = window
            .find_all(Role::Button)
            .into_iter()
            .filter(|button| field.contains_rect(button.rect))
            .map(|button| (button.rect, button.name))
            .collect();
        assert_eq!(steps.len(), 3, "{steps:?}");
        // Painted once the pointer has rested on it, as a system tooltip
        // waits before it opens.
        let rested = |window: &mut Window, at: egui::Pos2, name: &str| {
            window.hover(at);
            let until = window.time() + 0.6;
            window.run_to(until);
            window.texts().iter().any(|painted| painted == name)
        };
        for (rect, name) in &steps[..2] {
            assert!(rested(&mut window, rect.center(), name), "{name}");
        }
    }

    /// The field opens on a press, takes the keyboard to itself, walks Tab
    /// round its three buttons, steps from them, and closes on Escape with
    /// the keyboard back on the button.
    #[test]
    fn the_field_keeps_the_keyboard_and_gives_it_back_to_the_button() {
        let mut window = at(1.1);
        opened(&mut window);
        window.frame(vec![egui::Event::PointerGone]);
        assert_eq!(focused(&window), Some(field_id()));
        window.key(Key::Tab);
        assert_eq!(focused(&window), Some(part_id(0)));
        window.key(Key::Tab);
        assert_eq!(focused(&window), Some(part_id(1)));
        window.key(Key::Enter);
        assert_eq!(window.state.zoom.percent(), 125);
        assert!(window.state.zoom_field, "a press inside keeps it open");
        window.key(Key::Tab);
        window.key(Key::Tab);
        assert_eq!(focused(&window), Some(part_id(0)), "round from the last");
        window.key_with(Modifiers::SHIFT, Key::Tab);
        assert_eq!(focused(&window), Some(part_id(2)));
        window.key(Key::Escape);
        assert!(!window.state.zoom_field);
        assert_eq!(focused(&window), Some(button_id()));
        // Opened by Enter on the button, and back to 100 % from its last
        // button: the button and the field go, and the keyboard lands on the
        // page.
        window.key(Key::Enter);
        assert!(window.state.zoom_field);
        window.key_with(Modifiers::SHIFT, Key::Tab);
        window.key(Key::Enter);
        window.run(1);
        assert_eq!(window.state.zoom.away(), None);
        assert!(!window.state.zoom_field);
        assert_eq!(window.state.focus.landed(), Some(Landing::Title));
    }

    /// "Says that a press opens something, and
    /// that it is closed".
    #[test]
    fn a_press_opens_something_and_it_is_closed() {
        let window = at(1.1);
        let button = window.find(Role::Button, "Zoom 110 %, ändern");
        assert_eq!(button.popup, Some(HasPopup::Dialog));
        assert_eq!(button.expanded, Some(false));
        assert!(window.try_find(Role::Dialog, "Zoom").is_none());
    }

    /// "stands after the list of facts and not inside it": read after
    /// every fact of the bar, the two with a sentence behind them among
    /// them, and before the strip's button.
    #[test]
    fn it_stands_after_the_list_of_facts() {
        let window = at(1.5);
        let read = window.widgets();
        let at = |name: &str| {
            read.iter()
                .position(|widget| widget.name == name)
                .unwrap_or_else(|| panic!("{name} is read"))
        };
        let zoom = at("Zoom 150 %, ändern");
        assert!(zoom > at("aktiv"));
        assert!(zoom > at("1 Hz"));
        assert!(zoom < at("Protokoll (Strg+J)"));
    }

    /// "says what a press is for in a tip the keyboard reaches, not in a
    /// title".
    #[test]
    fn a_tip_the_keyboard_reaches_says_what_a_press_is_for() {
        let mut window = at(1.1);
        reached(&mut window);
        assert!(painted(&mut window, "Zoom ändern"));
        let said = window.state.speech.zoom_change();
        assert!(painted(&mut window, said));
    }

    /// "closes on a second press of the bar's button".
    #[test]
    fn a_second_press_of_the_bar_s_button_closes_it() {
        let mut window = at(1.1);
        opened(&mut window);
        let button = button(&window);
        window.press_at(button.center());
        assert!(!window.state.zoom_field);
        assert!(window.try_find(Role::Dialog, "Zoom").is_none());
        let button = window.find(Role::Button, "Zoom 110 %, ändern");
        assert_eq!(button.expanded, Some(false));
    }

    /// "takes the button's tip down when it is opened from the keyboard".
    #[test]
    fn opened_from_the_keyboard_the_button_s_tip_goes() {
        let mut window = at(1.1);
        reached(&mut window);
        assert!(painted(&mut window, "Zoom ändern"));
        window.key(Key::Enter);
        assert!(window.state.zoom_field);
        assert_eq!(focused(&window), Some(field_id()));
        assert!(!painted(&mut window, "Zoom ändern"));
    }

    /// "keeps the button's tip quiet while it is open and when it has just
    /// closed": the pointer crossing it while the field stands, the
    /// keyboard coming back to it on Escape; left and come back to, it
    /// says what it is for again.
    #[test]
    fn the_button_s_tip_keeps_quiet_while_open_and_just_closed() {
        let mut window = at(1.1);
        reached(&mut window);
        window.key(Key::Enter);
        assert!(window.state.zoom_field);
        let button = button(&window);
        window.hover(button.center());
        window.hover(button.center() + vec2(2.0, 0.0));
        assert!(!painted(&mut window, "Zoom ändern"));
        window.frame(vec![egui::Event::PointerGone]);
        window.key(Key::Escape);
        assert_eq!(focused(&window), Some(button_id()));
        assert!(!painted(&mut window, "Zoom ändern"));
        window.key(Key::Tab);
        assert_ne!(focused(&window), Some(button_id()));
        window.key_with(Modifiers::SHIFT, Key::Tab);
        assert_eq!(focused(&window), Some(button_id()));
        assert!(painted(&mut window, "Zoom ändern"));
    }

    /// "lands the focus the same way where it stood on the bar's button":
    /// Ctrl+0 with the keyboard on the button and the field closed.
    #[test]
    fn back_at_100_per_cent_from_the_button_the_focus_lands_on_the_heading() {
        let mut window = at(1.5);
        reached(&mut window);
        window.ctrl(Key::Num0);
        window.run(1);
        assert!(
            window
                .try_find(Role::Button, "Zoom 150 %, ändern")
                .is_none()
        );
        assert_eq!(window.state.focus.landed(), Some(Landing::Title));
        let on = window
            .focused()
            .unwrap_or_else(|| panic!("the keyboard is somewhere"));
        assert_eq!((on.role, on.name.as_str()), (Role::Heading, "Übersicht"));
    }

    /// "leaves the focus alone where it was somewhere else": Ctrl+0 while
    /// the keyboard is on the header's field.
    #[test]
    fn back_at_100_per_cent_a_focus_elsewhere_stays() {
        let mut window = at(1.5);
        window.key(Key::Tab);
        window.key(Key::Tab);
        let before = window.focused().map(|widget| widget.name);
        assert_eq!(before.as_deref(), Some("Suchen oder Befehl …"));
        window.ctrl(Key::Num0);
        window.run(1);
        assert!(
            window
                .try_find(Role::Button, "Zoom 150 %, ändern")
                .is_none()
        );
        assert_eq!(window.focused().map(|widget| widget.name), before);
    }

    /// "comes back closed when the zoom leaves 100 % again": the field that
    /// was open when the button went is not open when it returns.
    #[test]
    fn it_comes_back_closed_when_the_zoom_leaves_100_per_cent_again() {
        let mut window = at(1.5);
        opened(&mut window);
        window.state.zoom = Zoom::from_stored(Some(1.0));
        window.run(2);
        assert!(window.try_find(Role::Dialog, "Zoom").is_none());
        window.state.zoom = Zoom::from_stored(Some(1.1));
        window.run(2);
        let button = window.find(Role::Button, "Zoom 110 %, ändern");
        assert_eq!(button.expanded, Some(false));
        assert!(window.try_find(Role::Dialog, "Zoom").is_none());
        assert!(!window.state.zoom_field);
    }

    /// "Says what a press is for in its tip", in English.
    #[test]
    fn in_english_the_tip_says_what_a_press_is_for() {
        let mut window = english_at(1.5);
        reached(&mut window);
        assert!(painted(&mut window, "Change zoom"));
    }

    /// "names the three buttons of the field in English, with the keys as
    /// an English keyboard has them": named so, the figure "150 %", and no
    /// German word in the field or on the button.
    #[test]
    fn in_english_the_field_s_three_buttons_are_named_with_english_keys() {
        let mut window = english_at(1.5);
        opened(&mut window);
        let field = window.find(Role::Dialog, "Zoom").rect;
        let named: Vec<String> = window
            .find_all(Role::Button)
            .into_iter()
            .filter(|button| field.contains_rect(button.rect))
            .map(|button| button.name)
            .collect();
        assert_eq!(
            named,
            [
                "Zoom out (Ctrl+Minus)",
                "Zoom in (Ctrl+Plus)",
                "Reset zoom to 100 % (Ctrl+0)"
            ]
        );
        assert!(window.texts().iter().any(|text| text == "150 %"));
        let german = [
            "Strg",
            "ändern",
            "vergrößern",
            "verkleinern",
            "zurücksetzen",
        ];
        for widget in window.widgets() {
            assert!(
                !german.iter().any(|word| widget.name.contains(word)),
                "{widget:?}"
            );
        }
    }
}

/// The zoom on the window against the made-up
/// service (`testing.rs`), the cases [`tests`] and the zoom's own tests
/// (`shell/zoom.rs`) did not hold: the field over the open strip, the
/// button's tip under the pointer, the settings page's list and the bar
/// following each other, Ctrl+0 with the field open, and a press beside the
/// field. The window zooms itself (`Zoom::factor`), which the tests' window
/// applies every frame.
#[cfg(test)]
#[cfg(feature = "mock")]
mod pressed {
    use egui::accesskit::{HasPopup, Role};
    use egui::{Key, Rect, pos2};

    use crate::preferences::{LogStrip, Preferences};
    use crate::shell::focus::Landing;
    use crate::testing::{Opening, Widget, Window};

    /// The bar's button, the one named by the zoom that opens a dialog.
    fn button(window: &Window) -> Option<Widget> {
        window.find_all(Role::Button).into_iter().find(|button| {
            button.popup == Some(HasPopup::Dialog) && button.name.starts_with("Zoom")
        })
    }

    fn button_rect(window: &Window) -> Rect {
        button(window)
            .unwrap_or_else(|| panic!("the zoom's button is drawn"))
            .rect
    }

    /// The field, where it stands.
    fn field(window: &Window) -> Option<Rect> {
        window
            .try_find(Role::Dialog, "Zoom")
            .map(|field| field.rect)
    }

    /// The field opened by a press on the bar's button.
    fn opened(window: &mut Window) -> Rect {
        let button = button_rect(window);
        window.press_at(button.center());
        field(window).unwrap_or_else(|| panic!("the field opened"))
    }

    /// Whether the button's tip is painted, after the time a tip takes.
    fn tip(window: &mut Window) -> bool {
        let until = window.time() + 0.7;
        window.leap_to(until);
        window.run(1);
        window.texts().iter().any(|text| text == "Zoom ändern")
    }

    /// "the field lies over the strip with the log as well": with the strip
    /// open, where the field stands over the bar's upper edge, every point
    /// of the field is the field's.
    #[test]
    fn the_field_lies_over_the_strip_with_the_log() {
        let mut window = Opening {
            preferences: Preferences {
                log_strip: Some(LogStrip {
                    open: true,
                    height: None,
                    follow: false,
                }),
                ..Preferences::default()
            },
            ..Opening::default()
        }
        .zoom(1.1)
        .open();
        let strip = window
            .find(Role::Region, window.state.speech.log_strip())
            .rect;
        let field = opened(&mut window);
        assert!(field.intersects(strip), "{field:?} {strip:?}");
        let (sampled, covered) = window.cover_of(field);
        assert!(sampled > 20, "{sampled}");
        assert_eq!(covered, []);
    }

    /// "the button says what a press is for, to a pointer and to the
    /// keyboard, and not over its open field", the pointer's half: resting
    /// on the button opens "Zoom ändern", moving off takes it away, and with
    /// the field open the pointer on the button opens nothing. (The
    /// keyboard's half is `a_tip_the_keyboard_reaches_says_what_a_press_is_for`,
    /// the ring on screen the pictures'.)
    #[test]
    fn the_button_says_what_a_press_is_for_to_the_pointer_and_not_over_its_field() {
        let mut window = Opening::default().zoom(1.25).open();
        let named = button(&window).map(|button| button.name);
        assert_eq!(named.as_deref(), Some("Zoom 125 %, ändern"));
        let button = button_rect(&window);
        window.hover(button.center());
        assert!(tip(&mut window));
        window.hover(pos2(600.0, 300.0));
        assert!(!tip(&mut window));
        window.hover(pos2(600.0, 300.0));
        let _ = opened(&mut window);
        window.hover(pos2(600.0, 300.0));
        window.hover(button.center());
        assert!(!tip(&mut window));
    }

    /// "the field closes on Escape and on a press beside it, and the button
    /// has the keyboard again", the press beside: with the field open, a
    /// press on the page closes it, and the zoom it showed stays.
    #[test]
    fn a_press_beside_the_field_closes_it() {
        let mut window = Opening::default().zoom(1.25).open();
        let _ = opened(&mut window);
        window.press_at(pos2(400.0, 300.0));
        assert_eq!(field(&window), None);
        assert_eq!(
            button(&window).map(|button| button.name).as_deref(),
            Some("Zoom 125 %, ändern")
        );
    }

    /// "the settings page shows the zoom in force, and sets one": at 110 %
    /// the list says 110 %; 150 % picked, the bar's button says 150 % and
    /// the list keeps it; a step down in the bar's field moves the list to
    /// 125 %; 100 % picked, the bar's button goes and the list says 100 %.
    /// (The list's seventeen steps and its description are
    /// `the_zoom_list_offers_the_steps…` in `pages/settings/window.rs`.)
    #[test]
    fn the_settings_page_shows_the_zoom_in_force_and_sets_one() {
        let mut window = Opening::default().page("settings").zoom(1.1).open();
        let speech = window.state.speech;
        let list = |window: &Window| window.find(Role::ComboBox, speech.zoom()).value;
        assert_eq!(list(&window).as_deref(), Some("110 %"));

        window.press(Role::ComboBox, speech.zoom());
        window.press(Role::ListBoxOption, &speech.zoom_percent(150));
        window.run(2);
        assert_eq!(
            button(&window).map(|button| button.name).as_deref(),
            Some("Zoom 150 %, ändern")
        );
        assert_eq!(list(&window).as_deref(), Some("150 %"));

        let _ = opened(&mut window);
        let down = window
            .under(Role::Dialog, "Zoom")
            .into_iter()
            .find(|part| part.role == Role::Button)
            .unwrap_or_else(|| panic!("the step down"));
        window.press_at(down.rect.center());
        window.run(2);
        assert_eq!(list(&window).as_deref(), Some("125 %"));
        window.key(Key::Escape);

        window.press(Role::ComboBox, speech.zoom());
        window.press(Role::ListBoxOption, &speech.zoom_percent(100));
        window.run(2);
        assert_eq!(button(&window), None);
        assert_eq!(list(&window).as_deref(), Some("100 %"));
    }

    /// "Ctrl+0 with the field open closes it with the button, and lands the
    /// keyboard on the page": at 150 % with the keyboard in the open field,
    /// Ctrl+0 takes the button and the field away, and the keyboard is on
    /// the page's heading.
    #[test]
    fn ctrl_0_with_the_field_open_closes_it_and_lands_on_the_page() {
        let mut window = Opening::default().zoom(1.5).open();
        let _ = opened(&mut window);
        window.frame(vec![egui::Event::PointerGone]);
        window.ctrl(Key::Num0);
        window.run(1);
        assert_eq!(button(&window), None);
        assert_eq!(field(&window), None);
        assert_eq!(window.state.focus.landed(), Some(Landing::Title));
        let on = window
            .focused()
            .unwrap_or_else(|| panic!("the keyboard is somewhere"));
        assert_eq!((on.role, on.level), (Role::Heading, Some(1)), "{on:?}");
    }

    /// The facts the status bar paints, by their names.
    fn facts(window: &Window) -> Vec<String> {
        let bar = window.find(Role::ContentInfo, "Zustand des Dienstes").rect;
        window
            .painted()
            .into_iter()
            .filter(|(_, rect)| bar.contains_rect(*rect))
            .map(|(text, _)| text)
            .collect()
    }

    /// "the bar drops its last facts sooner while the zoom is said", at
    /// 150 %: at 1240 points everything stands; at 760 the cycles give way
    /// to the zoom's button; at 380 - 760 at 200 % - the
    /// running time too, and the control, the profile and the button stay.
    /// Back at 100 % by the button and "100 %", 760 points keep the cycles
    /// again. The tests' window is sized in the points it lays out in,
    /// whatever its zoom.
    #[test]
    fn the_bar_drops_its_last_facts_sooner_while_the_zoom_is_said() {
        let mut window = Opening::default().zoom(1.5).open();
        let has = |window: &Window, word: &str| facts(window).iter().any(|text| text == word);
        assert!(button(&window).is_some());
        assert!(has(&window, "Zyklen"), "{:?}", facts(&window));
        assert!(has(&window, "Laufzeit"));
        window.resize(760.0, 760.0);
        assert!(!has(&window, "Zyklen"), "{:?}", facts(&window));
        assert!(has(&window, "Laufzeit"));
        window.resize(380.0, 760.0);
        assert!(!has(&window, "Laufzeit"), "{:?}", facts(&window));
        assert!(has(&window, "Regelung"));
        assert!(has(&window, "Profil"));
        assert!(button(&window).is_some());
        window.resize(760.0, 760.0);
        let _ = opened(&mut window);
        let back = window
            .under(Role::Dialog, "Zoom")
            .into_iter()
            .rfind(|part| part.role == Role::Button)
            .unwrap_or_else(|| panic!("the field's \"100 %\""));
        window.press_at(back.rect.center());
        window.run(2);
        assert!(button(&window).is_none());
        assert!(has(&window, "Zyklen"), "{:?}", facts(&window));
    }
}

/// The zoom's boxes: the probes that measure the button in the status
/// bar, its field over it and the settings page's row, on the window
/// against the made-up service (`testing.rs`). The window is sized in the
/// points it lays out in.
#[cfg(test)]
#[cfg(feature = "mock")]
mod measured {
    use egui::accesskit::{HasPopup, Role};
    use egui::{Key, Rect};

    use crate::testing::{CTRL, Opening, Widget, Window};

    const STRIP: &str = "Protokoll (Strg+J)";
    const BACK: &str = "Zoom auf 100 % zurücksetzen (Strg+0)";

    /// How far two edges may be apart and still be one edge: close to one
    /// place.
    const CLOSE: f32 = 0.05;

    /// The field's size, measured on 2026-10-11.
    const FIELD_WIDTH: f32 = 191.4;
    const FIELD_HEIGHT: f32 = 38.0;

    fn bar(window: &Window) -> Rect {
        window.find(Role::ContentInfo, "Zustand des Dienstes").rect
    }

    fn button(window: &Window) -> Option<Widget> {
        window.find_all(Role::Button).into_iter().find(|button| {
            button.popup == Some(HasPopup::Dialog) && button.name.starts_with("Zoom")
        })
    }

    fn button_rect(window: &Window) -> Rect {
        button(window)
            .unwrap_or_else(|| panic!("the zoom's button"))
            .rect
    }

    fn field(window: &Window) -> Option<Rect> {
        window
            .try_find(Role::Dialog, "Zoom")
            .map(|field| field.rect)
    }

    /// Nothing the window paints or tells of reaches past its right edge;
    /// of the page under the bar only where `page`.
    fn fits(window: &Window, page: bool) -> bool {
        let edge = window.size().x + 0.5;
        let main = window.find(Role::Main, "").rect;
        let held = window.under(Role::Main, "");
        window
            .drawn()
            .iter()
            .filter(|drawn| page || !main.expand(0.5).contains_rect(drawn.clip))
            .all(|drawn| drawn.rect.max.x <= edge)
            && window
                .widgets()
                .iter()
                .filter(|widget| page || !held.contains(widget))
                .all(|widget| widget.rect.max.x <= edge)
    }

    /// The right edges of the bar's facts: every word it holds that is
    /// neither of its two buttons.
    fn facts(window: &Window) -> Vec<f32> {
        window
            .under(Role::ContentInfo, "Zustand des Dienstes")
            .into_iter()
            .filter(|widget| {
                matches!(widget.role, Role::Label | Role::Button)
                    && widget.name != STRIP
                    && !(widget.popup == Some(HasPopup::Dialog) && widget.name.starts_with("Zoom"))
            })
            .map(|widget| widget.rect.max.x)
            .collect()
    }

    /// "at 1240/760/380 px the zoom stands in the status bar, and the bar
    /// is the bar it was": at 110 %, named "Zoom 110 %, ändern", a dialog
    /// behind it and closed; half a margin before the strip's button where
    /// that is offered (600 and wider), 14 from the window's edge where it
    /// is not; 24 high inside the bar, no wider than the 110 the
    /// thresholds were moved by less its margin, the facts a margin before
    /// it and nothing past the edge. A press opens the field and moves
    /// neither the bar nor the button; "100 %" takes button and field away
    /// and leaves the bar as it was.
    #[test]
    fn the_zoom_stands_in_the_status_bar() {
        for width in [1240.0, 760.0, 380.0] {
            let mut window = Opening::default().zoom(1.1).size(width, 760.0).open();
            let said = button(&window).unwrap_or_else(|| panic!("{width}: the button"));
            assert_eq!(said.name, "Zoom 110 %, ändern", "{width}");
            assert_eq!(said.expanded, Some(false), "{width}");
            let with_it = bar(&window);
            let it = said.rect;
            let beside = window.try_find(Role::Button, STRIP).map(|strip| strip.rect);
            assert_eq!(beside.is_some(), width >= 600.0, "{width}");
            let end = beside.map_or(width - 14.0, |strip| strip.min.x - 8.0);
            assert!((it.max.x - end).abs() <= CLOSE, "{width}: {it:?}");
            if let Some(strip) = beside {
                assert!((strip.max.x - (width - 14.0)).abs() <= CLOSE, "{width}");
            }
            assert!(
                it.min.y > with_it.min.y + 1.0 && it.max.y < with_it.max.y,
                "{width}"
            );
            assert!((it.height() - 24.0).abs() <= CLOSE, "{width}");
            assert!(it.width() + 16.0 <= 110.0, "{width}: {it:?}");
            let facts = facts(&window);
            assert!(facts.len() >= 2, "{width}: {facts:?}");
            for right in facts {
                assert!(right <= it.min.x - 16.0 + 0.5, "{width}: {right}");
            }
            assert!(fits(&window, true), "{width}");
            window.press_at(it.center());
            assert!(field(&window).is_some(), "{width}");
            let opened = button(&window).unwrap_or_else(|| panic!("{width}: the button"));
            assert_eq!(opened.expanded, Some(true), "{width}");
            assert_eq!((bar(&window), opened.rect), (with_it, it), "{width}");
            window.press(Role::Button, BACK);
            window.run(2);
            assert!(
                button(&window).is_none() && field(&window).is_none(),
                "{width}"
            );
            assert!((with_it.height() - 30.0).abs() < 0.01, "{width}");
            assert_eq!(bar(&window), with_it, "{width}");
            assert!(fits(&window, true), "{width}");
        }
    }

    /// "at 1240/760/380/310 px a press opens the field over the status
    /// bar, inside the window and under nothing": its three buttons and the
    /// figure in one row, each right of the one before and on one line;
    /// 6 over the button and over the bar, 8 in from the window's edges,
    /// its right edge on the button's, the size it was measured at; covered
    /// by nothing; each button 24 by 24 at least; and nothing past the
    /// edge - of the frame alone at 310, where the overview's heads of its
    /// charts reach past the window.
    #[test]
    fn a_press_opens_the_field_over_the_status_bar() {
        for width in [1240.0, 760.0, 380.0, 310.0] {
            let mut window = Opening::default().zoom(1.1).size(width, 760.0).open();
            let below = button_rect(&window);
            window.press_at(below.center());
            let it = field(&window).unwrap_or_else(|| panic!("{width}: the field"));
            let buttons: Vec<Rect> = window
                .find_all(Role::Button)
                .into_iter()
                .filter(|button| it.contains_rect(button.rect))
                .map(|button| button.rect)
                .collect();
            assert_eq!(buttons.len(), 3, "{width}");
            // The figure by its line's box, a status: what a screen reader is told is its
            // letters' box, with half the rest of the line, rounded down,
            // above it (`shell/text.rs`).
            let letters = window
                .widgets()
                .into_iter()
                .find(|widget| widget.name == "110 %" && it.contains_rect(widget.rect))
                .unwrap_or_else(|| panic!("{width}: the figure"))
                .rect;
            let line = crate::shell::text::line_height(crate::look::size::TEXT);
            let top = letters.min.y - ((line - letters.height()) / 2.0).floor();
            let figure = Rect::from_min_max(
                egui::pos2(letters.min.x, top),
                egui::pos2(letters.max.x, top + line),
            );
            let row = [buttons[0], figure, buttons[1], buttons[2]];
            for pair in row.windows(2) {
                assert!(pair[1].min.x >= pair[0].max.x, "{width}: {row:?}");
                assert!(
                    (pair[1].center().y - row[0].center().y).abs() <= 0.5,
                    "{width}: {row:?}"
                );
            }
            let bar = bar(&window);
            assert!(
                (it.max.y - (below.min.y - 6.0)).abs() <= 1.0,
                "{width}: {it:?}"
            );
            assert!(it.max.y < bar.min.y, "{width}");
            assert!(
                it.min.x >= 8.0 && it.max.x <= width - 8.0 && it.min.y >= 8.0,
                "{width}"
            );
            assert!((it.max.x - below.max.x).abs() <= 1.0, "{width}");
            assert!((it.width() - FIELD_WIDTH).abs() <= 0.5, "{width}: {it:?}");
            assert!((it.height() - FIELD_HEIGHT).abs() <= 0.5, "{width}: {it:?}");
            let (sampled, covered) = window.cover_of(it);
            assert!(sampled > 20, "{width}: {sampled}");
            assert_eq!(covered, [], "{width}");
            for one in &buttons {
                assert!(
                    one.width() >= 24.0 && one.height() >= 24.0,
                    "{width}: {one:?}"
                );
            }
            assert!(fits(&window, width > 310.0), "{width}");
        }
    }

    /// At 190 px, which is 760 at 400 %, the bar gives way: at 190 and at
    /// 152 the button stands 14 in from the window's edge, on screen. What
    /// the field, 191.4 wide, does in a window narrower than its row is an
    /// open question. Ctrl+0 takes the button away (the rest is
    /// `zoom.rs`'s).
    #[test]
    fn at_190_the_bar_s_end_stays_in_the_window() {
        let mut window = Opening::default().zoom(4.0).size(190.0, 760.0).open();
        let said = button(&window).unwrap_or_else(|| panic!("the button"));
        assert_eq!(said.name, "Zoom 400 %, ändern");
        assert!(
            (said.rect.max.x - (190.0 - 14.0)).abs() <= CLOSE,
            "{:?}",
            said.rect
        );
        window.resize(152.0, 760.0);
        assert!((button_rect(&window).max.x - (152.0 - 14.0)).abs() <= CLOSE);
        window.key_with(CTRL, Key::Num0);
        window.run(2);
        assert!(button(&window).is_none());
    }

    /// "at 1240/760 px the settings row stands in its card and nothing
    /// scrolls sideways": at 110 %, the zoom's list as wide as the
    /// language's above it, in the same column, under it.
    #[test]
    fn the_settings_row_stands_in_its_card() {
        for width in [1240.0, 760.0] {
            let window = Opening::default()
                .zoom(1.1)
                .page("settings")
                .size(width, 760.0)
                .open();
            let mine = window.find(Role::ComboBox, "Zoom").rect;
            let above = window.find(Role::ComboBox, "Sprache").rect;
            assert!((mine.min.x - above.min.x).abs() <= CLOSE, "{width}");
            assert!((mine.max.x - above.max.x).abs() <= CLOSE, "{width}");
            assert!(mine.min.y > above.max.y, "{width}");
            assert!(fits(&window, true), "{width}");
        }
    }
}
