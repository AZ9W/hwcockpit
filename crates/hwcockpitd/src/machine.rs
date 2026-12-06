// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Everything that reaches hardware, behind the one lock that guards it.
//!
//! Until now the service was single threaded and owned its backends outright.
//! The power manager changes that: it calls on a thread of its own, while the
//! control loop is running, and what it wants done - hand every fan back
//! before the machine sleeps - is the same work the loop does. Two threads,
//! one chip, so one lock (`docs/02-architecture/security-model.md`, 2.2,
//! which calls it the Hardware-Sperre).
//!
//! # Suspend is handled in the callback, resume is not
//!
//! A suspend has no later. Windows gives an application about two seconds and
//! then stops executing it, so handing the controls back has to happen inside
//! the notification, and the lock is taken with a deadline rather than waited
//! on.
//!
//! A resume has all the time in the world, and the work it needs - probing the
//! LPC bus, enumerating USB devices - is exactly the kind of thing that must
//! not happen on a system callback thread. So waking only sets a flag, and the
//! control loop does the work on its next pass.

use crate::eventlog::{Event, report};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::{Duration, Instant};

use hwcockpit_engine::backend::{BackendError, Inventory, OriginalState};
use hwcockpit_engine::model::{ControlId, Duty};
use hwcockpit_engine::{Backends, Readings};
use hwcockpit_platform::power::{PowerEvent, PowerHandler};
use tracing::{debug, error, info, warn};

use crate::restore::{DriveError, Driver, Paused};

/// How long the suspend notification waits for the lock.
///
/// Microsoft's figure for how long an application may take before the machine
/// suspends anyway is two seconds. This stays under it: a hand-back that
/// arrives after the machine has stopped executing never happened.
const SUSPEND_BUDGET: Duration = Duration::from_millis(1500);

/// Whether the machine is on its way to sleep: set by the suspend
/// notification, cleared by the resume.
///
/// For the readers on their own threads, which have no `Machine` to ask: a
/// device that stops answering while the machine goes to sleep is the sleep,
/// not a fault, and is said at `info` rather than as a warning (decided on
/// 2026-10-19). Process-wide because the power manager's notification is.
static GOING_TO_SLEEP: AtomicBool = AtomicBool::new(false);

/// Whether the machine is on its way to sleep ([`GOING_TO_SLEEP`]).
pub(crate) fn going_to_sleep() -> bool {
    GOING_TO_SLEEP.load(Ordering::Acquire)
}

/// How long the clean stop waits, in all, for a bus another program holds
/// (ADR-0083).
///
/// The service tells the service control manager to expect the stop within
/// five seconds (`STOP_WAIT_HINT_MS` in hwcockpit-platform). Three of them for
/// the hand-back leaves room for the rest of the way out, and is longer than
/// another holder of the bus mutex keeps it for an update - a process that
/// follows the shared mutex convention gives up after a tenth of a second.
const STOP_BUDGET: Duration = Duration::from_secs(3);

/// How long the hand-back after a panic waits for the hardware to confirm it,
/// in all.
///
/// Shorter than [`STOP_BUDGET`]: the process ends right after. The watchdog
/// does not count the loop's silence while it lasts, and [`EXCUSE_MARGIN`]
/// beyond it (`Shared::panicked`) - until 2026-10-25 it did, and gave a stalled
/// loop three seconds (`watchdog::SHORTEST_STALL`) before it ended the process
/// in the middle of the hand-back. A round of the graphics card's writer is
/// well inside it.
pub(crate) const PANIC_BUDGET: Duration = Duration::from_secs(1);

/// How much longer than its own budget a hand-back excuses the loop's silence
/// from the watchdog.
///
/// The budget is how long the hand-back waits for the hardware; around it come
/// the wait for the lock and the writes of the state file. A second covers
/// those on any machine this runs on. Past it the watchdog counts again, so
/// that a hand-back that hangs is caught as any other stall.
const EXCUSE_MARGIN: Duration = Duration::from_secs(1);

/// How many good cycles the control loop has to show after a stall before it
/// is allowed to take the controls over again.
///
/// The Karenzzeit of the safety model. A loop that has just missed five cycles
/// has not shown anything yet; handing it the fans back on its first good pass
/// would make a loop that stutters take them and lose them over and over.
const RECOVERY_CYCLES: u32 = 3;

/// How long a writable backend that did not answer its enumeration waits before
/// it is asked again.
///
/// Not every pass: asking is a probe of the chip's bus, made under the
/// hardware lock in the middle of the control loop, and a chip whose bus
/// another process holds may keep it for a while. Not never either, which is
/// what it was: one busy moment at a wake or a start used to cost the
/// mainboard - its fans and its sensors - until the service started again.
const ASK_AGAIN: Duration = Duration::from_secs(30);

/// How long to wait between attempts at the lock.
///
/// Short enough to be invisible against the budget, long enough not to spin a
/// core while the control loop finishes its cycle.
const LOCK_RETRY: Duration = Duration::from_millis(5);

/// What the control loop has still to catch up with.
///
/// One value rather than two flags, because the two questions it answers are
/// not independent: there is no waking without enumerating again, and there
/// was no way to say that while they were separate. The difference between
/// the two occasions is whether the firmware can have been at the chip in the
/// meantime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CatchUp {
    /// Nothing.
    Nothing,
    /// Somebody asked for the hardware to be enumerated again
    /// (`sensors.rescan`, ADR-0027). The controls went back to their boards a
    /// moment ago and come straight back; no POST in between, so the saved
    /// states still describe the chip.
    Rescan,
    /// The machine has woken. Out of hibernation it has been through POST,
    /// and then the saved bytes describe a state the hardware no longer has
    /// (ADR-0067). Outranks a rescan: a wake asks for everything a rescan
    /// asks for and one thing more.
    Wake,
}

/// The hardware, the write path and what is currently taken over.
#[expect(
    clippy::struct_excessive_bools,
    reason = "four facts that hold apart - asleep, released on request, a state file behind, \
              every output at full on request (ADR-0223) - any of them with any other; an \
              enum of their combinations would name sixteen states nobody thinks in"
)]
pub(crate) struct Machine {
    backends: Backends,
    driver: Driver,
    /// Every control the service may drive, as of the last enumeration.
    controls: Vec<ControlId>,
    /// What the writable backends last offered.
    ///
    /// Kept so the control loop can merge it with what the samplers offer
    /// without enumerating again. Enumerating is a probe of the LPC bus, and
    /// the loop needs the list far more often than the hardware changes.
    inventory: Inventory,
    /// Whether the machine is between a suspend notification and a resume.
    asleep: bool,
    /// The controls the suspend handed back, until the wake has looked at
    /// the chip (ADR-0067).
    ///
    /// They are with their boards, and the claim on them stands. Handing
    /// them back again before that look is no hand-back but a write: out of
    /// hibernation the firmware has set the chip afresh, and the bytes saved
    /// before the sleep would go over what it set - the state the look is
    /// about to take for the original. Which is what the control loop's
    /// first pass after a wake did on the test machine: it ran before
    /// Windows said the machine had woken (seen on 2026-10-19).
    ///
    /// Not every control held: one the suspend could not hand back is still
    /// driven, and handing it back stays the right thing to do.
    paused_for_sleep: BTreeSet<ControlId>,
    /// The controls a sleep or a rescan left taken over, until the control
    /// loop has caught up with it ([`Machine::take_still_taken`]).
    ///
    /// The ones its hand-back could not reach, and after a sleep the suspend
    /// could not announce every one held. They are in manual mode at the
    /// last duty they were written, and the loop has to go on counting them
    /// as driven: it used to forget everything it drove when it made its
    /// plan afresh, and a plan that no longer named one of these never
    /// handed it back - it held that duty until the service stopped
    /// (ADR-0078; found on 2026-10-19).
    still_taken: BTreeSet<ControlId>,
    /// Whether everything has been handed to the firmware on request
    /// (`controls.release_all`, ADR-0037).
    ///
    /// Not the same as sleeping, although it gates the same writes: the
    /// machine is awake and reading, only nothing is driven. It holds for
    /// this run of the service and no longer - a restart regulates again,
    /// and the status says which of the two is the case.
    released: bool,
    /// What the control loop has still to catch up with.
    owed: CatchUp,
    /// How many good cycles the loop still owes after a stall.
    recovering: u32,
    /// Controls another program has written to, and that this service has
    /// therefore handed back and stopped driving (ADR-0065).
    ///
    /// Per output and not per encounter: somebody who leaves one fan to
    /// another process and the rest to HardwareCockpit would get back either too much
    /// or too little from a per-encounter answer. It holds until somebody
    /// asks for the output back through [`Machine::reclaim`] - a wake, a
    /// rescan and a release do not clear it, because none of them is an
    /// answer to the question it asks.
    displaced: BTreeSet<ControlId>,
    /// Of the outputs another program wrote to, those whose hand-back after
    /// that write did not go through - the bus held, the chip refusing
    /// (ADR-0272): not with their firmware, so the other program alone drives
    /// them. Nothing is written to them, as to every displaced output:
    /// ADR-0078's full speed is for an output nobody drives, and writing over
    /// one another program drives would bring back the fight ADR-0065 ended.
    ///
    /// For the frame, which says `foreign_unreturned` for them rather than
    /// `foreign`, and the alarm `foreign_writer`, which says that the other
    /// program alone drives the output (`control::left_with_another`). An
    /// output leaves the set when a later hand-back of it goes through - a
    /// sleep's, a release's, a rescan's, a stall's
    /// ([`Machine::pause_apart`]) - and when somebody takes it back
    /// ([`Machine::reclaim`]).
    left_with_another: BTreeSet<ControlId>,
    /// When a writable backend that did not answer is asked again, or `None`
    /// when every one of them answered.
    ask_again_at: Option<Instant>,
    /// How long that is after the refusal: [`ASK_AGAIN`], shorter in tests.
    ask_again: Duration,
    /// Whether the state file could not be brought in line on the last pass
    /// ([`Machine::read`]), so that it is said once.
    unsettled: bool,
    /// The controls a release or a stall could not hand back, run at full
    /// and tried again until their board has them (ADR-0078).
    ///
    /// For the two pauses the control loop cannot follow up itself: after a
    /// release it writes nothing, after a stall it is the thing that has
    /// stopped. Its own hand-back has the same rule in its own set
    /// (`control.rs`, `hand_back`). Until 2026-10-24 a refusal here was logged
    /// and never tried again, and a fan stood in manual mode at its last duty -
    /// which can be nought - while the window said the board had it. Emptied
    /// when the loop takes over again: from then on what it plans decides.
    unreturned: BTreeSet<ControlId>,
    /// Outputs whose writes kept failing for longer than the watchdog's
    /// patience, and where each stands now (ADR-0223).
    ///
    /// Per output, and held until somebody takes it back through
    /// [`Machine::reclaim`], as a displaced output is (ADR-0065): a wake, a
    /// rescan and a release do not clear it. Until it is with its firmware,
    /// [`Machine::retry_undriveable`] asks for the hand-back on every pass
    /// and runs it at full meanwhile where the hand-back is refused
    /// (ADR-0078).
    undriveable: BTreeMap<ControlId, Undriveable>,
    /// Whether every control was run at full on request, without a saved state,
    /// in a run whose state file could not be read (ADR-0223).
    ///
    /// From then on nothing of this run hands anything back - not the stop,
    /// not a sleep, not a release: what the backends saved before that write
    /// is the duty a dead run left as often as the board's, and the firmware
    /// takes the outputs back at the next restart of the machine
    /// ([`Machine::to_hand_back`]).
    all_full: bool,
    /// The controls that full speed on request was tried on, over every
    /// request ([`Machine::ran_at_full`]): what the frame marks `all_full`,
    /// read off what was written rather than worked out again from a
    /// configuration that may have changed since.
    ran_at_full: BTreeSet<ControlId>,
}

/// Where an output stands whose writes kept failing (ADR-0223).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Undriveable {
    /// Handed back: its firmware regulates it, and the service does not
    /// write to it until it is taken back.
    WithFirmware,
    /// The hand-back was refused, and it runs at full until it goes through
    /// (ADR-0078).
    AtFull,
    /// Neither the hand-back nor full speed went through: it stands at
    /// whatever it was last given, and both are tried again on every pass.
    ///
    /// Also a hand-back that was asked for and that its hardware has not
    /// confirmed yet - a graphics card's cooler, whose backend answers the
    /// request at once and keeps its saved state until the card reports the
    /// policy it was found with (ADR-0175, ADR-0176; `NvidiaCoolers::restore`).
    /// Nothing has reached the card until then, and a card whose driver
    /// refuses every call never confirms (decided on 2026-11-18). The
    /// hand-back is asked for again on every pass; full speed is not, since
    /// the hand-back was not refused and a level would end it.
    Unreached,
}

impl Undriveable {
    /// The language-neutral code, for the log and the event.
    pub(crate) const fn code(self) -> &'static str {
        match self {
            Self::WithFirmware => "handed_back",
            Self::AtFull => "at_full",
            Self::Unreached => "unreached",
        }
    }
}

impl Machine {
    /// Takes ownership of the backends and the write path.
    pub(crate) fn new(backends: Backends, driver: Driver) -> Self {
        Self {
            backends,
            driver,
            controls: Vec::new(),
            inventory: Inventory::default(),
            asleep: false,
            paused_for_sleep: BTreeSet::new(),
            still_taken: BTreeSet::new(),
            released: false,
            owed: CatchUp::Nothing,
            recovering: 0,
            displaced: BTreeSet::new(),
            left_with_another: BTreeSet::new(),
            ask_again_at: None,
            ask_again: ASK_AGAIN,
            unsettled: false,
            unreturned: BTreeSet::new(),
            undriveable: BTreeMap::new(),
            all_full: false,
            ran_at_full: BTreeSet::new(),
        }
    }

    /// Asks every writable backend what it offers and remembers the controls.
    ///
    /// The sources that are only read are not here: they are enumerated on
    /// their own threads and merged by the caller (ADR-0060).
    pub(crate) fn enumerate(&mut self) -> (Inventory, Vec<(String, BackendError)>) {
        let (inventory, problems) = self.backends.enumerate();
        self.offering(&inventory, Instant::now());
        (inventory, problems)
    }

    /// Asks again the writable backends that did not answer their last
    /// enumeration, once [`ASK_AGAIN`] has passed since.
    ///
    /// Returns the inventory when one of them has answered now, for the
    /// control loop to plan for. Nothing was handed back for it - the
    /// backends that answered before were never asked again, and what they
    /// drive is still driven. Not while a wake or a rescan is owed, nor while
    /// the machine is going to sleep: those enumerate everything anyway.
    pub(crate) fn enumerate_late(&mut self, now: Instant) -> Option<Inventory> {
        if self.asleep || self.owed != CatchUp::Nothing {
            return None;
        }
        if now < self.ask_again_at? {
            return None;
        }
        let (inventory, problems, answered) = self.backends.enumerate_unanswered();
        for (prefix, error) in &problems {
            // Said at `debug`: the first refusal was a warning, and one every
            // half minute would bury the file.
            debug!(backend = prefix, problem = %error, "backend still cannot be enumerated");
        }
        self.offering(&inventory, now);
        if answered == 0 {
            return None;
        }
        info!(
            backends = answered,
            sensors = inventory.sensors.len(),
            controls = inventory.controls.len(),
            "a backend that could not be enumerated has answered"
        );
        Some(inventory)
    }

    /// Takes what the writable backends offer now as the machine's, and
    /// says when to ask the ones that did not answer.
    fn offering(&mut self, inventory: &Inventory, now: Instant) {
        self.controls = inventory
            .controls
            .iter()
            .map(|control| control.id.clone())
            .collect();
        self.inventory = inventory.clone();
        self.ask_again_at = (!self.backends.unanswered().is_empty()).then(|| now + self.ask_again);
    }

    /// Asks a backend that did not answer again after `pause` rather than
    /// [`ASK_AGAIN`], so that a test of the loop need not wait half a minute.
    #[cfg(test)]
    pub(crate) fn ask_again_after(&mut self, pause: Duration) {
        self.ask_again = pause;
    }

    /// What the writable backends offered at the last enumeration.
    pub(crate) fn inventory(&self) -> &Inventory {
        &self.inventory
    }

    /// Reads every backend into `out`, and brings the state file in line
    /// with what they hold now.
    ///
    /// The second for a hand-back done after the call that asked for it - a
    /// graphics card's cooler, confirmed by the card a round of its writer
    /// later (ADR-0175, ADR-0176): its state leaves the file on the first
    /// pass after the confirmation, not at the next write. A file that
    /// cannot be written is said once, and once when it can again.
    pub(crate) fn read(&mut self, out: &mut Readings) -> Vec<(String, BackendError)> {
        let problems = self.backends.read(out);
        match self.driver.settle(&self.backends) {
            Ok(()) => {
                if std::mem::replace(&mut self.unsettled, false) {
                    info!("the saved hardware state is up to date again");
                }
            }
            Err(error) => {
                if !std::mem::replace(&mut self.unsettled, true) {
                    error!(problem = %error, "the saved hardware state could not be updated");
                }
            }
        }
        problems
    }

    /// Drives a control, through the write path that saves first.
    pub(crate) fn write(&mut self, control: &ControlId, duty: Duty) -> Result<(), DriveError> {
        if let Some(refusal) = self.refusal(control) {
            return Err(refusal);
        }
        self.driver.write(&mut self.backends, control, duty)?;
        // Asked right after the write, because that is when a backend can have
        // noticed: the comparison happens under the same bus lock as the write
        // it is about to make. Anything else would be answering about a state
        // the service's own writing has already overtaken.
        let displaced = self.backends.displaced();
        if !displaced.is_empty() && self.hand_back_the_displaced(displaced).contains(control) {
            return Err(DriveError::Displaced(control.to_string()));
        }
        // Every write, every cycle - which is why it is `debug`. The one place
        // all of them pass: the loop, a calibration and a curve taken over
        // after a wake all come through here.
        debug!(
            control = control.as_str(),
            duty = duty.percent(),
            "duty written"
        );
        Ok(())
    }

    /// Drives several controls, as [`Machine::write`] drives one, the duties
    /// handed to the backends together (ADR-0199): a chip behind an EC
    /// window takes a pass's in one request rather than one per fan. Each
    /// answer in the order given.
    pub(crate) fn write_all(
        &mut self,
        writes: &[(ControlId, Duty)],
    ) -> Vec<Result<(), DriveError>> {
        let mut answers: Vec<Result<(), DriveError>> = Vec::with_capacity(writes.len());
        let mut going: Vec<usize> = Vec::new();
        for (at, (control, _)) in writes.iter().enumerate() {
            if let Some(refusal) = self.refusal(control) {
                answers.push(Err(refusal));
            } else {
                going.push(at);
                answers.push(Ok(()));
            }
        }
        if going.is_empty() {
            return answers;
        }
        // `going` holds positions in `writes`, as in `answers`: every look-up
        // below finds its place.
        let mine: Vec<(ControlId, Duty)> = going
            .iter()
            .filter_map(|&at| writes.get(at).cloned())
            .collect();
        let written = self.driver.write_all(&mut self.backends, &mine);
        for (&at, answer) in going.iter().zip(written) {
            if let Some(slot) = answers.get_mut(at) {
                *slot = answer;
            }
        }
        // Asked after the writes, as `write` asks after its one.
        let displaced = self.backends.displaced();
        let handed = if displaced.is_empty() {
            Vec::new()
        } else {
            self.hand_back_the_displaced(displaced)
        };
        for &at in &going {
            let (Some((control, duty)), Some(answer)) = (writes.get(at), answers.get_mut(at))
            else {
                continue;
            };
            if answer.is_err() {
                continue;
            }
            if handed.contains(control) {
                *answer = Err(DriveError::Displaced(control.to_string()));
                continue;
            }
            debug!(
                control = control.as_str(),
                duty = duty.percent(),
                "duty written"
            );
        }
        answers
    }

    /// Why a write of this control is refused before it reaches the driver,
    /// if it is.
    fn refusal(&self, control: &ControlId) -> Option<DriveError> {
        if self.asleep {
            // The notification has arrived but the machine has not stopped
            // yet, so this loop can still tick. Taking a control back over now
            // would undo the hand-back that was the point of the notification.
            return Some(DriveError::Suspending);
        }
        if self.owed == CatchUp::Wake {
            // Woken, and the chip not looked at yet. The power manager's
            // `Resumed` can arrive between the loop's read and its writes, and
            // a write then would put this run's duty on a chip the firmware may
            // have reset - and the look that follows would find the service's
            // own duty there and keep the old saved state as if nothing had
            // happened (ADR-0067). The loop's next pass looks first.
            return Some(DriveError::Waking);
        }
        if self.released {
            // Somebody asked for hands off. Every road in ends here, the
            // loop's and a calibration's alike - otherwise "everything to
            // the firmware" would hold for the curves and not for the one
            // dialogue that drives a fan on purpose.
            return Some(DriveError::Released);
        }
        if self.recovering > 0 {
            return Some(DriveError::Recovering {
                cycles: self.recovering,
            });
        }
        if self.displaced.contains(control) {
            // The refusal that makes the decision hold. Without it the loop
            // would take the output back on its very next pass, and "handed
            // back and left alone" would last a cycle (ADR-0065).
            return Some(DriveError::Displaced(control.to_string()));
        }
        if self.undriveable.contains_key(control) {
            // The same for an output given up on after its writes kept failing
            // (ADR-0223): its curve's duty would undo the hand-back, or the
            // full speed, on the next pass. What it is still given - full while
            // the hand-back is refused - goes past this gate
            // (`Machine::retry_undriveable`).
            return Some(DriveError::Undriveable(control.to_string()));
        }
        None
    }

    /// Hands one control back.
    ///
    /// Refused for a control the suspend handed back, until the wake has
    /// looked at the chip ([`Machine::paused_for_sleep`]): it is with its
    /// board already, and the bytes a hand-back would put there now are
    /// the ones from before the sleep. Refused with the reason a write gets
    /// in the same moment - [`DriveError::Suspending`] while the machine is
    /// marked asleep, [`DriveError::Waking`] once it has woken.
    ///
    /// An output given up on after its writes kept failing is with its firmware
    /// once this goes through, whoever asked (ADR-0223) - and
    /// [`Undriveable::Unreached`] while its hardware has not confirmed the
    /// hand-back yet ([`Machine::confirmed_back`]).
    pub(crate) fn restore(&mut self, control: &ControlId) -> Result<(), DriveError> {
        if self.paused_for_sleep.contains(control) {
            return Err(if self.asleep {
                DriveError::Suspending
            } else {
                DriveError::Waking
            });
        }
        let restored = self.driver.restore(&mut self.backends, control);
        if matches!(restored, Ok(()) | Err(DriveError::NotCleared { .. }))
            && self.undriveable.contains_key(control)
        {
            let stands = if self.confirmed_back(control) {
                Undriveable::WithFirmware
            } else {
                Undriveable::Unreached
            };
            self.undriveable.insert(control.clone(), stands);
        }
        restored
    }

    /// Whether a hand-back of `control` that went through has its output
    /// with its hardware: its backend holds no saved state for it any more.
    ///
    /// For the backend whose hand-back is confirmed after the call that
    /// asked for it: a graphics card's cooler is handed back by a writer of
    /// its own, `NvidiaCoolers::restore` answers as soon as the writer is
    /// asked, and the state stays saved until the card reports the policy it
    /// was found with (ADR-0175, ADR-0176). Until then the hand-back is asked
    /// for and nothing has reached the card - a cooler whose driver refuses
    /// every call never gets there -, so an output given up on is
    /// [`Undriveable::Unreached`] rather than with its firmware (decided on
    /// 2026-11-18). The mainboard's chips and the USB devices let go of a
    /// state the moment their hand-back is through (`restore_with` in
    /// `crates/hwcockpitd/src/hardware.rs`, `settle_hand_back` in
    /// `crates/hwcockpitd/src/usb/outputs.rs`), so for them a hand-back that
    /// went through is confirmed, as it always was.
    fn confirmed_back(&self, control: &ControlId) -> bool {
        self.saved_state(control).is_none()
    }

    /// Gives up on an output whose writes have kept failing for longer than the
    /// watchdog's patience (ADR-0223): hands it to its firmware, or - where
    /// that is refused too - runs it at full (ADR-0078), and from now on
    /// refuses every write of its curve until somebody takes it back.
    ///
    /// Answers where it stands, or `None` where the suspend or the wake has
    /// it just now ([`DriveError::Suspending`], [`DriveError::Waking`]):
    /// nothing is decided in that window, and the loop asks again on its next
    /// pass. A hand-back asked for and not confirmed by its hardware yet - a
    /// graphics card's cooler - is [`Undriveable::Unreached`] until it is
    /// ([`Machine::confirmed_back`]).
    pub(crate) fn give_up(&mut self, control: &ControlId) -> Option<Undriveable> {
        let stands = match self.restore(control) {
            Ok(()) | Err(DriveError::NotCleared { .. }) if self.confirmed_back(control) => {
                Undriveable::WithFirmware
            }
            Ok(()) | Err(DriveError::NotCleared { .. }) => Undriveable::Unreached,
            Err(DriveError::Suspending | DriveError::Waking) => return None,
            Err(_) => self.full_while_refused(control),
        };
        self.undriveable.insert(control.clone(), stands);
        Some(stands)
    }

    /// Asks again for the hand-back of every output given up on that is not
    /// with its firmware yet, and runs those whose hand-back is still refused
    /// at full (ADR-0223; ADR-0078). For the control loop, on every pass.
    ///
    /// Answers the outputs that changed where they stand, with where they
    /// stand now - for the loop, which stops counting one as driven once its
    /// firmware has it. Nothing while the machine is going to sleep or has
    /// woken without the look at the chip: those hand back and look on their
    /// own (ADR-0067).
    ///
    /// A hand-back that goes through and is not confirmed yet - a graphics
    /// card's cooler, whose card confirms a round of its writer later - stays
    /// [`Undriveable::Unreached`] and is not run at full: it was not refused,
    /// and a level written now would end the hand-back the writer is making
    /// (`act` in `crates/hwcockpitd/src/nvidia/writer.rs`). Once the card
    /// confirms, the next pass finds it with its firmware.
    pub(crate) fn retry_undriveable(&mut self) -> Vec<(ControlId, Undriveable)> {
        if self.asleep || self.owed == CatchUp::Wake {
            return Vec::new();
        }
        // Not an output another program writes to (ADR-0272): neither full
        // speed nor the hand-back asked for every pass - the fight ADR-0065
        // ended. It was handed back when the foreign write was found, and is
        // left with that program where that was refused (found on 2026-11-20).
        let waiting: Vec<(ControlId, Undriveable)> = self
            .undriveable
            .iter()
            .filter(|(control, stands)| {
                **stands != Undriveable::WithFirmware && !self.displaced.contains(*control)
            })
            .map(|(control, stands)| (control.clone(), *stands))
            .collect();
        let mut changed = Vec::new();
        for (control, before) in waiting {
            let now = match self.driver.restore(&mut self.backends, &control) {
                Ok(()) | Err(DriveError::NotCleared { .. }) if self.confirmed_back(&control) => {
                    Undriveable::WithFirmware
                }
                Ok(()) | Err(DriveError::NotCleared { .. }) => Undriveable::Unreached,
                Err(_) if self.released => before,
                Err(_) => self.full_while_refused(&control),
            };
            self.undriveable.insert(control.clone(), now);
            if now != before {
                changed.push((control, now));
            }
        }
        changed
    }

    /// Full speed for an output whose hand-back was refused, past the gates
    /// of [`Machine::refusal`] - the one value that is safe without anybody
    /// deciding (ADR-0078).
    fn full_while_refused(&mut self, control: &ControlId) -> Undriveable {
        match self.driver.write(&mut self.backends, control, Duty::FULL) {
            Ok(()) => Undriveable::AtFull,
            Err(error) => {
                debug!(control = control.as_str(), problem = %error, "not at full either");
                Undriveable::Unreached
            }
        }
    }

    /// The outputs given up on after their writes kept failing, and where each
    /// stands (ADR-0223).
    pub(crate) fn undriveable(&self) -> Vec<(ControlId, Undriveable)> {
        self.undriveable
            .iter()
            .map(|(control, stands)| (control.clone(), *stands))
            .collect()
    }

    /// Whether this run may write nothing because its state file could not
    /// be read (ADR-0223, C; `Driver::unreadable`).
    pub(crate) fn unreadable(&self) -> bool {
        self.driver.unreadable()
    }

    /// Runs every control the last enumeration offered at full, without a saved
    /// state, in a run whose state file could not be read - on somebody's
    /// request, behind the right to manage (ADR-0223).
    ///
    /// Refused - `None` - in every other run: where the original state can
    /// be saved, a fan that should run at full is given a duty the usual
    /// way, and handed back at the stop. Once done, nothing of this run
    /// hands anything back any more ([`Machine::all_full`]); asking again
    /// writes full again, for a device that came back meanwhile.
    ///
    /// `uncheckable` are the outputs that wait for a consent of their own
    /// (ADR-0252), which the machine cannot tell by itself: whether an output
    /// is a pump, or has a speed sensor somebody paired, is the
    /// configuration's (`crate::control::waiting_for_consent`).
    ///
    /// Answers how many controls were tried and how many refused.
    pub(crate) fn all_full(&mut self, uncheckable: &[ControlId]) -> Option<(usize, usize)> {
        if !self.driver.unreadable() {
            return None;
        }
        self.all_full = true;
        // What the service could have taken over, which is all a dead run of
        // this boot can have left in manual mode: never a chip this build only
        // reads (AGENTS.md, rule 2), nor one that waits for somebody's consent
        // or its device's proof run (ADR-0173; ADR-0182) - nor one that waits
        // for a consent of its own, a pump or an output without a speed sensor
        // on a chip nothing has checked (ADR-0252; decided on 2026-11-20). Nor
        // one another program writes to: it has a driver, and full speed over
        // it is the fight ADR-0065 ended (ADR-0272).
        //
        // An output that only waits for its calibration (`calibrate_first`,
        // ADR-0173) is run at full with the rest, on purpose (decided on
        // 2026-11-28): it has a speed signal to be checked by, full is the
        // direction that cools, and somebody with the right to manage asked for
        // it. What the calibration guards is regulating on a chip nothing has
        // checked, and nothing is regulated here.
        let controls: Vec<ControlId> = self
            .inventory
            .controls
            .iter()
            .filter(|control| control.writable && !control.consent_first && !control.prove_first)
            .map(|control| control.id.clone())
            .filter(|control| !uncheckable.contains(control) && !self.displaced.contains(control))
            .collect();
        self.ran_at_full.extend(controls.iter().cloned());
        let refused = Driver::full_unsaved(&mut self.backends, &controls);
        for (control, error) in &refused {
            error!(
                control = control.as_str(),
                problem = %error,
                "could not run it at full on request"
            );
        }
        Some((controls.len(), refused.len()))
    }

    /// Whether every control was run at full on request without a saved state
    /// (ADR-0223).
    pub(crate) fn is_all_full(&self) -> bool {
        self.all_full
    }

    /// The controls [`Machine::all_full`] ran at full - every one it tried,
    /// over every request -, for the frame, which says `all_full` for them
    /// and for no other (`crate::control::at_full_on_request`).
    pub(crate) fn ran_at_full(&self) -> Vec<ControlId> {
        self.ran_at_full.iter().cloned().collect()
    }

    /// The original state saved for a control, while one is (ADR-0173): what a
    /// proof run compares the output with once it is handed back.
    pub(crate) fn saved_state(&self, control: &ControlId) -> Option<OriginalState> {
        self.backends
            .saved_states()
            .into_iter()
            .find(|(saved, _)| saved == control)
            .map(|(_, state)| state)
    }

    /// Whether a control holds again what `state` saved. Reads only.
    pub(crate) fn as_found(
        &mut self,
        control: &ControlId,
        state: &OriginalState,
    ) -> Result<bool, BackendError> {
        self.backends.as_found(control, state)
    }

    /// Gives every output another program has written back to its firmware.
    ///
    /// Now rather than at the next stop, and that is the whole of ADR-0065:
    /// the bytes this service saved are the ones the other program found, and
    /// they stop being the right ones the moment somebody else starts writing.
    /// Handing back immediately hands back while the saving is still worth
    /// something; every further cycle of fighting makes it worth less.
    ///
    /// Returns the controls handed back, so that a caller whose write led
    /// here can say that its duty did not stick.
    ///
    /// A hand-back that fails here is said and not insisted upon (ADR-0272):
    /// neither full speed nor another attempt, as ADR-0078 has for an output
    /// nobody drives - this one has a driver, the other program, and writing
    /// over it is the fight ADR-0065 ended. The output is left with that
    /// program ([`Machine::left_with_another`]), and the frame and the alarm
    /// say so instead of claiming a hand-back that did not happen.
    fn hand_back_the_displaced(&mut self, displaced: Vec<ControlId>) -> Vec<ControlId> {
        let mut handed = Vec::with_capacity(displaced.len());
        for control in displaced {
            handed.push(control.clone());
            match self.driver.restore(&mut self.backends, &control) {
                Ok(()) => {
                    self.left_with_another.remove(&control);
                }
                Err(error) => {
                    // The output stays in the set either way: this service
                    // does not drive something it has decided to let go of,
                    // whether or not the hand-back succeeded, and the state
                    // file still names it. Back with its hardware where only
                    // the file is behind (`DriveError::NotCleared`).
                    report!(
                        Event::HandBackFailed,
                        control = control.as_str(),
                        occasion = "after a foreign write",
                        problem = %error,
                        "could not hand back"
                    );
                    if matches!(error, DriveError::NotCleared { .. }) {
                        self.left_with_another.remove(&control);
                    } else {
                        self.left_with_another.insert(control.clone());
                    }
                }
            }
            self.displaced.insert(control);
        }
        handed
    }

    /// The controls that are with their firmware because somebody else wrote
    /// to them.
    pub(crate) fn displaced(&self) -> Vec<ControlId> {
        self.displaced.iter().cloned().collect()
    }

    /// Of those, the controls whose hand-back after the foreign write did
    /// not go through: the other program alone drives them (ADR-0272).
    pub(crate) fn left_with_another(&self) -> Vec<ControlId> {
        self.left_with_another.iter().cloned().collect()
    }

    /// Takes an output back that a foreign write had put down (ADR-0065).
    ///
    /// The answer to the question the state asks, and the only thing that
    /// clears it. Nothing is written here: the next pass of the loop takes the
    /// output over again if its plan wants it, the same way it does after a
    /// wake.
    ///
    /// Returns whether it was in that state - so `controls.reclaim` can tell
    /// an output it has just freed from one it was never asked about.
    ///
    /// The same for an output given up on after its writes kept failing
    /// (ADR-0223): it stays with its firmware until somebody resumes it here,
    /// and if its writes still fail, the loop gives up on it again after the
    /// same patience.
    pub(crate) fn reclaim(&mut self, control: &ControlId) -> bool {
        let held = self.displaced.remove(control);
        self.left_with_another.remove(control);
        if held {
            info!(
                control = control.as_str(),
                "taking the output back after a foreign write - the curves decide again"
            );
        }
        let given_up = self.undriveable.remove(control).is_some();
        if given_up {
            info!(
                control = control.as_str(),
                "taking an output back whose writes had kept failing - the curves decide again"
            );
        }
        held || given_up
    }

    /// The controls the last enumeration offered.
    pub(crate) fn controls(&self) -> &[ControlId] {
        &self.controls
    }

    /// The controls with a saved state, which are the ones that may be
    /// driven right now - by this run or by one before it in this boot.
    pub(crate) fn held(&self) -> Vec<ControlId> {
        self.driver.held()
    }

    /// Every control a hand-back has to reach: what the last enumeration
    /// offered, and whatever is held besides.
    ///
    /// The two differ after an enumeration that failed. A backend that could
    /// not be read after a wake or a rescan takes its controls out of the
    /// inventory - but not off the chip: an output taken over before stays in
    /// manual mode, and its saved state stays in the file. Handing back only
    /// what the inventory named left exactly those behind, and the clean stop
    /// then said "everything handed back" over them.
    ///
    /// Nothing at all once every control was run at full on request in a run
    /// whose state file could not be read (ADR-0223): what the backends saved
    /// before that write may be the duty a dead run left, and putting it back
    /// would take a fan from full to wherever that run left it. They stay at
    /// full until the machine restarts.
    fn to_hand_back(&self) -> Vec<ControlId> {
        if self.all_full {
            return Vec::new();
        }
        let mut controls = self.controls.clone();
        for held in self.driver.held() {
            if !controls.contains(&held) {
                controls.push(held);
            }
        }
        controls
    }

    /// What a hand-back asked for while the machine is awake has to reach:
    /// [`Machine::to_hand_back`], less what the suspend handed back already
    /// and the wake has not looked at yet ([`Machine::paused_for_sleep`]).
    ///
    /// For a release and a rescan, which may arrive between the wake and the
    /// look. The clean stop, a stall and a panic still reach every control:
    /// they end or break off the claim, and a fan left in manual mode is the
    /// worse of the two mistakes there.
    fn to_hand_back_awake(&self) -> Vec<ControlId> {
        let mut controls = self.to_hand_back();
        controls.retain(|control| !self.paused_for_sleep.contains(control));
        controls
    }

    /// Of what a pause refused, the controls still taken over: those that
    /// still have a saved state. A control nothing was ever written to has
    /// nothing to hand back, whatever its backend said.
    fn still_held(&self, problems: &[(ControlId, BackendError)]) -> BTreeSet<ControlId> {
        let held = self.driver.held();
        problems
            .iter()
            .map(|(control, _)| control)
            .filter(|control| held.contains(control))
            .cloned()
            .collect()
    }

    /// What the last sleep or rescan left taken over
    /// ([`Machine::still_taken`]), for the control loop to count as driven
    /// in the plan it makes afresh - asked once, under the same lock, when
    /// [`Machine::begin_cycle`] has caught up.
    ///
    /// After [`Machine::catch_up`] and not before: a plan that no longer
    /// names one of them hands it back, and after a wake that belongs after
    /// the look at the chip (ADR-0067). Out of hibernation the look has
    /// taken what the firmware set for the original, and an output that
    /// still holds the service's own duty keeps the state saved before the
    /// sleep (`Backend::recapture`) - either way the hand-back puts back
    /// what the board should have.
    pub(crate) fn take_still_taken(&mut self) -> BTreeSet<ControlId> {
        std::mem::take(&mut self.still_taken)
    }

    /// Hands everything back and removes the state file. The clean stop.
    ///
    /// Each output waits for a bus another program holds, until
    /// [`STOP_BUDGET`] is spent - all of them together, not each.
    pub(crate) fn finish(&mut self) {
        if self.all_full {
            // Not "everything handed back": nothing was, on purpose (ADR-0223).
            warn!(
                "every fan was run at full on request without a saved state - they stay at full \
                 until the machine restarts"
            );
            return;
        }
        let controls = self.to_hand_back();
        let deadline = Instant::now() + STOP_BUDGET;
        let (failed, leftover) = self.driver.finish(&mut self.backends, &controls, deadline);
        for (control, error) in &failed {
            report!(
                Event::HandBackFailed,
                control = control.as_str(),
                problem = %error,
                "could not hand back"
            );
        }
        if let Some(error) = leftover {
            error!(problem = %error, "the saved hardware state could not be updated");
        }
        // Not "everything handed back" over controls that were not: the line
        // said so whatever had failed.
        if failed.is_empty() {
            info!(controls = controls.len(), "everything handed back");
        } else {
            error!(
                controls = controls.len(),
                failed = failed.len(),
                "not everything could be handed back - the state file keeps what was not"
            );
        }
        self.full_before_the_end(&failed);
    }

    /// Runs every control the clean stop could not hand back at full, past
    /// the write path's gates, before the service ends (ADR-0200).
    ///
    /// ADR-0078's rule on the last path that did not follow it: what HardwareCockpit
    /// cannot get rid of runs at the one value that is safe without anybody
    /// deciding. Loud until the service starts again, or the machine does -
    /// the state file keeps the original for that start.
    ///
    /// Not for a hand-back that was asked for and not yet confirmed
    /// ([`BackendError::Pending`]): a graphics card's writer is giving it
    /// back, and full would only be a second request behind the first.
    ///
    /// The same as the recovery run of `--restore-only` does with what it could
    /// not hand back, so both are [`Driver::full_where_not_handed_back`].
    ///
    /// Nor for an output another program writes to (ADR-0272): ADR-0078 is
    /// for an output nobody drives once HardwareCockpit lets go, and this one has a
    /// driver. Its hand-back was asked for with every other; refused, it is
    /// left with that program.
    fn full_before_the_end(&mut self, failed: &[(ControlId, BackendError)]) {
        let (left, rest): (Vec<_>, Vec<_>) = failed
            .iter()
            .cloned()
            .partition(|(control, _)| self.displaced.contains(control));
        for (control, _) in &left {
            warn!(
                control = control.as_str(),
                "could not hand back at the stop - another program drives it, and it is left with it"
            );
        }
        self.driver
            .full_where_not_handed_back(&mut self.backends, &rest, "at the stop");
    }

    /// The control loop has stopped: hand everything back, keep the record.
    ///
    /// Called by the watchdog, on its thread. Not the same as a clean stop:
    /// the service is still running and will take the controls over again once
    /// the loop has shown, over [`RECOVERY_CYCLES`] passes, that it works.
    pub(crate) fn stalled(&mut self) {
        let (controls, failed) = self.hand_back_keeping_the_claim("after the stall", None);
        report!(
            Event::LoopStalled,
            controls,
            failed,
            grace_cycles = RECOVERY_CYCLES,
            "handed back after the control loop stalled"
        );
    }

    /// A start that adopted outputs from the state file has not reached the
    /// control loop in time (ADR-0256): hand everything back, keep the record.
    ///
    /// Called by the watch over the start, on its thread. From here on the
    /// same as after a stall: what the hand-back could not reach runs at full
    /// and is tried again (ADR-0078), and the loop, once it runs, takes the
    /// controls over again after [`RECOVERY_CYCLES`] passes. Before the first
    /// enumeration what is handed back is what the file named - the adopted
    /// outputs and those no backend would take ([`Machine::to_hand_back`]).
    pub(crate) fn start_stalled(&mut self) {
        let (controls, failed) = self.hand_back_keeping_the_claim("after the stalled start", None);
        report!(
            Event::StartStalled,
            controls,
            failed,
            grace_cycles = RECOVERY_CYCLES,
            "handed back what a run before this one left driven - the start did not reach the control loop in time"
        );
    }

    /// Something panicked: hand everything back, keep the record.
    ///
    /// Called from the panic hook, on the thread that panicked. The grace is
    /// set for the same reason as after a stall, and for one more: if the
    /// process survives this, the service has just been shown to be wrong
    /// about something, and the fans are safer with their firmware while that
    /// settles.
    ///
    /// Waits up to [`PANIC_BUDGET`] for each hand-back to be confirmed: the
    /// process ends right after this, and a cooler whose writer hands it back a
    /// round later would otherwise be left at its last level.
    pub(crate) fn panicked(&mut self) {
        let until = Instant::now() + PANIC_BUDGET;
        let (controls, failed) = self.hand_back_keeping_the_claim("after the panic", Some(until));
        warn!(
            controls,
            failed,
            grace_cycles = RECOVERY_CYCLES,
            "handed back after a panic"
        );
    }

    /// Hands every control back without giving up the claim on it.
    ///
    /// The shape the pauses share - suspend, stall, panic, and a start that
    /// has not reached the loop in time (ADR-0256). None of them is the end of
    /// the service's claim on the hardware, so none of them removes the
    /// record, and all of them make the loop earn the controls again.
    ///
    /// Returns how many controls were tried and how many refused.
    fn hand_back_keeping_the_claim(
        &mut self,
        occasion: &str,
        until: Option<Instant>,
    ) -> (usize, usize) {
        let controls = self.to_hand_back();
        let paused = self.pause_apart(&controls, until);
        for (control, error) in paused.unreturned.iter().chain(&paused.unkept) {
            report!(
                Event::HandBackFailed,
                control = control.as_str(),
                occasion,
                problem = %error,
                "could not hand back"
            );
        }
        self.recovering = RECOVERY_CYCLES;
        self.keep_trying(&paused.unreturned);
        (
            controls.len(),
            paused.unreturned.len() + paused.unkept.len(),
        )
    }

    /// [`Driver::pause_apart`] - and an output another program was left with
    /// whose hand-back goes through now is with its firmware from here on
    /// (ADR-0272; [`Machine::left_with_another`]).
    fn pause_apart(&mut self, controls: &[ControlId], until: Option<Instant>) -> Paused {
        let paused = self.driver.pause_apart(&mut self.backends, controls, until);
        self.back_from_another(controls, &paused.unreturned);
        paused
    }

    /// [`Machine::pause_apart`], with the two kinds of refusal together for
    /// the caller - a sleep's and a rescan's, which hand back keeping the
    /// claim -, and apart for the outputs another program was left with. One whose hand-back went through and whose
    /// state the backend would not take again afterwards is with its
    /// firmware, and the frame says so; it used to stay in the set with the
    /// refused, and the frame went on saying `foreign_unreturned` over an
    /// output its board had (found on 2026-11-20).
    fn pause(
        &mut self,
        controls: &[ControlId],
        until: Option<Instant>,
    ) -> Vec<(ControlId, BackendError)> {
        let Paused {
            mut unreturned,
            unkept,
        } = self.pause_apart(controls, until);
        unreturned.extend(unkept);
        unreturned
    }

    /// Of the outputs another program wrote to, those `controls` names and
    /// `refused` does not are with their firmware now; those `refused` names
    /// that are still taken over are not, and the other program alone
    /// drives them (ADR-0272). `refused` is what could not be handed back -
    /// never a state the backend would not take again afterwards, whose
    /// output is with its firmware all the same.
    ///
    /// Where a pause's hand-back of such an output is refused, nothing
    /// insists on it: neither full speed nor another attempt, as after the
    /// foreign write itself ([`Machine::keep_trying`], [`Machine::try_again`];
    /// found on 2026-11-20).
    fn back_from_another(&mut self, controls: &[ControlId], refused: &[(ControlId, BackendError)]) {
        self.left_with_another.retain(|control| {
            !controls.contains(control) || refused.iter().any(|(still, _)| still == control)
        });
        let held = self.driver.held();
        for (control, _) in refused {
            if self.displaced.contains(control) && held.contains(control) {
                self.left_with_another.insert(control.clone());
            }
        }
    }

    /// Takes on what a hand-back could not reach: run at full at once, and
    /// tried again by [`Machine::try_again`] until the board has it
    /// (ADR-0078). A control nothing is saved for was never taken over and
    /// has nothing to hand back, whatever its backend said.
    ///
    /// Not an output another program writes to: ADR-0078 does not apply to
    /// it (ADR-0272), whichever hand-back was refused - a release's, a
    /// stall's, a panic's or a stalled start's. It is left with that program
    /// ([`Machine::back_from_another`] has put it in
    /// [`Machine::left_with_another`]), and written to no more (found on
    /// 2026-11-20).
    fn keep_trying(&mut self, unreturned: &[(ControlId, BackendError)]) {
        let held = self.driver.held();
        for (control, _) in unreturned {
            if !held.contains(control) {
                continue;
            }
            if self.displaced.contains(control) {
                warn!(
                    control = control.as_str(),
                    "could not hand back - another program drives it, and it is left with it"
                );
                continue;
            }
            if !self.unreturned.insert(control.clone()) {
                continue;
            }
            match self.driver.write(&mut self.backends, control, Duty::FULL) {
                Ok(()) => warn!(
                    control = control.as_str(),
                    "could not hand back - running at full until the board has it"
                ),
                Err(error) => error!(
                    control = control.as_str(),
                    problem = %error,
                    "could not hand back, nor run it at full - trying both again"
                ),
            }
        }
    }

    /// Tries the hand-back of every control a release or a stall could not
    /// reach again, keeping the claim as the pause did, and runs those still
    /// refused at full (ADR-0078).
    ///
    /// Called by the control loop on every pass while it writes nothing
    /// itself ([`Machine::begin_cycle`]), and by the watchdog on every look
    /// while the loop stands. Returns how many are still not with their
    /// board.
    ///
    /// Past the write path's gates on purpose: a release or a recovery that
    /// refuses writes is exactly where these controls are, and full is the
    /// one value that is safe without anyone deciding.
    pub(crate) fn try_again(&mut self) -> usize {
        let controls: Vec<ControlId> = self.unreturned.iter().cloned().collect();
        for control in controls {
            let paused = self.pause_apart(std::slice::from_ref(&control), None);
            if paused.unreturned.is_empty() {
                self.unreturned.remove(&control);
                info!(control = control.as_str(), "handed back after all");
                continue;
            }
            // Another program wrote to it meanwhile: left with that program
            // (ADR-0272), and neither written to nor asked again from here.
            if self.displaced.contains(&control) {
                self.unreturned.remove(&control);
                continue;
            }
            if let Err(error) = self.driver.write(&mut self.backends, &control, Duty::FULL) {
                // Said once, when it was taken on; every pass would bury the
                // file.
                debug!(control = control.as_str(), problem = %error, "still not at full");
            }
        }
        self.unreturned.len()
    }

    /// The controls a release or a stall could not hand back yet.
    pub(crate) fn unreturned(&self) -> Vec<ControlId> {
        self.unreturned.iter().cloned().collect()
    }

    /// The machine is about to sleep: hand everything back, keep the record.
    ///
    /// Runs on the power manager's thread, under its clock: each hand-back
    /// waits for its hardware to confirm it until `until` and no longer. A
    /// USB device's writer that has not confirmed by then answers
    /// [`BackendError::Pending`], and the wake treats it as a hand-back that
    /// did not get through (ADR-0236, ADR-0067).
    fn going_to_sleep(&mut self, until: Instant) {
        if self.asleep {
            return;
        }
        self.asleep = true;

        let controls = self.to_hand_back();
        let problems = self.pause(&controls, Some(until));
        for (control, error) in &problems {
            error!(control = control.as_str(), problem = %error, "could not hand back before sleeping");
        }
        self.paused_for_sleep = controls
            .iter()
            .filter(|control| !problems.iter().any(|(refused, _)| refused == *control))
            .cloned()
            .collect();
        self.still_taken = self.still_held(&problems);
        info!(
            controls = controls.len(),
            failed = problems.len(),
            "handed back for the machine to sleep"
        );
    }

    /// Hands every control to the firmware and drives nothing until
    /// [`Machine::resume`] (`controls.release_all`, ADR-0037).
    ///
    /// The one move that helps in every state: whatever HardwareCockpit is doing
    /// to the fans, it stops doing it, and the board takes over. The claim
    /// on the hardware does not end - the saved original state stays, so a
    /// resume takes over again from where it was.
    ///
    /// Returns how many controls were tried and how many refused.
    pub(crate) fn release_all(&mut self) -> (usize, usize) {
        if self.released {
            return (0, 0);
        }
        self.released = true;
        let controls = self.to_hand_back_awake();
        let paused = self.pause_apart(&controls, None);
        for (control, error) in paused.unreturned.iter().chain(&paused.unkept) {
            error!(
                control = control.as_str(),
                problem = %error,
                "could not hand back on request"
            );
        }
        self.keep_trying(&paused.unreturned);
        (
            controls.len(),
            paused.unreturned.len() + paused.unkept.len(),
        )
    }

    /// Regulates again after a [`Machine::release_all`].
    ///
    /// Nothing is written here: the next pass of the loop takes over what
    /// its plan asks for, the same way it does after a wake - the controls
    /// still running at full for a refused hand-back included.
    pub(crate) fn resume(&mut self) {
        self.released = false;
    }

    /// Whether everything is in the firmware's hands on request.
    pub(crate) fn is_released(&self) -> bool {
        self.released
    }

    /// Whether the machine has been told to sleep and the control loop has
    /// not yet caught up with the wake: marked asleep, or woken with the look
    /// at the chip still owed.
    ///
    /// For the control loop, which asks before [`Machine::begin_cycle`]
    /// catches up and forgets it: a pass that comes after a sleep must not
    /// count the time asleep against what the sampled sources last read
    /// (`Sampling::slept`). Its own timer can wake it before Windows says
    /// the machine has woken, so the wake alone would come too late.
    pub(crate) fn slept(&self) -> bool {
        self.asleep || self.owed == CatchUp::Wake
    }

    /// The machine has woken.
    ///
    /// Deliberately almost nothing: see the module documentation. The work
    /// belongs to [`Machine::catch_up`].
    ///
    /// `unannounced` says the machine slept without this having been told: the
    /// suspend could not get the lock within its budget, so nothing was marked
    /// asleep - but the firmware has had the chip all the same, and the look
    /// after the wake is owed just as much.
    fn woke_up(&mut self, unannounced: bool) {
        if !self.asleep && !unannounced {
            // Both resume events arrive on a normal wake, and the second one
            // has nothing left to announce.
            return;
        }
        if unannounced && !self.asleep {
            // Nothing was handed back for this sleep, so whatever is held is
            // still taken over. One among them that is with its board - a
            // release's, say - is handed back once more if the plan no
            // longer names it, after the look, which has made its saved
            // state what the board holds.
            self.still_taken = self.driver.held().into_iter().collect();
        }
        self.asleep = false;
        // Whatever was owed before, a wake asks for more. Which kind of sleep
        // it was is not something Windows says plainly, so the chip is asked
        // rather than the operating system (ADR-0067).
        self.owed = CatchUp::Wake;
    }

    /// Hands every control back and has the next pass enumerate again
    /// (`sensors.rescan`, ADR-0027).
    ///
    /// The path a wake takes, without the sleep. The controls go back to
    /// their board first, so no backend is enumerated while an output of it
    /// is in manual mode; the saved original state stays as it is, because
    /// the claim on the hardware does not end. The loop takes the controls
    /// over again once it has a plan for what it found.
    ///
    /// Returns how many controls were tried and how many refused. Nothing
    /// happens while the machine is going to sleep: the wake that follows
    /// enumerates anyway.
    pub(crate) fn rescan(&mut self) -> (usize, usize) {
        if self.asleep {
            return (0, 0);
        }
        let controls = self.to_hand_back_awake();
        let problems = self.pause(&controls, None);
        for (control, error) in &problems {
            error!(
                control = control.as_str(),
                problem = %error,
                "could not hand back before enumerating again"
            );
        }
        // Everything held was tried but what the suspend handed back, which
        // is with its board: what this left is all that is still taken over.
        self.still_taken = self.still_held(&problems);
        // Never downgrades a wake that has not been caught up with: that one
        // still has a chip to ask about.
        if self.owed == CatchUp::Nothing {
            self.owed = CatchUp::Rescan;
        }
        (controls.len(), problems.len())
    }

    /// What the control loop calls at the top of every pass, holding the lock.
    ///
    /// Returns an inventory when the hardware has just been enumerated again
    /// after a wake or a rescan. Also counts off the grace a stall left behind: the loop
    /// proving it runs is the only thing that can end it, which is why this
    /// sits here and not on a timer.
    pub(crate) fn begin_cycle(&mut self) -> Option<Inventory> {
        if self.recovering > 0 {
            self.recovering -= 1;
            if self.recovering == 0 {
                info!("the control loop has settled - taking the controls over again");
            }
        }
        // While the loop writes nothing - released, or still earning the
        // controls back after a stall - nobody but this follows up a
        // hand-back that was refused (ADR-0078). Once it writes again, its
        // plan decides about them as about every other.
        if !self.unreturned.is_empty() {
            if self.released || self.recovering > 0 {
                self.try_again();
            } else {
                self.unreturned.clear();
            }
        }
        self.catch_up()
    }

    /// Does what waking or a rescan needs, on the control loop's thread
    /// (F-045, ADR-0027).
    ///
    /// Returns the new inventory when either has been caught up with, so the
    /// caller can react to hardware that has come or gone. The saved original
    /// state is **not** touched: it is still the one from before the first
    /// write, which is the whole point of keeping it across the suspend.
    pub(crate) fn catch_up(&mut self) -> Option<Inventory> {
        let owed = std::mem::replace(&mut self.owed, CatchUp::Nothing);
        if owed == CatchUp::Nothing {
            return None;
        }

        // Before the enumeration and before anything of this cycle is written:
        // the saved bytes decide what a hand-back puts on the chip, and the
        // window between waking and the first write is exactly the one a crash
        // would fall into (ADR-0067).
        if owed == CatchUp::Wake {
            let (afresh, leftover) = self.driver.recapture(&mut self.backends);
            if !afresh.is_empty() {
                report!(
                    Event::StateRecaptured,
                    controls = afresh.len(),
                    "the firmware set the chip while the machine slept - the original state was saved afresh"
                );
            }
            if let Some(error) = leftover {
                error!(problem = %error, "the saved hardware state could not be updated after the wake");
            }
            // Looked at: what the chip holds now is the original, and a
            // hand-back from here on puts that back.
            self.paused_for_sleep.clear();
        }

        let (inventory, problems) = self.enumerate();
        for (prefix, error) in &problems {
            warn!(backend = prefix, problem = %error, "backend could not be enumerated again");
        }
        info!(
            sensors = inventory.sensors.len(),
            controls = inventory.controls.len(),
            "hardware enumerated again"
        );
        Some(inventory)
    }
}

/// A handle to the machine that several threads hold.
#[derive(Clone)]
pub(crate) struct Shared {
    machine: Arc<Mutex<Machine>>,
    /// Set when a suspend could not get the lock within its budget, read and
    /// cleared by the resume that follows.
    ///
    /// Outside the lock because that is the case it is for: the suspend did
    /// not get the machine, so it cannot write into it. Without this the
    /// machine was never marked asleep, the resume found nothing to do, and
    /// the look at a chip the firmware may have reset never happened.
    slept_unannounced: Arc<AtomicBool>,
    /// Until when the control loop's silence is a hand-back under way and not a
    /// stall: the one after a panic and the one before a suspend.
    ///
    /// Outside the lock for the same reason as the flag above: the watchdog
    /// asks while the hand-back holds the machine, and must not be told by
    /// the lock being held that the loop is stuck in the hardware.
    excused: Arc<Mutex<Option<Instant>>>,
}

/// A hand-back under way that the watchdog leaves alone, until its deadline;
/// over when dropped.
#[must_use = "the excuse ends when it is dropped"]
pub(crate) struct Excuse(Arc<Mutex<Option<Instant>>>);

impl Drop for Excuse {
    fn drop(&mut self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

impl Shared {
    /// Wraps a machine so the power manager can reach it too.
    pub(crate) fn new(machine: Machine) -> Self {
        Self {
            machine: Arc::new(Mutex::new(machine)),
            slept_unannounced: Arc::new(AtomicBool::new(false)),
            excused: Arc::new(Mutex::new(None)),
        }
    }

    /// Excuses the control loop's silence from the watchdog while a hand-back
    /// with this `budget` is under way, and no longer than the budget and
    /// [`EXCUSE_MARGIN`].
    ///
    /// Without it the watchdog took a loop that had gone quiet for a panic's
    /// or a suspend's hand-back, which holds the machine, for a loop stuck in
    /// a hardware call, and ended the process in the middle of the hand-back.
    pub(crate) fn excuse_for(&self, budget: Duration) -> Excuse {
        self.excuse_until(Instant::now() + budget + EXCUSE_MARGIN)
    }

    /// [`Shared::excuse_for`], to a deadline.
    pub(crate) fn excuse_until(&self, until: Instant) -> Excuse {
        *self.excused.lock().unwrap_or_else(PoisonError::into_inner) = Some(until);
        Excuse(Arc::clone(&self.excused))
    }

    /// Whether a hand-back under way excuses the loop's silence right now.
    pub(crate) fn excused(&self) -> bool {
        self.excused
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some_and(|until| Instant::now() < until)
    }

    /// Hands every control back after a panic ([`Machine::panicked`]), the
    /// watchdog excused for it.
    pub(crate) fn panicked(&self) {
        let _excuse = self.excuse_for(PANIC_BUDGET);
        self.lock().panicked();
    }

    /// Takes the lock, waiting as long as it takes.
    ///
    /// A poisoned lock is taken anyway. It means a thread panicked while
    /// holding it, and the reaction to that is `restore()`, not refusing to
    /// touch the hardware - a service that declined to act after a panic would
    /// leave every fan in manual mode (`security-model.md`, 2.2).
    pub(crate) fn lock(&self) -> MutexGuard<'_, Machine> {
        self.machine.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the machine went to sleep with the hardware busy, and the resume
    /// that clears it has not come yet.
    ///
    /// The one sleep [`Machine::slept`] cannot know of: the suspend did not
    /// get the machine to mark it.
    pub(crate) fn slept_unannounced(&self) -> bool {
        self.slept_unannounced.load(Ordering::Acquire)
    }

    /// Takes the lock, or gives up at once.
    ///
    /// For the panic hook, which must not wait for anything
    /// (`security-model.md`, 2.2). Note that this also fails when the
    /// calling thread already holds the lock, which is the usual case when the
    /// control loop is what panicked.
    pub(crate) fn try_lock_now(&self) -> Option<MutexGuard<'_, Machine>> {
        self.try_lock_for(Duration::ZERO)
    }

    /// Takes the lock, giving up after `budget`.
    ///
    /// For anyone who has to decide something when the hardware is not
    /// reachable, rather than wait for it.
    pub(crate) fn try_lock_for(&self, budget: Duration) -> Option<MutexGuard<'_, Machine>> {
        self.lock_before(Instant::now() + budget)
    }

    /// Takes the lock, giving up at `deadline`.
    fn lock_before(&self, deadline: Instant) -> Option<MutexGuard<'_, Machine>> {
        loop {
            match self.machine.try_lock() {
                Ok(guard) => return Some(guard),
                Err(TryLockError::Poisoned(poisoned)) => return Some(poisoned.into_inner()),
                Err(TryLockError::WouldBlock) => {
                    if Instant::now() >= deadline {
                        return None;
                    }
                    std::thread::sleep(LOCK_RETRY);
                }
            }
        }
    }
}

impl PowerHandler for Shared {
    fn on_power_event(&self, event: PowerEvent) {
        handed_back_if_it_panics(self, || self.power_event(event));
    }
}

/// Runs `work`, and should it panic, hands every control back before returning
/// (ADR-0089).
///
/// For the one callback that touches the hardware itself: on the way to sleep,
/// the controls go back here because the control loop may not get another pass
/// before the machine stops. A panic in that work used to end the process at
/// the callback's edge, with the controls still taken over through the whole
/// sleep - the hook cannot hand back while this thread holds the lock. Caught,
/// the guard has fallen and the lock is free (if poisoned), so `on_panic` can
/// do now what the hook could not. The service is still given up on: the loop
/// ends the process at its next pass, as after any other panic (ADR-0052).
fn handed_back_if_it_panics(machine: &Shared, work: impl FnOnce()) {
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).is_err() {
        let _ = crate::panic::on_panic(machine);
        crate::panic::give_up();
    }
}

impl Shared {
    /// What [`PowerHandler::on_power_event`] does, outside the guard.
    fn power_event(&self, event: PowerEvent) {
        match event {
            PowerEvent::Suspending => {
                GOING_TO_SLEEP.store(true, Ordering::Release);
                // The loop is quiet while this holds the machine, and the
                // watchdog must not take that for a stall.
                let _excuse = self.excuse_for(SUSPEND_BUDGET);
                // One budget for the lock and the hand-back together: what
                // the lock left of it is what the hand-back may wait for a
                // device to confirm (ADR-0236).
                let until = Instant::now() + SUSPEND_BUDGET;
                let Some(mut machine) = self.lock_before(until) else {
                    // The machine sleeps with controls still taken over. Bad,
                    // and worth saying so plainly - but not lost: the state
                    // file still names them, so even a crash during sleep can
                    // be undone after the next start.
                    error!(
                        waited_ms = SUSPEND_BUDGET.as_millis(),
                        "the hardware was busy - going to sleep without handing the controls back"
                    );
                    // Release, so the resume that takes it with Acquire sees
                    // it - they arrive on the power manager's threads, not
                    // necessarily the same one.
                    self.slept_unannounced.store(true, Ordering::Release);
                    return;
                };
                machine.going_to_sleep(until);
            }
            PowerEvent::Resumed => {
                // No deadline worth having: this sets two flags. If the lock
                // is held right now it is held by the control loop, which is
                // about to release it.
                let unannounced = self.slept_unannounced.swap(false, Ordering::AcqRel);
                GOING_TO_SLEEP.store(false, Ordering::Release);
                self.lock().woke_up(unannounced);
                info!("the machine has woken - the control loop will take it from here");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::restore::{Loaded, Store};
    use crate::testing::{Scratch, SharedMock};
    use hwcockpit_engine::backend::Backend as _;
    use hwcockpit_engine::backend::mock::MockBackend;
    use hwcockpit_engine::model::SensorValue;

    /// A machine with the simulator in it, and its state file.
    ///
    /// The simulator comes back as well, so a test can act like a firmware
    /// while the service holds the backend.
    fn simulated(scratch: &Scratch) -> (Shared, SharedMock) {
        let mock = SharedMock::new();
        let mut backends = Backends::new();
        backends
            .add(Box::new(mock.clone()))
            .expect("the simulator is the only backend here");
        let store = Store::at(scratch.store_path(), 1_700_000_000);
        let (driver, _) = Driver::start(store, &mut backends);

        let mut machine = Machine::new(backends, driver);
        machine.enumerate();
        (Shared::new(machine), mock)
    }

    /// What the simulated fan is doing.
    fn rpm(shared: &Shared) -> f64 {
        let mut readings = Readings::new();
        shared.lock().read(&mut readings);
        readings
            .get(&MockBackend::tachometer_id())
            .and_then(SensorValue::as_valid)
            .unwrap_or(0.0)
    }

    /// A chip whose bus was busy at the start is asked again - after the pause
    /// and not before, and then not again. It used to be missing until the
    /// service started again.
    #[test]
    fn a_backend_that_did_not_answer_is_asked_again_later() {
        let scratch = Scratch::new();
        let mock = SharedMock::new();
        mock.with(|mock| mock.refuse_enumerations = 1);
        let mut backends = Backends::new();
        backends
            .add(Box::new(mock.clone()))
            .expect("the simulator is the only backend here");
        let store = Store::at(scratch.store_path(), 1_700_000_000);
        let (driver, _) = Driver::start(store, &mut backends);
        let mut machine = Machine::new(backends, driver);

        let (first, problems) = machine.enumerate();
        assert_eq!(problems.len(), 1);
        assert_eq!(
            first.controls,
            [] as [hwcockpit_engine::ControlDescriptor; 0]
        );

        let now = Instant::now();
        assert_eq!(machine.enumerate_late(now), None, "not before the pause");
        let later = now + ASK_AGAIN + Duration::from_secs(1);
        let answered = machine.enumerate_late(later).expect("asked again");
        assert_eq!(answered.controls.len(), 1);
        assert_eq!(machine.inventory().controls.len(), 1);
        assert!(
            machine
                .write(&MockBackend::control_id(), Duty::new(50.0))
                .is_ok(),
            "and its fan can be driven"
        );
        assert_eq!(
            machine.enumerate_late(later + ASK_AGAIN * 2),
            None,
            "everything answered: nobody is asked"
        );
    }

    #[test]
    fn going_to_sleep_hands_every_control_back() {
        let scratch = Scratch::new();
        let (shared, _mock) = simulated(&scratch);
        let control = MockBackend::control_id();

        shared
            .lock()
            .write(&control, Duty::new(50.0))
            .expect("write");
        assert!((rpm(&shared) - 1050.0).abs() < 1.0, "{}", rpm(&shared));

        shared.on_power_event(PowerEvent::Suspending);

        // The board drives its fan again, at its own duty.
        assert!((rpm(&shared) - 1800.0).abs() < 1.0, "{}", rpm(&shared));
    }

    /// ADR-0236: the hand-back before sleep waits for its hardware until what
    /// the lock left of the suspend's budget, and no longer - here a bus
    /// another program holds for a fifth of a second, which the hand-back
    /// waits out instead of giving up at the first refusal. A USB device's
    /// writer is waited for the same way (`restore_many` in
    /// `crates/hwcockpitd/src/usb/outputs.rs`).
    #[test]
    fn the_hand_back_before_sleep_waits_within_the_suspend_s_budget() {
        let scratch = Scratch::new();
        let (shared, mock) = simulated(&scratch);
        let control = MockBackend::control_id();
        shared
            .lock()
            .write(&control, Duty::new(50.0))
            .expect("write");
        mock.with(|mock| mock.busy = true);
        let freeing = {
            let mock = mock.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(200));
                mock.with(|mock| mock.busy = false);
            })
        };

        let started = Instant::now();
        shared.on_power_event(PowerEvent::Suspending);
        let took = started.elapsed();
        freeing.join().expect("the bus is let go");

        assert!(
            took >= Duration::from_millis(150) && took < SUSPEND_BUDGET,
            "{took:?}"
        );
        assert!((rpm(&shared) - 1800.0).abs() < 1.0, "{}", rpm(&shared));
    }

    /// A fault on the way to sleep, with the hardware lock held - which is
    /// where `going_to_sleep` holds it (ADR-0089). The board has the fan back
    /// before the call returns, and the service is still given up on. Alone,
    /// because the flag that says so is process-wide.
    #[test]
    fn a_panic_on_the_way_to_sleep_still_hands_back() {
        let _alone = crate::panic::alone();
        let scratch = Scratch::new();
        let (shared, _mock) = simulated(&scratch);
        shared
            .lock()
            .write(&MockBackend::control_id(), Duty::new(50.0))
            .expect("write");
        assert!((rpm(&shared) - 1050.0).abs() < 1.0, "{}", rpm(&shared));

        handed_back_if_it_panics(&shared, || {
            let _held = shared.lock();
            panic!("a fault on the way to sleep, on purpose");
        });
        let given_up = crate::panic::faulted();
        crate::panic::no_panic_is_remembered();

        assert!((rpm(&shared) - 1800.0).abs() < 1.0, "{}", rpm(&shared));
        assert!(given_up, "the loop ends the process at its next pass");
    }

    /// An output taken over, then lost from the inventory by an enumeration
    /// that failed - after a wake, say, with the bus held. It is still in
    /// manual mode and still in the file, and every way of handing back reaches
    /// it: the stop, the sleep, a stall, a release, a rescan.
    #[test]
    fn a_held_output_the_inventory_lost_is_still_handed_back() {
        type HandBack = fn(&Shared);
        let ways: [(&str, HandBack); 5] = [
            ("the clean stop", |shared| shared.lock().finish()),
            ("going to sleep", |shared| {
                shared.on_power_event(PowerEvent::Suspending);
            }),
            ("a stall", |shared| shared.lock().stalled()),
            ("a release", |shared| {
                let _ = shared.lock().release_all();
            }),
            ("a rescan", |shared| {
                let _ = shared.lock().rescan();
            }),
        ];
        for (way, hand_back) in ways {
            let scratch = Scratch::new();
            let (shared, _mock) = simulated(&scratch);
            shared
                .lock()
                .write(&MockBackend::control_id(), Duty::new(50.0))
                .expect("write");
            // What a failed enumeration leaves: nothing offered, one held.
            shared.lock().controls.clear();
            assert!(
                (rpm(&shared) - 1050.0).abs() < 1.0,
                "{way}: {}",
                rpm(&shared)
            );

            hand_back(&shared);

            assert!(
                (rpm(&shared) - 1800.0).abs() < 1.0,
                "{way} left the fan at {} rpm",
                rpm(&shared)
            );
        }
    }

    #[test]
    fn the_record_survives_the_suspend() {
        // A clean stop removes the file because the claim on the hardware is
        // over. A suspend is a pause in that claim, not its end.
        let scratch = Scratch::new();
        let (shared, _mock) = simulated(&scratch);

        shared
            .lock()
            .write(&MockBackend::control_id(), Duty::new(50.0))
            .expect("write");
        shared.on_power_event(PowerEvent::Suspending);

        let store = Store::at(scratch.store_path(), 1_700_000_000);
        assert!(
            matches!(store.load().expect("load"), Loaded::Saved(states) if states.len() == 1),
            "the file should still name the control"
        );
    }

    #[test]
    fn a_firmware_that_set_the_chip_while_it_slept_becomes_the_original() {
        // ADR-0067. Out of hibernation the firmware has been through POST and
        // set the hardware monitor afresh, so the bytes saved before the sleep
        // describe a state the chip no longer has. Handing those back at the
        // stop would not be a restore but the setting of a state nobody chose.
        //
        // This test used to assert the opposite, under the name
        // `the_saved_state_is_not_read_again_after_waking`, and the reason it
        // gave was a hand-back before the sleep that did not get through. That
        // reason still holds and is still guarded - by the middle answer of
        // `takeover::look_again`, whose test is
        // `a_wake_asks_the_chip_what_it_holds_now`. What was wrong was
        // treating both cases as one.
        let scratch = Scratch::new();
        let (shared, mock) = simulated(&scratch);
        let control = MockBackend::control_id();

        shared
            .lock()
            .write(&control, Duty::new(50.0))
            .expect("write");
        shared.on_power_event(PowerEvent::Suspending);

        // What a firmware does while nobody is looking.
        mock.with(|mock| mock.set_board_duty(40));

        shared.on_power_event(PowerEvent::Resumed);
        shared.lock().catch_up().expect("a resume to catch up with");
        shared
            .lock()
            .write(&control, Duty::new(60.0))
            .expect("write after waking");

        shared.lock().finish();

        // 40 %, which is what the firmware wanted when this service last had a
        // chance to look - not the 100 % of a machine state that ended with
        // the POST.
        assert!((rpm(&shared) - 900.0).abs() < 1.0, "{}", rpm(&shared));
    }

    /// Found on 2026-10-19: the control loop's first pass after a wake can
    /// run before Windows says the machine has woken, and on the test
    /// machine it handed both fans back in that pass - to a chip the
    /// firmware may have set afresh, with the bytes saved before the sleep,
    /// and before the look that would have taken the firmware's for the
    /// original (ADR-0067). Nothing reaches the chip in that window now, by
    /// any of the ways a hand-back is asked for while awake.
    #[test]
    fn nothing_is_handed_back_again_between_the_suspend_and_the_look() {
        type HandBack = fn(&Shared) -> bool;
        let ways: [(&str, HandBack); 3] = [
            ("a hand-back from the loop", |shared| {
                let refused = shared.lock().restore(&MockBackend::control_id());
                matches!(refused, Err(DriveError::Suspending | DriveError::Waking))
            }),
            ("a release", |shared| {
                let _ = shared.lock().release_all();
                shared.lock().resume();
                true
            }),
            ("a rescan", |shared| {
                let _ = shared.lock().rescan();
                true
            }),
        ];
        for (way, hand_back) in ways {
            let scratch = Scratch::new();
            let (shared, mock) = simulated(&scratch);
            let control = MockBackend::control_id();
            shared
                .lock()
                .write(&control, Duty::new(50.0))
                .expect("write");
            shared.on_power_event(PowerEvent::Suspending);
            let handed_back = mock.with(|mock| mock.restore_calls);

            // What a firmware does while nobody is looking: the board drives
            // its fan at a duty of its own.
            mock.with(|mock| mock.board_drives(40));

            // Marked asleep, and the loop's timer has already run it again.
            assert!(hand_back(&shared), "{way}: refused while asleep");
            // Woken, and the chip not looked at yet.
            shared.on_power_event(PowerEvent::Resumed);
            assert!(hand_back(&shared), "{way}: refused before the look");

            assert_eq!(
                mock.with(|mock| mock.restore_calls),
                handed_back,
                "{way}: the suspend's hand-back was the only one"
            );
            assert!(
                (rpm(&shared) - 900.0).abs() < 1.0,
                "{way}: the board's 40 % should stand, the fan is at {} rpm",
                rpm(&shared)
            );
            let store = Store::at(scratch.store_path(), 1_700_000_000);
            assert!(
                matches!(store.load().expect("load"), Loaded::Saved(states) if states.len() == 1),
                "{way}: the claim stands until the look"
            );

            // The look takes what the firmware set for the original, and from
            // here on a hand-back goes through and puts that back.
            shared.lock().catch_up().expect("a resume to catch up with");
            shared
                .lock()
                .restore(&control)
                .expect("handed back after the look");
            assert!(
                (rpm(&shared) - 900.0).abs() < 1.0,
                "{way}: {} rpm",
                rpm(&shared)
            );
        }
    }

    /// A control the suspend could not hand back is still driven, and is
    /// handed back when asked - only what the suspend did hand back waits.
    #[test]
    fn a_control_the_suspend_could_not_hand_back_is_handed_back_when_asked() {
        let scratch = Scratch::new();
        let (shared, mock) = simulated(&scratch);
        let control = MockBackend::control_id();
        shared
            .lock()
            .write(&control, Duty::new(50.0))
            .expect("write");
        mock.with(|mock| mock.refuse_restores = 1);
        shared.on_power_event(PowerEvent::Suspending);
        assert!((rpm(&shared) - 1050.0).abs() < 1.0, "{}", rpm(&shared));

        shared
            .lock()
            .restore(&control)
            .expect("still driven, so handed back");
        assert!((rpm(&shared) - 1800.0).abs() < 1.0, "{}", rpm(&shared));
    }

    /// What a sleep or a rescan left taken over is named to the control loop
    /// once it has caught up, and once: the controls the hand-back could not
    /// reach, every one held after a sleep nobody announced, none after a
    /// hand-back that went through (found on 2026-10-19).
    #[test]
    fn what_a_hand_back_could_not_reach_is_named_once_caught_up() {
        type Pause = fn(&Shared);
        let suspend: Pause = |shared| {
            shared.on_power_event(PowerEvent::Suspending);
            shared.on_power_event(PowerEvent::Resumed);
        };
        let unannounced: Pause = |shared| shared.lock().woke_up(true);
        let rescan: Pause = |shared| {
            let _ = shared.lock().rescan();
        };
        let ways: [(&str, usize, Pause, bool); 5] = [
            ("a suspend that went through", 0, suspend, false),
            ("a suspend that was refused", 1, suspend, true),
            ("a sleep nobody announced", 0, unannounced, true),
            ("a rescan that went through", 0, rescan, false),
            ("a rescan that was refused", 1, rescan, true),
        ];
        for (way, refused, pause, still_taken) in ways {
            let scratch = Scratch::new();
            let (shared, mock) = simulated(&scratch);
            let control = MockBackend::control_id();
            shared
                .lock()
                .write(&control, Duty::new(50.0))
                .expect("write");
            mock.with(|mock| mock.refuse_restores = refused);
            pause(&shared);

            shared
                .lock()
                .begin_cycle()
                .unwrap_or_else(|| panic!("{way}: caught up with"));
            let named = shared.lock().take_still_taken();
            assert_eq!(named.contains(&control), still_taken, "{way}: {named:?}");
            assert!(
                shared.lock().take_still_taken().is_empty(),
                "{way}: named once"
            );
        }
    }

    #[test]
    fn a_rescan_does_not_ask_the_chip_again() {
        // Why a wake and a rescan are two occasions and not one flag. A rescan
        // hands the controls back and enumerates again within the same second;
        // no POST in between, so the saved state still describes the chip and
        // there is nothing to ask about.
        //
        // What the distinction buys is narrow and worth stating: on an
        // ordinary rescan, asking would find exactly what this service just
        // put back and change nothing. It matters when something *has* moved
        // in that window - a hand-back that only partly got through, or a
        // write from another process - because then a wake-style look would
        // record that as the original state. Which is what this test arranges.
        let scratch = Scratch::new();
        let (shared, mock) = simulated(&scratch);
        let control = MockBackend::control_id();

        shared
            .lock()
            .write(&control, Duty::new(50.0))
            .expect("write");
        let saved_before = mock.with(|mock| mock.saved_states());

        shared.lock().rescan();
        // Between the hand-back and the enumeration, the register holds
        // something neither saved nor written by the service.
        mock.with(|mock| mock.meddled_with(&control, 73.0));
        shared.lock().catch_up().expect("a rescan to catch up with");

        assert_eq!(
            mock.with(|mock| mock.saved_states()),
            saved_before,
            "a rescan must not capture what it finds as the original state"
        );
    }

    #[test]
    fn nothing_is_written_while_the_machine_is_going_to_sleep() {
        // The notification arrives before the machine stops, so the control
        // loop can still tick in between. Taking the control back over then
        // would undo the hand-back.
        let scratch = Scratch::new();
        let (shared, _mock) = simulated(&scratch);
        let control = MockBackend::control_id();

        shared
            .lock()
            .write(&control, Duty::new(50.0))
            .expect("write");
        shared.on_power_event(PowerEvent::Suspending);

        let refused = shared
            .lock()
            .write(&control, Duty::new(50.0))
            .expect_err("a sleeping machine is not driven");
        assert!(matches!(refused, DriveError::Suspending), "{refused}");
        assert!(
            (rpm(&shared) - 1800.0).abs() < 1.0,
            "and the fan stayed back"
        );

        shared.on_power_event(PowerEvent::Resumed);
        // Not yet: the chip has not been looked at. The resume can arrive
        // between the loop's read and its writes.
        let refused = shared
            .lock()
            .write(&control, Duty::new(50.0))
            .expect_err("a chip not looked at since the wake is not driven");
        assert!(matches!(refused, DriveError::Waking), "{refused}");

        // The loop's next pass looks, and then it may be driven again.
        let _ = shared.lock().begin_cycle();
        shared
            .lock()
            .write(&control, Duty::new(50.0))
            .expect("and after the look it may be driven again");
    }

    /// The suspend could not get the lock within its budget, so nothing was
    /// marked asleep. The machine slept all the same, and the resume owes the
    /// look at the chip just as after an announced sleep.
    #[test]
    fn a_resume_after_a_suspend_that_found_the_lock_held_still_catches_up() {
        let scratch = Scratch::new();
        let (shared, _mock) = simulated(&scratch);
        let control = MockBackend::control_id();
        shared
            .lock()
            .write(&control, Duty::new(50.0))
            .expect("write");

        let held = shared.lock();
        let suspending = {
            let shared = shared.clone();
            std::thread::spawn(move || shared.on_power_event(PowerEvent::Suspending))
        };
        suspending
            .join()
            .expect("the suspend gave up after its budget");
        drop(held);

        shared.on_power_event(PowerEvent::Resumed);
        assert_eq!(shared.lock().owed, CatchUp::Wake, "the look is owed");
        assert!(matches!(
            shared.lock().write(&control, Duty::new(50.0)),
            Err(DriveError::Waking)
        ));
    }

    #[test]
    fn waking_leaves_the_work_to_the_control_loop() {
        // The callback only sets a flag. Enumerating hardware on a system
        // callback thread is exactly what must not happen there.
        let scratch = Scratch::new();
        let (shared, _mock) = simulated(&scratch);

        shared.on_power_event(PowerEvent::Suspending);
        shared.on_power_event(PowerEvent::Resumed);

        assert!(
            shared.lock().catch_up().is_some(),
            "the loop picks the work up"
        );
        assert!(
            shared.lock().catch_up().is_none(),
            "and only once per waking"
        );
    }

    #[test]
    fn both_resume_events_together_mean_one_waking() {
        // Windows sends PBT_APMRESUMEAUTOMATIC on every wake and
        // PBT_APMRESUMESUSPEND as well when a person woke the machine.
        let scratch = Scratch::new();
        let (shared, _mock) = simulated(&scratch);

        shared.on_power_event(PowerEvent::Suspending);
        shared.on_power_event(PowerEvent::Resumed);
        shared.on_power_event(PowerEvent::Resumed);

        assert!(shared.lock().catch_up().is_some());
        assert!(shared.lock().catch_up().is_none(), "not twice");
    }

    #[test]
    fn a_rescan_hands_back_first_and_enumerates_on_the_next_pass() {
        // ADR-0027: the wake's path without the sleep. The fan is with its
        // board while the backends are asked again, and the loop finds the new
        // inventory at the top of its next cycle.
        let scratch = Scratch::new();
        let (shared, _mock) = simulated(&scratch);
        let control = MockBackend::control_id();

        shared
            .lock()
            .write(&control, Duty::new(50.0))
            .expect("write");
        assert!((rpm(&shared) - 1050.0).abs() < 1.0, "{}", rpm(&shared));

        assert_eq!(shared.lock().rescan(), (1, 0));
        assert!(
            (rpm(&shared) - 1800.0).abs() < 1.0,
            "handed back before enumerating: {}",
            rpm(&shared)
        );

        let found = shared.lock().begin_cycle().expect("enumerated again");
        assert_eq!(found.controls.len(), 1);
        assert!(shared.lock().begin_cycle().is_none(), "and only once");

        // No grace to sit out: the loop takes the control over at once.
        shared
            .lock()
            .write(&control, Duty::new(50.0))
            .expect("taken over again");
    }

    #[test]
    fn a_rescan_keeps_the_saved_state() {
        // Like a wake: the original is the one from before the first write,
        // not whatever the board shows while the rescan has it.
        let scratch = Scratch::new();
        let (shared, mock) = simulated(&scratch);
        let control = MockBackend::control_id();

        shared
            .lock()
            .write(&control, Duty::new(50.0))
            .expect("write");
        shared.lock().rescan();
        mock.with(|mock| mock.set_board_duty(40));
        shared.lock().begin_cycle().expect("enumerated again");
        shared
            .lock()
            .write(&control, Duty::new(60.0))
            .expect("write after the rescan");

        shared.lock().finish();
        assert!((rpm(&shared) - 1800.0).abs() < 1.0, "{}", rpm(&shared));
    }

    #[test]
    fn a_rescan_while_going_to_sleep_is_left_to_the_wake() {
        let scratch = Scratch::new();
        let (shared, _mock) = simulated(&scratch);

        shared.on_power_event(PowerEvent::Suspending);
        assert_eq!(shared.lock().rescan(), (0, 0));
        assert!(
            shared.lock().catch_up().is_none(),
            "nothing before the wake"
        );

        shared.on_power_event(PowerEvent::Resumed);
        assert!(shared.lock().catch_up().is_some(), "the wake enumerates");
    }

    #[test]
    fn a_resume_without_a_suspend_is_ignored() {
        // Reported on some machines after a failed suspend. Nothing was
        // handed back, so there is nothing to catch up with.
        let scratch = Scratch::new();
        let (shared, _mock) = simulated(&scratch);

        shared.on_power_event(PowerEvent::Resumed);
        assert!(shared.lock().catch_up().is_none());
    }

    #[test]
    fn a_recovered_loop_waits_before_taking_the_controls_back() {
        // A loop that has just missed five cycles has shown nothing yet. If it
        // stutters, handing it the fans back on its first good pass would have
        // it take them and lose them over and over.
        let scratch = Scratch::new();
        let (shared, _mock) = simulated(&scratch);
        let control = MockBackend::control_id();

        shared
            .lock()
            .write(&control, Duty::new(50.0))
            .expect("write");
        shared.lock().stalled();

        for _ in 0..RECOVERY_CYCLES {
            let refused = shared
                .lock()
                .write(&control, Duty::new(50.0))
                .expect_err("still in its grace period");
            assert!(
                matches!(refused, DriveError::Recovering { .. }),
                "{refused}"
            );
            shared.lock().begin_cycle();
        }

        shared
            .lock()
            .write(&control, Duty::new(50.0))
            .expect("the loop has shown it runs");
    }

    #[test]
    fn a_stall_hands_back_but_keeps_the_record() {
        // Same reason as a suspend: the service is still running and means to
        // take the controls over again. The claim is paused, not given up.
        let scratch = Scratch::new();
        let (shared, _mock) = simulated(&scratch);

        shared
            .lock()
            .write(&MockBackend::control_id(), Duty::new(50.0))
            .expect("write");
        shared.lock().stalled();

        assert!((rpm(&shared) - 1800.0).abs() < 1.0, "the fan went back");
        let store = Store::at(scratch.store_path(), 1_700_000_000);
        assert!(
            matches!(store.load().expect("load"), Loaded::Saved(states) if states.len() == 1),
            "and the file still names the control"
        );
    }

    /// ADR-0200: a clean stop that cannot hand a fan back leaves it at full,
    /// not at the duty it was driven at - and the file keeps its original
    /// for the next start.
    #[test]
    fn a_stop_that_cannot_hand_back_leaves_the_fan_at_full() {
        let scratch = Scratch::new();
        let (shared, mock) = simulated(&scratch);
        let control = MockBackend::control_id();
        shared
            .lock()
            .write(&control, Duty::new(20.0))
            .expect("write");
        mock.with(|mock| mock.refuse_restores = usize::MAX);

        shared.lock().finish();

        assert_eq!(
            mock.with(|mock| mock.last_written(&control)),
            Some(Duty::FULL)
        );
        let store = Store::at(scratch.store_path(), 1_700_000_000);
        assert!(
            matches!(store.load().expect("load"), Loaded::Saved(states) if states.len() == 1),
            "the file still names the control"
        );
    }

    /// "Everything to the firmware" while the bus is held. The fan that could
    /// not be handed back runs at full, the loop's passes try it again
    /// (ADR-0078), and the claim stays as a release keeps it. Until 2026-10-24
    /// it was logged and left at its duty.
    #[test]
    fn a_release_that_cannot_hand_back_runs_at_full_and_tries_again() {
        let scratch = Scratch::new();
        let (shared, mock) = simulated(&scratch);
        let control = MockBackend::control_id();

        shared
            .lock()
            .write(&control, Duty::new(20.0))
            .expect("write");
        mock.with(|mock| mock.refuse_restores = 2);

        let (tried, failed) = shared.lock().release_all();
        assert_eq!((tried, failed), (1, 1));
        assert_eq!(
            mock.with(|mock| mock.last_written(&control)),
            Some(Duty::FULL)
        );
        assert_eq!(shared.lock().unreturned(), vec![control.clone()]);

        // A pass of the loop: refused once more, still at full.
        let _ = shared.lock().begin_cycle();
        assert_eq!(shared.lock().unreturned(), vec![control.clone()]);
        // The next one: with its board, and the claim kept.
        let _ = shared.lock().begin_cycle();
        assert_eq!(shared.lock().unreturned(), [] as [ControlId; 0]);
        assert!((rpm(&shared) - 1800.0).abs() < 1.0, "{}", rpm(&shared));
        assert!(shared.lock().is_released());
        let store = Store::at(scratch.store_path(), 1_700_000_000);
        assert!(
            matches!(store.load().expect("load"), Loaded::Saved(states) if states.len() == 1),
            "the file still names the control"
        );
    }

    /// Once the loop writes again, what it plans decides - a refused hand-back
    /// is not followed up behind its back any more.
    #[test]
    fn a_resumed_loop_takes_over_what_the_release_could_not_hand_back() {
        let scratch = Scratch::new();
        let (shared, mock) = simulated(&scratch);
        let control = MockBackend::control_id();

        shared
            .lock()
            .write(&control, Duty::new(20.0))
            .expect("write");
        mock.with(|mock| mock.refuse_restores = 5);
        let _ = shared.lock().release_all();
        shared.lock().resume();

        let calls = mock.with(|mock| mock.restore_calls);
        let refusals = mock.with(|mock| mock.refuse_restores);
        let _ = shared.lock().begin_cycle();
        assert_eq!(shared.lock().unreturned(), [] as [ControlId; 0]);
        assert_eq!(mock.with(|mock| mock.restore_calls), calls);
        assert_eq!(mock.with(|mock| mock.refuse_restores), refusals);
        shared
            .lock()
            .write(&control, Duty::new(40.0))
            .expect("the loop writes again");
    }

    /// After a stall, while it earns the controls back, its passes follow up
    /// what the stall could not hand back.
    #[test]
    fn a_recovering_loop_tries_the_stall_s_refused_hand_back_again() {
        let scratch = Scratch::new();
        let (shared, mock) = simulated(&scratch);
        let control = MockBackend::control_id();

        shared
            .lock()
            .write(&control, Duty::new(20.0))
            .expect("write");
        mock.with(|mock| mock.refuse_restores = 1);
        shared.lock().stalled();
        assert_eq!(
            mock.with(|mock| mock.last_written(&control)),
            Some(Duty::FULL)
        );

        // The pass itself hands it back: the fan reads as the board's either
        // way, so the hand-back is what is counted (found by `cargo mutants`
        // on 2026-10-25, where `recovering > 0` turned round went unnoticed).
        let calls = mock.with(|mock| mock.restore_calls);
        let _ = shared.lock().begin_cycle();
        assert_eq!(shared.lock().unreturned(), [] as [ControlId; 0]);
        assert_eq!(mock.with(|mock| mock.restore_calls), calls + 1);
        assert!((rpm(&shared) - 1800.0).abs() < 1.0, "{}", rpm(&shared));
    }

    /// ADR-0065 in the write path itself: an output another program wrote
    /// between two of the service's writes is handed back, and the write
    /// that found it says so rather than writing over it.
    #[test]
    fn a_write_that_finds_another_program_s_value_hands_it_back() {
        let scratch = Scratch::new();
        let (shared, mock) = simulated(&scratch);
        let control = MockBackend::control_id();
        shared
            .lock()
            .write(&control, Duty::new(40.0))
            .expect("write");

        mock.with(|mock| mock.meddled_with(&control, 73.0));
        let answer = shared.lock().write(&control, Duty::new(40.0));

        assert!(
            matches!(&answer, Err(DriveError::Displaced(named)) if *named == control.to_string()),
            "{answer:?}"
        );
        assert!(
            (rpm(&shared) - 1800.0).abs() < 1.0,
            "with its board: {}",
            rpm(&shared)
        );
    }

    /// ADR-0200's exception: at the stop, a card's cooler whose hand-back is
    /// asked for and not yet confirmed is not driven to full behind it - it
    /// goes back to the card once its driver answers.
    #[test]
    fn a_stop_drives_no_cooler_to_full_that_is_on_its_way_back() {
        use crate::nvidia::NvidiaCoolers;
        use crate::testing::{FakeCard, POLICY_OWN, waited_for};

        let scratch = Scratch::new();
        let card = FakeCard::new();
        let cooler = ControlId::new("gpu/nvidia/0/cooler/0").expect("an id");
        let mut backends = Backends::new();
        backends
            .add(Box::new(
                NvidiaCoolers::of_cards(Arc::new(card.clone()), Duration::from_millis(5))
                    .taking_over(),
            ))
            .expect("the card");
        let store = Store::at(scratch.store_path(), 1_700_000_000);
        let (driver, _) = Driver::start(store, &mut backends);
        let mut machine = Machine::new(backends, driver);
        machine.enumerate();
        assert!(waited_for(|| machine
            .write(&cooler, Duty::new(60.0))
            .is_ok()));
        assert!(waited_for(|| card.state() == (60, 1)));

        card.hold();
        assert!(waited_for(|| card.inside()));
        machine.finish();
        card.release();

        assert!(waited_for(|| card.state() == (30, POLICY_OWN)));
        assert!(
            (0..20).all(|_| {
                std::thread::sleep(Duration::from_millis(5));
                card.state() == (30, POLICY_OWN)
            }),
            "left with the card, not at full: {:?}",
            card.state()
        );
    }

    /// The stop asks every output of the inventory back, also one nothing
    /// was written to. Where that is refused, the output is not taken over
    /// at full on the way out: the service never held it (ADR-0200). Found
    /// by `cargo mutants` on 2026-10-25.
    #[test]
    fn a_stop_takes_over_nothing_it_never_held() {
        let scratch = Scratch::new();
        let (shared, mock) = simulated(&scratch);
        let control = MockBackend::control_id();
        mock.with(|mock| mock.refuse_restores = usize::MAX);

        shared.lock().finish();

        assert_eq!(mock.with(|mock| mock.last_written(&control)), None);
    }

    /// The stop waits for a bus another program holds, up to its budget: a
    /// bus that comes free within it is handed back, not left at full.
    #[test]
    fn a_stop_waits_for_a_held_bus_within_its_budget() {
        let scratch = Scratch::new();
        let (shared, mock) = simulated(&scratch);
        let control = MockBackend::control_id();
        shared
            .lock()
            .write(&control, Duty::new(20.0))
            .expect("write");

        mock.with(|mock| mock.busy = true);
        let freeing = mock.clone();
        let freed = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            freeing.with(|mock| mock.busy = false);
        });
        shared.lock().finish();
        freed.join().expect("the bus comes free");

        assert_eq!(mock.with(|mock| mock.restore_calls), 1, "handed back");
        assert_ne!(
            mock.with(|mock| mock.last_written(&control)),
            Some(Duty::FULL)
        );
        let store = Store::at(scratch.store_path(), 1_700_000_000);
        assert!(
            matches!(store.load().expect("load"), Loaded::Nothing),
            "and out of the file"
        );
    }

    /// The excuse a hand-back takes covers its budget from now on, and ends
    /// with its guard.
    #[test]
    fn an_excuse_lasts_its_budget_and_ends_with_its_guard() {
        let scratch = Scratch::new();
        let (shared, _) = simulated(&scratch);
        assert!(!shared.excused());

        let excuse = shared.excuse_for(EXCUSE_MARGIN * 2);
        assert!(shared.excused(), "excused for the budget");
        drop(excuse);
        assert!(
            !shared.excused(),
            "and no longer once the hand-back is done"
        );
    }

    /// What a proof run compares with after its hand-back (ADR-0173): an output
    /// at the service's duty is not as found, and one handed back is.
    #[test]
    fn an_output_is_as_found_only_once_it_is_handed_back() {
        let scratch = Scratch::new();
        let (shared, _) = simulated(&scratch);
        let control = MockBackend::control_id();
        shared
            .lock()
            .write(&control, Duty::new(20.0))
            .expect("write");
        let saved = shared.lock().saved_state(&control).expect("saved first");

        assert!(!shared.lock().as_found(&control, &saved).expect("asked"));
        shared.lock().restore(&control).expect("handed back");
        assert!(shared.lock().as_found(&control, &saved).expect("asked"));
    }

    #[test]
    fn the_grace_is_counted_in_cycles_of_the_loop_itself() {
        // Not on a timer. The only thing that can end it is the loop proving
        // it runs, and a clock cannot prove that.
        let scratch = Scratch::new();
        let (shared, _mock) = simulated(&scratch);

        shared.lock().stalled();
        std::thread::sleep(Duration::from_millis(20));

        assert!(
            matches!(
                shared
                    .lock()
                    .write(&MockBackend::control_id(), Duty::new(50.0)),
                Err(DriveError::Recovering { .. })
            ),
            "time passing is not a sign of life"
        );
    }

    /// A graphics card whose driver call does not come back, beside the
    /// mainboard (ADR-0060, ADR-0175): a write to its cooler returns at once,
    /// the mainboard's output is written in the same pass, a pass reads without
    /// waiting - and the clean stop says the card was not handed back and keeps
    /// its entry, while the mainboard is back.
    #[test]
    fn a_panic_waits_for_the_card_to_take_its_cooler_back() {
        // The process ends right after `panicked`, and a cooler handed back by
        // its writer a round later was left at its level.
        use crate::nvidia::NvidiaCoolers;
        use crate::testing::{FakeCard, waited_for};

        let scratch = Scratch::new();
        let card = FakeCard::new();
        let cooler = ControlId::new("gpu/nvidia/0/cooler/0").expect("an id");
        let mut backends = Backends::new();
        backends
            .add(Box::new(
                NvidiaCoolers::of_cards(Arc::new(card.clone()), Duration::from_millis(5))
                    .taking_over(),
            ))
            .expect("the card");
        let store = Store::at(scratch.store_path(), 1_700_000_000);
        let (driver, _) = Driver::start(store, &mut backends);
        let mut machine = Machine::new(backends, driver);
        machine.enumerate();
        assert!(waited_for(|| machine
            .write(&cooler, Duty::new(60.0))
            .is_ok()));
        assert!(waited_for(|| card.state() == (60, 1)));

        machine.panicked();
        assert_ne!(card.state().1, 1, "back with the card when it returns");
    }

    #[test]
    fn a_hung_card_holds_up_its_coolers_and_nothing_else() {
        use crate::nvidia::NvidiaCoolers;
        use crate::testing::{FakeCard, POLICY_OWN, waited_for};

        let scratch = Scratch::new();
        let mock = SharedMock::new();
        let card = FakeCard::new();
        let cooler = ControlId::new("gpu/nvidia/0/cooler/0").expect("an id");
        let mut backends = Backends::new();
        backends.add(Box::new(mock.clone())).expect("the simulator");
        backends
            .add(Box::new(
                NvidiaCoolers::of_cards(Arc::new(card.clone()), Duration::from_millis(5))
                    .taking_over(),
            ))
            .expect("the card beside it");
        let store = Store::at(scratch.store_path(), 1_700_000_000);
        let (driver, _) = Driver::start(store, &mut backends);
        let mut machine = Machine::new(backends, driver);
        machine.enumerate();

        machine
            .write(&MockBackend::control_id(), Duty::new(50.0))
            .expect("the mainboard");
        // The first write is refused until the writer has read the card.
        assert!(waited_for(|| machine
            .write(&cooler, Duty::new(60.0))
            .is_ok()));
        assert!(waited_for(|| card.state() == (60, 1)));

        card.hold();
        assert!(waited_for(|| card.inside()));
        let pass = Instant::now();
        let mut readings = Readings::new();
        assert!(machine.read(&mut readings).is_empty());
        machine
            .write(&cooler, Duty::new(70.0))
            .expect("left in the mailbox");
        machine
            .write(&MockBackend::control_id(), Duty::new(40.0))
            .expect("the mainboard, in the same pass");
        let took = pass.elapsed();
        assert!(took < Duration::from_millis(50), "the pass took {took:?}");
        let rpm = readings_of(&mut machine);
        assert!((rpm - 900.0).abs() < 1.0, "the mainboard follows: {rpm}");

        let controls = machine.to_hand_back();
        let (failed, leftover) = machine.driver.finish(
            &mut machine.backends,
            &controls,
            Instant::now() + Duration::from_millis(200),
        );
        assert!(leftover.is_none());
        assert_eq!(failed.len(), 1, "{failed:?}");
        assert_eq!(failed[0].0, cooler);
        assert!(
            matches!(failed[0].1, BackendError::Pending(_)),
            "{failed:?}"
        );
        let rpm = readings_of(&mut machine);
        assert!((rpm - 1800.0).abs() < 1.0, "the mainboard is back: {rpm}");
        let Loaded::Saved(states) = Store::at(scratch.store_path(), 1_700_000_000)
            .load()
            .expect("load")
        else {
            panic!("the card's entry is kept");
        };
        assert_eq!(
            states
                .into_iter()
                .map(|(control, _)| control)
                .collect::<Vec<_>>(),
            vec![cooler]
        );

        // Once the driver answers, the hand-back goes through.
        card.release();
        assert!(waited_for(|| card.state() == (30, POLICY_OWN)));
    }

    /// What the simulated fan is doing, read through the machine.
    fn readings_of(machine: &mut Machine) -> f64 {
        let mut readings = Readings::new();
        machine.read(&mut readings);
        readings
            .get(&MockBackend::tachometer_id())
            .and_then(SensorValue::as_valid)
            .unwrap_or(0.0)
    }

    #[test]
    fn a_busy_machine_does_not_hold_the_power_manager_up() {
        // The lock is taken with a deadline. A control loop that hangs must
        // delay the suspend by that much and no more.
        let scratch = Scratch::new();
        let (shared, _mock) = simulated(&scratch);

        let held = shared.lock();
        let started = Instant::now();
        let waited = shared.lock_before(Instant::now() + Duration::from_millis(50));
        let elapsed = started.elapsed();
        drop(held);

        assert!(waited.is_none(), "the lock was held throughout");
        assert!(
            elapsed >= Duration::from_millis(50) && elapsed < SUSPEND_BUDGET,
            "waited {elapsed:?}"
        );
    }

    /// ADR-0223: an output given up on whose hand-back is refused runs at full,
    /// its curve's writes are refused meanwhile, and the hand-back is asked for
    /// again on the next pass - after which it is with its firmware until
    /// somebody takes it back.
    #[test]
    fn an_output_given_up_on_runs_at_full_until_its_firmware_has_it() {
        let scratch = Scratch::new();
        let (shared, mock) = simulated(&scratch);
        let control = MockBackend::control_id();
        shared
            .lock()
            .write(&control, Duty::new(20.0))
            .expect("write");
        mock.with(|mock| mock.refuse_restores = 1);

        assert_eq!(shared.lock().give_up(&control), Some(Undriveable::AtFull));
        assert_eq!(
            mock.with(|mock| mock.last_written(&control)),
            Some(Duty::FULL)
        );
        let refused = shared.lock().write(&control, Duty::new(30.0));
        assert!(
            matches!(refused, Err(DriveError::Undriveable(_))),
            "{refused:?}"
        );
        assert_eq!(
            mock.with(|mock| mock.last_written(&control)),
            Some(Duty::FULL),
            "the curve does not reach it"
        );

        assert_eq!(
            shared.lock().retry_undriveable(),
            [(control.clone(), Undriveable::WithFirmware)]
        );
        assert_eq!(mock.with(|mock| mock.last_written(&control)), None);
        assert!(
            shared.lock().retry_undriveable().is_empty(),
            "nothing more to ask"
        );
        assert!(shared.lock().write(&control, Duty::new(30.0)).is_err());

        assert!(shared.lock().reclaim(&control));
        assert!(shared.lock().undriveable().is_empty(), "taken back");
        shared
            .lock()
            .write(&control, Duty::new(30.0))
            .expect("taken back");
    }

    /// ADR-0272: an output whose hand-back after a foreign write was refused
    /// is left with the other program - nothing written to it, the hand-back
    /// not asked again by itself - until a later hand-back of it goes
    /// through: "Alles ans BIOS" here. From then on it is with its firmware,
    /// another program's output still, until it is taken back.
    #[test]
    fn an_output_left_with_another_program_is_with_its_firmware_once_a_hand_back_goes_through() {
        let scratch = Scratch::new();
        let (shared, mock) = simulated(&scratch);
        let control = MockBackend::control_id();
        shared
            .lock()
            .write(&control, Duty::new(50.0))
            .expect("write");

        mock.with(|mock| {
            mock.meddled_with(&control, 73.0);
            mock.refuse_restores = 1;
        });
        let refused = shared.lock().write(&control, Duty::new(50.0));
        assert!(
            matches!(refused, Err(DriveError::Displaced(_))),
            "{refused:?}"
        );
        assert_eq!(shared.lock().displaced(), std::slice::from_ref(&control));
        assert_eq!(
            shared.lock().left_with_another(),
            std::slice::from_ref(&control)
        );
        let refused = shared.lock().write(&control, Duty::new(60.0));
        assert!(matches!(refused, Err(DriveError::Displaced(_))));
        assert_eq!(
            mock.with(|mock| mock.last_written(&control)),
            Some(Duty::new(50.0)),
            "nothing written after the refused hand-back"
        );

        shared.lock().release_all();
        assert_eq!(
            shared.lock().left_with_another(),
            [] as [ControlId; 0],
            "handed back at last"
        );
        assert_eq!(shared.lock().displaced(), std::slice::from_ref(&control));

        assert!(shared.lock().reclaim(&control));
        assert_eq!(shared.lock().displaced(), [] as [ControlId; 0]);
    }

    /// Full speed without a saved state is for a run whose state file could not
    /// be read, and for no other (ADR-0223).
    #[test]
    fn full_speed_without_a_saved_state_is_refused_where_the_state_can_be_saved() {
        let scratch = Scratch::new();
        let (shared, mock) = simulated(&scratch);
        assert!(!shared.lock().unreadable());
        assert_eq!(shared.lock().all_full(&[]), None);
        assert!(!shared.lock().is_all_full());
        assert_eq!(
            mock.with(|mock| mock.last_written(&MockBackend::control_id())),
            None
        );
    }

    /// A machine whose state file of this boot cannot be read (ADR-0223, C).
    fn unreadable(scratch: &Scratch) -> (Shared, SharedMock) {
        let path = scratch.store_path();
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder");
        std::fs::write(&path, b"{ not json").expect("a damaged file");
        let (shared, mock) = simulated(scratch);
        assert!(shared.lock().unreadable());
        (shared, mock)
    }

    /// Decided on 2026-11-20: "Alle Lüfter auf 100 %" leaves out an output
    /// that waits for a consent of its own (ADR-0252), as it leaves out one
    /// that waits for its chip's consent or its device's proof - nothing
    /// written, and the frame's list of what was run at full without it.
    /// Asked again without it, it is written.
    #[test]
    fn full_speed_on_request_leaves_out_an_output_that_waits_for_its_consent() {
        let scratch = Scratch::new();
        let (shared, mock) = unreadable(&scratch);
        let control = MockBackend::control_id();

        assert_eq!(
            shared.lock().all_full(std::slice::from_ref(&control)),
            Some((0, 0))
        );
        assert!(shared.lock().is_all_full());
        assert_eq!(mock.with(|mock| mock.last_written(&control)), None);
        assert_eq!(shared.lock().ran_at_full(), [] as [ControlId; 0]);

        assert_eq!(shared.lock().all_full(&[]), Some((1, 0)));
        assert_eq!(
            mock.with(|mock| mock.last_written(&control)),
            Some(Duty::FULL)
        );
        assert_eq!(shared.lock().ran_at_full(), std::slice::from_ref(&control));
    }

    /// A pause of the machine's - a release, a stall, a rescan, a sleep - as
    /// a test hands it round.
    type Pause = fn(&mut Machine);

    /// A machine whose one output another program wrote to after it was
    /// driven at 50 %, and whose hand-back after that write was refused: left
    /// with that program (ADR-0272).
    fn left_with_another_program(scratch: &Scratch) -> (Shared, SharedMock, ControlId) {
        let (shared, mock) = simulated(scratch);
        let control = MockBackend::control_id();
        shared
            .lock()
            .write(&control, Duty::new(50.0))
            .expect("write");
        mock.with(|mock| {
            mock.meddled_with(&control, 73.0);
            mock.refuse_restores = 1;
        });
        let refused = shared.lock().write(&control, Duty::new(50.0));
        assert!(
            matches!(refused, Err(DriveError::Displaced(_))),
            "{refused:?}"
        );
        assert_eq!(
            shared.lock().left_with_another(),
            std::slice::from_ref(&control)
        );
        (shared, mock, control)
    }

    /// Found on 2026-11-20 (ADR-0272: ADR-0078 does not apply to a displaced
    /// output): a release, a stall or a stalled start whose hand-back of an
    /// output another program drives is refused asks for it once, as for
    /// every other output, and leaves it with that program - no full speed,
    /// not taken on to be tried again, and the frame's `foreign_unreturned`
    /// true. They used to run it at full and ask again on every pass.
    #[test]
    fn a_pause_whose_hand_back_is_refused_leaves_another_program_s_output_with_it() {
        let pauses: [(&str, Pause); 3] = [
            ("release", |machine| {
                machine.release_all();
            }),
            ("stall", Machine::stalled),
            ("stalled start", Machine::start_stalled),
        ];
        for (occasion, pause) in pauses {
            let scratch = Scratch::new();
            let (shared, mock, control) = left_with_another_program(&scratch);
            mock.with(|mock| mock.refuse_restores = 1000);

            pause(&mut shared.lock());
            let asked = 1000 - mock.with(|mock| mock.refuse_restores);
            assert_eq!(asked, 1, "{occasion}: the hand-back asked for once");
            assert_eq!(
                mock.with(|mock| mock.last_written(&control)),
                Some(Duty::new(50.0)),
                "{occasion}: no full speed over the other program"
            );
            assert_eq!(
                shared.lock().unreturned(),
                [] as [ControlId; 0],
                "{occasion}"
            );
            assert_eq!(
                shared.lock().left_with_another(),
                std::slice::from_ref(&control),
                "{occasion}: left with the other program"
            );

            for _ in 0..3 {
                let _ = shared.lock().begin_cycle();
            }
            assert_eq!(
                1000 - mock.with(|mock| mock.refuse_restores),
                1,
                "{occasion}: and not asked again"
            );
            assert_eq!(
                mock.with(|mock| mock.last_written(&control)),
                Some(Duty::new(50.0)),
                "{occasion}"
            );
        }
    }

    /// The same at the clean stop (ADR-0200, ADR-0272): an output another
    /// program drives whose hand-back the stop could not get through is left
    /// with that program, not run at full before the service ends - and an
    /// output nobody drives still is (`a_stop_that_cannot_hand_back_leaves_the_fan_at_full`).
    #[test]
    fn a_stop_leaves_an_output_another_program_drives_with_it() {
        let scratch = Scratch::new();
        let (shared, mock, control) = left_with_another_program(&scratch);
        mock.with(|mock| mock.refuse_restores = usize::MAX);

        shared.lock().finish();

        assert_eq!(
            mock.with(|mock| mock.last_written(&control)),
            Some(Duty::new(50.0))
        );
        let store = Store::at(scratch.store_path(), 1_700_000_000);
        assert!(
            matches!(store.load().expect("load"), Loaded::Saved(states) if states.len() == 1),
            "the file keeps its original for the next start"
        );
    }

    /// Found on 2026-11-20: an output another program was left with whose
    /// hand-back by a rescan or before a sleep goes through is with its
    /// firmware, also where its backend will not take its saved state again
    /// afterwards - the set follows the hand-back, and the frame says
    /// `foreign` again rather than `foreign_unreturned`. It used to stay, the
    /// two kinds of refusal counted together.
    #[test]
    fn an_output_left_with_another_program_is_with_its_firmware_once_a_pause_hands_it_back() {
        let pauses: [(&str, Pause); 2] = [
            ("rescan", |machine| {
                machine.rescan();
            }),
            ("sleep", |machine| {
                machine.going_to_sleep(Instant::now() + Duration::from_secs(1));
            }),
        ];
        for (occasion, pause) in pauses {
            let scratch = Scratch::new();
            let (shared, mock, control) = left_with_another_program(&scratch);
            mock.with(|mock| mock.refuse_adopts = 1);

            pause(&mut shared.lock());

            assert_eq!(
                mock.with(|mock| mock.refuse_adopts),
                0,
                "{occasion}: its state not taken again"
            );
            assert!(
                (rpm(&shared) - 1800.0).abs() < 1.0,
                "{occasion}: with its board: {}",
                rpm(&shared)
            );
            assert_eq!(
                shared.lock().left_with_another(),
                [] as [ControlId; 0],
                "{occasion}"
            );
            assert_eq!(
                shared.lock().displaced(),
                std::slice::from_ref(&control),
                "{occasion}: another program's output still"
            );
        }
    }
}
