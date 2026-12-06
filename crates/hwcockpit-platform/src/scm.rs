// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Starting and stopping a service from outside (F-043, ADR-0027).
//!
//! What `hwcockpit service stop` and `start` ask for. The request goes to the
//! service control manager, not to the service: stopping is Windows' business,
//! and the service hands every control back on its way out (see
//! [`crate::service`]). The protocol has no method for it, deliberately
//! (`docs/02-architecture/ipc.md`, section 4).
//!
//! # Refused is an answer, not an error
//!
//! The default security of a service lets every user ask how it is, and only
//! administrators start or stop it. Without the rights this answers
//! [`Controlled::Denied`], and the caller says in words what is missing
//! (ADR-0027) - it does not elevate itself, because a command line that
//! opens a UAC prompt unasked stops a script in its tracks.

use std::time::Duration;

use crate::PlatformError;

/// What asking came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Controlled {
    /// The service is now where it was asked to be.
    Done,
    /// It was there already.
    Already,
    /// There is no service of that name.
    NotInstalled,
    /// This account may not do it; it takes an administrator.
    Denied,
    /// The service is disabled and cannot be started.
    Disabled,
    /// It started and ended again, with this exit code: the service's own
    /// where it reported one (`ERROR_SERVICE_SPECIFIC_ERROR`), the
    /// Win32 exit code otherwise ([`ended_with`]).
    Ended(u32),
    /// Asked, but it had not got there when the wait was over.
    StillPending,
}

/// Where a service is asked to go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Stopped,
    Running,
}

/// The states a service reports, as far as this module cares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Stopped,
    Running,
    /// On its way somewhere - starting, stopping, pausing or continuing.
    Moving,
}

/// What to do next, given where the service is and where it should be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// Nothing: it is there.
    Arrived,
    /// Wait and look again.
    Wait,
    /// Send the request.
    Ask,
    /// It went the wrong way and will not come back by waiting.
    Failed,
}

/// The step for `state`, the first time and after the request was sent.
///
/// Separate from the calls so the rules can be tested without a service.
fn step(target: Target, state: State, asked: bool) -> Step {
    match (target, state) {
        (Target::Stopped, State::Stopped) | (Target::Running, State::Running) => Step::Arrived,
        (_, State::Moving) => Step::Wait,
        // Asked to start and back at stopped: it gave up.
        (Target::Running, State::Stopped) if asked => Step::Failed,
        _ if asked => Step::Wait,
        _ => Step::Ask,
    }
}

/// The code a service that stopped ended with, from the two of its status:
/// its own (`specific`) where the Win32 one says it reported one -
/// `ERROR_SERVICE_SPECIFIC_ERROR`, 1066, which is how `service::run` reports
/// every stop on an error -, the Win32 one otherwise. Without this
/// every such stop read as 1066, and a client could tell none from another.
pub fn ended_with(win32: u32, specific: u32) -> u32 {
    /// `ERROR_SERVICE_SPECIFIC_ERROR`, spelled here so that the rule stays
    /// a function a test can call on any system.
    const SERVICE_SPECIFIC: u32 = 1066;
    if win32 == SERVICE_SPECIFIC {
        specific
    } else {
        win32
    }
}

/// How often the state is looked at while waiting.
const POLL: Duration = Duration::from_millis(250);

/// Stops the service `name` and waits up to `within` for it to have stopped.
///
/// # Errors
///
/// [`PlatformError::Call`] when the service control manager cannot be opened,
/// the service cannot be opened or its state read, or the stop request fails
/// for a reason that has an answer of its own. A missing service, a refused
/// right and a wait that ran out are [`Controlled`] answers, not errors.
pub fn stop(name: &str, within: Duration) -> Result<Controlled, PlatformError> {
    control(name, Target::Stopped, within)
}

/// Starts the service `name` and waits up to `within` for it to be running.
///
/// # Errors
///
/// As [`stop`], with the start request in its place; a disabled service is
/// [`Controlled::Disabled`], and one that started and ended again
/// [`Controlled::Ended`].
pub fn start(name: &str, within: Duration) -> Result<Controlled, PlatformError> {
    control(name, Target::Running, within)
}

#[cfg(windows)]
fn control(name: &str, target: Target, within: Duration) -> Result<Controlled, PlatformError> {
    use windows::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_SERVICE_ALREADY_RUNNING, ERROR_SERVICE_DISABLED,
        ERROR_SERVICE_DOES_NOT_EXIST, ERROR_SERVICE_NOT_ACTIVE,
    };
    use windows::Win32::System::Services::{
        ControlService, OpenSCManagerW, OpenServiceW, SC_MANAGER_CONNECT, SERVICE_CONTROL_STOP,
        SERVICE_QUERY_STATUS, SERVICE_START, SERVICE_STATUS, SERVICE_STOP, StartServiceW,
    };
    use windows::core::PCWSTR;

    let failed = |call: &'static str, error: windows::core::Error| PlatformError::Call {
        call,
        source: std::io::Error::from(error),
    };

    // Connecting is allowed for everybody; what may be done with the service
    // is decided when it is opened.
    // SAFETY: no machine and no database name mean this machine's active
    // database; the result is checked before it is used.
    let manager = Handle(
        unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT) }
            .map_err(|error| failed("OpenSCManager", error))?,
    );

    let wanted = match target {
        Target::Stopped => SERVICE_STOP,
        Target::Running => SERVICE_START,
    };
    let service_name = wide(name);
    // SAFETY: the manager handle is open and the name is a null-terminated
    // wide string that outlives the call.
    let opened = unsafe {
        OpenServiceW(
            manager.0,
            PCWSTR(service_name.as_ptr()),
            wanted | SERVICE_QUERY_STATUS,
        )
    };
    let service = match opened {
        Ok(service) => Handle(service),
        Err(error) if error.code() == ERROR_SERVICE_DOES_NOT_EXIST.to_hresult() => {
            return Ok(Controlled::NotInstalled);
        }
        Err(error) if error.code() == ERROR_ACCESS_DENIED.to_hresult() => {
            return Ok(Controlled::Denied);
        }
        Err(error) => return Err(failed("OpenService", error)),
    };

    let deadline = std::time::Instant::now() + within;
    let mut asked = false;
    loop {
        let mut status = SERVICE_STATUS::default();
        // SAFETY: the service handle is open with the right to query, and
        // `status` is a valid place for the answer.
        unsafe { windows::Win32::System::Services::QueryServiceStatus(service.0, &raw mut status) }
            .map_err(|error| failed("QueryServiceStatus", error))?;

        match step(target, state(&status), asked) {
            Step::Arrived if asked => return Ok(Controlled::Done),
            Step::Arrived => return Ok(Controlled::Already),
            Step::Failed => {
                return Ok(Controlled::Ended(ended_with(
                    status.dwWin32ExitCode,
                    status.dwServiceSpecificExitCode,
                )));
            }
            Step::Wait => {}
            Step::Ask => {
                asked = true;
                let sent = match target {
                    Target::Stopped => {
                        let mut after = SERVICE_STATUS::default();
                        // SAFETY: the handle is open with the right to stop,
                        // and `after` is a valid place for the answer.
                        unsafe { ControlService(service.0, SERVICE_CONTROL_STOP, &raw mut after) }
                    }
                    // SAFETY: the handle is open with the right to start;
                    // no arguments are passed.
                    Target::Running => unsafe { StartServiceW(service.0, None) },
                };
                match sent {
                    Ok(()) => {}
                    // Got there on its own between the look and the request.
                    Err(error)
                        if error.code() == ERROR_SERVICE_NOT_ACTIVE.to_hresult()
                            || error.code() == ERROR_SERVICE_ALREADY_RUNNING.to_hresult() => {}
                    Err(error) if error.code() == ERROR_SERVICE_DISABLED.to_hresult() => {
                        return Ok(Controlled::Disabled);
                    }
                    Err(error) if error.code() == ERROR_ACCESS_DENIED.to_hresult() => {
                        return Ok(Controlled::Denied);
                    }
                    Err(error) => {
                        return Err(failed(
                            match target {
                                Target::Stopped => "ControlService",
                                Target::Running => "StartService",
                            },
                            error,
                        ));
                    }
                }
                continue;
            }
        }

        if std::time::Instant::now() >= deadline {
            return Ok(Controlled::StillPending);
        }
        std::thread::sleep(POLL);
    }
}

/// Starting and stopping services - not available outside Windows (ADR-0002).
#[cfg(not(windows))]
fn control(name: &str, target: Target, within: Duration) -> Result<Controlled, PlatformError> {
    let _ = (name, target, within, POLL, step);
    Ok(Controlled::NotInstalled)
}
/// How a service is set to start (ADR-0129).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartType {
    /// With Windows.
    Automatic,
    /// When somebody starts it.
    Manual,
    /// Not at all, until the setting is changed.
    Disabled,
    /// A way only drivers start; no service of this project is set so.
    Other,
}

/// Whether a service runs, as Windows reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Running {
    /// It runs.
    Running,
    /// It does not.
    Stopped,
    /// On its way from one to the other.
    Moving,
}

/// What Windows says about an installed service (ADR-0129).
///
/// Everything here is answered to every user: the default security of a
/// service lets anybody ask how it is and how it is configured, and only
/// administrators change either.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    /// Whether it runs.
    pub running: Running,
    /// How it is set to start.
    pub start_type: StartType,
    /// The account it runs as, as the service manager names it.
    pub account: String,
    /// The command line it is started with, as registered - the program's
    /// path, quoted where it has blanks, and its arguments.
    pub program: String,
    /// The process, while there is one.
    pub process: Option<u32>,
}

/// The start type out of the number Windows keeps.
///
/// Separate from the call so the mapping can be tested without a service.
/// 2, 3 and 4 are `SERVICE_AUTO_START`, `SERVICE_DEMAND_START` and
/// `SERVICE_DISABLED` (`winsvc.h`); 0 and 1 are for drivers.
fn start_type_of(raw: u32) -> StartType {
    match raw {
        2 => StartType::Automatic,
        3 => StartType::Manual,
        4 => StartType::Disabled,
        _ => StartType::Other,
    }
}

/// Whether it runs, out of the state Windows reports.
///
/// 1 is `SERVICE_STOPPED`, 4 `SERVICE_RUNNING`, 7 `SERVICE_PAUSED`; the rest
/// are the pending states. Paused counts as running for the reason [`state`]
/// gives: it has a process, and it is not stopped.
fn running_of(raw: u32) -> Running {
    match raw {
        1 => Running::Stopped,
        4 | 7 => Running::Running,
        _ => Running::Moving,
    }
}

/// What Windows says about the service `name`, or `None` where there is no
/// service of that name.
///
/// Asks for nothing but the right to read, so it works for every user and
/// never raises a prompt.
///
/// # Errors
///
/// [`PlatformError::Call`] when the service control manager cannot be opened,
/// the service is there and cannot be opened, or its configuration or its
/// status cannot be read.
#[cfg(windows)]
pub fn facts(name: &str) -> Result<Option<Facts>, PlatformError> {
    use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SERVICE_DOES_NOT_EXIST};
    use windows::Win32::System::Services::{
        OpenSCManagerW, OpenServiceW, QUERY_SERVICE_CONFIGW, QueryServiceConfigW,
        QueryServiceStatusEx, SC_MANAGER_CONNECT, SC_STATUS_PROCESS_INFO, SERVICE_QUERY_CONFIG,
        SERVICE_QUERY_STATUS, SERVICE_STATUS_PROCESS,
    };
    use windows::core::PCWSTR;

    let failed = |call: &'static str, error: windows::core::Error| PlatformError::Call {
        call,
        source: std::io::Error::from(error),
    };

    // SAFETY: no machine and no database name mean this machine's active
    // database; the result is checked before it is used.
    let manager = Handle(
        unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT) }
            .map_err(|error| failed("OpenSCManager", error))?,
    );
    let service_name = wide(name);
    // SAFETY: the manager handle is open and the name is a null-terminated
    // wide string that outlives the call.
    let opened = unsafe {
        OpenServiceW(
            manager.0,
            PCWSTR(service_name.as_ptr()),
            SERVICE_QUERY_CONFIG | SERVICE_QUERY_STATUS,
        )
    };
    let service = match opened {
        Ok(service) => Handle(service),
        Err(error) if error.code() == ERROR_SERVICE_DOES_NOT_EXIST.to_hresult() => {
            return Ok(None);
        }
        Err(error) => return Err(failed("OpenService", error)),
    };

    // The configuration is a structure followed by the strings it points
    // into, of a length only Windows knows: asked once for the length, then
    // for the content.
    let mut needed = 0_u32;
    // SAFETY: the handle is open with the right to query the configuration;
    // no buffer and a length of zero ask for the length alone, and `needed`
    // is a valid place for it.
    match unsafe { QueryServiceConfigW(service.0, None, 0, &raw mut needed) } {
        Err(error) if error.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult() => {}
        Err(error) => return Err(failed("QueryServiceConfig (length)", error)),
        // A configuration of no length is no configuration.
        Ok(()) => {
            return Err(PlatformError::Call {
                call: "QueryServiceConfig (length)",
                source: std::io::Error::other("answered without a length"),
            });
        }
    }
    // In eights, so the structure at the front - which holds pointers - is
    // aligned as it has to be.
    let words = usize::try_from(needed).unwrap_or(usize::MAX).div_ceil(8);
    let mut buffer = vec![0_u64; words];
    let config = buffer.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>();
    // SAFETY: `config` points at `needed` writable bytes or more, aligned
    // for the structure, and stays alive until after the strings are read.
    unsafe { QueryServiceConfigW(service.0, Some(config), needed, &raw mut needed) }
        .map_err(|error| failed("QueryServiceConfig", error))?;
    // SAFETY: the call above succeeded, so the structure is filled in; it
    // lies in `buffer`, which is alive and aligned for it, and nothing else
    // reads or writes the buffer while this reference is used.
    let config = unsafe { &*config };
    let start_type = start_type_of(config.dwStartType.0);
    // SAFETY: filled in by the call above, so the string is null or points
    // at a null-terminated wide string inside `buffer`, which is alive.
    let program = unsafe { text_of(config.lpBinaryPathName) };
    // SAFETY: as for the program's path, one line up.
    let account = unsafe { text_of(config.lpServiceStartName) };

    let mut status = [0_u8; size_of::<SERVICE_STATUS_PROCESS>()];
    // SAFETY: the handle is open with the right to query the status, and
    // `status` is as long as the structure this level fills.
    unsafe {
        QueryServiceStatusEx(
            service.0,
            SC_STATUS_PROCESS_INFO,
            Some(&mut status),
            &raw mut needed,
        )
    }
    .map_err(|error| failed("QueryServiceStatusEx", error))?;
    // SAFETY: the call succeeded, so `status` holds one whole structure of
    // plain numbers; read unaligned because a byte array promises no
    // alignment.
    let status = unsafe {
        status
            .as_ptr()
            .cast::<SERVICE_STATUS_PROCESS>()
            .read_unaligned()
    };

    Ok(Some(Facts {
        running: running_of(status.dwCurrentState.0),
        start_type,
        account,
        program,
        // Windows writes 0 for a service that has no process.
        process: Some(status.dwProcessId).filter(|process| *process != 0),
    }))
}

/// Asking about services - not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn facts(name: &str) -> Result<Option<Facts>, PlatformError> {
    let _ = (name, start_type_of, running_of);
    Ok(None)
}

/// A string out of a structure Windows filled in; empty where it is null.
///
/// # Safety
///
/// `text` is null or points at a null-terminated wide string that is alive.
#[cfg(windows)]
unsafe fn text_of(text: windows::core::PWSTR) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: not null, and the caller promises the rest.
    unsafe { text.to_string() }.unwrap_or_default()
}

/// Sets how the service `name` starts, and leaves everything else about its
/// registration as it is.
///
/// Takes an administrator; without the rights this answers
/// [`Controlled::Denied`], like [`start`] and [`stop`]. A service set to
/// [`StartType::Disabled`] cannot be started until it is set otherwise
/// ([`Controlled::Disabled`] from [`start`]). [`StartType::Other`] is not a
/// way to set a service and is refused as a failed call.
///
/// # Errors
///
/// [`PlatformError::Call`] for [`StartType::Other`], and when the service
/// control manager cannot be opened, the service cannot be opened for a reason
/// other than its absence or a refused right, or `ChangeServiceConfig` fails.
#[cfg(windows)]
pub fn set_start_type(name: &str, start_type: StartType) -> Result<Controlled, PlatformError> {
    use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SERVICE_DOES_NOT_EXIST};
    use windows::Win32::System::Services::{
        ChangeServiceConfigW, ENUM_SERVICE_TYPE, OpenSCManagerW, OpenServiceW, SC_MANAGER_CONNECT,
        SERVICE_AUTO_START, SERVICE_CHANGE_CONFIG, SERVICE_DEMAND_START, SERVICE_DISABLED,
        SERVICE_ERROR, SERVICE_NO_CHANGE,
    };
    use windows::core::PCWSTR;

    let failed = |call: &'static str, error: windows::core::Error| PlatformError::Call {
        call,
        source: std::io::Error::from(error),
    };
    let wanted = match start_type {
        StartType::Automatic => SERVICE_AUTO_START,
        StartType::Manual => SERVICE_DEMAND_START,
        StartType::Disabled => SERVICE_DISABLED,
        StartType::Other => {
            return Err(PlatformError::Call {
                call: "ChangeServiceConfig",
                source: std::io::Error::other("a service cannot be set to a driver's start type"),
            });
        }
    };

    // SAFETY: no machine and no database name mean this machine's active
    // database; the result is checked before it is used.
    let manager = Handle(
        unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT) }
            .map_err(|error| failed("OpenSCManager", error))?,
    );
    let service_name = wide(name);
    // SAFETY: the manager handle is open and the name is a null-terminated
    // wide string that outlives the call.
    let opened = unsafe {
        OpenServiceW(
            manager.0,
            PCWSTR(service_name.as_ptr()),
            SERVICE_CHANGE_CONFIG,
        )
    };
    let service = match opened {
        Ok(service) => Handle(service),
        Err(error) if error.code() == ERROR_SERVICE_DOES_NOT_EXIST.to_hresult() => {
            return Ok(Controlled::NotInstalled);
        }
        Err(error) if error.code() == ERROR_ACCESS_DENIED.to_hresult() => {
            return Ok(Controlled::Denied);
        }
        Err(error) => return Err(failed("OpenService", error)),
    };

    // SAFETY: the handle is open with the right to change the configuration.
    // `SERVICE_NO_CHANGE` and the null strings leave the type, the error
    // control, the program, the account and the name as they are; only the
    // start type is given.
    unsafe {
        ChangeServiceConfigW(
            service.0,
            ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE),
            wanted,
            SERVICE_ERROR(SERVICE_NO_CHANGE),
            PCWSTR::null(),
            PCWSTR::null(),
            None,
            PCWSTR::null(),
            PCWSTR::null(),
            PCWSTR::null(),
            PCWSTR::null(),
        )
    }
    .map_err(|error| failed("ChangeServiceConfig", error))?;
    Ok(Controlled::Done)
}

/// Changing services - not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn set_start_type(name: &str, start_type: StartType) -> Result<Controlled, PlatformError> {
    let _ = (name, start_type);
    Ok(Controlled::NotInstalled)
}

/// The state out of a status report.
#[cfg(windows)]
fn state(status: &windows::Win32::System::Services::SERVICE_STATUS) -> State {
    use windows::Win32::System::Services::{SERVICE_PAUSED, SERVICE_RUNNING, SERVICE_STOPPED};

    match status.dwCurrentState {
        SERVICE_STOPPED => State::Stopped,
        // HardwareCockpit accepts no pause, so a paused service is somebody else's;
        // Windows stops it from there, and it is not stopped for starting.
        SERVICE_RUNNING | SERVICE_PAUSED => State::Running,
        _ => State::Moving,
    }
}

/// A handle from the service control manager, closed when dropped.
#[cfg(windows)]
struct Handle(windows::Win32::System::Services::SC_HANDLE);

#[cfg(windows)]
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle came from OpenSCManager or OpenService and is
        // closed once, here.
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

    /// A stop on an error is said by the service's own code - 13 for another
    /// run that holds the hardware (ADR-0248), 9 for a start that failed -,
    /// not by the 1066 every such stop shares; anything else by its Win32
    /// code.
    #[test]
    fn a_service_s_own_code_is_the_one_it_ended_with() {
        assert_eq!(ended_with(1066, 13), 13);
        assert_eq!(ended_with(1066, 9), 9);
        assert_eq!(ended_with(1067, 0), 1067, "the process ended unasked");
        assert_eq!(ended_with(0, 13), 0);
    }

    #[test]
    fn a_service_already_there_is_left_alone() {
        assert_eq!(step(Target::Stopped, State::Stopped, false), Step::Arrived);
        assert_eq!(step(Target::Running, State::Running, false), Step::Arrived);
    }

    #[test]
    fn a_service_on_its_way_is_waited_for_not_asked_again() {
        // Stopping a service that is already stopping: Windows would refuse
        // the second request, and there is nothing to add to the first.
        assert_eq!(step(Target::Stopped, State::Moving, false), Step::Wait);
        assert_eq!(step(Target::Running, State::Moving, false), Step::Wait);
        assert_eq!(step(Target::Stopped, State::Moving, true), Step::Wait);
    }

    #[test]
    fn a_service_elsewhere_is_asked_once() {
        assert_eq!(step(Target::Stopped, State::Running, false), Step::Ask);
        assert_eq!(step(Target::Running, State::Stopped, false), Step::Ask);
        // Asked already, and the state has not caught up yet.
        assert_eq!(step(Target::Stopped, State::Running, true), Step::Wait);
    }

    #[test]
    fn a_start_that_ends_again_is_a_failure_not_a_wait() {
        // It started, found something wrong, and stopped. Waiting would run
        // into the deadline and say "still pending", which is not true.
        assert_eq!(step(Target::Running, State::Stopped, true), Step::Failed);
    }

    #[test]
    fn the_start_type_is_read_off_windows_number() {
        assert_eq!(start_type_of(2), StartType::Automatic);
        assert_eq!(start_type_of(3), StartType::Manual);
        assert_eq!(start_type_of(4), StartType::Disabled);
        // Boot and system start are for drivers, and anything else is not a
        // start type at all: neither is offered to anybody as a setting.
        assert_eq!(start_type_of(0), StartType::Other);
        assert_eq!(start_type_of(1), StartType::Other);
        assert_eq!(start_type_of(99), StartType::Other);
    }

    #[test]
    fn a_service_on_its_way_is_neither_running_nor_stopped() {
        assert_eq!(running_of(1), Running::Stopped);
        assert_eq!(running_of(4), Running::Running);
        // Paused has a process and is not stopped.
        assert_eq!(running_of(7), Running::Running);
        for pending in [2, 3, 5, 6] {
            assert_eq!(running_of(pending), Running::Moving);
        }
    }

    #[test]
    #[cfg(windows)]
    fn nothing_is_said_about_a_service_that_does_not_exist() {
        let name = format!("hwcockpit-test-missing-{}", std::process::id());

        assert_eq!(facts(&name).expect("facts"), None);
        // And nothing is changed about it, whoever runs this.
        assert_eq!(
            set_start_type(&name, StartType::Manual).expect("set"),
            Controlled::NotInstalled
        );
    }

    #[test]
    #[cfg(windows)]
    fn windows_answers_about_a_service_every_machine_has() {
        // The event log is a service of Windows itself, running on every
        // machine these tests run on, and readable by every user - which is
        // the claim: no rights are needed to ask.
        let found = facts("EventLog")
            .expect("facts")
            .expect("the event log is installed");

        assert_eq!(found.running, Running::Running);
        assert!(found.process.is_some(), "a running service has a process");
        assert!(
            found.program.to_lowercase().contains("svchost"),
            "started by {}",
            found.program
        );
        assert_ne!(found.account, "");
        assert_ne!(found.start_type, StartType::Other);
    }
    #[test]
    #[cfg(windows)]
    fn a_service_that_does_not_exist_is_named_as_such() {
        // Harmless whoever runs it: nothing of that name is there to stop.
        let name = format!("hwcockpit-test-missing-{}", std::process::id());

        assert_eq!(
            stop(&name, Duration::ZERO).expect("stop"),
            Controlled::NotInstalled
        );
        assert_eq!(
            start(&name, Duration::ZERO).expect("start"),
            Controlled::NotInstalled
        );
    }
}
