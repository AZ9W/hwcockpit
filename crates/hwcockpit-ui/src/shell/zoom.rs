// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How far the window is zoomed.
//!
//! egui's zoom is a number the window sets
//! ([`egui::Context::set_zoom_factor`]): the factor here is the zoom in
//! force, a step sets it at once, and there is no report, no refusal and no
//! crossing to another screen's scale to guard against - egui-winit keeps
//! the scale and multiplies (`pixels_per_point`).
//!
//! What the window does with the number: the steps, which the keys, the
//! status bar's field and the palette step through ([`STEPS`]); the figure in
//! whole per cent; Ctrl with plus, minus, 0 and the wheel; and the zoom
//! written to `ui.json` as `zoom`, once it has stood still for a quarter of a
//! second (`SETTLES_IN`), and read back when the program starts, so that a
//! window opened from the tray comes at the zoom it was left at (`show` in
//! `tray.rs`). egui's own keys for its zoom, which step by a tenth, are
//! switched off (`look::apply`).

use egui::{Event, Key, MouseWheelUnit, Ui};

/// The factors the window steps through, 1 for 100 %, with Ctrl and plus,
/// minus or the wheel; a third and two thirds as fractions, not 0.33. Its
/// two ends are the bounds `ui.json` is held to as well (`zoom_of` in
/// `preferences.rs`, 0.25 to 5).
pub(crate) const STEPS: [f64; 17] = [
    0.25,
    1.0 / 3.0,
    0.5,
    2.0 / 3.0,
    0.75,
    0.8,
    0.9,
    1.0,
    1.1,
    1.25,
    1.5,
    1.75,
    2.0,
    2.5,
    3.0,
    4.0,
    5.0,
];

/// How long a zoom has to stand before it is written down, in seconds
/// (`SETTLES_IN`): the wheel sends a step per notch, and a scroll through
/// four of them is one write.
const SETTLES_IN: f64 = 0.25;

/// How far a precision touchpad has to scroll, in points, to make one step
/// with Ctrl held: the 120 of a mouse wheel's notch, which Windows hands to
/// winit as one line.
const POINTS_PER_STEP: f32 = 120.0;

/// A factor in whole per cent - the figure a person is shown, and the only
/// form in which two zooms are compared.
pub(crate) fn percent_of(factor: f64) -> u32 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a zoom between 25 and 500 per cent"
    )]
    let percent = (factor * 100.0).round().clamp(0.0, f64::from(u32::MAX)) as u32;
    percent
}

/// The window's zoom.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Zoom {
    /// The zoom in force, 1 for 100 %.
    factor: f64,
    /// What `ui.json` holds as far as this window knows, 1 where it holds
    /// nothing.
    written: f64,
    /// When the zoom last changed, in egui's time, while it is not written.
    changed_at: Option<f64>,
    /// What a precision touchpad has scrolled with Ctrl held and not yet
    /// stepped.
    scrolled: f32,
}

impl Default for Zoom {
    fn default() -> Self {
        Self::from_stored(None)
    }
}

impl Zoom {
    /// The zoom `ui.json` holds: a factor the window can have, or 100 %
    /// (`show` in `tray.rs`, through `zoom_of`).
    pub(crate) fn from_stored(stored: Option<f64>) -> Self {
        let factor = stored
            .and_then(|factor| crate::preferences::zoom_of(factor, 1.0))
            .unwrap_or(1.0);
        Self {
            factor,
            written: factor,
            changed_at: None,
            scrolled: 0.0,
        }
    }

    /// The zoom in force, as egui takes it.
    pub(crate) fn factor(&self) -> f32 {
        #[expect(clippy::cast_possible_truncation, reason = "a zoom between 0.25 and 5")]
        let factor = self.factor as f32;
        factor
    }

    /// The zoom in whole per cent (`percent`).
    pub(crate) fn percent(&self) -> u32 {
        percent_of(self.factor)
    }

    /// The figure to say: the zoom where it is not 100 % (`away`). A window
    /// as it ships has nothing to report.
    pub(crate) fn away(&self) -> Option<u32> {
        Some(self.percent()).filter(|percent| *percent != 100)
    }

    /// The next step up, as a factor - nothing at the top of the list
    /// (`larger`). The first step that is more in whole per cent, so a zoom
    /// between two steps goes to the next one above it.
    pub(crate) fn larger(&self) -> Option<f64> {
        let from = self.percent();
        STEPS.into_iter().find(|step| percent_of(*step) > from)
    }

    /// The next step down - nothing at the bottom of the list (`smaller`).
    pub(crate) fn smaller(&self) -> Option<f64> {
        let from = self.percent();
        STEPS
            .into_iter()
            .rev()
            .find(|step| percent_of(*step) < from)
    }

    /// Whether the way back to 100 % has anything to do (`resettable`).
    pub(crate) fn resettable(&self) -> bool {
        self.percent() != 100
    }

    /// One step up, and nothing at the top. Says whether it
    /// moved.
    pub(crate) fn step_up(&mut self, now: f64) -> bool {
        self.larger().is_some_and(|to| self.set_to(to, now))
    }

    /// One step down, and nothing at the bottom.
    pub(crate) fn step_down(&mut self, now: f64) -> bool {
        self.smaller().is_some_and(|to| self.set_to(to, now))
    }

    /// Back to 100 % (`reset`, which Ctrl+0 goes to).
    pub(crate) fn reset(&mut self, now: f64) -> bool {
        self.set_to(1.0, now)
    }

    /// One factor, within the bounds the window can have. Says whether the
    /// zoom changed.
    pub(crate) fn set_to(&mut self, factor: f64, now: f64) -> bool {
        let Some(factor) = crate::preferences::zoom_of(factor, 1.0) else {
            return false;
        };
        if percent_of(factor) == self.percent() && (factor - self.factor).abs() < 1e-9 {
            return false;
        }
        self.factor = factor;
        self.changed_at = Some(now);
        true
    }

    /// The window's keys for the zoom, wherever the focus is: Ctrl with plus,
    /// or with "=", which is plus without Shift, one step up, with minus one
    /// down, with 0 back to 100 %, and Ctrl with the wheel a step a notch.
    /// Ctrl and nothing else; 0 not on repeat, plus and minus on it. Taken
    /// from the input where they act. Says whether the
    /// zoom changed.
    ///
    /// Not behind a dialog either: a zoom changes the whole window, the
    /// dialog with it, and a dialog too large to read is exactly where
    /// somebody reaches for it.
    pub(crate) fn keys(&mut self, ui: &Ui) -> bool {
        let now = ui.input(|input| input.time);
        let mut moves: Vec<i8> = Vec::new();
        let mut scrolled = self.scrolled;
        ui.input_mut(|input| {
            input.events.retain(|event| {
                let step = match event {
                    Event::Key {
                        key,
                        pressed: true,
                        repeat,
                        modifiers,
                        ..
                    } if modifiers.command_only() => match key {
                        Key::Plus | Key::Equals => Some(1),
                        Key::Minus => Some(-1),
                        Key::Num0 if !repeat => Some(0),
                        _ => None,
                    },
                    Event::MouseWheel {
                        unit,
                        delta,
                        modifiers,
                        ..
                    } if modifiers.command_only() => {
                        match unit {
                            MouseWheelUnit::Line | MouseWheelUnit::Page => {
                                scrolled = 0.0;
                                (delta.y != 0.0).then_some(if delta.y > 0.0 { 1 } else { -1 })
                            }
                            MouseWheelUnit::Point => {
                                scrolled += delta.y;
                                if scrolled.abs() >= POINTS_PER_STEP {
                                    let up = scrolled > 0.0;
                                    scrolled = 0.0;
                                    Some(if up { 1 } else { -1 })
                                } else {
                                    // Taken all the same: the wheel with Ctrl
                                    // is the zoom's and scrolls nothing.
                                    Some(2)
                                }
                            }
                        }
                    }
                    _ => None,
                };
                match step {
                    Some(step) => {
                        moves.push(step);
                        false
                    }
                    None => true,
                }
            });
        });
        self.scrolled = scrolled;
        let mut changed = false;
        for step in moves {
            changed |= match step {
                1 => self.step_up(now),
                -1 => self.step_down(now),
                0 => self.reset(now),
                _ => false,
            };
        }
        changed
    }

    /// How long until a zoom that changed has stood still long enough to be
    /// written, in seconds; nothing where none waits.
    pub(crate) fn settle(&self, now: f64) -> Option<f64> {
        self.changed_at
            .map(|changed| (changed + SETTLES_IN - now).max(0.0))
    }

    /// The factor to write to `ui.json`, once it has stood still for
    /// `SETTLES_IN` - or at once with `now` past every wait, as the window
    /// closes - where it is not what was written.
    pub(crate) fn take_due(&mut self, now: f64) -> Option<f64> {
        let changed = self.changed_at?;
        if now < changed + SETTLES_IN {
            return None;
        }
        self.changed_at = None;
        let write = (percent_of(self.factor) != percent_of(self.written)
            || (self.factor - self.written).abs() > 1e-9)
            .then_some(self.factor);
        if let Some(factor) = write {
            self.written = factor;
        }
        write
    }
}

#[cfg(test)]
mod tests {
    use egui::{Context, Modifiers, RawInput, vec2};

    use super::*;

    /// The steps as the window says them.
    fn percents() -> Vec<u32> {
        STEPS.into_iter().map(percent_of).collect()
    }

    #[test]
    fn the_steps_are_the_engine_s_seventeen_from_the_least_zoom_to_the_most() {
        assert_eq!(
            percents(),
            vec![
                25, 33, 50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250, 300, 400, 500
            ]
        );
        assert_eq!(crate::preferences::zoom_of(STEPS[0], 1.0), Some(0.25));
        assert_eq!(crate::preferences::zoom_of(STEPS[16], 1.0), Some(5.0));
    }

    #[test]
    fn a_factor_is_compared_in_whole_per_cent() {
        assert_eq!(percent_of(1.100_000_023_841_858), 110);
        assert_eq!(percent_of(0.333_333_343_267_440_8), 33);
        let zoom = Zoom::from_stored(Some(1.000_000_1));
        assert_eq!(zoom.away(), None);
        assert!(!zoom.resettable());
    }

    #[test]
    fn steps_go_to_the_neighbouring_stops_and_no_further() {
        let mut zoom = Zoom::default();
        assert_eq!(zoom.larger().map(percent_of), Some(110));
        assert_eq!(zoom.smaller().map(percent_of), Some(90));
        assert!(zoom.step_down(0.0));
        assert_eq!(zoom.percent(), 90);
        assert_eq!(zoom.away(), Some(90));
        // Three steps up in a moment are three steps.
        assert!(zoom.step_up(0.1));
        assert!(zoom.step_up(0.2));
        assert!(zoom.step_up(0.3));
        assert_eq!(zoom.percent(), 125);
        // A zoom between two stops goes to the next one each way.
        let between = Zoom::from_stored(Some(1.2));
        assert_eq!(between.larger().map(percent_of), Some(125));
        assert_eq!(between.smaller().map(percent_of), Some(110));
    }

    #[test]
    fn nothing_is_stepped_past_either_end_of_the_list() {
        let mut top = Zoom::from_stored(Some(5.0));
        assert_eq!(top.larger(), None);
        assert!(!top.step_up(0.0));
        assert_eq!(top.percent(), 500);
        let mut bottom = Zoom::from_stored(Some(0.25));
        assert_eq!(bottom.smaller(), None);
        assert!(!bottom.step_down(0.0));
        assert_eq!(bottom.percent(), 25);
    }

    #[test]
    fn a_stored_zoom_the_window_cannot_have_is_100_per_cent() {
        for stored in [Some(0.0), Some(6.0), Some(f64::NAN), None] {
            assert_eq!(Zoom::from_stored(stored).percent(), 100, "{stored:?}");
        }
        assert_eq!(Zoom::from_stored(Some(1.5)).away(), Some(150));
    }

    #[test]
    fn the_way_back_is_offered_away_from_100_per_cent_only() {
        let mut zoom = Zoom::from_stored(Some(1.5));
        assert!(zoom.resettable());
        assert!(zoom.reset(0.0));
        assert!(!zoom.resettable());
        assert!(!zoom.reset(0.1), "at 100 % it has nothing to do");
    }

    #[test]
    fn a_zoom_is_written_once_it_has_stood_still() {
        let mut zoom = Zoom::default();
        assert_eq!(zoom.settle(0.0), None);
        zoom.step_up(1.0);
        zoom.step_up(1.1);
        assert_eq!(zoom.take_due(1.2), None, "the hand is still on the wheel");
        let wait = zoom.settle(1.2).expect("a write waits");
        assert!((wait - 0.15).abs() < 1e-9, "{wait}");
        assert_eq!(zoom.take_due(1.35).map(percent_of), Some(125));
        assert_eq!(zoom.take_due(2.0), None, "written once");
        // Back where it was written: nothing to write.
        zoom.step_up(3.0);
        zoom.step_down(3.1);
        assert_eq!(zoom.take_due(4.0), None);
        assert_eq!(zoom.settle(4.0), None);
    }

    fn key(key: Key, modifiers: Modifiers, repeat: bool) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat,
            modifiers,
        }
    }

    /// Runs one frame with these events through the keys, and says whether
    /// the zoom changed and what was left of the events.
    fn press(zoom: &mut Zoom, events: Vec<Event>) -> (bool, usize) {
        let ctx = Context::default();
        let mut changed = false;
        let mut left = 0;
        let input = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(400.0, 300.0),
            )),
            events,
            ..RawInput::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            changed = zoom.keys(ui);
            left = ui.input(|input| input.events.len());
        });
        output.textures_delta.clear();
        (changed, left)
    }

    #[test]
    fn ctrl_with_plus_minus_and_0_steps_and_goes_back_and_keeps_the_keys() {
        let mut zoom = Zoom::default();
        let ctrl = Modifiers::COMMAND;
        assert_eq!(
            press(&mut zoom, vec![key(Key::Plus, ctrl, false)]),
            (true, 0)
        );
        assert_eq!(zoom.percent(), 110);
        assert_eq!(
            press(&mut zoom, vec![key(Key::Equals, ctrl, true)]),
            (true, 0)
        );
        assert_eq!(zoom.percent(), 125);
        assert_eq!(
            press(&mut zoom, vec![key(Key::Minus, ctrl, false)]),
            (true, 0)
        );
        assert_eq!(zoom.percent(), 110);
        // 0 held down goes back once; egui says which press is a repeat.
        assert_eq!(
            press(
                &mut zoom,
                vec![key(Key::Num0, ctrl, false), key(Key::Num0, ctrl, true)]
            ),
            (true, 1)
        );
        assert_eq!(zoom.percent(), 100);
        // Shift or Alt with it, or no Ctrl, is somebody else's key.
        let shifted = Modifiers::COMMAND | Modifiers::SHIFT;
        assert_eq!(
            press(&mut zoom, vec![key(Key::Plus, shifted, false)]),
            (false, 1)
        );
        assert_eq!(
            press(&mut zoom, vec![key(Key::Minus, Modifiers::NONE, false)]),
            (false, 1)
        );
        assert_eq!(zoom.percent(), 100);
    }

    /// "Goes up and down from a zoom %s": the rows the tests above did not
    /// hold - a step that arrives as a float, 100 %
    /// that is not quite 1, two thirds as a float, just above a step, and
    /// between the lowest two and the highest two -, each the next step on
    /// either side and not past it, and a step up asking for that one.
    #[test]
    fn a_zoom_goes_up_and_down_from_floats_and_from_between_the_steps() {
        let rows = [
            (
                "on a step that arrives as a float",
                1.100_000_023_841_858,
                1.25,
                1.0,
            ),
            (
                "at 100 % that is not quite 1",
                0.999_999_940_395_355_2,
                1.1,
                0.9,
            ),
            (
                "on two thirds, as a float",
                0.666_666_686_534_881_6,
                0.75,
                0.5,
            ),
            ("just above a step", 1.26, 1.5, 1.25),
            ("between the lowest two", 0.3, 1.0 / 3.0, 0.25),
            ("between the highest two", 4.5, 5.0, 4.0),
        ];
        for (what, factor, up, down) in rows {
            let mut zoom = Zoom::from_stored(Some(factor));
            let near =
                |got: Option<f64>, want: f64| got.is_some_and(|got| (got - want).abs() < 1e-9);
            assert!(near(zoom.larger(), up), "{what}: {:?}", zoom.larger());
            assert!(near(zoom.smaller(), down), "{what}: {:?}", zoom.smaller());
            assert!(zoom.step_up(0.0), "{what}");
            assert_eq!(zoom.percent(), percent_of(up), "{what}");
        }
    }

    /// "Ctrl+0", "takes %s": the digit row, the number pad with Num Lock
    /// on, and a digit row that says a letter - each as egui's Windows
    /// integration reports it, `Key::Num0`, the physical key standing in
    /// where the layout's letter is no key egui knows (egui-winit,
    /// `key_from_winit_key` before `key_from_key_code`). The Meta key in
    /// place of Ctrl is not reported on Windows at all: egui-winit takes
    /// the command key from Ctrl there.
    #[test]
    fn ctrl_0_is_taken_from_the_digit_row_the_number_pad_and_a_letter_layout() {
        let presses = [
            "the digit row",
            "the number pad with Num Lock on",
            "a digit row that says a letter",
        ];
        for what in presses {
            let mut zoom = Zoom::from_stored(Some(1.5));
            let event = Event::Key {
                key: Key::Num0,
                physical_key: Some(Key::Num0),
                pressed: true,
                repeat: false,
                modifiers: Modifiers::COMMAND,
            };
            assert_eq!(press(&mut zoom, vec![event]), (true, 0), "{what}");
            assert_eq!(zoom.percent(), 100, "{what}");
        }
    }

    /// "leaves the key alone with %s": the rows the tests above did not
    /// hold - Alt held as well, another digit, and the number pad with Num
    /// Lock off, where the key is Insert and Ctrl+Insert is copy.
    #[test]
    fn ctrl_0_is_left_alone_with_alt_another_digit_or_insert() {
        let presses = [
            (
                "Alt held as well",
                Key::Num0,
                Modifiers::COMMAND | Modifiers::ALT,
            ),
            ("another digit", Key::Num1, Modifiers::COMMAND),
            (
                "the number pad with Num Lock off",
                Key::Insert,
                Modifiers::COMMAND,
            ),
        ];
        for (what, pressed, modifiers) in presses {
            let mut zoom = Zoom::from_stored(Some(1.5));
            let event = Event::Key {
                key: pressed,
                physical_key: Some(Key::Num0),
                pressed: true,
                repeat: false,
                modifiers,
            };
            assert_eq!(press(&mut zoom, vec![event]), (false, 1), "{what}");
            assert_eq!(zoom.percent(), 150, "{what}");
        }
    }

    #[test]
    fn ctrl_with_the_wheel_steps_a_notch_at_a_time() {
        let mut zoom = Zoom::default();
        let wheel = |y: f32, unit| Event::MouseWheel {
            unit,
            delta: vec2(0.0, y),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: Modifiers::COMMAND,
        };
        press(&mut zoom, vec![wheel(1.0, MouseWheelUnit::Line)]);
        press(&mut zoom, vec![wheel(1.0, MouseWheelUnit::Line)]);
        assert_eq!(zoom.percent(), 125);
        press(&mut zoom, vec![wheel(-1.0, MouseWheelUnit::Line)]);
        assert_eq!(zoom.percent(), 110);
        // A touchpad: a step once it has gone as far as a notch.
        assert_eq!(
            press(&mut zoom, vec![wheel(-60.0, MouseWheelUnit::Point)]),
            (false, 0)
        );
        assert_eq!(
            press(&mut zoom, vec![wheel(-60.0, MouseWheelUnit::Point)]),
            (true, 0)
        );
        assert_eq!(zoom.percent(), 100);
    }
}
