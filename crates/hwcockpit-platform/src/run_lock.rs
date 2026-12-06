// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One run of the service at a time, whatever is started (ADR-0248).
//!
//! The service is not the only run of `hwcockpitd` that drives fans:
//! `--console` and `--rehearse` run the whole service in a console, and
//! `--restore-only` hands back what a run left driven. Two of them at once
//! are two regulators on one fan, each taking the other's writes for a
//! foreign writer (ADR-0065), and one state file that two processes rewrite.
//!
//! # A mutex, held for the whole run
//!
//! Before it touches its data directory or reads its configuration, a run
//! takes a named mutex in the global namespace - one for the machine, not
//! one per logon session as the window's slot is (`crate::instance`) - and
//! holds it until it ends. The mutex is created with an access list that
//! admits SYSTEM and the administrators only, so that no other account can
//! open it - to hold it, say, and keep the service from ever starting.
//!
//! Whoever takes it waits for it as long as it is told to ([`take`]): a run
//! that finds it held ends at once, the recovery run waits a few seconds
//! (`main` in `hwcockpitd`). A holder that died lets go as it dies: Windows
//! hands a mutex whose owning thread has ended to the next waiter, and says
//! so (`WAIT_ABANDONED`, Microsoft, `WaitForSingleObject`), which
//! [`Before::Abandoned`] passes on.
//!
//! # Only a mutex of SYSTEM or the administrators is the lock
//!
//! What the access list cannot do is keep another account from creating the
//! name first, while no run of the service holds it - and holding it, every
//! run of the service would end as beside another run. So an object found
//! under the name is the lock only where it is a mutex whose owner is SYSTEM
//! or the administrators ([`made_by_a_run`]): a run of the service is the one
//! or an elevated process, whose objects belong to the other. One of another
//! owner, one this run may not even open (`ERROR_ACCESS_DENIED`) and one of
//! another kind (`ERROR_INVALID_HANDLE`) is [`Taken::Foreign`]: not another
//! run's lock, and the run goes on without one, as before ADR-0248. A mutex
//! this run makes itself is its own, whoever it belongs to.
//!
//! # Held by a thread
//!
//! A mutex belongs to the thread that took it, not to the process: only that
//! thread can let go of it, and it is let go of - abandoned - when that thread
//! ends. So a [`RunLock`] stays on the thread that took it (it is not `Send`),
//! and the service takes it on its main thread, which lives as long as the
//! process.

use std::marker::PhantomData;
use std::time::Duration;

use crate::PlatformError;

/// The name every run of the service takes the lock under: one for the
/// machine (`Global\`), whichever session the run was started from.
pub const SERVICE: &str = r"Global\HardwareCockpit.Service";

/// The access list the mutex is created with, as SDDL: protected, SYSTEM and
/// the administrators everything, nobody else anything.
const ACCESS: &str = "D:P(A;;GA;;;SY)(A;;GA;;;BA)";

/// The lock, held for as long as this lives - and let go of when it is
/// dropped.
#[derive(Debug)]
pub struct RunLock {
    /// The mutex, as a plain number: only ever handed back to Windows.
    mutex: isize,
    /// Not `Send` and not `Sync`: the mutex belongs to the thread that took
    /// it, and dropped on another one it would not be let go of.
    thread: PhantomData<*const ()>,
}

/// What taking the lock came to.
#[derive(Debug)]
pub enum Taken {
    /// This run holds it now - and how the run before let go of it.
    Ours(RunLock, Before),
    /// Another run holds it - a mutex of SYSTEM or the administrators - and
    /// did not let go within the time given.
    Held,
    /// The name is taken by an object no run of the service made: a mutex of
    /// another owner - named by its SID -, one this run may not open, or an
    /// object of another kind. Not another run's lock; the run goes on
    /// without one.
    Foreign(Option<String>),
}

/// Whether an object owned by `owner`, a SID as text (`S-1-5-…`), may be the
/// lock of a run of the service: SYSTEM (`S-1-5-18`) or the administrators
/// (`S-1-5-32-544`), the owners a service and an elevated process give what
/// they make. Anything else was made by another account.
pub fn made_by_a_run(owner: &str) -> bool {
    owner == "S-1-5-18" || owner == "S-1-5-32-544"
}

/// How the run that held the lock before this one let go of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Before {
    /// It let go, or there was none.
    LetGo,
    /// It ended without letting go (`WAIT_ABANDONED`): it crashed, or it
    /// ended through an exit code without dropping its lock.
    Abandoned,
}

/// Takes the lock called `name`, waiting for it at most `patience`.
///
/// `name` is [`SERVICE`] for the runs of the service; a test passes one of
/// its own, so as not to meet a service that runs on the same machine.
///
/// # Errors
///
/// [`PlatformError::Call`] when the access list cannot be built, the mutex
/// can neither be created nor opened - for any reason but its access list or
/// an object of another kind under the name, which are [`Taken::Foreign`] -,
/// or waiting for it fails.
#[cfg(windows)]
pub fn take(name: &str, patience: Duration) -> Result<Taken, PlatformError> {
    take_under(name, ACCESS, patience, made_by_a_run)
}

/// [`take`], with the access list the mutex is created with given, and who
/// may own one that is found there ([`made_by_a_run`] for the service).
#[cfg(windows)]
fn take_under(
    name: &str,
    access: &str,
    patience: Duration,
    owned_by_a_run: fn(&str) -> bool,
) -> Result<Taken, PlatformError> {
    use windows::Win32::Foundation::{
        CloseHandle, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_INVALID_HANDLE, GetLastError,
        HLOCAL, LocalFree, WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT,
    };
    use windows::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
    use windows::Win32::Storage::FileSystem::READ_CONTROL;
    use windows::Win32::System::Threading::{
        CreateMutexExW, MUTEX_MODIFY_STATE, SYNCHRONIZATION_SYNCHRONIZE, WaitForSingleObject,
    };
    use windows::core::PCWSTR;

    let sddl = wide(access);
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: `sddl` is a null-terminated wide string that outlives the call,
    // and `descriptor` a valid place for the result, freed below.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(sddl.as_ptr()),
            SDDL_REVISION_1,
            &raw mut descriptor,
            None,
        )
    }
    .map_err(|error| PlatformError::Call {
        call: "ConvertStringSecurityDescriptorToSecurityDescriptor",
        source: std::io::Error::from(error),
    })?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: crate::length_of::<SECURITY_ATTRIBUTES>(),
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: false.into(),
    };

    let mutex_name = wide(name);
    // Waiting and letting go, and reading the access list back; nothing more.
    let rights = SYNCHRONIZATION_SYNCHRONIZE.0 | MUTEX_MODIFY_STATE.0 | READ_CONTROL.0;
    // SAFETY: the name is a null-terminated wide string and `attributes`
    // points at a descriptor that is alive until after the call. Not taken
    // as it is made (no `CREATE_MUTEX_INITIAL_OWNER`): the wait below takes
    // it, the same way for a mutex made here and one that was there - whose
    // access list is the one it was made with, never this one.
    let created = unsafe {
        CreateMutexExW(
            Some(&raw const attributes),
            PCWSTR(mutex_name.as_ptr()),
            0,
            rights,
        )
    };
    // Asked before anything else can touch the thread's last error: whether
    // the mutex was there already, and so has to show who made it.
    // SAFETY: reading the last error takes no arguments.
    let found = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    // SAFETY: the descriptor was allocated with LocalAlloc by the conversion
    // above; the mutex keeps a copy of its own, and nothing points into it
    // any more.
    let _ = unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };
    let mutex = match created {
        Ok(mutex) => mutex,
        // There, and this run may not open it: not the lock of another run of
        // the service, whose access list admits the service and an elevated
        // run alike.
        Err(error) if error.code() == ERROR_ACCESS_DENIED.to_hresult() => {
            return Ok(Taken::Foreign(None));
        }
        // There, and not a mutex at all.
        Err(error) if error.code() == ERROR_INVALID_HANDLE.to_hresult() => {
            return Ok(Taken::Foreign(None));
        }
        Err(error) => {
            return Err(PlatformError::Call {
                call: "CreateMutexEx",
                source: std::io::Error::from(error),
            });
        }
    };
    if found {
        let owner = owner_of(mutex);
        if !owner.as_deref().is_some_and(owned_by_a_run) {
            // SAFETY: the handle is owned here, the mutex was not taken, and
            // the handle is closed once, here.
            let _ = unsafe { CloseHandle(mutex) };
            return Ok(Taken::Foreign(owner));
        }
    }

    // Short of `INFINITE`, which is `u32::MAX`: a patience too long to say in
    // milliseconds is a very long one, not an endless one.
    let millis = u32::try_from(patience.as_millis())
        .unwrap_or(u32::MAX)
        .min(u32::MAX - 1);
    // SAFETY: the handle was just created or opened with SYNCHRONIZE and is
    // owned here.
    let waited = unsafe { WaitForSingleObject(mutex, millis) };
    let before = if waited == WAIT_OBJECT_0 {
        Before::LetGo
    } else if waited == WAIT_ABANDONED {
        Before::Abandoned
    } else {
        // Read before the handle is closed, which may set it anew.
        let failed = (waited != WAIT_TIMEOUT).then(std::io::Error::last_os_error);
        // SAFETY: the handle is owned here, the mutex was not taken, and the
        // handle is closed once, here.
        let _ = unsafe { CloseHandle(mutex) };
        return match failed {
            None => Ok(Taken::Held),
            Some(source) => Err(PlatformError::Call {
                call: "WaitForSingleObject",
                source,
            }),
        };
    };
    Ok(Taken::Ours(
        RunLock {
            mutex: mutex.0 as isize,
            thread: PhantomData,
        },
        before,
    ))
}

/// One run at a time - not available outside Windows (ADR-0002): every run
/// is the only one.
///
/// # Errors
///
/// None outside Windows.
#[cfg(not(windows))]
pub fn take(name: &str, patience: Duration) -> Result<Taken, PlatformError> {
    let _ = (name, patience);
    Ok(Taken::Ours(
        RunLock {
            mutex: 0,
            thread: PhantomData,
        },
        Before::LetGo,
    ))
}

#[cfg(windows)]
impl Drop for RunLock {
    fn drop(&mut self) {
        use windows::Win32::Foundation::{CloseHandle, HANDLE};
        use windows::Win32::System::Threading::ReleaseMutex;

        let handle = HANDLE(self.mutex as *mut core::ffi::c_void);
        // SAFETY: the mutex was taken by this thread - a `RunLock` does not
        // leave the thread that took it - and is let go of once, here.
        let _ = unsafe { ReleaseMutex(handle) };
        // SAFETY: the handle is owned here and closed once, here.
        let _ = unsafe { CloseHandle(handle) };
    }
}

/// The owner of the mutex behind `mutex`, as a SID in text (`S-1-5-…`), or
/// `None` where it cannot be read - which [`take`] counts as not made by a
/// run.
#[cfg(windows)]
fn owner_of(mutex: windows::Win32::Foundation::HANDLE) -> Option<String> {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Authorization::{
        ConvertSidToStringSidW, GetSecurityInfo, SE_KERNEL_OBJECT,
    };
    use windows::Win32::Security::{OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID};
    use windows::core::PWSTR;

    let mut owner = PSID::default();
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the handle is open with READ_CONTROL for the call; the owner
    // points into the descriptor, which is freed below once the owner has
    // been turned into text.
    let read = unsafe {
        GetSecurityInfo(
            mutex,
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&raw mut owner),
            None,
            None,
            None,
            Some(&raw mut descriptor),
        )
    };
    let mut text = PWSTR::null();
    let said = if read.is_ok() {
        // SAFETY: the owner points into the descriptor just read, alive
        // until it is freed below; `text` is a valid place for the string.
        unsafe { ConvertSidToStringSidW(owner, &raw mut text) }.is_ok()
    } else {
        false
    };
    let copied = if said {
        // SAFETY: on success `text` is a null-terminated wide string.
        let copied = unsafe { text.to_string() }.ok();
        // SAFETY: allocated with LocalAlloc by the conversion, not used after.
        let _ = unsafe { LocalFree(Some(HLOCAL(text.0.cast()))) };
        copied
    } else {
        None
    };
    if !descriptor.0.is_null() {
        // SAFETY: allocated with LocalAlloc by GetSecurityInfo; nothing
        // points into it any more.
        let _ = unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };
    }
    copied
}

/// A null-terminated wide string.
#[cfg(windows)]
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
#[cfg(windows)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// The access list with the owner added (`OW`): a test runs without
    /// elevation, and with [`ACCESS`] alone it could not open the mutex it
    /// made a second time - which is the point of that list, and is tested
    /// below with it.
    const ACCESS_FOR_TESTS: &str = "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;OW)";

    /// A name of the test's own, never [`SERVICE`]: a service that runs on
    /// the machine must neither be met nor kept from starting.
    fn unique_name(what: &str) -> String {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        format!(
            r"Global\hwcockpit-test-run-{what}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        )
    }

    /// Who may own a lock in the tests of how it is held: anybody - the
    /// test's own account stands in for SYSTEM and the administrators, which
    /// a test without elevation cannot be. Who may own it in truth is tested
    /// on its own ([`made_by_a_run`]).
    fn anybody(_owner: &str) -> bool {
        true
    }

    /// Takes `name` with the test's access list on a thread of its own, and
    /// says what that came to: a run in another process, as far as the mutex
    /// can tell - it is held by threads, not by processes.
    fn taken_elsewhere(name: &str, patience: Duration) -> Option<Before> {
        let name = name.to_owned();
        std::thread::spawn(
            move || match take_under(&name, ACCESS_FOR_TESTS, patience, anybody) {
                Ok(Taken::Ours(_lock, before)) => Some(before),
                Ok(Taken::Held) => None,
                Ok(Taken::Foreign(owner)) => panic!("taken for a foreign object: {owner:?}"),
                Err(error) => panic!("taking the lock failed: {error}"),
            },
        )
        .join()
        .expect("the thread ends")
    }

    /// The point of it: while one run holds the lock, a second does not get
    /// it - at once, or after a while.
    #[test]
    fn a_second_run_finds_the_lock_held() {
        let name = unique_name("held");
        let Taken::Ours(lock, Before::LetGo) =
            take_under(&name, ACCESS_FOR_TESTS, Duration::ZERO, anybody).expect("taken")
        else {
            panic!("the first run gets the lock");
        };

        assert_eq!(taken_elsewhere(&name, Duration::ZERO), None);
        assert_eq!(
            taken_elsewhere(&name, Duration::from_millis(200)),
            None,
            "and waiting does not get it either while it is held"
        );
        drop(lock);
    }

    /// A run that ended and let go leaves it free for the next.
    #[test]
    fn a_lock_let_go_of_is_free_again() {
        let name = unique_name("released");
        assert_eq!(
            taken_elsewhere(&name, Duration::ZERO),
            Some(Before::LetGo),
            "the first run takes it and lets go as it ends"
        );
        assert_eq!(taken_elsewhere(&name, Duration::ZERO), Some(Before::LetGo));
    }

    /// The recovery run after a crash: the holder died without letting go,
    /// and the next one takes the lock over, told that it was abandoned.
    #[test]
    fn a_lock_whose_holder_died_is_taken_over_and_said_so() {
        let name = unique_name("abandoned");
        let holder = name.clone();
        std::thread::spawn(move || {
            let Taken::Ours(lock, _) =
                take_under(&holder, ACCESS_FOR_TESTS, Duration::ZERO, anybody).expect("taken")
            else {
                panic!("the holder gets the lock");
            };
            // Ends without letting go, as a process that crashed does; the
            // handle stays open, so the mutex outlives the thread.
            let _never_dropped = std::mem::ManuallyDrop::new(lock);
        })
        .join()
        .expect("the holder ends");

        let Taken::Ours(lock, before) =
            take_under(&name, ACCESS_FOR_TESTS, Duration::from_secs(5), anybody).expect("taken")
        else {
            panic!("a lock whose holder died is taken over");
        };
        assert_eq!(before, Before::Abandoned);
        drop(lock);
    }

    /// The recovery run started a moment before the crashed process is gone:
    /// it waits, and gets the lock once it is let go of.
    #[test]
    fn a_patient_run_gets_the_lock_once_it_is_let_go_of() {
        let name = unique_name("patient");
        let (held, holding) = std::sync::mpsc::channel();
        let holder = name.clone();
        let ending = std::thread::spawn(move || {
            let Taken::Ours(lock, _) =
                take_under(&holder, ACCESS_FOR_TESTS, Duration::ZERO, anybody).expect("taken")
            else {
                panic!("the holder gets the lock");
            };
            held.send(()).expect("told");
            std::thread::sleep(Duration::from_millis(300));
            drop(lock);
        });
        holding
            .recv_timeout(Duration::from_secs(5))
            .expect("the holder has it");

        assert_eq!(
            taken_elsewhere(&name, Duration::from_secs(10)),
            Some(Before::LetGo)
        );
        ending.join().expect("the holder ends");
    }

    /// The access list the service's lock is made with: protected, SYSTEM
    /// and the administrators, nobody else - read back from the mutex itself.
    #[test]
    fn only_system_and_the_administrators_may_open_the_lock() {
        let name = unique_name("access");
        let Taken::Ours(lock, _) = take(&name, Duration::ZERO).expect("taken") else {
            panic!("the first run gets the lock");
        };

        let sddl = access_of(&lock);
        assert!(sddl.starts_with("D:P"), "protected: {sddl}");
        let entries: Vec<&str> = sddl.split('(').skip(1).collect();
        assert_eq!(entries.len(), 2, "{sddl}");
        assert!(
            entries.iter().any(|entry| entry.ends_with(";;;SY)")),
            "{sddl}"
        );
        assert!(
            entries.iter().any(|entry| entry.ends_with(";;;BA)")),
            "{sddl}"
        );

        // And what it does: this test's account, neither SYSTEM nor an
        // administrator here, may not open what it made a second time - so
        // another account could not hold it. And what may not be opened is
        // no run's lock (`ERROR_ACCESS_DENIED`): the run goes on without one.
        // Elevated, this test's account is one of the administrators the
        // list lets in, and there is no other account here to try it.
        if !crate::is_elevated().unwrap_or(false) {
            let other = name.clone();
            let refused = std::thread::spawn(move || {
                let taken = take(&other, Duration::ZERO).expect("asked");
                (matches!(taken, Taken::Foreign(None)), format!("{taken:?}"))
            })
            .join()
            .expect("the thread ends");
            assert!(
                refused.0,
                "an account outside the list may not open it: {}",
                refused.1
            );
        }
        drop(lock);
    }

    /// Only a mutex whose owner is SYSTEM or the administrators may be a
    /// run's lock; whatever another account owns is not.
    #[test]
    fn only_a_mutex_of_system_or_the_administrators_is_a_run_s_lock() {
        assert!(made_by_a_run("S-1-5-18"), "SYSTEM");
        assert!(made_by_a_run("S-1-5-32-544"), "the administrators");
        for other in [
            "S-1-5-32-545",
            "S-1-1-0",
            "S-1-5-11",
            "S-1-5-21-1004336348-1177238915-682003330-1001",
            "S-1-5-19",
            "",
        ] {
            assert!(!made_by_a_run(other), "{other}");
        }
    }

    /// The name taken first by another account, which holds it: not another
    /// run's lock - not `Held`, and nothing waited for -, but a foreign
    /// object, named by its owner, and the run goes on without a lock.
    #[test]
    fn a_mutex_another_account_holds_under_the_name_is_not_a_run_s_lock() {
        // Elevated, what this test makes belongs to the administrators, and
        // there is no other account here to make it.
        if crate::is_elevated().unwrap_or(false) {
            return;
        }
        let name = unique_name("squatted");
        let (held, holding) = std::sync::mpsc::channel();
        let (done, ending) = std::sync::mpsc::channel::<()>();
        let squatter = name.clone();
        let squatting = std::thread::spawn(move || {
            let Taken::Ours(lock, _) =
                take_under(&squatter, ACCESS_FOR_TESTS, Duration::ZERO, anybody).expect("taken")
            else {
                panic!("the other account makes it first");
            };
            held.send(()).expect("told");
            let _ = ending.recv_timeout(Duration::from_secs(10));
            drop(lock);
        });
        holding
            .recv_timeout(Duration::from_secs(5))
            .expect("the other account holds it");

        let taken = take_under(
            &name,
            ACCESS_FOR_TESTS,
            Duration::from_secs(5),
            made_by_a_run,
        )
        .expect("asked");
        let Taken::Foreign(Some(owner)) = taken else {
            panic!("a mutex of this account is no run's lock: {taken:?}");
        };
        assert!(!made_by_a_run(&owner), "{owner}");
        done.send(()).expect("told");
        squatting.join().expect("the other account lets go");
    }

    /// An object of another kind under the name - an event - is no run's
    /// lock either.
    #[test]
    fn an_object_of_another_kind_under_the_name_is_not_a_run_s_lock() {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::CreateEventW;
        use windows::core::PCWSTR;

        let name = unique_name("event");
        let event_name = wide(&name);
        // SAFETY: the name is a null-terminated wide string that outlives the
        // call; no security attributes means the default.
        let event = unsafe { CreateEventW(None, false, false, PCWSTR(event_name.as_ptr())) }
            .expect("an event");

        let taken = take(&name, Duration::ZERO).expect("asked");
        assert!(matches!(taken, Taken::Foreign(None)), "{taken:?}");
        // SAFETY: the event was made here and is closed once, here.
        let _ = unsafe { CloseHandle(event) };
    }

    /// The access list of the lock's mutex, as SDDL.
    fn access_of(lock: &RunLock) -> String {
        use windows::Win32::Foundation::{HANDLE, HLOCAL, LocalFree};
        use windows::Win32::Security::Authorization::{
            ConvertSecurityDescriptorToStringSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
            SE_KERNEL_OBJECT,
        };
        use windows::Win32::Security::{DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR};
        use windows::core::PWSTR;

        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: the handle is the lock's, open with READ_CONTROL for the
        // call; the descriptor is freed below.
        let read = unsafe {
            GetSecurityInfo(
                HANDLE(lock.mutex as *mut core::ffi::c_void),
                SE_KERNEL_OBJECT,
                DACL_SECURITY_INFORMATION,
                None,
                None,
                None,
                None,
                Some(&raw mut descriptor),
            )
        };
        assert!(read.is_ok(), "the access list is readable: {read:?}");
        let mut text = PWSTR::null();
        // SAFETY: the descriptor is valid and `text` a valid place for the
        // string, which is freed below after being copied.
        unsafe {
            ConvertSecurityDescriptorToStringSecurityDescriptorW(
                descriptor,
                SDDL_REVISION_1,
                DACL_SECURITY_INFORMATION,
                &raw mut text,
                None,
            )
        }
        .expect("as SDDL");
        // SAFETY: on success `text` is a null-terminated wide string.
        let copied = unsafe { text.to_string() }.expect("readable");
        // SAFETY: allocated with LocalAlloc by the conversion, not used after.
        let _ = unsafe { LocalFree(Some(HLOCAL(text.0.cast()))) };
        // SAFETY: allocated with LocalAlloc by GetSecurityInfo, not used after.
        let _ = unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };
        copied
    }
}
