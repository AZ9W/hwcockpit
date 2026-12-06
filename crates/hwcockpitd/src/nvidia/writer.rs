// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The writer of the NVIDIA cards' coolers (ADR-0175).
//!
//! **Started when something is to be written.** The cards' coolers are
//! offered by `NvidiaCoolers` (`coolers.rs`), which starts this writer when
//! it has something to hand back - a state an earlier run of this boot left
//! in `state\restore.json` -, when a proof run is about to take a cooler
//! over, and once a cooler may be regulated: each stays `writable: false`
//! until a proof has passed on its card's model (ADR-0177, ADR-0188).
//!
//! # Two interfaces (ADR-0188)
//!
//! A card that answers `ClientFanCoolersGetControl` is written through the
//! newer interface, whatever the older one says ([`Interface::Controls`]); a
//! card that does not - the GT 1030 - through `SetCoolerLevels`
//! ([`Interface::Levels`]), as before. Which one is settled when the card is
//! opened. Through the newer interface a level is a whole control table
//! read, changed in the driven entry alone and written back, and read again
//! (`table.rs`): a cooler nobody drove that moved with it hands the driven
//! one back and leaves it alone ([`Alone::MovedAnother`]). Its mode stands
//! where the older interface has its policy - 0 "auto", 1 "manual" - and its
//! control entry's level where the older one has its level; the range is the
//! status's. A hand-back sets mode 0 with level 0, as the template does, and
//! is confirmed when the card reports mode 0 again - the mode it was found
//! with.
//!
//! # One thread, and nobody waits for it
//!
//! A call into the driver can hang (ADR-0060). So the cards' coolers are
//! written by one thread of their own, `write gpu/nvidia`, for every card:
//! the calls pass one gate in the process anyway (`GATE` in
//! `crates/hwcockpit-hw/src/gpu/nvapi.rs`), and a second thread would only
//! queue behind the first. Whoever wants a level leaves it in a mailbox and
//! goes on ([`CoolerWriter::want_level`]); what the card made of it is told
//! a round later ([`CoolerWriter::told`]). A call that does not come back
//! stops the coolers and nothing else, and says so: [`Told::inside_since`]
//! is set right before every call and cleared after it.
//!
//! # A mailbox, not a queue
//!
//! One wish per cooler, the latest ([`Want`]). A level asked for twice
//! while the card did not answer is one level to write when it does; a
//! queue would replay every duty the loop meant on the way.
//!
//! # One round
//!
//! Every cycle, or as soon as a wish arrives: every card's coolers are read;
//! a cooler that holds something other than this writer last wrote is
//! reported as displaced ([`CoolerWriter::displaced`]) and not written
//! again until it is handed back; then each wish is applied and read back.
//!
//! - **A level** is set with policy "manual" and read back: accepted when the
//!   card reports the level asked, raised to its floor (the GT 1030 makes 30
//!   of 20; ADR-0176), with policy 1. A card that reports anything else does
//!   not follow: the cooler is handed back and left alone for the life of the
//!   writer ([`Alone::NotFollowing`]).
//! - **Not taken over** is a cooler found at "manual" while nothing of this
//!   writer's is on it: another program has it ([`Alone::TakenByAnother`]).
//!   Nothing is written to it for as long as that holds.
//! - **A hand-back** writes "auto" (32) and counts as done only once the card
//!   reports the policy it was found with (ADR-0176). Until then it is owed,
//!   and [`Cooler::owed`] says so - what the engine's `BackendError::Pending`
//!   is for.
//! - **A driver reset** answers every call with `InvalidHandle` (-8); the
//!   cards are then enumerated again, at most every thirty seconds, and the
//!   wish is applied afresh. Where the cards that answer are not the ones the
//!   writer started with, their handles are not taken, and that is told
//!   ([`Told::cards_changed`]) until an enumeration brings the same cards
//!   back.
//! - **A call that fails** is told by the cooler it was about, once the
//!   round is done with it ([`Cooler::failing`]): a level the driver refuses
//!   round after round is a cooler that cannot be driven, and the caller
//!   refuses to take more wishes for it until a round's calls answer again
//!   (ADR-0223).

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use hwcockpit_hw::HwError;
use hwcockpit_hw::gpu::nvapi::{
    Coolers, FAN_CONTROL_AUTO, FAN_CONTROL_MANUAL, Fan, FanControl, FanCooler, POLICY_AUTO,
    POLICY_MANUAL,
};
use tracing::{debug, error, info, warn};

use super::ASK_AGAIN;
use super::table::{Written as Table, write_entry};

/// What the writer's thread is called, so that a stack in a crash dump says
/// which device it was waiting for.
const THREAD: &str = "write gpu/nvidia";

/// The level a cooler is held at while the card will not take its hand-back.
const FULL: u8 = 100;

/// "Manual" as a cooler reports its policy.
const MANUAL: i32 = 1;

// `POLICY_MANUAL` is what `set_level` writes; a card reports it back as the
// same number. Held here, so that the two cannot drift apart unseen - and
// the newer interface's "manual" mode is the same number, which is what lets
// one writer hold both (the module's head).
const _: () = assert!(POLICY_MANUAL == 1 && FAN_CONTROL_MANUAL == 1);

/// Which interface a card's coolers are written through (ADR-0188), settled
/// when the card is opened.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum Interface {
    /// `SetCoolerLevels`, one cooler a call: a card that does not answer
    /// `ClientFanCoolersGetControl`, as the GT 1030.
    #[default]
    Levels,
    /// `ClientFanCoolersSetControl`, the whole control table a call: a card
    /// that answers `ClientFanCoolersGetControl`. The coolers' ids by their
    /// position in the table when the card was opened - a cooler is found in
    /// every answer by its id, not by where it stands.
    Controls(Vec<u32>),
}

/// What one write asks of a cooler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Write {
    /// A level with "manual": `asked` through `SetCoolerLevels`, which
    /// raises it to the floor itself; `within` - the level raised to the
    /// floor and held to the top - through the newer interface, which is
    /// given only what its status says it takes (ADR-0188).
    Level { asked: u8, within: i32 },
    /// Back to the card: "auto" (32) through `SetCoolerLevels` (ADR-0176);
    /// mode 0 with level 0 through the newer interface - or, where the
    /// cooler was found at "manual", the mode and level it was found with
    /// (AGENTS.md, rule 1).
    Back { found: Option<(i32, i32)> },
}

/// One write, through the card's interface. Through `SetCoolerLevels` the
/// answer is [`Table::Kept`]: a call there touches one cooler.
fn write_with(
    coolers: &dyn Coolers,
    interface: &Interface,
    place: Place,
    write: Write,
) -> Result<Table, HwError> {
    match interface {
        Interface::Levels => match write {
            Write::Level { asked, .. } => {
                coolers.set_level(place.card, place.cooler, i32::from(asked))
            }
            Write::Back { .. } => coolers.hand_back(place.card, place.cooler, POLICY_AUTO),
        }
        .map(|()| Table::Kept),
        Interface::Controls(ids) => {
            let id = *ids.get(place.cooler).ok_or_else(|| {
                HwError::NotFound(format!("no cooler {} on this card", place.cooler))
            })?;
            let unsigned = |value: i32| u32::try_from(value.max(0)).unwrap_or(0);
            let entry = match write {
                Write::Level { within, .. } => (FAN_CONTROL_MANUAL, unsigned(within)),
                Write::Back {
                    found: Some((level, mode)),
                } if mode == MANUAL => (FAN_CONTROL_MANUAL, unsigned(level)),
                Write::Back { .. } => (FAN_CONTROL_AUTO, 0),
            };
            write_entry(coolers, place.card, id, entry)
        }
    }
}

/// A card's coolers as the writer holds them, by their place on the card,
/// through the card's interface.
///
/// Through the newer interface: the control table and the status, each
/// cooler of the opening found in both by its id, its control entry's mode
/// where a level has its policy and its control entry's level where a level
/// has its level, the range the status's. A cooler missing from either
/// answer is missing from this one.
fn fans_with(
    coolers: &dyn Coolers,
    interface: &Interface,
    card: usize,
) -> Result<Vec<(usize, Fan)>, HwError> {
    match interface {
        Interface::Levels => Ok(coolers.fans(card)?.into_iter().enumerate().collect()),
        Interface::Controls(ids) => {
            let table = coolers.fan_control_table(card)?;
            let status = coolers.fan_coolers(card)?;
            Ok(ids
                .iter()
                .enumerate()
                .filter_map(|(position, id)| {
                    let entry = table.entry(*id)?;
                    let cooler = status.iter().find(|cooler| cooler.id == *id)?;
                    Some((position, fan_of(entry, cooler)))
                })
                .collect())
        }
    }
}

/// A cooler of the newer interface in the shape the writer holds a cooler
/// in (the module's head).
fn fan_of(entry: FanControl, cooler: &FanCooler) -> Fan {
    let signed = |value: u32| i32::try_from(value).unwrap_or(i32::MAX);
    Fan {
        level_percent: signed(entry.level),
        lowest: signed(cooler.lowest),
        highest: signed(cooler.highest),
        default_lowest: signed(cooler.lowest),
        default_highest: signed(cooler.highest),
        policy: signed(entry.mode),
        control: 0,
        active: cooler.rpm > 0,
    }
}

/// One cooler: the card, in NVAPI's order, and the cooler on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Place {
    /// The card, as NVAPI enumerated it.
    pub(crate) card: usize,
    /// The cooler on that card, in the card's order.
    pub(crate) cooler: usize,
}

/// What is wanted of one cooler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Want {
    /// This level, in percent, with policy "manual".
    Level(u8),
    /// Back to the card, with "auto" (ADR-0176).
    HandBack,
}

/// The latest wish per cooler, and what the thread is asked beyond them.
#[derive(Debug, Default)]
struct Mailbox {
    wants: BTreeMap<Place, Want>,
    /// Coolers an earlier run of this boot left taken over, with the level
    /// and the policy it found them at: taken as this writer's own before the
    /// next round reads anything ([`CoolerWriter::adopt`]).
    ///
    /// Apart from the wishes, not one of them: a hand-back wished right
    /// after would replace an adoption in the mailbox, and a hand-back of a
    /// cooler that is not this writer's is nothing.
    adopted: BTreeMap<Place, (i32, i32)>,
    /// Something arrived since the thread last looked.
    woken: bool,
    /// The thread is to hand back what it owes and end.
    stopping: bool,
    /// The thread has ended, of itself or after a panic.
    ended: bool,
}

impl Mailbox {
    /// Leaves a wish, in place of whatever was wished before.
    fn put(&mut self, place: Place, want: Want) {
        self.wants.insert(place, want);
        self.woken = true;
    }
}

/// The mailbox and the signal the thread and a stop wait on.
type Post = Arc<(Mutex<Mailbox>, Condvar)>;

/// A cooler as the card reported it once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Reading {
    /// The level, in percent.
    pub(crate) level: i32,
    /// The policy; 1 is "manual".
    pub(crate) policy: i32,
    /// The lowest a level may be set to now.
    pub(crate) lowest: i32,
    /// The highest.
    pub(crate) highest: i32,
    /// When it was read.
    pub(crate) when: Instant,
}

impl Reading {
    fn of(fan: &Fan, when: Instant) -> Self {
        Self {
            level: fan.level_percent,
            policy: fan.policy,
            lowest: fan.lowest,
            highest: fan.highest,
            when,
        }
    }
}

/// A level this writer set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Written {
    /// The level asked for.
    pub(crate) asked: u8,
    /// The level the card should report for it: raised to its floor.
    pub(crate) expected: i32,
    /// When it was set.
    pub(crate) when: Instant,
}

/// Why a cooler is left alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Alone {
    /// Found at "manual" while nothing of this writer's was on it: another
    /// program has it. Lifted once the card reports anything else.
    TakenByAnother,
    /// A level set did not read back as set: handed back, and not written
    /// again for the life of the writer.
    NotFollowing,
    /// A level set through the newer interface moved another cooler of the
    /// card with it - an entry not driven read back otherwise than before
    /// the write (ADR-0188): handed back, and not written again for the life
    /// of the writer, as [`Alone::NotFollowing`].
    MovedAnother,
}

impl Alone {
    /// The language-neutral code a window would translate.
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::TakenByAnother => "taken_by_another",
            Self::NotFollowing => "not_following",
            Self::MovedAnother => "moved_another_cooler",
        }
    }

    /// Whether it lasts for the life of the writer: a write it could not
    /// trust, rather than another program that may let go.
    pub(crate) fn for_good(self) -> bool {
        matches!(self, Self::NotFollowing | Self::MovedAnother)
    }
}

/// What the writer tells of one cooler.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Cooler {
    /// The last read.
    pub(crate) now: Option<Reading>,
    /// The last read taken while nothing of this writer's was on the card:
    /// the state a hand-back is checked against (ADR-0176).
    pub(crate) found: Option<Reading>,
    /// The last level set.
    pub(crate) written: Option<Written>,
    /// Whether the card read back as set after it: level and policy 1.
    pub(crate) accepted: Option<bool>,
    /// A hand-back is under way and not confirmed.
    pub(crate) owed: bool,
    /// When the card last confirmed a hand-back: it reported the policy it
    /// was found with.
    pub(crate) handed_back: Option<Instant>,
    /// Held at 100 % "manual" because the card stayed at "manual" after
    /// "auto" - never at its floor.
    pub(crate) at_full: bool,
    /// The last call about this cooler that failed, and when.
    pub(crate) error: Option<(String, Instant)>,
    /// What failed in the writer's last round about this cooler, where
    /// something did: its card's read - after enumerating again where a
    /// reset was the reason -, or a level or a hand-back written to it and
    /// read back. Cleared by a round in which every call about it answered.
    ///
    /// Told once the round is done with the cooler, never in the middle of
    /// it: [`Cooler::error`] is cleared by every read that answers and set
    /// again by the write after it, and a reset the writer answers within the
    /// round is no failure. A caller that leaves wishes refuses them while
    /// this is set, so that a cooler the driver will not take a level for is
    /// given up on (ADR-0223).
    pub(crate) failing: Option<String>,
    /// Why it is left alone, where it is.
    pub(crate) alone: Option<Alone>,
    /// Something of this writer's may be on the card: from right before the
    /// first level is set, or from an adoption, until a hand-back confirms.
    pub(crate) ours: bool,
}

/// What the writer tells.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Told {
    /// Every cooler read so far.
    pub(crate) coolers: BTreeMap<Place, Cooler>,
    /// Since when the thread has been inside a call into the driver.
    ///
    /// One for the writer and not one per cooler: one thread makes every
    /// call, so a call that does not come back holds every cooler of every
    /// card.
    pub(crate) inside_since: Option<Instant>,
    /// Coolers found holding what this writer did not write, not yet
    /// collected by [`CoolerWriter::displaced`].
    pub(crate) foreign: Vec<Place>,
    /// The thread panicked; what it had taken was handed back once.
    pub(crate) dead: bool,
    /// The cards were enumerated again after a reset, and the ones that
    /// answered are not the ones the writer started with: their handles were
    /// not taken (`Nvidia::enumerate_again` in
    /// `crates/hwcockpit-hw/src/gpu/nvapi.rs`), so nothing reaches any cooler
    /// until an enumeration brings the same cards back.
    pub(crate) cards_changed: bool,
    /// How many rounds the thread has finished.
    ///
    /// A round looks at the mailbox once, when it begins; so a round that
    /// finished two after the count stood at `n` began after anything left
    /// in the mailbox while it stood at `n`, and has acted on it. That is
    /// how a caller knows a hand-back it asked for was answered and not
    /// merely not yet looked at.
    pub(crate) rounds: u64,
}

/// The writer of the NVIDIA cards' coolers: the handle a caller keeps.
///
/// Dropping it asks the thread to hand back what it owes and end, without
/// waiting; [`CoolerWriter::stop`] waits a while.
#[derive(Debug)]
pub(crate) struct CoolerWriter {
    post: Post,
    told: Arc<Mutex<Told>>,
}

impl CoolerWriter {
    /// Starts the thread; it reads every `cycle`, or earlier when a wish
    /// arrives. `interfaces` says, by card in NVAPI's order, which interface
    /// each card is written through; a card past its end through
    /// `SetCoolerLevels`.
    ///
    /// The thread is not joined, ever: one that is inside a call that does
    /// not come back would hold up whoever joined it (ADR-0060).
    pub(crate) fn start(
        coolers: Arc<dyn Coolers>,
        cycle: Duration,
        interfaces: Vec<Interface>,
    ) -> std::io::Result<Self> {
        let post: Post = Arc::new((Mutex::new(Mailbox::default()), Condvar::new()));
        let told = Arc::new(Mutex::new(Told::default()));
        let thread = Thread {
            coolers,
            interfaces,
            post: Arc::clone(&post),
            told: Arc::clone(&told),
            cycle,
            holds: BTreeMap::new(),
            asked_again: None,
        };
        std::thread::Builder::new()
            .name(THREAD.to_owned())
            .spawn(move || run(thread))?;
        Ok(Self { post, told })
    }

    /// Wants a cooler at a level, in percent; above a hundred is a hundred.
    /// Never waits for the card.
    pub(crate) fn want_level(&self, place: Place, percent: u8) {
        self.put(place, Want::Level(percent.min(FULL)));
    }

    /// Wants a cooler handed back. Never waits for the card.
    pub(crate) fn want_hand_back(&self, place: Place) {
        self.put(place, Want::HandBack);
    }

    /// Takes a cooler as this writer's own, as an earlier run of this boot
    /// left it: `level` and `policy` are what that run found it at, and a
    /// hand-back is confirmed once the card reports that policy again
    /// (ADR-0176). Never waits for the card.
    ///
    /// Without it, a cooler a run that crashed left at "manual" would be
    /// read as one another program has (`Alone::TakenByAnother`), and a
    /// hand-back of it would be nothing: the writer hands back only what is
    /// its own. Nothing is written by adopting.
    pub(crate) fn adopt(&self, place: Place, level: i32, policy: i32) {
        let (mailbox, signal) = &*self.post;
        let mut asked = lock(mailbox);
        asked.adopted.insert(place, (level, policy));
        asked.woken = true;
        drop(asked);
        signal.notify_all();
    }

    /// Everything the writer tells, as it stands.
    pub(crate) fn told(&self) -> Told {
        lock(&self.told).clone()
    }

    /// What the writer tells of one cooler, once it has read it.
    pub(crate) fn cooler(&self, place: Place) -> Option<Cooler> {
        lock(&self.told).coolers.get(&place).cloned()
    }

    /// Whether the thread has been inside one call for longer than
    /// `patience`.
    pub(crate) fn stuck(&self, patience: Duration) -> bool {
        lock(&self.told)
            .inside_since
            .is_some_and(|since| since.elapsed() > patience)
    }

    /// The coolers found holding what this writer did not write since the
    /// last time this was asked; drained. What follows is the caller's:
    /// the writer writes no level to them until they are handed back.
    pub(crate) fn displaced(&self) -> Vec<Place> {
        std::mem::take(&mut lock(&self.told).foreign)
    }

    /// Whether the thread panicked.
    pub(crate) fn dead(&self) -> bool {
        lock(&self.told).dead
    }

    /// Whether the cards enumerated again after a reset are not the ones the
    /// writer started with ([`Told::cards_changed`]).
    pub(crate) fn cards_changed(&self) -> bool {
        lock(&self.told).cards_changed
    }

    /// Asks the thread to hand back what it owes and end, and waits up to
    /// `patience` for it. Whether it ended.
    ///
    /// The service does not wait for it: dropping the writer asks the same
    /// without waiting, and a clean stop has waited for each cooler's
    /// confirmation before (`restore_until` in `coolers.rs`).
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the service's stop waits per cooler, not for the thread"
        )
    )]
    pub(crate) fn stop(&self, patience: Duration) -> bool {
        let (mailbox, signal) = &*self.post;
        let mut asked = lock(mailbox);
        asked.stopping = true;
        asked.woken = true;
        signal.notify_all();
        let (ended, _) = signal
            .wait_timeout_while(asked, patience, |mailbox| !mailbox.ended)
            .unwrap_or_else(PoisonError::into_inner);
        ended.ended
    }

    fn put(&self, place: Place, want: Want) {
        let (mailbox, signal) = &*self.post;
        lock(mailbox).put(place, want);
        signal.notify_all();
    }
}

impl Drop for CoolerWriter {
    fn drop(&mut self) {
        let (mailbox, signal) = &*self.post;
        let mut asked = lock(mailbox);
        asked.stopping = true;
        asked.woken = true;
        drop(asked);
        signal.notify_all();
    }
}

/// A lock poisoned by a panic is read as it is: the writer's panic is
/// handled where it happens, and what it leaves is whole enough to tell.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether the driver refused a call because a reset left the card's handle
/// invalid: by the status, either of the two a reset leaves
/// (`nvapi::handle_lost`).
fn invalid_handle(problem: &HwError) -> bool {
    hwcockpit_hw::gpu::nvapi::handle_lost(problem)
}

/// The level a card should report for `asked`: raised to its floor, as the
/// GT 1030 does (ADR-0176), and not above its top - and what the newer
/// interface is given, the status's minimum being its lower limit
/// (ADR-0041; ADR-0188).
fn expected_level(asked: u8, fan: &Fan) -> i32 {
    within(i32::from(asked), (fan.lowest, fan.highest))
}

/// A level held to a range, the floor winning where the range is upside
/// down.
fn within(level: i32, (lowest, highest): (i32, i32)) -> i32 {
    level.max(lowest).min(highest.max(lowest))
}

/// What the thread keeps of one cooler, beside what it tells.
#[derive(Debug, Default)]
struct Hold {
    /// Something of this writer's may be on the card: set right before the
    /// first level is set, cleared once a hand-back is confirmed.
    ours: bool,
    /// Level and policy the card should report while it holds the last
    /// level that read back as set.
    expect: Option<(i32, i32)>,
    /// A hand-back under way: how many rounds it has gone unconfirmed.
    owed: Option<u32>,
    /// Another program wrote between this writer's writes: no level until
    /// it is handed back.
    displaced: bool,
    /// Why it is left alone.
    alone: Option<Alone>,
    /// The state a hand-back is checked against.
    found: Option<Reading>,
    /// The range the card last said a level may be in.
    range: Option<(i32, i32)>,
    /// The call about it that failed in the round under way, if one did;
    /// told as [`Cooler::failing`] once the round is done with it.
    failed: Option<String>,
}

/// The writer's thread and everything only it touches.
struct Thread {
    coolers: Arc<dyn Coolers>,
    /// Which interface each card is written through, by card.
    interfaces: Vec<Interface>,
    post: Post,
    told: Arc<Mutex<Told>>,
    cycle: Duration,
    holds: BTreeMap<Place, Hold>,
    /// When the cards were last enumerated again.
    asked_again: Option<Instant>,
}

/// The thread's whole life: rounds until stopped, then the hand-back.
///
/// A panic - a bug, rule 5 forbids it - does not leave a cooler at its
/// last level, which may be its floor: every cooler something of this
/// writer's may be on is handed back once, directly, and the writer says it
/// is dead.
fn run(mut thread: Thread) {
    let outcome = catch_unwind(AssertUnwindSafe(|| thread.rounds()));
    if outcome.is_err() {
        thread.after_a_panic();
    }
    let (mailbox, signal) = &*thread.post;
    lock(mailbox).ended = true;
    signal.notify_all();
}

impl Thread {
    fn rounds(&mut self) {
        loop {
            let (wants, adopted, stopping) = {
                let mut mailbox = lock(&self.post.0);
                mailbox.woken = false;
                (
                    mailbox.wants.clone(),
                    std::mem::take(&mut mailbox.adopted),
                    mailbox.stopping,
                )
            };
            // Before a stop as well: what an earlier run left taken over is
            // handed back with everything else.
            for (place, (level, policy)) in adopted {
                self.adopt(place, level, policy);
            }
            if stopping {
                self.hand_back_everything();
                return;
            }
            self.round(&wants);
            self.tell(|told| told.rounds = told.rounds.saturating_add(1));
            self.wait();
        }
    }

    /// Takes a cooler as this writer's own, as an earlier run left it.
    ///
    /// The state it was found in is the one that run saved, not what the
    /// card reports now - which is that run's level, at "manual". The range
    /// is not saved with it, and is told as nought.
    fn adopt(&mut self, place: Place, level: i32, policy: i32) {
        let found = Reading {
            level,
            policy,
            lowest: 0,
            highest: 0,
            when: Instant::now(),
        };
        let hold = self.hold(place);
        hold.ours = true;
        hold.expect = None;
        hold.displaced = false;
        hold.alone = None;
        hold.found = Some(found);
        info!(
            card = place.card,
            cooler = place.cooler,
            policy,
            "an NVIDIA cooler an earlier run left taken over is adopted"
        );
        self.tell_cooler(place, |told| {
            told.ours = true;
            told.found = Some(found);
            told.alone = None;
        });
    }

    /// Waits for the next cycle, a wish or a stop.
    fn wait(&self) {
        let (mailbox, signal) = &*self.post;
        let waiting = lock(mailbox);
        let (waited, _) = signal
            .wait_timeout_while(waiting, self.cycle, |mailbox| {
                !mailbox.woken && !mailbox.stopping
            })
            .unwrap_or_else(PoisonError::into_inner);
        drop(waited);
    }

    fn round(&mut self, wants: &BTreeMap<Place, Want>) {
        for card in 0..self.coolers.card_count() {
            let Some(fans) = self.read_card(card) else {
                self.card_failing(card);
                continue;
            };
            for (cooler, fan) in &fans {
                let place = Place {
                    card,
                    cooler: *cooler,
                };
                self.hold(place).failed = None;
                self.look(place, fan);
                self.act(place, fan, wants.get(&place).copied());
                // Told once the round is
                // done with the cooler, so that the caller sees what this
                // round's calls came to and not a read that answered between
                // two writes that did not (`Cooler::failing`).
                let failed = self.hold(place).failed.take();
                self.tell_cooler(place, |told| told.failing = failed);
            }
        }
    }

    /// A card whose read failed, after enumerating again where a reset was
    /// the reason: every cooler of it read before is failing, with the
    /// card's reason (`card_failed`), and no wish of it is applied this round.
    fn card_failing(&self, card: usize) {
        let mut told = lock(&self.told);
        for (_, cooler) in told
            .coolers
            .iter_mut()
            .filter(|(place, _)| place.card == card)
        {
            cooler.failing = cooler.error.as_ref().map(|(said, _)| said.clone());
        }
    }

    /// The interface a card is written through.
    fn interface(&self, card: usize) -> Interface {
        self.interfaces.get(card).cloned().unwrap_or_default()
    }

    /// A card's coolers as they are now, through its interface.
    fn fans(&self, card: usize) -> Result<Vec<(usize, Fan)>, HwError> {
        let interface = self.interface(card);
        self.call(|coolers| fans_with(coolers, &interface, card))
    }

    /// One write, through the card's interface.
    fn write(&self, place: Place, write: Write) -> Result<Table, HwError> {
        let interface = self.interface(place.card);
        self.call(|coolers| write_with(coolers, &interface, place, write))
    }

    /// One call into the driver, with the writer telling that it is inside.
    fn call<T>(&self, work: impl FnOnce(&dyn Coolers) -> T) -> T {
        self.tell(|told| told.inside_since = Some(Instant::now()));
        let answer = work(&*self.coolers);
        self.tell(|told| told.inside_since = None);
        answer
    }

    fn tell(&self, change: impl FnOnce(&mut Told)) {
        change(&mut lock(&self.told));
    }

    fn tell_cooler(&self, place: Place, change: impl FnOnce(&mut Cooler)) {
        change(lock(&self.told).coolers.entry(place).or_default());
    }

    fn hold(&mut self, place: Place) -> &mut Hold {
        self.holds.entry(place).or_default()
    }

    /// Reads a card's coolers; once more after enumerating again where a
    /// reset left its handle invalid.
    fn read_card(&mut self, card: usize) -> Option<Vec<(usize, Fan)>> {
        match self.fans(card) {
            Ok(fans) => {
                self.card_answered(card);
                Some(fans)
            }
            Err(problem) => {
                self.card_failed(card, &problem);
                if !(invalid_handle(&problem) && self.ask_again()) {
                    return None;
                }
                match self.fans(card) {
                    Ok(fans) => {
                        self.card_answered(card);
                        Some(fans)
                    }
                    Err(problem) => {
                        self.card_failed(card, &problem);
                        None
                    }
                }
            }
        }
    }

    /// One cooler as the card reports it now; `None` where the card
    /// did not answer, which is told.
    fn read_back(&mut self, place: Place) -> Option<Fan> {
        match self.fans(place.card) {
            Ok(fans) => {
                let fan = fans
                    .iter()
                    .find(|(cooler, _)| *cooler == place.cooler)
                    .map(|(_, fan)| *fan);
                if let Some(fan) = fan {
                    let reading = Reading::of(&fan, Instant::now());
                    self.tell_cooler(place, |told| told.now = Some(reading));
                }
                fan
            }
            Err(problem) => {
                self.failed(place, &problem);
                None
            }
        }
    }

    fn card_answered(&self, card: usize) {
        let mut told = lock(&self.told);
        for (_, cooler) in told
            .coolers
            .iter_mut()
            .filter(|(place, _)| place.card == card)
        {
            if cooler.error.take().is_some() {
                info!(card, "the NVIDIA card's coolers answer again");
            }
        }
    }

    fn card_failed(&self, card: usize, problem: &HwError) {
        let mut told = lock(&self.told);
        let now = Instant::now();
        for (place, cooler) in told
            .coolers
            .iter_mut()
            .filter(|(place, _)| place.card == card)
        {
            if cooler.error.is_none() {
                warn!(card, cooler = place.cooler, problem = %problem, "the NVIDIA card's cooler does not answer");
            }
            cooler.error = Some((problem.to_string(), now));
        }
    }

    /// A call about one cooler failed: told, kept for the end of the round
    /// (`Cooler::failing`), and where a reset is the reason, the cards are
    /// enumerated again.
    fn failed(&mut self, place: Place, problem: &HwError) {
        let said = problem.to_string();
        warn!(card = place.card, cooler = place.cooler, problem = %said, "a call about an NVIDIA cooler failed");
        self.hold(place).failed = Some(said.clone());
        self.tell_cooler(place, |told| told.error = Some((said, Instant::now())));
        if invalid_handle(problem) {
            self.ask_again();
        }
    }

    /// Enumerates the cards again, at most every [`ASK_AGAIN`]. Whether the
    /// same cards came back; then every cooler is written afresh, as the
    /// card's driver reset with it.
    fn ask_again(&mut self) -> bool {
        let now = Instant::now();
        if self
            .asked_again
            .is_some_and(|before| now.saturating_duration_since(before) < ASK_AGAIN)
        {
            return false;
        }
        self.asked_again = Some(now);
        match self.call(|coolers| coolers.enumerate_again()) {
            Ok(true) => {
                info!("the NVIDIA cards were enumerated again; their coolers are written afresh");
                // What the card holds after a reset is not what was last
                // read back; a difference now is the reset, not another
                // program. Whether anything of this writer's is still on it
                // is not known, so `ours` stays as it was - a hand-back
                // owed stays owed.
                for hold in self.holds.values_mut() {
                    hold.expect = None;
                }
                self.tell(|told| told.cards_changed = false);
                true
            }
            Ok(false) => {
                warn!("the NVIDIA cards are not the ones the writer started with");
                // Their handles were not
                // taken, so no call reaches a cooler from here on - told, so
                // that the caller refuses every write rather than leave levels
                // nothing will apply (ADR-0223). Lifted by an enumeration
                // that brings the same cards back.
                self.tell(|told| told.cards_changed = true);
                false
            }
            Err(problem) => {
                warn!(problem = %problem, "the NVIDIA cards could not be enumerated again");
                false
            }
        }
    }

    /// Takes in one read: what the card holds now, what it was found with,
    /// and whether somebody else wrote to it.
    fn look(&mut self, place: Place, fan: &Fan) {
        let reading = Reading::of(fan, Instant::now());
        let hold = self.hold(place);
        hold.range = Some((fan.lowest, fan.highest));
        if !hold.ours && hold.owed.is_none() {
            hold.found = Some(reading);
        }
        // While a hand-back is owed, the changes are this writer's own.
        let foreign = hold.ours
            && hold.owed.is_none()
            && hold
                .expect
                .is_some_and(|expect| expect != (fan.level_percent, fan.policy));
        if foreign {
            hold.expect = None;
            hold.displaced = true;
        }
        let found = hold.found;
        self.tell(|told| {
            let cooler = told.coolers.entry(place).or_default();
            cooler.now = Some(reading);
            cooler.found = found;
            if foreign && !told.foreign.contains(&place) {
                told.foreign.push(place);
            }
        });
        if foreign {
            warn!(
                card = place.card,
                cooler = place.cooler,
                level = fan.level_percent,
                policy = fan.policy,
                "another program wrote to an NVIDIA cooler; it is not written again until it is handed back"
            );
        }
    }

    /// Applies one cooler's wish to what the card reports.
    fn act(&mut self, place: Place, fan: &Fan, want: Option<Want>) {
        let hold = self.hold(place);
        let free = hold.alone.is_none() && !hold.displaced;
        if hold.owed.is_some() {
            // A level wished again ends a hand-back that has not confirmed:
            // the latest wish wins, as in the mailbox.
            if let (Some(Want::Level(percent)), true) = (want, free) {
                hold.owed = None;
                self.tell_cooler(place, |told| {
                    told.owed = false;
                    told.at_full = false;
                });
                self.set(place, fan, percent);
            } else {
                self.hand_back_step(place);
            }
            return;
        }
        match want {
            None => {}
            Some(Want::HandBack) => {
                if hold.ours {
                    hold.owed = Some(0);
                    self.tell_cooler(place, |told| told.owed = true);
                    self.hand_back_step(place);
                }
            }
            Some(Want::Level(percent)) => {
                if hold.alone.is_some_and(Alone::for_good) || hold.displaced {
                    return;
                }
                if !hold.ours {
                    let manual = hold.found.is_some_and(|found| found.policy == MANUAL);
                    if manual {
                        if hold.alone.is_none() {
                            warn!(
                                card = place.card,
                                cooler = place.cooler,
                                "an NVIDIA cooler was found at \"manual\": another program has it, and it is not taken over"
                            );
                        }
                        hold.alone = Some(Alone::TakenByAnother);
                        self.tell_cooler(place, |told| told.alone = Some(Alone::TakenByAnother));
                        return;
                    }
                    if hold.alone.take().is_some() {
                        info!(
                            card = place.card,
                            cooler = place.cooler,
                            "an NVIDIA cooler is no longer at \"manual\" and may be taken over"
                        );
                        self.tell_cooler(place, |told| told.alone = None);
                    }
                }
                let expected = expected_level(percent, fan);
                if self.hold(place).expect != Some((expected, MANUAL)) {
                    self.set(place, fan, percent);
                }
            }
        }
    }

    /// Sets a level and reads it back.
    fn set(&mut self, place: Place, fan: &Fan, percent: u8) {
        let expected = expected_level(percent, fan);
        // Before the call: from here until a hand-back confirms, something
        // of this writer's may be on the card (AGENTS.md, rule 1).
        let hold = self.hold(place);
        hold.ours = true;
        hold.expect = None;
        let written = Written {
            asked: percent,
            expected,
            when: Instant::now(),
        };
        self.tell_cooler(place, |told| {
            told.written = Some(written);
            told.accepted = None;
            told.handed_back = None;
            told.ours = true;
        });
        let result = self.write(
            place,
            Write::Level {
                asked: percent,
                within: expected,
            },
        );
        match result {
            Err(problem) => {
                self.failed(place, &problem);
                return;
            }
            Ok(Table::Moved(others)) => {
                // ADR-0188: a driver that moved a cooler nobody asked it to
                // is not trusted with this one either.
                warn!(
                    card = place.card,
                    cooler = place.cooler,
                    moved = ?others,
                    "writing an NVIDIA cooler's table moved another cooler of the card; it is handed back and left alone"
                );
                let hold = self.hold(place);
                hold.alone = Some(Alone::MovedAnother);
                hold.owed = Some(0);
                self.tell_cooler(place, |told| {
                    told.accepted = Some(false);
                    told.alone = Some(Alone::MovedAnother);
                    told.owed = true;
                });
                self.hand_back_step(place);
                return;
            }
            Ok(Table::Kept) => {}
        }
        let Some(back) = self.read_back(place) else {
            return;
        };
        if back.level_percent == expected && back.policy == MANUAL {
            self.hold(place).expect = Some((expected, MANUAL));
            self.tell_cooler(place, |told| told.accepted = Some(true));
            return;
        }
        warn!(
            card = place.card,
            cooler = place.cooler,
            asked = percent,
            expected,
            level = back.level_percent,
            policy = back.policy,
            "an NVIDIA cooler did not read back as set; it is handed back and left alone"
        );
        let hold = self.hold(place);
        hold.alone = Some(Alone::NotFollowing);
        hold.owed = Some(0);
        self.tell_cooler(place, |told| {
            told.accepted = Some(false);
            told.alone = Some(Alone::NotFollowing);
            told.owed = true;
        });
        self.hand_back_step(place);
    }

    /// Writes "auto" and reads back; `None` where either call failed.
    ///
    /// Through the newer interface: mode 0 with level 0, as the template
    /// hands back - or, for a cooler found at "manual", the mode and level it
    /// was found with, said in the log (AGENTS.md, rule 1). The writer takes
    /// no cooler over that it finds at "manual" (`act`), so that is a state
    /// adopted from an earlier run, which saves none at "manual" either; it
    /// is here so that a hand-back never writes "auto" over what was found.
    fn auto(&mut self, place: Place) -> Option<Fan> {
        let found = self
            .hold(place)
            .found
            .map(|found| (found.level, found.policy));
        if matches!(self.interface(place.card), Interface::Controls(_))
            && found.is_some_and(|(_, mode)| mode == MANUAL)
        {
            warn!(
                card = place.card,
                cooler = place.cooler,
                "an NVIDIA cooler was found at \"manual\"; it is handed back to the mode and level it was found with, not to its automatic"
            );
        }
        match self.write(place, Write::Back { found }) {
            Ok(Table::Kept) => {}
            Ok(Table::Moved(others)) => warn!(
                card = place.card,
                cooler = place.cooler,
                moved = ?others,
                "handing an NVIDIA cooler back moved another cooler of the card"
            ),
            Err(problem) => {
                self.failed(place, &problem);
                return None;
            }
        }
        self.read_back(place)
    }

    /// Whether a read after "auto" is the hand-back done: the card reports
    /// the policy it was found with (ADR-0176) - or, with nothing found to
    /// hold it to, anything but "manual".
    fn back_as_found(&mut self, place: Place, back: &Fan) -> bool {
        self.hold(place)
            .found
            .map_or(back.policy != MANUAL, |found| back.policy == found.policy)
    }

    /// One round of a hand-back that is owed.
    ///
    /// "Auto", read back, confirmed where the card reports the policy it
    /// was found with. The first time it does not, "auto" once more. Where
    /// the card still answers with "manual", the cooler is set to 100 % and
    /// "auto" is tried again every round until it takes.
    ///
    /// **Decided while planning (2026-10-19): never left at its floor.** A
    /// card that stays at "manual" after "auto" holds its floor whatever its
    /// temperature - the GT 1030 does exactly that when handed back with
    /// the policy it had (ADR-0176). Full speed is loud and safe; the floor
    /// on a card that heats up is not.
    fn hand_back_step(&mut self, place: Place) {
        let tries = self.hold(place).owed.unwrap_or(0);
        let mut back = self.auto(place);
        if let Some(read) = back
            && self.back_as_found(place, &read)
        {
            self.confirmed(place);
            return;
        }
        if tries == 0 {
            back = self.auto(place);
            if let Some(read) = back
                && self.back_as_found(place, &read)
            {
                self.confirmed(place);
                return;
            }
        }
        self.hold(place).owed = Some(tries.saturating_add(1));
        let Some(read) = back else {
            // The card did not answer: nothing known to put right; the next
            // round tries again.
            return;
        };
        if read.policy != MANUAL {
            debug!(
                card = place.card,
                cooler = place.cooler,
                policy = read.policy,
                "an NVIDIA cooler is not back as found yet"
            );
            return;
        }
        if tries == 0 {
            warn!(
                card = place.card,
                cooler = place.cooler,
                "an NVIDIA cooler stays at \"manual\" after \"auto\"; it is held at 100 % and handed back again every round"
            );
        }
        let range = self.hold(place).range.unwrap_or((0, i32::from(FULL)));
        let full = Write::Level {
            asked: FULL,
            within: within(i32::from(FULL), range),
        };
        if let Err(problem) = self.write(place, full) {
            self.failed(place, &problem);
            return;
        }
        self.tell_cooler(place, |told| told.at_full = true);
        let _ = self.read_back(place);
    }

    fn confirmed(&mut self, place: Place) {
        let hold = self.hold(place);
        hold.ours = false;
        hold.expect = None;
        hold.owed = None;
        hold.displaced = false;
        info!(
            card = place.card,
            cooler = place.cooler,
            "an NVIDIA cooler is handed back and reports the policy it was found with"
        );
        self.tell_cooler(place, |told| {
            told.owed = false;
            told.at_full = false;
            told.handed_back = Some(Instant::now());
            told.ours = false;
        });
    }

    /// At the stop: every cooler something of this writer's may be on is
    /// handed back, one round each - parked at 100 % where the card will not
    /// take it.
    fn hand_back_everything(&mut self) {
        let owing: Vec<Place> = self
            .holds
            .iter()
            .filter(|(_, hold)| hold.ours || hold.owed.is_some())
            .map(|(place, _)| *place)
            .collect();
        for place in owing {
            let hold = self.hold(place);
            hold.owed = Some(hold.owed.unwrap_or(0));
            self.tell_cooler(place, |told| told.owed = true);
            self.hand_back_step(place);
        }
    }

    /// After a panic: "auto" once to every cooler something of this
    /// writer's may be on, each call caught by itself, then dead.
    fn after_a_panic(&mut self) {
        error!("the writer of the NVIDIA coolers panicked; its coolers are handed back once");
        let owing: Vec<(Place, Option<(i32, i32)>)> = self
            .holds
            .iter()
            .filter(|(_, hold)| hold.ours || hold.owed.is_some())
            .map(|(place, hold)| (*place, hold.found.map(|found| (found.level, found.policy))))
            .collect();
        for (place, found) in owing {
            let coolers = &*self.coolers;
            let interface = self.interface(place.card);
            let handed = catch_unwind(AssertUnwindSafe(|| {
                write_with(coolers, &interface, place, Write::Back { found })
            }));
            if !matches!(handed, Ok(Ok(_))) {
                error!(
                    card = place.card,
                    cooler = place.cooler,
                    "an NVIDIA cooler could not be handed back after the panic"
                );
            }
        }
        self.tell(|told| {
            told.inside_since = None;
            told.dead = true;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{CardCall, FakeCard, POLICY_OWN, waited_for};
    use hwcockpit_hw::gpu::nvapi::ControlTable;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// The one cooler of the fake card.
    const FIRST: Place = Place { card: 0, cooler: 0 };

    /// A cycle short enough that a test waiting for a few is quick.
    const CYCLE: Duration = Duration::from_millis(5);

    fn writer_of(card: &FakeCard) -> CoolerWriter {
        CoolerWriter::start(Arc::new(card.clone()), CYCLE, Vec::new()).unwrap()
    }

    fn told(writer: &CoolerWriter) -> Cooler {
        writer.cooler(FIRST).unwrap_or_default()
    }

    /// Takes the cooler to 60 % and waits until it read back as set.
    fn at_sixty(card: &FakeCard) -> CoolerWriter {
        let writer = writer_of(card);
        writer.want_level(FIRST, 60);
        assert!(waited_for(|| told(&writer).accepted == Some(true)));
        assert_eq!(card.state(), (60, 1));
        writer
    }

    fn hand_backs(card: &FakeCard) -> usize {
        card.calls()
            .iter()
            .filter(|call| **call == CardCall::HandBack(POLICY_AUTO))
            .count()
    }

    #[test]
    fn the_mailbox_keeps_only_the_latest_wish() {
        let other = Place { card: 0, cooler: 1 };
        let mut mailbox = Mailbox::default();
        mailbox.put(FIRST, Want::Level(40));
        mailbox.put(other, Want::HandBack);
        mailbox.put(FIRST, Want::Level(50));
        mailbox.put(FIRST, Want::HandBack);
        mailbox.put(FIRST, Want::Level(70));
        assert_eq!(mailbox.wants.len(), 2);
        assert_eq!(mailbox.wants.get(&FIRST), Some(&Want::Level(70)));
        assert_eq!(mailbox.wants.get(&other), Some(&Want::HandBack));
        assert!(mailbox.woken);
    }

    /// Wishes left while the card did not answer are one level to write
    /// when it does: the last.
    #[test]
    fn wishes_left_while_the_card_hangs_are_written_as_the_last() {
        let card = FakeCard::new();
        card.hold();
        let writer = writer_of(&card);
        assert!(waited_for(|| card.inside()), "the first read went in");
        for percent in [40, 50, 70] {
            writer.want_level(FIRST, percent);
        }
        card.release();
        assert!(waited_for(|| told(&writer).accepted == Some(true)));
        assert_eq!(card.calls(), vec![CardCall::SetLevel(70)]);
        assert_eq!(card.state(), (70, 1));
        assert!(writer.stop(Duration::from_secs(1)));
    }

    #[test]
    fn a_level_set_is_read_back_and_accepted() {
        let card = FakeCard::new();
        let writer = at_sixty(&card);
        let cooler = told(&writer);
        let written = cooler.written.unwrap();
        assert_eq!((written.asked, written.expected), (60, 60));
        let now = cooler.now.unwrap();
        assert_eq!((now.level, now.policy), (60, 1));
        let found = cooler.found.unwrap();
        assert_eq!((found.level, found.policy), (30, POLICY_OWN));
        assert_eq!((found.lowest, found.highest), (30, 100));
        assert!(found.when <= written.when && written.when <= now.when);
        assert_eq!(cooler.alone, None);
        assert_eq!(cooler.error, None);

        // Held, not written again every round.
        std::thread::sleep(CYCLE * 6);
        assert_eq!(card.calls(), vec![CardCall::SetLevel(60)]);
        assert!(writer.stop(Duration::from_secs(1)));
    }

    #[test]
    fn a_level_below_the_floor_is_accepted_at_the_floor() {
        let card = FakeCard::new();
        let writer = writer_of(&card);
        writer.want_level(FIRST, 20);
        assert!(waited_for(|| told(&writer).accepted == Some(true)));
        let written = told(&writer).written.unwrap();
        assert_eq!((written.asked, written.expected), (20, 30));
        assert_eq!(card.state(), (30, 1));
        assert!(writer.stop(Duration::from_secs(1)));
    }

    #[test]
    fn a_hand_back_writes_auto_and_confirms_on_the_policy_found() {
        let card = FakeCard::new();
        let writer = at_sixty(&card);
        assert_eq!(told(&writer).handed_back, None);

        writer.want_hand_back(FIRST);
        assert!(waited_for(|| told(&writer).handed_back.is_some()));
        assert_eq!(card.state(), (30, POLICY_OWN));
        assert_eq!(card.calls().last(), Some(&CardCall::HandBack(POLICY_AUTO)));
        let cooler = told(&writer);
        assert!(!cooler.owed);
        assert!(!cooler.at_full);

        // Nothing is owed any more: no further call.
        let calls = card.calls().len();
        std::thread::sleep(CYCLE * 6);
        assert_eq!(card.calls().len(), calls);
        assert!(writer.stop(Duration::from_secs(1)));
    }

    #[test]
    fn a_card_that_stays_manual_after_auto_is_held_at_full_and_asked_again() {
        let card = FakeCard::new();
        card.stay_manual_after_auto(true);
        let writer = at_sixty(&card);

        writer.want_hand_back(FIRST);
        assert!(waited_for(|| told(&writer).at_full));
        assert!(
            waited_for(|| hand_backs(&card) >= 4),
            "auto, once more, and every round after"
        );
        assert!(
            waited_for(|| card.state() == (100, 1)),
            "never left at its floor"
        );
        let cooler = told(&writer);
        assert!(cooler.owed, "not confirmed: still owed");
        assert_eq!(cooler.handed_back, None);

        card.stay_manual_after_auto(false);
        assert!(waited_for(|| told(&writer).handed_back.is_some()));
        assert_eq!(card.state(), (30, POLICY_OWN));
        let cooler = told(&writer);
        assert!(!cooler.owed);
        assert!(!cooler.at_full);
        assert!(writer.stop(Duration::from_secs(1)));
    }

    #[test]
    fn a_foreign_write_is_reported_once_and_not_fought() {
        let card = FakeCard::new();
        let writer = at_sixty(&card);
        card.foreign(85, 1);
        assert!(waited_for(|| !writer.told().foreign.is_empty()));
        assert_eq!(writer.displaced(), vec![FIRST]);
        assert!(writer.displaced().is_empty(), "drained");

        // The level is still wished for, and not written over the other
        // program's.
        std::thread::sleep(CYCLE * 6);
        assert_eq!(card.state(), (85, 1));
        assert_eq!(card.calls(), vec![CardCall::SetLevel(60)]);
        assert!(writer.displaced().is_empty(), "said once");

        writer.want_hand_back(FIRST);
        assert!(waited_for(|| told(&writer).handed_back.is_some()));
        assert_eq!(card.state(), (30, POLICY_OWN));
        assert!(writer.stop(Duration::from_secs(1)));
    }

    #[test]
    fn a_cooler_found_at_manual_is_not_taken_over() {
        let card = FakeCard::new();
        card.foreign(50, 1);
        let writer = writer_of(&card);
        writer.want_level(FIRST, 60);
        assert!(waited_for(
            || told(&writer).alone == Some(Alone::TakenByAnother)
        ));
        std::thread::sleep(CYCLE * 6);
        assert!(card.calls().is_empty(), "nothing written");
        assert_eq!(card.state(), (50, 1));
        assert_eq!(Alone::TakenByAnother.code(), "taken_by_another");

        // Once the other program lets go, the wish is the writer's to apply.
        card.foreign(30, POLICY_OWN);
        assert!(waited_for(|| told(&writer).accepted == Some(true)));
        assert_eq!(told(&writer).alone, None);
        assert_eq!(card.state(), (60, 1));
        assert!(writer.stop(Duration::from_secs(1)));
    }

    #[test]
    fn a_hung_card_holds_the_writer_and_not_its_caller() {
        let card = FakeCard::new();
        let writer = at_sixty(&card);
        card.hold();
        assert!(waited_for(|| card.inside()));
        let since = writer.told().inside_since.unwrap();
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(writer.told().inside_since, Some(since), "the same call");
        assert!(writer.stuck(Duration::from_millis(20)));
        assert!(!writer.stuck(Duration::from_secs(60)));

        let asked = Instant::now();
        writer.want_level(FIRST, 70);
        writer.want_hand_back(FIRST);
        writer.want_level(FIRST, 70);
        assert!(asked.elapsed() < Duration::from_millis(200), "never waits");

        card.release();
        assert!(waited_for(|| card.state() == (70, 1)));
        assert!(waited_for(|| !writer.stuck(Duration::ZERO)));
        assert!(writer.stop(Duration::from_secs(1)));
    }

    #[test]
    fn a_reset_card_is_enumerated_again_and_written_afresh() {
        let card = FakeCard::new();
        let writer = at_sixty(&card);
        card.reset();
        assert!(waited_for(|| card
            .calls()
            .contains(&CardCall::EnumerateAgain)));
        assert!(waited_for(|| card.state() == (60, 1)));
        assert_eq!(
            card.calls(),
            vec![
                CardCall::SetLevel(60),
                CardCall::EnumerateAgain,
                CardCall::SetLevel(60)
            ]
        );
        assert!(
            writer.displaced().is_empty(),
            "a reset is not another program"
        );
        assert_eq!(told(&writer).failing, None, "answered within the round");
        assert!(!writer.cards_changed());
        assert!(writer.stop(Duration::from_secs(1)));
    }

    /// A level the driver keeps refusing,
    /// here with `InvalidHandle` - which has the cards enumerated again and
    /// the level written afresh -, is told as failing round after round,
    /// though every round's read answers and clears the cooler's `error`;
    /// once the calls answer, the wish is written and nothing is failing.
    #[test]
    fn a_level_the_driver_keeps_refusing_is_failing_until_it_answers() {
        let card = FakeCard::new();
        let writer = at_sixty(&card);
        card.refuse(true);
        writer.want_level(FIRST, 70);
        assert!(waited_for(|| told(&writer).failing.is_some()));
        let rounds = writer.told().rounds;
        assert!(waited_for(|| writer.told().rounds >= rounds + 4));
        assert!(told(&writer).failing.is_some(), "round after round");
        assert_eq!(card.state(), (60, 1), "nothing reached the card");
        assert!(!writer.cards_changed(), "the same card came back");

        card.refuse(false);
        assert!(waited_for(|| card.state() == (70, 1)));
        assert!(waited_for(|| told(&writer).failing.is_none()));
        assert_eq!(told(&writer).accepted, Some(true));
        assert!(writer.stop(Duration::from_secs(1)));
    }

    /// A reset after which other cards
    /// answer leaves their handles as they were - nothing is taken - and is
    /// told, beside the cooler failing with the card's reason.
    #[test]
    fn a_reset_that_brings_other_cards_back_is_told() {
        let card = FakeCard::new();
        let writer = at_sixty(&card);
        card.come_back_as_others(true);
        card.reset();
        assert!(waited_for(|| writer.cards_changed()));
        assert!(waited_for(|| told(&writer).failing.is_some()));
        assert_eq!(
            card.calls(),
            vec![CardCall::SetLevel(60), CardCall::EnumerateAgain],
            "nothing reached the card after it"
        );
        assert!(writer.displaced().is_empty(), "not another program");
        assert!(writer.stop(Duration::from_secs(1)));
    }

    /// A card whose `set_level` says yes and does nothing.
    struct Deaf(FakeCard);

    impl Coolers for Deaf {
        fn card_count(&self) -> usize {
            self.0.card_count()
        }
        fn card_name(&self, card: usize) -> Option<String> {
            self.0.card_name(card)
        }
        fn identifiers(&self, card: usize) -> Result<(u32, u32), HwError> {
            self.0.identifiers(card)
        }
        fn fans(&self, card: usize) -> Result<Vec<Fan>, HwError> {
            self.0.fans(card)
        }
        fn set_level(&self, _card: usize, _cooler: usize, _percent: i32) -> Result<(), HwError> {
            Ok(())
        }
        fn hand_back(&self, card: usize, cooler: usize, policy: u32) -> Result<(), HwError> {
            self.0.hand_back(card, cooler, policy)
        }
        fn enumerate_again(&self) -> Result<bool, HwError> {
            self.0.enumerate_again()
        }
        fn fan_coolers(&self, card: usize) -> Result<Vec<FanCooler>, HwError> {
            self.0.fan_coolers(card)
        }
        fn fan_control_table(&self, card: usize) -> Result<ControlTable, HwError> {
            self.0.fan_control_table(card)
        }
        fn set_fan_controls(&self, card: usize, table: &ControlTable) -> Result<(), HwError> {
            self.0.set_fan_controls(card, table)
        }
    }

    #[test]
    fn a_cooler_that_does_not_follow_is_handed_back_and_left_alone() {
        let card = FakeCard::new();
        let writer = CoolerWriter::start(Arc::new(Deaf(card.clone())), CYCLE, Vec::new()).unwrap();
        writer.want_level(FIRST, 60);
        assert!(waited_for(|| told(&writer).handed_back.is_some()));
        let cooler = told(&writer);
        assert_eq!(cooler.accepted, Some(false));
        assert_eq!(cooler.alone, Some(Alone::NotFollowing));
        assert_eq!(Alone::NotFollowing.code(), "not_following");
        assert!(
            writer.displaced().is_empty(),
            "its own reason, not another program"
        );

        std::thread::sleep(CYCLE * 6);
        assert_eq!(
            card.calls(),
            vec![CardCall::HandBack(POLICY_AUTO)],
            "not written again"
        );
        assert!(writer.stop(Duration::from_secs(1)));
    }

    /// A card whose reads panic once armed - a bug in the writer's way.
    struct Panicking {
        card: FakeCard,
        armed: Arc<AtomicBool>,
    }

    impl Coolers for Panicking {
        fn card_count(&self) -> usize {
            self.card.card_count()
        }
        fn card_name(&self, card: usize) -> Option<String> {
            self.card.card_name(card)
        }
        fn identifiers(&self, card: usize) -> Result<(u32, u32), HwError> {
            self.card.identifiers(card)
        }
        fn fans(&self, card: usize) -> Result<Vec<Fan>, HwError> {
            assert!(
                !self.armed.load(Ordering::SeqCst),
                "a bug in the writer's way"
            );
            self.card.fans(card)
        }
        fn set_level(&self, card: usize, cooler: usize, percent: i32) -> Result<(), HwError> {
            self.card.set_level(card, cooler, percent)
        }
        fn hand_back(&self, card: usize, cooler: usize, policy: u32) -> Result<(), HwError> {
            self.card.hand_back(card, cooler, policy)
        }
        fn enumerate_again(&self) -> Result<bool, HwError> {
            self.card.enumerate_again()
        }
        fn fan_coolers(&self, card: usize) -> Result<Vec<FanCooler>, HwError> {
            assert!(
                !self.armed.load(Ordering::SeqCst),
                "a bug in the writer's way"
            );
            self.card.fan_coolers(card)
        }
        fn fan_control_table(&self, card: usize) -> Result<ControlTable, HwError> {
            self.card.fan_control_table(card)
        }
        fn set_fan_controls(&self, card: usize, table: &ControlTable) -> Result<(), HwError> {
            self.card.set_fan_controls(card, table)
        }
    }

    #[test]
    fn a_panic_hands_back_and_leaves_the_writer_dead() {
        let card = FakeCard::new();
        let armed = Arc::new(AtomicBool::new(false));
        let writer = CoolerWriter::start(
            Arc::new(Panicking {
                card: card.clone(),
                armed: Arc::clone(&armed),
            }),
            CYCLE,
            Vec::new(),
        )
        .unwrap();
        writer.want_level(FIRST, 60);
        assert!(waited_for(|| told(&writer).accepted == Some(true)));

        armed.store(true, Ordering::SeqCst);
        assert!(waited_for(|| writer.dead()));
        assert_eq!(card.state(), (30, POLICY_OWN));
        assert_eq!(card.calls().last(), Some(&CardCall::HandBack(POLICY_AUTO)));
        assert!(!writer.stuck(Duration::ZERO));
        assert!(writer.stop(Duration::from_secs(1)), "it has ended");
    }

    #[test]
    fn a_stop_hands_back_what_is_owed() {
        let card = FakeCard::new();
        let writer = at_sixty(&card);
        assert!(writer.stop(Duration::from_secs(1)));
        assert_eq!(card.state(), (30, POLICY_OWN));
        assert_eq!(card.calls().last(), Some(&CardCall::HandBack(POLICY_AUTO)));
        assert!(told(&writer).handed_back.is_some());
        assert!(!writer.dead());
    }

    /// A cooler a run that crashed left at "manual", 60: adopted with the
    /// policy that run found, it is this writer's to hand back - and the
    /// hand-back is confirmed by that policy, not by the "manual" the card
    /// reports now.
    #[test]
    fn an_adopted_cooler_is_handed_back_to_the_policy_saved() {
        let card = FakeCard::new();
        card.foreign(60, 1);

        // Not adopted, it is another program's: a hand-back writes nothing.
        let unaware = writer_of(&card);
        assert!(waited_for(|| unaware.cooler(FIRST).is_some()), "read once");
        unaware.want_hand_back(FIRST);
        let rounds = unaware.told().rounds;
        assert!(waited_for(|| unaware.told().rounds >= rounds + 2));
        assert_eq!(card.calls(), [] as [CardCall; 0]);
        assert!(!told(&unaware).ours);
        assert!(unaware.stop(Duration::from_secs(1)));

        let writer = writer_of(&card);
        writer.adopt(FIRST, 30, POLICY_OWN);
        assert!(waited_for(|| told(&writer).ours));
        let found = told(&writer).found.unwrap();
        assert_eq!((found.level, found.policy), (30, POLICY_OWN));
        std::thread::sleep(CYCLE * 6);
        assert!(card.calls().is_empty(), "adopting writes nothing");
        assert!(
            writer.displaced().is_empty(),
            "its own run's level, not another program's"
        );

        writer.want_hand_back(FIRST);
        assert!(waited_for(|| told(&writer).handed_back.is_some()));
        assert_eq!(card.state(), (30, POLICY_OWN));
        assert_eq!(card.calls(), vec![CardCall::HandBack(POLICY_AUTO)]);
        assert!(!told(&writer).ours);
        assert!(writer.stop(Duration::from_secs(1)));
    }

    /// An adoption left in the mailbox when the stop comes is handed back
    /// with the rest.
    #[test]
    fn a_stop_hands_back_what_was_adopted() {
        let card = FakeCard::new();
        card.foreign(60, 1);
        let writer = writer_of(&card);
        writer.adopt(FIRST, 30, POLICY_OWN);
        assert!(writer.stop(Duration::from_secs(1)));
        assert_eq!(card.state(), (30, POLICY_OWN));
        assert_eq!(card.calls(), vec![CardCall::HandBack(POLICY_AUTO)]);
    }

    /// The rounds are counted, so that a caller can tell a wish answered
    /// from one not yet looked at.
    #[test]
    fn the_rounds_are_counted() {
        let card = FakeCard::new();
        let writer = writer_of(&card);
        assert!(waited_for(|| writer.told().rounds >= 3));
        card.hold();
        assert!(waited_for(|| card.inside()));
        let held = writer.told().rounds;
        std::thread::sleep(CYCLE * 6);
        assert_eq!(writer.told().rounds, held, "no round ends inside a call");
        card.release();
        assert!(waited_for(|| writer.told().rounds > held));
        assert!(writer.stop(Duration::from_secs(1)));
    }

    #[test]
    fn a_stop_with_nothing_taken_writes_nothing() {
        let card = FakeCard::new();
        let writer = writer_of(&card);
        assert!(waited_for(|| writer.cooler(FIRST).is_some()), "read once");
        assert!(writer.stop(Duration::from_secs(1)));
        assert_eq!(card.calls(), [] as [CardCall; 0]);
    }

    #[test]
    fn dropping_the_writer_hands_back() {
        let card = FakeCard::new();
        drop(at_sixty(&card));
        assert!(waited_for(|| card.state() == (30, POLICY_OWN)));
    }

    // --- The newer interface (ADR-0188), on the GTX 1650 as measured ------

    /// A writer of a card on the newer interface, its coolers' ids in the
    /// order of its control table.
    fn newer_writer_of(card: &FakeCard, ids: Vec<u32>) -> CoolerWriter {
        CoolerWriter::start(
            Arc::new(card.clone()),
            CYCLE,
            vec![Interface::Controls(ids)],
        )
        .unwrap()
    }

    /// The tables written, as the card was asked: one call per entry.
    fn tables(card: &FakeCard) -> Vec<CardCall> {
        card.calls()
            .into_iter()
            .filter(|call| matches!(call, CardCall::SetControl { .. }))
            .collect()
    }

    fn entry(id: u32, level: u32, mode: u32) -> CardCall {
        CardCall::SetControl { id, level, mode }
    }

    /// A level through the newer interface: the found entry - mode 0 with
    /// level 0 - is told before anything is written, the table is written
    /// with the cooler at "manual" and the level, and the card reads back
    /// as set. Nothing goes through `SetCoolerLevels`.
    #[test]
    fn a_level_through_the_newer_interface_reads_back_as_set() {
        let card = FakeCard::gtx_1650();
        let writer = newer_writer_of(&card, vec![1]);
        writer.want_level(FIRST, 60);
        assert!(waited_for(|| told(&writer).accepted == Some(true)));
        assert_eq!(card.control(1), Some((60, FAN_CONTROL_MANUAL)));
        let cooler = told(&writer);
        let found = cooler.found.unwrap();
        assert_eq!((found.level, found.policy), (0, 0), "as found");
        assert_eq!(
            (found.lowest, found.highest),
            (41, 100),
            "the status's range"
        );
        assert!(found.when <= cooler.written.unwrap().when, "found first");
        assert_eq!(tables(&card), vec![entry(1, 60, FAN_CONTROL_MANUAL)]);
        assert!(
            !card
                .calls()
                .iter()
                .any(|call| matches!(call, CardCall::SetLevel(_) | CardCall::HandBack(_))),
            "{:?}",
            card.calls()
        );

        // Held, not written again every round.
        std::thread::sleep(CYCLE * 6);
        assert_eq!(tables(&card).len(), 1);
        assert!(writer.stop(Duration::from_secs(1)));
    }

    /// Below the status's minimum the level written is the minimum: the
    /// newer interface is given what its status says it takes (ADR-0041),
    /// and the level told as expected is that one.
    #[test]
    fn a_level_below_the_status_minimum_is_written_at_the_minimum() {
        let card = FakeCard::gtx_1650();
        let writer = newer_writer_of(&card, vec![1]);
        writer.want_level(FIRST, 20);
        assert!(waited_for(|| told(&writer).accepted == Some(true)));
        let written = told(&writer).written.unwrap();
        assert_eq!((written.asked, written.expected), (20, 41));
        assert_eq!(tables(&card), vec![entry(1, 41, FAN_CONTROL_MANUAL)]);
        assert!(writer.stop(Duration::from_secs(1)));
    }

    /// The hand-back is mode 0 with level 0, as the template hands back, and
    /// is confirmed by the card reporting mode 0 for the cooler - the mode it
    /// was found with (ADR-0176, ADR-0188).
    #[test]
    fn a_hand_back_through_the_newer_interface_is_auto_and_confirmed_on_mode_0() {
        let card = FakeCard::gtx_1650();
        let writer = newer_writer_of(&card, vec![1]);
        writer.want_level(FIRST, 80);
        assert!(waited_for(|| told(&writer).accepted == Some(true)));

        writer.want_hand_back(FIRST);
        assert!(waited_for(|| told(&writer).handed_back.is_some()));
        assert_eq!(card.control(1), Some((0, FAN_CONTROL_AUTO)));
        assert_eq!(
            tables(&card),
            vec![
                entry(1, 80, FAN_CONTROL_MANUAL),
                entry(1, 0, FAN_CONTROL_AUTO)
            ]
        );
        let cooler = told(&writer);
        assert!(!cooler.owed && !cooler.ours && !cooler.at_full);
        assert!(writer.stop(Duration::from_secs(1)));
    }

    /// Two coolers, the second at "manual" by another arrangement: driving
    /// the first writes the second back as it was read, and the second is
    /// not taken over.
    #[test]
    fn the_cooler_not_driven_goes_back_as_read() {
        let card = FakeCard::gtx_1650().with_second_cooler();
        card.foreign_control(2, 55, FAN_CONTROL_MANUAL);
        let writer = newer_writer_of(&card, vec![1, 2]);
        writer.want_level(FIRST, 70);
        assert!(waited_for(|| told(&writer).accepted == Some(true)));
        assert_eq!(card.control(2), Some((55, FAN_CONTROL_MANUAL)));
        assert_eq!(
            tables(&card),
            vec![
                entry(1, 70, FAN_CONTROL_MANUAL),
                entry(2, 55, FAN_CONTROL_MANUAL)
            ]
        );
        assert!(writer.stop(Duration::from_secs(1)));
        assert_eq!(card.control(1), Some((0, FAN_CONTROL_AUTO)), "handed back");
        assert_eq!(card.control(2), Some((55, FAN_CONTROL_MANUAL)), "untouched");
    }

    /// A driver that moves a cooler nobody drove when the table is written
    /// (ADR-0188): the driven cooler is handed back and left alone, marked
    /// with its reason, and not written again.
    #[test]
    fn a_cooler_that_moved_another_is_handed_back_and_left_alone() {
        let card = FakeCard::gtx_1650().with_second_cooler();
        card.move_another_on_write(true);
        let writer = newer_writer_of(&card, vec![1, 2]);
        writer.want_level(FIRST, 70);
        assert!(waited_for(|| told(&writer).handed_back.is_some()));
        let cooler = told(&writer);
        assert_eq!(cooler.accepted, Some(false));
        assert_eq!(cooler.alone, Some(Alone::MovedAnother));
        assert_eq!(Alone::MovedAnother.code(), "moved_another_cooler");
        assert_eq!(card.control(1), Some((0, FAN_CONTROL_AUTO)));
        assert!(writer.displaced().is_empty(), "its own reason");

        let written = tables(&card).len();
        std::thread::sleep(CYCLE * 6);
        assert_eq!(tables(&card).len(), written, "not written again");
        assert!(writer.stop(Duration::from_secs(1)));
    }

    /// A table the card refuses is told and changes nothing; once the card
    /// takes it, the wish is written.
    #[test]
    fn a_refused_table_is_told_and_written_once_the_card_takes_it() {
        let card = FakeCard::gtx_1650();
        card.refuse_set_control(true);
        let writer = newer_writer_of(&card, vec![1]);
        writer.want_level(FIRST, 60);
        assert!(waited_for(|| told(&writer).error.is_some()));
        assert_eq!(card.control(1), Some((0, FAN_CONTROL_AUTO)));
        assert_eq!(told(&writer).accepted, None);

        card.refuse_set_control(false);
        assert!(waited_for(|| told(&writer).accepted == Some(true)));
        assert_eq!(card.control(1), Some((60, FAN_CONTROL_MANUAL)));
        assert!(writer.stop(Duration::from_secs(1)));
        assert_eq!(
            card.control(1),
            Some((0, FAN_CONTROL_AUTO)),
            "the stop hands back"
        );
    }

    /// A table that reads back unchanged is a cooler that does not follow:
    /// handed back and left alone, as through the older interface.
    #[test]
    fn a_table_the_card_ignores_is_a_cooler_that_does_not_follow() {
        let card = FakeCard::gtx_1650();
        card.deaf_to_controls(true);
        let writer = newer_writer_of(&card, vec![1]);
        writer.want_level(FIRST, 60);
        assert!(waited_for(
            || told(&writer).alone == Some(Alone::NotFollowing)
        ));
        assert!(waited_for(|| told(&writer).handed_back.is_some()));
        assert!(writer.stop(Duration::from_secs(1)));
    }

    /// A cooler of the newer interface found at "manual" is another
    /// program's: not taken over, nothing written.
    #[test]
    fn a_cooler_of_the_newer_interface_found_at_manual_is_not_taken_over() {
        let card = FakeCard::gtx_1650();
        card.foreign_control(1, 50, FAN_CONTROL_MANUAL);
        let writer = newer_writer_of(&card, vec![1]);
        writer.want_level(FIRST, 60);
        assert!(waited_for(
            || told(&writer).alone == Some(Alone::TakenByAnother)
        ));
        std::thread::sleep(CYCLE * 6);
        assert_eq!(tables(&card), [] as [CardCall; 0]);
        assert!(writer.stop(Duration::from_secs(1)));
    }

    /// A cooler adopted with the mode "manual" - which no run saves, but
    /// which the hand-back must not write "auto" over - is handed back to
    /// the mode and level it was found with (AGENTS.md, rule 1).
    #[test]
    fn a_cooler_found_at_manual_is_handed_back_to_what_was_found() {
        let card = FakeCard::gtx_1650();
        card.foreign_control(1, 90, FAN_CONTROL_MANUAL);
        let writer = newer_writer_of(&card, vec![1]);
        writer.adopt(FIRST, 65, 1);
        assert!(waited_for(|| told(&writer).ours));
        writer.want_hand_back(FIRST);
        assert!(waited_for(|| told(&writer).handed_back.is_some()));
        assert_eq!(card.control(1), Some((65, FAN_CONTROL_MANUAL)));
        assert_eq!(tables(&card), vec![entry(1, 65, FAN_CONTROL_MANUAL)]);
        assert!(writer.stop(Duration::from_secs(1)));
    }

    /// A panic hands a cooler of the newer interface back to its automatic.
    #[test]
    fn a_panic_hands_back_through_the_newer_interface() {
        let card = FakeCard::gtx_1650();
        let armed = Arc::new(AtomicBool::new(false));
        let writer = CoolerWriter::start(
            Arc::new(Panicking {
                card: card.clone(),
                armed: Arc::clone(&armed),
            }),
            CYCLE,
            vec![Interface::Controls(vec![1])],
        )
        .unwrap();
        writer.want_level(FIRST, 60);
        assert!(waited_for(|| told(&writer).accepted == Some(true)));
        armed.store(true, Ordering::SeqCst);
        assert!(waited_for(|| writer.dead()));
        assert_eq!(card.control(1), Some((0, FAN_CONTROL_AUTO)));
    }
}
