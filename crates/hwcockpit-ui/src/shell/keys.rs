// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the window's keys have in common: which press is "Ctrl with a
//! letter".
//!
//! Three keys change the frame of the window from anywhere in it - Ctrl+B
//! folds the side bar (ADR-0102, `sidebar.rs`), Ctrl+J opens the strip with
//! the log (ADR-0126, `strip.rs`), Ctrl+K opens the palette
//! (`command_palette.rs`) - and they behave as one: the rule stands here
//! once and each asks it. What each rests behind (a dialog, the palette)
//! its caller decides.
//!
//! And one key of Windows' own: Alt+Space, which opens the window menu
//! ([`window_menu`]). A window with a frame of Windows' gets it from
//! Windows; this one has none (ADR-0127), and winit 0.30 answers
//! `WM_SYSKEYDOWN` itself, so Windows never sees the key - it reaches the
//! window as a press like any other, and is taken here.

use egui::{Event, Key, Modifiers, Ui};

/// Whether a press is Ctrl with this letter and no other press: Ctrl (or
/// the command key, as the palette's key takes either), neither Alt nor
/// Shift - with one of them it is another program's shortcut, and AltGr is
/// Ctrl with Alt -, and not a repeat, which is a finger held down and must
/// act once and not flutter. egui names the key and not the character, so
/// the capital Caps Lock sends is the same key.
pub(crate) fn is_chord(event: &Event, letter: Key) -> bool {
    matches!(
        event,
        Event::Key {
            key,
            pressed: true,
            repeat: false,
            modifiers,
            ..
        } if *key == letter && modifiers.command_only()
    )
}

/// Takes Ctrl with this letter out of the frame's input where it was
/// pressed, so that nothing after it sees it, and says
/// whether it was; any other press is left where it is.
pub(crate) fn chord(ui: &Ui, letter: Key) -> bool {
    ui.input_mut(|input| {
        let at = input
            .events
            .iter()
            .position(|event| is_chord(event, letter));
        at.map(|at| input.events.remove(at)).is_some()
    })
}

/// Whether a press is Alt+Space, the key of Windows' window menu: Alt and
/// nothing else held - AltGr is Ctrl with Alt -, and not a repeat.
pub(crate) fn is_window_menu(event: &Event) -> bool {
    matches!(
        event,
        Event::Key {
            key: Key::Space,
            pressed: true,
            repeat: false,
            modifiers,
            ..
        } if modifiers.matches_exact(Modifiers::ALT)
    )
}

/// Takes Alt+Space out of the frame's input, and says whether it was
/// pressed: with the space it typed - egui-winit reports a key's text
/// beside it whatever Alt says, and a field with the keyboard would take
/// it -, so that nothing after it in the frame sees either.
pub(crate) fn window_menu(ui: &Ui) -> bool {
    ui.input_mut(|input| {
        let Some(at) = input.events.iter().position(is_window_menu) else {
            return false;
        };
        input.events.remove(at);
        if matches!(input.events.get(at), Some(Event::Text(text)) if text == " ") {
            input.events.remove(at);
        }
        true
    })
}

#[cfg(test)]
mod tests {
    //! "Ctrl with a letter", and Alt+Space.

    use egui::Modifiers;

    use super::*;

    /// Ctrl as egui's Windows integration reports it: Ctrl, and the command
    /// key with it.
    const CTRL: Modifiers = Modifiers {
        ctrl: true,
        command: true,
        ..Modifiers::NONE
    };

    fn press(key: Key, modifiers: Modifiers, repeat: bool) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat,
            modifiers,
        }
    }

    fn let_go(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn is_ctrl_and_the_letter() {
        assert!(is_chord(&press(Key::J, CTRL, false), Key::J));
    }

    #[test]
    fn takes_the_command_key_in_place_of_ctrl_as_the_palette_s_key_does() {
        assert!(is_chord(&press(Key::J, Modifiers::COMMAND, false), Key::J));
    }

    #[test]
    fn is_not_the_letter_alone_shift_or_alt_held_a_key_held_down_or_another_letter() {
        for (event, why) in [
            (
                press(Key::J, Modifiers::NONE, false),
                "the letter alone, which is typing",
            ),
            (
                press(Key::J, CTRL.plus(Modifiers::SHIFT), false),
                "Shift held as well",
            ),
            // AltGr is this one too: Windows reports it as Ctrl with Alt.
            (
                press(Key::J, CTRL.plus(Modifiers::ALT), false),
                "Alt held as well",
            ),
            (press(Key::J, CTRL, true), "a key held down"),
            (press(Key::B, CTRL, false), "another letter"),
        ] {
            assert!(!is_chord(&event, Key::J), "{why}");
        }
        let released = Event::Key {
            key: Key::J,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: CTRL,
        };
        assert!(!is_chord(&released, Key::J), "a key let go");
    }

    /// Taken from the input where it acts, so that nothing after it in the
    /// frame reads it again; another press stays.
    #[test]
    fn the_chord_is_taken_from_the_frame_s_input_and_nothing_else() {
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            // Let go between the two: egui takes a second press of a key
            // still down for its repeat.
            events: vec![
                press(Key::B, CTRL.plus(Modifiers::SHIFT), false),
                let_go(Key::B),
                press(Key::B, CTRL, false),
            ],
            ..Default::default()
        };
        let mut taken = false;
        let mut left = 0;
        let mut output = ctx.run_ui(input, |ui| {
            taken = chord(ui, Key::B);
            left = ui.input(|input| input.events.len());
        });
        output.textures_delta.clear();
        assert!(taken);
        assert_eq!(left, 2, "Ctrl+Shift+B is another program's and stays");
    }

    /// Alt+Space is the window menu's key: Alt alone with it, pressed once;
    /// not the space alone, AltGr's, Ctrl's or a key held down.
    #[test]
    fn alt_and_space_is_the_window_menu_s_key_and_nothing_near_it() {
        assert!(is_window_menu(&press(Key::Space, Modifiers::ALT, false)));
        for (event, why) in [
            (press(Key::Space, Modifiers::NONE, false), "the space alone"),
            (press(Key::Space, CTRL.plus(Modifiers::ALT), false), "AltGr"),
            (press(Key::Space, CTRL, false), "Ctrl"),
            (
                press(Key::Space, Modifiers::ALT.plus(Modifiers::SHIFT), false),
                "Shift as well",
            ),
            (press(Key::Space, Modifiers::ALT, true), "a key held down"),
            (press(Key::Enter, Modifiers::ALT, false), "another key"),
        ] {
            assert!(!is_window_menu(&event), "{why}");
        }
    }

    /// Taken from the frame's input with the space it typed, so that a
    /// field with the keyboard gets neither; a space typed on its own stays.
    #[test]
    fn alt_and_space_is_taken_with_the_space_it_typed() {
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            events: vec![
                press(Key::Space, Modifiers::ALT, false),
                Event::Text(" ".to_owned()),
                let_go(Key::Space),
                Event::Text(" ".to_owned()),
            ],
            ..Default::default()
        };
        let mut taken = false;
        let mut left = Vec::new();
        let mut output = ctx.run_ui(input, |ui| {
            taken = window_menu(ui);
            left = ui.input(|input| input.events.clone());
        });
        output.textures_delta.clear();
        assert!(taken);
        assert_eq!(left, [let_go(Key::Space), Event::Text(" ".to_owned())]);
    }
}
