// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The watchdog for the control loop.
//!
//! A control loop that stops running is worse than a service that never
//! started. The fans keep whatever duty the last pass set, the temperatures
//! they were following keep rising, and nothing says so: from the outside the
//! process is alive and the machine is quiet.
//!
//! So the loop leaves a sign of life every pass and a second thread watches
//! for it (`docs/02-architecture/security-model.md`, 2.2 - the Herzschlag,
//! five cycles by default).
//!
//! # Two stalls that look the same and are not
//!
//! When the sign of life stops, the watchdog asks one question: is the
//! hardware lock free?
//!
//! **Free** means the loop is stuck somewhere that does not touch hardware.
//! The watchdog can act: it hands every control back to its firmware and keeps
//! the record, and the service goes on running. If the loop recovers, it takes
//! the controls over again - after a grace period, because a loop that has
//! just missed five cycles has not yet shown that it works.
//!
//! **Held** means the loop is inside a hardware call that has not returned.
//! There is nothing to be done from here: the same call would be needed to
//! hand anything back, and it is exactly what is stuck. The only remaining
//! move is to end the process and let the service control manager start it
//! again. The saved state file survives that and names every control the next
//! start has to put back.
//!
//! # Before the loop's first pass
//!
//! That next start adopts what the file names and hands nothing back first
//! (`Driver::start` in `crates/hwcockpitd/src/restore.rs`): until its loop
//! runs, every adopted output stands at the last duty the dead run gave it.
//! The watchdog over the loop starts only right before the loop, because
//! enumerating and the first reading may wait for a bus another process holds -
//! so a second watch of the same kind covers the start, from the
//! adoption to the loop's first beat (ADR-0256): [`Watchdog::over_the_start`],
//! with [`LONGEST_START`] for its patience. When that runs out it asks the same
//! question and does the same: free, every output back to its firmware with
//! the record kept, and the loop takes them over once it has run; held, the
//! process ends. At the loop's first beat its watch is over. A start that
//! adopted nothing has nothing to watch and starts none
//! (`crate::control::watch_the_start`).
//!
//! Between the watchdog's start and the loop's first beat both see the same
//! silence, and it calls for one hand-back, not one from each: whichever acts
//! first acts for both ([`Heartbeat`]).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use tracing::{error, info, warn};

use crate::machine::Shared;

/// How many cycles without a sign of life count as a stall, at the least.
///
/// The figure from the safety model. Long enough that a slow pass, a busy
/// machine or a scheduler hiccup do not trip it; short enough that a stuck
/// loop is caught within a few seconds at the usual cycle length.
pub(crate) const PATIENCE: u32 = 5;

/// How long the loop may go without a sign of life before it counts as
/// stalled, at the least, whatever its cycle.
///
/// Five cycles of 100 ms are half a second, and a pass that waits patiently
/// for a bus another process holds may wait up to 1.75 s inside the machine lock
/// (`hwcockpit_hw::motherboard::bus_lock`, five tries of 200 ms and the pauses
/// between them). The watchdog would take that for a loop stuck inside the
/// hardware and end the process in the middle of a pass that was working. Three
/// seconds is that wait and the pass around it - and no later than five cycles
/// of the default second would be.
pub(crate) const SHORTEST_STALL: Duration = Duration::from_secs(3);

/// How many looks without a sign of life count as a stall for a loop of this
/// `cycle`: [`PATIENCE`] cycles, and never less than [`SHORTEST_STALL`].
pub(crate) fn patience_for(cycle: Duration) -> u32 {
    PATIENCE.max(looks_for(SHORTEST_STALL, cycle))
}

/// How long a start that adopted outputs from the state file may take from
/// the adoption to the control loop's first pass before its watch acts on
/// them (ADR-0256).
///
/// A start that meets NF-008 runs its first pass within three seconds, and
/// [`SHORTEST_STALL`] is three seconds more - long enough for a patient wait
/// for a bus another process holds. Seven seconds is more than both together:
/// a start that meets NF-008 and waits once for a bus does not trip it, and a
/// start that hangs is caught a few seconds after it should have regulated.
/// Until then the outputs a dead run left driven stand at the duty it last
/// gave them - nought, where a curve let a fan stand.
pub(crate) const LONGEST_START: Duration = Duration::from_secs(7);

/// How often the watch over a start looks.
///
/// A figure of its own rather than the control cycle, which may be as long as
/// ten seconds: [`LONGEST_START`] holds to within a look whatever the cycle.
/// Not shorter either: once it has acted, every look tries again what the
/// hand-back could not reach, under the lock the start itself still needs.
pub(crate) const START_LOOK: Duration = Duration::from_secs(1);

/// How many looks of [`START_LOOK`] make [`LONGEST_START`].
pub(crate) fn start_patience() -> u32 {
    looks_for(LONGEST_START, START_LOOK)
}

/// How many looks every `period` cover `span`, rounded up - and a period of
/// nought does not divide by it.
fn looks_for(span: Duration, period: Duration) -> u32 {
    let looks = span.as_millis().div_ceil(period.as_millis().max(1));
    u32::try_from(looks).unwrap_or(u32::MAX)
}

/// How long the watchdog tries for the hardware lock before deciding it is
/// held for good.
///
/// Short on purpose. The control loop holds the lock for one pass at a time,
/// so a lock still held while the loop has missed five cycles is not a busy
/// lock, it is a stuck one. This only rules out catching it mid-pass.
const LOCK_ATTEMPT: Duration = Duration::from_millis(200);

/// The control loop's sign of life.
///
/// A counter rather than a timestamp: the watchdog only has to see it change,
/// and a counter cannot be confused by a clock that jumps - which on a machine
/// that suspends and resumes is not a hypothetical.
#[derive(Debug, Clone, Default)]
pub(crate) struct Heartbeat {
    /// How many passes have been recorded.
    beats: Arc<AtomicU64>,
    /// The silence a watch has handed back for: the count it began at, plus
    /// one so that nought means none (ADR-0256).
    ///
    /// Until the loop's first beat the watch over the start and the watchdog
    /// over the loop see the same silence, and one hand-back is what it calls
    /// for. Two were a second round of every hand-back and a second event for
    /// one silence.
    handed_back: Arc<AtomicU64>,
}

impl Heartbeat {
    /// A heartbeat nobody has beaten yet.
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Records one pass of the control loop.
    ///
    /// Called before the pass takes the hardware lock, so that a pass which
    /// hangs while holding it does not count as a sign of life.
    pub(crate) fn beat(&self) {
        self.beats.fetch_add(1, Ordering::Relaxed);
    }

    /// How many passes have been recorded.
    fn count(&self) -> u64 {
        self.beats.load(Ordering::Relaxed)
    }

    /// Claims the hand-back for the silence that began at `count`: true for
    /// the first watch to ask, false for every other.
    ///
    /// Asked with the hardware lock held, so two watches never ask at once.
    fn first_to_hand_back(&self, count: u64) -> bool {
        let silence = count.saturating_add(1);
        self.handed_back.swap(silence, Ordering::AcqRel) != silence
    }
}

/// What one look at the heartbeat led to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// The loop is running.
    Beating,
    /// No sign of life yet, but within patience.
    Quiet {
        /// How many looks in a row have seen nothing.
        missed: u32,
    },
    /// The loop has stalled and every control was handed back.
    HandedBack,
    /// The loop has stalled inside a hardware call. The process must end.
    Stuck,
    /// Still stalled, and already dealt with.
    Waiting,
    /// The loop has made its first pass, and the watch over the start is
    /// over (ADR-0256). Never said by the watchdog over the loop.
    Started,
}

/// What a watchdog watches over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Over {
    /// The control loop, from right before it starts for as long as it runs.
    TheLoop,
    /// A start that adopted outputs from the state file, from the adoption to
    /// the loop's first beat (ADR-0256).
    TheStart,
}

/// Watches the control loop - or, until its first beat, a start that adopted
/// outputs ([`Watchdog::over_the_start`]).
pub(crate) struct Watchdog {
    machine: Shared,
    heartbeat: Heartbeat,
    /// What this one watches over.
    over: Over,
    /// How many looks without a sign of life count as a stall.
    patience: u32,
    /// The count at the previous look.
    last_seen: u64,
    /// How many looks in a row have seen no change.
    missed: u32,
    /// Whether this stall has already been acted on.
    acted: bool,
    /// Whether the hand-back of this stall left controls it could not
    /// reach, which every look tries again while the loop stands
    /// ([`Machine::try_again`](crate::machine::Machine::try_again), ADR-0078).
    owed: bool,
    /// What to do when the hardware cannot be reached.
    ///
    /// Injected so the decision can be tested. Ending the process is a real
    /// answer to a real situation, and also one that no test can survive.
    escalate: Box<dyn Fn() + Send>,
}

impl Watchdog {
    /// A watchdog over a loop of this `cycle` that ends the process when the
    /// hardware is stuck.
    pub(crate) fn new(machine: Shared, heartbeat: Heartbeat, cycle: Duration) -> Self {
        Self::with_escalation(
            machine,
            heartbeat,
            patience_for(cycle),
            ending_the_process(),
        )
    }

    /// A watch over a start that adopted outputs from the state file, from
    /// now to the loop's first beat, that acts once [`LONGEST_START`] has
    /// passed without one and ends the process when the hardware is stuck
    /// (ADR-0256). Looked through every [`START_LOOK`].
    pub(crate) fn over_the_start(machine: Shared, heartbeat: Heartbeat) -> Self {
        Self::with_escalation(machine, heartbeat, start_patience(), ending_the_process())
            .until_the_first_beat()
    }

    /// A watchdog with its patience and its last resort given.
    pub(crate) fn with_escalation(
        machine: Shared,
        heartbeat: Heartbeat,
        patience: u32,
        escalate: Box<dyn Fn() + Send>,
    ) -> Self {
        let last_seen = heartbeat.count();
        Self {
            machine,
            heartbeat,
            over: Over::TheLoop,
            patience,
            last_seen,
            missed: 0,
            acted: false,
            owed: false,
            escalate,
        }
    }

    /// This watchdog as the watch over a start (ADR-0256): its patience
    /// counted from now, and over at the loop's first beat.
    ///
    /// Apart from [`Watchdog::over_the_start`] so that a test can give it a
    /// patience and a last resort of its own, as [`Watchdog::with_escalation`]
    /// does for the watchdog over the loop.
    pub(crate) fn until_the_first_beat(mut self) -> Self {
        self.over = Over::TheStart;
        self
    }

    /// Looks once.
    ///
    /// Everything the watchdog decides happens here, so that a test can drive
    /// it a look at a time instead of waiting for a thread.
    pub(crate) fn look(&mut self) -> Verdict {
        let now = self.heartbeat.count();
        if now != self.last_seen && self.over == Over::TheStart {
            // The loop has run: from here on the watchdog over the loop
            // watches it, and after a hand-back the loop's own passes take
            // the outputs over once it has earned them (`Machine::begin_cycle`).
            if self.acted {
                info!("the control loop is running - the start's watch is over");
            }
            return Verdict::Started;
        }
        if now != self.last_seen {
            self.last_seen = now;
            if self.acted {
                info!("the control loop is running again");
            }
            self.missed = 0;
            self.acted = false;
            // The loop follows up what is still owed from here on
            // (`Machine::begin_cycle`).
            self.owed = false;
            return Verdict::Beating;
        }

        // A panic's or a suspend's hand-back holds the machine and keeps the
        // loop quiet: not counted while it is under way, and counted again
        // past its deadline, so that one that hangs is a stall like any other.
        // It used to be counted, and the watchdog ended the process in the
        // middle of the hand-back it took for a stuck hardware call.
        if self.machine.excused() {
            return Verdict::Quiet {
                missed: self.missed,
            };
        }

        self.missed += 1;
        if self.missed < self.patience {
            return Verdict::Quiet {
                missed: self.missed,
            };
        }

        if self.acted {
            // Already handed back. The fans are with their firmware, which is
            // the safe place for them to stay until the loop returns - all
            // but those the hand-back could not reach, which run at full and
            // are tried again on every look (ADR-0078). Until then they stood at their last duty
            // for as long as the loop did.
            if self.owed {
                self.try_again();
            }
            return Verdict::Waiting;
        }

        self.act()
    }

    /// Tries again what the hand-back of this stall could not reach.
    ///
    /// Briefly, as [`Watchdog::act`] does, and without ending anything when
    /// the lock is not to be had: the next look tries again.
    fn try_again(&mut self) {
        if let Some(mut machine) = self.machine.try_lock_for(LOCK_ATTEMPT) {
            self.owed = machine.try_again() > 0;
        }
    }

    /// Deals with a stall - of the loop, or of a start that has not reached
    /// it in time (ADR-0256).
    fn act(&mut self) -> Verdict {
        let Some(mut machine) = self.machine.try_lock_for(LOCK_ATTEMPT) else {
            match self.over {
                Over::TheLoop => error!(
                    missed = self.missed,
                    "the control loop is stuck inside a hardware call - ending the process so it can be restarted"
                ),
                Over::TheStart => error!(
                    looks = self.missed,
                    "the start is stuck inside a hardware call, with outputs a run before it left driven - ending the process so it can be restarted"
                ),
            }
            (self.escalate)();
            return Verdict::Stuck;
        };

        if self.heartbeat.first_to_hand_back(self.last_seen) {
            match self.over {
                Over::TheLoop => {
                    warn!(
                        missed = self.missed,
                        "the control loop has stopped - handing every control back to its hardware"
                    );
                    machine.stalled();
                }
                // What it did and why is the event it writes.
                Over::TheStart => machine.start_stalled(),
            }
        } else {
            // The other watch over this silence was first: its hand-back
            // stands, and what it could not reach is tried again from here
            // too while the silence lasts.
            info!(
                missed = self.missed,
                "the loop's silence was handed back for already"
            );
        }
        self.owed = !machine.unreturned().is_empty();
        self.acted = true;
        Verdict::HandedBack
    }
}

/// The last resort: the process ended with the code of a stuck loop, for the
/// service control manager to start it again.
///
/// Shared by the watchdog over the loop and the watch over a start.
#[expect(
    clippy::exit,
    reason = "the hardware lock is held by a call that does not return, so nothing can be handed back from here; the state file names what the restarted service has to put back (exit::STUCK)"
)]
fn ending_the_process() -> Box<dyn Fn() + Send> {
    Box::new(|| {
        // Not `panic!`: a panic unwinds one thread and leaves the rest of the
        // process in exactly the state that caused this.
        std::process::exit(crate::exit::STUCK);
    })
}

/// A running watchdog thread.
///
/// Dropping it asks the thread to stop. It is not joined: the wait would be up
/// to one look, and a process on its way out has better things to do.
pub(crate) struct Running(Arc<AtomicBool>);

impl Running {
    /// The guard over a thread whose start `started` reports.
    ///
    /// Apart from [`start`] so that a start that fails can be tested: a test
    /// cannot make the system refuse a thread.
    fn after(running: Arc<AtomicBool>, started: std::io::Result<()>, over: Over) -> Self {
        if let Err(error) = started {
            match over {
                // Nothing is taken over without the watchdog (ADR-0082): this
                // is the thread whose absence nobody notices until a fan is at
                // 20 % on a hot day. The start reads [`Self::watching`] and
                // says why.
                Over::TheLoop => {
                    error!(problem = %error, "no watchdog thread - nothing is taken over");
                }
                // A safeguard as the watchdog is (decided on 2026-11-20): the
                // start reads [`start_guarded`] and takes nothing over, and
                // the loop's first pass hands back what was adopted. Until
                // then it keeps the duty a run before this one left.
                Over::TheStart => error!(
                    problem = %error,
                    "no thread to watch the start - nothing is taken over, and what a run before this one left driven goes back to its firmware once the control loop runs"
                ),
            }
            running.store(false, Ordering::Relaxed);
        }
        Self(running)
    }

    /// Whether a thread is watching - not when it could not be started
    /// (ADR-0082), nor once the watch over a start is over (ADR-0256).
    pub(crate) fn watching(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

/// Whether a start is guarded by the watch over it (ADR-0256): where outputs
/// were adopted, its thread is running; where nothing was, there is no watch
/// to run, and nothing to watch.
///
/// Read by the start with the two safeguards of ADR-0082, before anything is
/// taken over: a watch that could not be started takes nothing over, as a
/// watchdog that could not (decided on 2026-11-20). Asked before the loop's
/// first beat, which is the only thing that ends a watch that did start
/// (`crate::control::watch_the_start`).
pub(crate) fn start_guarded(watch: Option<&Running>) -> bool {
    watch.is_none_or(Running::watching)
}

/// Starts a watchdog on a thread of its own.
///
/// `period` is how often it looks - one control cycle, so that patience is
/// counted in cycles the way the safety model states it; [`START_LOOK`] for
/// the watch over a start. That one's thread ends by itself at the loop's
/// first beat (ADR-0256).
pub(crate) fn start(mut watchdog: Watchdog, period: Duration) -> Running {
    let running = Arc::new(AtomicBool::new(true));
    let flag = Arc::clone(&running);
    let over = watchdog.over;

    // A thread rather than a timer: it must keep looking while the loop it
    // watches is doing anything at all, including nothing.
    let started = std::thread::Builder::new()
        .name(
            match over {
                Over::TheLoop => "hwcockpit-watchdog",
                Over::TheStart => "hwcockpit-start-watch",
            }
            .to_owned(),
        )
        .spawn(move || {
            while flag.load(Ordering::Relaxed) {
                std::thread::sleep(period);
                if !flag.load(Ordering::Relaxed) {
                    break;
                }
                if watchdog.look() == Verdict::Started {
                    break;
                }
            }
            // Over: by its guard, which has said so already, or - only for
            // the watch over a start - by the loop's first beat.
            flag.store(false, Ordering::Relaxed);
        });

    Running::after(running, started.map(drop), over)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machine::{Machine, Shared};
    use crate::restore::{DriveError, Driver, Store};
    use crate::testing::{Scratch, SharedMock, adopted};
    use hwcockpit_engine::Backends;
    use hwcockpit_engine::Readings;
    use hwcockpit_engine::backend::mock::MockBackend;
    use hwcockpit_engine::model::{Duty, SensorValue};
    use std::sync::Mutex;

    /// A machine with the simulator in it.
    fn simulated(scratch: &Scratch) -> Shared {
        let mut backends = Backends::new();
        backends
            .add(Box::new(SharedMock::new()))
            .expect("the simulator is the only backend here");
        let store = Store::at(scratch.store_path(), 1_700_000_000);
        let (driver, _) = Driver::start(store, &mut backends);

        let mut machine = Machine::new(backends, driver);
        machine.enumerate();
        Shared::new(machine)
    }

    /// Counts how often the last resort was reached.
    #[derive(Debug, Clone, Default)]
    struct Escalations(Arc<Mutex<u32>>);

    impl Escalations {
        fn action(&self) -> Box<dyn Fn() + Send> {
            let counter = Arc::clone(&self.0);
            Box::new(move || {
                *counter
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) += 1;
            })
        }

        fn count(&self) -> u32 {
            *self
                .0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
        }
    }

    /// What the simulated fan is doing.
    fn rpm(machine: &Shared) -> f64 {
        let mut readings = Readings::new();
        machine.lock().read(&mut readings);
        readings
            .get(&MockBackend::tachometer_id())
            .and_then(SensorValue::as_valid)
            .unwrap_or(0.0)
    }

    fn watchdog(machine: &Shared, heartbeat: &Heartbeat, escalations: &Escalations) -> Watchdog {
        Watchdog::with_escalation(
            machine.clone(),
            heartbeat.clone(),
            PATIENCE,
            escalations.action(),
        )
    }

    #[test]
    fn a_beating_loop_is_left_alone() {
        let scratch = Scratch::new();
        let machine = simulated(&scratch);
        let heartbeat = Heartbeat::new();
        let escalations = Escalations::default();
        let mut watch = watchdog(&machine, &heartbeat, &escalations);

        for _ in 0..PATIENCE * 3 {
            heartbeat.beat();
            assert_eq!(watch.look(), Verdict::Beating);
        }
        assert_eq!(escalations.count(), 0);
    }

    #[test]
    fn patience_is_counted_in_cycles_before_anything_happens() {
        // Four missed cycles are a slow machine. Five are a stall.
        let scratch = Scratch::new();
        let machine = simulated(&scratch);
        let heartbeat = Heartbeat::new();
        let escalations = Escalations::default();
        let mut watch = watchdog(&machine, &heartbeat, &escalations);

        for missed in 1..PATIENCE {
            assert_eq!(watch.look(), Verdict::Quiet { missed });
        }
        assert_eq!(watch.look(), Verdict::HandedBack);
    }

    #[test]
    fn a_stalled_loop_loses_its_controls_to_the_firmware() {
        let scratch = Scratch::new();
        let machine = simulated(&scratch);
        let control = MockBackend::control_id();
        let heartbeat = Heartbeat::new();
        let escalations = Escalations::default();
        let mut watch = watchdog(&machine, &heartbeat, &escalations);

        machine
            .lock()
            .write(&control, Duty::new(50.0))
            .expect("write");
        assert!((rpm(&machine) - 1050.0).abs() < 1.0, "{}", rpm(&machine));

        for _ in 0..PATIENCE {
            watch.look();
        }

        // The board drives its fan again.
        assert!((rpm(&machine) - 1800.0).abs() < 1.0, "{}", rpm(&machine));
        assert_eq!(escalations.count(), 0, "the hardware was reachable");
    }

    /// While a panic's or a suspend's hand-back holds the machine, the
    /// loop's silence is not counted - and past the excuse's deadline it is,
    /// so that a hand-back that hangs is still caught.
    #[test]
    fn a_hand_back_under_way_is_not_taken_for_a_stall() {
        let scratch = Scratch::new();
        let machine = simulated(&scratch);
        let heartbeat = Heartbeat::new();
        let escalations = Escalations::default();
        let mut watch = watchdog(&machine, &heartbeat, &escalations);

        let excuse = machine.excuse_for(Duration::from_secs(60));
        let held = machine.lock();
        for _ in 0..PATIENCE * 3 {
            assert_eq!(watch.look(), Verdict::Quiet { missed: 0 });
        }
        drop(held);
        drop(excuse);
        for missed in 1..PATIENCE {
            assert_eq!(watch.look(), Verdict::Quiet { missed });
        }
        assert_eq!(watch.look(), Verdict::HandedBack);
        assert_eq!(escalations.count(), 0);

        // An excuse past its deadline excuses nothing: the lock still held is
        // a stuck loop, and the process ends.
        let mut watch = watchdog(&machine, &heartbeat, &escalations);
        let _stale = machine.excuse_until(std::time::Instant::now());
        let _held = machine.lock();
        for _ in 0..PATIENCE {
            watch.look();
        }
        assert_eq!(escalations.count(), 1);
    }

    #[test]
    fn a_stall_is_dealt_with_once() {
        // A loop that stays dead must not have its controls handed back on
        // every look; they are already back.
        let scratch = Scratch::new();
        let machine = simulated(&scratch);
        let heartbeat = Heartbeat::new();
        let escalations = Escalations::default();
        let mut watch = watchdog(&machine, &heartbeat, &escalations);

        for _ in 0..PATIENCE {
            watch.look();
        }
        assert_eq!(watch.look(), Verdict::Waiting);
        assert_eq!(watch.look(), Verdict::Waiting);
    }

    /// A control the stall's hand-back could not reach runs at full,
    /// and each look while the loop stands tries the hand-back again
    /// (ADR-0078). It used to be tried once and then left at its last duty
    /// for as long as the loop stood.
    #[test]
    fn a_refused_hand_back_after_a_stall_is_tried_again_at_full() {
        let scratch = Scratch::new();
        let mock = SharedMock::new();
        let mut backends = Backends::new();
        backends
            .add(Box::new(mock.clone()))
            .expect("the simulator is the only backend here");
        let store = Store::at(scratch.store_path(), 1_700_000_000);
        let (driver, _) = Driver::start(store, &mut backends);
        let mut hardware = Machine::new(backends, driver);
        hardware.enumerate();
        let machine = Shared::new(hardware);
        let control = MockBackend::control_id();
        let heartbeat = Heartbeat::new();
        let escalations = Escalations::default();
        let mut watch = watchdog(&machine, &heartbeat, &escalations);

        machine
            .lock()
            .write(&control, Duty::new(20.0))
            .expect("write");
        mock.with(|mock| mock.refuse_restores = 2);

        for _ in 0..PATIENCE {
            watch.look();
        }
        assert_eq!(
            mock.with(|mock| mock.last_written(&control)),
            Some(Duty::FULL),
            "a fan that could not be handed back runs at full"
        );

        // The second refusal, and then the board has it.
        assert_eq!(watch.look(), Verdict::Waiting);
        assert_ne!(
            machine.lock().unreturned(),
            [] as [hwcockpit_engine::ControlId; 0]
        );
        assert_eq!(watch.look(), Verdict::Waiting);
        assert_eq!(
            machine.lock().unreturned(),
            [] as [hwcockpit_engine::ControlId; 0]
        );
        assert!((rpm(&machine) - 1800.0).abs() < 1.0, "{}", rpm(&machine));
        assert_eq!(mock.with(|mock| mock.refuse_restores), 0);

        // And nothing more is tried once it is back.
        let calls = mock.with(|mock| mock.restore_calls);
        assert_eq!(watch.look(), Verdict::Waiting);
        assert_eq!(mock.with(|mock| mock.restore_calls), calls);
        assert_eq!(escalations.count(), 0);
    }

    #[test]
    fn a_loop_stuck_in_the_hardware_ends_the_process() {
        // The lock is held and the heartbeat has stopped: whatever the loop is
        // waiting for, it is waiting for it with the hardware in its hands.
        // Handing anything back would need the very call that is stuck.
        let scratch = Scratch::new();
        let machine = simulated(&scratch);
        let heartbeat = Heartbeat::new();
        let escalations = Escalations::default();
        let mut watch = watchdog(&machine, &heartbeat, &escalations);

        let held = machine.lock();
        for _ in 0..PATIENCE {
            watch.look();
        }
        drop(held);

        assert_eq!(escalations.count(), 1, "the process should have been ended");
    }

    /// The thread looks for as long as its guard lives, and not once more
    /// after it: a stuck loop is caught while the watchdog runs, and a new
    /// one after the guard is gone is nobody's to catch. Until 2026-10-25
    /// nothing held either - `cargo mutants` could take both the guard's
    /// `drop` and the loop's look at the flag away unnoticed.
    #[test]
    fn the_thread_looks_while_its_guard_lives_and_then_not_at_all() {
        use crate::testing::waited_for;

        let scratch = Scratch::new();
        let machine = simulated(&scratch);
        let heartbeat = Heartbeat::new();
        let escalations = Escalations::default();

        let held = machine.lock();
        let running = start(
            watchdog(&machine, &heartbeat, &escalations),
            Duration::from_millis(2),
        );
        assert!(running.watching());
        assert!(
            waited_for(|| escalations.count() == 1),
            "a stuck loop is caught"
        );

        // A look under way may still be trying the lock (`LOCK_ATTEMPT`): let
        // it have it, and the thread one more look to see the flag.
        drop(running);
        drop(held);
        std::thread::sleep(Duration::from_millis(50));
        let before = escalations.count();
        // The loop comes back for a beat and gets stuck in the hardware
        // again, which a watchdog still looking would catch again within its
        // patience and one attempt at the lock.
        heartbeat.beat();
        let held = machine.lock();
        std::thread::sleep(LOCK_ATTEMPT + Duration::from_millis(300));
        drop(held);

        assert_eq!(
            escalations.count(),
            before,
            "nothing looked after the guard went"
        );
    }

    #[test]
    fn a_loop_that_comes_back_is_noticed() {
        let scratch = Scratch::new();
        let machine = simulated(&scratch);
        let heartbeat = Heartbeat::new();
        let escalations = Escalations::default();
        let mut watch = watchdog(&machine, &heartbeat, &escalations);

        for _ in 0..PATIENCE {
            watch.look();
        }
        heartbeat.beat();
        assert_eq!(watch.look(), Verdict::Beating);

        // And it is watched again from scratch, not treated as still stalled.
        for missed in 1..PATIENCE {
            assert_eq!(watch.look(), Verdict::Quiet { missed });
        }
        assert_eq!(watch.look(), Verdict::HandedBack);
    }

    /// A thread the system would not start is not watching, and says so -
    /// which is what the start reads before it takes anything over
    /// (ADR-0082). It used to say so in the log only.
    #[test]
    fn a_watchdog_that_never_started_is_not_watching() {
        let refused = Running::after(
            Arc::new(AtomicBool::new(true)),
            Err(std::io::Error::other("no more threads")),
            Over::TheLoop,
        );
        assert!(!refused.watching());

        let scratch = Scratch::new();
        let machine = simulated(&scratch);
        let running = start(
            Watchdog::new(machine, Heartbeat::new(), Duration::from_secs(60)),
            Duration::from_secs(60),
        );
        assert!(running.watching());
    }

    /// Decided on 2026-11-20: a watch over the start that could not be
    /// started leaves the start unguarded, as a watchdog that could not
    /// (ADR-0082) - and a start that adopted nothing has no watch to start
    /// and is guarded without one (ADR-0256). It used to be
    /// logged only.
    #[test]
    fn a_start_watch_that_could_not_be_started_leaves_the_start_unguarded() {
        let refused = Running::after(
            Arc::new(AtomicBool::new(true)),
            Err(std::io::Error::other("no more threads")),
            Over::TheStart,
        );
        assert!(!start_guarded(Some(&refused)));
        assert!(start_guarded(None), "nothing adopted, nothing to watch");

        let scratch = Scratch::new();
        let (machine, _) = adopted(&scratch, Duty::new(20.0));
        let watching = start(
            Watchdog::over_the_start(machine, Heartbeat::new()),
            Duration::from_secs(60),
        );
        assert!(start_guarded(Some(&watching)));
    }

    /// Patience is counted in time as well as in cycles: a short cycle
    /// would otherwise call a patient wait for a bus a stall.
    #[test]
    fn patience_is_never_shorter_than_a_patient_wait_for_the_bus() {
        assert_eq!(patience_for(Duration::from_millis(1000)), PATIENCE);
        assert_eq!(patience_for(Duration::from_millis(5000)), PATIENCE);
        assert_eq!(patience_for(Duration::from_millis(100)), 30);
        assert_eq!(patience_for(Duration::from_millis(250)), 12);
        // The cycle the configuration allows at the shortest still has its
        // three seconds, and a cycle of nought does not divide by it.
        assert!(
            Duration::from_millis(100) * patience_for(Duration::from_millis(100)) >= SHORTEST_STALL
        );
        assert!(patience_for(Duration::ZERO) >= PATIENCE);
    }

    // --- The watch over a start that adopted outputs (ADR-0256) -------------

    /// The patience the tests give the watch over a start, in looks: the
    /// seven seconds would only be waited for.
    const START: u32 = 3;

    fn over_the_start(
        machine: &Shared,
        heartbeat: &Heartbeat,
        escalations: &Escalations,
    ) -> Watchdog {
        Watchdog::with_escalation(
            machine.clone(),
            heartbeat.clone(),
            START,
            escalations.action(),
        )
        .until_the_first_beat()
    }

    /// The figure and the reasoning of the record (ADR-0256): a start
    /// that meets NF-008 and waits once patiently for a bus does not trip
    /// it, and it holds to within one look.
    #[test]
    fn the_start_may_take_nf_008_and_a_patient_wait_for_the_bus() {
        // NF-008: the first control less than three seconds after the start.
        let nf_008 = Duration::from_secs(3);
        assert!(LONGEST_START > nf_008 + SHORTEST_STALL);
        assert_eq!(LONGEST_START, Duration::from_secs(7));
        assert!(START_LOOK * start_patience() >= LONGEST_START);
        assert!(START_LOOK * (start_patience() - 1) < LONGEST_START);
    }

    /// A start that adopted an output and never reaches its loop: once its
    /// patience has run out with the hardware lock free, the output goes back
    /// to its board, the claim is kept, and the loop earns it back as after a
    /// stall once it runs. Before ADR-0256 nothing watched it, and it stood
    /// at the dead run's duty for as long as the start took.
    #[test]
    fn a_start_that_never_reaches_the_loop_hands_the_adopted_output_back() {
        let scratch = Scratch::new();
        let (machine, mock) = adopted(&scratch, Duty::new(20.0));
        let control = MockBackend::control_id();
        assert_eq!(machine.lock().held(), std::slice::from_ref(&control));
        let heartbeat = Heartbeat::new();
        let escalations = Escalations::default();
        let mut watch = over_the_start(&machine, &heartbeat, &escalations);

        for missed in 1..START {
            assert_eq!(watch.look(), Verdict::Quiet { missed });
        }
        assert_eq!(
            mock.with(|mock| mock.restore_calls),
            0,
            "not before its time"
        );
        let said = crate::logbuffer::Buffer::default();
        said.keep_from(hwcockpit_config::LogLevel::Info);
        tracing::subscriber::with_default(
            tracing_subscriber::layer::SubscriberExt::with(
                tracing_subscriber::registry::Registry::default(),
                said.clone(),
            ),
            || assert_eq!(watch.look(), Verdict::HandedBack),
        );

        // The event says why, whatever the setting says (`eventlog::ALWAYS`).
        let codes: Vec<String> = said
            .tail(tracing::Level::INFO, 100, true)
            .into_iter()
            .filter_map(|line| line.code)
            .collect();
        assert_eq!(codes, [crate::eventlog::Event::StartStalled.code()]);
        assert!(crate::eventlog::ALWAYS.contains(&crate::eventlog::Event::StartStalled));
        assert_eq!(mock.with(|mock| mock.restore_calls), 1);
        assert!((rpm(&machine) - 1800.0).abs() < 1.0, "{}", rpm(&machine));
        assert_eq!(
            machine.lock().held(),
            std::slice::from_ref(&control),
            "the claim is kept"
        );
        assert_eq!(escalations.count(), 0, "the hardware was reachable");
        // Dealt with once, as a stall is.
        assert_eq!(watch.look(), Verdict::Waiting);
        assert_eq!(mock.with(|mock| mock.restore_calls), 1);

        // The loop that runs at last takes it over after its grace.
        let refused = machine.lock().write(&control, Duty::new(40.0));
        let Err(DriveError::Recovering { cycles }) = refused else {
            panic!("taken over at once: {refused:?}");
        };
        for _ in 0..cycles {
            machine.lock().begin_cycle();
        }
        machine
            .lock()
            .write(&control, Duty::new(40.0))
            .expect("taken over again");
    }

    /// The same with a hand-back the board refuses: the output runs at full
    /// (ADR-0078) and every look tries the hand-back again while the start
    /// still has not reached the loop.
    #[test]
    fn a_start_whose_hand_back_is_refused_runs_the_adopted_output_at_full() {
        let scratch = Scratch::new();
        let (machine, mock) = adopted(&scratch, Duty::new(20.0));
        let control = MockBackend::control_id();
        let heartbeat = Heartbeat::new();
        let escalations = Escalations::default();
        let mut watch = over_the_start(&machine, &heartbeat, &escalations);
        mock.with(|mock| mock.refuse_restores = 1);

        for _ in 0..START {
            watch.look();
        }
        assert_eq!(
            mock.with(|mock| mock.last_written(&control)),
            Some(Duty::FULL),
            "a fan that could not be handed back runs at full"
        );
        assert_eq!(machine.lock().unreturned(), std::slice::from_ref(&control));
        assert_eq!(
            machine.lock().held(),
            std::slice::from_ref(&control),
            "the claim is kept"
        );

        // The next look tries again, and the board has it.
        assert_eq!(watch.look(), Verdict::Waiting);
        assert_eq!(
            machine.lock().unreturned(),
            [] as [hwcockpit_engine::ControlId; 0]
        );
        assert_eq!(mock.with(|mock| mock.restore_calls), 1);
        assert!((rpm(&machine) - 1800.0).abs() < 1.0, "{}", rpm(&machine));
        assert_eq!(escalations.count(), 0);
    }

    /// A start stuck inside a hardware call with the lock in its hands: the
    /// hand-back would need the very call that is stuck, so the process ends
    /// for the service control manager - and nothing is written.
    #[test]
    fn a_start_stuck_in_the_hardware_ends_the_process_and_writes_nothing() {
        let scratch = Scratch::new();
        let (machine, mock) = adopted(&scratch, Duty::new(20.0));
        let control = MockBackend::control_id();
        let heartbeat = Heartbeat::new();
        let escalations = Escalations::default();
        let mut watch = over_the_start(&machine, &heartbeat, &escalations);

        let held = machine.lock();
        for _ in 0..START {
            watch.look();
        }
        drop(held);

        assert_eq!(escalations.count(), 1, "the process should have been ended");
        assert_eq!(mock.with(|mock| mock.restore_calls), 0);
        assert_eq!(mock.with(|mock| mock.last_written(&control)), None);
    }

    /// A start whose loop beats in time: nothing happens, and the watch is
    /// over - the loop's silence after its first beat is the watchdog over the
    /// loop's to judge, never this one's.
    #[test]
    fn a_start_that_reaches_the_loop_in_time_is_left_alone() {
        let scratch = Scratch::new();
        let (machine, mock) = adopted(&scratch, Duty::new(20.0));
        let heartbeat = Heartbeat::new();
        let escalations = Escalations::default();
        let mut watch = over_the_start(&machine, &heartbeat, &escalations);

        for missed in 1..START {
            assert_eq!(watch.look(), Verdict::Quiet { missed });
        }
        heartbeat.beat();
        for _ in 0..START * 3 {
            assert_eq!(watch.look(), Verdict::Started);
        }
        assert_eq!(mock.with(|mock| mock.restore_calls), 0);
        assert_eq!(escalations.count(), 0);
    }

    /// And its thread ends at that beat by itself, saying it no longer
    /// watches.
    #[test]
    fn the_watch_over_a_start_ends_at_the_loop_s_first_beat() {
        use crate::testing::waited_for;

        let scratch = Scratch::new();
        let (machine, mock) = adopted(&scratch, Duty::new(20.0));
        let heartbeat = Heartbeat::new();
        let escalations = Escalations::default();
        // A patience no test outlasts: the thread looks every few
        // milliseconds, and the beat has to come first.
        let running = start(
            Watchdog::with_escalation(
                machine.clone(),
                heartbeat.clone(),
                u32::MAX,
                escalations.action(),
            )
            .until_the_first_beat(),
            Duration::from_millis(2),
        );
        assert!(running.watching());

        heartbeat.beat();
        assert!(
            waited_for(|| !running.watching()),
            "the thread ends at the first beat"
        );
        assert_eq!(mock.with(|mock| mock.restore_calls), 0);
        assert_eq!(escalations.count(), 0);
    }

    /// Until the loop's first beat the watch over the start and the
    /// watchdog over the loop see the same silence: whichever acts first
    /// hands back, and the other does not hand back a second time. A new
    /// silence after a beat is one of its own.
    #[test]
    fn one_silence_is_handed_back_once_whichever_watch_sees_it_first() {
        // The watch over the start first.
        let scratch = Scratch::new();
        let (machine, mock) = adopted(&scratch, Duty::new(20.0));
        let heartbeat = Heartbeat::new();
        let escalations = Escalations::default();
        let mut start_watch = over_the_start(&machine, &heartbeat, &escalations);
        let mut loop_watch = watchdog(&machine, &heartbeat, &escalations);
        for _ in 0..START {
            start_watch.look();
        }
        assert_eq!(mock.with(|mock| mock.restore_calls), 1);
        for _ in 0..PATIENCE {
            loop_watch.look();
        }
        assert_eq!(mock.with(|mock| mock.restore_calls), 1, "handed back once");

        // The loop beats and stalls again: that silence is handed back.
        heartbeat.beat();
        assert_eq!(start_watch.look(), Verdict::Started);
        assert_eq!(loop_watch.look(), Verdict::Beating);
        for _ in 0..PATIENCE {
            loop_watch.look();
        }
        assert_eq!(
            mock.with(|mock| mock.restore_calls),
            2,
            "a stall of its own"
        );

        // The watchdog over the loop first.
        let scratch = Scratch::new();
        let (machine, mock) = adopted(&scratch, Duty::new(20.0));
        let heartbeat = Heartbeat::new();
        let mut start_watch = Watchdog::with_escalation(
            machine.clone(),
            heartbeat.clone(),
            PATIENCE + 1,
            escalations.action(),
        )
        .until_the_first_beat();
        let mut loop_watch = watchdog(&machine, &heartbeat, &escalations);
        for _ in 0..PATIENCE {
            start_watch.look();
            loop_watch.look();
        }
        assert_eq!(mock.with(|mock| mock.restore_calls), 1);
        assert_eq!(start_watch.look(), Verdict::HandedBack);
        assert_eq!(mock.with(|mock| mock.restore_calls), 1, "handed back once");
        assert_eq!(escalations.count(), 0);
    }
}
