// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The writer of one USB device's outputs (ADR-0236, option (a)).
//!
//! **A thread per device, and the loop does not wait for it.** Each
//! attached device of a written family gets a thread of its own,
//! `write hid/<slug>/<n>`, that owns its HID link: every call into the
//! device is made here, none under the hardware lock or on the loop's
//! thread. A write to an MSI cooler takes about two and a half seconds at
//! worst - its configuration read first, then sent - and a pass of the loop
//! that waited for it held up the mainboard's curves and looked like a
//! stalled loop to the watchdog (the ADR's context). The pattern is the
//! graphics card's writer's (ADR-0175;
//! `crates/hwcockpitd/src/nvidia/writer.rs`).
//!
//! # A mailbox, not a queue
//!
//! One wish per output, the latest ([`DeviceWriter::want`]): a duty asked
//! twice while the device was slow is one duty to send. A falling duty to an
//! MSI cooler waits out the cooler's spacing (`Timing::msi_spacing`) here
//! rather than being dropped, and goes once it may; a rise replaces it and
//! goes at once.
//!
//! # Answers by ticket
//!
//! What a caller waits for - a hand-back, a look at what the device holds -
//! is asked with a ticket and answered under it in [`Told`]; the caller
//! waits until its deadline and no longer, and an answer that comes later is
//! collected on a later pass. A write's error is not waited for: it is kept
//! for the output and handed to its next write ([`DeviceWriter::take_error`]).
//!
//! # A call that does not come back
//!
//! [`Told::inside_since`] is set right before every call into the device and
//! cleared after it, as the graphics card's writer does. A write takes at
//! most a second and a read as long as it is told (`hidapi` 2.6.7,
//! `src/windows_native/mod.rs`); a thread inside one call for longer than
//! `Timing::patience` is stuck, and its device's writes are refused - which
//! ADR-0223, A counts towards giving the outputs up. Nothing else waits for it.
//!
//! # The link
//!
//! Opened by the outputs on the loop's side - a `CreateFile`, not a
//! transfer - and handed in. A call that fails drops it, as a device
//! unplugged and plugged in again has a handle of its own; the thread then
//! asks for another ([`DeviceWriter::wants_link`]), and the outputs open one
//! at their next call or pass.

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use hwcockpit_engine::backend::BackendError;
use hwcockpit_engine::model::ControlId;
use hwcockpit_hw::HwError;
use hwcockpit_hw::controller::Link;
use hwcockpit_hw::controller::nzxt;
use hwcockpit_hw::controller::writing::{self, Held, Now, Output, Wanted, Written};
use tracing::{error, info, warn};

use super::{Asked, Timing};

/// What a caller is answered under.
pub(super) type Ticket = u64;

/// What a device answered, as the engine's error.
pub(super) fn failed(control: &ControlId, error: &HwError) -> BackendError {
    match error {
        HwError::BusBusy { .. } => BackendError::Busy(format!("{control}: {error}")),
        _ => BackendError::Access(format!("{control}: {error}")),
    }
}

/// What is wanted of one output.
#[derive(Debug, Clone, Copy)]
enum Want {
    /// This duty, in whole percent, a pump's already at its floor.
    Duty(u8),
    /// What it held sent again - for the Kraken X, nothing sent any more -
    /// and the answer told under the ticket.
    Back(Ticket),
}

/// What the thread is asked to look at, answered under a ticket.
#[derive(Debug, Clone, Copy)]
pub(super) enum Look {
    /// What the device holds before an output is taken over, waiting for the
    /// Arctic's push (AGENTS.md, rule 1). For the Arctic, what the commands
    /// for its other channels are built on is taken from it as well: all of
    /// it while nothing is held on the device, only this output's channel
    /// otherwise - HardwareCockpit's own duties are then the ones it knows.
    Original {
        /// The output taken over.
        output: Output,
        /// Whether nothing else is held on the device.
        nothing_held: bool,
    },
    /// What the device holds after a wake.
    Afresh,
    /// What it holds after a hand-back: for the Arctic, a push from after
    /// the question - what queued may predate the hand-back.
    Check,
    /// A Kraken X's firmware version (ADR-0288): asked once, when the device
    /// is listed, before any of its outputs is offered. The version is told
    /// apart from the look's answer ([`DeviceWriter::firmware`]).
    Firmware,
}

/// One output's wish, with what it held: a hand-back after a panic needs
/// it, and the thread has nothing else to send.
#[derive(Debug, Clone, Copy)]
struct Wish {
    output: Output,
    held: Held,
    want: Want,
}

/// What the outputs leave for the thread.
#[derive(Default)]
struct Mailbox {
    /// The latest wish per output.
    wants: BTreeMap<ControlId, Wish>,
    /// Looks asked for, in order.
    looks: Vec<(Ticket, Look)>,
    /// A link to the device, opened afresh.
    link: Option<Box<dyn Link + Send>>,
    /// Something arrived since the thread last looked.
    woken: bool,
    /// The thread is to hand back what it owes and end.
    stopping: bool,
    /// The thread has ended.
    ended: bool,
}

/// What the thread tells.
#[derive(Debug, Default)]
pub(super) struct Told {
    /// Hand-backs answered, by ticket, until collected.
    handed: BTreeMap<Ticket, Result<(), BackendError>>,
    /// Looks answered, by ticket, until collected.
    looked: BTreeMap<Ticket, Result<Option<Now>, BackendError>>,
    /// What a Kraken X answered the firmware question with (ADR-0288):
    /// not asked until the question got through.
    firmware: Asked,
    /// The error the last write of an output met, until its next write
    /// collects it.
    errors: BTreeMap<ControlId, BackendError>,
    /// Outputs found holding a duty this writer did not send, not yet
    /// collected.
    foreign: Vec<ControlId>,
    /// Since when the thread has been inside a call into the device.
    pub(super) inside_since: Option<Instant>,
    /// The thread has no link to the device and asks for one.
    unlinked: bool,
    /// The thread panicked; what it had sent was handed back once.
    dead: bool,
    /// The thread has nothing in hand: no wish left over, and the mailbox
    /// was empty at its last look.
    idle: bool,
}

/// The mailbox and the told, each with the signal waited on.
struct Shared {
    post: (Mutex<Mailbox>, Condvar),
    told: (Mutex<Told>, Condvar),
}

/// The writer of one USB device: the handle the outputs keep.
///
/// Dropping it asks the thread to hand back what it owes and end, without
/// waiting. The thread is never joined: one inside a call that does not
/// come back would hold up whoever joined it.
pub(super) struct DeviceWriter {
    shared: Arc<Shared>,
}

impl std::fmt::Debug for DeviceWriter {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DeviceWriter")
            .finish_non_exhaustive()
    }
}

/// A lock poisoned by a panic is read as it is: the thread's panic is
/// handled where it happens, and what it leaves is whole enough to tell.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl DeviceWriter {
    /// Starts the thread for the device at `prefix`, over `link`.
    pub(super) fn start(
        prefix: &str,
        written: Written,
        link: Box<dyn Link + Send>,
        timing: Timing,
    ) -> std::io::Result<Self> {
        let shared = Arc::new(Shared {
            post: (Mutex::new(Mailbox::default()), Condvar::new()),
            told: (
                Mutex::new(Told {
                    idle: true,
                    ..Told::default()
                }),
                Condvar::new(),
            ),
        });
        let thread = Thread {
            prefix: prefix.to_owned(),
            written,
            link: Some(link),
            base: None,
            sent_at: None,
            looked_at: None,
            slots: BTreeMap::new(),
            failing: false,
            shared: Arc::clone(&shared),
            timing,
        };
        std::thread::Builder::new()
            .name(format!("write {prefix}"))
            .spawn(move || run(thread))?;
        Ok(Self { shared })
    }

    /// Wants an output at a duty, in whole percent. Never waits.
    pub(super) fn want(&self, control: &ControlId, output: Output, held: Held, percent: u8) {
        self.put(
            control,
            Wish {
                output,
                held,
                want: Want::Duty(percent),
            },
        );
    }

    /// Wants an output handed back, the answer told under `ticket`. Never
    /// waits.
    pub(super) fn hand_back(
        &self,
        control: &ControlId,
        output: Output,
        held: Held,
        ticket: Ticket,
    ) {
        self.put(
            control,
            Wish {
                output,
                held,
                want: Want::Back(ticket),
            },
        );
    }

    /// Asks the thread to look at the device, the answer told under
    /// `ticket`. Never waits.
    pub(super) fn look(&self, ticket: Ticket, look: Look) {
        let (mailbox, signal) = &self.shared.post;
        let mut asked = lock(mailbox);
        asked.looks.push((ticket, look));
        asked.woken = true;
        drop(asked);
        self.told().idle = false;
        signal.notify_all();
    }

    /// Hands the thread a link opened afresh.
    pub(super) fn relink(&self, link: Box<dyn Link + Send>) {
        let (mailbox, signal) = &self.shared.post;
        let mut asked = lock(mailbox);
        asked.link = Some(link);
        asked.woken = true;
        drop(asked);
        self.told().unlinked = false;
        signal.notify_all();
    }

    /// Whether the thread has no link and asks for one.
    pub(super) fn wants_link(&self) -> bool {
        let unlinked = self.told().unlinked;
        unlinked && lock(&self.shared.post.0).link.is_none()
    }

    /// The error the last write of an output met; collected.
    pub(super) fn take_error(&self, control: &ControlId) -> Option<BackendError> {
        self.told().errors.remove(control)
    }

    /// The answer to a hand-back, once it is there; collected.
    pub(super) fn handed(&self, ticket: Ticket) -> Option<Result<(), BackendError>> {
        self.told().handed.remove(&ticket)
    }

    /// The answer to a look, once it is there; collected.
    pub(super) fn looked(&self, ticket: Ticket) -> Option<Result<Option<Now>, BackendError>> {
        self.told().looked.remove(&ticket)
    }

    /// Waits for the answer to a look until `deadline`; collected.
    pub(super) fn wait_looked(
        &self,
        ticket: Ticket,
        deadline: Instant,
    ) -> Option<Result<Option<Now>, BackendError>> {
        let (told, signal) = &self.shared.told;
        let mut told = lock(told);
        loop {
            if let Some(answer) = told.looked.remove(&ticket) {
                return Some(answer);
            }
            let left = deadline.checked_duration_since(Instant::now())?;
            told = signal
                .wait_timeout(told, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// What the device answered the firmware question with
    /// ([`Look::Firmware`]): not asked while the question did not get
    /// through.
    pub(super) fn firmware(&self) -> Asked {
        self.told().firmware
    }

    /// Waits until the thread may have answered something, `most` at the
    /// longest.
    pub(super) fn wait_a_little(&self, most: Duration) {
        let (told, signal) = &self.shared.told;
        let told = lock(told);
        let _ = signal
            .wait_timeout(told, most)
            .unwrap_or_else(PoisonError::into_inner);
    }

    /// The outputs found holding a duty this writer did not send since the
    /// last time this was asked; drained.
    pub(super) fn displaced(&self) -> Vec<ControlId> {
        std::mem::take(&mut self.told().foreign)
    }

    /// Whether the thread has been inside one call for longer than
    /// `patience`.
    pub(super) fn stuck(&self, patience: Duration) -> bool {
        self.told()
            .inside_since
            .is_some_and(|since| since.elapsed() > patience)
    }

    /// Whether the thread panicked.
    pub(super) fn dead(&self) -> bool {
        self.told().dead
    }

    /// Waits until the thread has nothing in hand, up to `patience`. Whether
    /// it got there.
    #[cfg(test)]
    pub(super) fn quiet(&self, patience: Duration) -> bool {
        let deadline = Instant::now() + patience;
        loop {
            let told_idle = self.told().idle;
            let woken = lock(&self.shared.post.0).woken;
            if told_idle && !woken {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Asks the thread to hand back what it owes and end, and waits up to
    /// `patience` for it. Whether it ended. For the tests, where a run that
    /// "crashed" must not go on reading the made-up device beside the next.
    #[cfg(test)]
    pub(super) fn stop(&self, patience: Duration) -> bool {
        let (mailbox, signal) = &self.shared.post;
        let mut asked = lock(mailbox);
        asked.stopping = true;
        asked.woken = true;
        signal.notify_all();
        let (ended, _) = signal
            .wait_timeout_while(asked, patience, |mailbox| !mailbox.ended)
            .unwrap_or_else(PoisonError::into_inner);
        ended.ended
    }

    fn told(&self) -> MutexGuard<'_, Told> {
        lock(&self.shared.told.0)
    }

    fn put(&self, control: &ControlId, wish: Wish) {
        let (mailbox, signal) = &self.shared.post;
        let mut asked = lock(mailbox);
        asked.wants.insert(control.clone(), wish);
        asked.woken = true;
        drop(asked);
        self.told().idle = false;
        signal.notify_all();
    }
}

impl Drop for DeviceWriter {
    fn drop(&mut self) {
        let (mailbox, signal) = &self.shared.post;
        let mut asked = lock(mailbox);
        asked.stopping = true;
        asked.woken = true;
        drop(asked);
        signal.notify_all();
    }
}

/// What the thread keeps of one output.
#[derive(Debug, Clone, Copy)]
struct Slot {
    output: Output,
    /// What it held before the first write.
    held: Held,
    /// The duty this writer last sent, and when; `None` while nothing of its
    /// own is on it.
    sent: Option<(u8, Instant)>,
    /// What is wanted of it and not done yet.
    pending: Option<Want>,
}

/// The thread and everything only it touches.
struct Thread {
    /// `hid/<slug>/<n>`, for the log.
    prefix: String,
    written: Written,
    link: Option<Box<dyn Link + Send>>,
    /// The Arctic's ten duties as this writer last sent or found them - what
    /// a command for one channel carries for the others; `None` until read.
    base: Option<Now>,
    /// When the last command went: a report from before it says nothing of
    /// it.
    sent_at: Option<Instant>,
    /// When an MSI cooler's configuration was last looked at.
    looked_at: Option<Instant>,
    slots: BTreeMap<ControlId, Slot>,
    /// Whether the last call failed, to say a change once.
    failing: bool,
    shared: Arc<Shared>,
    timing: Timing,
}

/// The thread's whole life: rounds until stopped.
///
/// A panic - a bug, rule 5 forbids it - does not leave an output at its last
/// duty: every output something of this writer's is on is handed back once,
/// directly, and the writer says it is dead.
fn run(mut thread: Thread) {
    let outcome = catch_unwind(AssertUnwindSafe(|| thread.rounds()));
    if outcome.is_err() {
        thread.after_a_panic();
    }
    let (mailbox, signal) = &thread.shared.post;
    lock(mailbox).ended = true;
    signal.notify_all();
}

impl Thread {
    fn rounds(&mut self) {
        loop {
            let (wants, looks, link, stopping) = {
                let mut mailbox = lock(&self.shared.post.0);
                mailbox.woken = false;
                (
                    std::mem::take(&mut mailbox.wants),
                    std::mem::take(&mut mailbox.looks),
                    mailbox.link.take(),
                    mailbox.stopping,
                )
            };
            if let Some(link) = link {
                // A handle of its own: what the device holds is read anew.
                self.link = Some(link);
                self.base = None;
                self.sent_at = None;
                self.told().unlinked = false;
            }
            for (control, wish) in wants {
                let slot = self.slots.entry(control).or_insert(Slot {
                    output: wish.output,
                    held: wish.held,
                    sent: None,
                    pending: None,
                });
                slot.output = wish.output;
                slot.held = wish.held;
                slot.pending = Some(wish.want);
            }
            // Looks first: an original state is read before anything is
            // sent (AGENTS.md, rule 1).
            for (ticket, look) in looks {
                let answer = self.look(look);
                self.answer_look(ticket, answer);
            }
            if stopping {
                // What is owed is handed back; no duty goes any more.
                for slot in self.slots.values_mut() {
                    if matches!(slot.pending, Some(Want::Duty(_))) {
                        slot.pending = None;
                    }
                }
            }
            self.apply_pending();
            if stopping && !self.owes() {
                return;
            }
            if !stopping {
                let watched = self.watch();
                self.say(watched.as_ref().err());
            }
            let wait = self.next_round();
            let mailbox = lock(&self.shared.post.0);
            let idle = !mailbox.woken && !self.owes_anything();
            self.told().idle = idle;
            self.shared.told.1.notify_all();
            if !mailbox.woken {
                let _ = self
                    .shared
                    .post
                    .1
                    .wait_timeout(mailbox, wait)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        }
    }

    fn told(&self) -> MutexGuard<'_, Told> {
        lock(&self.shared.told.0)
    }

    /// Whether a hand-back is still to be done.
    fn owes(&self) -> bool {
        self.slots
            .values()
            .any(|slot| matches!(slot.pending, Some(Want::Back(_))))
    }

    /// Whether anything at all is still to be done.
    fn owes_anything(&self) -> bool {
        self.slots.values().any(|slot| slot.pending.is_some())
    }

    /// How long until the next round: at once while a hand-back waits for
    /// a lock another process holds, by the MSI cooler's spacing while a
    /// falling duty waits for it, by the Kraken X's resend while it holds a
    /// duty, and otherwise a tick.
    fn next_round(&self) -> Duration {
        let mut wait = self.timing.tick;
        for slot in self.slots.values() {
            match (slot.pending, slot.sent) {
                (Some(Want::Back(_)), _) => wait = wait.min(Duration::from_millis(20)),
                (Some(Want::Duty(_)), Some((_, when))) => {
                    let due = self.timing.msi_spacing.saturating_sub(when.elapsed());
                    wait = wait.min(due.max(Duration::from_millis(1)));
                }
                (None, Some((_, when))) if self.written.lapses() => {
                    let due = self.timing.resend.saturating_sub(when.elapsed());
                    wait = wait.min(due.max(Duration::from_millis(1)));
                }
                _ => {}
            }
        }
        wait
    }

    /// Makes one call into the device, saying meanwhile that it is inside
    /// one; a call that fails drops the link.
    fn call<T>(
        &mut self,
        work: impl FnOnce(Written, &dyn Link) -> Result<T, HwError>,
    ) -> Result<T, HwError> {
        let Some(link) = self.link.as_deref() else {
            self.told().unlinked = true;
            return Err(HwError::Access("the device is not open".to_owned()));
        };
        self.told().inside_since = Some(Instant::now());
        let outcome = work(self.written, link);
        self.told().inside_since = None;
        // A lock another process holds says nothing of the device or its
        // handle: the call is tried again with both as they are.
        if outcome
            .as_ref()
            .is_err_and(|problem| !matches!(problem, HwError::BusBusy { .. }))
        {
            // What it holds is not known after a call that failed, and a
            // device unplugged and plugged in again has a handle of its own.
            self.link = None;
            self.base = None;
            self.told().unlinked = true;
        }
        outcome
    }

    /// What the device holds now; for the Arctic, waiting up to `wait` for
    /// its push.
    fn now_of(&mut self, wait: Duration) -> Result<Option<Now>, HwError> {
        self.call(|written, link| writing::read_now(written, link, wait))
    }

    /// What a command is built on: the Arctic's duties as last sent or
    /// found, read where there are none; an MSI cooler's configuration as
    /// it stands, read before every write as the template reads it
    /// (`MsiCoreLiquidController.cs`, lines 151-221); nothing for the Kraken
    /// X.
    fn base_of(&mut self) -> Result<Option<Now>, HwError> {
        match (self.written, self.base) {
            (Written::Arctic, Some(base)) => Ok(Some(base)),
            (Written::KrakenX, _) => Ok(Some(Now::KrakenX)),
            (written, _) => {
                let now = self.now_of(self.timing.first_wait)?;
                if written == Written::Arctic {
                    self.base = now;
                }
                Ok(now)
            }
        }
    }

    /// Sends `wanted` on what the device holds, and keeps what it now holds.
    fn apply(&mut self, wanted: &[(Output, Wanted)]) -> Result<(), HwError> {
        let base = self
            .base_of()?
            .ok_or_else(|| HwError::Access("the device has not answered".to_owned()))?;
        let commands = writing::commands(&base, wanted);
        if commands.is_empty() {
            return Ok(());
        }
        self.call(|written, link| writing::send(written, link, &commands))?;
        if self.written == Written::Arctic {
            self.base = Some(writing::after(&base, wanted));
        }
        self.sent_at = Some(Instant::now());
        Ok(())
    }

    /// Answers one look.
    fn look(&mut self, look: Look) -> Result<Option<Now>, HwError> {
        match look {
            Look::Original {
                output,
                nothing_held,
            } => {
                let now = self.now_of(self.timing.first_wait)?;
                if self.written == Written::Arctic
                    && let Some(read @ Now::Arctic(duties)) = now
                {
                    match (&mut self.base, output.channel) {
                        (Some(Now::Arctic(base)), writing::Channel::Arctic(number))
                            if !nothing_held =>
                        {
                            if let (Some(slot), Some(value)) =
                                (base.get_mut(number), duties.get(number))
                            {
                                *slot = *value;
                            }
                        }
                        (base, _) => *base = Some(read),
                    }
                }
                Ok(now)
            }
            Look::Afresh => self.now_of(self.timing.first_wait),
            Look::Firmware => {
                let wait = self.timing.firmware_wait;
                let version = self.call(|_, link| nzxt::read_kraken_x_firmware(link, wait))?;
                self.told().firmware = version.map_or(Asked::Silent, Asked::Version);
                Ok(Some(Now::KrakenX))
            }
            Look::Check => {
                if self.written == Written::Arctic {
                    self.now_of(Duration::ZERO)?;
                }
                self.now_of(self.timing.check_wait)
            }
        }
    }

    fn answer_look(&mut self, ticket: Ticket, answer: Result<Option<Now>, HwError>) {
        self.say(answer.as_ref().err());
        let answer = answer.map_err(|error| BackendError::Access(error.to_string()));
        self.told().looked.insert(ticket, answer);
        self.shared.told.1.notify_all();
    }

    /// Does what is wanted of every output, as far as it may now.
    fn apply_pending(&mut self) {
        let controls: Vec<ControlId> = self
            .slots
            .iter()
            .filter(|(_, slot)| slot.pending.is_some())
            .map(|(control, _)| control.clone())
            .collect();
        for control in controls {
            let Some(slot) = self.slots.get(&control).copied() else {
                continue;
            };
            match slot.pending {
                Some(Want::Duty(percent)) => self.send_duty(&control, slot, percent),
                Some(Want::Back(ticket)) => self.send_back(&control, slot, ticket),
                None => {}
            }
        }
    }

    /// Sends a duty where it changed, keeping the MSI cooler's spacing for
    /// one that falls.
    fn send_duty(&mut self, control: &ControlId, slot: Slot, percent: u8) {
        if let Some((sent, when)) = slot.sent
            && sent == percent
            && !(self.written.lapses() && when.elapsed() >= self.timing.resend)
        {
            self.settle(control, None);
            return;
        }
        // An MSI cooler's configuration is not sent more often than it has
        // to be; a duty that rises goes at once.
        if let (Written::CoreLiquid { .. }, Some((sent, when))) = (self.written, slot.sent)
            && percent < sent
            && when.elapsed() < self.timing.msi_spacing
        {
            return;
        }
        let sent = self.apply(&[(slot.output, Wanted::Duty(percent))]);
        self.say(sent.as_ref().err());
        match sent {
            Ok(()) => {
                if let Some(kept) = self.slots.get_mut(control) {
                    kept.sent = Some((percent, Instant::now()));
                }
                self.told().errors.remove(control);
                self.settle(control, None);
            }
            Err(problem) => {
                self.told()
                    .errors
                    .insert(control.clone(), failed(control, &problem));
                self.settle(control, None);
            }
        }
    }

    /// Hands an output back: sends what it held - an Arctic channel's at
    /// half at least, which `writing::commands` builds (ADR-0254) -, or - for
    /// the Kraken X - stops sending. A lock another process holds is waited
    /// out, round by round, for as long as it is held: the caller has its
    /// own deadline.
    fn send_back(&mut self, control: &ControlId, slot: Slot, ticket: Ticket) {
        if self.written != Written::KrakenX {
            let sent = self.apply(&[(slot.output, Wanted::Back(slot.held))]);
            self.say(sent.as_ref().err());
            if let Err(problem) = sent {
                if matches!(problem, HwError::BusBusy { .. }) {
                    return;
                }
                self.settle(control, None);
                self.answer_hand_back(ticket, Err(failed(control, &problem)));
                return;
            }
        }
        self.slots.remove(control);
        info!(
            control = control.as_str(),
            "a USB output is handed back - what it held before is on it again, an Arctic channel at half at least"
        );
        self.answer_hand_back(ticket, Ok(()));
    }

    fn answer_hand_back(&mut self, ticket: Ticket, answer: Result<(), BackendError>) {
        self.told().handed.insert(ticket, answer);
        self.shared.told.1.notify_all();
    }

    /// Takes the wish of an output as done, leaving `then` in its place.
    fn settle(&mut self, control: &ControlId, then: Option<Want>) {
        if let Some(slot) = self.slots.get_mut(control) {
            slot.pending = then;
        }
    }

    /// Says once that the device stopped answering, and once that it
    /// answers again.
    fn say(&mut self, problem: Option<&HwError>) {
        match problem {
            Some(problem) if !self.failing => {
                warn!(prefix = %self.prefix, %problem, "a written USB device stopped answering");
                self.failing = true;
            }
            None if self.failing => {
                info!(prefix = %self.prefix, "a written USB device answers again");
                self.failing = false;
            }
            _ => {}
        }
    }

    /// One round's look at the device while something is held on it: its
    /// queue drained, somebody else's write noticed, a Kraken's duty sent
    /// again.
    fn watch(&mut self) -> Result<(), HwError> {
        if self.slots.is_empty() || self.link.is_none() {
            return Ok(());
        }
        match self.written {
            Written::Arctic => self.watch_arctic(),
            Written::CoreLiquid { .. } => self.watch_cooler(),
            Written::KrakenX => self.resend(),
        }
    }

    /// The Arctic's reports against what was sent: a duty that differs once
    /// the report had time to follow is somebody else's.
    fn watch_arctic(&mut self) -> Result<(), HwError> {
        let Some(Now::Arctic(reported)) = self.now_of(Duration::ZERO)? else {
            return Ok(());
        };
        let settled = self
            .sent_at
            .is_none_or(|sent| sent.elapsed() >= self.timing.settled);
        if !settled {
            return Ok(());
        }
        let held: Vec<(ControlId, Slot)> = self
            .slots
            .iter()
            .map(|(control, slot)| (control.clone(), *slot))
            .collect();
        for output in self.written.outputs() {
            let writing::Channel::Arctic(number) = output.channel else {
                continue;
            };
            let shown = reported.get(number).copied().unwrap_or_default();
            match held.iter().find(|(_, slot)| slot.output == *output) {
                Some((control, slot)) => {
                    if let Some((duty, _)) = slot.sent
                        && duty != shown
                    {
                        self.foreign(control);
                    }
                }
                // Not HardwareCockpit's: whatever it holds is somebody else's to
                // set, and a command for another channel carries it as it
                // is.
                None => {
                    if let Some(Now::Arctic(base)) = self.base.as_mut()
                        && let Some(slot) = base.get_mut(number)
                    {
                        *slot = shown;
                    }
                }
            }
        }
        Ok(())
    }

    /// An MSI cooler's configuration every `look_every`, against what was
    /// sent.
    fn watch_cooler(&mut self) -> Result<(), HwError> {
        let due = self
            .looked_at
            .is_none_or(|looked| looked.elapsed() >= self.timing.look_every);
        let ours: Vec<(ControlId, Slot)> = self
            .slots
            .iter()
            .filter(|(_, slot)| slot.sent.is_some())
            .map(|(control, slot)| (control.clone(), *slot))
            .collect();
        if !due || ours.is_empty() {
            return Ok(());
        }
        self.looked_at = Some(Instant::now());
        let Some(now) = self.now_of(Duration::ZERO)? else {
            return Ok(());
        };
        for (control, slot) in ours {
            let Some((duty, _)) = slot.sent else {
                continue;
            };
            let expected =
                writing::after(&now, &[(slot.output, Wanted::Duty(duty))]).held(&slot.output);
            if now.held(&slot.output) != expected {
                self.foreign(&control);
            }
        }
        Ok(())
    }

    /// The Kraken X's duty sent again every `resend` on this thread's own
    /// clock: its reports carry speeds and no duty, so there is nothing to
    /// compare, only a queue to keep short.
    fn resend(&mut self) -> Result<(), HwError> {
        let _ = self.now_of(Duration::ZERO)?;
        let due: Vec<(ControlId, Output, u8)> = self
            .slots
            .iter()
            .filter_map(|(control, slot)| {
                let (duty, when) = slot.sent?;
                (slot.pending.is_none() && when.elapsed() >= self.timing.resend)
                    .then(|| (control.clone(), slot.output, duty))
            })
            .collect();
        for (control, output, duty) in due {
            self.apply(&[(output, Wanted::Duty(duty))])?;
            if let Some(slot) = self.slots.get_mut(&control) {
                slot.sent = Some((duty, Instant::now()));
            }
        }
        Ok(())
    }

    /// Notes an output somebody else wrote to, once: the outputs hand it to
    /// the service, which hands it back and stops driving it (ADR-0065).
    fn foreign(&mut self, control: &ControlId) {
        if let Some(slot) = self.slots.get_mut(control)
            && slot.sent.take().is_some()
        {
            warn!(
                control = control.as_str(),
                "a USB output holds a duty HardwareCockpit did not send - another program writes to it"
            );
            self.told().foreign.push(control.clone());
        }
    }

    /// After a panic: every output something of this writer's is on is
    /// handed back once, and every caller waiting is answered.
    fn after_a_panic(&mut self) {
        error!(
            prefix = %self.prefix,
            "the writer of a USB device panicked - handing back what it holds"
        );
        let slots: Vec<(ControlId, Slot)> = self
            .slots
            .iter()
            .map(|(control, slot)| (control.clone(), *slot))
            .collect();
        for (control, slot) in slots {
            let owed = matches!(slot.pending, Some(Want::Back(_)));
            if (slot.sent.is_some() || owed) && self.written != Written::KrakenX {
                let attempt = catch_unwind(AssertUnwindSafe(|| {
                    self.apply(&[(slot.output, Wanted::Back(slot.held))])
                }));
                if !matches!(attempt, Ok(Ok(()))) {
                    error!(
                        control = control.as_str(),
                        "could not hand back after the panic"
                    );
                }
            }
            if let Some(Want::Back(ticket)) = slot.pending {
                self.answer_hand_back(
                    ticket,
                    Err(BackendError::Access(format!(
                        "{control} - the writer of its device has ended"
                    ))),
                );
            }
        }
        self.slots.clear();
        let mut told = self.told();
        told.dead = true;
        told.inside_since = None;
        drop(told);
        self.shared.told.1.notify_all();
    }
}
