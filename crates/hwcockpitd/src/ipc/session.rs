// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! One conversation, and how many of them one account may hold.
//!
//! What a session remembers between requests, the two deadlines that end one
//! that says nothing, and the quota that keeps a single account from taking
//! every place on the pipe (ADR-0061). Cut out of
//! `ipc.rs` by ADR-0070.
//!
//! **The fields of [`Session`] are open inside `ipc` and nowhere else.** It is
//! a record of one conversation, read and set by the handlers as they answer;
//! an accessor pair for each of eight fields would be noise around a value
//! that has no invariant to keep. What the cut did change is the boundary: the
//! fields were private to a three-thousand-line file, and are now private to
//! the module tree that uses them.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use hwcockpit_ipc::Right;

/// How many clients may be connected at once.
///
/// From the protocol document. A limit that is reached says something is wrong
/// rather than that the service is popular. Two of them are kept for a
/// session that may manage ([`KEPT_FOR_MANAGING`]).
pub(super) const MAX_CONNECTIONS: usize = 32;

/// How many of those one account may hold (ADR-0061).
///
/// The limit above is not a limit at all while one person can take all of it:
/// thirty-two idle connections from any account left an administrator unable
/// to switch a profile until the service was restarted. Eight
/// is far more than a person produces - a window, a second window, a command
/// line - and it means four accounts are needed to fill the service. It
/// holds for every session, one that may manage included.
pub(super) const MAX_PER_ACCOUNT: usize = 8;

/// How many of the [`MAX_CONNECTIONS`] are kept for a session that may manage
/// (ADR-0264).
///
/// Four accounts with eight connections each filled every place, an elevated
/// administrator's window among the refused. So the last two are let to a
/// session whose rights include `manage` alone - elevated and an administrator
/// (`rights_of`); an operator named in `security.operators` does not count. The
/// figures stay constants, as ADR-0053 has them.
pub(super) const KEPT_FOR_MANAGING: usize = 2;

/// The places open to every session, within its account's
/// [`MAX_PER_ACCOUNT`]: all but those [`KEPT_FOR_MANAGING`] (ADR-0264).
pub(super) const OPEN_PLACES: usize = MAX_CONNECTIONS - KEPT_FOR_MANAGING;

/// How many pipe instances there are beyond the places to serve them.
///
/// **The point of the spare** (ADR-0061): with as many instances as
/// places, the moment the last place is taken the listener cannot create the
/// instance it would use to say no. `CreateNamedPipe` refuses, the accept loop
/// goes into its backoff, and a client that wanted to be told "full" waits
/// instead. A refusal that never reaches anybody is not a refusal.
///
/// With every place taken, the instances open beyond them are the one being
/// refused and the ones listening, two since ADR-0264
/// ([`hwcockpit_platform::pipe::LISTENING`]) - three of the four. Checked when
/// the service is built (below).
pub(super) const SPARE_INSTANCES: usize = 4;

// The spare has to hold the instances listening and the one being refused.
const _: () = assert!(SPARE_INSTANCES > hwcockpit_platform::pipe::LISTENING);

/// How long a client has to greet before it is closed (ADR-0061).
///
/// A connection that says nothing costs a place and a thread. The figure is
/// generous on purpose - a machine starting up is busy, and the quota above is
/// what actually bounds the damage; this only clears the ones that are never
/// going to speak.
pub(super) const HELLO_WITHIN: Duration = Duration::from_secs(5);

/// How long a connection may go without a request (ADR-0061).
///
/// A window asks for `system.status` every three seconds
/// (`hwcockpit-ui`, `STATUS_EVERY`) and a command line holding a lease pings
/// every three (`ipc.md`). A minute is twenty times either, so nothing that is
/// really there is ever cut off - and a connection that has been silent for a
/// minute is holding a place for nobody.
pub(super) const IDLE_WITHIN: Duration = Duration::from_secs(60);

/// One client's session.
#[derive(Debug)]
pub(super) struct Session {
    /// The account on the other end.
    pub(super) user: String,
    /// What it may do.
    pub(super) rights: Vec<Right>,
    /// Whether `session.hello` has been seen.
    pub(super) greeted: bool,
    /// Whether frames are wanted.
    pub(super) subscribed: bool,
    /// The last sequence number that was sent.
    pub(super) sent_seq: u64,
    /// Which session this is, for the leases it holds.
    pub(super) id: u64,
    /// The last calibration news this client has been told about.
    pub(super) calibration_seq: u64,
    /// The configuration revision this client has been told about.
    ///
    /// Set when the session opens, so a client that connects is not told at
    /// once that something changed, and set again by its own `config.put`, so
    /// nobody is notified of a change they just made themselves.
    pub(super) known_revision: u64,
    /// How often the processor's throttling point had changed when this
    /// client was last told (ADR-0151); `None` until the first look, which
    /// tells nothing - a client that connects asks for the description
    /// anyway.
    pub(super) known_throttle: Option<u64>,
    /// Who connected, as the pipe established it: what the rights are found
    /// again from when the list of operators changes (ADR-0208). `None` for
    /// a session built without a pipe, as in a test.
    pub(super) identity: Option<hwcockpit_platform::pipe::ClientIdentity>,
    /// The program this session registered as (ADR-0214), whose values
    /// `external.push` takes; `None` before `external.register`.
    pub(super) program: Option<String>,
    /// How many requests of programs this session had been told of
    /// (ADR-0214); `None` until the first look, which tells nothing.
    pub(super) known_asked: Option<u64>,
    /// When this session was last let ask each of the methods the service
    /// paces, in the order of [`hwcockpit_ipc::PACED`] (decided on
    /// 2026-11-14).
    pub(super) paced: [hwcockpit_ipc::Pace; hwcockpit_ipc::PACED.len()],
}

impl Session {
    /// A session for a client whose identity has been established.
    pub(super) fn new(user: String, rights: Vec<Right>, revision: u64) -> Self {
        // A number of its own, so that a lease can say whose it is. Counted
        // for the life of the process; a session is never renumbered.
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            user,
            rights,
            greeted: false,
            subscribed: false,
            sent_seq: 0,
            known_revision: revision,
            known_throttle: None,
            calibration_seq: 0,
            identity: None,
            program: None,
            known_asked: None,
            paced: Default::default(),
        }
    }

    /// The same session, knowing who connected (ADR-0208).
    pub(super) fn of(mut self, identity: hwcockpit_platform::pipe::ClientIdentity) -> Self {
        self.identity = Some(identity);
        self
    }

    /// Whether the session holds a right.
    pub(super) fn may(&self, right: Right) -> bool {
        self.rights.contains(&right)
    }
}

/// Who is connected, and how many places each account holds (ADR-0061).
///
/// A count and not a set of connections: what has to be answered is "may this
/// one in", and that is a handful of numbers. The place itself is a
/// [`Place`], given back by dropping it - so a thread that ends any way at all
/// gives its place back, which a pair of `fetch_add`/`fetch_sub` calls does
/// only if every path remembers to.
#[derive(Debug, Clone, Default)]
pub(crate) struct Clients(Arc<Mutex<Held>>);

/// What [`Clients`] counts.
#[derive(Debug, Default)]
struct Held {
    /// How many places each account holds, kept ones among them.
    accounts: BTreeMap<String, usize>,
    /// How many of the places taken are ones [`KEPT_FOR_MANAGING`]
    /// (ADR-0264).
    kept: usize,
}

/// One client's place, given back when this is dropped.
#[derive(Debug)]
pub(crate) struct Place {
    clients: Clients,
    user: String,
    /// Whether it is one of those [`KEPT_FOR_MANAGING`], and goes back among
    /// them (ADR-0264).
    kept: bool,
}

/// Why a connection was not admitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refused {
    /// Every place this session may take is taken, by everybody together:
    /// every place, for a session that may manage; every open one, for any
    /// other (ADR-0264).
    Full,
    /// This account already holds as many as it may.
    AccountFull,
}

impl Clients {
    /// Takes a place for that account, or says why there is none.
    ///
    /// `rights` are the session's, as `rights_of` found them when it
    /// connected - asked before the place is counted (ADR-0264). Of the
    /// [`MAX_CONNECTIONS`], the [`OPEN_PLACES`] are open to every session; a
    /// session that may manage takes one of them where one is open, and one
    /// of those [`KEPT_FOR_MANAGING`] only where none is, so that the kept
    /// ones wait for whoever comes next. The place is the one taken here for
    /// as long as the session lives: one that frees later does not move it.
    pub(crate) fn admit(&self, user: &str, rights: &[Right]) -> Result<Place, Refused> {
        let managing = rights.contains(&Right::Manage);
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let total: usize = held.accounts.values().sum();
        let open = total.saturating_sub(held.kept);
        let kept = if open < OPEN_PLACES {
            false
        } else if managing && held.kept < KEPT_FOR_MANAGING {
            true
        } else {
            return Err(Refused::Full);
        };
        let mine = held.accounts.entry(user.to_owned()).or_insert(0);
        if *mine >= MAX_PER_ACCOUNT {
            return Err(Refused::AccountFull);
        }
        *mine += 1;
        if kept {
            held.kept += 1;
        }
        Ok(Place {
            clients: self.clone(),
            user: user.to_owned(),
            kept,
        })
    }

    /// How many places are taken in all.
    pub(crate) fn total(&self) -> usize {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .accounts
            .values()
            .sum()
    }

    /// How many this account holds.
    #[cfg(test)]
    pub(crate) fn held_by(&self, user: &str) -> usize {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .accounts
            .get(user)
            .copied()
            .unwrap_or(0)
    }

    /// How many of the places taken are kept ones.
    #[cfg(test)]
    pub(crate) fn kept(&self) -> usize {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).kept
    }
}

impl Place {
    /// Whether it is one of those [`KEPT_FOR_MANAGING`] (ADR-0264).
    pub(crate) fn kept(&self) -> bool {
        self.kept
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut held = self
            .clients
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(mine) = held.accounts.get_mut(&self.user) {
            *mine = mine.saturating_sub(1);
            // Taken out rather than left at nought, so the map is as long as
            // the list of accounts that are actually here.
            if *mine == 0 {
                held.accounts.remove(&self.user);
            }
        }
        if self.kept {
            held.kept = held.kept.saturating_sub(1);
        }
    }
}

/// Whether a connection has outstayed one of the two limits (ADR-0061).
///
/// The greeting is measured from the connection and the idle from the last
/// request, because they answer different questions: one is "is this a client
/// of this protocol at all", the other "is anybody still there". A session
/// that greeted and then went quiet fails the second, not the first.
pub(super) fn overstayed(
    session: &Session,
    opened: Instant,
    heard: Instant,
) -> Option<&'static str> {
    if !session.greeted && opened.elapsed() > HELLO_WITHIN {
        return Some("no_greeting");
    }
    if heard.elapsed() > IDLE_WITHIN {
        return Some("idle");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rights of a session that may only read.
    const READS: &[Right] = &[Right::Read];

    /// The rights of an operator - an administrator not elevated, or an
    /// account named in `security.operators`.
    const OPERATES: &[Right] = &[Right::Read, Right::Operate];

    /// The rights of a session that may manage: elevated and an
    /// administrator.
    const MANAGES: &[Right] = &[Right::Read, Right::Operate, Right::Manage];

    /// The open places taken by sessions that do not manage, eight to an
    /// account as far as they go.
    fn every_open_place(clients: &Clients, rights: &[Right]) -> Vec<Place> {
        (0..OPEN_PLACES)
            .map(|at| {
                clients
                    .admit(&format!(r"PC\user{}", at / MAX_PER_ACCOUNT), rights)
                    .expect("an open place")
            })
            .collect()
    }

    /// ADR-0264: thirty sessions that do not manage leave room
    /// for one that does, and none for a thirty-first that does not - and
    /// two kept places in all, the second of them for a second managing
    /// session, a third refused.
    #[test]
    fn thirty_ordinary_sessions_leave_room_for_a_managing_one_and_not_for_a_thirty_first() {
        let clients = Clients::default();
        let _open = every_open_place(&clients, READS);
        assert_eq!(clients.total(), 30);
        assert_eq!(
            clients.admit(r"PC\latecomer", READS).err(),
            Some(Refused::Full),
            "the thirty-first ordinary session"
        );

        let first = clients.admit(r"PC\admin", MANAGES).expect("a kept place");
        assert!(first.kept());
        let _second = clients
            .admit(r"PC\other-admin", MANAGES)
            .expect("the second kept place");
        assert_eq!(clients.total(), MAX_CONNECTIONS);
        assert_eq!(clients.kept(), KEPT_FOR_MANAGING);
        assert_eq!(
            clients.admit(r"PC\admin", MANAGES).err(),
            Some(Refused::Full),
            "every place taken"
        );

        // A kept place given back goes back among the kept: open to the
        // next managing session, still not to an ordinary one.
        drop(first);
        assert_eq!(
            clients.admit(r"PC\latecomer", READS).err(),
            Some(Refused::Full)
        );
        assert!(
            clients
                .admit(r"PC\admin", MANAGES)
                .expect("the kept place given back")
                .kept()
        );
    }

    /// ADR-0264: an operator - an administrator not elevated, or
    /// an account the configuration names - does not manage, and finds the
    /// kept places closed to it like a reader.
    #[test]
    fn an_operator_takes_no_kept_place() {
        let clients = Clients::default();
        let _open = every_open_place(&clients, OPERATES);
        assert_eq!(
            clients.admit(r"PC\operator", OPERATES).err(),
            Some(Refused::Full)
        );
        assert_eq!(clients.kept(), 0);
    }

    /// ADR-0264: a managing session takes an open place while
    /// one is open, and leaves the kept ones to whoever comes next. Ordinary
    /// sessions then fill what is left of the open ones, and two managing
    /// sessions still get in.
    #[test]
    fn a_managing_session_prefers_an_open_place() {
        let clients = Clients::default();
        let admin = clients.admit(r"PC\admin", MANAGES).expect("a place");
        assert!(!admin.kept(), "an open place while one is open");
        assert_eq!(clients.kept(), 0);

        let _ordinary: Vec<Place> = (0..OPEN_PLACES - 1)
            .map(|at| {
                clients
                    .admit(&format!(r"PC\user{}", at / MAX_PER_ACCOUNT), READS)
                    .expect("an open place")
            })
            .collect();
        assert_eq!(
            clients.admit(r"PC\latecomer", READS).err(),
            Some(Refused::Full),
            "the open places are taken, the managing session's among them"
        );
        let others: Vec<Place> = [r"PC\other-admin", r"PC\third-admin"]
            .into_iter()
            .map(|other| {
                clients
                    .admit(other, MANAGES)
                    .expect("a kept place, both still free")
            })
            .collect();
        assert!(others.iter().all(Place::kept));
        assert_eq!(clients.total(), MAX_CONNECTIONS);

        // An open place a managing session gives back is open to everybody.
        drop(admin);
        assert!(clients.admit(r"PC\latecomer", READS).is_ok());
    }

    /// ADR-0264: a managing session is held to its account's eight like any
    /// other, kept places or not.
    #[test]
    fn a_managing_session_is_held_to_its_account_s_share() {
        let clients = Clients::default();
        let _held: Vec<Place> = (0..MAX_PER_ACCOUNT)
            .map(|_| clients.admit(r"PC\admin", MANAGES).expect("a place"))
            .collect();
        assert_eq!(
            clients.admit(r"PC\admin", MANAGES).err(),
            Some(Refused::AccountFull)
        );
    }

    /// A connection that closes gives back its own place and no other: the
    /// account keeps counting the ones it still holds, so it cannot go past
    /// its share by closing one. Found by `cargo mutants` on 2026-10-25,
    /// where dropping the whole account's count on any close went unnoticed.
    #[test]
    fn a_closed_connection_gives_back_its_place_and_no_other() {
        let clients = Clients::default();
        let first = clients.admit(r"PC\reader", READS).expect("a place");
        let second = clients.admit(r"PC\reader", READS).expect("a place");
        let third = clients.admit(r"PC\reader", READS).expect("a place");
        assert_eq!(clients.held_by(r"PC\reader"), 3);

        drop(second);
        assert_eq!(clients.held_by(r"PC\reader"), 2);
        assert_eq!(clients.total(), 2);

        drop(first);
        drop(third);
        assert_eq!(clients.held_by(r"PC\reader"), 0);
        assert_eq!(clients.total(), 0);
    }

    /// With the count kept, the share holds across a close: an account at
    /// its limit that closes one connection may open exactly one again.
    #[test]
    fn the_share_of_an_account_holds_across_a_close() {
        let clients = Clients::default();
        let mut held: Vec<Place> = (0..MAX_PER_ACCOUNT)
            .map(|_| clients.admit(r"PC\reader", READS).expect("a place"))
            .collect();
        assert!(matches!(
            clients.admit(r"PC\reader", READS),
            Err(Refused::AccountFull)
        ));

        drop(held.pop());
        held.push(
            clients
                .admit(r"PC\reader", READS)
                .expect("the place given back"),
        );
        assert!(matches!(
            clients.admit(r"PC\reader", READS),
            Err(Refused::AccountFull)
        ));
    }
}
