// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which language the command line speaks (NF-012, ADR-0240).
//!
//! Decided once at the start, before the first word:
//!
//! 1. **`HWCOCKPIT_LANG`**, where it says `de` or `en`: one call, or one
//!    script, in the language it asks for, whatever the window was set to.
//!    Any other value is ignored, and the chain below decides.
//! 2. **The window's language** - the chain every part of HardwareCockpit follows
//!    (`hwcockpit_platform::desktop::language::account_language`): what the
//!    window was set to, `language` in `%APPDATA%\HardwareCockpit\ui.json`; where
//!    nothing is stored there, the language chosen in the installer; and
//!    otherwise the Windows display language, German where it is German and
//!    English for everybody else.
//!
//! The window's preferences are only read here, never written, and a file
//! that is missing or does not parse counts as nothing stored: the command
//! line has no business repairing the window's file, and a broken one is
//! no reason not to speak. A call as another account - an elevated prompt
//! of another administrator - reads that account's file and gets that
//! account's language, as ADR-0240 says it will.

use hwcockpit_platform::desktop::language::{self as desktop, Language};

/// The variable that fixes the language for one call (ADR-0240).
pub(crate) const VARIABLE: &str = "HWCOCKPIT_LANG";

/// The language to speak, asked of this process's environment, the
/// account's preferences, the installer's registry value and Windows.
pub(crate) fn at_start() -> Language {
    chosen(
        std::env::var(VARIABLE).ok().as_deref(),
        stored,
        desktop::installer_language,
        desktop::display,
    )
}

/// The language for what `HWCOCKPIT_LANG` says and, where it says nothing
/// this build knows, for what the window stored, the installer chose and
/// Windows shows - each asked only where the one before decided nothing.
pub(crate) fn chosen(
    variable: Option<&str>,
    stored: impl FnOnce() -> Option<String>,
    installer: impl FnOnce() -> Option<u16>,
    display: impl FnOnce() -> Language,
) -> Language {
    if let Some(language) = variable.and_then(asked) {
        return language;
    }
    desktop::account_language(stored().as_deref(), installer, display)
}

/// The language a value of `HWCOCKPIT_LANG` asks for: `de` or `en`, with the
/// blanks a `set HWCOCKPIT_LANG=en ` leaves around it and in either case.
/// `None` for anything else.
fn asked(value: &str) -> Option<Language> {
    Language::from_code(&value.trim().to_ascii_lowercase())
}

/// The language stored in the window's preferences, where there is a file
/// and it holds one.
fn stored() -> Option<String> {
    let file = desktop::preferences_file()?;
    let text = std::fs::read_to_string(file).ok()?;
    language_in(&text)
}

/// The field `language` of the window's preferences (`Preferences::language`
/// in `crates/hwcockpit-ui/src/preferences.rs`), as it stands - a code this
/// build does not know included, which the chain reads as somebody's choice
/// it cannot follow. `None` for a file that does not parse, or has none.
fn language_in(text: &str) -> Option<String> {
    let preferences: serde_json::Value =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    preferences
        .get("language")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in that fails where it is asked although it should not be.
    fn never_stored() -> Option<String> {
        panic!("the window's preferences are not read here")
    }

    fn never_installed() -> Option<u16> {
        panic!("the installer's choice is not asked here")
    }

    fn never_shown() -> Language {
        panic!("the display language is not asked here")
    }

    /// `HWCOCKPIT_LANG` wins over everything, and nothing else is asked.
    #[test]
    fn the_variable_wins_over_the_window_the_installer_and_windows() {
        assert_eq!(
            chosen(Some("en"), never_stored, never_installed, never_shown),
            Language::English
        );
        assert_eq!(
            chosen(Some("de"), never_stored, never_installed, never_shown),
            Language::German
        );
        // As a prompt leaves it: in capitals, with a blank behind.
        assert_eq!(
            chosen(Some("EN "), never_stored, never_installed, never_shown),
            Language::English
        );
    }

    /// Any other value is ignored, and the window's language decides.
    #[test]
    fn a_variable_that_is_neither_de_nor_en_is_ignored() {
        for value in ["", "fr", "english", "de-DE", "1"] {
            assert_eq!(
                chosen(
                    Some(value),
                    || Some("en".to_owned()),
                    never_installed,
                    never_shown
                ),
                Language::English,
                "{value:?}"
            );
        }
    }

    /// Without the variable: what the window was set to.
    #[test]
    fn the_window_s_language_decides_without_the_variable() {
        assert_eq!(
            chosen(None, || Some("en".to_owned()), never_installed, never_shown),
            Language::English
        );
        assert_eq!(
            chosen(None, || Some("de".to_owned()), never_installed, never_shown),
            Language::German
        );
    }

    /// Nothing stored: the installer's choice, any form of German as German.
    #[test]
    fn the_installer_s_language_decides_where_the_window_stored_none() {
        assert_eq!(
            chosen(None, || None, || Some(1033), never_shown),
            Language::English
        );
        assert_eq!(
            chosen(None, || None, || Some(3079), never_shown),
            Language::German
        );
    }

    /// Neither: the display language.
    #[test]
    fn the_display_language_decides_last() {
        assert_eq!(
            chosen(None, || None, || None, || Language::English),
            Language::English
        );
        assert_eq!(
            chosen(None, || None, || None, || Language::German),
            Language::German
        );
    }

    /// A code of a later build in the window's file is somebody's choice
    /// this build cannot follow: the display language, as in the window.
    #[test]
    fn a_stored_code_this_build_does_not_know_falls_to_the_display_language() {
        assert_eq!(
            chosen(
                None,
                || Some("fr".to_owned()),
                never_installed,
                || Language::English
            ),
            Language::English
        );
    }

    /// The field is read out of the window's file whatever else it holds,
    /// and a file without it, or one that does not parse, holds none.
    #[test]
    fn the_language_is_read_out_of_the_window_s_preferences() {
        assert_eq!(
            language_in(r#"{"window":null,"language":"en","zoom":1.25}"#),
            Some("en".to_owned())
        );
        assert_eq!(
            language_in("\u{feff}{\"language\":\"de\"}"),
            Some("de".to_owned())
        );
        assert_eq!(language_in(r#"{"language":"fr"}"#), Some("fr".to_owned()));
        assert_eq!(language_in(r#"{"theme":"dark"}"#), None);
        assert_eq!(language_in(r#"{"language":null}"#), None);
        assert_eq!(language_in(r#"{"language":3}"#), None);
        assert_eq!(language_in("{\"language\":"), None);
        assert_eq!(language_in(""), None);
    }

    /// The command line never writes the window's file: nothing in this
    /// module opens a file for writing.
    #[test]
    fn the_window_s_preferences_are_only_read() {
        let source = include_str!("language.rs");
        let code = source.split("#[cfg(test)]").next().unwrap_or(source);
        for writes in ["fs::write", "File::create", "OpenOptions", "set_var"] {
            assert!(!code.contains(writes), "{writes}");
        }
    }
}
