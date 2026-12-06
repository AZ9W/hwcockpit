// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The named pipe the service is reached through (ADR-0006).
//!
//! Only the transport lives here. What travels over it is
//! `hwcockpit-ipc`'s business, and that crate stays platform neutral because
//! this one exists (ADR-0012).
//!
//! # What makes it safe to listen on
//!
//! - An access control list of its own: SYSTEM and administrators in full,
//!   the interactive users enough to talk (`PIPE_SDDL`) - not every
//!   authenticated account: a service, a batch job or a network logon is not
//!   let in. Not the default, which would inherit whatever the process token
//!   happens to grant.
//! - `FILE_FLAG_FIRST_PIPE_INSTANCE`, so a pipe of this name that already
//!   exists is a visible failure rather than a quiet second server behind
//!   someone else's (threat T3 in the security model) - on the first
//!   instance, and on every one made while none of the listener's own is
//!   open.
//! - `PIPE_REJECT_REMOTE_CLIENTS`, so the name cannot be reached over the
//!   network.
//! - Identity by impersonation at identification level, with the return value
//!   checked. A failed impersonation that went unnoticed would run the request
//!   as SYSTEM.
//! - The client's process id is never used to decide anything. It can be
//!   reused, and the answer would be about a process rather than a person.
//!
//! # Overlapped reads rather than polling
//!
//! Each connection is one thread, and it sleeps rather than looks. It used to
//! look: ask whether anything had arrived, handle it, ask again, twenty
//! milliseconds later. That is fifty wakeups a second per connected client
//! whether or not anything is happening - measured, by a program whose job is
//! to report what a machine does while idle.
//!
//! The argument for looking was that a connection has to notice a stop and a
//! new sensor frame as well, and a blocking read notices neither. The answer
//! is to make those handles too: `FILE_FLAG_OVERLAPPED` turns the read into
//! something the kernel signals, `Stopping` has carried an event since
//! ADR-0060, and the board sets one when it publishes a cycle. All three go to
//! `WaitForMultipleObjects` and the thread costs nothing until one of them
//! happens.
//!
//! What overlapped I/O asks in return is that the buffer and the `OVERLAPPED`
//! stay where the kernel left its pointers. They live in a box the connection
//! owns, and [`PipeConnection::drop`] cancels the read and waits for the
//! kernel to be finished with them before any of it is freed. A buffer
//! released early is the way this goes wrong, and it goes wrong somewhere
//! else, much later.
//!
//! **A client's handle is not overlapped.** The command line and the interface
//! connect with an ordinary handle and read by asking, because they are
//! platform-neutral code above this and have nothing to wait on. They pace
//! themselves with `hwcockpit_ipc::Backoff`, which is also what the
//! service falls back to where an event could not be created at all.
//!
//! The difference is not cosmetic: `ReadFile` on an overlapped handle without
//! an `OVERLAPPED` is undefined, and undefined here means it appears to work.
//! [`PipeConnection::read_available`] therefore asks the connection which kind
//! it is rather than leaving the choice to whoever holds it.

use std::time::Duration;

use crate::PlatformError;

/// Who is on the other end.
///
/// Facts rather than permissions: what they mean is the service's decision
/// (`docs/02-architecture/security-model.md`, 3.2), and this crate has no
/// business knowing the protocol's names for them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientIdentity {
    /// The account, as `DOMAIN\user`.
    pub user: String,
    /// Whether the client is a member of the local administrators group,
    /// including through a token that UAC has filtered.
    pub administrator: bool,
    /// Whether the client's token is elevated.
    pub elevated: bool,
    /// The SIDs the client's token stands for, as text (`S-1-5-…`): its
    /// account's first, then every group enabled in it - for the operators
    /// a configuration names (ADR-0006). Empty where they could not be read:
    /// fewer rights rather than more.
    pub sids: Vec<String>,
}

/// Largest read this asks for in one go.
///
/// Bigger messages arrive in several reads; the decoder puts them together.
const READ_CHUNK: usize = 16 * 1024;

/// What a client is granted, and what it asks for: the same bits.
///
/// Spelled out rather than taken from `GENERIC_READ | FILE_GENERIC_WRITE`,
/// because that pair carries one bit too many. For a pipe,
/// `FILE_APPEND_DATA` and `FILE_CREATE_PIPE_INSTANCE` are the same value,
/// `0x4` - so granting generic write to a user lets that user create another
/// server instance of this name. ADR-0006 says in as many words that this
/// right is not granted.
///
/// What is left is what talking needs and nothing else:
///
/// | bit | right | why |
/// |---|---|---|
/// | `0x000001` | `FILE_READ_DATA` | read the answers |
/// | `0x000002` | `FILE_WRITE_DATA` | send the requests |
/// | `0x000080` | `FILE_READ_ATTRIBUTES` | ask the handle about the pipe |
/// | `0x100000` | `SYNCHRONIZE` | wait on the handle |
///
/// Not `FILE_WRITE_ATTRIBUTES`: nothing here calls
/// `SetNamedPipeHandleState` - both ends are byte mode from the start
/// (`CreateNamedPipeW` below) - and a right nobody uses is a right nobody
/// should hold.
const CLIENT_ACCESS: u32 = 0x0010_0083;

/// The access control list the pipe is created with.
///
/// `D:P` protects it from inheriting anything. SYSTEM (`SY`) and the built-in
/// administrators (`BA`) get everything; interactive users (`IU`) get
/// [`CLIENT_ACCESS`] and no more.
///
/// **Interactive users, not authenticated ones.** ADR-0006 grants reading to
/// "alle interaktiv angemeldeten Benutzer", and `AU` is wider than that: it
/// holds every account that authenticated somehow, a service account among
/// them. Network logons are refused at the transport as well, by
/// `PIPE_REJECT_REMOTE_CLIENTS`.
///
/// What an ordinary user may then ask the service for is decided per request,
/// never by this list.
const PIPE_SDDL: &str = "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x00100083;;;IU)";

/// Who is answering on the other end of a pipe.
///
/// ADR-0006 and ADR-0012 both promise that a client checks the server is the
/// registered service, and neither client did. Whoever holds the pipe otherwise
/// shows the window invented readings and an invented state, reads imported
/// configurations, and can acknowledge a command from the elevated command line
/// without carrying it out. It is no way to gain rights - a client only ever
/// grants the identification level - but it is a way to be lied to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerTrust {
    /// The server process is the registered service.
    Service,
    /// It is some other process. The pipe is not the service's.
    Other {
        /// The process that answered.
        server: u32,
        /// The process the service runs in.
        service: u32,
        /// The Windows session the process that answered runs in - outside
        /// session 0 where `server` and `service` are the same number. Carried
        /// so that the window's log can say which of the two it was (decided on
        /// 2026-11-15).
        session: u32,
    },
    /// The service is not installed, or is not running, so there is nothing to
    /// compare against - and something is nonetheless answering on its name.
    Unverifiable,
}

impl ServerTrust {
    /// Whether a client may go on talking.
    ///
    /// The policy, in one place, because two clients that each decide for
    /// themselves end up deciding differently.
    ///
    /// [`Self::Other`] is refused always: a process that is not the service is
    /// not the service.
    ///
    /// [`Self::Unverifiable`] is refused in a release build and allowed in a
    /// debug one, and that is not laziness. `hwcockpitd --console` runs the
    /// service as an ordinary process - it is the development workflow AGENTS.md
    /// documents, next to `hwcockpit status` - and then there is no registered
    /// service to compare against and never will be. A check that made that
    /// workflow impossible would be turned off wholesale by whoever needed it,
    /// which is worse than this. A shipped build permits nothing.
    #[must_use]
    pub fn accepted(self) -> bool {
        match self {
            Self::Service => true,
            Self::Other { .. } => false,
            Self::Unverifiable => cfg!(debug_assertions),
        }
    }
}

/// Who answers, as a line of a log says it - English, for a bug report.
impl std::fmt::Display for ServerTrust {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Service => formatter.write_str("the registered service answers"),
            Self::Other {
                server,
                service,
                session,
            } => write!(
                formatter,
                "process {server} in session {session} answers, and the service runs as process {service}"
            ),
            Self::Unverifiable => formatter.write_str(
                "a process answers, and the service is not installed or not running to compare it with",
            ),
        }
    }
}

/// Which process is serving this pipe, and whether it is the service.
///
/// Asked after the connection is open, because that is the handle that knows.
///
/// # Errors
///
/// [`PlatformError::Call`] when the connection names no server process or no
/// server session, or the service control manager cannot be asked which
/// process the service runs in (see [`crate::registration::process_id`]).
#[cfg(windows)]
pub fn server_trust(
    connection: &PipeConnection,
    service: &str,
) -> Result<ServerTrust, PlatformError> {
    let (server, session) = server_of(connection)?;
    Ok(trust_of(
        server,
        session,
        crate::registration::process_id(service)?,
    ))
}

/// The process serving this connection's pipe, and the Windows session it
/// runs in.
#[cfg(windows)]
fn server_of(connection: &PipeConnection) -> Result<(u32, u32), PlatformError> {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Pipes::{GetNamedPipeServerProcessId, GetNamedPipeServerSessionId};

    let mut server = 0u32;
    // SAFETY: the handle is this connection's, still open, and the out
    // parameter is a local that outlives the call.
    unsafe { GetNamedPipeServerProcessId(HANDLE(connection.handle as *mut _), &raw mut server) }
        .map_err(|error| PlatformError::Call {
            call: "GetNamedPipeServerProcessId",
            source: std::io::Error::from(error),
        })?;

    let mut session = 0u32;
    // SAFETY: as above.
    unsafe { GetNamedPipeServerSessionId(HANDLE(connection.handle as *mut _), &raw mut session) }
        .map_err(|error| PlatformError::Call {
        call: "GetNamedPipeServerSessionId",
        source: std::io::Error::from(error),
    })?;
    Ok((server, session))
}

/// The Windows session every service runs in.
#[cfg(windows)]
const SERVICES_SESSION: u32 = 0;

/// What a server process and its session say about whether it is the
/// service, given the process the service control manager names - `None`
/// where the service is not installed or not running.
///
/// The process alone used to decide it. The session is asked as well: a service
/// always runs in session 0, and a standard user cannot start a process there,
/// so a server outside it is not the service, whatever its process number says.
/// Such a server is [`ServerTrust::Other`], which a client refuses. A service
/// that is not running is [`ServerTrust::Unverifiable`] in whatever session the
/// server runs, as before: `hwcockpitd --console` in a debug build serves from
/// the session of whoever started it.
#[cfg(windows)]
fn trust_of(server: u32, session: u32, service: Option<u32>) -> ServerTrust {
    match service {
        Some(expected) if expected == server && session == SERVICES_SESSION => ServerTrust::Service,
        Some(expected) => ServerTrust::Other {
            server,
            service: expected,
            session,
        },
        None => ServerTrust::Unverifiable,
    }
}

/// Nothing to ask where there are no named pipes.
#[cfg(not(windows))]
pub fn server_trust(
    _connection: &PipeConnection,
    _service: &str,
) -> Result<ServerTrust, PlatformError> {
    Ok(ServerTrust::Unverifiable)
}

/// How many instances of the pipe wait for a client at once (ADR-0264).
///
/// One used to, and a program that connected and closed in a loop kept it busy:
/// a window that asked meanwhile found the pipe busy, waited two seconds, tried
/// once more and said the service could not be reached. With two, a client that
/// comes while the other instance is being taken finds this one listening.
pub const LISTENING: usize = 2;

/// A listening pipe.
///
/// It keeps [`LISTENING`] instances waiting, and each
/// [`PipeListener::accept`] waits for a client on any of them, which is how
/// a named pipe server serves more than one connection.
#[derive(Debug)]
pub struct PipeListener {
    name: Vec<u16>,
    /// One share per instance this listener has handed out and that is still
    /// open: every [`PipeConnection`] it accepts carries a clone, and lets go
    /// of it once its handle is closed.
    ///
    /// Counted so that an instance made while none of this listener's is
    /// left, none handed out and none waiting, carries
    /// `FILE_FLAG_FIRST_PIPE_INSTANCE` again. With an instance of its own
    /// still open the flag would refuse the new one, so it can only be set
    /// where there is none - and that is not only the very first: after a
    /// failed creation the name may stand free, and an instance made then
    /// without the flag would quietly join a pipe somebody else created in
    /// the gap, with their list (threat T3). Only this listener's own thread
    /// adds a share, so a count of none stays none until it creates one.
    served: std::sync::Arc<()>,
    /// How many instances may exist at once.
    instances: u32,
    /// The instances created and not yet handed out, as raw handles:
    /// [`LISTENING`] of them, made one after the other with the same list and
    /// flags (ADR-0264).
    ///
    /// There is always one while the listener lives - the next made before a
    /// connected one is handed out, and again at once after a failed connect -
    /// so the name never stands free for somebody else to take with a list
    /// of their own. One that cannot be made is made at the next
    /// [`PipeListener::accept`]. Where none is left, the name may stand free
    /// until the next attempt, which then claims it with
    /// `FILE_FLAG_FIRST_PIPE_INSTANCE` unless a connection is still open
    /// (`served`).
    waiting: Vec<isize>,
    /// The access control list each instance is created with: [`PIPE_SDDL`],
    /// except in the tests of this module (see `for_tests`).
    sddl: &'static str,
}

/// One connected client.
pub struct PipeConnection {
    handle: isize,
    /// The read that has been handed to the kernel and not yet come back.
    ///
    /// On the heap because the kernel keeps a pointer to it: the `OVERLAPPED`
    /// and the buffer inside must not move between issuing the read and its
    /// completion, and `PipeConnection` itself is moved to the thread that
    /// serves the connection. `None` on a connection nobody has read from
    /// yet, and outside Windows, where there is no such thing.
    ///
    /// A [`Lent`] and not a `Box`: a `Box` claims its contents for itself
    /// alone, as a `&mut` does, while the kernel writes into them. Reached only
    /// through `&Pending`, whose kernel-written fields are `UnsafeCell`, and
    /// freed in `Drop` once the kernel has let go of it.
    #[cfg(windows)]
    reading: Option<Lent<Pending>>,
    /// Whether this handle was opened for overlapped work.
    ///
    /// The service's are and a client's are not, and the difference is not
    /// cosmetic: `ReadFile` on an overlapped handle **without** an
    /// `OVERLAPPED` is undefined, and undefined here means it appears to work.
    /// [`PipeConnection::read_available`] asks this rather than leaving the
    /// choice to whoever holds the value.
    #[cfg(windows)]
    overlapped: bool,
    /// Whether a write was given up on because the client did not read. Then
    /// the flush on the way out is skipped: it would wait for the same client,
    /// for as long as it likes.
    #[cfg(windows)]
    stalled: std::sync::atomic::AtomicBool,
    /// The listener's share for an instance it handed out (`served` on
    /// [`PipeListener`]), `None` on a client's handle. Dropped after `Drop` has
    /// closed the handle, so the count never says "none" while one of the
    /// listener's instances is still open. `Drop` also asks it which end this
    /// is: only the server's flushes and disconnects.
    #[cfg(windows)]
    served: Option<std::sync::Arc<()>>,
}

impl std::fmt::Debug for PipeConnection {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PipeConnection")
            .field("handle", &self.handle)
            .finish_non_exhaustive()
    }
}

/// How long a write on the service's side may wait for the client to take the
/// bytes.
///
/// A client that stops reading fills the pipe's buffer, and a write without a
/// deadline then held its connection thread and its account's place for as
/// long as the client lived. Five seconds is five frames of an ordinary cycle:
/// a window that is merely busy has caught up by then. A fifth of a second in
/// the tests, which would otherwise wait the five out.
#[cfg(windows)]
const WRITE_WITHIN: Duration = if cfg!(test) {
    Duration::from_millis(200)
} else {
    Duration::from_secs(5)
};

/// How a wait for bytes ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Waited {
    /// Bytes were appended; this many.
    ///
    /// Zero means the other end closed the pipe, which a pipe reports as a
    /// read of nothing rather than as an error.
    Read(usize),
    /// The handle at this position of the caller's own list is ready.
    Other(usize),
    /// Nothing happened before the time was up.
    Quiet,
}

/// A read the kernel is working on.
///
/// Every field here is the kernel's for as long as [`Pending::in_flight`], and
/// the one rule that keeps this sound is in [`PipeConnection::drop`]: the
/// operation is cancelled and waited out before any of this is freed. A buffer
/// released while the kernel still intends to write into it is the way
/// overlapped I/O goes wrong, and it goes wrong long after the mistake.
///
/// Generic over its event for one reason: the test that runs the buffer's
/// handling under Miri, which cannot create a Windows event, builds one with
/// none (`a_read_buffer_lent_to_the_kernel_stays_where_the_kernel_was_told`).
#[cfg(windows)]
struct Pending<E = crate::waitable::Event> {
    /// Written by the kernel while the read is in flight. Reached only as a raw
    /// pointer out of the cell, never as a reference.
    overlapped: std::cell::UnsafeCell<windows::Win32::System::IO::OVERLAPPED>,
    /// Where the kernel puts the bytes. The same: its contents are reached as
    /// a raw pointer, and read back only once the read has completed.
    buffer: std::cell::UnsafeCell<Vec<u8>>,
    /// Signalled by the kernel when the read is done. Its own event and not
    /// the file handle, because a write may be outstanding at the same time
    /// and the handle cannot tell two operations apart.
    done: E,
    in_flight: std::cell::Cell<bool>,
}

#[cfg(windows)]
impl<E> Pending<E> {
    /// A read not yet handed to the kernel, with a buffer of [`READ_CHUNK`].
    fn new(done: E) -> Self {
        Self {
            overlapped: std::cell::UnsafeCell::new(
                windows::Win32::System::IO::OVERLAPPED::default(),
            ),
            buffer: std::cell::UnsafeCell::new(vec![0u8; READ_CHUNK]),
            done,
            in_flight: std::cell::Cell::new(false),
        }
    }

    /// The buffer, as the kernel is handed it for a read.
    ///
    /// # Safety
    ///
    /// No read may be in flight into the buffer, and nothing may hold a
    /// reference into it while the slice lives. The slice is meant only for
    /// the call that hands the kernel its pointer: the kernel keeps that
    /// pointer until the read completes or is cancelled and waited out, and
    /// the allocation must stay where it is until then.
    #[expect(
        clippy::mut_from_ref,
        reason = "the buffer is behind an `UnsafeCell`, and the caller vouches \
                  that nothing else reaches it while the slice lives"
    )]
    unsafe fn lend(&self) -> &mut [u8] {
        // SAFETY: the caller vouches that no read is in flight and that no
        // other reference into the buffer exists, so this is the only one.
        unsafe { (*self.buffer.get()).as_mut_slice() }
    }

    /// Appends a finished read's bytes to `out`, at most the buffer's length
    /// of them; nothing while the read is still in flight.
    fn take(&self, out: &mut Vec<u8>, read: usize) {
        if self.in_flight.get() {
            return;
        }
        // SAFETY: the read has completed (`in_flight` is clear), so the
        // kernel no longer writes into the buffer, and nothing else holds a
        // reference into it: `lend` hands out a slice only for the call that
        // issues a read.
        let buffer = unsafe { &*self.buffer.get() };
        out.extend_from_slice(buffer.get(..read.min(buffer.len())).unwrap_or_default());
    }
}

/// A heap allocation the kernel may hold pointers into.
///
/// Out of [`Box::into_non_null`] and kept as a pointer, without a `&mut` on
/// the way: a `Box` claims its contents for itself alone, as a `&mut` does,
/// while the kernel writes into them. So it is reached only through shared
/// references, and its kernel-written fields are `UnsafeCell`. Moving a
/// `Lent` moves the pointer and never the allocation, which is what lets a
/// connection go to the thread that serves it with a read queued.
///
/// Dropped without [`Lent::free`] it is leaked, never freed: freeing is the
/// one step that has to wait for the kernel, and only the owner knows how.
#[cfg(windows)]
struct Lent<T>(std::ptr::NonNull<T>);

#[cfg(windows)]
impl<T> Lent<T> {
    /// Puts `value` on the heap, where it stays until [`Lent::free`].
    fn new(value: T) -> Self {
        Self(Box::into_non_null(Box::new(value)))
    }

    /// What it holds.
    fn get(&self) -> &T {
        // SAFETY: the pointer came from `Box::into_non_null` in `new` and is
        // freed only by `free`, which takes `self`, so it is alive for as long
        // as this borrow. A shared reference makes no claim about the fields the
        // kernel writes, which are behind `UnsafeCell`; nothing ever makes a
        // `&mut T`.
        unsafe { self.0.as_ref() }
    }

    /// Frees the allocation.
    ///
    /// # Safety
    ///
    /// Nothing outside Rust may hold a pointer into it any more: every
    /// operation the kernel was handed one for has completed, or has been
    /// cancelled and waited out.
    unsafe fn free(self) {
        // SAFETY: the pointer came from `Box::into_non_null` in `new`, `self`
        // is taken so this frees it once, and the caller vouches that the
        // kernel has let go of it.
        drop(unsafe { Box::from_non_null(self.0) });
    }
}

// SAFETY: the handle is an opaque kernel object that is only ever passed back
// to Windows, and `PipeConnection` owns it exclusively - it is moved to the
// thread that serves the connection and closed there. The pending read is
// owned the same way: allocated by this connection, reached only through it,
// and freed by it, so moving the connection moves its only user.
unsafe impl Send for PipeConnection {}

#[cfg(windows)]
impl PipeListener {
    /// Prepares a listener for `\\.\pipe\<name>`.
    ///
    /// Nothing is created yet: the first instances appear with the first
    /// [`PipeListener::accept`], so a failure to create them is reported
    /// where the service can still react to it. `instances` has to leave room
    /// for the [`LISTENING`] ones and the one being handed out beside every
    /// connection that is open.
    pub fn new(name: &str, instances: u32) -> Self {
        let path = format!(r"\\.\pipe\{name}");
        Self {
            name: path.encode_utf16().chain(std::iter::once(0)).collect(),
            served: std::sync::Arc::new(()),
            instances,
            waiting: Vec::with_capacity(LISTENING),
            sddl: PIPE_SDDL,
        }
    }

    /// The same, with an access control list that also gives the pipe's
    /// owner everything - the right to create further instances among it.
    ///
    /// Only for this module's tests, which run as an ordinary user: the
    /// service's list gives that right to SYSTEM and the administrators alone,
    /// so an unelevated test cannot have two instances at once, which is what
    /// holding the name between connections means, and what two listening means
    /// (ADR-0264). Under the service's list an unelevated listener keeps one
    /// instance listening, as it can.
    #[cfg(test)]
    fn for_tests(name: &str, instances: u32) -> Self {
        let mut listener = Self::new(name, instances);
        listener.sddl = concat!(
            "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x00100083;;;IU)",
            "(A;;GA;;;OW)"
        );
        listener
    }

    /// Waits until a client connects to any of the instances waiting, and
    /// hands its connection out.
    ///
    /// The [`LISTENING`] instances it waits on were created before - by the
    /// call before this one, or by this one where there were fewer - and the
    /// next one is created before a connected one is handed out, so the name is
    /// never without an instance and, where the next can be made, never with
    /// fewer than two listening (ADR-0264). A client on either is noticed at
    /// once: the wait is handed to the kernel for each, and the first to end
    /// ends this one. A client that connected and left again before anybody
    /// looked (`ERROR_NO_DATA`) is not a failure: the instance is cleared and
    /// waited on again. It used to end in an error, a line in the event log and
    /// a backoff of up to thirty seconds with no instance at all.
    ///
    /// # Errors
    ///
    /// [`PlatformError::Call`] when no instance waits and none can be
    /// created - the access list cannot be built, or `CreateNamedPipe`
    /// refuses -, when waiting for a client fails for any reason but one that
    /// came and went, or when the wait cannot be made at all (an event
    /// refused). The instances still waiting stay; one that failed is
    /// replaced before the error is returned, where it can be.
    pub fn accept(&mut self) -> Result<PipeConnection, PlatformError> {
        use windows::Win32::Foundation::{CloseHandle, HANDLE};
        use windows::Win32::System::Pipes::DisconnectNamedPipe;

        loop {
            self.listen()?;
            let (at, connected) = connect_any(&self.waiting)?;
            // Asked rather than indexed: `connect_any` answers with a
            // position in the list it was given, and rule 5 holds even
            // where the answer is obvious.
            let Some(handle) = self.waiting.get(at).copied() else {
                continue;
            };
            match connected {
                Connected::Yes => {
                    self.waiting.retain(|&waiting| waiting != handle);
                    // Counted before the next one is made: with this one
                    // open, the next is not the first (`served`).
                    let connection = PipeConnection {
                        handle,
                        reading: None,
                        overlapped: true,
                        stalled: std::sync::atomic::AtomicBool::new(false),
                        served: Some(std::sync::Arc::clone(&self.served)),
                    };
                    // The next one before this one goes. If it cannot be made
                    // now, the next call tries again - the other one listens
                    // meanwhile, and the gap is as short as it can be made.
                    let _ = self.listen();
                    return Ok(connection);
                }
                Connected::Left => {
                    // SAFETY: the handle is an instance this listener owns;
                    // disconnecting clears the client that has gone, and the
                    // instance is waited on again.
                    let _ =
                        unsafe { DisconnectNamedPipe(HANDLE(handle as *mut core::ffi::c_void)) };
                }
                Connected::Failed(error) => {
                    self.waiting.retain(|&waiting| waiting != handle);
                    // SAFETY: the handle is owned here, out of the list now,
                    // and unused from here.
                    let _ = unsafe { CloseHandle(HANDLE(handle as *mut core::ffi::c_void)) };
                    // A fresh instance before the failure goes out: the caller
                    // waits before it asks again, and that wait must not leave
                    // the name free.
                    let _ = self.listen();
                    return Err(error);
                }
            }
        }
    }

    /// Makes instances until [`LISTENING`] wait, as many as can be made
    /// (ADR-0264).
    ///
    /// An error only where none waits afterwards. With one listening the name
    /// is held and a client gets in; the one missing is made at the next call,
    /// as a lost instance always was. An unelevated test under the service's
    /// list is the one place where the second is refused for good
    /// (`for_tests`).
    fn listen(&mut self) -> Result<(), PlatformError> {
        while self.waiting.len() < LISTENING {
            match self.create_instance() {
                Ok(handle) => self.waiting.push(handle),
                Err(error) if self.waiting.is_empty() => return Err(error),
                Err(_) => break,
            }
        }
        Ok(())
    }

    /// Creates one instance of the pipe, with the list that guards it.
    fn create_instance(&mut self) -> Result<isize, PlatformError> {
        use windows::Win32::Foundation::GetLastError;
        use windows::Win32::Security::Authorization::{
            ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
        };
        use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
        use windows::Win32::Storage::FileSystem::{
            FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX,
        };
        use windows::Win32::System::Pipes::{
            CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
            PIPE_WAIT,
        };
        use windows::core::PCWSTR;

        let sddl: Vec<u16> = self.sddl.encode_utf16().chain(std::iter::once(0)).collect();
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: `sddl` is a null-terminated wide string and `descriptor` is a
        // valid place to put the result. The descriptor is freed below.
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
            nLength: u32::try_from(size_of::<SECURITY_ATTRIBUTES>()).unwrap_or(0),
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };

        // `FILE_FLAG_OVERLAPPED` is what lets a connection thread sleep on a
        // read instead of looking for one. It applies to every operation on the
        // handle, so the connect below and the writes later carry their own
        // `OVERLAPPED` too - there is no half-overlapped handle.
        let mut mode = PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED;
        // Where none of this listener's instances is open - none waiting and
        // none held by a connection -, the name is claimed anew and refused if
        // somebody else holds it: `accept` then fails, the service says so
        // and tries again later (`accept_until_stopped` in `hwcockpitd`), and
        // the name comes back to it once the other holder lets go. The second
        // of the two listening is made beside the first and never carries
        // the flag, which would refuse it on its own pipe (ADR-0264).
        if self.waiting.is_empty() && std::sync::Arc::strong_count(&self.served) == 1 {
            mode |= FILE_FLAG_FIRST_PIPE_INSTANCE;
        }

        // SAFETY: the name is a null-terminated wide string and `attributes`
        // points at a descriptor that is alive until after this call.
        let handle = unsafe {
            CreateNamedPipeW(
                PCWSTR(self.name.as_ptr()),
                mode,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                self.instances,
                u32::try_from(READ_CHUNK).unwrap_or(0),
                u32::try_from(READ_CHUNK).unwrap_or(0),
                0,
                Some(&raw const attributes),
            )
        };

        // The failure has to be read before anything else touches the last
        // error, and before the descriptor is freed.
        // SAFETY: reading the thread's last error takes no arguments.
        let failure = handle.is_invalid().then(|| unsafe { GetLastError() });

        // SAFETY: the descriptor came from the conversion above and is not
        // used after this point; the pipe has its own copy.
        unsafe { free_descriptor(descriptor) };

        if let Some(code) = failure {
            return Err(PlatformError::Call {
                call: "CreateNamedPipe",
                source: std::io::Error::from_raw_os_error(
                    i32::try_from(code.0).unwrap_or(i32::MAX),
                ),
            });
        }
        Ok(handle.0 as isize)
    }
}

/// How waiting for a client on one instance ended.
#[cfg(windows)]
enum Connected {
    /// A client is connected.
    Yes,
    /// A client connected and left before it was looked at (`ERROR_NO_DATA`).
    Left,
    /// Anything else.
    Failed(PlatformError),
}

/// Waits until a client connects to any of `handles`, the instances waiting,
/// and says which and how (ADR-0264).
///
/// The wait is handed to the kernel for each instance, each with an event of
/// its own, and the first to end ends this one: a client is noticed on
/// whichever instance it found. The others are taken back before this
/// returns, so no wait outlives the call (`Drop for Listen`). An instance
/// whose wait was taken back still listens - a fresh instance does before
/// anybody waits on it -, and one that a client reached in the meantime is
/// found connected by the next call (`ERROR_PIPE_CONNECTED`).
///
/// Blocking is deliberate: accepting is a thread of its own, and how it
/// learns of a stop has not changed (ADR-0061, `accept_until_stopped`).
///
/// # Errors
///
/// [`PlatformError::Call`] where the wait cannot be made at all - an event
/// refused, or the wait on them failing. No instance is at fault then, and
/// the caller keeps every one.
#[cfg(windows)]
fn connect_any(handles: &[isize]) -> Result<(usize, Connected), PlatformError> {
    use crate::waitable::{Woke, until_any};
    use windows::Win32::Foundation::HANDLE;

    // Every event before the first wait is handed out: a refusal then leaves
    // nothing with the kernel. The refusal as the call gave it, not the
    // thread's last error read afterwards. Built whole here and neither grown
    // nor moved out of afterwards, so each `OVERLAPPED` stays where the kernel
    // was told it is.
    let listens = handles
        .iter()
        .map(|&raw| Listen::new(HANDLE(raw as *mut core::ffi::c_void)))
        .collect::<Result<Vec<_>, _>>()?;

    // One that ends at once - a client already there, or one that came and
    // went - ends the whole wait, and the instances after it are not waited
    // on this time.
    let mut ended = None;
    for (at, listen) in listens.iter().enumerate() {
        if let Some(outcome) = listen.start() {
            ended = Some((at, outcome));
            break;
        }
    }

    let (at, outcome) = if let Some(ended) = ended {
        ended
    } else {
        let events: Vec<HANDLE> = listens.iter().map(|listen| listen.done.handle()).collect();
        // `Duration::MAX` is no limit (`until_any`, `INFINITE`).
        let woke = until_any(&events, Duration::MAX);
        let ready = match woke {
            Woke::Ready(at) => listens.get(at).map(|listen| (at, listen)),
            Woke::TimedOut | Woke::Failed => None,
        };
        let Some((at, listen)) = ready else {
            return Err(unwaitable());
        };
        (at, listen.finish())
    };

    // The waits still with the kernel are taken back and waited out here,
    // before the answer goes (`Drop for Listen`).
    drop(listens);
    Ok((at, connected(outcome)))
}

/// The error where the wait for a client could not be made.
#[cfg(windows)]
fn unwaitable() -> PlatformError {
    PlatformError::Call {
        call: "WaitForMultipleObjects",
        source: std::io::Error::other("the wait for a client on the pipe could not be made"),
    }
}

/// What the end of one instance's wait means.
#[cfg(windows)]
fn connected(outcome: windows::core::Result<()>) -> Connected {
    use windows::Win32::Foundation::ERROR_NO_DATA;

    match outcome {
        Ok(()) => Connected::Yes,
        Err(error) if error.code().0.cast_unsigned() & 0xFFFF == ERROR_NO_DATA.0 => Connected::Left,
        Err(error) => Connected::Failed(PlatformError::Call {
            call: "ConnectNamedPipe",
            source: std::io::Error::from(error),
        }),
    }
}

/// One instance's wait for a client, handed to the kernel (ADR-0264).
///
/// Its `OVERLAPPED` is the kernel's for as long as the wait is in flight, and
/// the rule that keeps this sound is in its `Drop`: a wait still in flight is
/// taken back and waited out before any of it is freed - the rule
/// [`PipeConnection::drop`] keeps for a read.
#[cfg(windows)]
struct Listen {
    /// The instance, which the listener owns and has not handed out.
    handle: windows::Win32::Foundation::HANDLE,
    /// Signalled by the kernel when the wait ends.
    done: crate::waitable::Event,
    /// Written by the kernel while the wait is in flight. Reached only as a raw
    /// pointer out of the cell, never as a reference.
    overlapped: std::cell::UnsafeCell<windows::Win32::System::IO::OVERLAPPED>,
    in_flight: std::cell::Cell<bool>,
}

#[cfg(windows)]
impl Listen {
    /// A wait on `handle`, not yet handed to the kernel.
    fn new(handle: windows::Win32::Foundation::HANDLE) -> Result<Self, PlatformError> {
        let done = crate::waitable::Event::create()?;
        let overlapped = windows::Win32::System::IO::OVERLAPPED {
            hEvent: done.handle(),
            ..Default::default()
        };
        Ok(Self {
            handle,
            done,
            overlapped: std::cell::UnsafeCell::new(overlapped),
            in_flight: std::cell::Cell::new(false),
        })
    }

    /// Hands the wait to the kernel; `Some` with how it ended where it ended
    /// at once.
    fn start(&self) -> Option<windows::core::Result<()>> {
        use windows::Win32::Foundation::{ERROR_IO_PENDING, ERROR_PIPE_CONNECTED};
        use windows::Win32::System::Pipes::ConnectNamedPipe;

        // SAFETY: the handle is a pipe instance the listener owns and has not
        // handed out. The `OVERLAPPED` lives in this value, which stays where
        // it is in its list until `Drop` has taken the wait back - every path
        // out of `connect_any` passes through that.
        let connected = unsafe { ConnectNamedPipe(self.handle, Some(self.overlapped.get())) };
        match connected {
            Ok(()) => Some(Ok(())),
            // A client that connected before anybody waited is connected, not
            // a failure.
            Err(error) if error.code().0.cast_unsigned() & 0xFFFF == ERROR_PIPE_CONNECTED.0 => {
                Some(Ok(()))
            }
            Err(error) if error.code().0.cast_unsigned() & 0xFFFF == ERROR_IO_PENDING.0 => {
                self.in_flight.set(true);
                None
            }
            Err(error) => Some(Err(error)),
        }
    }

    /// How the wait in flight ended, waiting for it if it has not.
    fn finish(&self) -> windows::core::Result<()> {
        use windows::Win32::System::IO::GetOverlappedResult;

        let mut ignored = 0u32;
        // SAFETY: the `OVERLAPPED` is the one the wait was queued against and
        // is still alive, reached as the raw pointer the kernel has; `true`
        // waits until the kernel is done with it.
        let outcome = unsafe {
            GetOverlappedResult(self.handle, self.overlapped.get(), &raw mut ignored, true)
        };
        self.in_flight.set(false);
        outcome
    }
}

#[cfg(windows)]
impl Drop for Listen {
    /// Takes back a wait still in flight, and waits until the kernel has.
    ///
    /// A cancel that finds nothing to cancel is not an error: the wait ended
    /// in the meantime, a client is connected to the instance, and the next
    /// `accept` finds it so.
    fn drop(&mut self) {
        use windows::Win32::System::IO::CancelIoEx;

        if !self.in_flight.get() {
            return;
        }
        // SAFETY: the `OVERLAPPED` is this wait's and still alive; naming it
        // cancels this operation alone.
        let _ = unsafe { CancelIoEx(self.handle, Some(self.overlapped.get())) };
        let _ = self.finish();
    }
}

#[cfg(windows)]
impl Drop for PipeListener {
    fn drop(&mut self) {
        use windows::Win32::Foundation::{CloseHandle, HANDLE};

        for handle in self.waiting.drain(..) {
            // SAFETY: the instance is this listener's and was never handed
            // out; nothing else holds it, and no wait on it is with the
            // kernel any more (`connect_any` takes every one back).
            let _ = unsafe { CloseHandle(HANDLE(handle as *mut core::ffi::c_void)) };
        }
    }
}

/// Releases a security descriptor obtained from the SDDL conversion.
#[cfg(windows)]
unsafe fn free_descriptor(descriptor: windows::Win32::Security::PSECURITY_DESCRIPTOR) {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};

    if !descriptor.0.is_null() {
        // SAFETY: the conversion allocates with LocalAlloc, so this is the
        // matching free, and the pointer is not used afterwards.
        let _ = unsafe { LocalFree(Some(HLOCAL(descriptor.0))) };
    }
}

#[cfg(windows)]
impl PipeConnection {
    /// Determines who is on the other end.
    ///
    /// Impersonates at identification level, reads the token, and reverts at
    /// once - the service must not carry on as the client.
    ///
    /// A failure to revert is [`PlatformError::StillImpersonating`], and it is
    /// fatal to the thread, not only to the connection: the thread still runs
    /// as the client, and Microsoft's answer is to end the process. It used to
    /// be reported only if the token had been read, and the token then stayed
    /// open.
    ///
    /// # Errors
    ///
    /// [`PlatformError::Call`] when the client cannot be impersonated, the
    /// thread's token cannot be opened, or the account, elevation or groups
    /// cannot be read from it. [`PlatformError::StillImpersonating`] when the
    /// revert fails, as above.
    pub fn client(&self) -> Result<ClientIdentity, PlatformError> {
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::Security::{RevertToSelf, TOKEN_DUPLICATE, TOKEN_QUERY};
        use windows::Win32::System::Pipes::ImpersonateNamedPipeClient;
        use windows::Win32::System::Threading::{GetCurrentThread, OpenThreadToken};

        // SAFETY: the handle is a connected pipe instance.
        unsafe { ImpersonateNamedPipeClient(HANDLE(self.handle as *mut core::ffi::c_void)) }
            .map_err(|error| PlatformError::Call {
                call: "ImpersonateNamedPipeClient",
                source: std::io::Error::from(error),
            })?;

        let mut token = HANDLE::default();
        // SAFETY: returns the pseudo handle for this thread, which needs no
        // closing; it takes nothing.
        let thread = unsafe { GetCurrentThread() };
        // SAFETY: `token` is a valid place for the result.
        let opened =
            unsafe { OpenThreadToken(thread, TOKEN_QUERY | TOKEN_DUPLICATE, true, &raw mut token) };

        // Back to the process's own identity before anything else happens, whether or not the
        // token could be opened.
        // SAFETY: impersonation was started just above on this thread.
        let reverted = unsafe { RevertToSelf() };

        // Owned from here, so that every way out closes it - the failed
        // revert below included.
        let token = opened.map(|()| crate::token::Token::new(token));

        // The revert first: of the two failures it is the one that matters.
        if let Err(error) = reverted {
            return Err(PlatformError::StillImpersonating {
                source: std::io::Error::from(error),
            });
        }
        let token = token.map_err(|error| PlatformError::Call {
            call: "OpenThreadToken",
            source: std::io::Error::from(error),
        })?;

        crate::token::describe(token.handle())
    }

    /// Sleeps until something arrives, one of `also` is ready, or the time is
    /// up.
    ///
    /// This is the call that ended the polling. A connection thread used to
    /// wake fifty times a second to ask whether a request had come in; now it
    /// hands the kernel a read, hands the kernel the handles of everything
    /// else it cares about - the stop, a fresh sensor frame - and sleeps until
    /// one of them is ready. An idle connection costs nothing at all until
    /// something actually happens.
    ///
    /// The read stays queued across a wait that ended for another reason, so
    /// a caller that goes off to send a frame and comes back has not lost
    /// anything and has not started a second read. That is also why this takes
    /// `&mut self`: there is at most one read in flight and it belongs to this
    /// connection.
    ///
    /// `also` keeps its own order in [`Waited::Other`]; put the stop first.
    ///
    /// Events and not raw handles, so that a caller outside this crate never
    /// has to name a Windows type to wait on one (ADR-0012).
    ///
    /// **On a client's handle nothing is waited for.** It is not overlapped, so
    /// there is no read to hand the kernel and sleep on: a read there is
    /// synchronous and comes back when bytes do, past the time and past every
    /// event. So this answers at once, as [`PipeConnection::read_available`]
    /// does - [`Waited::Read`] with what has arrived, [`Waited::Quiet`] where
    /// nothing has - and neither `also` nor `within` is looked at. A caller on
    /// that side paces itself, as the clients do with `hwcockpit_ipc::Backoff`.
    /// Until 2026-11-14 it blocked in that read.
    ///
    /// # Errors
    ///
    /// [`PlatformError::Call`] when the read's event cannot be created, or the
    /// kernel refuses the read or reports it failed - the other end has gone,
    /// for one. A wait that times out or cannot be waited on is
    /// [`Waited::Quiet`], not an error. On a client's handle, as
    /// [`PipeConnection::read_available`].
    #[cfg(windows)]
    pub fn wait_for_bytes(
        &mut self,
        out: &mut Vec<u8>,
        also: &[&crate::waitable::Event],
        within: Duration,
    ) -> Result<Waited, PlatformError> {
        use crate::waitable::{Woke, until_any};

        if !self.overlapped {
            return Ok(match self.read_available(out)? {
                0 => Waited::Quiet,
                read => Waited::Read(read),
            });
        }

        if let Some(read) = self.start_reading()? {
            // It was already there. Nothing was waited for, which is right:
            // a caller with bytes in hand has something to do.
            return Ok(Waited::Read(self.take_bytes(out, read)));
        }

        let Some(ready) = self.pending().map(|pending| pending.done.handle()) else {
            return Ok(Waited::Quiet);
        };
        let mut handles = Vec::with_capacity(also.len() + 1);
        handles.push(ready);
        handles.extend(also.iter().map(|event| event.handle()));

        match until_any(&handles, within) {
            Woke::Ready(0) => match self.finish_reading()? {
                Some(read) => Ok(Waited::Read(self.take_bytes(out, read))),
                None => Ok(Waited::Quiet),
            },
            // One of the caller's own handles, counted from its own list.
            Woke::Ready(at) => Ok(Waited::Other(at - 1)),
            // Nothing happened - or a handle could not be waited on at all,
            // which is reported the same way on purpose. The caller's answer
            // to both is to look at what it has and come round again, and a
            // caller told that a failed wait was "ready" would spin.
            Woke::TimedOut | Woke::Failed => Ok(Waited::Quiet),
        }
    }

    /// The pending read, if one was ever started.
    #[cfg(windows)]
    fn pending(&self) -> Option<&Pending> {
        self.reading.as_ref().map(Lent::get)
    }

    /// Moves a finished read's bytes out.
    #[cfg(windows)]
    fn take_bytes(&self, out: &mut Vec<u8>, read: usize) -> usize {
        if let Some(pending) = self.pending() {
            pending.take(out, read);
        }
        read
    }

    /// Hands the kernel a read, unless one is already in its hands.
    ///
    /// `Some(n)` where it finished at once, which a pipe with bytes already
    /// waiting does.
    #[cfg(windows)]
    fn start_reading(&mut self) -> Result<Option<usize>, PlatformError> {
        use windows::Win32::Foundation::{ERROR_IO_PENDING, HANDLE};
        use windows::Win32::Storage::FileSystem::ReadFile;

        if self
            .pending()
            .is_some_and(|pending| pending.in_flight.get())
        {
            return Ok(None);
        }

        if self.reading.is_none() {
            let done = crate::waitable::Event::create()?;
            self.reading = Some(Lent::new(Pending::new(done)));
        }

        let handle = HANDLE(self.handle as *mut core::ffi::c_void);
        // Put there a few lines up, but said as a question rather than an
        // assertion: rule 5 holds even where the answer is obvious, and an
        // obvious answer is exactly the kind that stops being true when
        // somebody moves the lines above.
        let Some(pending) = self.pending() else {
            return Ok(None);
        };
        let overlapped = pending.overlapped.get();
        // SAFETY: no read is in flight (checked above), so the kernel holds
        // no pointer into the `OVERLAPPED`, and nothing in Rust holds a
        // reference into it either - it is only ever reached through this
        // cell.
        unsafe {
            overlapped.write(windows::Win32::System::IO::OVERLAPPED {
                hEvent: pending.done.handle(),
                ..Default::default()
            });
        }
        pending.done.reset();
        // SAFETY: as for the `OVERLAPPED`: no read in flight, no reference
        // into the buffer anywhere. The slice lives only for the call; the
        // kernel keeps the raw pointer, which stays valid until the read
        // completes - `Drop` cancels and waits before freeing it.
        let buffer = unsafe { pending.lend() };

        // SAFETY: the buffer and the `OVERLAPPED` both live in the allocation
        // this connection owns, so the kernel's pointers stay valid until the
        // read completes - and `Drop` cancels and waits before it is freed.
        // The flag below is set from the answer, so nothing else touches
        // either while the kernel might be writing.
        let issued = unsafe { ReadFile(handle, Some(buffer), None, Some(overlapped)) };

        match issued {
            Ok(()) => {
                // Finished at once; the count still comes from the
                // `OVERLAPPED`, which is where the kernel put it.
                pending.in_flight.set(true);
                self.finish_reading()
            }
            Err(error) if error.code().0.cast_unsigned() & 0xFFFF == ERROR_IO_PENDING.0 => {
                pending.in_flight.set(true);
                Ok(None)
            }
            Err(error) => Err(PlatformError::Call {
                call: "ReadFile",
                source: std::io::Error::from(error),
            }),
        }
    }

    /// Collects a read the kernel says is done.
    #[cfg(windows)]
    fn finish_reading(&mut self) -> Result<Option<usize>, PlatformError> {
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::IO::GetOverlappedResult;

        let handle = HANDLE(self.handle as *mut core::ffi::c_void);
        let Some(pending) = self.pending() else {
            return Ok(None);
        };
        if !pending.in_flight.get() {
            return Ok(None);
        }

        let mut read = 0u32;
        // SAFETY: the `OVERLAPPED` is the one the read was queued against and
        // is still alive, reached as the raw pointer the kernel has. `false`
        // asks without waiting, which is right here: the event said it is
        // done.
        let finished =
            unsafe { GetOverlappedResult(handle, pending.overlapped.get(), &raw mut read, false) };
        match finished {
            Ok(()) => {
                pending.in_flight.set(false);
                Ok(Some(read as usize))
            }
            // Not done after all, or the other end has gone. The flag is left
            // standing either way, so `Drop` does the cancelling and the
            // waiting rather than this path guessing.
            Err(error) => Err(PlatformError::Call {
                call: "GetOverlappedResult",
                source: std::io::Error::from(error),
            }),
        }
    }

    /// Reads whatever has arrived, without waiting for more.
    ///
    /// Returns the number of bytes appended to `out`. Zero means nothing was
    /// waiting, which is the ordinary case between requests.
    ///
    /// On the service's own handle this is
    /// [`PipeConnection::wait_for_bytes`] with no patience and nothing else to
    /// watch - the same question, asked the way that handle allows.
    ///
    /// # Errors
    ///
    /// As [`PipeConnection::wait_for_bytes`] on the service's handle; on a
    /// client's, [`PlatformError::Call`] when the pipe cannot be peeked or
    /// read - the other end has gone, for one.
    pub fn read_available(&mut self, out: &mut Vec<u8>) -> Result<usize, PlatformError> {
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::Storage::FileSystem::ReadFile;
        use windows::Win32::System::Pipes::PeekNamedPipe;

        if self.overlapped {
            return match self.wait_for_bytes(out, &[], Duration::ZERO)? {
                Waited::Read(read) => Ok(read),
                Waited::Other(_) | Waited::Quiet => Ok(0),
            };
        }

        let handle = HANDLE(self.handle as *mut core::ffi::c_void);
        let mut waiting = 0u32;
        // SAFETY: the handle is a connected pipe and `waiting` is a valid
        // place for the count. Every other output is declined.
        unsafe { PeekNamedPipe(handle, None, 0, None, Some(&raw mut waiting), None) }.map_err(
            |error| PlatformError::Call {
                call: "PeekNamedPipe",
                source: std::io::Error::from(error),
            },
        )?;

        if waiting == 0 {
            return Ok(0);
        }

        let wanted = (waiting as usize).min(READ_CHUNK);
        let mut buffer = vec![0u8; wanted];
        let mut read = 0u32;
        // SAFETY: `buffer` is `wanted` bytes long and `read` is a valid place
        // for the count.
        unsafe { ReadFile(handle, Some(&mut buffer), Some(&raw mut read), None) }.map_err(
            |error| PlatformError::Call {
                call: "ReadFile",
                source: std::io::Error::from(error),
            },
        )?;

        // What the kernel reported, held to the buffer it wrote into: a count
        // past its end is not a reason for the service to stop.
        let read = (read as usize).min(buffer.len());
        out.extend_from_slice(buffer.get(..read).unwrap_or_default());
        Ok(read)
    }

    /// Lets go of the client without waiting for it on the way out.
    ///
    /// For a connection the service closes for a reason of its own - the
    /// client said nothing for too long, flooded it, sent a frame too large,
    /// or the service stops. Dropped without this, the connection first waits
    /// in `FlushFileBuffers` until the client has read what is in the pipe's
    /// buffer, with no deadline, and a client that has stopped reading holds
    /// the thread, and its place among the account's connections, for good.
    /// What it did not read is lost, which on the way out is the point.
    pub fn abandon(&self) {
        #[cfg(windows)]
        self.stalled
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// Writes a complete message.
    ///
    /// Blocking, as it always was - but on an overlapped handle every write is
    /// queued rather than performed, so each one is waited out here before the
    /// `OVERLAPPED` it was queued against goes out of scope.
    ///
    /// The event is made per call rather than kept on the connection. A write
    /// takes `&self`, so it does not rule out another call into the
    /// connection - a read - being in flight with its own `OVERLAPPED`, and
    /// one event between them would have each waiting for the other's
    /// completion. Two writes cannot overlap: the connection is `Send` and
    /// not `Sync`, so only one thread holds it. A handle created and closed
    /// around a write that happens once a second costs nothing worth sharing
    /// state for.
    ///
    /// # Errors
    ///
    /// [`PlatformError::Call`] when a write's event cannot be created, the
    /// kernel refuses the write or reports it failed, the pipe accepts
    /// nothing, or - on the service's handle - the client has not taken the
    /// bytes within the write's deadline, `TimedOut`; the connection is then
    /// marked as abandoned ([`PipeConnection::abandon`]).
    pub fn write_all(&self, bytes: &[u8]) -> Result<(), PlatformError> {
        use windows::Win32::Foundation::{ERROR_IO_PENDING, HANDLE};
        use windows::Win32::Storage::FileSystem::WriteFile;
        use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

        let handle = HANDLE(self.handle as *mut core::ffi::c_void);
        let mut written_total = 0usize;
        while written_total < bytes.len() {
            let done = crate::waitable::Event::create()?;
            let mut overlapped = OVERLAPPED {
                hEvent: done.handle(),
                ..Default::default()
            };

            // What is left to write; the loop's condition keeps it in reach.
            let Some(rest) = bytes.get(written_total..) else {
                break;
            };
            // SAFETY: the slice is the caller's, alive for the call, and
            // `overlapped` outlives the call - every path below waits for the
            // operation before this function returns, so the kernel is done
            // with it before the local goes.
            let issued = unsafe { WriteFile(handle, Some(rest), None, Some(&raw mut overlapped)) };
            let queued = match issued {
                Ok(()) => true,
                Err(error) if error.code().0.cast_unsigned() & 0xFFFF == ERROR_IO_PENDING.0 => true,
                Err(error) => {
                    return Err(PlatformError::Call {
                        call: "WriteFile",
                        source: std::io::Error::from(error),
                    });
                }
            };

            let mut written = 0u32;
            if queued {
                // With a deadline on the service's side. A client's handle is
                // not overlapped and its write has already finished, so it has
                // nothing to wait for here.
                if self.overlapped
                    && !matches!(
                        crate::waitable::until_any(&[done.handle()], WRITE_WITHIN),
                        crate::waitable::Woke::Ready(0)
                    )
                {
                    // SAFETY: the `OVERLAPPED` is the one the write was queued
                    // against and is still alive. Cancelled, and then waited
                    // out with `true`, so the kernel is done with it before
                    // this returns - whether the cancel or the write won.
                    let _ = unsafe { CancelIoEx(handle, Some(&raw const overlapped)) };
                    // SAFETY: as above; `true` waits until the kernel is done.
                    let _ = unsafe {
                        GetOverlappedResult(handle, &raw const overlapped, &raw mut written, true)
                    };
                    self.stalled
                        .store(true, std::sync::atomic::Ordering::Relaxed);
                    return Err(PlatformError::Call {
                        call: "WriteFile",
                        source: std::io::Error::new(
                            std::io::ErrorKind::TimedOut,
                            "the client did not take the bytes in time",
                        ),
                    });
                }
                // SAFETY: the `OVERLAPPED` is the one the write was queued
                // against and is still alive; the event says it is done, and
                // `true` would wait if it were not.
                unsafe {
                    GetOverlappedResult(handle, &raw const overlapped, &raw mut written, true)
                }
                .map_err(|error| PlatformError::Call {
                    call: "WriteFile",
                    source: std::io::Error::from(error),
                })?;
            }

            if written == 0 {
                return Err(PlatformError::Call {
                    call: "WriteFile",
                    source: std::io::Error::new(
                        std::io::ErrorKind::WriteZero,
                        "the pipe accepted nothing",
                    ),
                });
            }
            written_total += written as usize;
        }
        Ok(())
    }

    /// Takes back a read the kernel is still holding, and waits until it has.
    ///
    /// **The rule the whole overlapped path rests on.** The buffer and the
    /// `OVERLAPPED` live in a box this connection owns; the kernel has
    /// pointers into it for as long as the read is queued. Freeing them while
    /// it does is a write into memory that belongs to something else by then,
    /// and it shows up somewhere unrelated, long afterwards.
    ///
    /// So `CancelIoEx` asks for the operation back and `GetOverlappedResult`
    /// with `true` waits until the kernel says it is finished with it - and
    /// only then may the box go. A cancel that finds nothing to cancel is the
    /// ordinary case and not an error: the read had already completed.
    #[cfg(windows)]
    fn stop_reading(&mut self) {
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult};

        let handle = HANDLE(self.handle as *mut core::ffi::c_void);
        let Some(pending) = self.pending() else {
            return;
        };
        if !pending.in_flight.get() {
            return;
        }

        // SAFETY: the `OVERLAPPED` is this connection's and still alive. Both
        // calls name it, so no other operation on the handle is touched.
        let _ = unsafe { CancelIoEx(handle, Some(pending.overlapped.get())) };
        let mut ignored = 0u32;
        // SAFETY: as above; `true` waits until the kernel is done with it.
        let _ = unsafe {
            GetOverlappedResult(handle, pending.overlapped.get(), &raw mut ignored, true)
        };
        pending.in_flight.set(false);
    }
}

#[cfg(windows)]
impl Drop for PipeConnection {
    fn drop(&mut self) {
        use windows::Win32::Foundation::{CloseHandle, HANDLE};
        use windows::Win32::Storage::FileSystem::FlushFileBuffers;
        use windows::Win32::System::Pipes::DisconnectNamedPipe;

        // Before the handle goes, and before the allocation holding the
        // buffer goes: the kernel may still be holding both.
        self.stop_reading();
        if let Some(pending) = self.reading.take() {
            // SAFETY: the read is cancelled and waited out above, so the
            // kernel holds no pointer into it any more; `take` leaves nothing
            // to free twice.
            unsafe { pending.free() };
        }

        let handle = HANDLE(self.handle as *mut core::ffi::c_void);
        // The flush and the disconnect are the server's (`served`). On a
        // client's handle the flush waits, with no deadline, until a service
        // thread has read what the client wrote - one that has stopped reading
        // held the window's bridge in its `Drop` for good - and
        // `DisconnectNamedPipe` is a call for the server end alone. What a
        // client wrote stays readable for the service after the close; only the
        // server's disconnect throws unread bytes away.
        if self.served.is_some() {
            // Flushed before disconnecting, or a client that is still reading
            // the last answer gets nothing instead of it - unless it stopped
            // reading: the flush waits for the client without a deadline, and
            // this one has already shown it will not come.
            let stalled = self.stalled.load(std::sync::atomic::Ordering::Relaxed);
            if !stalled {
                // SAFETY: the handle is owned here and still open.
                let _ = unsafe { FlushFileBuffers(handle) };
            }
            // SAFETY: as above.
            let _ = unsafe { DisconnectNamedPipe(handle) };
        }
        // SAFETY: the handle is owned here, and this is the only place it is
        // closed.
        let _ = unsafe { CloseHandle(handle) };
    }
}

/// Connects to a pipe of this service as a client.
///
/// For the command line, and for the tests that speak to their own server.
/// Connects at identification level, which is what lets the service learn who
/// is calling without being able to act as them.
///
/// A client that finds every instance taken - `ERROR_PIPE_BUSY` - waits up to
/// two seconds (`BUSY_WITHIN`) for one to come free and tries once more. The
/// service kept one instance waiting, and between a client taking it and the
/// service making the next, the name had none: of a window and a command line
/// connecting in the same moment, the second was told the service could not be
/// reached. It keeps two since ADR-0264 ([`LISTENING`]), and the wait is for a
/// moment where both are taken at once.
///
/// # Errors
///
/// [`PlatformError::Call`] when the pipe cannot be opened: no server is
/// listening on that name, its access list refuses this account, or every
/// instance is still taken after the wait.
#[cfg(windows)]
pub fn connect(name: &str) -> Result<PipeConnection, PlatformError> {
    use windows::Win32::Foundation::ERROR_PIPE_BUSY;
    use windows::Win32::System::Pipes::WaitNamedPipeW;
    use windows::core::PCWSTR;

    let path = format!(r"\\.\pipe\{name}");
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();

    let opened = match open_client(&wide) {
        Err(error) if error.code().0.cast_unsigned() & 0xFFFF == ERROR_PIPE_BUSY.0 => {
            let within = u32::try_from(BUSY_WITHIN.as_millis()).unwrap_or(u32::MAX);
            // SAFETY: the path is a null-terminated wide string that outlives
            // the call. What the wait answers is not looked at: the one
            // further attempt below says whether an instance came free, and
            // with the error that matters if none did.
            let _ = unsafe { WaitNamedPipeW(PCWSTR(wide.as_ptr()), within) };
            open_client(&wide)
        }
        other => other,
    };
    let handle = opened.map_err(|error| PlatformError::Call {
        call: "CreateFile",
        source: std::io::Error::from(error),
    })?;

    Ok(PipeConnection {
        handle: handle.0 as isize,
        // A client's handle is not overlapped, so nothing is ever queued
        // against it: the command line and the interface read by asking.
        #[cfg(windows)]
        reading: None,
        #[cfg(windows)]
        overlapped: false,
        #[cfg(windows)]
        stalled: std::sync::atomic::AtomicBool::new(false),
        #[cfg(windows)]
        served: None,
    })
}

/// Whether a failure of [`connect`] means that nobody listens on the name -
/// the service is not running -, and not that a pipe is there and would not
/// be opened: its access list refuses this account, every instance stayed
/// taken, or something else went wrong.
///
/// For the window, which says the second kind in its log and the first not
/// at all: to the person in front of it both are a service that cannot be
/// reached, and the cause of the second stood nowhere (decided on
/// 2026-11-15).
#[cfg(windows)]
#[must_use]
pub fn nobody_listens(error: &PlatformError) -> bool {
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;

    match error {
        // The code is the HRESULT `windows` gives (`0x80070002`); its low
        // word is the Windows error, as `connect` reads `ERROR_PIPE_BUSY`.
        PlatformError::Call { source, .. } => source
            .raw_os_error()
            .is_some_and(|code| code.cast_unsigned() & 0xFFFF == ERROR_FILE_NOT_FOUND.0),
        PlatformError::StillImpersonating { .. } | PlatformError::Refused { .. } => false,
    }
}

/// How long [`connect`] waits for an instance to come free where every one is
/// taken.
///
/// Long enough for the service's acceptor to hand a connection on and make
/// the next instance, which takes a token lookup; short enough that a
/// client which finds the service really full says so within a moment.
#[cfg(windows)]
const BUSY_WITHIN: Duration = Duration::from_secs(2);

/// Opens the client's end of the pipe at `wide`, a null-terminated path.
#[cfg(windows)]
fn open_client(wide: &[u16]) -> windows::core::Result<windows::Win32::Foundation::HANDLE> {
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_MODE, OPEN_EXISTING,
        SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
    };
    use windows::core::PCWSTR;

    // SAFETY: the path is a null-terminated wide string that outlives the
    // call; every other argument is a constant or declined.
    unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            // Exactly what the pipe's list grants, because asking for more than
            // is granted fails the open. This used to ask for
            // `GENERIC_READ | FILE_GENERIC_WRITE`, and the generic write there
            // includes the bit that would create a second server instance -
            // see [`CLIENT_ACCESS`].
            CLIENT_ACCESS,
            FILE_SHARE_MODE(0),
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(SECURITY_SQOS_PRESENT.0 | SECURITY_IDENTIFICATION.0),
            None,
        )
    }
}

/// How long to wait before looking at a pipe again.
///
/// The service paces its own connections (see the module's head); this is what
/// is left for the round trips the tests below wait out, and for any caller
/// that just wants a sensible number.
pub const POLL_INTERVAL: Duration = Duration::from_millis(20);

#[cfg(test)]
#[cfg(windows)]
mod tests {
    use super::*;

    /// A pipe name of this test run's own.
    fn unique_name(what: &str) -> String {
        use std::sync::atomic::{AtomicU32, Ordering};
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        format!(
            "hwcockpit-test-{what}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        )
    }

    /// The rule the overlapped read rests on, without the pipe:
    /// the buffer and the `OVERLAPPED` a read was queued against stay where
    /// the kernel was told they are while their owner moves, what the kernel
    /// writes is read back only once the read is done, and the allocation is
    /// freed once.
    ///
    /// The kernel is played by a thread of the test that writes through the
    /// raw pointers it was handed, as the kernel does - after the connection
    /// has gone to another thread, as it does when the service hands it to
    /// the thread that serves it. No Windows call is made, so Miri can run it
    /// (`docs/06-quality/test-strategy.md`, section "Miri"):
    ///
    /// ```text
    /// cargo +nightly miri test -p hwcockpit-platform --lib a_read_buffer_lent
    /// ```
    #[test]
    fn a_read_buffer_lent_to_the_kernel_stays_where_the_kernel_was_told() {
        use windows::Win32::System::IO::OVERLAPPED;

        /// What the kernel keeps of a queued read: two raw pointers.
        struct Kernel {
            buffer: *mut u8,
            length: usize,
            overlapped: *mut OVERLAPPED,
        }
        // SAFETY: the test's stand-in for the kernel, which holds these
        // pointers whatever thread the connection is on; only one thread at
        // a time writes through them, and the join below orders it before
        // every read.
        unsafe impl Send for Kernel {}

        /// The connection's half, as `PipeConnection` holds it.
        struct Connection(Lent<Pending<()>>);
        // SAFETY: as for `PipeConnection`: the allocation is reached only
        // through this value, and the value is moved, never shared.
        unsafe impl Send for Connection {}

        const REQUEST: &[u8] = br#"{"id":1,"method":"session.ping"}"#;

        let connection = Connection(Lent::new(Pending::new(())));
        let kernel = {
            let pending = connection.0.get();
            // SAFETY: nothing is in flight and nothing else reaches the
            // buffer; the slice ends with this block, as it ends with the
            // call to `ReadFile` in `start_reading`.
            let buffer = unsafe { pending.lend() };
            let kernel = Kernel {
                buffer: buffer.as_mut_ptr(),
                length: buffer.len(),
                overlapped: pending.overlapped.get(),
            };
            pending.in_flight.set(true);
            kernel
        };

        // The connection goes to the thread that serves it, read queued.
        let connection = std::thread::spawn(move || connection)
            .join()
            .expect("the connection moves");

        // While the read is in flight, nothing is taken out.
        let mut out = Vec::new();
        connection.0.get().take(&mut out, REQUEST.len());
        assert_eq!(out, [] as [u8; 0]);

        // The kernel finishes the read, from wherever it is.
        std::thread::spawn(move || {
            let kernel = kernel;
            assert!(REQUEST.len() <= kernel.length);
            for (at, byte) in REQUEST.iter().enumerate() {
                let into = kernel.buffer.wrapping_add(at);
                // SAFETY: within the buffer's length (asserted above), which
                // is alive and has not moved; no reference into it exists
                // meanwhile.
                unsafe { into.write(*byte) };
            }
            // SAFETY: the `OVERLAPPED` is alive, has not moved, and nothing
            // else reaches it while the read is in flight.
            unsafe { (*kernel.overlapped).InternalHigh = REQUEST.len() };
        })
        .join()
        .expect("the kernel writes");

        let pending = connection.0.get();
        pending.in_flight.set(false);
        // SAFETY: the read is done, so nothing writes the `OVERLAPPED` any
        // more; a copy of one field is taken, no reference kept.
        let read = unsafe { (*pending.overlapped.get()).InternalHigh };
        pending.take(&mut out, read);
        assert_eq!(out, REQUEST);

        // A count past the buffer's end is held to it.
        let mut whole = Vec::new();
        pending.take(&mut whole, READ_CHUNK + 1);
        assert_eq!(whole.len(), READ_CHUNK);

        // A second read into the same buffer, as the next request is.
        // SAFETY: nothing is in flight, and the slices of the first read
        // are gone.
        let buffer = unsafe { pending.lend() };
        buffer[0] = b'[';
        let mut again = Vec::new();
        pending.take(&mut again, 1);
        assert_eq!(again, b"[");

        // SAFETY: no read is in flight; the kernel's pointers are not used
        // again.
        unsafe { connection.0.free() };
    }

    /// The one thing the round trip below cannot catch: drift.
    ///
    /// The list is a string and the request is a number, and the two have to be
    /// the same bits. Every other test here opens a pipe and would fail loudly
    /// if the request asked for more than the list grants - but only while both
    /// are wrong in the same direction. A number changed on one side and not the
    /// other is what this pins.
    #[test]
    fn the_list_grants_exactly_what_a_client_asks_for() {
        /// `FILE_APPEND_DATA`, which for a pipe is
        /// `FILE_CREATE_PIPE_INSTANCE`: the right ADR-0006 says not to grant.
        const CREATE_INSTANCE: u32 = 0x4;

        assert_eq!(
            CLIENT_ACCESS & CREATE_INSTANCE,
            0,
            "a client that may create an instance of this pipe may take it over"
        );
        assert!(
            PIPE_SDDL.contains(&format!("{CLIENT_ACCESS:#010x}")),
            "the list has to carry the same number the client asks for: {PIPE_SDDL}"
        );
        assert!(
            !PIPE_SDDL.contains(";;;AU)"),
            "interactive users, not everyone who authenticated somehow (ADR-0006)"
        );
    }

    #[test]
    fn a_message_goes_there_and_an_answer_comes_back() {
        // A real pipe, a real client, both in this process. Nothing here is
        // simulated except that the client happens to be this same process.
        let name = unique_name("roundtrip");
        let server_name = name.clone();

        let server = std::thread::spawn(move || {
            let mut listener = PipeListener::new(&server_name, 4);
            let mut connection = listener.accept().expect("accept");

            let buffer = some_bytes(&mut connection);
            connection.write_all(b"pong").expect("write");
            buffer
        });

        // The server has to exist before the client can find it.
        let mut client = connected(&name);
        client.write_all(b"ping").expect("write");

        let answer = some_bytes(&mut client);

        assert_eq!(server.join().expect("server thread"), b"ping");
        assert_eq!(answer, b"pong");
    }

    /// The finding in one test.
    ///
    /// The server thread does not look for the message. It hands the kernel a
    /// read and sleeps, and the client sends after a pause long enough that
    /// any polling would be visible as a delay of its own. What is asserted is
    /// not speed but that the wait ended *because of the message*: it came
    /// back with the bytes, and it came back near the moment they were sent
    /// rather than at the end of its patience.
    #[test]
    fn a_connection_sleeps_until_a_message_arrives() {
        let name = unique_name("sleeping");
        let server_name = name.clone();

        let server = std::thread::spawn(move || {
            let mut listener = PipeListener::new(&server_name, 4);
            let mut connection = listener.accept().expect("accept");

            let mut buffer = Vec::new();
            let started = std::time::Instant::now();
            let waited = connection
                .wait_for_bytes(&mut buffer, &[], Duration::from_secs(10))
                .expect("the wait");
            (waited, buffer, started.elapsed())
        });

        let client = connected(&name);
        // Long enough that a server which was polling would have looked many
        // times over, and short enough to stay well inside the patience above.
        std::thread::sleep(Duration::from_millis(300));
        client.write_all(b"awake?").expect("write");

        let (waited, buffer, took) = server.join().expect("server thread");
        assert_eq!(waited, Waited::Read(6), "{waited:?}");
        assert_eq!(buffer, b"awake?");
        assert!(
            took >= Duration::from_millis(250),
            "it came back before the message was sent, after {took:?}"
        );
        // Generous on purpose. What this separates is "woke on the message"
        // from "waited out its patience", and the patience is ten seconds; a
        // bound near the message would be measuring the runner's load instead
        // of the behaviour, and would go red on a busy machine for no reason
        // anybody could act on.
        assert!(
            took < Duration::from_secs(9),
            "it waited out its patience instead of waking on the message, after {took:?}"
        );
    }

    /// The other half of what the connection loop needs: something that is not
    /// the pipe can end the wait, and the read stays queued for next time.
    #[test]
    fn something_other_than_the_pipe_can_end_the_wait() {
        use crate::waitable::Event;

        let name = unique_name("elsewhere");
        let server_name = name.clone();
        let nudge = std::sync::Arc::new(Event::create().expect("an event"));
        let from_the_loop = nudge.clone();

        let server = std::thread::spawn(move || {
            let mut listener = PipeListener::new(&server_name, 4);
            let mut connection = listener.accept().expect("accept");
            let mut buffer = Vec::new();

            // Woken by the event, with nothing on the pipe.
            let first = connection
                .wait_for_bytes(&mut buffer, &[&from_the_loop], Duration::from_secs(10))
                .expect("the first wait");
            from_the_loop.reset();

            // And then by the pipe, on the read that was left queued.
            let second = connection
                .wait_for_bytes(&mut buffer, &[&from_the_loop], Duration::from_secs(10))
                .expect("the second wait");
            (first, second, buffer)
        });

        let client = connected(&name);
        std::thread::sleep(Duration::from_millis(100));
        nudge.set();
        std::thread::sleep(Duration::from_millis(100));
        client.write_all(b"now").expect("write");

        let (first, second, buffer) = server.join().expect("server thread");
        assert_eq!(first, Waited::Other(0), "the event, at its own position");
        assert_eq!(second, Waited::Read(3), "{second:?}");
        assert_eq!(buffer, b"now", "the queued read was not lost or doubled");
    }

    /// A connection dropped with a read still in the kernel's hands.
    ///
    /// Nothing to assert beyond finishing: what this covers is that `Drop`
    /// takes the read back and waits for it before the buffer is freed. If it
    /// did not, this is the shape of program that corrupts memory somewhere
    /// else entirely, and it is worth having one that does it on purpose.
    #[test]
    fn a_connection_may_be_dropped_while_a_read_is_outstanding() {
        let name = unique_name("dropped");
        let server_name = name.clone();

        let server = std::thread::spawn(move || {
            let mut listener = PipeListener::new(&server_name, 4);
            let mut connection = listener.accept().expect("accept");
            let mut buffer = Vec::new();
            // Leaves a read queued and then goes out of scope with it.
            let waited = connection
                .wait_for_bytes(&mut buffer, &[], Duration::from_millis(50))
                .expect("the wait");
            assert_eq!(waited, Waited::Quiet);
            drop(connection);
        });

        let _client = connected(&name);
        server.join().expect("server thread");
    }

    /// How long a test waits for the other end before it fails instead of
    /// hanging.
    const PATIENCE: Duration = Duration::from_secs(5);

    /// Reads from `connection` until something has arrived, for at most
    /// [`PATIENCE`].
    fn some_bytes(connection: &mut PipeConnection) -> Vec<u8> {
        let deadline = std::time::Instant::now() + PATIENCE;
        let mut buffer = Vec::new();
        while buffer.is_empty() {
            assert!(
                std::time::Instant::now() <= deadline,
                "nothing arrived within {PATIENCE:?}"
            );
            connection.read_available(&mut buffer).expect("read");
            std::thread::sleep(POLL_INTERVAL);
        }
        buffer
    }

    /// Connects to `name`, trying until it can, for at most [`PATIENCE`].
    fn connected(name: &str) -> PipeConnection {
        let deadline = std::time::Instant::now() + PATIENCE;
        loop {
            match connect(name) {
                Ok(connection) => return connection,
                Err(error) if std::time::Instant::now() > deadline => {
                    panic!("could not connect: {error}")
                }
                Err(_) => std::thread::sleep(POLL_INTERVAL),
            }
        }
    }

    /// Between two connections the name is never free: the next instance is
    /// there before the connected one is handed out, so a second client
    /// connects without the server having asked again. Before, it found no
    /// instance at all until the next `accept`.
    ///
    /// And two listen there (ADR-0264): the one whose wait the accept took
    /// back, which still listens, and the one made in place of the
    /// connection handed out - so two clients get in, each at its first try.
    #[test]
    fn the_name_is_held_between_connections() {
        let name = unique_name("held");
        let mut listener = PipeListener::for_tests(&name, 4);
        // The service's list, and one entry more - never a list of its own.
        assert!(listener.sddl.starts_with(PIPE_SDDL), "{}", listener.sddl);
        let server_name = name.clone();
        let first = std::thread::spawn(move || {
            let connection = listener.accept().expect("accept");
            (listener, connection)
        });
        let _one = connected(&server_name);
        let (listener, _served) = first.join().expect("server thread");
        assert_eq!(listener.waiting.len(), LISTENING);

        // Once each, with no retry and no `accept` running: the instances
        // have to be there already. `open_client` and not `connect`, which
        // would wait for an instance to come free.
        let wide = path_of(&name);
        let again = open_client(&wide);
        let and_again = open_client(&wide);
        for opened in [&again, &and_again] {
            assert!(
                opened.is_ok(),
                "an instance did not listen after an accept: {:?}",
                opened.as_ref().err()
            );
        }
        for handle in [again, and_again].into_iter().flatten() {
            // SAFETY: the handle was opened just above, and is closed once.
            let _ = unsafe { windows::Win32::Foundation::CloseHandle(handle) };
        }
    }

    /// The path of this test run's pipe `name`, as `CreateFile` takes it.
    fn path_of(name: &str) -> Vec<u16> {
        format!(r"\\.\pipe\{name}")
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect()
    }

    /// ADR-0264, the case it was decided for: two clients that connect in the
    /// same moment both get in, each at its first try and with no `accept`
    /// running - two instances listen, made with the same list, the first
    /// alone with `FILE_FLAG_FIRST_PIPE_INSTANCE`, which would refuse the
    /// second on its own pipe. With one listening, the second was told
    /// `ERROR_PIPE_BUSY`. Both are then handed out, one by each `accept`, and
    /// each is served.
    #[test]
    fn two_clients_connecting_at_once_both_get_in() {
        let name = unique_name("two-at-once");
        let mut listener = PipeListener::for_tests(&name, 4);
        listener.listen().expect("the instances");
        assert_eq!(listener.waiting.len(), LISTENING);

        let wide = path_of(&name);
        let together = std::sync::Arc::new(std::sync::Barrier::new(2));
        let clients: Vec<_> = (0..2)
            .map(|_| {
                let (wide, together) = (wide.clone(), std::sync::Arc::clone(&together));
                std::thread::spawn(move || {
                    together.wait();
                    open_client(&wide).map(|handle| PipeConnection {
                        handle: handle.0 as isize,
                        reading: None,
                        overlapped: false,
                        stalled: std::sync::atomic::AtomicBool::new(false),
                        served: None,
                    })
                })
            })
            .collect();
        let mut clients: Vec<PipeConnection> = clients
            .into_iter()
            .map(|client| {
                client
                    .join()
                    .expect("client thread")
                    .expect("both get in at the first try")
            })
            .collect();

        // Kept until the clients have read their answers: a server's
        // connection dropped first would wait in its flush for them.
        let mut served = [
            listener.accept().expect("the first"),
            listener.accept().expect("the second"),
        ];
        for (at, client) in clients.iter().enumerate() {
            client
                .write_all(&[b'0' + u8::try_from(at).expect("a digit")])
                .expect("write");
        }
        let mut heard: Vec<u8> = served
            .iter_mut()
            .flat_map(|connection| {
                let bytes = some_bytes(connection);
                connection.write_all(&bytes).expect("the answer");
                bytes
            })
            .collect();
        heard.sort_unstable();
        assert_eq!(heard, b"01", "each connection handed out once");
        for client in &mut clients {
            assert_eq!(some_bytes(client).len(), 1, "each client is served");
        }
    }

    /// The other half of ADR-0264: an `accept` already waiting is woken by a
    /// client on either instance, and not only by one on the first of its
    /// list. Which instance a client finds is the kernel's choice, so the
    /// order of the list is turned round for a second round: whichever way
    /// the kernel chooses, one of the two rounds has the client on the second
    /// instance of the list while the `accept` waits.
    #[test]
    fn an_accept_waiting_is_woken_by_a_client_on_either_instance() {
        let name = unique_name("either");
        let mut listener = PipeListener::for_tests(&name, 4);
        let mut held = Vec::new();
        for turned in [false, true] {
            listener.listen().expect("the instances");
            if turned {
                listener.waiting.reverse();
            }
            let (handed, taken) = std::sync::mpsc::channel();
            let accepting = std::thread::spawn(move || {
                let accepted = listener.accept();
                let _ = handed.send(());
                (listener, accepted)
            });
            // Long enough that the accept has handed its waits to the kernel.
            std::thread::sleep(Duration::from_millis(200));
            held.push(connect(&name).expect("an instance listens"));
            taken
                .recv_timeout(PATIENCE)
                .expect("the accept was not woken by the client");
            let (back, accepted) = accepting.join().expect("server thread");
            held.push(accepted.expect("accepted"));
            listener = back;
        }
    }

    /// A client that connects and leaves at once is not a failure of the
    /// server: the instance is cleared and waited on again, and the next client
    /// gets through. Before, `accept` failed, and the service waited up to
    /// thirty seconds with no instance.
    #[test]
    fn a_client_that_leaves_at_once_is_not_a_failure() {
        let name = unique_name("leaves");
        let mut listener = PipeListener::for_tests(&name, 4);
        let server_name = name.clone();
        let first = std::thread::spawn(move || {
            let connection = listener.accept().expect("accept");
            (listener, connection)
        });
        let _one = connected(&server_name);
        let (mut listener, _served) = first.join().expect("server thread");

        // Onto the waiting instance, and gone before anybody looked.
        drop(connected(&name));

        let second = std::thread::spawn(move || listener.accept().map(|_| ()));
        let _two = connected(&name);
        assert!(
            second.join().expect("server thread").is_ok(),
            "a client that left at once ended the accept"
        );
    }

    /// A client that does not read cannot hold the service's thread: the write
    /// gives up after its deadline, and the connection is let go of without
    /// waiting for the client in the flush.
    #[test]
    fn a_write_to_a_client_that_does_not_read_gives_up() {
        let name = unique_name("deaf");
        let server_name = name.clone();
        let server = std::thread::spawn(move || {
            let mut listener = PipeListener::new(&server_name, 4);
            let connection = listener.accept().expect("accept");
            // Far more than the pipe's buffer holds, to a client that never
            // reads.
            let started = std::time::Instant::now();
            let written = connection.write_all(&vec![0u8; 4 * READ_CHUNK]);
            let took = started.elapsed();
            drop(connection);
            (written, took, started.elapsed())
        });
        let _deaf = connected(&name);

        let (written, took, gone) = server.join().expect("server thread");
        let error = written.expect_err("the write should have given up");
        assert!(error.to_string().contains("in time"), "{error}");
        assert!(took < Duration::from_secs(3), "gave up after {took:?}");
        assert!(gone < Duration::from_secs(3), "the drop waited: {gone:?}");
    }

    /// A connection given up on is dropped without waiting for a client that
    /// holds unread bytes in the pipe and does not read them. Without `abandon`
    /// the flush waits until the client reads or leaves, which here it does
    /// only after the five seconds below.
    #[test]
    fn an_abandoned_connection_does_not_wait_for_a_client_that_does_not_read() {
        let name = unique_name("abandoned");
        let server_name = name.clone();
        let (said, heard) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            let mut listener = PipeListener::new(&server_name, 4);
            let connection = listener.accept().expect("accept");
            // Small enough to land in the pipe's buffer at once: the write
            // completes, and the bytes wait there for a client that never
            // takes them.
            connection.write_all(&[0u8; 64]).expect("written");
            connection.abandon();
            let started = std::time::Instant::now();
            drop(connection);
            let _ = said.send(started.elapsed());
        });
        let deaf = connected(&name);

        let gone = heard.recv_timeout(Duration::from_secs(5));
        drop(deaf);
        server.join().expect("server thread");
        let gone = gone.expect("the drop waited for the client");
        assert!(gone < Duration::from_secs(1), "the drop took {gone:?}");
    }

    /// The same from the other end: a client dropping its connection does not
    /// wait for a service thread that has stopped reading. Its `Drop` flushed
    /// and waited until the service read what it had written, with no deadline.
    #[test]
    fn a_client_does_not_wait_for_a_service_that_does_not_read() {
        let name = unique_name("deaf-service");
        let server_name = name.clone();
        let (holding, held) = std::sync::mpsc::channel();
        let (release, released) = std::sync::mpsc::channel::<()>();
        let server = std::thread::spawn(move || {
            let mut listener = PipeListener::new(&server_name, 4);
            let connection = listener.accept().expect("accept");
            let _ = holding.send(());
            // Holds the connection and reads nothing until the test is done.
            let _ = released.recv_timeout(Duration::from_secs(10));
            connection.abandon();
            drop(connection);
        });
        let client = connected(&name);
        held.recv_timeout(Duration::from_secs(5)).expect("accepted");
        // Small enough to land in the pipe's buffer at once, where it waits
        // for a service that never takes it.
        client.write_all(&[0u8; 64]).expect("written");

        let (said, heard) = std::sync::mpsc::channel();
        let dropping = std::thread::spawn(move || {
            let started = std::time::Instant::now();
            drop(client);
            let _ = said.send(started.elapsed());
        });
        let gone = heard.recv_timeout(Duration::from_secs(5));
        let _ = release.send(());
        dropping.join().expect("dropping thread");
        server.join().expect("server thread");
        let gone = gone.expect("the client's drop waited for the service");
        assert!(gone < Duration::from_secs(1), "the drop took {gone:?}");
    }

    #[test]
    fn the_service_learns_who_is_calling() {
        // The identity the whole permission model rests on. The client here is
        // this test, so the answer has to be the account running it.
        let name = unique_name("identity");
        let server_name = name.clone();

        let server = std::thread::spawn(move || {
            let mut listener = PipeListener::new(&server_name, 4);
            let connection = listener.accept().expect("accept");
            connection.client()
        });

        let _client = connected(&name);

        let identity = server.join().expect("server thread").expect("identity");
        assert!(
            identity.user.contains('\\'),
            "expected DOMAIN\\user, got {}",
            identity.user
        );
        assert!(
            !identity.user.ends_with('\\'),
            "the account part is missing from {}",
            identity.user
        );
    }

    #[test]
    fn a_second_server_on_the_same_name_is_refused() {
        // Threat T3: a pipe of this name that already exists must be a visible
        // failure, not a quiet second server behind somebody else's.
        let name = unique_name("first-instance");
        let held_name = name.clone();

        let (ready, started) = std::sync::mpsc::channel();
        let holder = std::thread::spawn(move || {
            let mut listener = PipeListener::new(&held_name, 4);
            // Creating the instance is what claims the name; the accept blocks
            // afterwards, which is why the client below has to arrive.
            ready.send(()).expect("hand over");
            let _connection = listener.accept().expect("accept");
        });
        started.recv().expect("the holder to start");
        std::thread::sleep(POLL_INTERVAL * 5);

        let mut second = PipeListener::new(&name, 4);
        let refused = second.accept();

        // Let the holder finish so the test does not leave a thread behind.
        let _client = connect(&name);
        let _ = holder.join();

        assert!(refused.is_err(), "the second server should be refused");
    }

    /// Closes the instances a listener holds waiting, as creations that
    /// failed leave it: no instance of its own on the name.
    fn lose_the_waiting_instances(listener: &mut PipeListener) {
        use windows::Win32::Foundation::{CloseHandle, HANDLE};

        assert!(!listener.waiting.is_empty(), "an instance was waiting");
        for handle in listener.waiting.drain(..) {
            // SAFETY: the instance is the listener's, never handed out, and
            // taken out of it here, so nothing closes it a second time.
            let _ = unsafe { CloseHandle(HANDLE(handle as *mut core::ffi::c_void)) };
        }
    }

    /// Threat T3 after the first instance: a listener that has lost every
    /// instance of its own claims the name anew, and is refused while
    /// somebody else holds it - rather than quietly becoming one more
    /// instance of their pipe, under their list. The other holder's list
    /// here lets this account add instances, so it is the flag alone that
    /// refuses.
    #[test]
    fn a_name_taken_while_every_instance_was_lost_is_refused() {
        let name = unique_name("taken-in-the-gap");
        let mut listener = PipeListener::for_tests(&name, 4);
        let server_name = name.clone();
        let first = std::thread::spawn(move || {
            let connection = listener.accept().expect("accept");
            (listener, connection)
        });
        let one = connected(&server_name);
        let (mut listener, served) = first.join().expect("server thread");
        drop(served);
        drop(one);
        lose_the_waiting_instances(&mut listener);

        // Somebody else's pipe of the same name, in the gap.
        let mut other = PipeListener::for_tests(&name, 4);
        let claimed = other.create_instance().expect("the other claims the name");
        other.waiting.push(claimed);

        let refused = listener.accept();
        assert!(
            refused.is_err(),
            "an instance was added to somebody else's pipe"
        );
    }

    /// The other side of the same count: while one of its connections is
    /// still open, a listener that lost its waiting instance makes the next
    /// one without the flag, which would refuse it on its own pipe, and the
    /// next client gets through.
    #[test]
    fn an_instance_lost_while_a_connection_lives_is_made_again() {
        let name = unique_name("lost-while-served");
        let mut listener = PipeListener::for_tests(&name, 4);
        let server_name = name.clone();
        let first = std::thread::spawn(move || {
            let connection = listener.accept().expect("accept");
            (listener, connection)
        });
        let _one = connected(&server_name);
        let (mut listener, _served) = first.join().expect("server thread");
        lose_the_waiting_instances(&mut listener);

        let second = std::thread::spawn(move || listener.accept().map(|_| ()));
        let _two = connected(&name);
        assert!(
            second.join().expect("server thread").is_ok(),
            "the next instance was refused beside the listener's own"
        );
    }

    /// A client that finds every instance taken waits for the next one instead
    /// of failing at once with `ERROR_PIPE_BUSY` - which the window and the
    /// command line said as "the service cannot be reached".
    #[test]
    fn a_client_that_finds_every_instance_taken_waits_for_the_next() {
        let name = unique_name("busy");
        let mut listener = PipeListener::for_tests(&name, 4);
        let server_name = name.clone();
        let first = std::thread::spawn(move || {
            let connection = listener.accept().expect("accept");
            (listener, connection)
        });
        let _one = connected(&server_name);
        let (mut listener, _served) = first.join().expect("server thread");
        // The instances waiting are taken by clients nobody has accepted
        // yet: none is left (two since ADR-0264).
        let _taken: Vec<_> = (0..LISTENING)
            .map(|_| connect(&name).expect("a waiting instance"))
            .collect();

        // The acceptor comes round a moment later and makes the next one.
        let accepting = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            let connection = listener.accept().expect("accept");
            (listener, connection)
        });
        let started = std::time::Instant::now();
        let third = connect(&name);
        let waited = started.elapsed();
        let (_listener, _accepted) = accepting.join().expect("server thread");

        assert!(
            third.is_ok(),
            "a busy pipe failed the client: {:?}",
            third.err()
        );
        assert!(
            waited >= Duration::from_millis(200),
            "no instance was taken after all - the client did not wait: {waited:?}"
        );
    }

    /// And where none comes free, the client fails after its wait, not
    /// before and not never: the one further attempt is all.
    #[test]
    fn a_client_waits_for_a_busy_pipe_no_longer_than_its_patience() {
        let name = unique_name("busy-for-good");
        let mut listener = PipeListener::for_tests(&name, 4);
        let server_name = name.clone();
        let first = std::thread::spawn(move || {
            let connection = listener.accept().expect("accept");
            (listener, connection)
        });
        let _one = connected(&server_name);
        let (_listener, _served) = first.join().expect("server thread");
        let _taken: Vec<_> = (0..LISTENING)
            .map(|_| connect(&name).expect("a waiting instance"))
            .collect();

        let started = std::time::Instant::now();
        let third = connect(&name);
        let waited = started.elapsed();

        assert!(third.is_err(), "every instance is taken");
        assert!(
            waited + Duration::from_millis(100) >= BUSY_WITHIN,
            "it gave up before its patience: {waited:?}"
        );
        assert!(
            waited < BUSY_WITHIN + Duration::from_secs(3),
            "it waited past its patience: {waited:?}"
        );
    }

    /// On a client's handle, which is not overlapped, a wait answers at once -
    /// with what has arrived, or quiet - instead of blocking in a synchronous
    /// read past its time until the other end writes.
    #[test]
    fn a_wait_on_a_client_s_handle_answers_at_once() {
        let name = unique_name("client-wait");
        let server_name = name.clone();
        let (accepted, ready) = std::sync::mpsc::channel();
        let (write, written) = std::sync::mpsc::channel::<()>();
        let server = std::thread::spawn(move || {
            let mut listener = PipeListener::new(&server_name, 4);
            let connection = listener.accept().expect("accept");
            let _ = accepted.send(());
            // Writes only when the test says, and at the latest after two
            // seconds - so that a wait which blocks comes back with bytes,
            // late, rather than hanging the run.
            let _ = written.recv_timeout(Duration::from_secs(2));
            connection.write_all(b"late").expect("write");
            let _ = written.recv_timeout(Duration::from_secs(5));
        });
        let mut client = connected(&name);
        ready.recv_timeout(PATIENCE).expect("accepted");

        let mut buffer = Vec::new();
        let started = std::time::Instant::now();
        let quiet = client
            .wait_for_bytes(&mut buffer, &[], Duration::from_secs(10))
            .expect("the wait");
        let took = started.elapsed();
        assert_eq!(quiet, Waited::Quiet, "{buffer:?}");
        assert!(took < Duration::from_secs(1), "it blocked for {took:?}");

        let _ = write.send(());
        let deadline = std::time::Instant::now() + PATIENCE;
        let read = loop {
            let waited = client
                .wait_for_bytes(&mut buffer, &[], Duration::from_secs(10))
                .expect("the wait");
            if waited != Waited::Quiet || std::time::Instant::now() > deadline {
                break waited;
            }
            std::thread::sleep(POLL_INTERVAL);
        };
        assert_eq!(read, Waited::Read(4));
        assert_eq!(buffer, b"late");

        let _ = write.send(());
        drop(client);
        server.join().expect("server thread");
    }

    /// The server is the service only where its process is the one the service
    /// control manager names **and** it runs in session 0, where every service
    /// runs and no standard user can start a process. The process alone decided
    /// it until 2026-11-14.
    #[test]
    fn a_server_outside_session_0_is_not_the_service() {
        assert_eq!(trust_of(4242, 0, Some(4242)), ServerTrust::Service);
        assert_eq!(
            trust_of(4242, 1, Some(4242)),
            ServerTrust::Other {
                server: 4242,
                service: 4242,
                session: 1
            },
            "the right number in a user's session"
        );
        assert_eq!(
            trust_of(4242, 0, Some(7)),
            ServerTrust::Other {
                server: 4242,
                service: 7,
                session: 0
            }
        );
        assert!(!trust_of(4242, 1, Some(4242)).accepted());
        // A service that is not running cannot be compared against, in any
        // session - and a debug build still accepts that, for `hwcockpitd
        // --console`.
        assert_eq!(trust_of(4242, 1, None), ServerTrust::Unverifiable);
        assert_eq!(trust_of(4242, 0, None), ServerTrust::Unverifiable);
        assert_eq!(trust_of(4242, 1, None).accepted(), cfg!(debug_assertions));
    }

    /// What the window's log says of a server it refused: the two process
    /// numbers and the session, which is what tells a wrong process from
    /// the right one in a user's session (decided on 2026-11-15).
    #[test]
    fn a_refused_server_is_said_with_its_process_and_session() {
        assert_eq!(
            trust_of(4242, 1, Some(4242)).to_string(),
            "process 4242 in session 1 answers, and the service runs as process 4242"
        );
        assert_eq!(
            trust_of(4242, 0, Some(7)).to_string(),
            "process 4242 in session 0 answers, and the service runs as process 7"
        );
        assert!(
            trust_of(4242, 1, None)
                .to_string()
                .contains("not installed or not running")
        );
    }

    /// A name nobody listens on is told apart from a pipe that would not be
    /// opened: the first is a service that is not running, which the window
    /// does not log; the second is said once (decided on 2026-11-15).
    #[test]
    fn a_name_nobody_listens_on_is_told_apart_from_a_pipe_refused() {
        let absent = connect(&unique_name("nobody-listens")).expect_err("nobody listens");
        assert!(nobody_listens(&absent), "{absent}");

        let refused = |code: windows::Win32::Foundation::WIN32_ERROR| PlatformError::Call {
            call: "CreateFile",
            source: std::io::Error::from(windows::core::Error::from(code.to_hresult())),
        };
        assert!(!nobody_listens(&refused(
            windows::Win32::Foundation::ERROR_ACCESS_DENIED
        )));
        assert!(!nobody_listens(&refused(
            windows::Win32::Foundation::ERROR_PIPE_BUSY
        )));
        assert!(nobody_listens(&refused(
            windows::Win32::Foundation::ERROR_FILE_NOT_FOUND
        )));
    }

    /// And the session is read from a client's handle, with the rights a
    /// client opens it with: the server here is this process, so the server
    /// session the client is told is the session the server is told its
    /// client runs in.
    #[test]
    fn a_client_learns_the_session_its_server_runs_in() {
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::Pipes::GetNamedPipeClientSessionId;

        let name = unique_name("server-session");
        let server_name = name.clone();
        let (told, heard) = std::sync::mpsc::channel();
        let (done, finished) = std::sync::mpsc::channel::<()>();
        let server = std::thread::spawn(move || {
            let mut listener = PipeListener::new(&server_name, 4);
            let connection = listener.accept().expect("accept");
            let mut session = u32::MAX;
            // SAFETY: the handle is this connection's and open; the out
            // parameter is a local that outlives the call.
            unsafe {
                GetNamedPipeClientSessionId(
                    HANDLE(connection.handle as *mut core::ffi::c_void),
                    &raw mut session,
                )
            }
            .expect("the client's session");
            let _ = told.send(session);
            let _ = finished.recv_timeout(Duration::from_secs(5));
        });
        let client = connected(&name);
        let (process, session) = server_of(&client).expect("the server");
        let theirs = heard.recv_timeout(PATIENCE).expect("the server's answer");
        let _ = done.send(());
        drop(client);
        server.join().expect("server thread");

        assert_eq!(process, std::process::id());
        assert_eq!(session, theirs);
    }
}
