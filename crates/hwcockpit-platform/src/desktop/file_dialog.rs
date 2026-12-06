// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Windows' own dialogs for opening and saving a file, and Explorer opened
//! on a file's folder with the file selected (F-041, ADR-0023).
//!
//! Both dialogs are Windows' common item dialog (`IFileOpenDialog`,
//! `IFileSaveDialog`), driven with the `windows` crate: the title, one
//! filter by its name and its extensions, the first extension as the one
//! Windows adds to a name typed without it, and on the save dialog the name
//! the file is offered under. No folder is set: Windows opens where the
//! person last saved or opened from this program. The dialog runs on the
//! thread that asks - which waits for the person, so a window calls it off
//! its own thread.
//!
//! Explorer is opened with `SHOpenFolderAndSelectItems` and the file's item,
//! which opens its folder and selects it.

use std::path::{Path, PathBuf};

use crate::PlatformError;

/// What a dialog asks: its title, what its filter is called and which
/// extensions it shows, and - on the save dialog - the name the file is
/// offered under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ask<'a> {
    /// The dialog's title.
    pub title: &'a str,
    /// The filter's name, as the list of file types shows it.
    pub filter: &'a str,
    /// The extensions the filter shows, without their dot; the first is the
    /// one Windows adds to a name typed without one.
    pub extensions: &'a [&'a str],
    /// The name the file is offered under; nothing on the open dialog.
    pub file_name: Option<&'a str>,
}

/// The pattern a filter's extensions make (`*.json`, `*.txt;*.log`), as the
/// plugin's library makes it: each with `*.`, joined by semicolons - and
/// every file where there is no extension.
pub fn pattern(extensions: &[&str]) -> String {
    if extensions.is_empty() {
        return "*.*".to_owned();
    }
    extensions
        .iter()
        .map(|extension| format!("*.{extension}"))
        .collect::<Vec<_>>()
        .join(";")
}

/// Asks where to save a file, over the window `owner` (a window handle, or
/// none): the path picked, or nothing where the dialog was closed without a
/// choice. Waits for the person.
///
/// # Errors
///
/// [`PlatformError::Call`] where Windows could not show the dialog or hand
/// over what was picked.
pub fn save(owner: Option<isize>, ask: &Ask<'_>) -> Result<Option<PathBuf>, PlatformError> {
    picked(false, owner, ask)
}

/// Asks which file to open, over the window `owner`: the path picked, or
/// nothing where the dialog was closed without a choice. Waits for the
/// person.
///
/// # Errors
///
/// [`PlatformError::Call`] where Windows could not show the dialog or hand
/// over what was picked.
pub fn open(owner: Option<isize>, ask: &Ask<'_>) -> Result<Option<PathBuf>, PlatformError> {
    picked(true, owner, ask)
}

/// COM on this thread, apartment-threaded and without OLE1 DDE, for as long
/// as the dialog or the shell needs it - as the plugin's library initialised
/// it around each dialog (`init_com` in `rfd` 0.16.0, `src/backend/win_cid/
/// utils.rs`). Undone only where it was done here (`Com` in `elevate.rs`).
#[cfg(windows)]
struct Com(bool);

#[cfg(windows)]
impl Com {
    fn enter() -> Self {
        use windows::Win32::System::Com::{
            COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx,
        };
        // SAFETY: no reserved pointer; the flags are the documented pair.
        let initialised =
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
        Self(initialised.is_ok())
    }
}

#[cfg(windows)]
impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: balances the successful `CoInitializeEx` of `enter`,
            // on the same thread, after everything that needed it.
            unsafe { windows::Win32::System::Com::CoUninitialize() };
        }
    }
}

/// A failed call, for the log.
#[cfg(windows)]
fn failed(call: &'static str, error: windows::core::Error) -> PlatformError {
    PlatformError::Call {
        call,
        source: std::io::Error::from(error),
    }
}

/// The open dialog where `open`, else the save dialog, asked and shown.
#[cfg(windows)]
fn picked(
    open: bool,
    owner: Option<isize>,
    ask: &Ask<'_>,
) -> Result<Option<PathBuf>, PlatformError> {
    use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{
        FileOpenDialog, FileSaveDialog, IFileDialog, IFileOpenDialog, IFileSaveDialog,
        SIGDN_FILESYSPATH,
    };
    use windows::core::{HSTRING, Interface, PCWSTR};

    let _com = Com::enter();
    let dialog: IFileDialog = if open {
        // SAFETY: Windows' own class of the open dialog, no outer object,
        // and the interface that class implements; what comes back is a
        // counted reference the wrapper releases.
        unsafe {
            CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
        }
        .and_then(|dialog| dialog.cast())
    } else {
        // SAFETY: as above, for the save dialog.
        unsafe {
            CoCreateInstance::<_, IFileSaveDialog>(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)
        }
        .and_then(|dialog| dialog.cast())
    }
    .map_err(|error| failed("CoCreateInstance", error))?;

    // Every string handed over below is a null-terminated wide string that
    // lives until the dialog is gone at the end of this function, and the
    // dialog copies what it keeps.
    let title = HSTRING::from(ask.title);
    let filter = HSTRING::from(ask.filter);
    let spec = HSTRING::from(pattern(ask.extensions));
    let types = [COMDLG_FILTERSPEC {
        pszName: PCWSTR(filter.as_ptr()),
        pszSpec: PCWSTR(spec.as_ptr()),
    }];
    // SAFETY: the filter's two strings live through the call (above), and
    // the array is read during it only.
    unsafe { dialog.SetFileTypes(&types) }
        .map_err(|error| failed("IFileDialog::SetFileTypes", error))?;
    if let Some(first) = ask.extensions.first() {
        let extension = HSTRING::from(*first);
        // SAFETY: a wide string that lives through the call.
        unsafe { dialog.SetDefaultExtension(&extension) }
            .map_err(|error| failed("IFileDialog::SetDefaultExtension", error))?;
    }
    if let Some(name) = ask.file_name {
        let name = HSTRING::from(name);
        // SAFETY: a wide string that lives through the call.
        unsafe { dialog.SetFileName(&name) }
            .map_err(|error| failed("IFileDialog::SetFileName", error))?;
    }
    // SAFETY: a wide string that lives through the call.
    unsafe { dialog.SetTitle(&title) }.map_err(|error| failed("IFileDialog::SetTitle", error))?;

    let owner = owner.map(|handle| HWND(handle as *mut core::ffi::c_void));
    // SAFETY: the owner is a window handle the caller holds, or none; the
    // dialog is modal to it and returns once it is closed. A handle that
    // has gone since is refused by Windows, not followed.
    if let Err(error) = unsafe { dialog.Show(owner) } {
        if error.code() == ERROR_CANCELLED.to_hresult() {
            return Ok(None);
        }
        return Err(failed("IFileDialog::Show", error));
    }
    // SAFETY: the dialog was closed with a choice, so it holds one, handed
    // over as a counted reference the wrapper releases.
    let item =
        unsafe { dialog.GetResult() }.map_err(|error| failed("IFileDialog::GetResult", error))?;
    // SAFETY: a file system path asked of an item the dialog picked; the
    // string is Windows' allocation for the caller, freed below.
    let shown = unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) }
        .map_err(|error| failed("IShellItem::GetDisplayName", error))?;
    // SAFETY: the string Windows just handed over, null-terminated, read
    // before it is freed.
    let path = unsafe { shown.to_string() };
    // SAFETY: allocated by Windows for the caller in `GetDisplayName`, freed
    // once and not read again.
    unsafe { CoTaskMemFree(Some(shown.0 as *const core::ffi::c_void)) };
    #[expect(
        clippy::map_err_ignore,
        reason = "a string that is not UTF-16 says only that, which the reason says too"
    )]
    let path = path.map_err(|_| PlatformError::Refused {
        path: String::new(),
        reason: "a path that is no Unicode",
    })?;
    Ok(Some(PathBuf::from(path)))
}

#[cfg(not(windows))]
fn picked(
    _open: bool,
    _owner: Option<isize>,
    _ask: &Ask<'_>,
) -> Result<Option<PathBuf>, PlatformError> {
    Err(PlatformError::Refused {
        path: String::new(),
        reason: "no file dialogs outside Windows",
    })
}

/// Opens Explorer on the folder `file` is in, with the file selected.
///
/// # Errors
///
/// [`PlatformError::Refused`] where the file is not there - moved or deleted
/// since -, and [`PlatformError::Call`] where Explorer did not open.
#[cfg(windows)]
pub fn reveal(file: &Path) -> Result<(), PlatformError> {
    use windows::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems};
    use windows::core::HSTRING;

    if !file.exists() {
        return Err(PlatformError::Refused {
            path: file.display().to_string(),
            reason: "no such file",
        });
    }
    let _com = Com::enter();
    let wide = HSTRING::from(file.as_os_str());
    // SAFETY: `wide` is a null-terminated wide string that lives through the
    // call; the item list Windows returns is the caller's and freed below.
    let item = unsafe { ILCreateFromPathW(&wide) };
    if item.is_null() {
        return Err(PlatformError::Refused {
            path: file.display().to_string(),
            reason: "no item for the path",
        });
    }
    // SAFETY: `item` is a full item list of one file, which opens its folder
    // with the file selected when no children are named; Windows only reads
    // it, and it is freed once, after the call.
    let shown = unsafe { SHOpenFolderAndSelectItems(item, None, 0) };
    // SAFETY: allocated by `ILCreateFromPathW` above and not used again.
    unsafe { ILFree(Some(item)) };
    shown.map_err(|error| failed("SHOpenFolderAndSelectItems", error))
}

/// Not available outside Windows (ADR-0002).
///
/// # Errors
///
/// Always [`PlatformError::Refused`].
#[cfg(not(windows))]
pub fn reveal(file: &Path) -> Result<(), PlatformError> {
    Err(PlatformError::Refused {
        path: file.display().to_string(),
        reason: "no Explorer outside Windows",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_filter_shows_its_extensions_and_everything_without_one() {
        assert_eq!(pattern(&["json"]), "*.json");
        assert_eq!(pattern(&["txt", "log"]), "*.txt;*.log");
        assert_eq!(pattern(&[]), "*.*");
    }

    /// Windows' save dialog over no window, closed without a choice by
    /// whoever runs this - by hand, or a script that closes the window
    /// titled as below: it answers nothing. Shows a dialog, so only on
    /// asking (`--ignored`).
    #[cfg(windows)]
    #[test]
    #[ignore = "shows Windows' save dialog and waits for it to be closed"]
    fn a_save_dialog_closed_without_a_choice_answers_nothing() {
        let ask = Ask {
            title: "HardwareCockpit file dialog test",
            filter: "Textdatei",
            extensions: &["txt"],
            file_name: Some("hwcockpit-report-test-2026-11-02.txt"),
        };
        assert_eq!(save(None, &ask).expect("the dialog was shown"), None);
    }

    /// A file that is not there opens nothing: Explorer is asked only for
    /// a file that exists.
    #[cfg(windows)]
    #[test]
    fn a_file_that_is_gone_is_not_shown() {
        let gone = std::env::temp_dir()
            .join("hwcockpit-platform-reveal-test")
            .join("not-there.json");
        assert!(matches!(reveal(&gone), Err(PlatformError::Refused { .. })));
    }
}
