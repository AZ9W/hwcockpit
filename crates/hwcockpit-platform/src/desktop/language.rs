// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The Windows display language, for a program that has to speak before
//! anybody chose a language (NF-012, ADR-0107).
//!
//! The window follows the display language where nobody has chosen one:
//! German where the display language is German, English otherwise
//! (`wanted_language` in `crates/hwcockpit-ui/src/words/locale.rs`, which
//! asks this module). The tray, which starts at logon with no window,
//! reaches the same answer here.
//!
//! And one thing more, asked once before either: the language somebody chose
//! in the installer ([`installer_language`]), which the window takes as the
//! stored one where nothing is stored yet.
//!
//! # Which call
//!
//! `GetUserDefaultUILanguage`: the language the user's Windows shows its own
//! menus and dialogs in - and not the regional format (`GetUserDefaultLCID`), which
//! decides how dates and numbers look and may well be German on an English
//! Windows. The language identifier keeps the primary language in its low ten
//! bits (`PRIMARYLANGID` in `winnt.h`); German is `LANG_GERMAN`, 0x07, for
//! Germany, Austria, Switzerland, Luxembourg and Liechtenstein alike.

//!
//! # One chain for every part that speaks
//!
//! Which language HardwareCockpit speaks on an account is decided in one place,
//! [`account_language`]: the one the window was set to, else the one chosen
//! in the installer, else the display language. The window takes it at its
//! start (`wanted_language` in `crates/hwcockpit-ui/src/words/locale.rs`), and
//! the command line before its first word (`crates/hwcockpit/src/language.rs`,
//! ADR-0240), which reads the window's preferences ([`preferences_file`]) and
//! never writes them.

use std::path::PathBuf;

/// A language HardwareCockpit speaks (NF-012, ADR-0107): German, and English for
/// everybody else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    /// German, the default (NF-012).
    #[default]
    German,
    /// English.
    English,
}

impl Language {
    /// The code it is stored under, in the window's preferences and in the
    /// command line's variable `HWCOCKPIT_LANG`: `de`, `en`.
    pub fn code(self) -> &'static str {
        match self {
            Self::German => "de",
            Self::English => "en",
        }
    }

    /// The language a stored code names, where this build knows it.
    pub fn from_code(code: &str) -> Option<Self> {
        [Self::German, Self::English]
            .into_iter()
            .find(|language| language.code() == code)
    }

    /// The language a Windows language identifier names: German for any
    /// form of German, English for every other language (ADR-0107).
    pub fn of_id(language_id: u16) -> Self {
        if is_german(language_id) {
            Self::German
        } else {
            Self::English
        }
    }
}

/// The language HardwareCockpit speaks on this account where nobody asked for
/// another for one call (ADR-0107, ADR-0240).
///
/// - **Stored** - what the window was set to, `language` in its preferences:
///   that language where this build knows the code. A code it does not know
///   comes from a later build and counts as nothing chosen, so the display
///   language decides - and the installer is not asked, because a stored
///   code means somebody chose since the installation.
/// - **Nothing stored**: the language chosen in the installer
///   ([`installer_language`]), any form of German as German.
/// - **Neither**: the display language, `display` - asked only then.
///
/// The window stores the installer's choice at its first start and asks
/// with `installer` answering nothing; the command line stores nothing and
/// asks the registry itself. Both arrive at the same language.
pub fn account_language(
    stored: Option<&str>,
    installer: impl FnOnce() -> Option<u16>,
    display: impl FnOnce() -> Language,
) -> Language {
    match stored {
        Some(code) => Language::from_code(code).unwrap_or_else(display),
        None => installer().map_or_else(display, Language::of_id),
    }
}

/// Where the window keeps its preferences, the language chosen in it among
/// them: `%APPDATA%\HardwareCockpit\ui.json`, per user (`docs/02-architecture/data-model.md`,
/// section 7). `None` where `APPDATA` is not set.
///
/// The window reads and writes the file (`crates/hwcockpit-ui/src/preferences.rs`);
/// the command line only reads the language out of it.
pub fn preferences_file() -> Option<PathBuf> {
    let roaming = std::env::var_os("APPDATA")?;
    Some(
        PathBuf::from(roaming)
            .join("HardwareCockpit")
            .join("ui.json"),
    )
}

/// Primary language of a Windows language identifier: its low ten bits
/// (`PRIMARYLANGID`).
const PRIMARY_MASK: u16 = 0x03ff;

/// The primary language identifier of German (`LANG_GERMAN` in `winnt.h`).
const LANG_GERMAN: u16 = 0x07;

/// Whether a Windows language identifier is a form of German.
pub fn is_german(language_id: u16) -> bool {
    language_id & PRIMARY_MASK == LANG_GERMAN
}

/// The language identifier the user's Windows shows its own interface in.
///
/// `None` off Windows, where there is no such thing to ask.
#[cfg(windows)]
pub fn display_language() -> Option<u16> {
    use windows::Win32::Globalization::GetUserDefaultUILanguage;

    // SAFETY: takes no arguments and only reads the calling user's setting;
    // it cannot fail and returns a plain number.
    Some(unsafe { GetUserDefaultUILanguage() })
}

/// The language identifier the user's Windows shows its own interface in.
///
/// `None` off Windows, where there is no such thing to ask.
#[cfg(not(windows))]
pub fn display_language() -> Option<u16> {
    None
}

/// Whether the user's Windows speaks German. `false` where it cannot be
/// asked: English is the language for everybody else (ADR-0107).
pub fn display_is_german() -> bool {
    display_language().is_some_and(is_german)
}

/// The display language as a [`Language`]: German where Windows shows
/// German, English otherwise and off Windows.
pub fn display() -> Language {
    if display_is_german() {
        Language::German
    } else {
        Language::English
    }
}

/// Where the installer keeps the language somebody chose in it.
///
/// The setup package sets `MUI_LANGDLL_REGISTRY_ROOT` to `HKCU`, the key to
/// this and the value to `Installer Language`
/// (`crates/hwcockpit-ui/windows/installer.nsi`); `hwcockpit` is the second
/// part of the program's identifier. Modern UI writes it with `WriteRegStr`
/// as the language identifier in decimal, once the files are installed
/// (`MUI_LANGDLL_SAVELANGUAGE` in NSIS's
/// `Contrib\Modern UI 2\Localization.nsh`, inserted by
/// `Pages\InstallFiles.nsh`). A silent installation writes none, and the
/// uninstaller takes it away again.
const INSTALLER_KEY: &str = r"Software\hwcockpit\HardwareCockpit";

/// The value under [`INSTALLER_KEY`].
const INSTALLER_VALUE: &str = "Installer Language";

/// The language identifier the user chose in the installer, if one was
/// stored for this account.
///
/// `None` where nothing was stored, where it is not a number, and off
/// Windows.
#[cfg(windows)]
pub fn installer_language() -> Option<u16> {
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::PCWSTR;

    let key = crate::wide(INSTALLER_KEY);
    let name = crate::wide(INSTALLER_VALUE);
    // A language identifier is five digits at most; room for twice that and
    // the terminating null. A longer value is not one, and the call refuses
    // it with ERROR_MORE_DATA rather than writing past the buffer.
    let mut buffer = [0u16; 16];
    let mut size = u32::try_from(size_of_val(&buffer)).ok()?;

    // SAFETY: both strings are null terminated and outlive the call. The
    // buffer is `size` bytes of `u16`, which is what `RRF_RT_REG_SZ` writes
    // into, null terminated; nothing else is borrowed across the call.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&raw mut size),
        )
    };
    if read != ERROR_SUCCESS {
        return None;
    }
    // Only a value that ends: one that fills the buffer is cut off.
    let length = buffer.iter().position(|&unit| unit == 0)?;
    parse_language_id(&String::from_utf16_lossy(buffer.get(..length)?))
}

/// Not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn installer_language() -> Option<u16> {
    None
}

/// A language identifier as Modern UI stores it: decimal, such as `1031`.
fn parse_language_id(text: &str) -> Option<u16> {
    text.trim().parse().ok().filter(|&id| id != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_german_region_is_german() {
        // de-DE, de-CH, de-AT, de-LU, de-LI.
        for id in [0x0407, 0x0807, 0x0c07, 0x1007, 0x1407] {
            assert!(is_german(id), "{id:#06x}");
        }
    }

    #[test]
    fn other_languages_are_not() {
        // en-US, en-GB, fr-FR, nl-NL, a neutral identifier and nought.
        for id in [0x0409, 0x0809, 0x040c, 0x0413, 0x0000] {
            assert!(!is_german(id), "{id:#06x}");
        }
    }

    #[test]
    fn the_primary_language_alone_decides() {
        // A sublanguage this table does not list is still German.
        assert!(is_german(0x7c07));
        // Bits above the primary language belong to the sublanguage, and a
        // primary language that only shares low bits with German is not it.
        assert!(!is_german(0x0417));
    }

    #[test]
    fn the_installer_language_is_read_as_decimal() {
        // German and English as the installer writes them (LANG_GERMAN,
        // LANG_ENGLISH with their default sublanguage).
        assert_eq!(parse_language_id("1031"), Some(0x0407));
        assert_eq!(parse_language_id("1033"), Some(0x0409));
        assert_eq!(parse_language_id("1031\n"), Some(0x0407));
        // Not a language: empty, a word, nought, or too large for one.
        for text in ["", "German", "0", "70000", "-1"] {
            assert_eq!(parse_language_id(text), None, "{text:?}");
        }
    }

    #[test]
    fn asking_for_the_installer_language_does_not_fail() {
        // Whatever this account has stored, the question has an answer -
        // and off Windows that answer is none.
        let answer = installer_language();
        if !cfg!(windows) {
            assert_eq!(answer, None);
        }
    }

    #[test]
    fn a_language_is_stored_under_its_code() {
        for language in [Language::German, Language::English] {
            assert_eq!(Language::from_code(language.code()), Some(language));
        }
        // A code of a later build, and a code in another case, are none.
        assert_eq!(Language::from_code("fr"), None);
        assert_eq!(Language::from_code("DE"), None);
    }

    #[test]
    fn a_language_identifier_is_german_or_english() {
        assert_eq!(Language::of_id(0x0407), Language::German);
        assert_eq!(Language::of_id(0x0c07), Language::German);
        assert_eq!(Language::of_id(0x0409), Language::English);
        assert_eq!(Language::of_id(0x040c), Language::English);
    }

    /// The stored choice first, where this build knows it; the installer
    /// only where nothing is stored; the display language last.
    #[test]
    fn the_account_s_language_is_stored_then_installed_then_shown() {
        let never = || -> Option<u16> { panic!("the installer is not asked here") };
        let not_shown = || -> Language { panic!("the display language is not asked here") };
        assert_eq!(
            account_language(Some("en"), never, not_shown),
            Language::English
        );
        assert_eq!(
            account_language(Some("de"), never, not_shown),
            Language::German
        );
        assert_eq!(
            account_language(None, || Some(1033), not_shown),
            Language::English
        );
        assert_eq!(
            account_language(None, || Some(2055), not_shown),
            Language::German
        );
        assert_eq!(
            account_language(None, || None, || Language::English),
            Language::English
        );
        assert_eq!(
            account_language(None, || None, || Language::German),
            Language::German
        );
    }

    /// A code of a later build means somebody chose: the display language
    /// decides, and the installer, whose choice is older, is not asked.
    #[test]
    fn a_stored_code_this_build_does_not_know_falls_to_the_display_language() {
        let never = || -> Option<u16> { panic!("the installer is not asked here") };
        assert_eq!(
            account_language(Some("fr"), never, || Language::German),
            Language::German
        );
        assert_eq!(
            account_language(Some("fr"), never, || Language::English),
            Language::English
        );
    }

    #[test]
    fn the_display_language_can_be_asked() {
        // Whatever this machine speaks: the call answers on Windows.
        assert_eq!(display_language().is_some(), cfg!(windows));
    }
}
