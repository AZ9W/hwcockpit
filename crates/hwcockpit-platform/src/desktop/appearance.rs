// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What Windows asks of a window's look: a contrast theme and its colours,
//! and whether anything may move (ADR-0218, "Accessibility").
//!
//! A window that draws itself asks Windows both questions.
//!
//! # A contrast theme
//!
//! `SystemParametersInfoW(SPI_GETHIGHCONTRAST)` says whether one is on
//! (`HCF_HIGHCONTRASTON`); its colours are the system colours of
//! `GetSysColor`, which Windows sets to the theme's while it is on. The
//! window names them by what they are for, each from one index:
//!
//! | Name | `GetSysColor` |
//! |---|---|
//! | `Canvas` | `COLOR_WINDOW` |
//! | `CanvasText` | `COLOR_WINDOWTEXT` |
//! | `LinkText` | `COLOR_HOTLIGHT` |
//! | `GrayText` | `COLOR_GRAYTEXT` |
//! | `Highlight` | `COLOR_HIGHLIGHT` |
//! | `HighlightText` | `COLOR_HIGHLIGHTTEXT` |
//! | `ButtonFace` | `COLOR_BTNFACE` |
//! | `ButtonText` | `COLOR_BTNTEXT` |
//!
//! `ButtonBorder` has no index of its own and is `ButtonText` (measured on
//! 2026-11-02 in both contrast themes).
//!
//! # Animations
//!
//! The animation effects of Windows' settings (Accessibility, Visual effects) are
//! `SPI_GETCLIENTAREAANIMATION`: off, and the window moves nothing.

/// A colour as Windows keeps it, red, green and blue.
pub type Rgb = [u8; 3];

/// The colours of a contrast theme, by the names the window gives them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContrastColours {
    /// `Canvas`: the ground.
    pub canvas: Rgb,
    /// `CanvasText`: text and lines on it.
    pub canvas_text: Rgb,
    /// `LinkText`.
    pub link_text: Rgb,
    /// `GrayText`: what is off, or secondary.
    pub gray_text: Rgb,
    /// `Highlight`: what is chosen.
    pub highlight: Rgb,
    /// `HighlightText`: text on `Highlight`.
    pub highlight_text: Rgb,
    /// `ButtonFace`.
    pub button_face: Rgb,
    /// `ButtonText`, and `ButtonBorder`.
    pub button_text: Rgb,
}

/// A `COLORREF`, `0x00bbggrr`, as red, green and blue.
pub fn from_colorref(colorref: u32) -> Rgb {
    let [red, green, blue, _] = colorref.to_le_bytes();
    [red, green, blue]
}

/// The contrast theme Windows draws in, with its colours; `None` while none
/// is on, where it cannot be asked, and off Windows.
#[cfg(windows)]
pub fn contrast_theme() -> Option<ContrastColours> {
    use windows::Win32::Graphics::Gdi::{
        COLOR_BTNFACE, COLOR_BTNTEXT, COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT,
        COLOR_HOTLIGHT, COLOR_WINDOW, COLOR_WINDOWTEXT, GetSysColor, SYS_COLOR_INDEX,
    };
    use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };

    let mut contrast = HIGHCONTRASTW {
        cbSize: u32::try_from(size_of::<HIGHCONTRASTW>()).ok()?,
        ..HIGHCONTRASTW::default()
    };
    // SAFETY: `pvparam` points at a `HIGHCONTRASTW` with its `cbSize` set,
    // which is what `SPI_GETHIGHCONTRAST` fills, and `uiparam` is its size as
    // the call asks; the structure outlives the call. The scheme's name it
    // may point at belongs to the system and is not read here.
    unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.cbSize,
            Some((&raw mut contrast).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .ok()?;
    if !contrast.dwFlags.contains(HCF_HIGHCONTRASTON) {
        return None;
    }
    let read = |index: SYS_COLOR_INDEX| {
        // SAFETY: takes a constant index of `winuser.h` and returns a plain
        // number; an index Windows does not know returns 0, not an error.
        from_colorref(unsafe { GetSysColor(index) })
    };
    Some(ContrastColours {
        canvas: read(COLOR_WINDOW),
        canvas_text: read(COLOR_WINDOWTEXT),
        link_text: read(COLOR_HOTLIGHT),
        gray_text: read(COLOR_GRAYTEXT),
        highlight: read(COLOR_HIGHLIGHT),
        highlight_text: read(COLOR_HIGHLIGHTTEXT),
        button_face: read(COLOR_BTNFACE),
        button_text: read(COLOR_BTNTEXT),
    })
}

/// The contrast theme Windows draws in: none off Windows.
#[cfg(not(windows))]
pub fn contrast_theme() -> Option<ContrastColours> {
    None
}

/// Whether Windows lets a window animate (its animation effects); `true` where
/// it cannot be asked.
#[cfg(windows)]
pub fn animations_on() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };

    let mut on = windows::core::BOOL(1);
    // SAFETY: `SPI_GETCLIENTAREAANIMATION` writes one `BOOL` to `pvparam`,
    // which points at one that outlives the call; `uiparam` is unused and 0.
    let asked = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut on).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    asked.is_err() || on.as_bool()
}

/// Whether Windows lets a window animate: always off Windows.
#[cfg(not(windows))]
pub fn animations_on() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colorref_is_red_green_and_blue_from_its_low_byte_up() {
        assert_eq!(from_colorref(0x0000_00ff), [255, 0, 0]);
        assert_eq!(from_colorref(0x00ff_eb1a), [26, 235, 255]);
        // The byte above blue is not a channel.
        assert_eq!(from_colorref(0x0100_0000), [0, 0, 0]);
    }

    /// Asked of the machine the test runs on, whatever it is set to: a theme
    /// that is on has two colours that differ, and the question does not fail.
    #[test]
    fn the_machine_answers_both_questions() {
        if let Some(colours) = contrast_theme() {
            assert_ne!(colours.canvas, colours.canvas_text, "{colours:?}");
        }
        let _ = animations_on();
    }
}
