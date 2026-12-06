// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The pipe, and one thread per conversation.
//!
//! Accepting, serving and ending a connection: what ADR-0061 calls the first
//! three steps, and what turned from looking into sleeping. Cut
//! out of `ipc.rs` by ADR-0070.
//!
//! The thread here is the one that must never be able to hold up the control
//! loop. It never takes the hardware lock, it reads from a board the loop
//! writes (`super::board`), and it sleeps on handles rather than on a clock.

use std::time::{Duration, Instant};

use hwcockpit_ipc::Backoff;
use hwcockpit_ipc::error_code as code;
use hwcockpit_ipc::{ConsentRequest, Decoder, Notification, Response, Right, RpcError};
use hwcockpit_platform::PlatformError;
use hwcockpit_platform::pipe::{PipeConnection, PipeListener};
use hwcockpit_platform::service::Stopping;
use tracing::{debug, error, info, warn};

use crate::eventlog::{Event, report};

use super::rights::rights_of;
use super::session::{MAX_CONNECTIONS, MAX_PER_ACCOUNT, OPEN_PLACES, SPARE_INSTANCES, overstayed};
use super::{
    After, Call, Clients, ConfigChanged, News, Params, Refusal, Refused, Service, Session,
    SessionRights, answer, to_value, turned_away,
};

/// How long to wait after the first failure to accept a connection, and how
/// long at most (ADR-0061).
///
/// The short wait is for the fault that is over by the next look;
/// doubling up to the long one is for the fault that is not, so that a pipe
/// name held by another process for an hour costs two log lines a minute
/// instead of a spinning thread. Nothing joins this thread, so a wait here
/// delays no shutdown.
const ACCEPT_RETRY_MIN: Duration = Duration::from_millis(100);

const ACCEPT_RETRY_MAX: Duration = Duration::from_secs(30);

/// How many requests one connection may make per second.
///
/// Threat T11: a client that floods the service must lose its connection, not
/// the service its control loop. Generous for anything a person drives and far
/// below what a loop would produce.
const MAX_REQUESTS_PER_SECOND: u32 = 100;

/// How many bytes of requests one connection may send per second.
///
/// The request rate alone let a connection send a hundred frames of 4 MiB a
/// second, every one of them parsed whole before its method is even known -
/// and a reader may hold eight connections. Two whole frames a second are
/// room for the largest import and the check before it; what a window or a
/// command line sends besides is a few kilobytes.
const MAX_BYTES_PER_SECOND: usize = 2 * hwcockpit_ipc::MAX_FRAME_BYTES;

/// The largest message a connection may send before it has greeted (decided
/// on 2026-11-14).
///
/// The first message has to be the greeting (`ipc.md`, section 3), and a
/// greeting is the protocol's version and three short names: some 130 bytes
/// from the window or the command line, not much more from a program. Before
/// it, a connection could still announce four mebibytes and have the service
/// collect them - for a message that is refused unread once it is whole.
/// Held to this, a longer one is refused at its length, as an oversized frame
/// is; after the greeting every message may have the whole frame again.
const UNGREETED_FRAME_BYTES: usize = 16 * 1024;

/// What one connection has sent in the second that runs: requests and bytes,
/// held to [`MAX_REQUESTS_PER_SECOND`] and [`MAX_BYTES_PER_SECOND`].
#[derive(Debug)]
struct Budget {
    since: Instant,
    requests: u32,
    bytes: usize,
}

/// Whether a request was within its connection's [`Budget`], and which of
/// the two limits it went over if not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spent {
    Within,
    TooMany,
    TooMuch,
}

impl Budget {
    /// Nothing spent, the second starting at `now`.
    const fn new(now: Instant) -> Self {
        Self {
            since: now,
            requests: 0,
            bytes: 0,
        }
    }

    /// One request of `bytes` at `now`: a new second begins a second after
    /// the last one began.
    fn spend(&mut self, bytes: usize, now: Instant) -> Spent {
        if now.saturating_duration_since(self.since) >= Duration::from_secs(1) {
            *self = Self::new(now);
        }
        self.requests = self.requests.saturating_add(1);
        self.bytes = self.bytes.saturating_add(bytes);
        if self.requests > MAX_REQUESTS_PER_SECOND {
            Spent::TooMany
        } else if self.bytes > MAX_BYTES_PER_SECOND {
            Spent::TooMuch
        } else {
            Spent::Within
        }
    }
}

/// Starts the server on its own threads.
///
/// Returns once the pipe is listening. The acceptor and the connections are
/// not joined: the process ends with the service, and a thread blocked on a
/// client that never speaks has nothing to finish.
pub(crate) fn start(name: &str, service: Service, stopping: Stopping) {
    // More instances than places, so that the refusal below can happen at all:
    // see `SPARE_INSTANCES`.
    let instances = u32::try_from(MAX_CONNECTIONS + SPARE_INSTANCES).unwrap_or(1);
    let mut listener = PipeListener::new(name, instances);
    let connected = Clients::default();
    let pipe_name = name.to_owned();

    // The refusals' counts are said without a client as well (ADR-0202). A
    // thread that cannot be started leaves them to the requests and
    // connections, as before.
    let refusals = service.refusals.clone();
    let stop = stopping.clone();
    let timed = std::thread::Builder::new()
        .name("hwcockpit-refusals".to_owned())
        .spawn(move || refusals.say_until_stopped(|interval| stop.wait(interval), Instant::now));
    if let Err(error) = timed {
        warn!(problem = %error, "the refusals' counts are said only when a client asks");
    }

    let started = std::thread::Builder::new()
        .name("hwcockpit-ipc".to_owned())
        .spawn(move || {
            info!(pipe = pipe_name.as_str(), "IPC server listening");
            let stop = stopping.clone();
            accept_until_stopped(
                &stop,
                || listener.accept(),
                |connection| {
                    serve_connection(connection, service.clone(), stopping.clone(), &connected);
                },
                std::thread::sleep,
            );
        });

    if let Err(error) = started {
        error!(problem = %error, "no IPC server - the interface and the command line cannot connect");
    }
}

/// Takes connections until somebody asks the service to stop.
///
/// Where accepting comes from, what happens to a connection and how the wait
/// is spent are all parameters, so that a test can make accepting fail: that a
/// failure does **not** end this loop is the whole of ADR-0061's first step,
/// and from outside a running service it cannot be seen at all. A test that
/// really slept would need half a minute to reach the longest wait.
fn accept_until_stopped<T, E: std::fmt::Display>(
    stopping: &Stopping,
    mut accept: impl FnMut() -> Result<T, E>,
    mut serve: impl FnMut(T),
    mut rest: impl FnMut(Duration),
) {
    let mut wait = ACCEPT_RETRY_MIN;
    loop {
        match accept() {
            Ok(connection) => {
                // A success ends the run of failures, so that a fault an hour
                // from now starts from the short wait again instead of
                // inheriting a wait somebody else's fault earned.
                wait = ACCEPT_RETRY_MIN;
                if stopping.asked() {
                    break;
                }
                serve(connection);
            }
            Err(error) => {
                if stopping.asked() {
                    break;
                }
                // Retried rather than given up on (ADR-0061). Creating
                // the next pipe instance usually fails because the name is
                // taken or the rights are wrong, and both of those do need a
                // person - but "needs a person" is not "stays broken until
                // somebody restarts the service", which is what ending this
                // thread meant. Whoever holds the name may also let go of it,
                // and then the server should come back by itself.
                //
                // Reported once per run of failures rather than once per
                // attempt: the interface being unreachable is one event,
                // however many attempts were made.
                if wait == ACCEPT_RETRY_MIN {
                    report!(
                        Event::IpcUnreachable,
                        problem = %error,
                        "the IPC server cannot accept connections - the interface and the command line cannot reach the service"
                    );
                } else {
                    warn!(problem = %error, wait_ms = wait.as_millis(), "still cannot accept - waiting");
                }
                rest(wait);
                wait = wait.saturating_mul(2).min(ACCEPT_RETRY_MAX);
            }
        }
    }
}

/// Hands one connection to a thread of its own.
fn serve_connection(
    connection: PipeConnection,
    service: Service,
    stopping: Stopping,
    connected: &Clients,
) {
    // Who it is comes first now, because the quota is per account and there is
    // no way to ask about a place without knowing whose it would be. ADR-0061
    // names the cost: this runs before the handshake, on the accept thread.
    // It is a token lookup on a local pipe, and the alternative is a limit
    // that one account can take all of.
    let identity = match connection.client() {
        Ok(identity) => identity,
        Err(error @ PlatformError::StillImpersonating { .. }) => {
            // This thread still runs as the client. Not one more line of the
            // service on it: the control loop hands everything back and ends
            // the process, and the thread waits for that.
            error!(problem = %error, "a thread still runs as a client - stopping the service");
            crate::panic::give_up();
            loop {
                std::thread::park();
            }
        }
        Err(error) => {
            // Without an identity every request would run as SYSTEM. The
            // connection ends here (`security-model.md`, 3.2).
            error!(problem = %error, "could not establish who is connecting - closing");
            return;
        }
    };

    // The rights before the place (ADR-0264): two of the places are kept for
    // a session that may manage, so the admission has to know whether this
    // one may. `manage` comes from the token alone - elevated and an
    // administrator -, so nothing changes it while the connection lives; what
    // a change to the list of operators finds again later (`rights_again`) is
    // `operate`, and the place stays the one taken here.
    let rights = rights_of(&identity, &service.settings.current().security);

    // Dropped, which disconnects it. Saying no by closing is enough: a client
    // that cannot connect learns it at once.
    let now = Instant::now();
    service.refusals.say_over(now);
    let place = match connected.admit(&identity.user, &rights) {
        Ok(place) => place,
        Err(Refused::Full) => {
            // The first of a minute per account, the rest as a number: an
            // account that connects in a loop is one line a minute (ADR-0202).
            // The limit is the places this session could have had: every one
            // for a session that may manage, the open ones for any other.
            let limit = if rights.contains(&Right::Manage) {
                MAX_CONNECTIONS
            } else {
                OPEN_PLACES
            };
            if let Some(held_back) = service
                .refusals
                .note(refused(&identity.user, "too_many_clients"), now)
            {
                warn!(limit, held_back, "too many clients - refusing one");
            }
            return;
        }
        Err(Refused::AccountFull) => {
            // Said at `warn`: one account taking its whole share is either
            // somebody debugging or somebody trying, and the two look the
            // same from here. The account in the audit only
            // (ADR-0203); the first of a minute, the rest as a number
            // (ADR-0202).
            if let Some(held_back) = service
                .refusals
                .note(refused(&identity.user, "account_full"), now)
            {
                warn!(
                    limit = MAX_PER_ACCOUNT,
                    held_back,
                    "an account already holds as many connections as it may - refusing one"
                );
                warn!(
                    target: super::AUDIT,
                    user = identity.user.as_str(),
                    limit = MAX_PER_ACCOUNT,
                    held_back,
                    "connection refused: this account holds as many as it may"
                );
            }
            return;
        }
    };

    // What the configuration is at this moment, so the first turn of the
    // loop below does not announce a change nobody made. The same for
    // calibrations: a window that opens is told what happens from now on,
    // not how one ended an hour ago.
    let mut session = Session::new(identity.user.clone(), rights, service.settings.revision())
        .of(identity.clone());
    session.calibration_seq = service.calibrations.seq();
    let span = connection_span(session.id);
    span.in_scope(|| {
        info!(
            elevated = identity.elevated,
            rights = session.rights.len(),
            connected = connected.total(),
            kept = place.kept(),
            "client connected"
        );
        // Which account the session is: said in the audit, which only an
        // administrator reads, and nowhere else - every other line names
        // the session's number (ADR-0203).
        info!(
            target: super::AUDIT,
            user = identity.user.as_str(),
            elevated = identity.elevated,
            "client connected"
        );
    });

    let spawned = std::thread::Builder::new()
        .name("hwcockpit-ipc-client".to_owned())
        .spawn(move || {
            let _conversation = span.entered();
            // Held for the length of the conversation and given back by
            // dropping, whichever way it ends.
            let _place = place;
            let mut connection = connection;
            // A panic anywhere in the conversation - a request, a frame -
            // closes this connection and nothing else (ADR-0085). It
            // used to end the service, which any reader could make it do.
            if crate::panic::contained(|| {
                converse(
                    &mut connection,
                    &service,
                    &mut session,
                    &stopping,
                    Instant::now(),
                );
            })
            .is_none()
            {
                warn!("the conversation panicked - closing this connection");
            }
            // Whatever this session held ends with it (`ipc.md`, section 7).
            // A window that crashed must not leave a fan ramping.
            service.calibrations.disconnected(session.id);
            // And a program's request waiting to be allowed: it goes with
            // the session that asked, and the program asks again when it
            // connects again (ADR-0268). An approval stays.
            service.facts.external.disconnected(session.id);
            info!("client disconnected");
        });

    if spawned.is_err() {
        // The place went with the closure that could not be started, so it is
        // already back.
        error!("could not start a thread for a client");
    }
}

/// Finds the rights of `session` again after a stored change, against the
/// groups its token showed when it connected (ADR-0208). Returns the new
/// ones where they differ from what the session held, having put them in
/// its place; `None` where nothing changed.
///
/// A session that loses the right to operate loses what it was doing with
/// it - a calibration, an identification, a proof run - as on a lost lease.
/// Until 2026-10-25 the rights held for the life of the connection, and an
/// account taken off the list drove fans until its window closed.
fn rights_again(service: &Service, session: &mut Session) -> Option<Vec<Right>> {
    let identity = session.identity.as_ref()?;
    let rights = rights_of(identity, &service.settings.current().security);
    if rights == session.rights {
        return None;
    }
    let lost = session.may(Right::Operate) && !rights.contains(&Right::Operate);
    session.rights.clone_from(&rights);
    info!(
        session = session.id,
        rights = ?rights,
        "the list of operators changed what this session may do"
    );
    if lost {
        service.calibrations.disconnected(session.id);
    }
    Some(rights)
}

/// Who changed the configuration, as `config.changed` tells it to `session`:
/// to a session that may operate, and to nobody else - a reader learns of the
/// change, not of the account (ADR-0203).
fn told_who(by: Option<String>, session: &Session) -> Option<String> {
    by.filter(|_| session.may(Right::Operate))
}

/// A connection refused or closed, as the throttle counts it: per account and
/// reason (ADR-0202).
fn refused(user: &str, why: &'static str) -> Refusal {
    Refusal::Connection {
        user: user.to_owned(),
        why,
    }
}

/// The span every line of one connection is said in, `connection{session=...}`:
/// which connection it was, on every line from "client connected" to
/// "client disconnected". At `warn` for the reason
/// [`crate::control::cycle_span`] gives.
///
/// The session's number and not its account: the log every user may read
/// names nobody, and the audit's "client connected" says which account a
/// number is (ADR-0203). It carried `user` until 2026-10-25.
pub(crate) fn connection_span(session: u64) -> tracing::Span {
    tracing::warn_span!("connection", session)
}

/// Reads requests, answers them, and pushes frames, until one side is done.
///
/// `opened` is when the connection was accepted, and its clocks start there
/// - a test starts them in the past.
fn converse(
    connection: &mut PipeConnection,
    service: &Service,
    session: &mut Session,
    stopping: &Stopping,
    opened: Instant,
) {
    let mut decoder = Decoder::new();
    // Held to what a greeting needs until there has been one, and let go of
    // the moment there has, before the next message is taken from the
    // decoder - one that came right behind the greeting included.
    if !session.greeted {
        decoder.limit_to(UNGREETED_FRAME_BYTES);
    }
    let mut incoming = Vec::new();
    let mut budget = Budget::new(Instant::now());
    // The two clocks of ADR-0061's third step. A connection that never speaks
    // holds a place and a thread for as long as the service runs, and a place
    // held for nobody is the whole of it.
    let mut heard = opened;
    // How long to wait between looks. It lengthens while the
    // connection is quiet and drops back the moment anything passes either
    // way, so an idle window costs a handful of wakeups a second instead of
    // fifty - and a busy one is served as quickly as before.
    // Where a wait cannot be built from handles, this paces the looking
    // instead - see `sleep_until_something_happens`.
    let mut backoff = Backoff::new();
    // This connection's own news of a cycle, for as long as it lives.
    #[cfg(windows)]
    let published = service.board.listen();
    #[cfg(not(windows))]
    let published: Option<()> = None;

    // The deadlines are looked at once what has arrived is read and its
    // frames are in hand, not before. They
    // were looked at first, at the top of a pass - and a request that came
    // while the thread slept is in the decoder by then, or in the pipe: after
    // a standby of more than a minute the clock said "idle" and the session
    // was closed with its request waiting to be read.
    //
    // Twice, so that neither limit softens. With each frame, before it is
    // answered: `heard` has just been set, so only the greeting's limit can
    // close it - a greeting that comes after its five seconds is refused as
    // it was, even when it is the frame in hand. And once the frames are
    // done, for a connection that sent none.
    while !stopping.asked() {
        let mut quiet = true;

        incoming.clear();
        match connection.read_available(&mut incoming) {
            Ok(0) => {}
            Ok(_) => {
                quiet = false;
                decoder.push(&incoming);
            }
            // The client has gone. Ordinary, and not worth a warning.
            Err(error) => {
                debug!(problem = %error, "the connection ended");
                return;
            }
        }

        loop {
            match decoder.next_frame() {
                Ok(Some(payload)) => {
                    heard = Instant::now();
                    if let Some(why) = overstayed(session, opened, heard) {
                        close_overstayed(connection, session, why);
                        return;
                    }
                    let spent = budget.spend(payload.len(), heard);
                    if spent != Spent::Within {
                        say_overspent(service, session, spent);
                        connection.abandon();
                        return;
                    }

                    if handle(connection, service, session, &payload) == After::Close {
                        // The answer saying why is in the pipe. Dropped
                        // straight away, the connection would flush first,
                        // waiting for the client to read it with no deadline
                        // at all - a client that keeps its handle and
                        // never reads held this thread and its account's place
                        // for good.
                        let_the_last_word_be_read(connection, stopping);
                        return;
                    }
                    if session.greeted {
                        decoder.limit_to(hwcockpit_ipc::MAX_FRAME_BYTES);
                    }
                }
                Ok(None) => break,
                Err(error) => {
                    // A frame larger than the limit is not something to
                    // recover from: the stream is no longer trustworthy. The
                    // same for one larger than a greeting needs, before the
                    // greeting ([`UNGREETED_FRAME_BYTES`]).
                    if let Some(held_back) = service
                        .refusals
                        .note(refused(&session.user, "oversized"), Instant::now())
                    {
                        warn!(
                            problem = %error,
                            held_back, "oversized message - closing the connection"
                        );
                    }
                    connection.abandon();
                    return;
                }
            }
        }

        if let Some(why) = overstayed(session, opened, heard) {
            close_overstayed(connection, session, why);
            return;
        }

        // Before the state is looked at, not after the sleep that follows it.
        //
        // The order matters and the wrong one costs a frame. Reset here, then
        // read: a cycle published in between sets the event again, so the
        // sleep at the end of this pass returns at once and the next pass
        // sends it. Reset *after* waking instead, and a cycle that landed
        // between the reading and the reset is signalled to nobody - the
        // connection would sit until the cycle after it, or until the sleep
        // gave up on its own, which is a second and a half of a chart standing
        // still for no reason anybody could reproduce.
        #[cfg(windows)]
        if let Some(event) = &published {
            event.reset();
        }

        match push_what_changed(connection, service, session) {
            Pushed::Nothing => {}
            Pushed::Something => quiet = false,
            // A notification the pipe did not take - a client that took
            // nothing within the write's deadline - ends the connection, and
            // its way out must not wait in the flush for a client that does
            // not read either. One too large for a frame is left out and the
            // connection stays (`notify`; decided on 2026-11-14).
            Pushed::Gone => {
                connection.abandon();
                return;
            }
        }

        if quiet {
            sleep_until_something_happens(
                connection,
                published.as_deref(),
                stopping,
                &mut backoff,
                &mut decoder,
            );
        } else {
            backoff.reset();
        }
    }
    // The service stops: its way out must not wait for a client that does
    // not read.
    connection.abandon();
}

/// Closes a connection that overstayed one of its limits (ADR-0061),
/// saying which.
fn close_overstayed(connection: &PipeConnection, session: &Session, why: &'static str) {
    // At `info` and not `warn`: a window that was closed badly, a console
    // that was killed - these are the ordinary way a client ends, and the log
    // should not read like a fault.
    info!(
        session = session.id,
        why, "the connection said nothing for too long - closing"
    );
    // Not waited for on the way out: a client this quiet may well have
    // stopped reading too.
    connection.abandon();
}

/// How long a connection the service closes after an answer that says why -
/// an unreadable message, a first message that is not the greeting - waits
/// for the client to read that answer.
///
/// A client waiting for its answer reads it within milliseconds; a second is
/// plenty for that, and short enough that a client which never reads costs a
/// thread for no longer.
const LAST_WORD_WITHIN: Duration = Duration::from_secs(1);

/// Gives the client a moment to read the answer that says why its connection
/// ends, then lets go of it without the flush.
///
/// The wait ends early when the client hangs up - the read fails -, sends
/// anything more, which is not answered, or the service stops. Let go of
/// before the client read the answer, it would get a broken pipe instead of
/// the reason: what is unread in the pipe is lost when the service
/// disconnects.
#[cfg(windows)]
fn let_the_last_word_be_read(connection: &mut PipeConnection, stopping: &Stopping) {
    if let Some(stop) = stopping.event() {
        let mut ignored = Vec::new();
        let _ = connection.wait_for_bytes(&mut ignored, &[stop], LAST_WORD_WITHIN);
    }
    connection.abandon();
}

/// The same, for a build that is not Windows: nothing to wait on.
#[cfg(not(windows))]
fn let_the_last_word_be_read(connection: &mut PipeConnection, _stopping: &Stopping) {
    connection.abandon();
}

/// Says why a connection that went over its [`Budget`] is closed: the first
/// of a minute per account and reason, the rest as a number (ADR-0202).
fn say_overspent(service: &Service, session: &Session, spent: Spent) {
    let why = match spent {
        Spent::Within => return,
        Spent::TooMany => "flooding",
        Spent::TooMuch => "too_much",
    };
    let Some(held_back) = service
        .refusals
        .note(refused(&session.user, why), Instant::now())
    else {
        return;
    };
    if spent == Spent::TooMany {
        warn!(
            session = session.id,
            limit = MAX_REQUESTS_PER_SECOND,
            held_back,
            "a client is flooding the service - closing its connection"
        );
    } else {
        warn!(
            session = session.id,
            limit = MAX_BYTES_PER_SECOND,
            held_back,
            "a client sends more than a connection may in a second - closing its connection"
        );
    }
}

/// Sleeps until a request arrives, a cycle is published, or a stop is asked
/// for - and looks at nothing in between.
///
/// This is where the polling ended. The three things a quiet connection is
/// waiting for are all handles now: the read is queued with the kernel
/// (`FILE_FLAG_OVERLAPPED`), the loop sets an event when it publishes a cycle,
/// and `Stopping` has carried one since ADR-0060. `WaitForMultipleObjects`
/// takes the three and the thread costs nothing until one of them happens.
///
/// The patience is a cycle and a half rather than forever, and that is the
/// one thing still measured by a clock: the deadlines in `overstayed` have to
/// be looked at even by a connection that nobody is talking to and that has
/// not subscribed to anything. Once every second and a half, for a connection
/// doing nothing, against fifty times a second before.
///
/// Where the events could not be made - an old system, a refusal - it falls
/// back to the paced looking that came before, which is worse and not wrong.
#[cfg(windows)]
fn sleep_until_something_happens(
    connection: &mut PipeConnection,
    published: Option<&hwcockpit_platform::waitable::Event>,
    stopping: &Stopping,
    backoff: &mut Backoff,
    decoder: &mut Decoder,
) {
    let (Some(stop), Some(published)) = (stopping.event(), published) else {
        backoff.wait();
        return;
    };

    // What ends the sleep may be the bytes themselves, and then they are in
    // hand: the read completed, and asking the pipe again would find nothing
    // because this already has it. So they go straight to the decoder, and the
    // next pass takes them from there - which keeps the rate limit, the
    // deadlines and the handling in the one place they were always in.
    //
    // Losing them here instead would be a message that vanished, on a
    // connection that then sat waiting for the next one.
    let mut arrived = Vec::new();
    let _ = connection.wait_for_bytes(&mut arrived, &[stop, published], IDLE_LOOK);
    if !arrived.is_empty() {
        decoder.push(&arrived);
    }
    backoff.reset();
}

/// The same, for a build that is not Windows: there are no handles to wait on,
/// so the looking is paced instead (`hwcockpit_ipc::Backoff`).
#[cfg(not(windows))]
fn sleep_until_something_happens(
    _connection: &mut PipeConnection,
    _published: Option<&()>,
    _stopping: &Stopping,
    backoff: &mut Backoff,
    _decoder: &mut Decoder,
) {
    backoff.wait();
}

/// How long a quiet connection sleeps before looking at its own deadlines.
///
/// A cycle and a half at the default rate. Nothing about the protocol needs
/// it: requests, frames and the stop all wake the thread on their own. What
/// needs it is `overstayed` - the greeting and idle limits from ADR-0061,
/// which are about a connection that says nothing at all and so cannot be
/// measured by anything the connection does.
#[cfg(windows)]
const IDLE_LOOK: Duration = Duration::from_millis(1500);

/// What a look at the shared state led to.
#[derive(Debug, PartialEq, Eq)]
enum Pushed {
    /// Nothing had changed; the connection may wait longer before the next
    /// look.
    Nothing,
    /// A notification went out.
    Something,
    /// The other end is gone.
    Gone,
}

/// Sends what has changed since this session last heard about it.
///
/// Three questions, each asked with its cheap half first: a sequence number
/// or a revision decides before a frame is built, news copied or a name
/// cloned. A connection asks this many times a second and the answer is
/// usually "nothing", which is what the cheap halves are for.
fn push_what_changed(
    connection: &PipeConnection,
    service: &Service,
    session: &mut Session,
) -> Pushed {
    let mut pushed = false;

    if session.subscribed
        && let Some((seq, frame)) = service.board.frame_after(session.sent_seq)
    {
        pushed = true;
        session.sent_seq = seq;
        // Already framed, and shared with every other connection.
        if connection.write_all(&frame).is_err() {
            return Pushed::Gone;
        }
    }

    // How a calibration or an identification is going, to every session
    // that has greeted (F-055): a second window watching a fan that
    // suddenly ramps should be able to see why.
    if session.greeted
        && let Some((news_seq, news)) = service.calibrations.news_after(session.calibration_seq)
    {
        pushed = true;
        session.calibration_seq = news_seq;
        // A progress that could not be written is said in the log by
        // `to_value` and not sent; the next one is.
        let notification = news.and_then(|news| match news {
            News::Calibration(progress) => to_value(&progress)
                .ok()
                .map(|params| ("calibration.progress", params)),
            News::Identification(progress) => to_value(&progress)
                .ok()
                .map(|params| ("identify.progress", params)),
            News::Proof(progress) => to_value(&progress)
                .ok()
                .map(|params| ("proof.progress", params)),
        });
        if let Some((method, params)) = notification
            && notify(connection, service, session, method, params).is_err()
        {
            return Pushed::Gone;
        }
    }

    // Somebody else changed the configuration. Told to every session
    // rather than only to those watching frames: a window in the tray
    // still has an editor open behind it (`ipc.md`, section 5).
    //
    // The revision alone first: `change` clones the name of whoever made
    // it, and at fifty looks a second that is a string per look for a
    // question whose answer is almost always no.
    if service.settings.revision() != session.known_revision {
        let (revision, by) = service.settings.change();
        let by = told_who(by, session);
        pushed = true;
        session.known_revision = revision;
        debug!(
            session = session.id,
            revision, "told of a configuration change"
        );
        if let Ok(params) = to_value(&ConfigChanged { revision, by })
            && notify(connection, service, session, "config.changed", params).is_err()
        {
            return Pushed::Gone;
        }
        if let Some(rights) = rights_again(service, session)
            && let Ok(params) = to_value(&SessionRights { rights })
            && notify(connection, service, session, "session.rights", params).is_err()
        {
            return Pushed::Gone;
        }
    }

    // The processor's throttling point moved and the service follows it
    // (ADR-0151): what `system.info` says of the processor and of the rule
    // has changed, and a window asks again. One look at a shared count.
    // And a chip proven on this machine (ADR-0173): `system.info` says
    // `proven` for it from now on. One count for both, as either is reason
    // enough to ask again. And a USB device that came or went, or proved
    // itself (ADR-0182): `system.info` lists it from now on. And the
    // embedded controller switched on or off, or stopped (ADR-0181). And the
    // SMU's power table switched, checked or stopped (ADR-0183). And a
    // battery's new tag, the mains plugged or pulled, or battery saver
    // switched (ADR-0186). And the notebook's fans switched, opened or
    // stopped (ADR-0185).
    let throttle = service
        .facts
        .emergency
        .as_ref()
        .map_or(0, crate::emergency::Given::changes)
        .wrapping_add(service.facts.proven.changes())
        .wrapping_add(service.facts.usb.changes())
        .wrapping_add(service.facts.batteries.changes())
        .wrapping_add(service.facts.embedded_controller.changes())
        .wrapping_add(service.facts.notebook_fans.changes())
        .wrapping_add(service.facts.smu.changes())
        .wrapping_add(service.facts.power_plan.changes());
    let (known, tell) = throttle_news(session.known_throttle, throttle);
    session.known_throttle = Some(known);
    if tell {
        pushed = true;
        debug!(
            session = session.id,
            "told of a throttling point that moved"
        );
        let nothing = serde_json::json!({});
        if notify(connection, service, session, "system.changed", nothing).is_err() {
            return Pushed::Gone;
        }
    }

    match requests_told(connection, service, session) {
        Pushed::Gone => return Pushed::Gone,
        Pushed::Something => pushed = true,
        Pushed::Nothing => {}
    }

    if pushed {
        Pushed::Something
    } else {
        Pushed::Nothing
    }
}

/// Tells a session that may allow it of every program that asked to deliver
/// sensors since it last looked (ADR-0214), one notification per request.
fn requests_told(connection: &PipeConnection, service: &Service, session: &mut Session) -> Pushed {
    let told = requests_to_tell(service, session);
    if told.is_empty() {
        return Pushed::Nothing;
    }
    for request in told {
        if let Ok(params) = to_value(&request)
            && notify(
                connection,
                service,
                session,
                "api.consent_requested",
                params,
            )
            .is_err()
        {
            return Pushed::Gone;
        }
    }
    Pushed::Something
}

/// The requests a session is to be told of now: none for one that may not
/// allow them, which still learns the count, so that one given the right
/// later is not told of everything at once.
fn requests_to_tell(service: &Service, session: &mut Session) -> Vec<ConsentRequest> {
    let (known, told) = service.facts.external.news(session.known_asked);
    session.known_asked = Some(known);
    if session.may(Right::Operate) {
        told
    } else {
        Vec::new()
    }
}

/// Whether a session is to be told that the throttling point moved
/// (ADR-0151), and what it knows afterwards: nothing at the first look,
/// which only learns the count, and a word whenever the count is another
/// than the one it knows.
fn throttle_news(known: Option<u64>, now: u64) -> (u64, bool) {
    (now, known.is_some_and(|known| known != now))
}

/// Parses one message, answers it, and says whether to carry on.
fn handle(
    connection: &PipeConnection,
    service: &Service,
    session: &mut Session,
    payload: &[u8],
) -> After {
    let Some((response, after)) = answered(service, session, payload, |session, call| {
        answer(service, session, call)
    }) else {
        return After::Continue;
    };

    // A notification from the client never got here (`answer`). What is
    // left without an identifier is a message that could not be read, and
    // that is answered with `null` as JSON-RPC asks.
    let wanted = response.id.is_some() || response.error.is_some();
    if !wanted {
        return after;
    }
    let Err(unsent) = send(connection, &response) else {
        return after;
    };
    // Which request it answered, read again from the message: only here,
    // where something went wrong, and as the log may repeat it.
    let method = serde_json::from_slice::<Envelope>(payload)
        .map(|envelope| envelope.method)
        .unwrap_or_default();
    say_unsent(service, session, &unsent, super::spoken(&method));
    // An answer too large for a frame is answered with a refusal that says
    // so, and the connection stays: nothing of it went into the pipe, so the
    // stream is still whole. It used to close without a word, the cause said
    // nowhere.
    match unsent {
        Unsent::TooLarge(bytes) => {
            if send(connection, &too_large(response.id, bytes)).is_err() {
                After::Close
            } else {
                after
            }
        }
        Unsent::Unwritable(_) | Unsent::Gone => After::Close,
    }
}

/// The refusal in place of an answer larger than a frame may carry:
/// `internal_error`, which every client knows already, with the reason and
/// the two sizes in `data` (`ipc.md`, section 6).
fn too_large(id: Option<hwcockpit_ipc::Id>, bytes: usize) -> Response {
    Response::failed(
        id,
        RpcError::with_data(
            code::INTERNAL_ERROR,
            "internal_error",
            serde_json::json!({
                "reason": "too_large",
                "bytes": bytes,
                "max": hwcockpit_ipc::MAX_FRAME_BYTES,
            }),
        ),
    )
}

/// A request as the service reads it first: everything but its parameters.
///
/// A frame may carry four mebibytes, and read into `serde_json::Value` an
/// array of noughts takes some sixteen times that, in the memory of a
/// process that runs as LocalSystem - and it was read so before anybody knew
/// whether the session had greeted, whether the method exists or whether the
/// session may call it. This reads the fields [`hwcockpit_ipc::Request`]
/// reads, under the same names, in the same order and with the same
/// defaults, and reads the parameters as `Value` would read them - the same
/// limit of nesting, the same numbers, the same escapes - keeping nothing of
/// them ([`Skimmed`]). So a message this refuses is one that type refuses,
/// and one this reads is one it reads: the answers are the ones they were
/// (`the_envelope_reads_what_a_request_reads`,
/// `a_request_is_refused_before_its_parameters_are_read`). The parameters of
/// a request let through are read afterwards, from the message, straight
/// into the type of its method (`params_of` in `crates/hwcockpitd/src/ipc.rs`;
/// decided on 2026-11-14).
///
/// Not `serde_json::value::RawValue`: it checks less of a value than `Value`
/// does - an escape that is no character, a number out of range -, so some
/// messages refused whole would have been answered; and its feature, which
/// reaches every crate of the build, changes how every `Value` reads an
/// object whose first key is `serde_json`'s private token for it.
#[derive(Debug, serde::Deserialize)]
struct Envelope {
    jsonrpc: String,
    #[serde(default)]
    id: Option<hwcockpit_ipc::Id>,
    method: String,
    /// Read and checked, never kept.
    #[serde(default, rename = "params")]
    _params: Option<Skimmed>,
}

/// A JSON value read and let go of as it is read: what `Value` would accept,
/// and nothing kept of it.
///
/// Every part goes through `deserialize_any`, as `Value`'s own reading does,
/// so the parser checks what it checks there - the depth, a number out of
/// range, an escape that is no character, a key that is no string.
#[derive(Debug)]
struct Skimmed;

impl<'de> serde::Deserialize<'de> for Skimmed {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(Skimming)
    }
}

/// What reads a [`Skimmed`].
struct Skimming;

impl<'de> serde::de::Visitor<'de> for Skimming {
    type Value = Skimmed;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("any JSON value")
    }

    fn visit_bool<E>(self, _: bool) -> Result<Skimmed, E> {
        Ok(Skimmed)
    }

    fn visit_i64<E>(self, _: i64) -> Result<Skimmed, E> {
        Ok(Skimmed)
    }

    fn visit_u64<E>(self, _: u64) -> Result<Skimmed, E> {
        Ok(Skimmed)
    }

    fn visit_f64<E>(self, _: f64) -> Result<Skimmed, E> {
        Ok(Skimmed)
    }

    fn visit_str<E>(self, _: &str) -> Result<Skimmed, E> {
        Ok(Skimmed)
    }

    fn visit_none<E>(self) -> Result<Skimmed, E> {
        Ok(Skimmed)
    }

    fn visit_some<D: serde::Deserializer<'de>>(self, inner: D) -> Result<Skimmed, D::Error> {
        <Skimmed as serde::Deserialize>::deserialize(inner)
    }

    fn visit_unit<E>(self) -> Result<Skimmed, E> {
        Ok(Skimmed)
    }

    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut items: A) -> Result<Skimmed, A::Error> {
        while items.next_element::<Skimmed>()?.is_some() {}
        Ok(Skimmed)
    }

    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut entries: A) -> Result<Skimmed, A::Error> {
        while entries.next_key::<Skimmed>()?.is_some() {
            entries.next_value::<Skimmed>()?;
        }
        Ok(Skimmed)
    }
}

/// Reads one message and answers it, if it is one to answer - its
/// parameters last, and never into a `Value` (decided on
/// 2026-11-14).
///
/// The envelope first ([`Envelope`]). A notification, and a request
/// [`turned_away`] refuses - a session that has not greeted, a method the
/// protocol does not name, a right the session lacks, a method asked too
/// often -, is answered from the envelope alone, through [`answer`] as
/// before, with no parameters. A request let through is handed to `through` as a [`Call`] that carries
/// the message itself: the handler of its method reads the parameters from
/// it straight into the method's type (`params_of` in
/// `crates/hwcockpitd/src/ipc.rs`). `through` is [`answer`], and in a test
/// something that counts.
fn answered(
    service: &Service,
    session: &mut Session,
    payload: &[u8],
    through: impl FnOnce(&mut Session, &Call<'_>) -> Option<(Response, After)>,
) -> Option<(Response, After)> {
    let Ok(envelope) = serde_json::from_slice::<Envelope>(payload) else {
        return Some(unreadable());
    };
    let call = Call {
        jsonrpc: envelope.jsonrpc,
        id: envelope.id,
        method: envelope.method,
        params: Params::Message(payload),
    };
    if call.id.is_none() || turned_away(session, &call).is_some() {
        let unread = Call {
            params: Params::Read(None),
            ..call
        };
        return answer(service, session, &unread);
    }
    through(session, &call)
}

/// The answer to a message that cannot be read: `parse_error` with no
/// identifier, as JSON-RPC asks, and the connection closed.
fn unreadable() -> (Response, After) {
    (
        Response::failed(None, RpcError::new(code::PARSE_ERROR, "parse_error")),
        After::Close,
    )
}

/// Why a message could not be sent.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Unsent {
    /// It could not be written as JSON: what serde said, which names
    /// what it could not write - a map whose keys are not strings, say.
    ///
    /// The text was dropped until 2026-11-15, and the warning said only
    /// that something could not be written (decided
    /// on 2026-11-15).
    Unwritable(String),
    /// It is larger than a frame may carry: this many bytes.
    TooLarge(usize),
    /// The pipe did not take it: the client has gone, or stopped reading.
    Gone,
}

/// Writes one message as a framed payload.
#[expect(
    clippy::map_err_ignore,
    reason = "a pipe that did not take the bytes is a client gone or no longer reading, which `say_unsent` says at `debug` (ADR-0202)"
)]
fn send<T: serde::Serialize>(connection: &PipeConnection, message: &T) -> Result<(), Unsent> {
    let frame = frame_of(message)?;
    connection.write_all(&frame).map_err(|_| Unsent::Gone)
}

/// One message as the frame [`send`] writes.
#[expect(
    clippy::map_err_ignore,
    reason = "the codec refuses only a payload over `MAX_FRAME_BYTES`, and its error says that and the size, which `TooLarge` carries"
)]
fn frame_of<T: serde::Serialize>(message: &T) -> Result<Vec<u8>, Unsent> {
    let payload =
        serde_json::to_vec(message).map_err(|error| Unsent::Unwritable(error.to_string()))?;
    hwcockpit_ipc::encode(&payload).map_err(|_| Unsent::TooLarge(payload.len()))
}

/// Sends the notification `method` with `params`; `Err` where the connection
/// is to end, having said why.
///
/// Only a pipe that did not take it ends the connection: the client has gone,
/// or took nothing within the write's deadline. A notification larger than a
/// frame may carry, or one that cannot be written as JSON, is left out and
/// said in the log, and the connection stays - nothing of it went into the
/// pipe, so the stream is still whole, and the next notification is sent as
/// the next frame (decided on 2026-11-14). It
/// used to end the connection.
fn notify(
    connection: &PipeConnection,
    service: &Service,
    session: &Session,
    method: &str,
    params: serde_json::Value,
) -> Result<(), ()> {
    let Err(unsent) = send(connection, &Notification::new(method, params)) else {
        return Ok(());
    };
    say_unsent(service, session, &unsent, method);
    match unsent {
        Unsent::Gone => Err(()),
        Unsent::TooLarge(_) | Unsent::Unwritable(_) => Ok(()),
    }
}

/// Says why a message to a client could not be sent: that a client
/// has gone at `debug`, as the ordinary end it is; a message too large or
/// not writable as a warning, the first of a minute per account and reason,
/// the rest as a number (ADR-0202). They used to be said nowhere.
///
/// A message not writable is said with what serde said (decided on
/// 2026-11-15); the reason it is counted under is `unwritable` whatever the
/// text, so that a text of its own does not make a minute of its own.
fn say_unsent(service: &Service, session: &Session, unsent: &Unsent, what: &str) {
    let why = match unsent {
        Unsent::Gone => {
            debug!(
                session = session.id,
                what, "a message could not be written - the client has gone or stopped reading"
            );
            return;
        }
        Unsent::TooLarge(_) => "too_large",
        Unsent::Unwritable(_) => "unwritable",
    };
    let Some(held_back) = service.refusals.note(
        Refusal::Unsent {
            user: session.user.clone(),
            why,
        },
        Instant::now(),
    ) else {
        return;
    };
    match unsent {
        Unsent::TooLarge(bytes) => warn!(
            session = session.id,
            what,
            bytes,
            max = hwcockpit_ipc::MAX_FRAME_BYTES,
            held_back,
            "a message is larger than a frame may carry - not sent"
        ),
        Unsent::Unwritable(problem) => warn!(
            session = session.id,
            what,
            problem = %problem,
            held_back,
            "a message could not be written as JSON - not sent"
        ),
        // Said above, at `debug`.
        Unsent::Gone => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use hwcockpit_ipc::Request;

    /// Two whole frames in a second are within a connection's budget, a third
    /// byte over them is not, and the next second starts anew.
    #[test]
    fn a_connection_may_send_two_whole_frames_a_second_and_no_more() {
        let start = Instant::now();
        let mut budget = Budget::new(start);
        let whole = hwcockpit_ipc::MAX_FRAME_BYTES;
        assert_eq!(budget.spend(whole, start), Spent::Within);
        assert_eq!(
            budget.spend(whole, start + Duration::from_millis(500)),
            Spent::Within
        );
        assert_eq!(
            budget.spend(1, start + Duration::from_millis(900)),
            Spent::TooMuch
        );

        let mut budget = Budget::new(start);
        assert_eq!(budget.spend(whole, start), Spent::Within);
        assert_eq!(budget.spend(whole, start), Spent::Within);
        assert_eq!(
            budget.spend(whole, start + Duration::from_secs(1)),
            Spent::Within
        );
    }

    /// The request rate holds beside the bytes: the hundred and first small
    /// request of a second is one too many (T11).
    #[test]
    fn the_hundred_and_first_request_of_a_second_is_one_too_many() {
        let start = Instant::now();
        let mut budget = Budget::new(start);
        for _ in 0..MAX_REQUESTS_PER_SECOND {
            assert_eq!(budget.spend(64, start), Spent::Within);
        }
        assert_eq!(budget.spend(64, start), Spent::TooMany);
        assert_eq!(
            budget.spend(64, start + Duration::from_secs(1)),
            Spent::Within
        );
    }

    /// ADR-0208: an account taken off the list of operators loses the right
    /// to operate in the session it has open, and is told; nothing is said
    /// where nothing changed.
    #[test]
    fn rights_follow_the_list_of_operators() {
        let (service, _scratch) = service();
        let sid = "S-1-5-21-1-2-3-1001";
        let with = |operators: Vec<String>| {
            let mut config = service.settings.current();
            config.security.operators = operators;
            service
                .settings
                .writable()
                .expect("writable")
                .put(service.settings.revision(), config, "test", true)
                .expect("stored");
        };
        with(vec![sid.to_owned()]);

        let identity = hwcockpit_platform::pipe::ClientIdentity {
            user: r"PC\operator".to_owned(),
            administrator: false,
            elevated: false,
            sids: vec![sid.to_owned()],
        };
        let rights = rights_of(&identity, &service.settings.current().security);
        assert_eq!(rights, [Right::Read, Right::Operate]);
        let mut session = Session::new(identity.user.clone(), rights, 0).of(identity);

        assert_eq!(
            rights_again(&service, &mut session),
            None,
            "nothing changed"
        );
        with(Vec::new());
        assert_eq!(
            rights_again(&service, &mut session),
            Some(vec![Right::Read])
        );
        assert!(!session.may(Right::Operate));
        assert_eq!(rights_again(&service, &mut session), None, "and only once");

        // A session nobody knows the token of keeps what it has.
        let mut test_only = Session::new(r"PC\x".to_owned(), vec![Right::Read], 0);
        assert_eq!(rights_again(&service, &mut test_only), None);
    }

    /// ADR-0203: who changed the configuration is told to a session that may
    /// operate, and a reader is told of the change alone.
    #[test]
    fn only_an_operator_is_told_who_changed_the_configuration() {
        let by = Some(r"PC\operator".to_owned());
        let reader = Session::new(r"PC\reader".to_owned(), vec![Right::Read], 0);
        let operator = Session::new(
            r"PC\operator".to_owned(),
            vec![Right::Read, Right::Operate],
            0,
        );
        assert_eq!(told_who(by.clone(), &reader), None);
        assert_eq!(told_who(by.clone(), &operator), by);
    }

    /// ADR-0214: a program that asks is news to a session that may allow it,
    /// once; a session that may only read is told nothing, and learns the
    /// count all the same.
    #[test]
    fn a_program_that_asks_is_told_to_whoever_may_allow_it() {
        let (service, _scratch) = service();
        let ask = |id: &str| {
            let asked: hwcockpit_ipc::ExternalRegister =
                serde_json::from_value(serde_json::json!({
                    "id": id, "name": "W",
                    "sensors": [{ "id": "a", "name": "A", "kind": "temperature" }]
                }))
                .expect("a registration");
            let account = crate::external::Account {
                sid: "S-1-5-21-1-2-3-1001".to_owned(),
                name: r"PC\wasser".to_owned(),
            };
            service
                .facts
                .external
                .register(&service.settings.current(), &account, 1, &asked)
                .expect("waiting");
        };
        let mut operator = Session::new(r"PC\op".to_owned(), vec![Right::Read, Right::Operate], 0);
        let mut reader = Session::new(r"PC\reader".to_owned(), vec![Right::Read], 0);
        ask("first");
        assert_eq!(
            requests_to_tell(&service, &mut operator).len(),
            0,
            "the first look"
        );
        assert_eq!(
            requests_to_tell(&service, &mut reader).len(),
            0,
            "the first look"
        );

        ask("second");
        let told = requests_to_tell(&service, &mut operator);
        assert_eq!(
            told.iter()
                .map(|request| request.id.as_str())
                .collect::<Vec<_>>(),
            ["second"]
        );
        assert_eq!(
            requests_to_tell(&service, &mut operator).len(),
            0,
            "and only once"
        );
        assert_eq!(requests_to_tell(&service, &mut reader).len(), 0);
        assert_eq!(reader.known_asked, operator.known_asked, "the count learnt");
    }

    /// ADR-0151: a session learns the count at its first look and is told
    /// nothing; it is told once whenever the count moves after that.
    #[test]
    fn a_session_is_told_of_a_throttling_point_that_moved_once() {
        assert_eq!(throttle_news(None, 0), (0, false), "the first look");
        assert_eq!(
            throttle_news(None, 3),
            (3, false),
            "late, and still the first"
        );
        assert_eq!(throttle_news(Some(0), 0), (0, false));
        assert_eq!(throttle_news(Some(0), 1), (1, true));
        assert_eq!(throttle_news(Some(1), 1), (1, false), "and not again");
    }
    use hwcockpit_ipc::{PROTOCOL_VERSION, Right};

    use super::super::tests::service;

    #[test]
    fn a_failure_to_accept_does_not_end_the_acceptor() {
        // What this pins is an absence: before ADR-0061 the acceptor thread
        // ended on the first failure, and the service kept regulating with
        // nobody able to reach it until somebody restarted it. Sixteen
        // failures here, and a client is still served afterwards.
        let stopping = Stopping::new();
        let stop = stopping.clone();
        let attempts = std::cell::Cell::new(0u32);
        let served = std::cell::Cell::new(0u32);
        let waits = std::cell::RefCell::new(Vec::new());

        accept_until_stopped(
            &stopping,
            || {
                let attempt = attempts.get() + 1;
                attempts.set(attempt);
                // Twelve failures, a connection, one more failure, then
                // connections. The lone failure after the first success is
                // what shows the wait starting over.
                if attempt <= 12 || attempt == 14 {
                    Err("no pipe instance")
                } else {
                    Ok(attempt)
                }
            },
            |_connection| {
                served.set(served.get() + 1);
                if served.get() == 2 {
                    stop.ask();
                }
            },
            |wait| waits.borrow_mut().push(wait),
        );

        let waits = waits.into_inner();
        assert_eq!(served.get(), 2, "both connections were served");
        assert_eq!(waits.len(), 13, "one wait per failure: {waits:?}");
        assert_eq!(
            &waits[..4],
            &[
                Duration::from_millis(100),
                Duration::from_millis(200),
                Duration::from_millis(400),
                Duration::from_millis(800),
            ],
            "the wait doubles"
        );
        assert_eq!(waits[11], ACCEPT_RETRY_MAX, "and stops growing: {waits:?}");
        assert_eq!(
            waits[12], ACCEPT_RETRY_MIN,
            "a success starts the wait over, so the next fault is answered quickly"
        );
    }

    /// A request that arrives while the connection is asleep is answered.
    ///
    /// The first end-to-end test of `converse` over a real pipe, and it is
    /// here because of what the change to that function nearly cost. Once the
    /// thread stopped looking and started sleeping, the bytes that end the
    /// sleep are *already read* - the kernel put them in the connection's
    /// buffer, and asking the pipe again finds nothing. The first version of
    /// this collected them into a local and dropped it, so a request sent to
    /// an idle service vanished and the window waited for an answer that was
    /// never coming.
    ///
    /// Nothing in the suite would have noticed: every other test of this file
    /// calls `dispatch` directly. So the shape of the test is the shape of the
    /// bug - let the service go to sleep first, *then* speak to it.
    #[test]
    fn a_request_that_arrives_during_the_sleep_is_answered() {
        use hwcockpit_ipc::Decoder;
        use hwcockpit_platform::pipe::{PipeListener, connect};
        use std::sync::atomic::{AtomicU32, Ordering};

        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "hwcockpit-test-converse-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        );

        let stopping = Stopping::new();
        let (service, _scratch) = service();
        let server_name = name.clone();
        let stop = stopping.clone();

        let server = std::thread::spawn(move || {
            let mut listener = PipeListener::new(&server_name, 4);
            let mut connection = listener.accept().expect("accept");
            let mut session = Session::new(
                "PC\\Bediener".to_owned(),
                vec![Right::Read],
                service.settings.revision(),
            );
            converse(
                &mut connection,
                &service,
                &mut session,
                &stop,
                Instant::now(),
            );
        });

        let mut client = loop {
            match connect(&name) {
                Ok(connection) => break connection,
                Err(_) => std::thread::sleep(Duration::from_millis(20)),
            }
        };

        // Long enough that the service has gone to sleep on its handles. If
        // it were still looking every twenty milliseconds this would change
        // nothing, which is the point: the test has to be right either way and
        // only fails when the sleeping loses the message.
        std::thread::sleep(Duration::from_millis(300));

        // The greeting, because that is what a first message has to be
        // (`ipc.md`, section 3) - and the first message is exactly what this
        // test is about.
        let request = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "session.hello",
            "params": {
                "protocol": PROTOCOL_VERSION,
                "client": { "kind": "cli", "name": "hwcockpit", "version": "0.1.0" }
            },
        });
        let payload = serde_json::to_vec(&request).expect("a request");
        client
            .write_all(&hwcockpit_ipc::encode(&payload).expect("a frame"))
            .expect("write");

        let mut decoder = Decoder::new();
        let mut buffer = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        let answer = loop {
            assert!(
                Instant::now() < deadline,
                "no answer came back - the request was lost while the service slept"
            );
            buffer.clear();
            client.read_available(&mut buffer).expect("read");
            if !buffer.is_empty() {
                decoder.push(&buffer);
            }
            if let Ok(Some(frame)) = decoder.next_frame() {
                break frame;
            }
            std::thread::sleep(Duration::from_millis(10));
        };

        let answer: serde_json::Value = serde_json::from_slice(&answer).expect("an answer");
        assert_eq!(answer["id"], 1, "{answer}");
        assert!(answer.get("error").is_none(), "{answer}");

        stopping.ask();
        drop(client);
        server.join().expect("the server thread");
    }

    /// A service conversing on a pipe of its own, for the tests below: a
    /// client connected to it, a receiver the server's thread says on once
    /// its connection has been dropped, the thread, and the stop.
    fn conversing(
        tag: &str,
    ) -> (
        PipeConnection,
        std::sync::mpsc::Receiver<()>,
        std::thread::JoinHandle<()>,
        Stopping,
    ) {
        let (service, scratch) = service();
        let session = Session::new(
            "PC\\Bediener".to_owned(),
            vec![Right::Read],
            service.settings.revision(),
        );
        let (client, finished, server, stopping, begin) =
            conversing_with(tag, (service, scratch), session, Instant::now());
        let _ = begin.send(());
        (client, finished, server, stopping)
    }

    /// The same with the service, the session and the moment the
    /// connection's clocks start given - and the conversation begun only once
    /// the sender handed back is sent on, so that a test can put a message in
    /// the pipe before the service looks.
    fn conversing_with(
        tag: &str,
        (service, scratch): (Service, crate::testing::Scratch),
        mut session: Session,
        opened: Instant,
    ) -> (
        PipeConnection,
        std::sync::mpsc::Receiver<()>,
        std::thread::JoinHandle<()>,
        Stopping,
        std::sync::mpsc::Sender<()>,
    ) {
        use hwcockpit_platform::pipe::{PipeListener, connect};
        use std::sync::atomic::{AtomicU32, Ordering};

        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "hwcockpit-test-{tag}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let stopping = Stopping::new();
        let (done, finished) = std::sync::mpsc::channel();
        let (begin, go) = std::sync::mpsc::channel::<()>();
        let server_name = name.clone();
        let stop = stopping.clone();
        let server = std::thread::spawn(move || {
            let _scratch = scratch;
            let mut listener = PipeListener::new(&server_name, 4);
            let mut connection = listener.accept().expect("accept");
            let _ = go.recv_timeout(Duration::from_secs(10));
            converse(&mut connection, &service, &mut session, &stop, opened);
            drop(connection);
            let _ = done.send(());
        });
        let client = loop {
            match connect(&name) {
                Ok(connection) => break connection,
                Err(_) => std::thread::sleep(Duration::from_millis(20)),
            }
        };
        (client, finished, server, stopping, begin)
    }

    /// A request, framed.
    fn framed(id: u32, method: &str, params: serde_json::Value) -> Vec<u8> {
        let mut request = serde_json::json!({ "jsonrpc": "2.0", "id": id, "method": method });
        request["params"] = params;
        hwcockpit_ipc::encode(&serde_json::to_vec(&request).expect("a request")).expect("a frame")
    }

    /// The greeting's parameters.
    fn greeting() -> serde_json::Value {
        serde_json::json!({
            "protocol": PROTOCOL_VERSION,
            "client": { "kind": "cli", "name": "hwcockpit", "version": "0.1.0" }
        })
    }

    /// An instant this long ago.
    fn ago(long: Duration) -> Instant {
        Instant::now()
            .checked_sub(long)
            .expect("the clock reaches back that far")
    }

    /// A request that is already waiting when the service looks is
    /// read before the deadlines are, and answered - after a standby of
    /// more than a minute, the clock said "idle" and the session was closed
    /// with the request in the pipe.
    #[test]
    fn a_request_waiting_after_a_long_sleep_is_answered() {
        let (service, scratch) = service();
        let mut session = Session::new(
            "PC\\Bediener".to_owned(),
            vec![Right::Read],
            service.settings.revision(),
        );
        session.greeted = true;
        // The connection was opened, and last heard from, just over a
        // minute ago - as after a standby that began right after its last
        // request.
        let (mut client, _finished, server, stopping, begin) = conversing_with(
            "slept",
            (service, scratch),
            session,
            ago(super::super::session::IDLE_WITHIN + Duration::from_secs(1)),
        );
        client
            .write_all(&framed(1, "session.ping", serde_json::json!({})))
            .expect("write");
        let _ = begin.send(());

        let mut decoder = Decoder::new();
        let mut buffer = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        let answer = loop {
            assert!(Instant::now() < deadline, "no answer came back");
            if let Ok(Some(frame)) = decoder.next_frame() {
                break Some(frame);
            }
            buffer.clear();
            if client.read_available(&mut buffer).is_err() {
                break None;
            }
            decoder.push(&buffer);
            std::thread::sleep(Duration::from_millis(5));
        };
        stopping.ask();
        drop(client);
        server.join().expect("the server thread");

        let answer = answer.expect("the session was closed with its request waiting");
        let answer: serde_json::Value = serde_json::from_slice(&answer).expect("an answer");
        assert_eq!(answer["id"], 1, "{answer}");
        assert!(answer.get("error").is_none(), "{answer}");
    }

    /// And the greeting's limit does not soften with it: a greeting that is
    /// in hand only after its five seconds is refused as before - the
    /// connection closed, not greeted.
    #[test]
    fn a_greeting_in_hand_after_its_limit_is_still_refused() {
        let (service, scratch) = service();
        let session = Session::new(
            "PC\\Bediener".to_owned(),
            vec![Right::Read],
            service.settings.revision(),
        );
        let (client, finished, server, stopping, begin) = conversing_with(
            "late-greeting",
            (service, scratch),
            session,
            ago(super::super::session::HELLO_WITHIN + Duration::from_secs(1)),
        );
        client
            .write_all(&framed(1, "session.hello", greeting()))
            .expect("write");
        let _ = begin.send(());

        // Closed by the service, without anybody asking it to stop.
        let closed = finished.recv_timeout(Duration::from_secs(5));
        stopping.ask();
        drop(client);
        server.join().expect("the server thread");
        assert!(
            closed.is_ok(),
            "a greeting after its limit was taken - the session goes on"
        );
    }

    /// An answer larger than a frame may carry is answered with
    /// `internal_error`, the reason and the two sizes, and the connection
    /// stays. It used to be closed without a word.
    #[test]
    fn an_answer_too_large_for_a_frame_is_refused_and_the_connection_stays() {
        let (mut service, scratch) = service();
        // `system.info` repeats the warnings: enough of them make its answer
        // larger than a frame.
        service.facts.warnings = vec!["w".repeat(1024); 5 * 1024];
        let mut session = Session::new(
            "PC\\Bediener".to_owned(),
            vec![Right::Read],
            service.settings.revision(),
        );
        session.greeted = true;
        let (mut client, _finished, server, stopping, begin) =
            conversing_with("too-large", (service, scratch), session, Instant::now());
        let _ = begin.send(());

        let mut decoder = Decoder::new();
        let refused = ask_over(
            &mut client,
            &mut decoder,
            1,
            "system.info",
            serde_json::json!({}),
        );
        let still = ask_over(
            &mut client,
            &mut decoder,
            2,
            "session.ping",
            serde_json::json!({}),
        );
        stopping.ask();
        drop(client);
        server.join().expect("the server thread");

        assert_eq!(refused["error"]["code"], code::INTERNAL_ERROR, "{refused}");
        assert_eq!(refused["error"]["message"], "internal_error", "{refused}");
        let data = &refused["error"]["data"];
        assert_eq!(data["reason"], "too_large", "{refused}");
        assert_eq!(data["max"], hwcockpit_ipc::MAX_FRAME_BYTES, "{refused}");
        let max = u64::try_from(hwcockpit_ipc::MAX_FRAME_BYTES).expect("four mebibytes");
        assert!(
            data["bytes"].as_u64().is_some_and(|bytes| bytes > max),
            "{refused}"
        );
        assert!(
            still.get("error").is_none(),
            "the connection stayed: {still}"
        );
    }

    /// Decided on 2026-11-14: a notification larger than a frame may
    /// carry is left out, and the connection stays - the next one reaches the
    /// client as the next frame. It used to end the connection.
    #[test]
    fn a_notification_too_large_for_a_frame_is_left_out_and_the_connection_stays() {
        use hwcockpit_platform::pipe::{PipeListener, connect};
        use std::sync::atomic::{AtomicU32, Ordering};

        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "hwcockpit-test-notify-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let (service, _scratch) = service();
        let mut session = Session::new(
            "PC\\Bediener".to_owned(),
            vec![Right::Read],
            service.settings.revision(),
        );
        session.greeted = true;
        let (accepted, server) = std::sync::mpsc::channel();
        let listening = name.clone();
        let acceptor = std::thread::spawn(move || {
            let mut listener = PipeListener::new(&listening, 4);
            let _ = accepted.send(listener.accept().expect("accept"));
        });
        let mut client = loop {
            match connect(&name) {
                Ok(connection) => break connection,
                Err(_) => std::thread::sleep(Duration::from_millis(20)),
            }
        };
        let server = server
            .recv_timeout(Duration::from_secs(10))
            .expect("the service's end");
        acceptor.join().expect("the acceptor");

        let large = serde_json::Value::String("x".repeat(hwcockpit_ipc::MAX_FRAME_BYTES));
        assert_eq!(
            notify(&server, &service, &session, "config.changed", large),
            Ok(()),
            "left out, and the connection kept"
        );
        assert_eq!(
            notify(
                &server,
                &service,
                &session,
                "system.changed",
                serde_json::json!({})
            ),
            Ok(())
        );

        let mut decoder = Decoder::new();
        let mut buffer = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        let frame = loop {
            assert!(Instant::now() < deadline, "nothing reached the client");
            if let Some(frame) = decoder.next_frame().expect("a whole stream") {
                break frame;
            }
            buffer.clear();
            client.read_available(&mut buffer).expect("read");
            decoder.push(&buffer);
            std::thread::sleep(Duration::from_millis(5));
        };
        let told: serde_json::Value = serde_json::from_slice(&frame).expect("a notification");
        assert_eq!(told["method"], "system.changed", "{told}");
    }

    /// A message that cannot be written as JSON keeps what serde said, which
    /// names what it could not write, and the warning says it - it said
    /// only that something could not be written (decided on 2026-11-15).
    #[test]
    fn a_message_not_writable_is_said_with_what_serde_said() {
        use tracing_subscriber::Registry;
        use tracing_subscriber::layer::SubscriberExt;

        let unwritable: std::collections::HashMap<(u8, u8), u8> = [((1, 2), 3)].into();
        let serde_said = serde_json::to_vec(&unwritable)
            .expect_err("keys that are not strings")
            .to_string();
        let unsent = frame_of(&unwritable).expect_err("not writable");
        assert_eq!(unsent, Unsent::Unwritable(serde_said.clone()));
        assert!(
            frame_of(&serde_json::json!({ "written": true })).is_ok(),
            "and a message that can be written is framed"
        );

        let (service, _scratch) = service();
        let session = Session::new(
            "PC\\Bediener".to_owned(),
            vec![Right::Read],
            service.settings.revision(),
        );
        let buffer = crate::logbuffer::Buffer::default();
        buffer.keep_from(hwcockpit_config::LogLevel::Info);
        tracing::subscriber::with_default(Registry::default().with(buffer.clone()), || {
            say_unsent(&service, &session, &unsent, "system.info");
        });

        let lines = buffer.tail(tracing::Level::INFO, 100, true);
        let said: Vec<_> = lines
            .iter()
            .filter(|line| line.message == "a message could not be written as JSON - not sent")
            .collect();
        assert_eq!(said.len(), 1, "{lines:?}");
        assert!(said[0].fields.contains(&serde_said), "{:?}", said[0]);
    }

    /// Before the greeting a message may be no larger than a greeting needs
    /// (decided on 2026-11-14): one that announces
    /// more is refused at its length and the connection closed at once - not
    /// after the greeting's five seconds, with the service collecting what
    /// comes in the meantime.
    #[test]
    fn a_message_larger_than_a_greeting_is_refused_at_its_length_before_the_greeting() {
        let (client, finished, server, stopping) = conversing("ungreeted-large");
        let announced = u32::try_from(UNGREETED_FRAME_BYTES + 1).expect("small");
        client.write_all(&announced.to_le_bytes()).expect("write");

        // Well inside the greeting's limit.
        let closed = finished.recv_timeout(Duration::from_secs(2));
        stopping.ask();
        drop(client);
        server.join().expect("the server thread");
        assert!(
            closed.is_ok(),
            "the service waited for a message larger than a greeting"
        );
    }

    /// A greeting of the limit's length is taken, and after it a message may
    /// have the whole frame again - one that came right behind the greeting,
    /// in the same write, as well.
    #[test]
    fn after_the_greeting_a_message_may_have_the_whole_frame_again() {
        let (mut client, _finished, server, stopping) = conversing("greeted-large");

        // A greeting of exactly the limit, padded with a field nobody reads.
        let mut hello = serde_json::json!({
            "jsonrpc": "2.0", "id": 1, "method": "session.hello",
            "params": greeting(), "pad": ""
        });
        let short = serde_json::to_vec(&hello).expect("a request").len();
        hello["pad"] = serde_json::json!("x".repeat(UNGREETED_FRAME_BYTES - short));
        let hello = serde_json::to_vec(&hello).expect("a request");
        assert_eq!(hello.len(), UNGREETED_FRAME_BYTES);
        let ping = serde_json::json!({
            "jsonrpc": "2.0", "id": 2, "method": "session.ping",
            "params": {}, "pad": "x".repeat(2 * UNGREETED_FRAME_BYTES)
        });
        let mut both = hwcockpit_ipc::encode(&hello).expect("a frame");
        both.extend(
            hwcockpit_ipc::encode(&serde_json::to_vec(&ping).expect("a request")).expect("a frame"),
        );
        // A service that closes on the second message may break the pipe
        // before all of it is written.
        let written = client.write_all(&both);

        let mut decoder = Decoder::new();
        let mut buffer = Vec::new();
        let mut answers = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        while written.is_ok() && answers.len() < 2 && Instant::now() < deadline {
            if let Ok(Some(frame)) = decoder.next_frame() {
                let answer: serde_json::Value = serde_json::from_slice(&frame).expect("an answer");
                answers.push(answer);
                continue;
            }
            buffer.clear();
            if client.read_available(&mut buffer).is_err() {
                break;
            }
            decoder.push(&buffer);
            std::thread::sleep(Duration::from_millis(5));
        }
        stopping.ask();
        drop(client);
        server.join().expect("the server thread");

        assert!(written.is_ok(), "the connection was closed: {written:?}");
        assert_eq!(answers.len(), 2, "both answered: {answers:?}");
        for (answer, id) in answers.iter().zip([1, 2]) {
            assert_eq!(answer["id"], id, "{answer}");
            assert!(answer.get("error").is_none(), "{answer}");
        }
    }

    /// The envelope reads a message exactly when `Request` does, and
    /// reads the same of it - the parameters checked as `Value` checks them,
    /// though nothing of them is kept. Each case is one a lesser check would
    /// let through or refuse where `Request` does not.
    #[test]
    fn the_envelope_reads_what_a_request_reads() {
        let deep = format!("{}{}", "[".repeat(200), "]".repeat(200));
        let cases: Vec<String> = vec![
            r#"{"jsonrpc":"2.0","id":1,"method":"session.ping"}"#.to_owned(),
            r#"{"jsonrpc":"2.0","id":"a","method":"session.ping","params":{}}"#.to_owned(),
            r#"{"jsonrpc":"2.0","id":1,"method":"session.ping","params":null}"#.to_owned(),
            r#"{"jsonrpc":"2.0","method":"session.ping","params":[1,2]}"#.to_owned(),
            r#"{"jsonrpc":"2.0","id":1,"method":"x","params":"\ud800"}"#.to_owned(),
            r#"{"jsonrpc":"2.0","id":1,"method":"x","params":{"\ud800":1}}"#.to_owned(),
            r#"{"jsonrpc":"2.0","id":1,"method":"x","params":"😀"}"#.to_owned(),
            r#"{"jsonrpc":"2.0","id":1,"method":"x","params":[1e999]}"#.to_owned(),
            r#"{"jsonrpc":"2.0","id":1,"method":"x","params":[-1e400]}"#.to_owned(),
            r#"{"jsonrpc":"2.0","id":1,"method":"x","params":[18446744073709551616]}"#.to_owned(),
            r#"{"jsonrpc":"2.0","id":1,"method":"x","params":"a\u0001"}"#.to_owned(),
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"x\",\"params\":\"a\u{1}\"}".to_owned(),
            r#"{"jsonrpc":"2.0","id":1,"method":"x","params":"\q"}"#.to_owned(),
            format!(r#"{{"jsonrpc":"2.0","id":1,"method":"x","params":{deep}}}"#),
            format!(r#"{{"jsonrpc":"2.0","id":1,"method":"x","params":{{"a":{deep}}}}}"#),
            format!(r#"{{"jsonrpc":"2.0","id":1,"method":"x","whatever":{deep}}}"#),
            r#"{"jsonrpc":"2.0","id":1,"method":"x","params":{},"params":{}}"#.to_owned(),
            r#"{"jsonrpc":"2.0","id":1,"method":"x","params":{"a":1,"a":2}}"#.to_owned(),
            r#"{"jsonrpc":"2.0","id":1,"method":"x","params":[}"#.to_owned(),
            r#"{"jsonrpc":"2.0","id":1,"method":"x"} trailing"#.to_owned(),
            r#"{"jsonrpc":"2.0","id":1}"#.to_owned(),
            r#"{"jsonrpc":"2.0","id":{"a":1},"method":"x"}"#.to_owned(),
            r#"{"jsonrpc":"2.0","id":null,"method":"x"}"#.to_owned(),
            r#"{"jsonrpc":"2.0","id":1.5,"method":"x"}"#.to_owned(),
            r#"["2.0",1,"session.ping"]"#.to_owned(),
            r#"["2.0",1,"session.ping",{"a":[1e999]}]"#.to_owned(),
            r#"{"jsonrpc":2,"id":1,"method":"x"}"#.to_owned(),
            "not json".to_owned(),
            String::new(),
        ];
        for case in &cases {
            let request = serde_json::from_str::<Request>(case);
            let envelope = serde_json::from_str::<Envelope>(case);
            match (&request, &envelope) {
                (Ok(request), Ok(envelope)) => {
                    assert_eq!(envelope.jsonrpc, request.jsonrpc, "{case}");
                    assert_eq!(envelope.id, request.id, "{case}");
                    assert_eq!(envelope.method, request.method, "{case}");
                }
                (Err(_), Err(_)) => {}
                _ => panic!(
                    "the envelope and the request read {case} differently: {:?} against {:?}",
                    envelope.as_ref().err(),
                    request.as_ref().err()
                ),
            }
        }
    }

    /// A request refused for what its envelope says - a session that
    /// has not greeted, a method the protocol does not name, a right the
    /// session lacks - and a notification are answered without the
    /// parameters ever being read whole, and answered as the whole request
    /// is. Only a request let through goes on with its parameters.
    ///
    /// What a request let through is handed to is the test's own here, and
    /// it answers nothing: where it is asked, no handler runs - a report
    /// would read the machine.
    #[test]
    fn a_request_is_refused_before_its_parameters_are_read() {
        let (service, _scratch) = service();
        // Large enough to be what this is about, small enough for the
        // many cases below: a quarter of a mebibyte of noughts.
        let large = format!("[{}0]", "0,".repeat(128 * 1024));
        let kinds: [(bool, &[Right]); 5] = [
            (false, &[Right::Read, Right::Operate, Right::Manage]),
            (true, &[]),
            (true, &[Right::Read]),
            (true, &[Right::Read, Right::Operate]),
            (true, &[Right::Read, Right::Operate, Right::Manage]),
        ];
        let session = |(greeted, rights): (bool, &[Right])| {
            let mut session = Session::new("PC\\Bediener".to_owned(), rights.to_vec(), 0);
            session.greeted = greeted;
            session
        };
        let mut methods: Vec<&str> = hwcockpit_ipc::methods::ALL
            .iter()
            .map(|(name, _, _)| *name)
            .collect();
        methods.extend(["preview.set", "no.such_method", "Not A Method"]);

        let mut read_whole = 0;
        for method in methods {
            let right = hwcockpit_ipc::methods::ALL
                .iter()
                .find(|(name, _, _)| *name == method)
                .map(|(_, right, _)| *right);
            for kind in kinds {
                for id in [Some(7), None] {
                    let named = serde_json::to_string(method).expect("a name");
                    let numbered = id.map_or_else(String::new, |id| format!(r#""id":{id},"#));
                    let payload = format!(
                        r#"{{"jsonrpc":"2.0",{numbered}"method":{named},"params":{large}}}"#
                    )
                    .into_bytes();

                    let asked = std::cell::Cell::new(false);
                    let answered = answered(&service, &mut session(kind), &payload, |_, _| {
                        asked.set(true);
                        None
                    });

                    let (greeted, rights) = kind;
                    let let_through = id.is_some()
                        && (greeted || method == "session.hello")
                        && right.is_some_and(|right| right.is_none_or(|r| rights.contains(&r)));
                    assert_eq!(
                        asked.get(),
                        let_through,
                        "{method}, greeted {greeted}, rights {rights:?}, id {id:?}"
                    );
                    if asked.get() {
                        read_whole += 1;
                        continue;
                    }
                    let whole: Request = serde_json::from_slice(&payload).expect("a request");
                    assert_eq!(
                        answered,
                        answer(&service, &mut session(kind), &Call::of(&whole)),
                        "{method}, greeted {greeted}, rights {rights:?}, id {id:?}"
                    );
                }
            }
        }
        assert!(read_whole > 0, "some requests are let through");
    }

    /// A request of `method` with `params`, as a client writes it.
    fn message(method: &str, params: serde_json::Value) -> Vec<u8> {
        let mut request = serde_json::json!({ "jsonrpc": "2.0", "id": 7, "method": method });
        request["params"] = params;
        serde_json::to_vec(&request).expect("a message")
    }

    /// Requests of the methods that read parameters, with parameters that
    /// fit and parameters that do not, for a service whose configuration is
    /// `service`'s: a message written as an array, a key written with an
    /// escape and the fields in another order among them.
    fn parameter_cases(service: &Service) -> Vec<Vec<u8>> {
        use serde_json::json;

        let config = service.settings.current();
        let revision = service.settings.revision();
        let mut changed = config.clone();
        changed.general.history_minutes = changed.general.history_minutes.saturating_add(1);
        let mut unknown = serde_json::to_value(&config).expect("a document");
        unknown["nonsense"] = json!(1);
        let mut cases: Vec<Vec<u8>> = vec![
            message("config.validate", json!({ "config": config })),
            message("config.validate", json!({})),
            message("config.validate", json!({ "config": unknown })),
            message("config.validate", json!({ "config": 5 })),
            message("config.validate", json!(null)),
            message("config.validate", json!([1])),
            message("config.validate", json!("a string")),
            message(
                "config.put",
                json!({ "base_revision": revision + 9, "config": config }),
            ),
            message("config.put", json!({ "config": config })),
            message(
                "config.put",
                json!({ "base_revision": revision, "config": changed, "extra": true }),
            ),
            message(
                "config.put",
                json!({ "base_revision": revision, "config": changed }),
            ),
            message("config.import", json!({ "base_revision": 0, "config": 5 })),
            message("config.import", json!({ "config": {} })),
            message("config.restore_backup", json!({ "taken": "x" })),
            message("log.tail", json!({ "level": "warning" })),
            message("log.tail", json!({ "limit": "x" })),
            message("log.tail", json!({ "level": "error", "limit": 1 })),
            message("sensors.history", json!({ "ids": 5 })),
            message("sensors.history", json!({})),
            message("sensors.history", json!({ "ids": ["a/temp/0", "no id"] })),
            message("alarms.acknowledge", json!({ "alarms": "x" })),
            message("alarms.acknowledge", json!({ "all": true })),
            message("profiles.activate", json!({ "profile": 5 })),
            message("profiles.activate", json!({ "profile": "nobody's" })),
            message("controls.reclaim", json!({ "controls": [1] })),
            message(
                "controls.reclaim",
                json!({ "controls": ["lpc/x/control/1"] }),
            ),
            message("controls.consent", json!({})),
            message("calibration.start", json!({})),
            message("identify.start", json!({ "control": 1 })),
            message("proof.start", json!({})),
            message("api.consents.decide", json!({ "id": "x", "allow": "yes" })),
            message("api.consents.decide", json!({ "id": "x", "allow": true })),
            message("session.ping", json!({ "anything": [1, 2] })),
        ];
        let document = serde_json::to_string(&config).expect("a document");
        cases.push(format!(r#"["2.0",7,"config.validate",{{"config":{document}}}]"#).into_bytes());
        cases.push(br#"["2.0",7,"config.validate"]"#.to_vec());
        // "params" with its "a" written as an escape, the backslash put in
        // as a number so that no tool on the way reads the escape first.
        let escaped = format!("par{}u0061ms", char::from(92u8));
        assert_eq!(
            serde_json::from_str::<String>(&format!("\"{escaped}\"")).expect("a key"),
            "params"
        );
        cases.push(
            format!(
                r#"{{"jsonrpc":"2.0","id":7,"method":"log.tail","{escaped}":{{"level":"warning"}}}}"#
            )
            .into_bytes(),
        );
        cases.push(
            br#"{"params":{"limit":"x"},"method":"log.tail","id":7,"jsonrpc":"2.0"}"#.to_vec(),
        );
        cases
    }

    /// Decided on 2026-11-14: the parameters of a
    /// request from the pipe are read from the message straight into the
    /// type of its method - never into a `Value` - and every method answers
    /// as it did when the request was read whole first: the same results,
    /// the same refusals with the same codes and words, valid parameters and
    /// invalid ones alike ([`parameter_cases`]).
    ///
    /// Two services take the same requests in the same order: one the
    /// request read whole as `Request`, as before, the other the message as
    /// the pipe hands it on. Where the second read parameters is counted
    /// (`READ_FROM`): from the message, every time, and from a `Value` never.
    #[test]
    fn the_parameters_are_read_from_the_message_as_they_were_from_a_value() {
        use super::super::tests::READ_FROM;
        use serde_json::json;

        let (before, _before_scratch) = service();
        let (now, _now_scratch) = service();
        let cases = parameter_cases(&before);

        let mut rights = vec![Right::Read, Right::Operate, Right::Manage];
        let mut read_from_message = 0;
        for case in &cases {
            let whole: Request = serde_json::from_slice(case).expect("a request");
            let mut old = Session::new("PC\\Bediener".to_owned(), rights.clone(), 0);
            old.greeted = true;
            let mut new = Session::new("PC\\Bediener".to_owned(), std::mem::take(&mut rights), 0);
            new.greeted = true;

            let was = answer(&before, &mut old, &Call::of(&whole));
            READ_FROM.with(|read| read.borrow_mut().clear());
            let is = answered(&now, &mut new, case, |session, call| {
                answer(&now, session, call)
            });
            let read = READ_FROM.with(|read| std::mem::take(&mut *read.borrow_mut()));

            let said = String::from_utf8_lossy(case);
            assert_eq!(is, was, "{said}");
            assert!(!read.contains(&"value"), "{said} was read into a value");
            read_from_message += read.len();
            rights = new.rights;
        }
        assert!(
            read_from_message > 20,
            "the parameters were read: {read_from_message}"
        );

        // The greeting, which a session that has not greeted sends.
        for params in [
            json!({ "protocol": PROTOCOL_VERSION,
                    "client": { "kind": "cli", "name": "hwcockpit", "version": "0.1.0" } }),
            json!({ "protocol": "one" }),
        ] {
            let case = message("session.hello", params);
            let whole: Request = serde_json::from_slice(&case).expect("a request");
            let mut old = Session::new("PC\\Bediener".to_owned(), vec![Right::Read], 0);
            let mut new = Session::new("PC\\Bediener".to_owned(), vec![Right::Read], 0);
            let was = answer(&before, &mut old, &Call::of(&whole));
            let is = answered(&now, &mut new, &case, |session, call| {
                answer(&now, session, call)
            });
            assert_eq!(is, was);
            assert_eq!(new.greeted, old.greeted);
        }
    }

    /// The one thing read differently since 2026-11-14: a field named twice
    /// in one object, which a `Value` took as its last and the method's type
    /// refuses as `invalid_params`.
    #[test]
    fn a_field_named_twice_is_refused_as_invalid_parameters() {
        let (now, _scratch) = service();
        let document = serde_json::to_string(&now.settings.current()).expect("a document");
        let twice = format!(
            r#"{{"jsonrpc":"2.0","id":7,"method":"config.validate","params":{{"config":{document},"config":{document}}}}}"#
        );
        let mut session = Session::new("PC\\Bediener".to_owned(), vec![Right::Read], 0);
        session.greeted = true;
        let (refused, _) = answered(&now, &mut session, twice.as_bytes(), |session, call| {
            answer(&now, session, call)
        })
        .expect("an answer");
        let error = refused.error.expect("refused");
        assert_eq!(error.code, code::INVALID_PARAMS, "{error:?}");
        assert!(
            error.data.as_ref().is_some_and(|data| data["problem"]
                .as_str()
                .is_some_and(|problem| problem.contains("duplicate field"))),
            "{error:?}"
        );
    }

    /// A message that is not JSON, framed as a message.
    fn unreadable() -> Vec<u8> {
        hwcockpit_ipc::encode(b"not a message").expect("a frame")
    }

    /// A message the service cannot read is answered, and the
    /// connection closed. A client that keeps its handle and never reads that
    /// answer held the thread - and a place of its account - for good, in the
    /// flush on the way out; it is let go of after a second.
    #[test]
    fn a_connection_closed_after_its_answer_does_not_wait_for_a_client_that_does_not_read() {
        let (client, finished, server, stopping) = conversing("last-word-unread");
        client.write_all(&unreadable()).expect("write");

        let let_go = finished.recv_timeout(Duration::from_secs(10));
        stopping.ask();
        drop(client);
        server.join().expect("the server thread");
        assert!(
            let_go.is_ok(),
            "the service waited for a client that does not read"
        );
    }

    /// And a client that does read is still told why: the answer is not
    /// thrown away with the connection.
    #[test]
    fn a_connection_closed_after_its_answer_still_tells_the_reason() {
        use hwcockpit_ipc::Decoder;

        let (mut client, _finished, server, stopping) = conversing("last-word-read");
        client.write_all(&unreadable()).expect("write");

        let mut decoder = Decoder::new();
        let mut buffer = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        let answer = loop {
            assert!(Instant::now() < deadline, "no answer came back");
            if let Ok(Some(frame)) = decoder.next_frame() {
                break frame;
            }
            buffer.clear();
            if client.read_available(&mut buffer).is_err() {
                break Vec::new();
            }
            decoder.push(&buffer);
            std::thread::sleep(Duration::from_millis(5));
        };
        stopping.ask();
        drop(client);
        server.join().expect("the server thread");

        let answer: serde_json::Value = serde_json::from_slice(&answer).expect("an answer");
        assert_eq!(answer["error"]["message"], "parse_error", "{answer}");
    }

    /// Sends one request over a real pipe and waits for its answer, passing
    /// over any notification on the way.
    fn ask_over(
        client: &mut PipeConnection,
        decoder: &mut Decoder,
        id: u32,
        method: &str,
        params: serde_json::Value,
    ) -> serde_json::Value {
        let mut request = serde_json::json!({ "jsonrpc": "2.0", "id": id, "method": method });
        request["params"] = params;
        let payload = serde_json::to_vec(&request).expect("a request");
        client
            .write_all(&hwcockpit_ipc::encode(&payload).expect("a frame"))
            .expect("write");
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut buffer = Vec::new();
        loop {
            assert!(Instant::now() < deadline, "no answer to {method}");
            if let Ok(Some(frame)) = decoder.next_frame() {
                let answer: serde_json::Value = serde_json::from_slice(&frame).expect("an answer");
                if answer["id"] == id {
                    return answer;
                }
                continue;
            }
            buffer.clear();
            client.read_available(&mut buffer).expect("read");
            if buffer.is_empty() {
                std::thread::sleep(Duration::from_millis(10));
            } else {
                decoder.push(&buffer);
            }
        }
    }

    /// ADR-0214 end to end: a program connects over a real pipe, under the
    /// account the pipe finds, registers, is refused until it is allowed,
    /// and its value is then read by the source as a sensor's.
    #[test]
    fn a_program_delivers_its_sensor_through_the_pipe_once_allowed() {
        use hwcockpit_engine::backend::{Readings, SensorSource};
        use hwcockpit_engine::model::{SensorId, SensorValue};
        use hwcockpit_ipc::Decoder;
        use hwcockpit_platform::pipe::{PipeListener, connect};
        use std::sync::atomic::{AtomicU32, Ordering};

        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "hwcockpit-test-external-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let stopping = Stopping::new();
        let (service, _scratch) = service();
        let server_name = name.clone();
        let (theirs, stop) = (service.clone(), stopping.clone());
        let server = std::thread::spawn(move || {
            let mut listener = PipeListener::new(&server_name, 4);
            let connection = listener.accept().expect("accept");
            serve_connection(connection, theirs, stop, &Clients::default());
        });
        let mut client = loop {
            match connect(&name) {
                Ok(connection) => break connection,
                Err(_) => std::thread::sleep(Duration::from_millis(20)),
            }
        };
        let mut decoder = Decoder::new();
        let mut ask = |id, method, params| ask_over(&mut client, &mut decoder, id, method, params);

        let hello = ask(
            1,
            "session.hello",
            serde_json::json!({
                "protocol": PROTOCOL_VERSION,
                "client": { "kind": "cli", "name": "wasser-bruecke", "version": "1.0" }
            }),
        );
        assert!(hello.get("error").is_none(), "{hello}");
        let registered = ask(
            2,
            "external.register",
            serde_json::json!({
                "id": "wasser-bruecke", "name": "Wasser-Brücke", "validity_s": 5,
                "sensors": [{ "id": "wasser-ein", "name": "Wasser ein", "kind": "temperature" }]
            }),
        );
        assert_eq!(
            registered["result"],
            serde_json::json!({ "state": "pending" })
        );
        let values = serde_json::json!({ "values": { "wasser-ein": 31.5 } });
        let refused = ask(3, "external.push", values.clone());
        assert_eq!(
            refused["error"]["code"],
            hwcockpit_ipc::error_code::CONSENT_REQUIRED
        );

        // The account the pipe found is the one the request names, and the
        // one it is allowed under.
        let asked = service.facts.external.waiting().remove(0);
        assert!(asked.account.starts_with("S-1-"), "{}", asked.account);
        let approval = crate::external::approval_of(&asked);
        service
            .settings
            .writable()
            .expect("writable")
            .amend("test", |config| config.api_clients = vec![approval])
            .expect("stored");
        let taken = ask(4, "external.push", values);
        assert_eq!(
            taken["result"],
            serde_json::json!({ "taken": 1 }),
            "{taken}"
        );

        let mut source = crate::external::ExternalSensors::new(
            service.facts.external.clone(),
            service.settings.clone(),
        );
        source.enumerate().expect("enumerated");
        let mut readings = Readings::new();
        source.read(&mut readings).expect("read");
        let sensor = SensorId::new("ext/wasser-bruecke/wasser-ein").expect("an identifier");
        assert_eq!(
            readings.get(&sensor).and_then(SensorValue::as_valid),
            Some(31.5)
        );

        stopping.ask();
        drop(client);
        server.join().expect("the server thread");
    }

    /// ADR-0268 over a real pipe: when the connection a program asked on
    /// closes, every request it sent leaves the list - also one of a program
    /// allowed that asks for more sensors -, and the approval stays as it
    /// was.
    #[test]
    fn a_program_s_request_goes_when_its_connection_closes() {
        use hwcockpit_ipc::Decoder;
        use hwcockpit_platform::pipe::{PipeListener, connect};
        use std::sync::atomic::{AtomicU32, Ordering};

        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "hwcockpit-test-external-gone-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let stopping = Stopping::new();
        let (service, _scratch) = service();
        let server_name = name.clone();
        let (theirs, stop) = (service.clone(), stopping.clone());
        let server = std::thread::spawn(move || {
            let mut listener = PipeListener::new(&server_name, 4);
            let connection = listener.accept().expect("accept");
            serve_connection(connection, theirs, stop, &Clients::default());
        });
        let mut client = loop {
            match connect(&name) {
                Ok(connection) => break connection,
                Err(_) => std::thread::sleep(Duration::from_millis(20)),
            }
        };
        let mut decoder = Decoder::new();
        let mut ask = |id, method, params| ask_over(&mut client, &mut decoder, id, method, params);
        let registration = |id: &str, sensors: &[&str]| {
            let sensors: Vec<serde_json::Value> = sensors
                .iter()
                .map(|sensor| serde_json::json!({ "id": sensor, "name": sensor, "kind": "temperature" }))
                .collect();
            serde_json::json!({ "id": id, "name": "Wasser-Brücke", "sensors": sensors })
        };

        let hello = ask(
            1,
            "session.hello",
            serde_json::json!({
                "protocol": PROTOCOL_VERSION,
                "client": { "kind": "api", "name": "wasser-bruecke", "version": "1.0" }
            }),
        );
        assert!(hello.get("error").is_none(), "{hello}");
        let pending = serde_json::json!({ "state": "pending" });
        let asked = ask(
            2,
            "external.register",
            registration("wasser-bruecke", &["wasser-ein"]),
        );
        assert_eq!(asked["result"], pending, "{asked}");
        let approval = crate::external::approval_of(&service.facts.external.waiting()[0]);
        service
            .settings
            .writable()
            .expect("writable")
            .amend("test", |config| config.api_clients = vec![approval])
            .expect("stored");
        let more = ask(
            3,
            "external.register",
            registration("wasser-bruecke", &["wasser-ein", "wasser-aus"]),
        );
        assert_eq!(more["result"], pending, "{more}");
        let other = ask(4, "external.register", registration("licht", &["gehaeuse"]));
        assert_eq!(other["result"], pending, "{other}");
        assert_eq!(service.facts.external.waiting().len(), 2);

        drop(client);
        // The conversation runs on a thread of its own, which ends once it
        // sees the pipe closed.
        let deadline = Instant::now() + Duration::from_secs(10);
        while !service.facts.external.waiting().is_empty() {
            assert!(
                Instant::now() < deadline,
                "the requests outlived their connection"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        let config = service.settings.current();
        assert_eq!(config.api_clients.len(), 1, "the approval stays");
        assert_eq!(config.api_clients[0].id, "wasser-bruecke");
        assert_eq!(config.api_clients[0].sensors.len(), 1, "as it was");

        stopping.ask();
        server.join().expect("the server thread");
    }
}
