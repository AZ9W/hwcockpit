// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! An icon Windows can draw, from one image of an `.ico` file (F-053).
//!
//! The tray's four images are `.ico` files whose one image of 16 px is a
//! PNG (`scripts/build-icons.ps1`), and so is the image of that size in the
//! program's own `icon.ico`. Windows reads such an image itself
//! (`CreateIconFromResourceEx`, which takes the PNG of an icon's resource
//! since Windows Vista), so the window needs no decoder of its own for four
//! pictures of 16 px.

/// The version of the icon format `CreateIconFromResourceEx` is asked to
/// read: 3.0, the only one there is (its documentation, `dwVer`).
#[cfg(windows)]
const ICON_FORMAT: u32 = 0x0003_0000;

/// An icon made from `image` - the PNG or the bitmap of one entry of an
/// `.ico` file -, `side` pixels on each side.
///
/// Handed back as the number Windows knows it by (`HICON`). Whoever takes it
/// destroys it when done (`DestroyIcon`): the tray's own type does so when it
/// is dropped (`Icon::from_handle` in `tray-icon` 0.26.1).
///
/// # Errors
///
/// [`crate::PlatformError::Call`] when Windows cannot read the image, and
/// [`crate::PlatformError::Refused`] for an image larger than Windows takes.
#[cfg(windows)]
pub fn from_image(image: &[u8], side: u32) -> Result<isize, crate::PlatformError> {
    use windows::Win32::UI::WindowsAndMessaging::{CreateIconFromResourceEx, LR_DEFAULTCOLOR};

    #[expect(
        clippy::map_err_ignore,
        reason = "a side out of range is all the conversion says, and the reason says it"
    )]
    let side = i32::try_from(side).map_err(|_| crate::PlatformError::Refused {
        path: String::new(),
        reason: "an icon of that size",
    })?;
    // SAFETY: `image` is a live slice for the whole call and Windows only
    // reads it, as many bytes as its length says; the icon it returns is a
    // new one owned by the caller, and no pointer into `image` is kept.
    let icon =
        unsafe { CreateIconFromResourceEx(image, true, ICON_FORMAT, side, side, LR_DEFAULTCOLOR) }
            .map_err(|error| crate::PlatformError::Call {
                call: "CreateIconFromResourceEx",
                source: std::io::Error::from(error),
            })?;
    Ok(icon.0 as isize)
}

/// Not available outside Windows (ADR-0002).
///
/// # Errors
///
/// Always [`crate::PlatformError::Refused`].
#[cfg(not(windows))]
pub fn from_image(_image: &[u8], _side: u32) -> Result<isize, crate::PlatformError> {
    Err(crate::PlatformError::Refused {
        path: String::new(),
        reason: "no icons outside Windows",
    })
}

#[cfg(test)]
#[cfg(windows)]
mod tests {
    use super::*;

    /// A bitmap no file holds is no icon; Windows says so instead of
    /// drawing nothing.
    #[test]
    fn bytes_that_are_no_image_are_refused() {
        assert!(from_image(&[0_u8; 16], 16).is_err());
    }
}
