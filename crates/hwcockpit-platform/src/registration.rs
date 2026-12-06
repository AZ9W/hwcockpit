// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Registering a service with the service control manager (ADR-0029).
//!
//! What `hwcockpitd --install` and `--uninstall` need from Windows: create the
//! service or bring an existing one up to date, give it the settings the
//! safety model asks for, and remove it again. Starting and stopping are
//! [`crate::scm`]'s.
//!
//! # The settings
//!
//! - **Own process, LocalSystem, started automatically** (ADR-0005).
//! - **Service SID `UNRESTRICTED`**, so `NT SERVICE\<name>` can be named in
//!   access control lists (ADR-0005).
//! - **The privileges it needs, and no others** (ADR-0005): the service
//!   control manager takes every other one out of the process token when the
//!   service starts. `SeChangeNotifyPrivilege` it never takes out.
//! - **Recovery actions** (`security-model.md`, 2.2): a restart after one
//!   second on the first and the second failure, and from the third on the
//!   last-resort command - `--restore-only` - which hands everything back and
//!   regulates nothing. The count starts again after a day without failures.
//!   They apply to a service that stops with an error code as well, not only
//!   to one that crashes - `fFailureActionsOnNonCrashFailures` below. Two
//!   different things: code 3, a
//!   loop stuck in a hardware call, ends the process without a stop being
//!   reported, which Windows counts as a crash; a stop on an error is the
//!   service reporting `SERVICE_STOPPED` with an exit code other than nought
//!   (`service::run`), and only that is what the flag is for.
//!
//! # Refused is an answer
//!
//! As in [`crate::scm`]: without administrator rights the answer is
//! [`Registered::Denied`] or [`Unregistered::Denied`], not an error.

use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::PlatformError;

/// How a service is to be registered.
#[derive(Debug, Clone, Copy)]
pub struct Registration<'a> {
    /// The name it is known by, e.g. `HardwareCockpit`.
    pub name: &'a str,
    /// The name the service manager shows.
    pub display_name: &'a str,
    /// The line of text under it.
    pub description: &'a str,
    /// The program the service runs, without arguments.
    pub program: &'a Path,
    /// The argument the last-resort command passes to the same program.
    pub last_resort: &'a str,
    /// The privileges the process token keeps, by name, e.g.
    /// `SeChangeNotifyPrivilege`.
    pub privileges: &'a [&'a str],
}

/// What registering came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Registered {
    /// The service was created.
    Created,
    /// It existed and now has these settings.
    Updated,
    /// This account may not do it; it takes an administrator.
    Denied,
}

/// What removing came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unregistered {
    /// The service is removed - at once, or as soon as the last handle to
    /// it is closed.
    Removed,
    /// There was none of that name.
    NotInstalled,
    /// This account may not do it; it takes an administrator.
    Denied,
}

/// What the service control manager does on a failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    /// Start the service again after the delay.
    Restart(Duration),
    /// Run the last-resort command.
    RunCommand,
}

/// The actions for the first, second and every later failure.
const ACTIONS: [Action; 3] = [
    Action::Restart(Duration::from_secs(1)),
    Action::Restart(Duration::from_secs(1)),
    Action::RunCommand,
];

/// A day without failures and the count starts again.
const RESET_AFTER: Duration = Duration::from_hours(24);

/// A command line: the program in quotes, then the arguments.
///
/// Quoted always, not only when there is a space: an unquoted path with a
/// space in it is the classic way for a service to start the wrong program
/// (`C:\Program.exe` for `C:\Program Files\...`).
fn command_line(program: &Path, arguments: &[&str]) -> String {
    let mut line = format!("\"{}\"", program.display());
    for argument in arguments {
        line.push(' ');
        line.push_str(argument);
    }
    line
}

/// A list of strings the way Windows takes it: each one ended by a null,
/// and the list by one more.
fn multi_string(items: &[&str]) -> Vec<u16> {
    let mut text: Vec<u16> = Vec::new();
    for item in items {
        text.extend(item.encode_utf16());
        text.push(0);
    }
    // An empty list is a single empty string: two nulls, as for any other.
    if items.is_empty() {
        text.push(0);
    }
    text.push(0);
    text
}

/// `%ProgramFiles%`, as Windows keeps it - not as the environment says.
///
/// The environment is the caller's to change, and an elevated process
/// inherits the variables of the account that started it. Taken from there,
/// a program meant for a folder only administrators write to could be put
/// where the account itself writes, and then run as SYSTEM.
///
/// # Errors
///
/// [`PlatformError::Call`] when Windows does not name the folder, or names it
/// in a string that is not valid UTF-16.
#[cfg(windows)]
pub fn program_files() -> Result<PathBuf, PlatformError> {
    crate::known_folder(&windows::Win32::UI::Shell::FOLDERID_ProgramFiles)
}

/// `%ProgramFiles%` - not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn program_files() -> Result<PathBuf, PlatformError> {
    Ok(PathBuf::from("Program Files"))
}

/// Creates the service, or brings an existing one up to date.
///
/// # Errors
///
/// [`PlatformError::Call`] when the service control manager cannot be opened,
/// the service can be neither created nor opened and changed, or one of the
/// settings `CreateService` has no place for - description, failure actions,
/// service SID, required privileges - cannot be set. A refused right is
/// [`Registered::Denied`], not an error.
#[cfg(windows)]
pub fn register(registration: &Registration<'_>) -> Result<Registered, PlatformError> {
    use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SERVICE_EXISTS};
    use windows::Win32::System::Services::{
        ChangeServiceConfigW, CreateServiceW, OpenSCManagerW, OpenServiceW, SC_MANAGER_CONNECT,
        SC_MANAGER_CREATE_SERVICE, SERVICE_ALL_ACCESS, SERVICE_AUTO_START, SERVICE_ERROR_NORMAL,
        SERVICE_WIN32_OWN_PROCESS,
    };
    use windows::core::PCWSTR;

    let denied = |error: &windows::core::Error| error.code() == ERROR_ACCESS_DENIED.to_hresult();

    // SAFETY: no machine and no database name mean this machine's active
    // database; the result is checked before it is used.
    let manager = match unsafe {
        OpenSCManagerW(
            PCWSTR::null(),
            PCWSTR::null(),
            SC_MANAGER_CONNECT | SC_MANAGER_CREATE_SERVICE,
        )
    } {
        Ok(manager) => Handle(manager),
        Err(error) if denied(&error) => return Ok(Registered::Denied),
        Err(error) => return Err(failed("OpenSCManager", error)),
    };

    let name = wide(registration.name);
    let display_name = wide(registration.display_name);
    let binary = wide(&command_line(registration.program, &[]));

    // No account and no password mean LocalSystem.
    // SAFETY: the manager handle is open, and every string is a
    // null-terminated wide string that outlives the call.
    let created = unsafe {
        CreateServiceW(
            manager.0,
            PCWSTR(name.as_ptr()),
            PCWSTR(display_name.as_ptr()),
            SERVICE_ALL_ACCESS,
            SERVICE_WIN32_OWN_PROCESS,
            SERVICE_AUTO_START,
            SERVICE_ERROR_NORMAL,
            PCWSTR(binary.as_ptr()),
            PCWSTR::null(),
            None,
            PCWSTR::null(),
            PCWSTR::null(),
            PCWSTR::null(),
        )
    };
    let (service, outcome) = match created {
        Ok(service) => (Handle(service), Registered::Created),
        Err(error) if denied(&error) => return Ok(Registered::Denied),
        Err(error) if error.code() == ERROR_SERVICE_EXISTS.to_hresult() => {
            // SAFETY: as above; the name outlives the call.
            let opened =
                unsafe { OpenServiceW(manager.0, PCWSTR(name.as_ptr()), SERVICE_ALL_ACCESS) };
            let service = match opened {
                Ok(service) => Handle(service),
                Err(error) if denied(&error) => return Ok(Registered::Denied),
                Err(error) => return Err(failed("OpenService", error)),
            };
            // The same settings as a new one gets, in place of whatever the
            // service had: an update is a registration, not a patch.
            // SAFETY: the handle is open with every right, and the strings
            // are null-terminated and outlive the call. The account is left
            // as it is: LocalSystem, set when the service was created.
            unsafe {
                ChangeServiceConfigW(
                    service.0,
                    SERVICE_WIN32_OWN_PROCESS,
                    SERVICE_AUTO_START,
                    SERVICE_ERROR_NORMAL,
                    PCWSTR(binary.as_ptr()),
                    PCWSTR::null(),
                    None,
                    PCWSTR::null(),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    PCWSTR(display_name.as_ptr()),
                )
            }
            .map_err(|error| failed("ChangeServiceConfig", error))?;
            (service, Registered::Updated)
        }
        Err(error) => return Err(failed("CreateService", error)),
    };

    configure(&service, registration)?;
    Ok(outcome)
}

/// Registering - not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn register(registration: &Registration<'_>) -> Result<Registered, PlatformError> {
    let _ = (
        registration,
        ACTIONS,
        RESET_AFTER,
        command_line,
        multi_string,
    );
    Ok(Registered::Denied)
}

/// The settings `CreateService` has no place for.
#[cfg(windows)]
fn configure(service: &Handle, registration: &Registration<'_>) -> Result<(), PlatformError> {
    use windows::Win32::System::Services::{
        ChangeServiceConfig2W, SC_ACTION, SC_ACTION_RESTART, SC_ACTION_RUN_COMMAND,
        SERVICE_CONFIG_DESCRIPTION, SERVICE_CONFIG_FAILURE_ACTIONS,
        SERVICE_CONFIG_FAILURE_ACTIONS_FLAG, SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO,
        SERVICE_CONFIG_SERVICE_SID_INFO, SERVICE_DESCRIPTIONW, SERVICE_FAILURE_ACTIONS_FLAG,
        SERVICE_FAILURE_ACTIONSW, SERVICE_REQUIRED_PRIVILEGES_INFOW, SERVICE_SID_INFO,
        SERVICE_SID_TYPE_UNRESTRICTED,
    };
    use windows::core::PWSTR;

    let millis = |duration: Duration| u32::try_from(duration.as_millis()).unwrap_or(u32::MAX);

    let mut description = wide(registration.description);
    let text = SERVICE_DESCRIPTIONW {
        lpDescription: PWSTR(description.as_mut_ptr()),
    };
    // SAFETY: the handle is open with every right; the structure and the
    // string it points to live until the call returns.
    unsafe {
        ChangeServiceConfig2W(
            service.0,
            SERVICE_CONFIG_DESCRIPTION,
            Some((&raw const text).cast()),
        )
    }
    .map_err(|error| failed("ChangeServiceConfig2 (description)", error))?;

    let mut actions: Vec<SC_ACTION> = ACTIONS
        .iter()
        .map(|action| match action {
            Action::Restart(after) => SC_ACTION {
                Type: SC_ACTION_RESTART,
                Delay: millis(*after),
            },
            Action::RunCommand => SC_ACTION {
                Type: SC_ACTION_RUN_COMMAND,
                Delay: 0,
            },
        })
        .collect();
    let mut command = wide(&command_line(
        registration.program,
        &[registration.last_resort],
    ));
    let failures = SERVICE_FAILURE_ACTIONSW {
        dwResetPeriod: u32::try_from(RESET_AFTER.as_secs()).unwrap_or(u32::MAX),
        lpRebootMsg: PWSTR::null(),
        lpCommand: PWSTR(command.as_mut_ptr()),
        cActions: u32::try_from(actions.len()).unwrap_or(0),
        lpsaActions: actions.as_mut_ptr(),
    };
    // SAFETY: as above; the actions and the command live until the call
    // returns. Setting a restart action needs the right to start the
    // service, which the handle has.
    unsafe {
        ChangeServiceConfig2W(
            service.0,
            SERVICE_CONFIG_FAILURE_ACTIONS,
            Some((&raw const failures).cast()),
        )
    }
    .map_err(|error| failed("ChangeServiceConfig2 (failure actions)", error))?;

    let on_errors = SERVICE_FAILURE_ACTIONS_FLAG {
        fFailureActionsOnNonCrashFailures: true.into(),
    };
    // SAFETY: as above.
    unsafe {
        ChangeServiceConfig2W(
            service.0,
            SERVICE_CONFIG_FAILURE_ACTIONS_FLAG,
            Some((&raw const on_errors).cast()),
        )
    }
    .map_err(|error| failed("ChangeServiceConfig2 (failure actions flag)", error))?;

    let sid = SERVICE_SID_INFO {
        dwServiceSidType: SERVICE_SID_TYPE_UNRESTRICTED,
    };
    // SAFETY: as above.
    unsafe {
        ChangeServiceConfig2W(
            service.0,
            SERVICE_CONFIG_SERVICE_SID_INFO,
            Some((&raw const sid).cast()),
        )
    }
    .map_err(|error| failed("ChangeServiceConfig2 (service SID)", error))?;

    let mut names = multi_string(registration.privileges);
    let required = SERVICE_REQUIRED_PRIVILEGES_INFOW {
        pmszRequiredPrivileges: PWSTR(names.as_mut_ptr()),
    };
    // SAFETY: as above; the list lives until the call returns. It takes
    // effect when the service next starts.
    unsafe {
        ChangeServiceConfig2W(
            service.0,
            SERVICE_CONFIG_REQUIRED_PRIVILEGES_INFO,
            Some((&raw const required).cast()),
        )
    }
    .map_err(|error| failed("ChangeServiceConfig2 (required privileges)", error))?;

    Ok(())
}

/// Removes the service `name`.
///
/// Stopping it first is the caller's business, and so is handing the
/// hardware back: this only takes the registration away.
///
/// # Errors
///
/// [`PlatformError::Call`] when the service control manager cannot be opened,
/// the service cannot be opened for a reason other than its absence or a
/// refused right, or `DeleteService` fails. Both of those are answers -
/// [`Unregistered::NotInstalled`] and [`Unregistered::Denied`] -, not errors.
#[cfg(windows)]
pub fn unregister(name: &str) -> Result<Unregistered, PlatformError> {
    use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SERVICE_DOES_NOT_EXIST};
    use windows::Win32::Storage::FileSystem::DELETE;
    use windows::Win32::System::Services::{
        DeleteService, OpenSCManagerW, OpenServiceW, SC_MANAGER_CONNECT,
    };
    use windows::core::PCWSTR;

    // SAFETY: as in `register`.
    let manager = Handle(
        unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT) }
            .map_err(|error| failed("OpenSCManager", error))?,
    );
    let service_name = wide(name);
    // SAFETY: the manager handle is open and the name is a null-terminated
    // wide string that outlives the call.
    let service = match unsafe { OpenServiceW(manager.0, PCWSTR(service_name.as_ptr()), DELETE.0) }
    {
        Ok(service) => Handle(service),
        Err(error) if error.code() == ERROR_SERVICE_DOES_NOT_EXIST.to_hresult() => {
            return Ok(Unregistered::NotInstalled);
        }
        Err(error) if error.code() == ERROR_ACCESS_DENIED.to_hresult() => {
            return Ok(Unregistered::Denied);
        }
        Err(error) => return Err(failed("OpenService", error)),
    };
    // SAFETY: the handle is open with the right to delete.
    unsafe { DeleteService(service.0) }.map_err(|error| failed("DeleteService", error))?;
    Ok(Unregistered::Removed)
}

/// Removing - not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn unregister(name: &str) -> Result<Unregistered, PlatformError> {
    let _ = name;
    Ok(Unregistered::NotInstalled)
}

/// A failed call, for the error type.
#[cfg(windows)]
fn failed(call: &'static str, error: windows::core::Error) -> PlatformError {
    PlatformError::Call {
        call,
        source: std::io::Error::from(error),
    }
}

/// The name the service is registered under.
///
/// Here rather than in the service, because the clients need it too: a client
/// asks the service control manager for this name to learn which process ought
/// to be answering on the pipe. Three copies of it would be three places
/// for a typo, and a typo here does not fail loudly - it makes the server
/// unverifiable, which a shipped build answers by refusing to talk at all.
pub const SERVICE_NAME: &str = "HardwareCockpit";

/// Which process the registered service is running in, if it is running.
///
/// `None` where the service is not installed or is not running - both of which
/// mean the same thing to a client: there is nothing to compare a pipe's server
/// against. Every other failure is an error, because a client that
/// cannot ask must not conclude that all is well.
///
/// # Errors
///
/// [`PlatformError::Call`] when the service control manager cannot be opened,
/// the service is installed and cannot be opened, or its status cannot be
/// asked.
#[cfg(windows)]
pub fn process_id(name: &str) -> Result<Option<u32>, PlatformError> {
    use windows::Win32::Foundation::ERROR_SERVICE_DOES_NOT_EXIST;
    use windows::Win32::System::Services::{
        OpenSCManagerW, OpenServiceW, QueryServiceStatusEx, SC_MANAGER_CONNECT,
        SC_STATUS_PROCESS_INFO, SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_STATUS_PROCESS,
    };
    use windows::core::PCWSTR;

    // SAFETY: no machine and no database name mean this machine's active
    // database; the result is checked before it is used.
    let manager = Handle(
        unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT) }
            .map_err(|error| failed("OpenSCManager", error))?,
    );

    let service_name = wide(name);
    // SAFETY: the manager handle is open and the name is a null-terminated wide
    // string that outlives the call.
    let service = match unsafe {
        OpenServiceW(
            manager.0,
            PCWSTR(service_name.as_ptr()),
            SERVICE_QUERY_STATUS,
        )
    } {
        Ok(service) => Handle(service),
        Err(error) if error.code() == ERROR_SERVICE_DOES_NOT_EXIST.to_hresult() => return Ok(None),
        Err(error) => return Err(failed("OpenService", error)),
    };

    let mut status = SERVICE_STATUS_PROCESS::default();
    let mut needed = 0u32;
    // SAFETY: the bytes of exactly one `SERVICE_STATUS_PROCESS`, which lives
    // to the end of this function; `status` is not touched while the view is
    // in use.
    let buffer = unsafe {
        std::slice::from_raw_parts_mut(
            (&raw mut status).cast::<u8>(),
            size_of::<SERVICE_STATUS_PROCESS>(),
        )
    };
    // SAFETY: the buffer is what `SC_STATUS_PROCESS_INFO` writes, and the byte
    // view of it is only handed to Windows.
    unsafe {
        QueryServiceStatusEx(
            service.0,
            SC_STATUS_PROCESS_INFO,
            Some(buffer),
            &raw mut needed,
        )
    }
    .map_err(|error| failed("QueryServiceStatusEx", error))?;

    // A stopped service reports process nought, and so does a service whose
    // process Windows is no longer sure about.
    Ok(
        (status.dwCurrentState == SERVICE_RUNNING && status.dwProcessId != 0)
            .then_some(status.dwProcessId),
    )
}

/// Nothing to ask on a system without a service control manager.
#[cfg(not(windows))]
pub fn process_id(_name: &str) -> Result<Option<u32>, PlatformError> {
    Ok(None)
}

/// A handle from the service control manager, closed when dropped.
#[cfg(windows)]
struct Handle(windows::Win32::System::Services::SC_HANDLE);

#[cfg(windows)]
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle came from OpenSCManager, OpenService or
        // CreateService and is closed once, here.
        let _ = unsafe { windows::Win32::System::Services::CloseServiceHandle(self.0) };
    }
}

/// A null-terminated wide string.
#[cfg(windows)]
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_is_always_quoted() {
        // The unquoted path with a space is how a service ends up starting
        // C:\Program.exe.
        let program = Path::new(r"C:\Program Files\HardwareCockpit\hwcockpit-service.exe");
        assert_eq!(
            command_line(program, &[]),
            r#""C:\Program Files\HardwareCockpit\hwcockpit-service.exe""#
        );
        assert_eq!(
            command_line(program, &["--restore-only"]),
            r#""C:\Program Files\HardwareCockpit\hwcockpit-service.exe" --restore-only"#
        );
    }

    #[test]
    fn a_list_of_privileges_ends_with_an_extra_null() {
        let text = |items: &[&str]| String::from_utf16_lossy(&multi_string(items));
        assert_eq!(
            text(&["SeChangeNotifyPrivilege", "SeImpersonatePrivilege"]),
            "SeChangeNotifyPrivilege\0SeImpersonatePrivilege\0\0"
        );
        assert_eq!(text(&[]), "\0\0");
    }

    #[test]
    fn two_restarts_then_the_last_resort() {
        // `security-model.md`, 2.2: restart after a second; after repeated
        // failures only hand back, and regulate nothing.
        assert_eq!(
            ACTIONS,
            [
                Action::Restart(Duration::from_secs(1)),
                Action::Restart(Duration::from_secs(1)),
                Action::RunCommand,
            ]
        );
        assert_eq!(RESET_AFTER.as_secs(), 86_400, "a day");
    }

    #[test]
    #[cfg(windows)]
    fn program_files_is_a_folder_that_exists() {
        let folder = program_files().expect("the known folder");
        assert!(folder.is_absolute(), "{}", folder.display());
        assert!(folder.is_dir(), "{}", folder.display());
    }

    #[test]
    #[cfg(windows)]
    fn removing_a_service_that_does_not_exist_says_so() {
        // Harmless whoever runs it: there is nothing of that name to remove.
        let name = format!("hwcockpit-test-missing-{}", std::process::id());
        let outcome = unregister(&name).expect("unregister");
        assert!(
            matches!(outcome, Unregistered::NotInstalled | Unregistered::Denied),
            "{outcome:?}"
        );
    }

    #[test]
    #[cfg(windows)]
    fn registering_without_the_rights_is_refused() {
        // Only where the test runs without elevation: elevated, it would
        // create a service, which a test has no business doing.
        if crate::is_elevated().unwrap_or(true) {
            return;
        }
        let name = format!("hwcockpit-test-denied-{}", std::process::id());
        let outcome = register(&Registration {
            name: &name,
            display_name: &name,
            description: "test",
            program: Path::new(r"C:\Windows\System32\cmd.exe"),
            last_resort: "--restore-only",
            privileges: &["SeChangeNotifyPrivilege"],
        })
        .expect("register");
        assert_eq!(outcome, Registered::Denied);
    }
}
