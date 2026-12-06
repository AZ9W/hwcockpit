// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! System wide lock for the ISA bus.
//!
//! Index and data port of a Super I/O chip are a **stateful pair**: one write
//! selects the register, the next read returns its value. Every process that
//! reads the chip uses the same two ports. Without coordination, another
//! process writing its own index between HardwareCockpit's write and its read makes
//! HardwareCockpit read a foreign register - or worse, makes that process write to
//! one HardwareCockpit selected.
//!
//! Windows offers user space nothing that serialises access to these ports,
//! so turns are taken under a named mutex: `Global\Access_ISABUS.HTP.Method`,
//! held for the whole detection and for every sensor update
//! (`LibreHardwareMonitorLib/Hardware/Mutexes.cs:21`,
//! `.../Lpc/LpcIO.cs:23-28`), and the PawnIO module documents the same mutant
//! in each of its ioctls (`LpcIO.p:160, 201, 242`). This module uses the same
//! name - interoperability here is not optional, it is the difference between
//! a stable reading and a corrupted register access.
//!
//! If the lock cannot be taken, HardwareCockpit does **not** touch the bus.
//!
//! # One handle, for as long as the process runs (ADR-0101)
//!
//! The object is created once and the handle kept. That is not tidiness: a
//! handle closed after every acquisition lets Windows destroy the object
//! whenever nobody else holds one, and whoever creates it next decides its
//! security descriptor. Measured on 2026-10-06 with
//! `examples/watch-bus-lock.rs`, on a machine reading once a second: the
//! object was absent 94.6 % of the time, and HardwareCockpit's own service and its
//! own tools shut each other out of one read in twenty, each reporting the
//! other's descriptor as a broken bus.
//!
//! So it is created with `LOCK_SECURITY` - SYSTEM and the administrators
//! and nobody else (ADR-0220) - and where another process got there first
//! with something narrower, the lock is opened with `USE_ONLY` instead of
//! created. Where even that is refused, the answer is [`HwError::BusRefused`]
//! and not a busy bus: nobody is holding anything, and waiting will not help.
//!
//! # A lock found rather than created (ADR-0220)
//!
//! Where the object was there already - made by another process, under a
//! list of its own -, its list is noted, and [`found_rather_than_created`]
//! hands each such note over once. This crate logs nothing itself; the
//! service says them.

use std::time::{Duration, Instant};

use crate::HwError;

/// Name of the mutex every process that reads the ISA bus shares.
const ISA_BUS_MUTEX: &str = r"Global\Access_ISABUS.HTP.Method";

/// Name of the mutex for PCI configuration space, shared the same way.
///
/// The system management network of AMD processors is reached through an
/// index and data pair in the configuration space of the root complex - the
/// same stateful pair as on the ISA bus, and the same need to take turns. The
/// PawnIO module asks for this mutant before every read (`AMDFamily17.p`,
/// line 192), and the shared mutex convention gives it this name
/// (`LibreHardwareMonitorLib/Hardware/Mutexes.cs:22`, commit dc51e75b).
pub(crate) const PCI_BUS_MUTEX: &str = r"Global\Access_PCI";

/// Name of the mutex for the SMBus, shared the same way (ADR-0180).
///
/// The SMBus controller is a set of host registers - address, command, data,
/// start - that one transfer fills and the next overwrites, the same need to
/// take turns as the two locks above. Both PawnIO SMBus modules ask every
/// caller to hold `\BaseNamedObjects\Access_SMBUS.HTP.Method` before a
/// transfer (`SmbusI801.p`, line 800; `SmbusPIIX4.p`, lines 529, 583 and
/// 635, release 0.2.11), which is this name from user mode. The template's
/// `Mutexes.cs` creates no such lock; its SMBus access is outside its tree.
///
/// Created with the access list of ADR-0101 and kept for the process like
/// the other two, and never gone around (ADR-0083): without it the modules'
/// temperatures are not read.
pub(crate) const SMBUS_MUTEX: &str = r"Global\Access_SMBUS.HTP.Method";

/// Name of the mutex for the ACPI embedded controller, shared the same way
/// (ADR-0181).
///
/// The EC's two ports are one channel - a command, then its address, then
/// its data - and a second program's command between two of HardwareCockpit's
/// bytes restarts the EC's sequence. The template takes this name before it
/// touches the ports (`LibreHardwareMonitorLib/Hardware/Mutexes.cs`, line
/// 23; `.../Lpc/EC/WindowsEmbeddedControllerIO.cs`, line 37,
/// LibreHardwareMonitor 0.9.6), and the PawnIO module asks every caller to
/// hold `\BaseNamedObjects\Access_EC` (`LpcACPIEC.p`, lines 33 and 51,
/// release 0.2.11), which is this name from user mode.
///
/// A convention among programs, as the other three are; **the firmware does
/// not take it** (ADR-0181, "What protects the firmware's own accesses").
/// Created with the access list of ADR-0101 and kept for the process like the
/// others, and never gone around (ADR-0083): a cycle without it reads nothing
/// from the EC.
pub(crate) const EC_MUTEX: &str = r"Global\Access_EC";

/// How long to wait for the bus before giving up.
///
/// LibreHardwareMonitor uses 100 ms; HardwareCockpit allows a little more so a busy machine
/// does not drop readings, while still keeping the control loop punctual
/// (NF-003 allows 100 ms of jitter).
pub const DEFAULT_TIMEOUT: Duration = Duration::from_millis(200);

/// The pauses between attempts when one attempt is not the point.
///
/// Five tries with [`DEFAULT_TIMEOUT`] each and these pauses in between come to
/// under two seconds in the worst case. The pauses grow because the thing being
/// waited for is another process finishing an update: the first one is
/// over in a moment, and if it is not, asking again immediately only burns a
/// core.
///
/// This is HardwareCockpit's policy and not LibreHardwareMonitor's - it gives up after its
/// 100 ms - so it is written here rather than borrowed from a source comment.
const PATIENT_PAUSES: [Duration; 4] = [
    Duration::from_millis(50),
    Duration::from_millis(100),
    Duration::from_millis(200),
    Duration::from_millis(400),
];

/// The pause between attempts of [`BusLock::acquire_until`].
///
/// Short, because the caller has said how long it can wait and every attempt
/// already waits up to [`DEFAULT_TIMEOUT`] by itself; this only keeps a lock
/// that is refused at once - not one that is held - from spinning a core.
const RETRY_PAUSE: Duration = Duration::from_millis(20);

#[cfg(windows)]
mod imp {
    use super::{
        DEFAULT_TIMEOUT, Duration, EC_MUTEX, Found, HwError, ISA_BUS_MUTEX, Instant,
        PATIENT_PAUSES, PCI_BUS_MUTEX, RETRY_PAUSE, SMBUS_MUTEX,
    };
    use windows::Win32::Foundation::{
        CloseHandle, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, GetLastError,
        HANDLE, HLOCAL, LocalFree, WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT,
    };
    use windows::Win32::Security::Authorization::{
        ConvertSecurityDescriptorToStringSecurityDescriptorW,
        ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
        SE_KERNEL_OBJECT,
    };
    use windows::Win32::Security::{
        DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES,
    };
    use windows::Win32::System::Threading::{
        CreateMutexW, INFINITE, OpenMutexW, ReleaseMutex, SYNCHRONIZATION_ACCESS_RIGHTS,
        WaitForSingleObject,
    };
    use windows::core::{PCWSTR, PWSTR, w};

    use std::marker::PhantomData;

    /// What the lock object grants, and to whom (ADR-0101, ADR-0220).
    ///
    /// `SY` - Local System, and `BA` - the built-in Administrators: all of
    /// it, and nobody else anything. These are the accounts a process that
    /// can use the bus at all runs under: no process reaches the ports
    /// without PawnIO, and its executor is open to those two alone
    /// (`crate::pawnio`, opening an executor).
    ///
    /// **No entry for everyone** (ADR-0220). Waiting on a mutex is owning it
    /// until it is released, so `SYNCHRONIZE` for everyone let any process of
    /// any account wait once and never let go - and every write, every
    /// handback and the full speed of ADR-0078 waits for this lock once an
    /// output is taken over. The entry served exactly the process that takes
    /// the lock without being able to use the bus.
    ///
    /// Narrower than the template's, which grants `WorldSid` full control
    /// (`LibreHardwareMonitorLib/Hardware/Mutexes.cs`). A process of an
    /// administrator that opens the mutex by name - the template's fallback
    /// is `Mutex.OpenExisting(name)`, which asks for `MutexRights.Synchronize`
    /// and `MutexRights.Modify` - is still let in; one without elevation is
    /// not.
    const LOCK_SECURITY: PCWSTR = w!("D:(A;;0x001F0001;;;SY)(A;;0x001F0001;;;BA)");

    /// The rights needed to wait on a mutex and release it, and nothing else.
    ///
    /// What the fallback asks for when creating is refused. `CreateMutexW`
    /// asks for `MUTEX_ALL_ACCESS` on an object that already exists, which is
    /// more than taking turns needs and more than a careful neighbour grants.
    pub(super) const USE_ONLY: SYNCHRONIZATION_ACCESS_RIGHTS =
        SYNCHRONIZATION_ACCESS_RIGHTS(0x0010_0001);

    /// A handle this process keeps for as long as it runs.
    ///
    /// The whole point of ADR-0101. A handle closed after every acquisition
    /// lets the kernel object be destroyed whenever nobody else holds one -
    /// measured at 94.6 % of the time - and whoever creates it next decides
    /// its security descriptor. Kept open, the object never goes away and
    /// never stops being this process's.
    #[derive(Debug, Clone, Copy)]
    struct Shared(HANDLE);

    // SAFETY: a mutex handle may be waited on and released from any thread;
    // that is what a named mutex is for. Ownership is per thread, which is
    // exactly the behaviour every caller here wants, and nothing in this type
    // is mutated after it is stored.
    unsafe impl Send for Shared {}
    // SAFETY: as above - the handle is only ever read out of this cell.
    unsafe impl Sync for Shared {}

    /// Every handle this process keeps, by the name it was opened under.
    ///
    /// **One list and not a static per name**, although there are only two
    /// names in the program. The first version had a cell each for the ISA and
    /// the PCI lock and a list beside them for the tests, which made the
    /// shipped caching the one path no test ever walked - and a mutation that
    /// removed it survived, correctly. Two mechanisms where one is only for
    /// tests is the shape a bug hides in; this file is being changed because
    /// of a bug that hid for weeks.
    ///
    /// A `Mutex` around two entries costs nothing worth counting next to the
    /// kernel mutex this is about to wait on.
    static HANDLES: std::sync::Mutex<Vec<(&'static str, Shared)>> =
        std::sync::Mutex::new(Vec::new());

    /// Held lock. Releases the mutex when dropped.
    #[derive(Debug)]
    pub struct BusLock {
        handle: HANDLE,
        /// True when the previous owner died while holding the lock.
        ///
        /// The bus may then be in an unknown state: someone selected a register
        /// and never finished.
        ///
        /// **Recovering from it is already handled** (checked
        /// 2026-09-30): every place that takes this lock re-establishes what it
        /// needs before reading a byte - `detect` with `select_slot`, and each
        /// of the read and write paths with `arm_ports`, on the line after the
        /// lock. An abandoned mutex therefore costs nothing, because nothing
        /// here trusts the state the bus was left in.
        ///
        /// **Reporting it** is the reader's: the memory modules' readers do
        /// (`memory/spd.rs`, `probe/modules.rs`). This crate logs nothing
        /// itself - it has two dependencies, `sha2` and `thiserror`, because
        /// ADR-0001 means it to be usable on its own.
        pub was_abandoned: bool,
        /// Keeps the guard on the thread that took it: `ReleaseMutex` frees
        /// a mutex only on the thread that owns it, and a guard dropped on
        /// another would leave the bus taken for every program until this
        /// thread ends. Said here rather than left to `HANDLE` being a raw
        /// pointer, which a later `windows` crate could change.
        on_this_thread: PhantomData<*const ()>,
    }

    impl BusLock {
        /// Takes the bus lock, waiting at most `timeout`.
        ///
        /// # Errors
        ///
        /// [`HwError::BusBusy`] when another program holds the lock for all of
        /// `timeout`; [`HwError::BusRefused`] when another program created the
        /// lock object with a descriptor that refuses this one;
        /// [`HwError::Access`] when the lock object cannot be created or
        /// opened, or the wait itself fails.
        pub fn acquire(timeout: Duration) -> Result<Self, HwError> {
            Self::acquire_named(ISA_BUS_MUTEX, timeout)
        }

        /// Takes the lock for PCI configuration space instead, waiting at
        /// most `timeout`.
        ///
        /// # Errors
        ///
        /// As [`Self::acquire`], for the PCI lock.
        pub fn acquire_pci(timeout: Duration) -> Result<Self, HwError> {
            Self::acquire_named(PCI_BUS_MUTEX, timeout)
        }

        /// Takes the bus lock, trying until `deadline` (ADR-0083).
        ///
        /// For a caller that knows how long it can afford: a clean stop
        /// handing every control back, which has the service control
        /// manager's wait hint and nothing after it to try again. Each attempt
        /// waits up to [`DEFAULT_TIMEOUT`], never past the deadline. Gives up
        /// with [`HwError::BusBusy`] - the lock is never gone around.
        ///
        /// # Errors
        ///
        /// [`HwError::BusBusy`] when the lock is still held at `deadline`,
        /// with the whole time waited; the other errors of [`Self::acquire`]
        /// at the first attempt that meets them, without trying again.
        pub fn acquire_until(deadline: Instant) -> Result<Self, HwError> {
            Self::acquire_named_until(ISA_BUS_MUTEX, deadline)
        }

        /// The same for PCI configuration space.
        ///
        /// # Errors
        ///
        /// As [`Self::acquire_until`], for the PCI lock.
        pub fn acquire_pci_until(deadline: Instant) -> Result<Self, HwError> {
            Self::acquire_named_until(PCI_BUS_MUTEX, deadline)
        }

        /// Takes the lock for PCI configuration space, trying again while
        /// another process holds it - as [`Self::acquire_patiently`] does for
        /// the ISA bus, and for the same kind of path: opening the processor's
        /// temperature happens once, and losing it to a process that was mid
        /// update means the emergency rule has no source for the whole run
        /// (ADR-0020).
        ///
        /// # Errors
        ///
        /// As [`Self::acquire_patiently`], for the PCI lock.
        pub fn acquire_pci_patiently() -> Result<Self, HwError> {
            Self::patiently(PCI_BUS_MUTEX)
        }

        /// Takes the lock for the SMBus, waiting at most `timeout`
        /// (ADR-0180): one attempt, for a reading of the memory
        /// modules' temperatures that may as well be missing as late.
        ///
        /// # Errors
        ///
        /// As [`Self::acquire`], for the SMBus lock.
        pub fn acquire_smbus(timeout: Duration) -> Result<Self, HwError> {
            Self::acquire_named(SMBUS_MUTEX, timeout)
        }

        /// Takes the lock for the SMBus, trying again while another process
        /// holds it - for the scan of the modules, which runs once, as
        /// [`Self::acquire_patiently`] does for the Super I/O's detection.
        ///
        /// # Errors
        ///
        /// As [`Self::acquire_patiently`], for the SMBus lock.
        pub fn acquire_smbus_patiently() -> Result<Self, HwError> {
            Self::patiently(SMBUS_MUTEX)
        }

        /// Takes the lock for the ACPI embedded controller, waiting at most
        /// `timeout` (ADR-0181): one attempt per cycle, for readings that may
        /// as well be missing as late.
        ///
        /// # Errors
        ///
        /// As [`Self::acquire`], for the embedded controller's lock.
        pub fn acquire_ec(timeout: Duration) -> Result<Self, HwError> {
            Self::acquire_named(EC_MUTEX, timeout)
        }

        pub(super) fn acquire_named_until(
            mutex: &'static str,
            deadline: Instant,
        ) -> Result<Self, HwError> {
            let began = Instant::now();
            loop {
                let left = deadline.saturating_duration_since(Instant::now());
                match Self::acquire_named(mutex, left.min(DEFAULT_TIMEOUT)) {
                    Err(HwError::BusBusy { .. }) if Instant::now() < deadline => {
                        std::thread::sleep(
                            RETRY_PAUSE.min(deadline.saturating_duration_since(Instant::now())),
                        );
                    }
                    Err(HwError::BusBusy { mutex, .. }) => {
                        return Err(HwError::BusBusy {
                            mutex,
                            waited_ms: began.elapsed().as_millis(),
                        });
                    }
                    other => return other,
                }
            }
        }

        /// Takes the named lock, waiting at most `timeout`.
        pub(super) fn acquire_named(
            mutex: &'static str,
            timeout: Duration,
        ) -> Result<Self, HwError> {
            let handle = shared(mutex)?;

            // A timeout too long to say is the longest that can be said, not
            // "forever": nothing in the service path may wait without end.
            let millis = u32::try_from(timeout.as_millis()).unwrap_or(INFINITE - 1);
            // SAFETY: `handle` is a valid mutex handle this process owns until
            // CloseHandle.
            let wait = unsafe { WaitForSingleObject(handle, millis) };

            match wait {
                WAIT_OBJECT_0 => Ok(Self {
                    handle,
                    was_abandoned: false,
                    on_this_thread: PhantomData,
                }),
                WAIT_ABANDONED => Ok(Self {
                    handle,
                    was_abandoned: true,
                    on_this_thread: PhantomData,
                }),
                other => {
                    // The handle is **not** closed here any more (ADR-0101):
                    // it belongs to the process and not to this attempt, and
                    // closing it on a timeout would hand the next creator the
                    // chance to set a descriptor this process cannot use.
                    let failure = (other != WAIT_TIMEOUT).then(windows::core::Error::from_thread);
                    // A timeout is somebody else holding the bus. Anything else
                    // - WAIT_FAILED - is this call going wrong, and said as
                    // such rather than as a busy bus it was not.
                    Err(match failure {
                        None => HwError::BusBusy {
                            mutex,
                            waited_ms: timeout.as_millis(),
                        },
                        Some(error) => {
                            HwError::Access(format!("waiting for {mutex} failed: {error}"))
                        }
                    })
                }
            }
        }

        /// Takes the bus lock with [`DEFAULT_TIMEOUT`].
        ///
        /// # Errors
        ///
        /// As [`Self::acquire`].
        pub fn acquire_default() -> Result<Self, HwError> {
            Self::acquire(DEFAULT_TIMEOUT)
        }

        /// Takes the bus lock, trying again while another process holds it.
        ///
        /// **Not for the control loop.** There, one attempt is right: a reading
        /// that arrives late is worse than one that is missing, and NF-003
        /// gives the whole cycle 100 ms of jitter to play with.
        ///
        /// This is for the paths where giving up costs more than waiting does.
        /// Detection runs once, and losing it means no LPC backend for the
        /// whole run - if another process happened to be mid-update
        /// at that second, HardwareCockpit would show no motherboard until
        /// somebody restarted it. Saving a control's original state runs once
        /// before that control is first driven, and without it rule 1 forbids
        /// driving it at all.
        ///
        /// A hand-back does not use this. The clean stop gives it a deadline
        /// instead ([`Self::acquire_until`]); the control loop keeps the single
        /// attempt, because a refused hand-back there runs the fan at full and
        /// is asked again on the next pass (ADR-0078); and before a suspend,
        /// Windows stops waiting after about two seconds.
        ///
        /// # Errors
        ///
        /// The error of the last attempt, one of those of [`Self::acquire`],
        /// once all five attempts have failed. Every error is tried again, not
        /// only a busy bus.
        pub fn acquire_patiently() -> Result<Self, HwError> {
            Self::patiently(ISA_BUS_MUTEX)
        }

        pub(super) fn patiently(mutex: &'static str) -> Result<Self, HwError> {
            let mut last = Self::acquire_named(mutex, DEFAULT_TIMEOUT);
            for pause in PATIENT_PAUSES {
                if last.is_ok() {
                    return last;
                }
                std::thread::sleep(pause);
                last = Self::acquire_named(mutex, DEFAULT_TIMEOUT);
            }
            last
        }
    }

    impl Drop for BusLock {
        fn drop(&mut self) {
            // SAFETY: this guard owns the mutex and releases it once. The handle is
            // **not** closed: it belongs to the process (ADR-0101), and this
            // guard only ever borrowed the ownership. Errors cannot be
            // handled in Drop.
            let released = unsafe { ReleaseMutex(self.handle) };
            // Fails only for a thread that does not own it, which
            // `on_this_thread` rules out - so a test that ever sees it has
            // found that rule broken. Not while the thread is already
            // unwinding: a second panic inside a drop ends the process, and
            // the first one's message with it.
            debug_assert!(
                released.is_ok() || std::thread::panicking(),
                "the bus lock was not ours to release"
            );
        }
    }

    /// The process's handle for `mutex`, created on first use.
    ///
    /// Created with [`LOCK_SECURITY`], so that what this process makes is usable by
    /// everyone who might want the bus. Where creating is refused - somebody
    /// else made it first, and less generously - this falls back to opening
    /// with [`USE_ONLY`], which is all that waiting and releasing needs.
    ///
    /// **A failure is not remembered.** Only success is cached: the program
    /// that shut this one out may stop, and a lock that stayed refused for the rest
    /// of the run because of one bad second would be a worse bug than the one
    /// this fixes.
    fn shared(mutex: &'static str) -> Result<HANDLE, HwError> {
        let mut kept = HANDLES
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((_, shared)) = kept.iter().find(|(name, _)| *name == mutex) {
            return Ok(shared.0);
        }

        // Still holding the list while this opens: two threads racing here
        // would each create a handle, and the loser's would have to be closed
        // again - which is the one moment the object could vanish.
        let handle = open_or_create(mutex)?;
        kept.push((mutex, Shared(handle)));
        Ok(handle)
    }

    /// Creates the lock object with HardwareCockpit's descriptor, or opens one that is there.
    fn open_or_create(mutex: &'static str) -> Result<HANDLE, HwError> {
        let name: Vec<u16> = mutex.encode_utf16().chain(std::iter::once(0)).collect();
        let descriptor = Descriptor::build()?;

        let attributes = SECURITY_ATTRIBUTES {
            nLength: u32::try_from(size_of::<SECURITY_ATTRIBUTES>()).unwrap_or(0),
            lpSecurityDescriptor: descriptor.0.0,
            bInheritHandle: false.into(),
        };

        // SAFETY: the name buffer is null terminated and outlives the call, and
        // the attributes point at a descriptor that lives until the end of this
        // function. No initial ownership, so every caller goes through the wait.
        let created =
            unsafe { CreateMutexW(Some(&raw const attributes), false, PCWSTR(name.as_ptr())) };
        match created {
            Ok(handle) => {
                // Asked before anything else can touch the thread's last
                // error: an object that was there already was made by
                // somebody else, under a list of theirs (ADR-0220).
                // SAFETY: reading the last error takes no arguments.
                if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
                    note_found(mutex, list_of(handle));
                }
                Ok(handle)
            }
            Err(error) if error.code() == ERROR_ACCESS_DENIED.to_hresult() => {
                // Somebody else made it, with a descriptor that does not grant
                // `MUTEX_ALL_ACCESS` - which is what `CreateMutexW` asks for on
                // an object that exists. Ask for what is actually needed instead.
                // SAFETY: as above; the name outlives the call.
                let opened = unsafe { OpenMutexW(USE_ONLY, false, PCWSTR(name.as_ptr())) };
                if opened.is_ok() {
                    note_found(mutex, list_by_name(&name));
                }
                opened.map_err(|opening| {
                    // Not there at all, so nobody refused this process anything:
                    // the refusal was the *creating*, and on a `Global\` name that
                    // is what an unelevated process gets. Saying "another
                    // program shuts this one out" there would be a wrong sentence in
                    // the one place somebody reads it to find out why there
                    // are no readings.
                    if opening.code() == ERROR_FILE_NOT_FOUND.to_hresult() {
                        HwError::Access(format!("{mutex} could not be created: {error}"))
                    } else {
                        HwError::BusRefused { mutex }
                    }
                })
            }
            Err(error) => Err(HwError::Access(format!("{mutex} unavailable: {error}"))),
        }
    }

    /// The locks found rather than created, not handed over yet
    /// (ADR-0220).
    static FOUND: std::sync::Mutex<Vec<Found>> = std::sync::Mutex::new(Vec::new());

    /// Notes that `mutex` was there already, with the list it was found with.
    fn note_found(mutex: &'static str, list: Option<String>) {
        FOUND
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(Found { name: mutex, list });
    }

    /// Every lock found rather than created since the last call.
    pub(super) fn take_found() -> Vec<Found> {
        std::mem::take(
            &mut *FOUND
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }

    /// The access list of the object `name` names, read through a handle of
    /// its own that asks for `READ_CONTROL` alone, or `None` where even that
    /// is refused.
    fn list_by_name(name: &[u16]) -> Option<String> {
        /// The right to read a security descriptor.
        const READ_CONTROL: SYNCHRONIZATION_ACCESS_RIGHTS =
            SYNCHRONIZATION_ACCESS_RIGHTS(0x0002_0000);
        // SAFETY: the name is null terminated and outlives the call; the
        // handle is closed below and used for nothing else.
        let handle = unsafe { OpenMutexW(READ_CONTROL, false, PCWSTR(name.as_ptr())) }.ok()?;
        let list = list_of(handle);
        // SAFETY: opened above, closed once.
        let _ = unsafe { CloseHandle(handle) };
        list
    }

    /// The access list of the object behind `handle`, as SDDL, or `None`
    /// where the handle may not read it.
    fn list_of(handle: HANDLE) -> Option<String> {
        let mut dacl = std::ptr::null_mut();
        let mut whole = PSECURITY_DESCRIPTOR::default();
        // SAFETY: the handle is open, and both out pointers are locals that
        // outlive the call. `whole` owns the allocation afterwards.
        let got = unsafe {
            GetSecurityInfo(
                handle,
                SE_KERNEL_OBJECT,
                DACL_SECURITY_INFORMATION,
                None,
                None,
                Some(&raw mut dacl),
                None,
                Some(&raw mut whole),
            )
        };
        got.ok().ok()?;

        let mut text = PWSTR::null();
        // SAFETY: `whole` came from the call above and is still valid; the
        // out pointer is a local.
        let turned = unsafe {
            ConvertSecurityDescriptorToStringSecurityDescriptorW(
                whole,
                SDDL_REVISION_1,
                DACL_SECURITY_INFORMATION,
                &raw mut text,
                None,
            )
        };
        // SAFETY: the descriptor allocation is owned here and freed once.
        let _ = unsafe { LocalFree(Some(HLOCAL(whole.0))) };
        turned.ok()?;

        // SAFETY: on success the call wrote a null terminated string that
        // is owned here until `LocalFree` below.
        let sddl = unsafe { text.to_string() }.ok();
        // SAFETY: owned here, freed once.
        let _ = unsafe { LocalFree(Some(HLOCAL(text.0.cast()))) };
        sddl
    }

    /// The security descriptor from [`LOCK_SECURITY`], freed when dropped.
    struct Descriptor(PSECURITY_DESCRIPTOR);

    impl Descriptor {
        /// Converts the SDDL text into a descriptor the kernel understands.
        fn build() -> Result<Self, HwError> {
            let mut descriptor = PSECURITY_DESCRIPTOR::default();
            // SAFETY: the SDDL is a static null terminated wide string, and the
            // out pointer is a local that outlives the call. On success the
            // allocation belongs to this type and is freed in `Drop`.
            unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    LOCK_SECURITY,
                    SDDL_REVISION_1,
                    &raw mut descriptor,
                    None,
                )
            }
            .map_err(|error| {
                HwError::Access(format!("the lock's security descriptor failed: {error}"))
            })?;
            Ok(Self(descriptor))
        }
    }

    impl Drop for Descriptor {
        fn drop(&mut self) {
            // SAFETY: the pointer came from the conversion above, which hands
            // the allocation over, and it is freed once, here.
            let _ = unsafe { LocalFree(Some(HLOCAL(self.0.0))) };
        }
    }

    /// What the tests need from in here, and nothing a caller could reach.
    ///
    /// Apart in its own module so that the line between what this file offers
    /// the program and what it offers its tests is drawn and not assumed.
    #[cfg(test)]
    pub(super) mod testing {
        use super::{
            CloseHandle, ConvertStringSecurityDescriptorToSecurityDescriptorW, CreateMutexW,
            DACL_SECURITY_INFORMATION, GetSecurityInfo, HANDLE, HLOCAL, HwError, LocalFree,
            OpenMutexW, PCWSTR, PSECURITY_DESCRIPTOR, PSECURITY_DESCRIPTOR as PSD, SDDL_REVISION_1,
            SE_KERNEL_OBJECT, SECURITY_ATTRIBUTES, SYNCHRONIZATION_ACCESS_RIGHTS,
        };
        use windows::Win32::Security::{
            AccessCheck, CreateRestrictedToken, CreateWellKnownSid, DISABLE_MAX_PRIVILEGE,
            DuplicateToken, GENERIC_MAPPING, GROUP_SECURITY_INFORMATION,
            OWNER_SECURITY_INFORMATION, PRIVILEGE_SET, PSID, SECURITY_MAX_SID_SIZE,
            SID_AND_ATTRIBUTES, SecurityImpersonation, TOKEN_DUPLICATE, TOKEN_QUERY,
            WinBuiltinAdministratorsSid,
        };
        use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

        /// An object made the way another program might make it.
        ///
        /// Handed back as a guard, because the whole point is that it is still
        /// there while the code under test tries to create its own.
        pub(in super::super) struct Theirs(HANDLE);

        impl Drop for Theirs {
            fn drop(&mut self) {
                // SAFETY: owned here, closed once.
                let _ = unsafe { CloseHandle(self.0) };
            }
        }

        /// Whether two acquisitions in a row got the very same handle.
        ///
        /// The cache is what makes "created once" true of handles and not only
        /// of the object. Without it the object would still stay - nothing
        /// closes a handle any more - but every acquisition would open one
        /// more and keep it, which at one read a second is 86 400 a day in a
        /// service that runs for weeks.
        pub(in super::super) fn same_handle_twice(mutex: &'static str) -> Result<bool, HwError> {
            let first = super::shared(mutex)?;
            let second = super::shared(mutex)?;
            Ok(first == second)
        }

        /// A guard for `mutex` this thread never took - what `on_this_thread`
        /// rules out everywhere else. Dropped, its release is refused.
        pub(in super::super) fn not_taken(mutex: &'static str) -> Result<super::BusLock, HwError> {
            Ok(super::BusLock {
                handle: super::shared(mutex)?,
                was_abandoned: false,
                on_this_thread: super::PhantomData,
            })
        }

        /// Creates `mutex` with `sddl`, as a neighbour would.
        pub(in super::super) fn make_with(mutex: &str, sddl: &str) -> Result<Theirs, HwError> {
            let name: Vec<u16> = mutex.encode_utf16().chain(std::iter::once(0)).collect();
            let text: Vec<u16> = sddl.encode_utf16().chain(std::iter::once(0)).collect();

            let mut descriptor = PSECURITY_DESCRIPTOR::default();
            // SAFETY: both buffers are null terminated and outlive the call.
            unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    PCWSTR(text.as_ptr()),
                    SDDL_REVISION_1,
                    &raw mut descriptor,
                    None,
                )
            }
            .map_err(|error| HwError::Access(format!("test descriptor: {error}")))?;

            let attributes = SECURITY_ATTRIBUTES {
                nLength: u32::try_from(size_of::<SECURITY_ATTRIBUTES>()).unwrap_or(0),
                lpSecurityDescriptor: descriptor.0,
                bInheritHandle: false.into(),
            };
            // SAFETY: the name and the descriptor outlive the call.
            let made =
                unsafe { CreateMutexW(Some(&raw const attributes), false, PCWSTR(name.as_ptr())) };
            // SAFETY: freed once, after the kernel has copied what it needs.
            let _ = unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };

            made.map(Theirs)
                .map_err(|error| HwError::Access(format!("test object: {error}")))
        }

        /// What `mutex` grants, as SDDL, read off the object itself.
        ///
        /// Opened with `READ_CONTROL` and not with `MUTEX_ALL_ACCESS`, which
        /// is a small thing with a large reason behind it: asking for all of
        /// it **fails**, because the descriptor under test grants that only to
        /// SYSTEM and the administrators, and a test is neither. Reading the
        /// security of an object one owns needs `READ_CONTROL`, and an owner
        /// always has it.
        pub(in super::super) fn descriptor_of(mutex: &str) -> Result<String, HwError> {
            let name: Vec<u16> = mutex.encode_utf16().chain(std::iter::once(0)).collect();
            super::list_by_name(&name)
                .ok_or_else(|| HwError::Access(format!("the security of {mutex} unreadable")))
        }

        /// Whether a token like this process's, with the administrators'
        /// group taken out, may wait on `mutex` and release it (ADR-0220).
        ///
        /// Asked of Windows with `AccessCheck` against the descriptor read
        /// off the object, and not by opening it: a test run elevated holds
        /// the administrators' group and would be let in, one run without
        /// elevation would not, and the answer must not hang on how the test
        /// was started. The group is made deny-only, as in the filtered token
        /// of an administrator without elevation.
        pub(in super::super) fn a_token_without_the_administrators_may_wait(
            mutex: &str,
        ) -> Result<bool, HwError> {
            /// The right to read a security descriptor.
            const READ_CONTROL: SYNCHRONIZATION_ACCESS_RIGHTS =
                SYNCHRONIZATION_ACCESS_RIGHTS(0x0002_0000);
            let failed = |what: &str, error: windows::core::Error| {
                HwError::Access(format!("{what}: {error}"))
            };

            let name: Vec<u16> = mutex.encode_utf16().chain(std::iter::once(0)).collect();
            // SAFETY: the name outlives the call; the handle is closed below.
            let object = unsafe { OpenMutexW(READ_CONTROL, false, PCWSTR(name.as_ptr())) }
                .map_err(|error| failed("opening for its security", error))?;
            let mut whole = PSD::default();
            // SAFETY: the handle is open and the out pointer a local; `whole`
            // owns the allocation afterwards. Owner and group are read as
            // well, because `AccessCheck` refuses a descriptor without them.
            let got = unsafe {
                GetSecurityInfo(
                    object,
                    SE_KERNEL_OBJECT,
                    OWNER_SECURITY_INFORMATION
                        | GROUP_SECURITY_INFORMATION
                        | DACL_SECURITY_INFORMATION,
                    None,
                    None,
                    None,
                    None,
                    Some(&raw mut whole),
                )
            };
            // SAFETY: owned here, closed once.
            let _ = unsafe { CloseHandle(object) };
            got.ok()
                .map_err(|error| failed("reading its security", error))?;

            let answer = without_administrators(whole);
            // SAFETY: the allocation came from `GetSecurityInfo` and is freed
            // once, after the last use.
            let _ = unsafe { LocalFree(Some(HLOCAL(whole.0))) };
            answer
        }

        /// The check itself, on a descriptor the caller owns.
        fn without_administrators(descriptor: PSD) -> Result<bool, HwError> {
            /// Waiting and releasing: `SYNCHRONIZE | MUTEX_MODIFY_STATE`.
            const WAIT_AND_RELEASE: u32 = 0x0010_0001;
            let failed = |what: &str, error: windows::core::Error| {
                HwError::Access(format!("{what}: {error}"))
            };

            let mut administrators = [0_u8; SECURITY_MAX_SID_SIZE as usize];
            let mut size = SECURITY_MAX_SID_SIZE;
            // SAFETY: the buffer is as large as any SID and outlives every use
            // of the pointer into it below.
            unsafe {
                CreateWellKnownSid(
                    WinBuiltinAdministratorsSid,
                    None,
                    Some(PSID(administrators.as_mut_ptr().cast())),
                    &raw mut size,
                )
            }
            .map_err(|error| failed("the administrators' SID", error))?;

            // SAFETY: takes nothing; the pseudo handle needs no closing.
            let process = unsafe { GetCurrentProcess() };
            let mut own = HANDLE::default();
            // SAFETY: the process handle is valid for the call and the out
            // pointer a local; the token handle is closed below.
            unsafe { OpenProcessToken(process, TOKEN_DUPLICATE | TOKEN_QUERY, &raw mut own) }
                .map_err(|error| failed("this process's token", error))?;
            let disabled = [SID_AND_ATTRIBUTES {
                Sid: PSID(administrators.as_mut_ptr().cast()),
                Attributes: 0,
            }];
            let mut restricted = HANDLE::default();
            // SAFETY: `own` is open with the access the call needs, the list
            // and the SID it points into outlive it, and the new handle is
            // closed below.
            let made = unsafe {
                CreateRestrictedToken(
                    own,
                    DISABLE_MAX_PRIVILEGE,
                    Some(&disabled),
                    None,
                    None,
                    &raw mut restricted,
                )
            };
            // SAFETY: owned here, closed once.
            let _ = unsafe { CloseHandle(own) };
            made.map_err(|error| failed("the token without the administrators", error))?;

            let mut impersonating = HANDLE::default();
            // SAFETY: `restricted` was just made with every right on itself;
            // the copy is closed below.
            let copied = unsafe {
                DuplicateToken(restricted, SecurityImpersonation, &raw mut impersonating)
            };
            // SAFETY: owned here, closed once.
            let _ = unsafe { CloseHandle(restricted) };
            copied.map_err(|error| failed("the impersonation token", error))?;

            // What the generic rights mean for a mutex: read is
            // `READ_CONTROL | MUTANT_QUERY_STATE`, write `READ_CONTROL`,
            // execute `READ_CONTROL | SYNCHRONIZE`, all `MUTEX_ALL_ACCESS`
            // (Microsoft Learn, "Synchronization Object Security and Access
            // Rights"). The access asked for holds no generic right, so the
            // mapping only has to be valid.
            let mapping = GENERIC_MAPPING {
                GenericRead: 0x0002_0001,
                GenericWrite: 0x0002_0000,
                GenericExecute: 0x0012_0000,
                GenericAll: 0x001F_0001,
            };
            let mut privileges = PRIVILEGE_SET::default();
            let mut length = u32::try_from(size_of::<PRIVILEGE_SET>()).unwrap_or(0);
            let mut granted = 0_u32;
            let mut allowed = windows::core::BOOL::default();
            // SAFETY: every pointer is to a local that outlives the call, and
            // the descriptor is the caller's until it frees it.
            let checked = unsafe {
                AccessCheck(
                    descriptor,
                    impersonating,
                    WAIT_AND_RELEASE,
                    &raw const mapping,
                    Some(&raw mut privileges),
                    &raw mut length,
                    &raw mut granted,
                    &raw mut allowed,
                )
            };
            // SAFETY: owned here, closed once.
            let _ = unsafe { CloseHandle(impersonating) };
            checked.map_err(|error| failed("the access check", error))?;
            Ok(allowed.as_bool())
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{DEFAULT_TIMEOUT, Duration, Found, HwError, Instant};

    /// Nothing is ever opened outside Windows, so nothing is found.
    pub(super) fn take_found() -> Vec<Found> {
        Vec::new()
    }

    /// Placeholder so the crate builds for tooling on other systems.
    #[derive(Debug)]
    pub struct BusLock {
        /// Always false outside Windows.
        pub was_abandoned: bool,
    }

    impl BusLock {
        /// Always fails outside Windows (ADR-0002).
        pub fn acquire(_timeout: Duration) -> Result<Self, HwError> {
            Err(HwError::Unsupported(
                "the ISA bus exists only on Windows".into(),
            ))
        }

        /// Always fails outside Windows (ADR-0002).
        pub fn acquire_default() -> Result<Self, HwError> {
            Self::acquire(DEFAULT_TIMEOUT)
        }

        /// Always fails outside Windows (ADR-0002).
        ///
        /// Without the pauses: five failures and nearly two seconds of waiting
        /// for a bus that is not there would only make `cargo test` on another
        /// system slower.
        pub fn acquire_patiently() -> Result<Self, HwError> {
            Self::acquire(DEFAULT_TIMEOUT)
        }

        /// Always fails outside Windows (ADR-0002).
        pub fn acquire_until(_deadline: Instant) -> Result<Self, HwError> {
            Self::acquire(DEFAULT_TIMEOUT)
        }

        /// Always fails outside Windows (ADR-0002).
        pub fn acquire_pci_until(_deadline: Instant) -> Result<Self, HwError> {
            Self::acquire_pci(DEFAULT_TIMEOUT)
        }

        /// Always fails outside Windows (ADR-0002).
        pub fn acquire_pci_patiently() -> Result<Self, HwError> {
            Self::acquire_pci(DEFAULT_TIMEOUT)
        }

        /// Always fails outside Windows (ADR-0002).
        pub fn acquire_pci(_timeout: Duration) -> Result<Self, HwError> {
            Err(HwError::Unsupported(
                "PCI access exists only on Windows here".into(),
            ))
        }

        /// Always fails outside Windows (ADR-0002).
        pub fn acquire_smbus(_timeout: Duration) -> Result<Self, HwError> {
            Err(HwError::Unsupported(
                "the SMBus exists only on Windows here".into(),
            ))
        }

        /// Always fails outside Windows (ADR-0002).
        pub fn acquire_smbus_patiently() -> Result<Self, HwError> {
            Self::acquire_smbus(DEFAULT_TIMEOUT)
        }

        /// Always fails outside Windows (ADR-0002).
        pub fn acquire_ec(_timeout: Duration) -> Result<Self, HwError> {
            Err(HwError::Unsupported(
                "the embedded controller exists only on Windows here".into(),
            ))
        }
    }
}

pub use imp::BusLock;

/// A shared lock this process found rather than created (ADR-0220): another
/// process made it, under a list of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The mutex's name.
    pub name: &'static str,
    /// Its access list as SDDL, or `None` where this process may not read it.
    pub list: Option<String>,
}

/// Every lock found rather than created since the last call, each handed over
/// once.
///
/// For the service to say: this crate logs nothing itself (ADR-0001). A lock
/// is opened once per process and its handle kept (ADR-0101), so each name
/// turns up here at most once a run - again only where opening it failed in
/// between and was tried anew.
#[must_use]
pub fn found_rather_than_created() -> Vec<Found> {
    imp::take_found()
}

/// What one of the shared mutexes looked like over a short watch, for the
/// hardware report (ADR-0160; what the example `watch-bus-lock` found out,
/// folded in): how often it was absent, open to everything this process
/// asked, open to waiting and releasing only - another program's narrower
/// descriptor -, or closed even to that.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Watched {
    /// The mutex's name.
    pub name: &'static str,
    /// Samples taken.
    pub samples: u32,
    /// Nobody held a handle: the object did not exist.
    pub absent: u32,
    /// It existed and granted `MUTEX_ALL_ACCESS`.
    pub all_access: u32,
    /// It existed, refused `MUTEX_ALL_ACCESS` and allowed waiting and
    /// releasing - the case the lock is opened with `USE_ONLY` for.
    pub use_only: u32,
    /// It existed and refused even waiting.
    pub closed: u32,
    /// The first answer that was none of these, kept verbatim.
    pub unexpected: Option<String>,
}

/// Watches the ISA and the PCI bus mutex for `samples` samples `every`
/// apart, **only opening them** - never creating one and never waiting on
/// one. Creating would answer the question by deciding the object's
/// descriptor; waiting would hold every other process off the bus.
///
/// Meant to run before this process has taken either lock: once it has, it
/// keeps its own handle for as long as it runs (ADR-0101), and every sample
/// would find its own object.
#[must_use]
pub fn watch(samples: u32, every: Duration) -> Vec<Watched> {
    [ISA_BUS_MUTEX, PCI_BUS_MUTEX]
        .into_iter()
        .map(|name| {
            let mut found = Watched {
                name,
                samples,
                absent: 0,
                all_access: 0,
                use_only: 0,
                closed: 0,
                unexpected: None,
            };
            for sample in 0..samples {
                if sample > 0 {
                    std::thread::sleep(every);
                }
                match observe::once(name) {
                    observe::Seen::Absent => found.absent += 1,
                    observe::Seen::AllAccess => found.all_access += 1,
                    observe::Seen::UseOnly => found.use_only += 1,
                    observe::Seen::Closed => found.closed += 1,
                    observe::Seen::Unexpected(message) => {
                        found.unexpected.get_or_insert(message);
                    }
                }
            }
            found
        })
        .collect()
}

#[cfg(windows)]
mod observe {
    use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND};
    use windows::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_ACCESS_RIGHTS};
    use windows::core::HSTRING;

    /// Everything `CreateMutexW` asks for of an object that exists.
    const MUTEX_ALL_ACCESS: u32 = 0x001F_0001;
    /// Waiting and releasing: `SYNCHRONIZE | MUTEX_MODIFY_STATE`.
    const WAIT_AND_RELEASE: u32 = 0x0010_0001;

    /// What one look found.
    pub(super) enum Seen {
        Absent,
        AllAccess,
        UseOnly,
        Closed,
        Unexpected(String),
    }

    /// What one open with these rights answered.
    enum Opened {
        Yes,
        Absent,
        Denied,
        Failed(String),
    }

    fn open(name: &HSTRING, rights: u32) -> Opened {
        // SAFETY: the name is a null terminated wide string that outlives
        // the call; a handle returned is closed at once and nowhere else.
        match unsafe { OpenMutexW(SYNCHRONIZATION_ACCESS_RIGHTS(rights), false, name) } {
            Ok(handle) => {
                // SAFETY: the handle was just opened here and is closed once.
                let _ = unsafe { CloseHandle(handle) };
                Opened::Yes
            }
            Err(error) if error.code() == ERROR_FILE_NOT_FOUND.to_hresult() => Opened::Absent,
            Err(error) if error.code() == ERROR_ACCESS_DENIED.to_hresult() => Opened::Denied,
            Err(error) => Opened::Failed(error.to_string()),
        }
    }

    /// One look: everything first, then waiting and releasing alone.
    pub(super) fn once(name: &str) -> Seen {
        let name = HSTRING::from(name);
        match open(&name, MUTEX_ALL_ACCESS) {
            Opened::Yes => Seen::AllAccess,
            Opened::Absent => Seen::Absent,
            Opened::Failed(message) => Seen::Unexpected(message),
            Opened::Denied => match open(&name, WAIT_AND_RELEASE) {
                Opened::Yes => Seen::UseOnly,
                Opened::Denied => Seen::Closed,
                // Gone between the two calls: it was there a moment ago.
                Opened::Absent => Seen::Absent,
                Opened::Failed(message) => Seen::Unexpected(message),
            },
        }
    }
}

#[cfg(not(windows))]
mod observe {
    /// What one look found.
    pub(super) enum Seen {
        Absent,
        AllAccess,
        UseOnly,
        Closed,
        Unexpected(String),
    }

    /// No such object outside Windows (ADR-0002).
    pub(super) fn once(_name: &str) -> Seen {
        Seen::Absent
    }
}

/// How hard the ISA bus lock is fought for, by a path that names it.
///
/// One value rather than a flag, because there are three answers and not two:
/// the control loop's single attempt, the patience of a step that
/// happens once ([`BusLock::acquire_patiently`]), and the deadline of a caller
/// that knows how long it has ([`BusLock::acquire_until`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wait {
    /// One attempt of [`DEFAULT_TIMEOUT`].
    Once,
    /// Again while another process holds it, for under two seconds in all.
    Patiently,
    /// Until this moment, and not past it.
    Until(Instant),
}

impl Wait {
    /// Takes the ISA bus lock the way this says.
    ///
    /// # Errors
    ///
    /// What the way of waiting gives up with: [`BusLock::acquire_default`],
    /// [`BusLock::acquire_patiently`] or [`BusLock::acquire_until`].
    pub fn take(self) -> Result<BusLock, HwError> {
        match self {
            Self::Once => BusLock::acquire_default(),
            Self::Patiently => BusLock::acquire_patiently(),
            Self::Until(deadline) => BusLock::acquire_until(deadline),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both mutexes are watched, and every sample is counted once or kept
    /// as the one unexpected answer.
    #[test]
    fn the_watch_counts_every_sample_and_takes_nothing() {
        let found = watch(3, Duration::ZERO);
        let names: Vec<&str> = found.iter().map(|one| one.name).collect();
        assert_eq!(names, [ISA_BUS_MUTEX, PCI_BUS_MUTEX]);
        for one in &found {
            let counted = one.absent + one.all_access + one.use_only + one.closed;
            assert!(counted <= one.samples, "{one:?}");
            assert!(
                counted == one.samples || one.unexpected.is_some(),
                "a sample neither counted nor kept: {one:?}"
            );
        }
    }

    /// A mutex of this test's own, for the tests that hold one for a while.
    ///
    /// The waiting below is the same code as on the shared bus; only the name
    /// differs. Held under the shared name, each of those tests stalled every
    /// process on the machine that reads the bus for up to a second, and
    /// skipped itself without a word while one of them had the bus. The shared name
    /// itself is taken, briefly, by `lock_can_be_taken_and_released_twice`.
    #[cfg(windows)]
    fn own_mutex(what: &str) -> &'static str {
        Box::leak(
            format!(r"Local\HardwareCockpit-test-{what}-{}", std::process::id()).into_boxed_str(),
        )
    }

    /// The SMBus lock is the name both PawnIO SMBus modules ask for, as user
    /// mode spells it (`SmbusI801.p`, line 800), beside the other two and
    /// apart from them (ADR-0180).
    #[test]
    fn the_smbus_lock_is_the_one_the_modules_ask_for() {
        assert_eq!(SMBUS_MUTEX, r"Global\Access_SMBUS.HTP.Method");
        assert_ne!(SMBUS_MUTEX, ISA_BUS_MUTEX);
        assert_ne!(SMBUS_MUTEX, PCI_BUS_MUTEX);
    }

    /// The EC's lock is the convention's name, as the template takes it and
    /// the PawnIO module asks for it (`LpcACPIEC.p`, line 33), apart from
    /// the other three (ADR-0181).
    #[test]
    fn the_ec_lock_is_the_one_the_module_asks_for() {
        assert_eq!(EC_MUTEX, r"Global\Access_EC");
        for other in [ISA_BUS_MUTEX, PCI_BUS_MUTEX, SMBUS_MUTEX] {
            assert_ne!(EC_MUTEX, other);
        }
    }

    #[test]
    #[cfg(windows)]
    fn lock_can_be_taken_and_released_twice() {
        // Taking a named mutex needs no administrator rights and touches no
        // hardware; it only proves that acquire and release pair up. A mutex
        // of its own, as every other test here: the real bus lock is held by
        // whatever process reads the hardware beside the tests, and a test on it
        // passed or failed by that.
        let name = own_mutex("twice");
        let lock = BusLock::acquire_named(name, Duration::from_millis(500)).expect("first");
        drop(lock);

        let second = BusLock::acquire_named(name, Duration::from_millis(500));
        assert!(second.is_ok(), "lock was not released properly");
    }

    /// A release refused while the thread is already unwinding is let go: a
    /// second panic inside a drop would end the process, and the first
    /// panic's message with it.
    #[test]
    #[cfg(windows)]
    fn a_release_refused_while_unwinding_does_not_panic_again() {
        let mutex = own_mutex("unwinding");
        let unwound = std::panic::catch_unwind(|| {
            let _guard = imp::testing::not_taken(mutex).expect("a handle to the mutex");
            panic!("the first panic");
        });
        let message = unwound.expect_err("the closure panicked");
        assert_eq!(
            message.downcast_ref::<&str>(),
            Some(&"the first panic"),
            "the first panic is the one that arrives"
        );
    }

    /// Outside an unwind the refused release is still said: a guard released
    /// on a thread that does not own the lock is the broken rule the check is
    /// there to find.
    #[test]
    #[cfg(all(windows, debug_assertions))]
    fn a_release_refused_outside_an_unwind_is_still_said() {
        let mutex = own_mutex("refused");
        let guard = imp::testing::not_taken(mutex).expect("a handle to the mutex");
        let dropped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(guard)));
        assert!(dropped.is_err(), "the refused release was not said");
    }

    /// Waiting out a holder of the bus that keeps it longer than one
    /// attempt.
    ///
    /// The held time is deliberately longer than [`DEFAULT_TIMEOUT`], so a
    /// single attempt could not succeed. That is the whole claim: this waits
    /// where `acquire_default` gives up, and startup no longer loses the
    /// motherboard because another process was mid-update.
    #[test]
    #[cfg(windows)]
    fn a_patient_lock_waits_out_a_holder_that_one_attempt_would_miss() {
        let mutex = own_mutex("patient");
        let held = BusLock::acquire_named(mutex, DEFAULT_TIMEOUT).expect("its own mutex");

        // A handle of its own on another thread: a named mutex belongs to the
        // thread that took it, so this really does wait for the one above.
        let waiting = std::thread::spawn(move || BusLock::patiently(mutex).is_ok());

        // Longer than one attempt, far shorter than the patient budget - so
        // the second or third attempt gets it.
        std::thread::sleep(DEFAULT_TIMEOUT + Duration::from_millis(100));
        drop(held);

        assert!(
            waiting.join().expect("the waiting thread"),
            "a patient acquire gave up on a holder it had time for"
        );
    }

    /// A deadline is kept, and what is said at it is that somebody
    /// else holds the bus - not a failed register access, which it was not.
    #[test]
    #[cfg(windows)]
    fn a_deadline_ends_the_wait_and_names_the_busy_bus() {
        let mutex = own_mutex("deadline");
        let held = BusLock::acquire_named(mutex, DEFAULT_TIMEOUT).expect("its own mutex");

        let waiting = std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_millis(300);
            let refused = BusLock::acquire_named_until(mutex, deadline);
            (refused.map(|_| ()), Instant::now() >= deadline)
        });
        let (refused, kept) = waiting.join().expect("the waiting thread");
        drop(held);

        assert!(kept, "it waited until the deadline");
        assert!(
            matches!(refused, Err(HwError::BusBusy { waited_ms, .. }) if waited_ms >= 300),
            "{refused:?}"
        );
    }

    /// ADR-0101, the half that actually fixes it: the object stays.
    ///
    /// Before this, the handle was closed with the guard, so when nobody else
    /// held one the kernel object was destroyed - measured at 94.6 % of the
    /// time on a machine reading once a second - and whoever created it next
    /// decided its security descriptor. That is how HardwareCockpit's own service and
    /// its own tools shut each other out of one read in twenty.
    ///
    /// The test asks the question from outside: after the guard is gone, can
    /// the object still be opened? Only a kept handle makes that true. Asked
    /// with `READ_CONTROL`, which the owner always has: waiting is granted
    /// to SYSTEM and the administrators alone (ADR-0220), and a test run
    /// without elevation is neither.
    #[test]
    #[cfg(windows)]
    fn the_object_outlives_the_guard_that_took_it() {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_ACCESS_RIGHTS};
        use windows::core::PCWSTR;

        /// The right to read a security descriptor.
        const READ_CONTROL: SYNCHRONIZATION_ACCESS_RIGHTS =
            SYNCHRONIZATION_ACCESS_RIGHTS(0x0002_0000);

        let mutex = own_mutex("outlives");
        let name: Vec<u16> = mutex.encode_utf16().chain(std::iter::once(0)).collect();

        let held = BusLock::acquire_named(mutex, DEFAULT_TIMEOUT).expect("its own mutex");
        drop(held);

        // SAFETY: the name is null terminated and outlives the call; the
        // handle, where one comes back, is closed on the next lines.
        let found = unsafe { OpenMutexW(READ_CONTROL, false, PCWSTR(name.as_ptr())) };
        let opened = found.expect("the object must still be there after the guard is dropped");
        // SAFETY: owned here, closed once.
        let _ = unsafe { CloseHandle(opened) };
    }

    /// Created once means the handle too, not only the object.
    ///
    /// Without the cache the object would still stay - nothing closes a handle
    /// any more - so the test above would pass while every acquisition opened
    /// one more handle and kept it. At one read a second that is 86 400 a day
    /// in a service meant to run for weeks, which is a different bug and not a
    /// smaller one.
    #[test]
    #[cfg(windows)]
    fn the_handle_is_made_once_and_handed_out_again() {
        let mutex = own_mutex("once");
        assert!(
            imp::testing::same_handle_twice(mutex).expect("its own mutex"),
            "a second acquisition must hand back the first handle, not open another"
        );
    }

    /// The fallback, against an object made as narrow as the measured one.
    ///
    /// The test plays the other program: it creates the object first, granting
    /// only what using it needs and not `MUTEX_ALL_ACCESS`. `CreateMutexW` is
    /// then refused - that is the 0x80070005 from the test machine - and the
    /// lock has to be taken through `OpenMutexW` instead.
    #[test]
    #[cfg(windows)]
    fn a_lock_another_program_made_narrow_is_still_taken() {
        let mutex = own_mutex("narrow");
        let _theirs = imp::testing::make_with(mutex, "D:(A;;0x00100001;;;WD)")
            .expect("a narrow object created here");

        let taken = BusLock::acquire_named(mutex, DEFAULT_TIMEOUT);
        assert!(
            taken.is_ok(),
            "a narrow neighbour must be joined, not reported: {taken:?}"
        );
    }

    /// And where even waiting is refused, it says so by name.
    ///
    /// This is the state the test machine was in - 150 of 150 samples refused
    /// even `SYNCHRONIZE` - and the one the fallback cannot save. What matters
    /// then is that the sentence is right: nobody is *holding* the bus, the
    /// lock itself is shut, and no amount of waiting will change it.
    #[test]
    #[cfg(windows)]
    fn a_lock_that_shuts_us_out_is_refused_by_name() {
        let mutex = own_mutex("shut");
        // An empty DACL grants nothing to anybody.
        let _theirs = imp::testing::make_with(mutex, "D:").expect("a shut object created here");

        let taken = BusLock::acquire_named(mutex, DEFAULT_TIMEOUT);
        assert!(
            matches!(taken, Err(HwError::BusRefused { mutex: named }) if named == mutex),
            "expected BusRefused, got {taken:?}"
        );
    }

    /// What this code creates is SYSTEM's and the administrators' and
    /// nobody else's (ADR-0220), read back off the object.
    ///
    /// Not off the constant, which would only say that the string is the
    /// string. This opens the kernel object and asks Windows what it ended up
    /// granting - and then asks Windows whether a token without the
    /// administrators' group may wait on it. That is the process ADR-0220 is
    /// about: one that takes the lock without elevation and never lets go.
    #[test]
    #[cfg(windows)]
    fn what_we_create_refuses_a_token_without_the_administrators() {
        let mutex = own_mutex("descriptor");
        let held = BusLock::acquire_named(mutex, DEFAULT_TIMEOUT).expect("its own mutex");
        drop(held);

        let sddl = imp::testing::descriptor_of(mutex).expect("the object's own descriptor");
        let entries: Vec<&str> = sddl.trim_start_matches("D:").split_inclusive(')').collect();
        assert_eq!(
            entries,
            ["(A;;0x1f0001;;;SY)", "(A;;0x1f0001;;;BA)"],
            "SYSTEM and the administrators all of it, nobody else anything: {sddl}"
        );

        let may = imp::testing::a_token_without_the_administrators_may_wait(mutex)
            .expect("the access check");
        assert!(!may, "a token without the administrators may wait: {sddl}");
    }

    /// The check above can say yes: against the list ADR-0101 gave the
    /// locks, with waiting and releasing for everyone, the same token is let
    /// in. Without this, a check that refused everything would pass it.
    #[test]
    #[cfg(windows)]
    fn the_check_lets_the_same_token_in_where_everyone_may_wait() {
        let mutex = own_mutex("everyone");
        let _theirs = imp::testing::make_with(
            mutex,
            "D:(A;;0x001F0001;;;SY)(A;;0x001F0001;;;BA)(A;;0x00100001;;;WD)",
        )
        .expect("an object with the earlier list");

        let may = imp::testing::a_token_without_the_administrators_may_wait(mutex)
            .expect("the access check");
        assert!(may, "everyone may wait on this one");
    }

    /// A lock another process made is noted once, with the list it was
    /// found with (ADR-0220) - one wide enough to be created over,
    /// and one so narrow that it has to be opened instead. The one test that
    /// takes the notes: two tests taking them beside each other would take
    /// each other's.
    #[test]
    #[cfg(windows)]
    fn a_lock_found_rather_than_created_is_noted_once_with_its_list() {
        let wide = own_mutex("found-wide");
        let narrow = own_mutex("found-narrow");
        let ours = own_mutex("found-ours");
        let _wide = imp::testing::make_with(wide, "D:(A;;0x001F0001;;;WD)")
            .expect("a wide object created here");
        let _narrow = imp::testing::make_with(narrow, "D:(A;;0x00100001;;;WD)")
            .expect("a narrow object created here");

        for mutex in [wide, narrow, ours] {
            drop(BusLock::acquire_named(mutex, DEFAULT_TIMEOUT).expect("taken"));
        }
        let found = found_rather_than_created();
        let list_of = |mutex: &str| -> Vec<Option<String>> {
            found
                .iter()
                .filter(|one| one.name == mutex)
                .map(|one| one.list.clone())
                .collect()
        };

        assert_eq!(
            list_of(wide),
            [Some("D:(A;;0x1f0001;;;WD)".to_owned())],
            "{found:?}"
        );
        assert_eq!(
            list_of(narrow),
            [Some("D:(A;;0x100001;;;WD)".to_owned())],
            "{found:?}"
        );
        assert!(list_of(ours).is_empty(), "made here, not found: {found:?}");

        // Taken again: the handle is kept, nothing is opened, nothing noted.
        drop(BusLock::acquire_named(wide, DEFAULT_TIMEOUT).expect("taken again"));
        assert!(
            found_rather_than_created()
                .iter()
                .all(|one| one.name != wide),
            "noted twice"
        );
    }

    /// And a holder that lets go before the deadline is waited out.
    #[test]
    #[cfg(windows)]
    fn a_deadline_waits_out_a_holder_that_lets_go_in_time() {
        let mutex = own_mutex("in-time");
        let held = BusLock::acquire_named(mutex, DEFAULT_TIMEOUT).expect("its own mutex");
        let waiting = std::thread::spawn(move || {
            BusLock::acquire_named_until(mutex, Instant::now() + Duration::from_secs(2)).is_ok()
        });

        std::thread::sleep(DEFAULT_TIMEOUT + Duration::from_millis(100));
        drop(held);

        assert!(waiting.join().expect("the waiting thread"));
    }
}
