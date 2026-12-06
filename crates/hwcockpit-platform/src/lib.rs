// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

// The functions of this crate say how they fail. Off for the workspace, where
// most fallible functions are the service's own plumbing; on here, where the
// types are what the service, the window and the command line all build on.
#![warn(clippy::missing_errors_doc)]
// No index or slice that can panic in the service path (AGENTS.md, rule 5):
// `get`, iterators and checked splits instead. Tests may index; `clippy.toml`
// allows it there.
#![warn(clippy::indexing_slicing)]
//! Windows system functions without hardware access (ADR-0012).
//!
//! **Not an interface for others** (ADR-0204). What HardwareCockpit offers programs
//! of anybody else's is the pipe protocol (`hwcockpit-ipc`); this crate changes
//! with the service and its clients.
//!
//! Home of service helpers and service control, the named pipe transport with
//! its own access control list, client identity and permissions, power
//! notifications and file system permissions. Also the little the binaries
//! need and none owns: the size limit of a day's log file (`logsize`), the
//! log of the window and of the command line (`userlog`), and
//! how much memory a process holds (`process_memory`, ADR-0137).
//!
//! **Two parts** (ADR-0230). What the window and the command line need of
//! the desktop - notifications, dialogs, the look, the language, the tray's
//! pictures, autostart and elevation - lies under [`desktop`]; everything
//! else is what the service may use. The service's sources never name
//! `desktop`, and a test over them holds that line (`hwcockpitd`,
//! `the_service_names_no_desktop_function`), so a review of what the service
//! runs reads this crate without `desktop`.
//!
//! Together with `hwcockpit-hw` this is the only place where
//! `unsafe` is allowed; every block carries a `SAFETY` comment
//! (AGENTS.md, rule 3) and Clippy enforces it through
//! `clippy::undocumented_unsafe_blocks`.
//!
//! Everything this crate exposes is safe to call.

pub mod account;
pub mod console;
pub mod desktop;
pub mod eventlog;
pub mod folder;
pub mod instance;
pub mod logsize;
pub mod os;
pub mod pace;
#[cfg(windows)]
pub mod pipe;
pub mod power;
pub mod power_plan;
pub mod process_memory;
pub mod registration;
pub mod run_lock;
pub mod scm;
pub mod service;
#[cfg(windows)]
mod token;
pub mod userlog;
pub mod waitable;
#[cfg(windows)]
pub mod wireless;

use std::time::Duration;

/// Error while calling a system function.
#[derive(Debug, thiserror::Error)]
pub enum PlatformError {
    /// A Windows call failed.
    #[error("system call {call} failed: {source}")]
    Call {
        /// Name of the call, so logs point at the right place.
        call: &'static str,
        /// The underlying error.
        #[source]
        source: std::io::Error,
    },
    /// The thread could not stop impersonating a client, and still runs as
    /// that client.
    ///
    /// Not something to carry on through, on that thread or at all:
    /// Microsoft's answer is to end the process (`RevertToSelf`, Remarks). A
    /// caller that gets this runs no further code on the thread it asked from.
    #[error("could not stop impersonating the client: {source}")]
    StillImpersonating {
        /// The underlying error.
        #[source]
        source: std::io::Error,
    },
    /// Something is not what it has to be, and was left alone rather than
    /// followed - a junction where a folder belongs, say.
    #[error("{path} was refused: {reason}")]
    Refused {
        /// What was refused.
        path: String,
        /// Why, in words for the log.
        reason: &'static str,
    },
}

/// Time the system has been running since the last boot.
#[cfg(windows)]
pub fn system_uptime() -> Duration {
    use windows::Win32::System::SystemInformation::GetTickCount64;

    // SAFETY: GetTickCount64 takes no arguments, only reads a kernel counter and
    // has no failure mode. The return value is always a valid millisecond count.
    let millis = unsafe { GetTickCount64() };
    Duration::from_millis(millis)
}

/// Uptime of the system - not available outside Windows.
///
/// Exists so tooling can compile the crate elsewhere; HardwareCockpit itself runs on
/// Windows only (ADR-0002).
#[cfg(not(windows))]
pub fn system_uptime() -> Duration {
    Duration::ZERO
}

/// Today's date on this machine's clock and in its time zone: year, month,
/// day.
///
/// For names a person reads, such as the file an exported configuration is
/// offered under (ADR-0023) - a date in UTC would be yesterday's for the first
/// hours of every day east of Greenwich.
#[cfg(windows)]
pub fn local_date() -> Option<(u16, u16, u16)> {
    use windows::Win32::System::SystemInformation::GetLocalTime;

    // SAFETY: GetLocalTime takes no arguments, cannot fail and returns the
    // structure by value; nothing is borrowed across the call.
    let now = unsafe { GetLocalTime() };
    Some((now.wYear, now.wMonth, now.wDay))
}

/// Not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn local_date() -> Option<(u16, u16, u16)> {
    None
}

/// The time of day a moment reads on this machine's clock, in its time zone
/// with the daylight saving time of that moment's date: hours, minutes and
/// seconds. The moment is in milliseconds since 1970-01-01, UTC.
///
/// For a moment a person reads beside the clock on the wall - when the
/// window lost the service, how old its last readings are.
pub fn local_time_of_day(unix_ms: u64) -> Option<(u16, u16, u16)> {
    local_moment(unix_ms).map(|moment| (moment.hour, moment.minute, moment.second))
}

/// A moment as this machine's clock and calendar read it (`local_moment`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalMoment {
    /// The year, in full: 2026.
    pub year: u16,
    /// The month, 1 to 12.
    pub month: u16,
    /// The day of the month, 1 to 31.
    pub day: u16,
    /// The hour, 0 to 23.
    pub hour: u16,
    /// The minute, 0 to 59.
    pub minute: u16,
    /// The second, 0 to 59.
    pub second: u16,
}

/// The date and the time of day a moment reads on this machine's clock, in
/// its time zone with the daylight saving time of that moment's date. The
/// moment is in milliseconds since 1970-01-01, UTC.
///
/// For a day and a time a person reads - the window's catalogue writes them
/// in the reader's own order (`crates/hwcockpit-ui/src/words/locale.rs`).
#[cfg(windows)]
pub fn local_moment(unix_ms: u64) -> Option<LocalMoment> {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

    // FILETIME counts 100 ns since 1601-01-01; 11 644 473 600 s lie between
    // that and 1970-01-01.
    let ticks = unix_ms
        .checked_add(11_644_473_600_000)?
        .checked_mul(10_000)?;
    let file = FILETIME {
        // Low and high half of the count, as the structure keeps them.
        dwLowDateTime: u32::try_from(ticks & 0xFFFF_FFFF).ok()?,
        dwHighDateTime: u32::try_from(ticks >> 32).ok()?,
    };
    let mut utc = SYSTEMTIME::default();
    // SAFETY: both pointers are to structures owned by this frame, valid for
    // the call and not borrowed afterwards.
    unsafe { FileTimeToSystemTime(&raw const file, &raw mut utc) }.ok()?;
    let mut local = SYSTEMTIME::default();
    // SAFETY: no time zone given means the one in force on this machine; the
    // two structures are this frame's own and outlive the call.
    unsafe { SystemTimeToTzSpecificLocalTime(None, &raw const utc, &raw mut local) }.ok()?;
    Some(LocalMoment {
        year: local.wYear,
        month: local.wMonth,
        day: local.wDay,
        hour: local.wHour,
        minute: local.wMinute,
        second: local.wSecond,
    })
}

/// Not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn local_moment(_unix_ms: u64) -> Option<LocalMoment> {
    None
}

/// Random bytes from the system, for a salt or a token.
///
/// `None` where the system refused. Every caller has to say what it does then,
/// because a salt that quietly became a constant would be worse than none: it
/// would look like one and protect nothing.
#[cfg(windows)]
#[must_use]
pub fn random_bytes<const N: usize>() -> Option<[u8; N]> {
    use windows::Win32::Security::Cryptography::{
        BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom,
    };

    let mut bytes = [0u8; N];
    // SAFETY: the buffer is `N` bytes long and `N` is what is passed. A null
    // algorithm handle with the system flag is the documented way to ask for
    // the platform's own generator.
    let status = unsafe { BCryptGenRandom(None, &mut bytes, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    status.is_ok().then_some(bytes)
}

/// Not available outside Windows (ADR-0002).
#[cfg(not(windows))]
#[must_use]
pub fn random_bytes<const N: usize>() -> Option<[u8; N]> {
    None
}

/// How this boot is recognised.
///
/// The service stores it alongside the saved original hardware state in
/// `state/restore.json`. When the service restarts within the same boot it
/// recognises the file as its own and restores from it instead of capturing the
/// state again - the chip may still be in manual mode at that point
/// (`docs/02-architecture/security-model.md`).
///
/// # Why two numbers
///
/// The reckoned one was here first and was the whole answer, and it has a
/// failure mode that is nobody's fault: the wall clock moves - an NTP
/// correction after a wake, a domain synchronisation, somebody setting the
/// clock - and one boot falls into two. The next start then takes its own file
/// for a stranger's.
///
/// So the counter Windows raises at every start is read and used where it can
/// be, because a read number knows nothing of clocks. The reckoned one stays
/// as the fallback for a machine where the value is missing, and because a
/// file written by a build that only had it must still be readable
/// (ADR-0058).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BootIdentity {
    /// The counter the system raises at every start, where it could be read.
    ///
    /// Measured on the notebook on 2026-09-29: it rises by one per start -
    /// after a restart, a shutdown and a hard power-off alike - and stays the
    /// same across hibernation, which is what ADR-0067 is about
    /// (`docs/02-architecture/security-model.md`, section 2.2, "State of
    /// implementation: sleep and waking").
    pub counter: Option<u64>,
    /// Wall clock minus uptime, in seconds. Always present.
    pub reckoned: u64,
}

impl BootIdentity {
    /// Whether a saved identity names this same boot.
    ///
    /// Exact where both sides were read, because a read number needs no
    /// tolerance and a tolerance is a thing to get wrong. Where either side
    /// had to reckon, the old comparison applies, tolerance and all: two calls
    /// a moment apart can land on either side of a second.
    ///
    /// Neither form can merge two boots. Shutting a machine down and starting
    /// it again takes far longer than the tolerance, and the counter rises.
    #[must_use]
    pub fn same_boot(self, saved: Self) -> bool {
        match (self.counter, saved.counter) {
            (Some(mine), Some(theirs)) => mine == theirs,
            _ => self.reckoned.abs_diff(saved.reckoned) <= BOOT_ID_TOLERANCE_S,
        }
    }
}

/// How this boot is recognised, as of now.
pub fn boot_identity() -> BootIdentity {
    BootIdentity {
        counter: boot_counter(),
        reckoned: reckoned_boot_id(),
    }
}

/// When this boot began, by the clock as it stands now: the wall clock less
/// the time the system has been running (`GetTickCount64`, which counts on
/// through sleep and hibernation).
///
/// The moment the reckoned identity rounds to seconds, kept whole, for a
/// comparison with a file's last write time: a damaged state file written
/// before this moment was not written by a run of this boot (ADR-0239).
/// `None` where it cannot be worked out: outside Windows, where there is no
/// uptime to take away, and where the subtraction leaves the range a time
/// can hold.
#[cfg(windows)]
pub fn boot_started() -> Option<std::time::SystemTime> {
    std::time::SystemTime::now().checked_sub(system_uptime())
}

/// Not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn boot_started() -> Option<std::time::SystemTime> {
    None
}

/// The start of this boot, as a Unix timestamp, worked out from the clock.
fn reckoned_boot_id() -> u64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or(Duration::ZERO);
    now.saturating_sub(system_uptime()).as_secs()
}

/// Where the system keeps the counter it raises at every start.
///
/// Undocumented, which is why everything here treats its absence as ordinary
/// rather than as a fault: a machine without it falls back on the reckoned
/// identity and is no worse off than every build before this one.
///
/// Public because the uninstaller reads the same value to tell whether the
/// machine has restarted since the service last saved a state (ADR-0237), and
/// a test holds its script to these two names
/// (`the_uninstaller_reads_the_boot_counter_the_service_reads` in
/// `crates/hwcockpit-ui/src/installer_script.rs`).
pub const BOOT_COUNTER_KEY: &str =
    r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management\PrefetchParameters";

/// The value's name under that key.
pub const BOOT_COUNTER_VALUE: &str = "BootId";

/// The counter the system raises at every start, if it can be read.
///
/// `None` where the value is missing, is not a number, or cannot be read. None
/// of those is worth a line in the log at every start: the fallback is the
/// behaviour every earlier build had.
#[cfg(windows)]
fn boot_counter() -> Option<u64> {
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
    use windows::core::PCWSTR;

    let key = wide(BOOT_COUNTER_KEY);
    let name = wide(BOOT_COUNTER_VALUE);
    let mut value = 0u32;
    let mut size = u32::try_from(size_of::<u32>()).ok()?;

    // SAFETY: both strings are null terminated and outlive the call. The
    // buffer is a `u32` and `size` says so, which is what `RRF_RT_REG_DWORD`
    // requires; nothing else is borrowed across the call.
    let read = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(std::ptr::from_mut(&mut value).cast()),
            Some(&raw mut size),
        )
    };
    (read == ERROR_SUCCESS).then(|| u64::from(value))
}

/// Not available outside Windows (ADR-0002).
#[cfg(not(windows))]
fn boot_counter() -> Option<u64> {
    None
}

/// A null-terminated wide string.
#[cfg(windows)]
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The size of `T` as the `u32` a Windows call takes for the length of a
/// structure, checked when the crate is built.
///
/// Worked out at run time with a fallback, the one case the fallback is for
/// would hand Windows a length of 4 GiB for a structure of a few bytes. No
/// structure passed comes near that, and one that did would not build.
#[cfg(windows)]
#[expect(
    clippy::cast_possible_truncation,
    reason = "the size is asserted above to fit a u32 before it is narrowed"
)]
pub(crate) const fn length_of<T>() -> u32 {
    const {
        assert!(
            size_of::<T>() <= 0xFFFF_FFFF,
            "a structure handed to Windows has a length that fits a u32"
        );
    }
    size_of::<T>() as u32
}

/// How far two reckoned boot identifiers of the same boot may sit apart, in
/// seconds.
const BOOT_ID_TOLERANCE_S: u64 = 2;

/// Narrows where this process looks for a DLL to System32 alone (ADR-0249).
///
/// `security-model.md` has promised this since it was written, and nothing
/// did it. It matters because `hwcockpitd --diagnose` is meant to be run on
/// somebody else's machine, as an administrator, and typically from the folder
/// a browser put it in. Without this, a DLL sitting in that folder is searched
/// before System32 and loaded with those rights.
///
/// System32 and nothing else: with the program's own folder beside it
/// (`LOAD_LIBRARY_SEARCH_APPLICATION_DIR`), Windows still searched that folder
/// first - the order `LoadLibraryExW` gives for several search flags - and the
/// folder a browser put the program in was in the search after all. No
/// HardwareCockpit program loads anything from its own folder; a DLL of its own,
/// should one ever be shipped, is loaded by its full path.
///
/// This covers what the process loads while it runs - the vendor libraries of
/// ADR-0024 and their dependencies. It does **not** cover the imports resolved
/// before `main` is reached; those are the linker's business, and
/// `hwcockpitd/build.rs`, `hwcockpit/build.rs` and `hwcockpit-ui/build.rs` pass
/// `/DEPENDENTLOADFLAG` for them. The window calls this as well: it loads its
/// drawing backends' libraries while it runs.
///
/// The service installed under `%ProgramFiles%` was never exposed - no
/// ordinary user may write there - so this changes nothing for it.
///
/// Errors are returned rather than swallowed, but a caller may reasonably go
/// on: a process that could not narrow its search path is no worse off than
/// every build before this one.
///
/// # Errors
///
/// [`PlatformError::Call`] when `SetDefaultDllDirectories` refuses System32
/// as the one search location.
#[cfg(windows)]
pub fn restrict_dll_search() -> Result<(), PlatformError> {
    use windows::Win32::System::LibraryLoader::{
        LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
    };

    // System32 - the one place the security model names (ADR-0249). Not
    // `LOAD_LIBRARY_SEARCH_APPLICATION_DIR`: nothing is loaded from the
    // program's own folder, and with it that folder is searched before
    // System32. Not `LOAD_LIBRARY_SEARCH_USER_DIRS` either: nothing here calls
    // `AddDllDirectory`, so it would widen the search to a set this process
    // never fills.
    let directories = LOAD_LIBRARY_SEARCH_SYSTEM32;

    // SAFETY: the call takes a flag word and nothing else - no pointers, no
    // handles, no lifetimes. It fails only on a flag combination Windows does
    // not accept, which is a constant here.
    unsafe { SetDefaultDllDirectories(directories) }.map_err(|error| PlatformError::Call {
        call: "SetDefaultDllDirectories",
        source: std::io::Error::other(error),
    })
}

/// Does nothing off Windows (ADR-0002).
#[cfg(not(windows))]
pub fn restrict_dll_search() -> Result<(), PlatformError> {
    Ok(())
}

/// Two of Windows' process mitigations for the service, set from inside the
/// process:
///
/// - **No extension points:** none of the legacy ways in which Windows
///   loads somebody else's library into every process - `AppInit_DLLs`,
///   layered network providers, input methods, global window hooks. The
///   service has no window and uses none of them.
/// - **What images it loads:** none from a remote place - a share - and
///   none marked low integrity, and System32 searched before the program's
///   folder should anything ask for a library by a bare name. The service
///   loads its libraries from System32 and PawnIOLib by its full local
///   path (`restrict_dll_search`; `crates/hwcockpit-hw/src/pawnio.rs`).
///
/// What is not set, and why: `StrictHandleCheck` turns a handle used after
/// it was closed into the end of the process, which for the one process
/// that writes to the hardware is an outage before it is a protection; a
/// signature policy that admits Microsoft's images alone would refuse
/// PawnIOLib and the vendors' libraries; "no dynamic code" is not known to
/// hold for the vendors' libraries. Run before anything else is loaded, as
/// [`restrict_dll_search`] is, and as little fatal: a process without them
/// is no worse off than every build before this one.
///
/// # Errors
///
/// [`PlatformError::Call`] naming the policy Windows refused; the other is
/// still set where it can be.
#[cfg(windows)]
pub fn mitigate() -> Result<(), PlatformError> {
    use windows::Win32::System::SystemServices::{
        PROCESS_MITIGATION_EXTENSION_POINT_DISABLE_POLICY, PROCESS_MITIGATION_IMAGE_LOAD_POLICY,
    };
    use windows::Win32::System::Threading::{
        ProcessExtensionPointDisablePolicy, ProcessImageLoadPolicy, SetProcessMitigationPolicy,
    };

    /// `DisableExtensionPoints`, the first bit of the policy's flags.
    const DISABLE_EXTENSION_POINTS: u32 = 1;
    /// `NoRemoteImages`, `NoLowMandatoryLabelImages` and
    /// `PreferSystem32Images`, the first three bits of the policy's flags.
    const IMAGE_LOAD: u32 = 0b111;

    let mut extension = PROCESS_MITIGATION_EXTENSION_POINT_DISABLE_POLICY::default();
    extension.Anonymous.Flags = DISABLE_EXTENSION_POINTS;
    // SAFETY: the policy is a local of the size given, alive for the call,
    // of the type the policy number names.
    let extension_set = unsafe {
        SetProcessMitigationPolicy(
            ProcessExtensionPointDisablePolicy,
            (&raw const extension).cast(),
            size_of::<PROCESS_MITIGATION_EXTENSION_POINT_DISABLE_POLICY>(),
        )
    };

    let mut images = PROCESS_MITIGATION_IMAGE_LOAD_POLICY::default();
    images.Anonymous.Flags = IMAGE_LOAD;
    // SAFETY: as above, for the image load policy.
    let images_set = unsafe {
        SetProcessMitigationPolicy(
            ProcessImageLoadPolicy,
            (&raw const images).cast(),
            size_of::<PROCESS_MITIGATION_IMAGE_LOAD_POLICY>(),
        )
    };

    extension_set
        .map_err(|error| PlatformError::Call {
            call: "SetProcessMitigationPolicy (extension points)",
            source: std::io::Error::other(error),
        })
        .and(images_set.map_err(|error| PlatformError::Call {
            call: "SetProcessMitigationPolicy (image loads)",
            source: std::io::Error::other(error),
        }))
}

/// Does nothing off Windows (ADR-0002).
#[cfg(not(windows))]
pub fn mitigate() -> Result<(), PlatformError> {
    Ok(())
}

/// Directory HardwareCockpit keeps its data in: `%ProgramData%\HardwareCockpit` (ADR-0008).
///
/// Asked of Windows rather than hard coded, because `%ProgramData%` is not
/// `C:\ProgramData` on every installation - and asked of Windows rather than
/// of the environment, which is the caller's to change: an elevated run
/// outside the service (`--console`, `--restore-only`, `--uninstall`)
/// inherits the variables of the account that started it,
/// and taken from there its state file, configuration and logs could be
/// put in a folder that account writes to. The directory is not created
/// here: whoever writes into it decides that, and a read has no business
/// creating anything.
///
/// # Errors
///
/// [`PlatformError::Call`] when Windows does not name the folder, or names it
/// in a string that is not valid UTF-16.
#[cfg(windows)]
pub fn data_dir() -> Result<std::path::PathBuf, PlatformError> {
    known_folder(&windows::Win32::UI::Shell::FOLDERID_ProgramData)
        .map(|root| root.join("HardwareCockpit"))
}

/// A known folder, as Windows keeps it - not as the environment says.
///
/// No token: the view of the account this runs as, which for the folders
/// asked here - the programs and the machine's data - is the machine's.
///
/// # Errors
///
/// [`PlatformError::Call`] when Windows does not name the folder, or names it
/// in a string that is not valid UTF-16.
#[cfg(windows)]
pub(crate) fn known_folder(id: &windows::core::GUID) -> Result<std::path::PathBuf, PlatformError> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath};

    // SAFETY: `id` is a GUID the caller holds for the length of the call; no
    // token means this account's view.
    let path = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }.map_err(|error| {
        PlatformError::Call {
            call: "SHGetKnownFolderPath",
            source: std::io::Error::from(error),
        }
    })?;
    // SAFETY: on success the call hands over a null-terminated wide string.
    let text = unsafe { path.to_string() };
    // SAFETY: the string was allocated by the call for the caller to free,
    // and is freed once, after it was copied.
    unsafe { CoTaskMemFree(Some(path.0 as *const core::ffi::c_void)) };
    text.map(std::path::PathBuf::from)
        .map_err(|error| PlatformError::Call {
            call: "SHGetKnownFolderPath",
            source: std::io::Error::new(std::io::ErrorKind::InvalidData, error),
        })
}

/// Data directory - not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn data_dir() -> Result<std::path::PathBuf, PlatformError> {
    Ok(std::path::PathBuf::from("HardwareCockpit"))
}

/// Whether the current process runs with an elevated token.
///
/// Reading the Super I/O chips needs administrator rights: the PawnIO driver
/// grants access only to SYSTEM and Administrators. Without this check a run
/// as a normal user looks exactly like a machine without a supported chip,
/// which is the most misleading failure mode a diagnostic tool can have.
///
/// # Errors
///
/// [`PlatformError::Call`] when this process's token cannot be opened or its
/// elevation cannot be read from it.
#[cfg(windows)]
pub fn is_elevated() -> Result<bool, PlatformError> {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Security::{
        GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    let mut token = HANDLE::default();
    // SAFETY: returns the pseudo handle for this process, which needs no
    // closing; it takes nothing.
    let process = unsafe { GetCurrentProcess() };
    // SAFETY: `token` is a valid writable HANDLE that the call fills in on
    // success; it is only read after checking the result.
    unsafe { OpenProcessToken(process, TOKEN_QUERY, &raw mut token) }.map_err(|error| {
        PlatformError::Call {
            call: "OpenProcessToken",
            source: std::io::Error::from(error),
        }
    })?;
    let token = token::Token::new(token);

    let mut elevation = TOKEN_ELEVATION::default();
    let mut returned = 0u32;
    // SAFETY: `elevation` is a valid TOKEN_ELEVATION of exactly the size
    // passed, which is what TokenElevation expects, and `token` came from the
    // successful call above. `returned` is a valid writable u32.
    let result = unsafe {
        GetTokenInformation(
            token.handle(),
            TokenElevation,
            Some((&raw mut elevation).cast()),
            length_of::<TOKEN_ELEVATION>(),
            &raw mut returned,
        )
    };

    result.map_err(|error| PlatformError::Call {
        call: "GetTokenInformation",
        source: std::io::Error::from(error),
    })?;
    Ok(elevation.TokenIsElevated != 0)
}

/// Elevation state - not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn is_elevated() -> Result<bool, PlatformError> {
    Ok(false)
}

/// A privilege of a token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Privilege {
    /// Its name, e.g. `SeChangeNotifyPrivilege`.
    pub name: String,
    /// Whether it is switched on. A privilege that is held but off takes
    /// effect only once the process switches it on.
    pub enabled: bool,
}

/// The privileges of this process's token.
///
/// What the service logs when it starts, so that the list the service
/// control manager left it with can be read rather than assumed (ADR-0005,
/// ADR-0029).
///
/// # Errors
///
/// [`PlatformError::Call`] when this process's token cannot be opened, its
/// privileges cannot be read from it, or Windows wrote fewer bytes than the
/// list it reports needs.
#[cfg(windows)]
pub fn privileges() -> Result<Vec<Privilege>, PlatformError> {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Security::TOKEN_QUERY;
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    let mut token = HANDLE::default();
    // SAFETY: returns the pseudo handle for this process, which needs no
    // closing; it takes nothing.
    let process = unsafe { GetCurrentProcess() };
    // SAFETY: `token` is a valid place for the result, read only on success.
    unsafe { OpenProcessToken(process, TOKEN_QUERY, &raw mut token) }.map_err(|error| {
        PlatformError::Call {
            call: "OpenProcessToken",
            source: std::io::Error::from(error),
        }
    })?;
    let token = token::Token::new(token);
    token::privileges_of(token.handle())
}

/// Privileges - not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn privileges() -> Result<Vec<Privilege>, PlatformError> {
    Ok(Vec::new())
}

#[cfg(test)]
mod tests {
    #[test]
    #[cfg(windows)]
    fn every_process_holds_the_privilege_windows_never_takes_away() {
        // SeChangeNotifyPrivilege is kept even in a service that asked for
        // no privileges at all, which makes it the one safe to look for.
        let privileges = privileges().expect("the own token");
        assert!(
            privileges
                .iter()
                .any(|privilege| privilege.name == "SeChangeNotifyPrivilege"),
            "{privileges:?}"
        );
    }

    use super::*;

    /// Once set, the two policies read back as set - extension points off, and
    /// no remote or low-integrity images with System32 first. Set in this test
    /// process as the service sets them in its own; nothing a test here does
    /// uses an extension point or loads an image from a share.
    #[test]
    #[cfg(windows)]
    fn the_service_s_mitigations_take_hold() {
        use windows::Win32::System::SystemServices::{
            PROCESS_MITIGATION_EXTENSION_POINT_DISABLE_POLICY, PROCESS_MITIGATION_IMAGE_LOAD_POLICY,
        };
        use windows::Win32::System::Threading::{
            GetCurrentProcess, GetProcessMitigationPolicy, ProcessExtensionPointDisablePolicy,
            ProcessImageLoadPolicy,
        };

        mitigate().expect("both set");
        // SAFETY: returns the pseudo handle for this process, which needs no
        // closing; it takes nothing.
        let process = unsafe { GetCurrentProcess() };

        let mut extension = PROCESS_MITIGATION_EXTENSION_POINT_DISABLE_POLICY::default();
        // SAFETY: the pseudo handle of this process, and a local of the size
        // given, of the type the policy number names.
        unsafe {
            GetProcessMitigationPolicy(
                process,
                ProcessExtensionPointDisablePolicy,
                (&raw mut extension).cast(),
                size_of::<PROCESS_MITIGATION_EXTENSION_POINT_DISABLE_POLICY>(),
            )
        }
        .expect("read back");
        // SAFETY: the union holds the flags as Windows wrote them.
        assert_eq!(unsafe { extension.Anonymous.Flags } & 1, 1);

        let mut images = PROCESS_MITIGATION_IMAGE_LOAD_POLICY::default();
        // SAFETY: as above.
        unsafe {
            GetProcessMitigationPolicy(
                process,
                ProcessImageLoadPolicy,
                (&raw mut images).cast(),
                size_of::<PROCESS_MITIGATION_IMAGE_LOAD_POLICY>(),
            )
        }
        .expect("read back");
        // SAFETY: as above.
        assert_eq!(unsafe { images.Anonymous.Flags } & 0b111, 0b111);
    }

    /// A structure's length is its size, as the `u32` Windows takes.
    #[test]
    #[cfg(windows)]
    fn a_length_is_the_size_of_the_structure() {
        use windows::Win32::Security::TOKEN_ELEVATION;
        use windows::Win32::UI::Shell::SHELLEXECUTEINFOW;

        assert_eq!(length_of::<TOKEN_ELEVATION>(), 4);
        assert_eq!(
            length_of::<SHELLEXECUTEINFOW>() as usize,
            size_of::<SHELLEXECUTEINFOW>()
        );
        assert_eq!(length_of::<[u8; 0]>(), 0);
    }

    /// A moment's time of day differs from UTC's by the zone's offset alone:
    /// the seconds stay, and the minutes too in every zone that is a whole or
    /// a half hour away (all but a handful).
    #[test]
    #[cfg(windows)]
    fn a_moment_is_read_on_this_machine_s_clock() {
        // 2026-10-12T07:06:04.250Z.
        let (hours, minutes, seconds) =
            local_time_of_day(1_791_788_764_250).expect("a time of day");
        assert!(hours < 24, "{hours}");
        assert!(
            minutes == 6 || minutes == 36 || minutes == 51 || minutes == 21,
            "{minutes}"
        );
        assert_eq!(seconds, 4);
    }

    #[test]
    #[cfg(windows)]
    #[expect(
        clippy::duration_suboptimal_units,
        reason = "Duration::from_days is still unstable in Rust 1.99; revisit when the toolchain is bumped"
    )]
    fn uptime_is_plausible() {
        let uptime = system_uptime();
        assert!(uptime > Duration::from_secs(1), "uptime was {uptime:?}");
        assert!(uptime < Duration::from_secs(60 * 60 * 24 * 365 * 5));
    }

    /// An identity with no counter, as a machine without the value has and as
    /// every file written before ADR-0058 holds.
    fn reckoned(seconds: u64) -> BootIdentity {
        BootIdentity {
            counter: None,
            reckoned: seconds,
        }
    }

    #[test]
    fn two_boots_are_never_the_same_boot() {
        // The tolerance may absorb the jitter of one boot and nothing more.
        // A restart takes seconds even on the fastest machine.
        assert!(reckoned(1_700_000_000).same_boot(reckoned(1_700_000_000)));
        assert!(reckoned(1_700_000_000).same_boot(reckoned(1_700_000_001)));
        assert!(!reckoned(1_700_000_000).same_boot(reckoned(1_700_000_010)));
        assert!(!reckoned(1_700_000_000).same_boot(reckoned(1_700_086_400)));
    }

    #[test]
    fn a_clock_that_jumps_does_not_split_one_boot_in_two() {
        // An NTP correction moves the wall clock, the reckoned identity moves
        // with it, and the next start used to take its own file for a
        // stranger's. With both counters read, the clock has nothing to say
        // about it.
        let before = BootIdentity {
            counter: Some(617),
            reckoned: 1_700_000_000,
        };
        let after_the_correction = BootIdentity {
            counter: Some(617),
            reckoned: 1_700_000_900,
        };
        assert!(
            after_the_correction.same_boot(before),
            "fifteen minutes of clock correction is not a new boot"
        );
        // And the tolerance is gone where the counter is there: the two
        // numbers of one boot are equal or they are different boots.
        let next_boot = BootIdentity {
            counter: Some(618),
            reckoned: 1_700_000_001,
        };
        assert!(
            !next_boot.same_boot(before),
            "one second apart, and a different boot all the same"
        );
    }

    #[test]
    fn a_file_from_a_build_without_the_counter_is_still_read() {
        // Backwards compatibility is not politeness here: the file names the
        // controls a crashed run left driven, and refusing to read it would
        // leave those fans in manual mode until a cold start.
        let now = BootIdentity {
            counter: Some(617),
            reckoned: 1_700_000_000,
        };
        assert!(
            now.same_boot(reckoned(1_700_000_001)),
            "an older file falls back on the comparison it was written for"
        );
        assert!(!now.same_boot(reckoned(1_700_086_400)));
    }

    #[test]
    #[cfg(windows)]
    fn the_data_directory_sits_under_program_data() {
        let dir = data_dir().expect("Windows names ProgramData on every install");
        assert!(dir.is_absolute(), "{}", dir.display());
        assert!(dir.ends_with("HardwareCockpit"), "{}", dir.display());
    }

    /// The data directory is Windows' answer, not the environment's: a
    /// caller that points `ProgramData` somewhere it writes itself moves
    /// nothing of the service there.
    #[test]
    #[cfg(windows)]
    fn the_data_directory_does_not_follow_the_environment() {
        let before = data_dir().expect("the data directory");
        let kept = std::env::var_os("ProgramData");
        let elsewhere = std::env::temp_dir().join("not-program-data");
        // SAFETY: on Windows the variables are set and read through the
        // process's environment block under the standard library's lock, and
        // nothing else in this test binary reads this one; it is put back
        // below.
        unsafe { std::env::set_var("ProgramData", &elsewhere) };
        let after = data_dir();
        match kept {
            // SAFETY: as above.
            Some(value) => unsafe { std::env::set_var("ProgramData", value) },
            // SAFETY: as above.
            None => unsafe { std::env::remove_var("ProgramData") },
        }

        assert_eq!(after.expect("the data directory"), before);
        assert!(!before.starts_with(&elsewhere), "{}", before.display());
    }

    #[test]
    #[cfg(windows)]
    fn the_identity_is_stable_between_calls() {
        let a = boot_identity();
        let b = boot_identity();
        assert_eq!(a.counter, b.counter);
        assert!(
            a.reckoned.abs_diff(b.reckoned) <= 1,
            "boot id drifted: {} vs {}",
            a.reckoned,
            b.reckoned
        );
        assert!(
            a.reckoned > 1_600_000_000,
            "boot id looks implausible: {}",
            a.reckoned
        );
        assert!(a.same_boot(b));
    }

    /// The boot's start is the reckoned identity, kept whole: in the past,
    /// and the same second give or take the rounding (ADR-0239).
    #[test]
    #[cfg(windows)]
    fn the_boot_began_where_the_identity_says() {
        let started = boot_started().expect("a start");
        let since = started
            .duration_since(std::time::UNIX_EPOCH)
            .expect("after 1970")
            .as_secs();
        assert!(started <= std::time::SystemTime::now());
        assert!(since.abs_diff(boot_identity().reckoned) <= 1, "{since}");
    }

    /// The measurement ADR-0058 demanded, as far as one run can check it.
    ///
    /// It cannot restart the machine, so what it can show is that the value is
    /// there and plausible. That it rises per start and survives hibernation
    /// was measured by hand on 2026-09-29 and is recorded in
    /// `docs/02-architecture/security-model.md`, section 2.2, "State of
    /// implementation: sleep and waking"; this is what keeps a later build
    /// from losing the value without anybody noticing.
    #[test]
    #[cfg(windows)]
    fn the_system_says_which_boot_this_is() {
        let counter = boot_counter();
        assert!(
            counter.is_some(),
            "the boot counter should be readable on Windows - ADR-0058 rests on it"
        );
        assert!(
            counter.is_some_and(|value| value > 0),
            "a counter of nought would mean a machine that has never started"
        );
    }
}
