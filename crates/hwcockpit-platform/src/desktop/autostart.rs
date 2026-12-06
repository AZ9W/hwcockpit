// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Starting with Windows, for the user who asked for it (F-053).
//!
//! An entry under `HKEY_CURRENT_USER`, not a scheduled task and not a service:
//! the interface is one person's program. It runs as them, it starts when they
//! log on, and turning it off needs nothing but their own account. A machine
//! wide entry would start a window for whoever logs on next, which is not what
//! anybody asked for.
//!
//! The service is a different matter entirely - it starts through the service
//! control manager, before anyone logs on (ADR-0005), and has nothing to do
//! with this file.
//!
//! # The path is stored quoted
//!
//! Windows splits an unquoted command at spaces, and `C:\Program Files\…`
//! contains one. An unquoted entry would look right in the registry editor and
//! start nothing.
//!
//! # Windows' own switch beside the entry
//!
//! The Task Manager's list of startup apps, and the page of them in Windows'
//! settings, switch an entry off without touching it: they write a value of
//! the same name under [`APPROVED_KEY`], and Windows starts nothing for an
//! entry marked off there. Microsoft does not document the value; what is
//! read here is what the forensic record says ("Does 'autostart' really mean
//! 'autostart'?", Windows Incident Response, 2022-07-09,
//! <https://windowsir.blogspot.com/2022/07/does-autostart-really-mean-autostart.html>):
//! twelve bytes, the first double word 2 or 6 where the entry is on and 3
//! where it was switched off, a `FILETIME` of when after it; switched on
//! again, Windows writes 2 and eight bytes of nought. The bit that tells 3
//! from 2 is taken as the switch ([`is_switched_off`]); a value that is not
//! there leaves the entry on, as it is for an entry nobody switched yet.

use crate::PlatformError;

/// Where Windows looks for what to start when a user logs on.
pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// Where Windows' list of startup apps marks an entry of [`RUN_KEY`] on or
/// off, under the entry's own name.
pub const APPROVED_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

/// What Windows writes under [`APPROVED_KEY`] for an entry switched on again:
/// 2, and nought for the rest of its twelve bytes.
const APPROVED: [u8; 12] = [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

/// Whether a value under [`APPROVED_KEY`] says its entry is switched off:
/// the lowest bit of its first byte, which is 3 where it was switched off
/// and 2 or 6 where it is on. An empty value says nothing, and so leaves the
/// entry on.
pub fn is_switched_off(value: &[u8]) -> bool {
    value.first().is_some_and(|first| first & 1 == 1)
}

/// Whether an entry of this name exists, and what it starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Autostart {
    /// No entry. The program does not start with Windows.
    Off,
    /// An entry, with the command it holds.
    ///
    /// The command is returned rather than just "on" so a caller can notice an
    /// entry left behind by an older installation somewhere else - it would
    /// start that one, not this.
    On {
        /// The command line the entry holds.
        command: String,
    },
}

impl Autostart {
    /// Whether anything at all is registered.
    pub fn is_on(&self) -> bool {
        matches!(self, Self::On { .. })
    }
}

/// Reads the entry of the given name.
///
/// # Errors
///
/// [`PlatformError::Call`] when the key or the value exists and cannot be
/// read. A missing key or value is [`Autostart::Off`], not an error.
#[cfg(windows)]
pub fn read(key_path: &str, name: &str) -> Result<Autostart, PlatformError> {
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW,
        RegQueryValueExW,
    };
    use windows::core::PCWSTR;

    let path = wide(key_path);
    let value = wide(name);
    let mut key = HKEY::default();

    // SAFETY: both strings are null terminated and `key` is a valid place for
    // the handle. The key is closed below.
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(path.as_ptr()),
            Some(0),
            KEY_READ,
            &raw mut key,
        )
    };
    if opened == ERROR_FILE_NOT_FOUND {
        // No key at all, so certainly no entry.
        return Ok(Autostart::Off);
    }
    opened.ok().map_err(|error| PlatformError::Call {
        call: "RegOpenKeyEx",
        source: std::io::Error::from(error),
    })?;

    let mut kind = REG_VALUE_TYPE::default();
    let mut bytes = 0u32;
    // SAFETY: asking with no buffer is the documented way to learn the length.
    let sized = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(value.as_ptr()),
            None,
            Some(&raw mut kind),
            None,
            Some(&raw mut bytes),
        )
    };

    let answer = if sized == ERROR_FILE_NOT_FOUND {
        Ok(Autostart::Off)
    } else if let Err(error) = sized.ok() {
        Err(PlatformError::Call {
            call: "RegQueryValueEx",
            source: std::io::Error::from(error),
        })
    } else {
        let mut buffer = vec![0u16; (bytes as usize).div_ceil(2) + 1];
        let mut length = u32::try_from(buffer.len() * 2).unwrap_or(0);
        // SAFETY: the buffer is `length` bytes long, which is what Windows
        // just asked for, and aligned for the wide characters it writes.
        let read = unsafe {
            RegQueryValueExW(
                key,
                PCWSTR(value.as_ptr()),
                None,
                Some(&raw mut kind),
                Some(buffer.as_mut_ptr().cast()),
                Some(&raw mut length),
            )
        };
        read.ok()
            .map_err(|error| PlatformError::Call {
                call: "RegQueryValueEx",
                source: std::io::Error::from(error),
            })
            .map(|()| Autostart::On {
                command: from_wide(&buffer),
            })
    };

    // SAFETY: the handle came from RegOpenKeyEx and is not used afterwards.
    let _ = unsafe { RegCloseKey(key) };
    answer
}

/// Registers the program, replacing any entry of the same name.
///
/// `command` is stored as given. Use [`command_for`] to build one from a path,
/// or the quoting will be wrong the first time a path contains a space.
///
/// # Errors
///
/// [`PlatformError::Call`] when the key cannot be opened or created, or the
/// value cannot be written.
#[cfg(windows)]
pub fn enable(key_path: &str, name: &str, command: &str) -> Result<(), PlatformError> {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
        RegCreateKeyExW, RegSetValueExW,
    };
    use windows::core::PCWSTR;

    let path = wide(key_path);
    let value = wide(name);
    let data = wide(command);
    let mut key = HKEY::default();

    // SAFETY: the strings are null terminated and `key` is a valid place for
    // the handle. The key exists afterwards, whether or not it did before.
    unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(path.as_ptr()),
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &raw mut key,
            None,
        )
    }
    .ok()
    .map_err(|error| PlatformError::Call {
        call: "RegCreateKeyEx",
        source: std::io::Error::from(error),
    })?;

    // SAFETY: the bytes of `data`, which lives to the end of this function:
    // two per wide character, the terminator included.
    let bytes = unsafe { std::slice::from_raw_parts(data.as_ptr().cast::<u8>(), data.len() * 2) };
    // SAFETY: the slice covers the whole string including its terminator,
    // which is what REG_SZ expects.
    let written = unsafe { RegSetValueExW(key, PCWSTR(value.as_ptr()), None, REG_SZ, Some(bytes)) };

    // SAFETY: the handle came from RegCreateKeyEx and is not used afterwards.
    let _ = unsafe { RegCloseKey(key) };
    written.ok().map_err(|error| PlatformError::Call {
        call: "RegSetValueEx",
        source: std::io::Error::from(error),
    })
}

/// Removes the entry. Succeeds when there was none.
///
/// # Errors
///
/// [`PlatformError::Call`] when the key exists and cannot be opened, or the
/// value exists and cannot be deleted.
#[cfg(windows)]
pub fn disable(key_path: &str, name: &str) -> Result<(), PlatformError> {
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, RegCloseKey, RegDeleteValueW, RegOpenKeyExW,
    };
    use windows::core::PCWSTR;

    let path = wide(key_path);
    let value = wide(name);
    let mut key = HKEY::default();

    // SAFETY: both strings are null terminated; `key` is a valid place for the
    // handle and is closed below.
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(path.as_ptr()),
            Some(0),
            KEY_SET_VALUE,
            &raw mut key,
        )
    };
    if opened == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    opened.ok().map_err(|error| PlatformError::Call {
        call: "RegOpenKeyEx",
        source: std::io::Error::from(error),
    })?;

    // SAFETY: the key is open for setting values, which includes deleting one.
    let deleted = unsafe { RegDeleteValueW(key, PCWSTR(value.as_ptr())) };
    // SAFETY: the handle came from RegOpenKeyEx and is not used afterwards.
    let _ = unsafe { RegCloseKey(key) };

    if deleted == ERROR_FILE_NOT_FOUND {
        // Nothing to remove is the state that was asked for.
        return Ok(());
    }
    deleted.ok().map_err(|error| PlatformError::Call {
        call: "RegDeleteValue",
        source: std::io::Error::from(error),
    })
}

/// Whether Windows lets the entry of this name start, by the value of the
/// same name under `key_path` - [`APPROVED_KEY`] outside the tests:
/// `Some(false)` where it is switched off there, `Some(true)` where it is
/// marked on, nothing where there is no value.
///
/// # Errors
///
/// [`PlatformError::Call`] when the key or the value exists and cannot be
/// read.
#[cfg(windows)]
pub fn approved(key_path: &str, name: &str) -> Result<Option<bool>, PlatformError> {
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RegGetValueW};
    use windows::core::PCWSTR;

    let path = wide(key_path);
    let value = wide(name);
    // Twelve bytes are what Windows writes; room for more, and a longer
    // value is refused with ERROR_MORE_DATA rather than written past the
    // buffer.
    let mut buffer = [0u8; 64];
    let mut size = u32::try_from(buffer.len()).unwrap_or(0);
    // SAFETY: both strings are null terminated and outlive the call; the
    // buffer is `size` bytes, which is what `RRF_RT_REG_BINARY` writes into
    // at the most, and `size` is a valid place for the length it reports.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(path.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_BINARY,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&raw mut size),
        )
    };
    if read == ERROR_FILE_NOT_FOUND {
        // No key, or no value: nobody switched the entry in Windows.
        return Ok(None);
    }
    read.ok().map_err(|error| PlatformError::Call {
        call: "RegGetValue",
        source: std::io::Error::from(error),
    })?;
    let length = usize::try_from(size).unwrap_or(0).min(buffer.len());
    Ok(Some(!is_switched_off(
        buffer.get(..length).unwrap_or_default(),
    )))
}

/// Marks the entry of this name on under `key_path` - [`APPROVED_KEY`]
/// outside the tests - as Windows itself does when it is switched on again
/// in its list of startup apps (`APPROVED`).
///
/// # Errors
///
/// [`PlatformError::Call`] when the key cannot be opened or created, or the
/// value cannot be written.
#[cfg(windows)]
pub fn approve(key_path: &str, name: &str) -> Result<(), PlatformError> {
    set_binary(key_path, name, &APPROVED)
}

/// Writes `data` as a binary value of this name under `key_path`, the key
/// created where it is missing.
#[cfg(windows)]
fn set_binary(key_path: &str, name: &str, data: &[u8]) -> Result<(), PlatformError> {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_BINARY, REG_OPTION_NON_VOLATILE, RegCloseKey,
        RegCreateKeyExW, RegSetValueExW,
    };
    use windows::core::PCWSTR;

    let path = wide(key_path);
    let value = wide(name);
    let mut key = HKEY::default();

    // SAFETY: the strings are null terminated and `key` is a valid place for
    // the handle. The key exists afterwards, whether or not it did before.
    unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(path.as_ptr()),
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &raw mut key,
            None,
        )
    }
    .ok()
    .map_err(|error| PlatformError::Call {
        call: "RegCreateKeyEx",
        source: std::io::Error::from(error),
    })?;

    // SAFETY: the key is open for setting values; `data` is borrowed for the
    // call and Windows copies what it is given.
    let written =
        unsafe { RegSetValueExW(key, PCWSTR(value.as_ptr()), None, REG_BINARY, Some(data)) };
    // SAFETY: the handle came from RegCreateKeyEx and is not used afterwards.
    let _ = unsafe { RegCloseKey(key) };
    written.ok().map_err(|error| PlatformError::Call {
        call: "RegSetValueEx",
        source: std::io::Error::from(error),
    })
}

/// Windows' own switch - not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn approved(key_path: &str, name: &str) -> Result<Option<bool>, PlatformError> {
    let _ = (key_path, name);
    Ok(None)
}

/// Windows' own switch - not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn approve(key_path: &str, name: &str) -> Result<(), PlatformError> {
    let _ = (key_path, name);
    Ok(())
}

/// Whether `command`, as an entry of [`RUN_KEY`] holds it, starts the
/// program at `executable`: its program - the quoted path, or what stands
/// before the first space of an unquoted one - is that path, whatever the
/// case of its letters, which Windows does not tell apart in a path. An
/// entry left by an installation somewhere else starts that one, not this.
pub fn starts(command: &str, executable: &std::path::Path) -> bool {
    let command = command.trim_start();
    let program = match command.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next().unwrap_or_default(),
        None => command
            .split(char::is_whitespace)
            .next()
            .unwrap_or_default(),
    };
    !program.is_empty() && program.to_lowercase() == executable.to_string_lossy().to_lowercase()
}

/// Autostart - not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn read(key_path: &str, name: &str) -> Result<Autostart, PlatformError> {
    let _ = (key_path, name);
    Ok(Autostart::Off)
}

/// Autostart - not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn enable(key_path: &str, name: &str, command: &str) -> Result<(), PlatformError> {
    let _ = (key_path, name, command);
    Ok(())
}

/// Autostart - not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn disable(key_path: &str, name: &str) -> Result<(), PlatformError> {
    let _ = (key_path, name);
    Ok(())
}

/// Builds the command an entry should hold.
///
/// The path is quoted, always. Windows splits an unquoted command at spaces,
/// and the usual place for a program has one in it.
pub fn command_for(executable: &std::path::Path, arguments: &[&str]) -> String {
    let mut command = format!("\"{}\"", executable.display());
    for argument in arguments {
        command.push(' ');
        command.push_str(argument);
    }
    command
}

/// A null-terminated wide string.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// A wide string up to its terminator.
fn from_wide(buffer: &[u16]) -> String {
    let text = buffer.split(|&c| c == 0).next().unwrap_or_default();
    String::from_utf16_lossy(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A key of this test run's own, removed when the test ends.
    ///
    /// Never the real Run key: a test that switched autostart on for whoever
    /// runs it would be a test with an opinion about their machine. And it
    /// takes the key with it - a test that leaves something in the registry
    /// leaves a little more of it every time it runs.
    ///
    /// It sits directly under `Software`, which every account has. Under a
    /// parent of its own, creating it created the parent too, and deleting it
    /// left the parent behind: an empty `Software\HardwareCockpit` that no part of
    /// the program uses.
    struct Scratch(String);

    impl Scratch {
        fn new() -> Self {
            use std::sync::atomic::{AtomicU32, Ordering};
            static COUNTER: AtomicU32 = AtomicU32::new(0);
            Self(format!(
                r"Software\HardwareCockpit-test-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            ))
        }

        fn path(&self) -> &str {
            &self.0
        }
    }

    #[cfg(windows)]
    impl Drop for Scratch {
        fn drop(&mut self) {
            use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteKeyW};
            use windows::core::PCWSTR;

            let path = wide(&self.0);
            // SAFETY: the path is a null-terminated wide string naming a key
            // this test created, under the user's own hive.
            let _ = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(path.as_ptr())) };
        }
    }

    /// Whether the key exists under `HKEY_CURRENT_USER`.
    #[cfg(windows)]
    fn exists(key_path: &str) -> bool {
        use windows::Win32::System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_READ, RegCloseKey, RegOpenKeyExW,
        };
        use windows::core::PCWSTR;

        let path = wide(key_path);
        let mut key = HKEY::default();
        // SAFETY: the path is null terminated and `key` is a valid place for
        // the handle, which is closed below when the key was opened.
        let opened = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(path.as_ptr()),
                Some(0),
                KEY_READ,
                &raw mut key,
            )
        };
        if opened.is_err() {
            return false;
        }
        // SAFETY: the handle came from RegOpenKeyEx and is not used afterwards.
        let _ = unsafe { RegCloseKey(key) };
        true
    }

    /// Switching autostart on in a scratch key creates nothing above it, so
    /// nothing is left once the key is gone.
    #[test]
    #[cfg(windows)]
    fn a_scratch_key_leaves_nothing_above_itself() {
        let scratch = Scratch::new();
        let (parent, _) = scratch.path().rsplit_once('\\').expect("a parent");
        assert!(
            exists(parent),
            "{parent} would be created by the test and left behind"
        );
        enable(scratch.path(), "HardwareCockpit", "\"a.exe\"").expect("enable");
        assert!(exists(scratch.path()));
        let path = scratch.path().to_owned();
        drop(scratch);
        assert!(!exists(&path), "{path} is still there");
    }

    #[test]
    #[cfg(windows)]
    fn nothing_registered_reads_as_off() {
        // Including the case where the key itself does not exist, which is how
        // a machine that has never run this program looks.
        let scratch = Scratch::new();
        let state = read(scratch.path(), "HardwareCockpit").expect("read");
        assert_eq!(state, Autostart::Off);
    }

    #[test]
    #[cfg(windows)]
    fn switching_it_on_and_off_again_leaves_nothing_behind() {
        let scratch = Scratch::new();
        let key = scratch.path();
        enable(
            key,
            "HardwareCockpit",
            r#""C:\Program Files\HardwareCockpit\hwcockpit-ui.exe""#,
        )
        .expect("enable");

        let state = read(key, "HardwareCockpit").expect("read");
        assert!(state.is_on(), "{state:?}");
        assert_eq!(
            state,
            Autostart::On {
                command: r#""C:\Program Files\HardwareCockpit\hwcockpit-ui.exe""#.to_owned()
            }
        );

        disable(key, "HardwareCockpit").expect("disable");
        assert_eq!(read(key, "HardwareCockpit").expect("read"), Autostart::Off);
    }

    #[test]
    #[cfg(windows)]
    fn switching_it_off_twice_is_switching_it_off() {
        // An interface offers a switch, and a switch gets flipped twice.
        let scratch = Scratch::new();
        let key = scratch.path();
        disable(key, "HardwareCockpit").expect("first");
        disable(key, "HardwareCockpit").expect("second");
    }

    #[test]
    #[cfg(windows)]
    fn registering_twice_replaces_rather_than_doubles() {
        let scratch = Scratch::new();
        let key = scratch.path();
        enable(key, "HardwareCockpit", "\"a.exe\"").expect("first");
        enable(key, "HardwareCockpit", "\"b.exe\" --minimized").expect("second");

        assert_eq!(
            read(key, "HardwareCockpit").expect("read"),
            Autostart::On {
                command: "\"b.exe\" --minimized".to_owned()
            }
        );
        disable(key, "HardwareCockpit").expect("clean up");
    }

    #[test]
    fn the_path_is_quoted_because_windows_splits_at_spaces() {
        // An unquoted entry looks right in the registry editor and starts
        // nothing at all.
        let command = command_for(
            std::path::Path::new(r"C:\Program Files\HardwareCockpit\hwcockpit-ui.exe"),
            &["--minimized"],
        );
        assert_eq!(
            command,
            r#""C:\Program Files\HardwareCockpit\hwcockpit-ui.exe" --minimized"#
        );
    }

    /// What the forensic record gives for the value Windows' list of
    /// startup apps writes: 2 or 6 on, 3 switched off with its moment
    /// after it; the bit between them is the switch, and an empty value
    /// says nothing.
    #[test]
    fn the_first_byte_says_whether_windows_switched_the_entry_off() {
        let switched_off = [3, 0, 0, 0, 0x40, 0x1b, 0x6a, 0x2d, 0x93, 0x5e, 0xdb, 0x01];
        assert!(is_switched_off(&switched_off));
        assert!(is_switched_off(&[7, 0, 0, 0]));
        assert!(!is_switched_off(&APPROVED));
        assert!(!is_switched_off(&[6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
        assert!(!is_switched_off(&[]));
    }

    /// Nothing under the key reads as nobody having switched the entry; a
    /// value switched off reads as off, and once approved as on, with the
    /// bytes Windows writes for it.
    #[test]
    #[cfg(windows)]
    fn an_entry_switched_off_in_windows_is_read_so_and_approved_again() {
        let scratch = Scratch::new();
        let key = scratch.path();
        assert_eq!(approved(key, "HardwareCockpit").expect("read"), None);
        set_binary(
            key,
            "HardwareCockpit",
            &[3, 0, 0, 0, 0x40, 0x1b, 0x6a, 0x2d, 0x93, 0x5e, 0xdb, 0x01],
        )
        .expect("switched off");
        assert_eq!(approved(key, "HardwareCockpit").expect("read"), Some(false));
        // Another entry's value says nothing of this one.
        assert_eq!(approved(key, "Other").expect("read"), None);
        approve(key, "HardwareCockpit").expect("approve");
        assert_eq!(approved(key, "HardwareCockpit").expect("read"), Some(true));
    }

    /// An entry starts this program where its program is this path, quoted
    /// or not, whatever the case of its letters; one of another installation
    /// does not.
    #[test]
    fn an_entry_starts_this_program_only_from_this_path() {
        let here = std::path::Path::new(r"C:\Program Files\HardwareCockpit\hwcockpit-ui.exe");
        assert!(starts(
            r#""C:\Program Files\HardwareCockpit\hwcockpit-ui.exe" --minimized"#,
            here
        ));
        assert!(starts(
            r#""c:\program files\hardwarecockpit\HwCockpit-UI.exe" --minimized"#,
            here
        ));
        assert!(!starts(
            r#""D:\Tools\HardwareCockpit\hwcockpit-ui.exe" --minimized"#,
            here
        ));
        let plain = std::path::Path::new(r"C:\tools\hwcockpit-ui.exe");
        assert!(starts(r"C:\tools\hwcockpit-ui.exe --minimized", plain));
        assert!(!starts(r"C:\tools\hwcockpit-ui.exe.old", plain));
        assert!(!starts("", plain));
        assert!(!starts(r#""""#, plain));
    }

    #[test]
    fn a_command_without_arguments_is_just_the_quoted_path() {
        let command = command_for(std::path::Path::new(r"C:\tools\hwcockpit-ui.exe"), &[]);
        assert_eq!(command, r#""C:\tools\hwcockpit-ui.exe""#);
    }
}
