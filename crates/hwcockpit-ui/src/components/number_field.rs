// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A number field of a curve's settings in the curve editor, alike in every
//! panel -
//! 68 px wide, 2 px above and below and 6 px beside, an edge of
//! `line_strong` with a corner of 4 on `bg_sunken`, the figures in the mono
//! face at `size::TEXT`; the edge in the accent while it has the keyboard.
//!
//! **Taken when the field is done, not while it is typed into**, in every
//! panel: on Enter, or when the keyboard leaves it. What was typed
//! is kept by the field's id until then, and dropped afterwards, so that the
//! field shows what became of the number - the curve's - and not what was
//! typed. An emptied field, or one that holds no number, says nothing: it is
//! somebody about to type, not a value of nought. A field looked at and left
//! without a key says nothing either.
//!
//! **Stepped** ([`Spin`]: the field's step, its least and its most),
//! measured on 2026-11-02: the arrow keys up and down step once and are
//! taken at once; a number between the steps goes to the next one in that
//! direction, counted from `min` or from nought; an emptied field counts
//! from nought; nothing goes past `max` or under `min`, and from beyond
//! either nothing moves further out. [`Spin::ANY`] steps by one from where
//! the number stands. Page up, page down, Home and End do nothing.
//!
//! **The spin buttons** stand in the field's content box at its right end
//! while the pointer is over the field or the field has the keyboard: 15 px
//! wide and as tall as the content box, the two halves split at its middle,
//! in the colours measured for the scheme in force, the half under the pointer
//! in the stronger ink. A press steps once, gives the field the keyboard,
//! and is taken at once; held, it steps again after 250 ms and every 50 ms
//! after that. The room is kept for them whether or not they are drawn.
//!
//! **Not built yet:** the wheel over a field that has the keyboard, which
//! would step it and be taken only when the field is left.

use egui::{Id, Key, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, TextEdit, Ui, pos2};

use crate::look::{self, Palette, size};
use crate::shell::focus::{Focus, Ring};
use crate::shell::text::{Face, Text, line_height};
use crate::shell::{radius, snapped};

/// The field's width.
pub(crate) const WIDTH: f32 = 68.0;

/// Its height: a line of the mono face at 12 px (14 px, the face's own
/// line), the padding and the edge - 20 px, as measured.
pub(crate) const HEIGHT: f32 = 20.0;

/// The padding at either side (6 px).
const PAD: f32 = look::SPACE[2];

/// The corner.
const CORNER: f32 = 4.0;

/// The spin buttons' width; their colours in the dark scheme and the light
/// one - the ground, the arrow, the arrow of the half under the pointer
/// (measured on 2026-11-02) - are the theme's controls'
/// (`look::Controls::spin`).
pub(crate) const SPIN: f32 = 15.0;

/// How long a held spin button waits before it steps again, and how often
/// it steps after that, in seconds.
const REPEAT_AFTER: f64 = 0.25;
const REPEAT_EVERY: f64 = 0.05;

/// How a field steps: by how much, and between which bounds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Spin {
    /// The step; nothing for a field of any step, which steps by one and
    /// keeps no grid.
    pub(crate) step: Option<f64>,
    pub(crate) min: Option<f64>,
    pub(crate) max: Option<f64>,
}

impl Spin {
    /// A field with `step` and nothing else.
    pub(crate) const fn by(step: f64) -> Self {
        Self {
            step: Some(step),
            min: None,
            max: None,
        }
    }

    /// Any number: stepped by one from where it stands.
    pub(crate) const ANY: Self = Self {
        step: None,
        min: None,
        max: None,
    };

    /// The same between `min` and `max`.
    pub(crate) const fn within(self, min: Option<f64>, max: Option<f64>) -> Self {
        Self { min, max, ..self }
    }

    /// The number `count` steps up - down where negative - from `value`,
    /// nothing being an emptied field, for the arrow keys and the spin
    /// buttons. Nothing where it would not move.
    pub(crate) fn stepped(self, value: Option<f64>, count: i32) -> Option<f64> {
        let up = count > 0;
        let current = value.unwrap_or(0.0);
        // From beyond an end nothing moves further out.
        if (up && self.max.is_some_and(|max| current >= max))
            || (!up && self.min.is_some_and(|min| current <= min))
        {
            return None;
        }
        let base = self.min.unwrap_or(0.0);
        let mut next = match self.step {
            None => current + f64::from(count),
            Some(step) => {
                let steps = (current - base) / step;
                let from = if (steps - steps.round()).abs() < 1e-9 {
                    steps.round()
                } else if up {
                    steps.floor()
                } else {
                    steps.ceil()
                };
                base + (from + f64::from(count)) * step
            }
        };
        if let Some(max) = self.max {
            let highest = self.step.map_or(max, |step| {
                base + ((max - base) / step + 1e-9).floor() * step
            });
            next = next.min(highest);
        }
        if let Some(min) = self.min {
            next = next.max(min);
        }
        // The grid's own figures, not a float's tail: 1.05, not
        // 1.0500000000000003.
        let next = (next * 1e9).round() / 1e9;
        ((next - current).abs() > 1e-12 || value.is_none()).then_some(next)
    }
}

/// A number as a number field shows it: the shortest that
/// reads back as the stored value, which the configuration keeps as an f32.
pub(crate) fn shown(value: f32) -> String {
    format!("{value}")
        .parse::<f64>()
        .map_or_else(|_| format!("{value}"), crate::words::shared::as_written)
}

/// A number as typed into a field, with either separator; nothing for an
/// emptied field or one that holds no number.
pub(crate) fn typed_number(text: &str) -> Option<f64> {
    text.trim()
        .replace(',', ".")
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
}

/// Draws the field in `rect`, showing `shown` while nothing is typed into
/// it, stepped as `spin` says; says the number taken, if this frame took
/// one.
pub(crate) fn show(
    ui: &Ui,
    id: Id,
    rect: Rect,
    shown: &str,
    spin: Spin,
    palette: &Palette,
    focus: &mut Focus,
) -> Option<f64> {
    show_typed(ui, id, rect, shown, spin, palette, focus).and_then(|typed| typed_number(&typed))
}

/// The field's node as a spin button: its number, where it holds one, and
/// its bounds.
pub(crate) fn told(ui: &Ui, id: Id, value: Option<f64>, spin: Spin) {
    ui.ctx().accesskit_node_builder(id, |node| {
        node.set_role(egui::Role::SpinButton);
        if let Some(value) = value {
            node.set_numeric_value(value);
        }
        if let Some(min) = spin.min {
            node.set_min_numeric_value(min);
        }
        if let Some(max) = spin.max {
            node.set_max_numeric_value(max);
        }
        if let Some(step) = spin.step {
            node.set_numeric_value_step(step);
        }
    });
}

/// Names the field drawn under `id` by its label, once it is drawn.
pub(crate) fn name(ui: &Ui, id: Id, label: &str) {
    ui.ctx()
        .accesskit_node_builder(id, |node| node.set_label(label));
}

/// Whether something is typed into the field and not yet taken.
pub(crate) fn typing(ui: &Ui, id: Id) -> bool {
    ui.data(|data| data.get_temp::<String>(id.with("typed")).is_some())
}

/// The same, saying what was typed when the field is done, as it stands -
/// for a field whose emptied state means something (the hold time of
/// the output's behaviour, whose cleared field is its default).
pub(crate) fn show_typed(
    ui: &Ui,
    id: Id,
    rect: Rect,
    shown: &str,
    spin: Spin,
    palette: &Palette,
    focus: &mut Focus,
) -> Option<String> {
    let painter = ui.painter();
    let typed_id = id.with("typed");
    let focused = ui.ctx().memory(|memory| memory.has_focus(id));
    let boxed = snapped(ui, rect);
    painter.rect_filled(boxed, radius(CORNER), palette.bg_sunken);
    painter.rect_stroke(
        boxed,
        radius(CORNER),
        Stroke::new(
            1.0,
            if focused {
                palette.accent
            } else {
                palette.line_strong
            },
        ),
        StrokeKind::Inside,
    );
    let typed: Option<String> = ui.data(|data| data.get_temp(typed_id));
    let mut text = typed.clone().unwrap_or_else(|| shown.to_owned());
    let measure = Text::new(painter, "0", Face::Mono, size::TEXT, 0.0, palette.ink);
    let line = line_height(size::TEXT);
    let inner = Rect::from_min_max(
        pos2(
            rect.min.x + 1.0 + PAD,
            rect.center().y - measure.galley_baseline() + measure.baseline_in(line) - line / 2.0,
        ),
        pos2(rect.max.x - 1.0 - PAD, rect.max.y - 1.0),
    );
    let mut child = crate::shell::child(ui, inner, ui.clip_rect());
    let response = child.add(
        TextEdit::singleline(&mut text)
            .id(id)
            .font(look::mono(size::TEXT))
            .text_color(palette.ink)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .desired_width(inner.width() - SPIN),
    );
    focus.stop(ui, &response, Ring::around(rect, CORNER));
    crate::shell::access::field(&child, &response);
    // A number field is a spin button to a screen reader, its
    // number and its bounds said; named by its label where the caller says
    // it ([`name`]).
    told(ui, id, typed_number(&text), spin);
    if response.changed() {
        ui.data_mut(|data| data.insert_temp(typed_id, text.clone()));
    }
    if let Some(next) = stepped_to(ui, id, rect, response.has_focus(), &text, spin) {
        ui.data_mut(|data| data.remove_temp::<String>(typed_id));
        return Some(crate::words::shared::as_written(next));
    }
    let enter = response.has_focus() && ui.input(|input| input.key_pressed(Key::Enter));
    if response.lost_focus() || enter {
        return ui.data_mut(|data| data.remove_temp(typed_id));
    }
    None
}

/// What the arrow keys of a field that has the keyboard (`focused`) and its
/// spin buttons stepped `text` to in this frame, as `spin` steps; nothing
/// where nothing stepped, or the field holds something other than a number.
/// For a field drawn elsewhere as well (`point_table.rs`).
pub(crate) fn stepped_to(
    ui: &Ui,
    id: Id,
    rect: Rect,
    focused: bool,
    text: &str,
    spin: Spin,
) -> Option<f64> {
    let keyed = if focused {
        ui.input(|input| {
            if input.key_pressed(Key::ArrowUp) {
                1
            } else if input.key_pressed(Key::ArrowDown) {
                -1
            } else {
                0
            }
        })
    } else {
        0
    };
    let count = keyed + spin_buttons(ui, id, rect, focused);
    let from = typed_number(text);
    if count == 0 || !(text.trim().is_empty() || from.is_some()) {
        return None;
    }
    spin.stepped(from, count)
}

/// The spin buttons at the right end of the field's content box, drawn
/// while the pointer is over the field or `focused`; says how many steps
/// they gave in this frame, up counted positive. A press gives the field the
/// keyboard; a held one steps again after [`REPEAT_AFTER`] and every
/// [`REPEAT_EVERY`] after that.
fn spin_buttons(ui: &Ui, id: Id, rect: Rect, focused: bool) -> i32 {
    // The content box: inside the edge and the padding (2 px above and
    // below, 6 px beside).
    let content = Rect::from_min_max(
        pos2(rect.min.x + 1.0, rect.min.y + 1.0 + look::SPACE[0]),
        pos2(rect.max.x - 1.0 - PAD, rect.max.y - 1.0 - look::SPACE[0]),
    );
    let button = Rect::from_min_max(pos2(content.max.x - SPIN, content.min.y), content.max);
    // The halves meet half a pixel over the field's middle, as measured.
    let middle = rect.center().y - 0.5;
    let response = ui
        .interact(button, id.with("spin"), Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::Default);
    // The spin buttons are the field's own, no node of their own;
    // the field steps by its arrows and its value.
    crate::shell::access::ground(&response);
    let under = ui.input(|input| input.pointer.hover_pos());
    let half_of = |at: Pos2| if at.y < middle { 1 } else { -1 };
    let now = ui.input(|input| input.time);
    let held_id = id.with("spin held");
    let mut steps = 0;
    if response.is_pointer_button_down_on() {
        let held: Option<(f64, i32, u32)> = ui.data(|data| data.get_temp(held_id));
        match (held, under.filter(|at| button.contains(*at))) {
            (None, Some(at)) => {
                // The press: one step, and the keyboard.
                let half = half_of(at);
                steps = half;
                ui.memory_mut(|memory| memory.request_focus(id));
                ui.data_mut(|data| data.insert_temp(held_id, (now, half, 1u32)));
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(REPEAT_AFTER));
            }
            (Some((since, half, done)), Some(at)) if half_of(at) == half => {
                let held_for = now - since;
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "a count of steps in a few seconds"
                )]
                let due = if held_for < REPEAT_AFTER {
                    1
                } else {
                    2 + ((held_for - REPEAT_AFTER) / REPEAT_EVERY).floor() as u32
                };
                if due > done {
                    steps = half * i32::try_from(due - done).unwrap_or(0);
                    ui.data_mut(|data| data.insert_temp(held_id, (since, half, due)));
                }
                let next = if due == 1 {
                    REPEAT_AFTER - held_for
                } else {
                    REPEAT_EVERY
                };
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs_f64(next.max(0.0)));
            }
            _ => {}
        }
    } else {
        ui.data_mut(|data| data.remove_temp::<(f64, i32, u32)>(held_id));
    }
    // The press leaves the keyboard in the field, not on the buttons egui
    // would give it to as it lets go.
    if response.clicked() || response.drag_stopped() {
        ui.memory_mut(|memory| memory.request_focus(id));
    }
    if !(ui.rect_contains_pointer(rect) || focused) {
        return steps;
    }
    // The scheme in force, as egui draws it (`look::show_theme`).
    let [ground, arrow, hot] = look::controls(ui.visuals().dark_mode).spin;
    let painter = ui.painter();
    painter.rect_filled(button, egui::CornerRadius::ZERO, ground);
    let hot_half = under.filter(|at| button.contains(*at)).map(half_of);
    // The arrows: a rounded triangle in each half,
    // mirrored about the split, the upper one cut by the content box's top.
    let centre = button.center().x;
    let top = content.min.y;
    let up = vec![
        pos2(centre - 4.2, top + 5.0),
        pos2(centre - 4.2, top + 3.6),
        pos2(centre, top - 0.8),
        pos2(centre + 4.2, top + 3.6),
        pos2(centre + 4.2, top + 5.0),
    ];
    let down: Vec<Pos2> = up
        .iter()
        .rev()
        .map(|at| pos2(at.x, 2.0 * (top + 6.5) - at.y))
        .collect();
    let clipped = painter.with_clip_rect(button.intersect(painter.clip_rect()));
    for (points, half) in [(up, 1), (down, -1)] {
        let ink = if hot_half == Some(half) { hot } else { arrow };
        clipped.add(Shape::convex_polygon(points, ink, Stroke::NONE));
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A number is shown as the configuration holds it, without the f32's
    /// tail; what is typed takes either separator, and an emptied field is
    /// no number at all.
    #[test]
    fn a_field_shows_and_takes_numbers_as_written() {
        assert_eq!(shown(45.0), "45");
        assert_eq!(shown(33.3), "33.3");
        assert_eq!(shown(-5.0), "-5");
        assert_eq!(typed_number(" 54,5 "), Some(54.5));
        assert_eq!(typed_number("60"), Some(60.0));
        assert_eq!(typed_number(""), None);
        assert_eq!(typed_number("abc"), None);
    }

    /// The steps measured on 2026-11-02: onto the grid from
    /// `min` or nought, up to `max` and no further, nothing further out from
    /// beyond an end, an emptied field from nought, `any` by one off the
    /// grid.
    #[test]
    fn a_field_steps_as_measured() {
        let five = Spin::by(5.0).within(Some(0.0), Some(100.0));
        assert_eq!(five.stepped(Some(42.0), 1), Some(45.0));
        assert_eq!(five.stepped(Some(45.0), 1), Some(50.0));
        assert_eq!(five.stepped(Some(50.0), -1), Some(45.0));
        assert_eq!(five.stepped(Some(42.0), -1), Some(40.0));
        assert_eq!(five.stepped(Some(98.0), 1), Some(100.0));
        assert_eq!(five.stepped(Some(100.0), 1), None);
        assert_eq!(five.stepped(None, 1), Some(5.0));
        assert_eq!(five.stepped(Some(-7.0), -1), None);
        assert_eq!(five.stepped(Some(0.0), 20), Some(100.0));
        assert_eq!(Spin::ANY.stepped(Some(1.5), 1), Some(2.5));
        let hundredths = Spin::by(0.05).within(Some(0.0), Some(10.0));
        assert_eq!(hundredths.stepped(Some(1.0), 1), Some(1.05));
        assert_eq!(Spin::by(1.0).stepped(Some(7.0), 1), Some(8.0));
        // A maximum off the grid: the highest step under it.
        let off = Spin::by(10.0).within(Some(0.0), Some(95.0));
        assert_eq!(off.stepped(Some(88.0), 1), Some(90.0));
        assert_eq!(off.stepped(Some(90.0), 1), None);
    }
}
