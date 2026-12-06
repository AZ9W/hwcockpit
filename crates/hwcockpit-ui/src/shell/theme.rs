// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which theme the window draws in, and who decided it.
//!
//! The choice is stored as a word, `system`, `light`
//! or `dark` in `ui.json` (`theme` in `preferences.rs`), and the window
//! draws the choice where one was made and what Windows says where the
//! choice is "System" ([`ThemeChoice::dark`]). What Windows says is the
//! event loop's to follow (`app.rs`, winit's `ThemeChanged`).

use super::icons::Icon;

/// What can be chosen (`ThemeChoice`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ThemeChoice {
    /// Whatever Windows is in, and with it when it changes.
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeChoice {
    /// Every theme, in the order the switch offers them (`THEMES`): the one
    /// that holds while nobody has chosen first, then light before dark.
    pub(crate) const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    /// What a stored word means (`chosen`): `light` and `dark` themselves,
    /// and everything else - nothing stored, a word of a later build - the
    /// system's. The word itself stays in the file until somebody chooses.
    pub(crate) fn from_stored(word: Option<&str>) -> Self {
        match word {
            Some("light") => Self::Light,
            Some("dark") => Self::Dark,
            _ => Self::System,
        }
    }

    /// The word stored for it.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    /// Whether the window draws dark (`resolved`): the choice where one was
    /// made, what Windows says where the choice is "System".
    pub(crate) fn dark(self, system_dark: bool) -> bool {
        match self {
            Self::System => system_dark,
            Self::Light => false,
            Self::Dark => true,
        }
    }

    /// The glyph on its button.
    pub(crate) fn icon(self) -> Icon {
        match self {
            Self::System => Icon::Display,
            Self::Light => Icon::Sun,
            Self::Dark => Icon::Moon,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stored_word_is_read_as_the_window_reads_it() {
        assert_eq!(ThemeChoice::from_stored(Some("light")), ThemeChoice::Light);
        assert_eq!(ThemeChoice::from_stored(Some("dark")), ThemeChoice::Dark);
        assert_eq!(
            ThemeChoice::from_stored(Some("system")),
            ThemeChoice::System
        );
        assert_eq!(ThemeChoice::from_stored(None), ThemeChoice::System);
        assert_eq!(ThemeChoice::from_stored(Some("sepia")), ThemeChoice::System);
        for choice in ThemeChoice::ALL {
            assert_eq!(ThemeChoice::from_stored(Some(choice.word())), choice);
        }
    }

    /// "Takes the attribute away again when the
    /// system is chosen": dark chosen, the window has a theme of its own
    /// whatever Windows is; the system chosen after it, the window has none
    /// of its own again (`frame_theme`) and is drawn as Windows is.
    #[test]
    fn the_system_chosen_after_dark_takes_the_window_s_own_theme_away() {
        let mut state =
            crate::shell::State::from_preferences(&crate::preferences::Preferences::default());
        state.system_dark = false;
        state.choose_theme(ThemeChoice::Dark);
        assert_eq!(
            crate::preferences::frame_theme(Some(state.theme.word())),
            Some(egui::Theme::Dark)
        );
        assert!(state.ground_palette().is_dark());
        state.choose_theme(ThemeChoice::System);
        assert_eq!(
            crate::preferences::frame_theme(Some(state.theme.word())),
            None
        );
        assert!(!state.ground_palette().is_dark());
    }

    #[test]
    fn system_follows_windows_and_a_choice_does_not() {
        assert!(ThemeChoice::System.dark(true));
        assert!(!ThemeChoice::System.dark(false));
        assert!(!ThemeChoice::Light.dark(true));
        assert!(ThemeChoice::Dark.dark(false));
    }
}
