// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The control loop: read, decide, write, publish, once per cycle.
//!
//! Cut out of `main.rs` by ADR-0070, so that the file which starts the service
//! is about starting it. What happens here happens on one thread, every cycle,
//! for as long as the service runs - and three things must never wait on it:
//! the hand-back, the suspend notification and a client.

pub(crate) mod places;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::time::{Duration, Instant};

use hwcockpit_engine::backend::{BackendError, Inventory};
use hwcockpit_engine::model::{ControlId, Duty, SensorId, SensorKind, Step};
use hwcockpit_engine::plausibility::{CurveScreen, Doubt, SourceScreen, StillWatch};
use hwcockpit_engine::regulation::{EmergencyState, Reason, Regulator};
use hwcockpit_engine::{Complaint, CustomSensors, Plan, Readings, Sampling};
use hwcockpit_platform::pace::{self, Pace};
use hwcockpit_platform::service::Stopping;
use tracing::{debug, error, info, warn};

use crate::alarms;
use crate::calibrating::{Bench, Desk, Guard, Turn};
use crate::control::places::write_down_places;
use crate::emergency::InForce;
use crate::eventlog::{Event, report};
use crate::history::Recorder;
use crate::ipc::{self, Board, Rescan};
use crate::logging;
use crate::machine::{self, Shared, Undriveable};
use crate::restore::DriveError;
use crate::settings::Settings;
use crate::watchdog::{self, Heartbeat};
use crate::{exit, panic, slots};

/// Everything the control loop works with, apart from the hardware itself.
///
/// One value rather than seven parameters. The parts are borrowed because they
/// all outlive the loop: the service builds them on its way up and the loop
/// runs until the service stops.
pub(crate) struct Regulating<'a> {
    /// The hardware, behind the one lock.
    pub(crate) machine: &'a Shared,
    /// The sign of life the watchdog counts.
    pub(crate) heartbeat: &'a Heartbeat,
    /// What clients read.
    pub(crate) board: &'a Board,
    /// The hour of readings.
    pub(crate) history: &'a Recorder,
    /// The configuration to follow, and to watch for changes.
    pub(crate) settings: &'a Settings,
    /// Calibrations asked for over the protocol (F-004).
    pub(crate) calibrations: &'a Desk,
    /// Rescans asked for over the protocol (ADR-0027).
    pub(crate) rescan: &'a Rescan,
    /// Whether everything is in the firmware's hands on request
    /// (`controls.release_all`, ADR-0037).
    pub(crate) released: &'a ipc::Release,
    /// Where somebody asks for an output back after a foreign write
    /// (`controls.reclaim`, ADR-0065).
    pub(crate) reclaim: &'a ipc::Reclaim,
    /// The places the drives and the network interfaces hold, to be
    /// written down when they change (ADR-0033; ADR-0035).
    pub(crate) anchored: &'a slots::Anchored,
    /// The emergency rule as this machine gives it, or `None` when it has no
    /// source - and then nothing is taken over (ADR-0020). What it runs
    /// with is this or what the configuration sets, decided every time the
    /// regulator is armed (`emergency::in_force`, ADR-0142).
    pub(crate) emergency: Option<crate::emergency::Given>,
    /// Where the graphics cards' and the drives' own emergency rules come
    /// from, asked every pass (ADR-0253): beside the processor's, and no
    /// condition of a takeover - a machine without such a device takes over
    /// as before.
    pub(crate) devices: crate::emergency::Devices,
    /// Whether the watchdog and the suspend notification are both running -
    /// and without them nothing is taken over (ADR-0082).
    pub(crate) guarded: bool,
    /// Whether the data directory was made the service's own - and without
    /// it nothing is taken over (ADR-0221).
    pub(crate) secured: bool,
    /// Length of one cycle in milliseconds.
    pub(crate) cycle_ms: u32,
    /// The sources that read on threads of their own (ADR-0060).
    pub(crate) sampling: &'a Sampling,
}

impl Regulating<'_> {
    /// The control loop: read, decide, write, publish, once per cycle.
    ///
    /// Two things change underneath it, and both are picked up at the top of a
    /// cycle rather than in the middle of one:
    ///
    /// - **The configuration.** Somebody saves a curve; the next cycle follows
    ///   it.
    /// - **The hardware.** A machine that has slept comes back enumerated
    ///   afresh, and a plan built for the controls of an hour ago means
    ///   nothing. A rescan asked for over the protocol takes the same path
    ///   (ADR-0027).
    ///
    /// A plan with nothing in it is not a reason to stop. The readings still go
    /// to the board and to the history, because a machine whose fans this build
    /// cannot drive still has temperatures worth watching - and because the
    /// very next `config.put` may give it something to do.
    #[expect(
        clippy::too_many_lines,
        reason = "This sat at exactly a hundred lines, and the one line ADR-0052 \
                  adds - read the fault flag before another pass - took it \
                  over. The honest alternatives were to cut the loop apart for a \
                  lint, in the middle of the write path that drives real fans, \
                  or to say so here. `expect` rather than `allow`, so that the \
                  day somebody does split it the compiler asks for this line back."
    )]
    pub(crate) fn run(&self, hardware: &Inventory, stopping: &Stopping) -> u64 {
        let cycle_time = Duration::from_millis(u64::from(self.cycle_ms));
        // The clock this loop keeps, and the one thing it asks of the system
        // for itself (ADR-0060). Both are said once, because a machine whose
        // jitter has to be explained is a machine whose log should show which
        // of the two it got.
        let pace = Pace::every(cycle_time);
        let first = pace::regulating_thread_comes_first();
        info!(
            cycle_ms = self.cycle_ms,
            timing = pace.timing().code(),
            priority = if first { "above_normal" } else { "normal" },
            "the control loop is keeping time"
        );
        // What the backends enumerated, and what the loop works with: the
        // same with the custom sensors after it (ADR-0022). Kept apart
        // because the custom sensors are built again from the first whenever
        // the configuration changes.
        let mut hardware = hardware.clone();
        let mut readings = Readings::new();
        let mut applied: HashMap<ControlId, Said> = HashMap::new();
        // Which controls cannot be written just now, and which backends not
        // read - each warned about once, not every cycle (`logging::Faults`).
        let mut unwritten: logging::Faults<ControlId> = logging::Faults::default();
        // How long each control's writes have failed in a row, in watched
        // seconds - given up on once that passes the watchdog's patience
        // (ADR-0223).
        let mut failing = Failing::default();
        // Whether the controls were with their firmware for want of a source
        // of the rule in the last pass (ADR-0223), so that only the
        // change is said.
        let mut yielded_before = false;
        // Which controls could not be handed back, and run at full until they
        // can be - each reported once (ADR-0078).
        let mut unreturned: logging::Faults<ControlId> = logging::Faults::default();
        let mut unread: logging::Faults<String> = logging::Faults::default();
        // The sources of the emergency rule, screened before anything reads
        // them, and which of them are in doubt - each said once (ADR-0081).
        let mut screen = SourceScreen::new(
            self.emergency
                .as_ref()
                .map(|given| given.rule.sources.clone())
                .unwrap_or_default(),
        );
        screen.follow_load(processor_load(&hardware));
        let mut doubted: logging::Faults<SensorId> = logging::Faults::default();
        // What has actually been taken over, which is what may need handing
        // back. Not what this run meant to write: a control whose first write
        // failed was never taken over, and asking for it back would be asking
        // about bytes nobody saved. But also what an earlier run of this boot
        // left taken over and this one adopted from the state file: if the
        // plan below does not drive it, it goes back to the board now rather
        // than at the stop, holding the last duty a crashed run gave it
        // (F-006).
        let mut driving: HashSet<ControlId> = self.machine.lock().held().into_iter().collect();
        let mut cycle: u64 = 0;
        // When the last pass began, so this one knows what it stands for.
        // `None` before the first: nothing has elapsed yet, and the first pass
        // stands for no time at all.
        let mut last_pass: Option<Instant> = None;
        // How much time one pass may ever stand for. A gap longer than this -
        // the machine slept, a pass stalled - is not a period during which
        // anything held, because nobody was looking. Handing the whole of it
        // in would spend every grace period at once and declare every sensor
        // failed on the first pass after a wake, which is the opposite of what
        // a grace period is for (ADR-0060).
        //
        // As long as the watchdog's patience (`watchdog::patience_for`): a
        // pass that took longer is one the watchdog has already acted on, and
        // the grace periods should not pretend to have watched it.
        let most = cycle_time.saturating_mul(watchdog::patience_for(cycle_time));
        // Which enumeration of the sampled sources the plan was built for.
        let mut seen = self.sampling.generation();
        // What the sampled sources enumerated before this loop began counts
        // as seen, and no generation moves for it later: a drive that came
        // between the start's writing and this line holds a place nothing
        // would write down. So the places are compared once here, after
        // `seen` is taken - a source publishes its places before it counts
        // the enumeration, so whatever `seen` holds is in them - and a later
        // enumeration moves the generation as usual. Writing happens only
        // where they differ from the configuration.
        if !self.anchored.handed_over() {
            write_down_places(self.anchored);
        }
        // When this loop last copied what the sampled sources read, so that
        // a pass after a sleep knows how long nobody was due to read
        // (`Regulating::read`).
        let mut looked: Option<Instant> = None;
        let mut bench = Bench::new(self.calibrations.clone());

        let mut config = self.settings.current();
        // How the rule held in the last cycle - not at all, with nothing to
        // move, or with outputs it moved (ADR-0139) - so that only the change
        // is said: once when it takes hold, once when it lets go, and once
        // when what it moves goes to none or comes back while it holds.
        let mut emergency_before: Option<Hold> = None;
        // The same for each device's own rule (ADR-0253), and the rules as
        // they were last said, so that a new or a changed one is said once.
        let mut devices_before: Vec<(SensorId, Hold)> = Vec::new();
        let mut devices_said: Vec<crate::emergency::DeviceGiven> = Vec::new();
        let mut custom = custom_sensors(&config, &hardware, CustomSensors::default());
        let mut inventory = custom.extend(&hardware);
        self.board.update_layout(inventory.clone());
        let mut plan = self.plan(&config, &inventory);
        // Every curve's source, checked for its kind's range, and which of
        // them are not believed - each said once (ADR-0206).
        let mut curves = curve_screen(&plan, &inventory);
        let mut unbelieved: logging::Faults<SensorId> = logging::Faults::default();
        // Every temperature a curve follows, watched for a value that no
        // longer moves - said once, marked in the status, and still followed
        // (ADR-0212).
        let mut still = StillWatch::new(curve_sources(&plan, &inventory));
        still.follow_load(processor_load(&hardware));
        let mut standing: logging::Faults<SensorId> = logging::Faults::default();
        let mut frozen_published: Vec<String> = Vec::new();
        // The rule as the machine gives it, reckoned again where the
        // processor's throttling point moves (ADR-0151).
        let mut given = self.emergency.clone();
        // What the emergency rule runs with for this configuration, and what
        // was last said of it: decided afresh with every configuration,
        // because its thresholds may be set there (ADR-0142).
        let mut running = Self::rule_for(given.as_ref(), &config);
        let mut rule_said: Option<InForce> = None;
        announce_rule(&mut rule_said, running.as_ref());
        let mut regulator = Self::arm(
            take_on(self.machine, &plan, &mut driving, None, &mut unreturned),
            None,
            running.as_ref(),
        );
        announce(&plan, self.cycle_ms);
        self.board.set_unchecked(plan.unchecked());
        // Every output that waits for a consent of its own, with a curve or
        // without - the list full speed on request leaves out (decided on
        // 2026-11-21).
        self.board
            .set_uncheckable(uncheckable_named(&config, &inventory));
        self.board.set_awaiting_consent(plan.unconsented());
        self.board.set_unproven(plan.unproven());

        // Tests only, and the reason is at `panic::alone`: the flag read on
        // the next line is process-wide, and a test that panics on purpose
        // would otherwise stop a loop running two threads away.
        #[cfg(test)]
        let _beside_others = {
            let beside = panic::beside_other_loops();
            panic::no_panic_is_remembered();
            beside
        };

        loop {
            if a_thread_has_panicked(self.machine) {
                break;
            }

            cycle += 1;
            let _pass = cycle_span(cycle).entered();
            let began = Instant::now();
            // What this pass stands for: the time since the last one began,
            // not the cycle that was asked for. The loop waits its cycle
            // *after* doing its work, so the two are never quite the same -
            // and under load they are not close.
            let step = last_pass.map_or_else(
                || Step::of_seconds(0.0),
                |before| {
                    Step::between(began.saturating_duration_since(before), most)
                        .watched_at_most(cycle_time)
                },
            );
            last_pass = Some(began);
            readings.clear();
            // Before the lock, not after: a pass that hangs while holding the
            // lock must not have counted as a sign of life on its way in.
            self.heartbeat.beat();
            let mut still_taken = BTreeSet::new();
            let afresh = self.read(
                &mut readings,
                &mut unread,
                (&mut seen, &mut looked),
                &mut still_taken,
            );

            if let Some((found, occasion)) = afresh {
                info!(
                    controls = found.controls.len(),
                    occasion = occasion.code(),
                    "hardware enumerated again - the plan is made afresh"
                );
                hardware = found;
                screen.follow_load(processor_load(&hardware));
                still.follow_load(processor_load(&hardware));
                config = self.settings.current();
                custom = custom_sensors(&config, &hardware, std::mem::take(&mut custom));
                inventory = custom.extend(&hardware);
                // Always, not only when it differs: the hardware was
                // enumerated again, and a client asks for the order afresh.
                self.board.set_layout(inventory.clone());
                applied.clear();
                unwritten.forget();
                failing.forget();
                plan = self.plan(&config, &inventory);
                curves = curve_screen(&plan, &inventory);
                still.watch_over(curve_sources(&plan, &inventory));
                // A source no curve follows any more is let go of quietly:
                // it did not start to move.
                let _ = standing.recovered(|source| still.watches(source));
                running = Self::rule_for(given.as_ref(), &config);
                announce_rule(&mut rule_said, running.as_ref());
                if occasion.handed_back() {
                    // Whatever was driven belonged to the enumeration before
                    // this one - a calibration included. The suspend or the
                    // rescan handed its control back with all the others,
                    // and a fan measured across it would be two
                    // half-measurements of two different states.
                    bench.abandon(occasion.code());
                    // Driven from here on is what the hand-back could not
                    // reach, and nothing else. This used to be `clear`: a
                    // fan the suspend could not hand back was forgotten, and
                    // if the plan below no longer named it, it held its last
                    // duty until the service stopped (found on 2026-10-19).
                    // Now the plan hands it back, or drives it on - after the
                    // look at the chip, which `begin_cycle` has run
                    // (ADR-0067), and at full while the hand-back is refused
                    // (ADR-0078).
                    driving = still_taken.into_iter().collect();
                    unreturned.forget();
                    regulator = Self::arm(
                        take_on(self.machine, &plan, &mut driving, None, &mut unreturned),
                        Some(&regulator),
                        running.as_ref(),
                    );
                } else {
                    // Nothing was handed back: a sampled source came or went,
                    // or a chip that was busy has answered. What is
                    // driven stays driven, a measurement goes on, and every
                    // fan carries on where it is - as after a saved
                    // configuration. Forgetting what is driven here, as this
                    // used to, left an output the new plan no longer names
                    // at its last duty, taken over, for the rest of the run.
                    let mut rebuilt = Self::arm(
                        take_on(
                            self.machine,
                            &plan,
                            &mut driving,
                            bench.control(),
                            &mut unreturned,
                        ),
                        Some(&regulator),
                        running.as_ref(),
                    );
                    rebuilt.carry_states_from(&regulator);
                    regulator = rebuilt;
                }
                announce(&plan, self.cycle_ms);
                self.board.set_unchecked(plan.unchecked());
                self.board
                    .set_uncheckable(uncheckable_named(&config, &inventory));
                self.board.set_awaiting_consent(plan.unconsented());
                self.board.set_unproven(plan.unproven());
            } else if self.settings.revision() != config.revision {
                config = self.settings.current();
                info!(revision = config.revision, "the configuration changed");
                custom = custom_sensors(&config, &hardware, std::mem::take(&mut custom));
                inventory = custom.extend(&hardware);
                if self.board.update_layout(inventory.clone()) {
                    info!(
                        sensors = inventory.sensors.len(),
                        "the custom sensors changed - the layout is published afresh"
                    );
                }
                applied.clear();
                unwritten.forget();
                failing.forget();
                plan = self.plan(&config, &inventory);
                curves = curve_screen(&plan, &inventory);
                still.watch_over(curve_sources(&plan, &inventory));
                // A source no curve follows any more is let go of quietly:
                // it did not start to move.
                let _ = standing.recovered(|source| still.watches(source));
                // The thresholds of the emergency rule may be what changed
                // (ADR-0142). The rule in force goes on being in force - an
                // emergency under way is carried over by `arm` - and lets go
                // by the new thresholds.
                running = Self::rule_for(given.as_ref(), &config);
                announce_rule(&mut rule_said, running.as_ref());
                // A fan being measured stays with the measurement, whatever
                // the new plan says about it. It is let go of when the
                // calibration ends, and handed back then if nothing drives it.
                let mut rebuilt = Self::arm(
                    take_on(
                        self.machine,
                        &plan,
                        &mut driving,
                        bench.control(),
                        &mut unreturned,
                    ),
                    Some(&regulator),
                    running.as_ref(),
                );
                // And every fan carries on from where it is: a save
                // is not a start. Only here - after a wake or a rescan above,
                // every fan was with its board, and starting afresh is right;
                // one its hand-back could not reach starts afresh with them.
                rebuilt.carry_states_from(&regulator);
                regulator = rebuilt;
                announce(&plan, self.cycle_ms);
                self.board.set_unchecked(plan.unchecked());
                self.board
                    .set_uncheckable(uncheckable_named(&config, &inventory));
                self.board.set_awaiting_consent(plan.unconsented());
                self.board.set_unproven(plan.unproven());
            }

            // The processor's throttling point moved since the rule was
            // reckoned (ADR-0151): the rule by itself is reckoned again, and a
            // rule somebody set is held to the bounds of now. Not while it
            // holds outputs at full - it lets go by the thresholds it took
            // hold by, and the new ones are taken at the pass after that.
            if let Some(followed) = followed_rule(given.as_ref(), regulator.emergency_active()) {
                info!(
                    enter_celsius = followed.rule.enter_celsius,
                    basis = followed.basis.code(),
                    "the emergency rule follows the processor's throttling point"
                );
                given = Some(followed);
                running = Self::rule_for(given.as_ref(), &config);
                announce_rule(&mut rule_said, running.as_ref());
                if let Some(running) = &running {
                    regulator.set_emergency(running.rule.clone());
                }
            }

            // Before anything reads them - the custom sensors included, which
            // may be built on the processor's temperature. A source that is
            // not believed reaches the rule and the curves as one that went
            // stale (ADR-0081).
            let doubts = screen.screen(&mut readings, step);
            say_doubts(&doubts, &mut doubted);
            // After the hardware and before the curves: a curve that follows
            // a custom sensor reads this cycle's value of it (ADR-0022).
            custom.compute(&mut readings, step);
            // After the custom sensors, so that one a curve follows is checked
            // as well. A curve on a source not believed is blind, and says why
            // (ADR-0206).
            let outside = curves.screen(&mut readings);
            say_outside(&outside, &mut unbelieved);
            // After the range: a value taken away for it is a gap, and a gap
            // starts the ten minutes again.
            let frozen = still.watch(&readings, step);
            say_frozen(&frozen, &inventory, &mut standing);
            publish_frozen(self.board, &frozen, &mut frozen_published);
            regulator.doubting(
                doubts
                    .into_iter()
                    .map(|(source, _)| source)
                    .chain(outside.into_iter().map(|(source, _)| source)),
            );
            // A pump or the processor's fan that stands although it is driven
            // has every output run at full until it turns again (ADR-0255),
            // asked of the book every pass and so through every rebuild of
            // the regulator above. The book judged the pass before after it
            // published (`publish`): the reaction starts the pass after the
            // one that raised the alarm, and ends the pass after the one that
            // cleared it.
            regulator.set_stall_full(self.board.alarms().stall_full());
            // The graphics cards' and the drives' own rules, as the devices
            // stand this pass (ADR-0253): a drive's warning temperature
            // arrives with its health page, and a drive may come or go. Set
            // every pass and so through every rebuild above; a rule whose
            // device stays keeps its hold (`set_device_rules`).
            let given_devices = self.devices.given();
            announce_device_rules(&mut devices_said, &given_devices);
            regulator.set_device_rules(
                given_devices
                    .iter()
                    .map(|given| given.rule.clone())
                    .collect(),
            );
            let outcome = regulator.tick(&readings, step);
            // The rule in force, every other output at full for a standing
            // pump or processor fan, or the rule's sources gone for the grace
            // time with every other output handed back: each ends what is on
            // the bench (ADR-0223, ADR-0255,
            // decided on 2026-11-20).
            let turn = bench.step(
                self.machine,
                self.settings,
                &readings,
                (
                    Guard::of(
                        outcome.emergency,
                        regulator.stall_full(),
                        regulator.yielded(),
                    ),
                    step,
                ),
                Instant::now(),
            );
            let measuring = turn.applied();
            if let Turn::Released(control) | Turn::Proven(control) = &turn {
                let_go(self.machine, control, &plan, &mut driving, &mut unreturned);
            }
            // A chip proven on this machine is regulated without waiting for
            // its calibration and loses its mark - which the backend says when
            // it lists its outputs, so it is asked to list them again: a new
            // layout for the window, a new plan for the loop (ADR-0173).
            if matches!(turn, Turn::Proven(_)) {
                self.rescan.ask();
            }
            // What the plan no longer drives and could not be handed back when
            // it left: tried again every pass, at full meanwhile (ADR-0078).
            if !unreturned.is_empty() {
                hand_back_the_unplanned(
                    self.machine,
                    &plan,
                    &mut driving,
                    bench.control(),
                    &mut unreturned,
                );
            }
            // What was given up on after its writes kept failing and is not
            // with its firmware yet: the hand-back asked for again, at full
            // meanwhile (ADR-0223; ADR-0078).
            for (control, stands) in self.machine.lock().retry_undriveable() {
                say_retried(&control, stands, &mut driving);
            }

            let failed = self.apply(
                &outcome,
                bench.control(),
                cycle,
                (&mut applied, &mut unwritten, &mut unreturned),
                &mut driving,
            );
            // A write that keeps failing is given up on after the watchdog's
            // patience (ADR-0223).
            self.give_up_on(&failed, step, &mut failing, &mut driving);
            // Once when every control goes back to its firmware for want of a
            // source of the rule, once when they are taken over again
            // (ADR-0223).
            announce_yield(
                &mut yielded_before,
                yields(&regulator, &plan),
                given.as_ref().and_then(|given| given.rule.sources.first()),
            );

            let moved = self.publish(
                (&inventory, &readings, &config),
                (&outcome, &regulator, &devices_before),
                (&plan, &driving),
                measuring.as_ref(),
                step,
            );
            // After the frame, from the row it carries: what the log says of
            // the rule is what the status and the alarm say of it, counted
            // once (ADR-0139). Until 2026-10-12 this stood straight after the
            // regulator's pass and counted the plan's assignments, which
            // still names an output another program has taken.
            announce_emergency(
                &mut emergency_before,
                Hold::of(outcome.emergency_state == EmergencyState::Active, moved),
                moved,
            );
            // Each device's rule on its own line, naming its device
            // (ADR-0253) - and nothing for a gap in its reading through
            // which it stands (decided on 2026-11-21).
            announce_devices(
                &mut devices_before,
                (&outcome.devices, &outcome.standing),
                moved,
            );
            // The whole cycle in one line, at `debug` only (`logging.rs`): what
            // was read, what was decided and how long the pass took, the wait
            // that follows not included.
            debug!(
                cycle,
                took_us = began.elapsed().as_micros(),
                emergency = outcome.emergency,
                readings = %logging::ReadingsLine(&inventory, &readings),
                duties = %logging::DutiesLine(&outcome.decisions),
                "cycle"
            );

            // The rest of the cycle is spent here, and a stop ends it at once
            // rather than a second later. The timer ticks on its own schedule
            // whatever the pass took, so the period does not drift by the
            // length of the work (ADR-0060).
            if pace.tick(stopping) {
                break;
            }
        }

        // The stop that follows hands every control back, the one being
        // measured with them. What is left is to say so.
        bench.abandon("stopping");

        info!(cycles = cycle, "control loop stopped");
        cycle
    }

    /// Follows what the protocol left for the loop since the last pass:
    /// everything to the firmware and back, outputs asked back, and every
    /// output at full in a run that may not write (ADR-0223) - under the
    /// lock [`Regulating::read`] holds, before anything is read.
    fn follow_requests(&self, hardware: &mut machine::Machine) {
        // "Everything to the firmware", and the way back out of it
        // (ADR-0037). Acted on here, under the same lock and before
        // anything is read, so that no plan of this cycle can drive a fan
        // that was just handed over.
        let wanted = self.released.wanted();
        // These two are **Meldungen**, not Ereignisse (ADR-0063). They carry a
        // `code` and not `eventlog::TARGET`, which is exactly the difference:
        // the code keeps them in the ring buffer whatever the log level says,
        // so they reach the interface's event page, and they never reach the
        // Windows application log.
        //
        // Decided rather than left over. "Everything to the firmware" and the
        // way back are a deliberate act by whoever is sitting at the machine,
        // and they see it where they did it; the application log stays the
        // list of what an administrator has to know (ADR-0030). Should
        // that ever change, they become variants of `eventlog::Event` with
        // new numbers - the spent ones do not come back.
        if wanted != hardware.is_released() {
            if wanted {
                let (tried, failed) = hardware.release_all();
                warn!(
                    controls = tried,
                    failed,
                    code = "controls_released",
                    "every control was handed to the firmware on request"
                );
            } else {
                hardware.resume();
                info!(code = "controls_resumed", "the curves decide again");
            }
        }
        // Outputs somebody has asked back after a foreign write (ADR-0065).
        // Under the same lock and before the plan of this cycle runs, so an
        // output freed here is driven again on this pass rather than the next.
        // Nothing is written from here: clearing the state is all it takes,
        // and the plan below does the rest, exactly as after a wake.
        // Nothing else is needed: the loop stopped counting the output as
        // driven when the write was refused, so the plan takes it over again
        // from nothing, exactly as it would after a wake.
        for control in self.reclaim.take() {
            hardware.reclaim(&control);
        }
        // Every output at full without a saved state, asked for in a run
        // whose state file could not be read (ADR-0223). A notice and not
        // an event, as the release above: a deliberate act by whoever is at
        // the machine, who sees it where they did it - the state it answers
        // went to the application log at the start (`state_unreadable`).
        //
        // Not to an output that waits for a consent of its own (ADR-0252;
        // decided on 2026-11-20): which those are, the configuration says -
        // a pump, a speed sensor somebody paired -, and the machine cannot
        // read it.
        if self.board.take_all_full()
            && let Some((tried, failed)) = {
                let uncheckable =
                    waiting_for_consent(&self.settings.current(), hardware.inventory());
                hardware.all_full(&uncheckable)
            }
        {
            warn!(
                controls = tried,
                failed,
                code = "controls_full",
                "every control was run at full on request, without a saved state - they stay at \
                 full until the machine restarts"
            );
        }
    }

    /// Reads every backend, and hands over a fresh enumeration if the machine
    /// has woken or a rescan was asked for since the last cycle - with the
    /// code of the occasion, `machine_woke` or `rescanned`.
    ///
    /// The lock is held for this and nothing else. A loop that kept it across
    /// its whole run would make the suspend notification wait for it.
    ///
    /// `looked` is when the last pass copied what the sampled sources read.
    /// After a sleep the time since then, less the one cycle in which a
    /// source was due to read again, is time nobody could read in, and the
    /// sources are told so before anything is copied (`Sampling::slept`).
    ///
    /// With a wake or a rescan, `still_taken` is what its hand-back left
    /// taken over (`Machine::take_still_taken`), taken under the same lock
    /// as the enumeration. Untouched otherwise: with the other two occasions
    /// nothing was handed back.
    fn read(
        &self,
        readings: &mut Readings,
        unread: &mut logging::Faults<String>,
        (seen, looked): (&mut u64, &mut Option<Instant>),
        still_taken: &mut BTreeSet<ControlId>,
    ) -> Option<(Inventory, Afresh)> {
        let mut hardware = self.machine.lock();
        self.follow_requests(&mut hardware);
        // Handed back here and enumerated in `begin_cycle`, a moment later:
        // the fans are with their boards for no longer than that (ADR-0027).
        let rescanning = self.rescan.take();
        if rescanning {
            let (tried, failed) = hardware.rescan();
            info!(
                controls = tried,
                failed, "a rescan was asked for - every control handed back first"
            );
        }
        // Before `begin_cycle`, which catches up with a wake and forgets it.
        // Asked on every pass and not only on the one the wake is caught up
        // on: the loop's timer is due the moment the machine runs again, and
        // Windows says it has woken only later - on the test machine the
        // first pass after four minutes asleep ran before the resume was
        // handled, and took every sampled reading for lost (seen on
        // 2026-10-19).
        let slept = hardware.slept() || self.machine.slept_unannounced();
        let afresh = hardware.begin_cycle();
        // A chip that was busy when it was last asked, asked again now and
        // then. Not in the same pass as a wake or a rescan: those
        // have just asked every one.
        let answered = afresh
            .is_none()
            .then(|| hardware.enumerate_late(Instant::now()))
            .flatten();
        let mut problems = hardware.read(readings);
        let driven = afresh.is_some().then(|| hardware.inventory().clone());
        if driven.is_some() {
            *still_taken = hardware.take_still_taken();
        }
        drop(hardware);

        // Outside the lock, because none of it touches hardware: the sampler
        // threads did that, and this only copies what they last said. A value
        // nobody has refreshed for three intervals arrives stale, which is how
        // a device that stopped answering reaches the error behaviour of
        // ADR-0025 (ADR-0060).
        //
        // A sleep is not such a time: no source had a pass to make, so none
        // missed one. Without this the first pass after a wake judged every
        // sampled reading by the clock, which ran on through the sleep - the
        // curves on the processor's temperature went blind and handed their
        // fans back, and the emergency rule reported its source lost, an
        // error in the Windows event log on every wake. A source that does
        // not read after the wake is still stale once its time awake reaches
        // the patience.
        let now = Instant::now();
        if let Some(before) = looked.replace(now)
            && slept
        {
            let cycle = Duration::from_millis(u64::from(self.cycle_ms));
            self.sampling.slept(
                now,
                now.saturating_duration_since(before).saturating_sub(cycle),
            );
        }
        let mut stuck = Vec::new();
        let reports = self.sampling.collect(readings, now);
        let patience = self.sampling.patience();
        for word in heard(reports, patience, unread, &mut problems, &mut stuck) {
            word.say();
        }

        // A bus another program holds is a state of its own and said as one,
        // not only as the line below (ADR-0083): a mainboard whose values
        // stopped and whose fans are not taken over has a reason a person can
        // act on - end the other process.
        self.board.set_busy(
            problems
                .iter()
                .filter(|(_, error)| matches!(error, BackendError::Busy(_)))
                .map(|(prefix, _)| prefix.clone())
                .collect(),
        );
        for (prefix, error) in &problems {
            if unread.failed(prefix.clone(), error.to_string()) {
                warn!(backend = prefix, problem = %error, "backend could not be read");
            } else {
                debug!(backend = prefix, problem = %error, "backend still cannot be read");
            }
        }
        for prefix in back(unread, &problems, &stuck) {
            info!(backend = prefix.as_str(), "backend can be read again");
        }
        say_found_locks(hwcockpit_hw::motherboard::bus_lock::found_rather_than_created());
        let generation = self.sampling.generation();
        let moved = generation != *seen;
        *seen = generation;

        // A drive may have come or gone with the enumeration, and then a
        // place was handed out that nothing has written down yet. The drives
        // and the network interfaces are read on sampler threads (ADR-0060),
        // so their enumeration - after a wake, a rescan, or a disk that came
        // or went - arrives as a changed generation, and that is a reason to
        // write too: before 2026-10-21 only the pass of the wake or the
        // rescan wrote, and that ran before the drives had looked again.
        if places_due(afresh.is_some(), moved, || self.anchored.handed_over()) {
            write_down_places(self.anchored);
        }
        // The sources that read on their own re-enumerate too, and they do it
        // on their threads: a wake means probing buses, which is precisely
        // what must not happen where somebody is waiting for it. Their new
        // inventory arrives a pass or two later as a changed generation, and
        // takes the same road as any other change.
        if driven.is_some() {
            self.sampling.rescan();
        }

        if let Some(driven) = driven {
            // Both at once are one enumeration, named after the one somebody
            // asked for.
            let occasion = if rescanning {
                Afresh::Rescanned
            } else {
                Afresh::Woke
            };
            return Some((merged(&driven, self.sampling), occasion));
        }
        if let Some(driven) = answered {
            return Some((merged(&driven, self.sampling), Afresh::Answered));
        }
        // A source that was slow to start, or a device that came or went
        // while the service ran. Nothing was handed back for it - nothing had
        // to be, because these sources drive nothing - but the plan was built
        // for a different list of sensors.
        moved.then(|| {
            let driven = self.machine.lock().inventory().clone();
            (merged(&driven, self.sampling), Afresh::SensorsChanged)
        })
    }

    /// Writes what the regulator decided, and says when a duty changed.
    ///
    /// The control being measured is skipped: the calibration has already
    /// given it its duty this cycle.
    ///
    /// **Nothing at all while everything is with the firmware on request**
    /// (`controls.release_all`, ADR-0037). The regulator goes on deciding
    /// through a release - the plan is not made afresh for it, so that a
    /// resume carries on where the curves are - but none of it is for an
    /// output: `Machine::write` refuses every write then. Until 2026-10-12
    /// the loop tried all the same, a refused write per control and pass,
    /// and wrote the first of each into the log as "could not apply the
    /// duty" - a warning about exactly what had been asked for. And a
    /// decision to hand a control back, for a reading that went missing
    /// meanwhile, went through `Machine::restore`, which gives up the claim
    /// that a release only pauses - on a control that was with its board
    /// already.
    ///
    /// Making the plan afresh for a release, with nothing assigned, was the
    /// other way to stop the writing, and is not taken: a plan that names no
    /// control hands back every one that is driven, through that same
    /// `restore`, and "paused, not given up" (`Machine::release_all`) would
    /// have become "given up".
    ///
    /// Answers the controls whose write failed this pass for a reason that
    /// does not pass by itself, for [`Regulating::give_up_on`] to count
    /// (ADR-0223): not a sleep or a wake, not a loop recovering from a
    /// stall, not a bus another program holds - which has its own alarm
    /// (ADR-0220) and gives the output back to the curves the
    /// moment it is free.
    pub(crate) fn apply(
        &self,
        outcome: &hwcockpit_engine::regulation::Outcome,
        on_bench: Option<&ControlId>,
        cycle: u64,
        (applied, unwritten, unreturned): (
            &mut HashMap<ControlId, Said>,
            &mut logging::Faults<ControlId>,
            &mut logging::Faults<ControlId>,
        ),
        driving: &mut HashSet<ControlId>,
    ) -> Vec<(ControlId, String)> {
        let mut failed = Vec::new();
        // The fact as the machine holds it, not the wish: the wish was
        // followed at the top of this pass (`read`), under the same lock.
        if self.machine.lock().is_released() {
            // So that the first duty after a resume is said again: what the
            // log last said of a control is not what it has now.
            applied.clear();
            return failed;
        }
        let mut writes: Vec<(ControlId, Duty)> = Vec::with_capacity(outcome.decisions.len());
        // Asked of the machine only on a pass that has a source lost: the
        // one pass a backend's word on its hand-back matters (ADR-0223).
        let unregulated = if outcome
            .decisions
            .iter()
            .any(|decision| decision.reason == Reason::SourceLost)
        {
            without_firmware_automatic(self.machine.lock().inventory())
        } else {
            Vec::new()
        };
        for decision in &outcome.decisions {
            // The fan on the bench has had its duty, or is being watched while
            // its board has it (a proof run, ADR-0173). The regulator keeps
            // deciding for it, so its curve resumes where it would be now.
            if on_bench == Some(&decision.control) {
                continue;
            }
            // Without a reading and meant for the board (ADR-0025):
            // handed back once, and left alone until it has a duty again.
            // With its firmware for want of a source of the rule likewise
            // (ADR-0223) - but an output with no firmware automatic to
            // go back to runs at full instead (`given_for_a_lost_source`).
            let Some(duty) = given_for_a_lost_source(decision, &unregulated) else {
                if applied.remove(&decision.control).is_some() {
                    info!(
                        cycle,
                        control = decision.control.as_str(),
                        reason = decision.reason.code(),
                        "decision"
                    );
                }
                // Until the board has it, it stays driven and runs at full,
                // and the next pass tries again (ADR-0078).
                if driving.contains(&decision.control) {
                    hand_back(self.machine, &decision.control, driving, unreturned);
                }
                continue;
            };
            // Only when it changes, and only as much as a person reading the
            // log would call a change (`Said`). A line per control per second
            // would bury everything else in the log within a minute, and a
            // duty that stayed the same is not news.
            let said = Said::of(duty, decision.reason.code());
            if applied.get(&decision.control) != Some(&said) {
                info!(
                    cycle,
                    control = decision.control.as_str(),
                    duty = format!("{:.1}", duty.percent()),
                    reason = decision.reason.code(),
                    "decision"
                );
                applied.insert(decision.control.clone(), said);
            }
            // A write takes a control that was handed back over again: it
            // saves what the board left and sets manual mode first
            // (`restore.rs`, `Driver::write`).
            writes.push((decision.control.clone(), duty));
        }
        // Every duty of the pass at once, under one hold of the machine: a
        // chip behind an EC window takes them in one request rather than one
        // per fan, and holds the bus a tenth of a second whatever their
        // number (ADR-0199).
        let answers = self.machine.lock().write_all(&writes);
        for ((control, duty), answer) in writes.iter().zip(answers) {
            let duty = *duty;
            match answer {
                Ok(()) => {
                    driving.insert(control.clone());
                    // A reading came back before the board took it: the curve
                    // has it again, and the hand-back is no longer owed.
                    unreturned.worked(control);
                    // Said once it works again, with the duty it now has: a
                    // control that stayed unwritten for a while must not
                    // come back without a word.
                    if unwritten.worked(control) {
                        info!(
                            control = control.as_str(),
                            duty = format!("{:.1}", duty.percent()),
                            "the duty can be applied again"
                        );
                    }
                }
                // Somebody else is writing to it. `Machine` has already
                // handed it to its firmware and will refuse every further
                // write, so the one thing left here is to stop counting it as
                // driven - otherwise the stop would try to hand back an output
                // that is not the service's any more (ADR-0065). The event was
                // written where it was noticed; this is not a second report of
                // it.
                Err(DriveError::Displaced(_)) => {
                    driving.remove(control);
                    applied.remove(control);
                    unwritten.worked(control);
                }
                // Given up on after its writes kept failing (ADR-0223):
                // with its firmware, or at full while that is refused, until
                // somebody takes it back. Said when it was given up on; the
                // refusal is the state, not a new failure. It stays counted
                // as driven until its firmware has it (`say_retried`).
                Err(DriveError::Undriveable(_)) => {
                    applied.remove(control);
                    unwritten.worked(control);
                }
                // Woken between this pass's read and its writes: the next pass
                // looks at the chip first and writes then. One pass
                // on every ordinary wake, and nothing anybody needs a line
                // about.
                Err(DriveError::Waking) => {}
                // A pass that decided after the suspend had handed every
                // control back: refused, and rightly - the machine is going
                // to sleep. Said at `info`, not counted as a control that
                // cannot be written: it is one pass on every ordinary sleep.
                Err(DriveError::Suspending) => {
                    info!(
                        control = control.as_str(),
                        "the duty is not applied - the machine is going to sleep"
                    );
                }
                // A control that cannot be written is not a reason to stop
                // regulating the others (F-046). Warned about when it starts
                // and when the reason changes; every cycle in between only at
                // `debug`, or one control would fill the file.
                Err(error) => {
                    if counts_towards_giving_up(&error) {
                        failed.push((control.clone(), error.to_string()));
                    }
                    if unwritten.failed(control.clone(), error.to_string()) {
                        warn!(
                            control = control.as_str(),
                            problem = %error,
                            "could not apply the duty"
                        );
                    } else {
                        debug!(
                            control = control.as_str(),
                            problem = %error,
                            "still cannot apply the duty"
                        );
                    }
                }
            }
        }
        failed
    }

    /// Counts this pass's failed writes against the watchdog's patience and
    /// gives up on every control whose writes have failed for longer
    /// (ADR-0223): it goes back to its firmware, or runs at
    /// full where that is refused too (ADR-0078), and is not driven again
    /// until somebody takes it back.
    ///
    /// `failed` is what [`Regulating::apply`] answered. A control that wrote
    /// this pass, or was not written at all, starts from nought again.
    ///
    /// Said once per control, as the event `control_undriveable` - written to
    /// the Windows event log whatever the setting says (`eventlog::ALWAYS`) -
    /// with where it stands now; the alarm of that name, which the window
    /// turns into a notification, is raised from the frame's row (`alarms`).
    pub(crate) fn give_up_on(
        &self,
        failed: &[(ControlId, String)],
        step: Step,
        failing: &mut Failing,
        driving: &mut HashSet<ControlId>,
    ) {
        let due = failing.count(failed, step.watched(), self.bus_patience_s());
        for (control, problem) in due {
            let Some(stands) = self.machine.lock().give_up(&control) else {
                // The suspend or the wake has it just now; asked again on
                // the next pass that fails.
                continue;
            };
            failing.given_up(&control);
            if stands == Undriveable::WithFirmware {
                driving.remove(&control);
            }
            report!(
                Event::ControlUndriveable,
                control = control.as_str(),
                problem = problem.as_str(),
                stands = stands.code(),
                "the writes to an output kept failing - it is given up on and not driven until it \
                 is taken back"
            );
        }
    }

    /// Hands one cycle to the history and to whoever is watching, and to the
    /// alarms (ADR-0105).
    ///
    /// One moment for all three: a chart appends live frames to a piece of
    /// history, and the two have to sit on the same time base - and an alarm
    /// raised by this pass says it began at the moment its frame shows.
    ///
    /// Answers how many outputs the emergency rule moved in the row
    /// it published ([`moved_by_the_rule`]) - the one count the status, the
    /// alarm and the log's line are all read from (ADR-0139).
    ///
    /// `said` is how each device's rule held as the log last said it
    /// ([`announce_devices`]): a rule that stands through a gap in its
    /// reading is still the emergency it was before the gap
    /// ([`device_holds`]; decided on 2026-11-21).
    fn publish(
        &self,
        (inventory, readings, config): (&Inventory, &Readings, &hwcockpit_config::Config),
        (outcome, regulator, said): (
            &hwcockpit_engine::regulation::Outcome,
            &Regulator,
            &[(SensorId, Hold)],
        ),
        (plan, driving): (&Plan, &HashSet<ControlId>),
        measuring: Option<&(ControlId, Duty, &'static str)>,
        step: Step,
    ) -> usize {
        // The moment the history took, not the clock's: after the clock was
        // set back the two differ, and a frame stamped before the history's
        // last moment would be drawn behind it.
        let at = self.history.record(ipc::now_ms(), inventory, readings);
        // One look at the lock for both uses: the frame marks these outputs
        // as with their board, and the protocol reads the list off the board
        // so a client never has to take the lock itself (ADR-0065).
        //
        // And whether everything is with the firmware on request (ADR-0037) -
        // the fact as the machine holds it, not the wish: the wish is followed
        // at the top of the next pass (`read`).
        //
        // And what was given up on after its writes kept failing (ADR-0223),
        // and whether a run that may not write had every output run at
        // full on request (C2).
        //
        // And which of the outputs another program wrote to that program was
        // left with, its hand-back refused (ADR-0272).
        let (displaced, left, released, undriveable, (all_full, ran_at_full), unreadable) = {
            let hardware = self.machine.lock();
            (
                hardware.displaced(),
                hardware.left_with_another(),
                hardware.is_released(),
                hardware.undriveable(),
                (hardware.is_all_full(), hardware.ran_at_full()),
                hardware.unreadable(),
            )
        };
        self.board.set_undriveable(
            undriveable
                .iter()
                .map(|(control, _)| control.as_str().to_owned())
                .collect(),
            all_full,
        );
        let applied = duties(inventory, outcome, measuring, &displaced);
        // While everything is handed over, no output has what the regulator
        // decided: every write is refused (`Machine::write`), and the plan is
        // not made afresh for a release, so the regulator goes on deciding.
        // Until 2026-10-12 the row showed those decisions all the same - a
        // curve's duty at a fan the BIOS had, and under the emergency rule
        // `emergency` at 100 % - and the status went on saying `regulating`.
        // Found building ADR-0139, whose sixth point is this case: the
        // emergency ends the moment everything is handed over.
        let applied = if released {
            handed_over(applied)
        } else {
            applied
        };
        let applied = marked_undriveable(inventory, applied, &undriveable);
        let applied = if all_full {
            at_full_on_request(inventory, applied, &ran_at_full)
        } else {
            applied
        };
        // Last, over a row that still says `foreign`: where the hand-back
        // after the foreign write did not go through, the frame and the alarm
        // must not claim it did (ADR-0272).
        let applied = left_with_another(inventory, applied, &left);
        let yielded = yields(regulator, plan);
        // Beside the row and read against it: only a control the row says is
        // following its curve has a held temperature to show (ADR-0120).
        let held = held_temperatures(inventory, regulator, &applied);
        // Whether the rule moves anything, decided here and nowhere else
        // (ADR-0139): the alarm, the status and the log are handed this
        // number, and every program reads the status.
        let moved = moved_by_the_rule(&applied);
        // From the row the frame carries, so that an alarm and the card at the
        // fan are read from the same duty and the same reason.
        let watch = alarms::watch_of(
            config,
            inventory,
            readings,
            &applied,
            (
                outcome.emergency_state,
                moved,
                self.emergency
                    .as_ref()
                    .and_then(|given| given.rule.sources.first()),
            ),
        )
        // The bus another program holds while an output of its source is
        // taken over (ADR-0220): busy as `read` published it, and
        // an alarm once that has lasted the watchdog's patience.
        .holding_up(held_up(&self.board.busy(), driving), self.bus_patience_s())
        // A run whose state file could not be read, for as long as it runs
        // (ADR-0223).
        .unreadable(unreadable)
        // The devices' own rules, each an alarm of its own that names its
        // device while it moves something (ADR-0253), and kept as it stands
        // through a gap in the device's reading (decided on 2026-11-21).
        .devices(
            regulator
                .device_rules()
                .map(|rule| {
                    let stand = if outcome.devices.contains(&rule.source) {
                        alarms::DeviceStand::Holds
                    } else if outcome.standing.contains(&rule.source) {
                        alarms::DeviceStand::Stands
                    } else {
                        alarms::DeviceStand::Free
                    };
                    (rule.source.as_str().to_owned(), stand)
                })
                .collect(),
        );
        // How each device's rule holds this pass, a rule standing through a
        // gap as it held before it (decided on 2026-11-21): the status names
        // those, and there is an emergency while one of them stands that
        // moved outputs before its gap, although nothing is moved for it in
        // this pass.
        let devices = device_holds(said, (&outcome.devices, &outcome.standing), moved);
        let bridged = devices
            .iter()
            .any(|(source, hold)| *hold == Hold::Outputs && outcome.standing.contains(source));
        self.board.set_cycle(
            at,
            readings.clone(),
            applied,
            held,
            // Not while everything is handed over, whatever the plan still
            // names: nothing is regulated then (`ipc.md`,
            // `controls.release_all`). Nor while every output is with its
            // firmware for want of a source of the rule (ADR-0223).
            !released && !yielded && !plan.assignments.is_empty(),
            (
                holding(inventory, plan, self.unarmed(), (released, yielded)),
                displaced
                    .iter()
                    .map(|control| control.as_str().to_owned())
                    .collect(),
            ),
        );
        self.board.set_emergency(
            outcome.emergency_state,
            regulator
                .device_rules()
                .filter(|rule| devices.iter().any(|(source, _)| *source == rule.source))
                .map(|rule| rule.source.as_str().to_owned())
                .collect(),
            (moved, bridged),
        );
        // After the frame: a client that reads the status the moment an alarm
        // is raised finds the frame that raised it already published. What it
        // raises for a pump or the processor's fan reaches the regulator in
        // the next pass, before it decides (ADR-0255; `run`).
        for change in self.board.alarms().observe(&watch, step.watched(), at) {
            alarms::say(&change);
        }
        moved
    }
}

impl Regulating<'_> {
    /// How long a bus held while outputs of its source are taken over may
    /// last before it is an alarm, in seconds: the watchdog's patience
    /// (ADR-0220; `watchdog::patience_for`).
    fn bus_patience_s(&self) -> f32 {
        let cycle = Duration::from_millis(u64::from(self.cycle_ms));
        #[expect(
            clippy::cast_precision_loss,
            reason = "a count of cycles, a handful to some hundreds"
        )]
        let looks = watchdog::patience_for(cycle) as f32;
        looks * cycle.as_secs_f32()
    }

    /// The plan for this configuration - or, without an emergency rule, one
    /// that takes nothing over (ADR-0020). Every control it would have
    /// driven stays with its hardware, or goes back to it.
    fn plan(&self, config: &hwcockpit_config::Config, inventory: &Inventory) -> Plan {
        let mut plan = hwcockpit_engine::plan(config, inventory);
        // Three reasons to drive nothing, and they read the same from here:
        // no emergency rule to arm the loop (ADR-0020), a safeguard that
        // did not start (ADR-0082), or somebody has asked for hands off
        // (ADR-0037). All leave every control with its board rather than
        // pretending there was nothing to drive.
        if self.unarmed().is_some() || self.released.wanted() {
            let unarmed: Vec<ControlId> = plan
                .assignments
                .drain(..)
                .map(|assignment| assignment.control)
                .collect();
            plan.released.extend(unarmed);
        }
        plan
    }

    /// The emergency rule as it runs under `config`: with what the section
    /// `safety` sets, or as the machine gives it (ADR-0142) - `given`, as the
    /// processor stands now (ADR-0151). `None` where the rule has no source.
    fn rule_for(
        given: Option<&crate::emergency::Given>,
        config: &hwcockpit_config::Config,
    ) -> Option<InForce> {
        given.map(|given| crate::emergency::in_force(given, &config.safety))
    }

    /// Why this loop may take nothing over, or `None` when it may - a state
    /// file that could not be read among the reasons, as the machine holds
    /// it (ADR-0223, C).
    fn unarmed(&self) -> Option<&'static str> {
        or_unreadable(
            unarmed(self.secured, self.guarded, self.emergency.is_some()),
            !self.machine.lock().unreadable(),
        )
    }

    /// Arms a loop built afresh, and carries on where `previous` stood.
    ///
    /// Every time, not once: the loop is rebuilt for every new
    /// configuration and after every wake-up, and a rule set only on the
    /// first would be gone by the second. And an emergency in force - or on
    /// its way - stays so: a saved curve must not let the fans go at the
    /// worst moment (ADR-0020).
    ///
    /// `running` is the rule with the thresholds this configuration gives it
    /// ([`Regulating::rule_for`]): the machine's own, or what somebody set
    /// (ADR-0142).
    fn arm(
        mut regulator: Regulator,
        previous: Option<&Regulator>,
        running: Option<&InForce>,
    ) -> Regulator {
        if let Some(running) = running {
            regulator.set_emergency(running.rule.clone());
            regulator.set_source_grace(running.lost_grace_s);
        }
        if let Some(previous) = previous {
            regulator.carry_emergency_from(previous);
        }
        regulator
    }
}

/// The rule by itself the loop is to take this pass, or nothing (ADR-0151):
/// `given` reckoned again from the processor's throttling point of now,
/// where that has moved since `given` was reckoned - and nothing while the
/// rule holds outputs at full, which lets go by the thresholds it took hold
/// by and takes the new ones at the pass after.
fn followed_rule(
    given: Option<&crate::emergency::Given>,
    holding: bool,
) -> Option<crate::emergency::Given> {
    if holding {
        return None;
    }
    let given = given?;
    let now = given.now();
    (now.count() != given.count()).then_some(now)
}

/// The custom sensors of `config` over `hardware` (ADR-0022), carrying on
/// the averages `previous` had gathered.
///
/// Each one that cannot be computed is said, with why - once per build, which
/// is once per saved configuration or wake-up, not once per cycle.
/// The span every line of one pass is said in, `cycle{n=...}`, so
/// that what one pass logged can be told from the next.
///
/// At `warn` and not `info`: a span below the log file's level is not
/// recorded at all, and the file keeps from `warn` by default
/// (`logging::file_directives`), so the very lines it keeps would carry no
/// pass. One span a cycle costs nothing worth weighing.
pub(crate) fn cycle_span(n: u64) -> tracing::Span {
    tracing::warn_span!("cycle", n)
}

fn custom_sensors(
    config: &hwcockpit_config::Config,
    hardware: &Inventory,
    previous: CustomSensors,
) -> CustomSensors {
    let mut custom = CustomSensors::build(config, hardware);
    custom.carry_from(previous);
    for (sensor, why) in custom.unreadable() {
        warn!(
            sensor = sensor.as_str(),
            problem = %why,
            "custom sensor cannot be computed"
        );
    }
    custom
}

/// The duty of every control of the layout, in its order, for the frame.
///
/// Every one, not only those a plan drives: a client reads the duties by
/// position, and a list of the driven ones would put a value on the wrong fan
/// as soon as one before it is not driven (ADR-0025). A control nothing
/// drives, or one handed back for want of a reading, is with its hardware,
/// and what the board makes of it HardwareCockpit does not know: `null`.
pub(crate) fn duties(
    inventory: &Inventory,
    outcome: &hwcockpit_engine::regulation::Outcome,
    measuring: Option<&(ControlId, Duty, &'static str)>,
    displaced: &[ControlId],
) -> Vec<(Option<f32>, String)> {
    let unregulated = without_firmware_automatic(inventory);
    inventory
        .controls
        .iter()
        .map(|control| {
            // Outranks everything below, including the curve that still has an
            // opinion about it: the regulator keeps deciding for an output it
            // no longer drives, and a frame that showed the curve's number
            // would say this fan is following it. It is not - it is with its
            // board, because another program wrote to it (ADR-0065).
            if displaced.contains(&control.id) {
                return (None, "foreign".to_owned());
            }
            // What the fan is given, not what its curve would have given it:
            // a chart must show the ramp that is happening.
            if let Some((_, duty, reason)) =
                measuring.filter(|(measured, _, _)| *measured == control.id)
            {
                return (Some(duty.percent()), (*reason).to_owned());
            }
            outcome
                .decisions
                .iter()
                .find(|decision| decision.control == control.id)
                .map_or_else(
                    || (None, "hardware".to_owned()),
                    |decision| {
                        (
                            given_for_a_lost_source(decision, &unregulated).map(Duty::percent),
                            decision.reason.code().to_owned(),
                        )
                    },
                )
        })
        .collect()
}

/// The row of a frame while everything is handed to the firmware on request
/// (ADR-0037): every output is with its hardware, whatever the regulator
/// decided for it.
///
/// A release does not make the plan afresh - it pauses the claim and refuses
/// every write (`Machine::release_all`, `Machine::write`) - so the regulator
/// keeps deciding, and [`duties`] would show those decisions at fans that do
/// not have them. This is what the frame carries instead.
///
/// One reason is kept: `foreign`. An output another program wrote to is with
/// its firmware for that reason and stays so after regulation is resumed,
/// until somebody takes it back (ADR-0065); its alarm and its band are read
/// from this row.
pub(crate) fn handed_over(applied: Vec<(Option<f32>, String)>) -> Vec<(Option<f32>, String)> {
    applied
        .into_iter()
        .map(|(duty, reason)| {
            if reason == "foreign" {
                (duty, reason)
            } else {
                (None, "hardware".to_owned())
            }
        })
        .collect()
}

/// The row of a frame with every output given up on after its writes kept
/// failing marked as such (ADR-0223): the reason `undriveable`, without a
/// duty while its firmware has it, at 100 while it runs at full for a
/// refused hand-back - and `undriveable_unreached` without a duty while
/// nothing reached it: neither its hand-back is confirmed nor does it run at
/// full (`Undriveable::Unreached`; [`UNDRIVEABLE_UNREACHED`]).
///
/// Over every other reason but `foreign`, which an output another program
/// wrote to keeps: the regulator goes on deciding for an output given up
/// on, as it does for one another program has, and a frame that showed its
/// curve's duty would say this fan follows it. Through a release as well:
/// the state holds until somebody takes the output back, as `foreign` does.
pub(crate) fn marked_undriveable(
    inventory: &Inventory,
    applied: Vec<(Option<f32>, String)>,
    undriveable: &[(ControlId, Undriveable)],
) -> Vec<(Option<f32>, String)> {
    if undriveable.is_empty() {
        return applied;
    }
    inventory
        .controls
        .iter()
        .zip(applied)
        .map(|(control, (duty, reason))| {
            let stands = undriveable
                .iter()
                .find(|(given_up, _)| *given_up == control.id)
                .map(|(_, stands)| *stands);
            match stands {
                Some(_) if reason == "foreign" => (duty, reason),
                Some(Undriveable::AtFull) => (Some(Duty::FULL.percent()), UNDRIVEABLE.to_owned()),
                Some(Undriveable::WithFirmware) => (None, UNDRIVEABLE.to_owned()),
                Some(Undriveable::Unreached) => (None, UNDRIVEABLE_UNREACHED.to_owned()),
                None => (duty, reason),
            }
        })
        .collect()
}

/// The row of a frame once every output was run at full on request in a run
/// whose state file could not be read (ADR-0223): 100 with the reason
/// `all_full` for every output `Machine::all_full` wrote to - `ran`, a
/// writable one that waits neither for consent, nor for its device's proof
/// run, nor for a consent of its own (ADR-0252), and that no other program
/// writes to (ADR-0272).
///
/// Without this the row said what the plan says of a run that may not
/// write, nothing assigned and so `hardware`, at fans that run at full until
/// the machine restarts. Read off what was written, not worked out again
/// from the descriptors: whether an output waits for a consent of its own is
/// the configuration's, which may have changed since. An output another
/// program wrote to keeps its row, which [`left_with_another`] reads after.
pub(crate) fn at_full_on_request(
    inventory: &Inventory,
    applied: Vec<(Option<f32>, String)>,
    ran: &[ControlId],
) -> Vec<(Option<f32>, String)> {
    inventory
        .controls
        .iter()
        .zip(applied)
        .map(|(control, row)| {
            if ran.contains(&control.id) && row.1 != "foreign" {
                (Some(Duty::FULL.percent()), ALL_FULL.to_owned())
            } else {
                row
            }
        })
        .collect()
}

/// The outputs that wait for a consent of their own (ADR-0252) among every
/// output `inventory` offers, as `config` makes them: a pump, or an output
/// with neither a speed sensor of the chip's nor a paired one, of a chip of
/// an unproven family with no proof on this board and no consent to it
/// (`hwcockpit_engine::plan::uncheckable`). One the planner would hold back
/// for an earlier reason - not writable, waiting for its chip's consent
/// behind an EC window or for its device's proof run - is not among them:
/// one reason, the first, as the planner names it (`assign` in
/// `crates/hwcockpit-engine/src/plan.rs`).
///
/// Every output, with a curve or without: the plan's own list
/// (`Plan::uncheckable`) names only those the profile would drive, since the
/// planner asks the question when it assigns a curve. This list is the one
/// for every use (decided on 2026-11-21): full speed on request leaves them
/// out (decided on 2026-11-20; `Machine::all_full`), the status names them
/// in `uncheckable` - and with it `controls.consent` accepts a consent to
/// each, and the calibration and the identification refuse each with
/// `uncheckable` (`Board::waits_for_consent`) -, so that a pump without a
/// curve on a chip nobody has checked is asked about and not measured
/// without its consent.
pub(crate) fn waiting_for_consent(
    config: &hwcockpit_config::Config,
    inventory: &Inventory,
) -> Vec<ControlId> {
    inventory
        .controls
        .iter()
        .filter(|control| control.writable && !control.consent_first && !control.prove_first)
        .filter(|control| hwcockpit_engine::plan::uncheckable(config, control))
        .map(|control| control.id.clone())
        .collect()
}

/// The status's `uncheckable`: [`waiting_for_consent`], in the words of the
/// protocol.
fn uncheckable_named(config: &hwcockpit_config::Config, inventory: &Inventory) -> Vec<String> {
    waiting_for_consent(config, inventory)
        .iter()
        .map(|control| control.as_str().to_owned())
        .collect()
}

/// The reason a frame gives an output run at full on request without a
/// saved state (ADR-0223).
pub(crate) const ALL_FULL: &str = "all_full";

/// The row of a frame with every output another program was left with
/// marked as such (ADR-0272): `foreign_unreturned` in place of `foreign`,
/// without a duty - whatever the other program gives it, HardwareCockpit does not
/// know.
///
/// The last of the changes to the row, and over a row that still says
/// `foreign` and no other: the changes before it keep that reason
/// ([`handed_over`], [`marked_undriveable`]), and an output run at full on
/// request has the reason of that instead ([`at_full_on_request`]).
pub(crate) fn left_with_another(
    inventory: &Inventory,
    applied: Vec<(Option<f32>, String)>,
    left: &[ControlId],
) -> Vec<(Option<f32>, String)> {
    if left.is_empty() {
        return applied;
    }
    inventory
        .controls
        .iter()
        .zip(applied)
        .map(|(control, (duty, reason))| {
            if reason == "foreign" && left.contains(&control.id) {
                (duty, FOREIGN_UNRETURNED.to_owned())
            } else {
                (duty, reason)
            }
        })
        .collect()
}

/// The reason a frame gives an output another program wrote to whose
/// hand-back after that write did not go through (ADR-0272): not with its
/// firmware, the other program alone drives it, and HardwareCockpit writes nothing
/// to it. The way back is `controls.reclaim`, as for `foreign`.
pub(crate) const FOREIGN_UNRETURNED: &str = "foreign_unreturned";

/// The reason a frame gives an output given up on after its writes kept
/// failing (ADR-0223), which the window words "nicht steuerbar".
pub(crate) const UNDRIVEABLE: &str = "undriveable";

/// The reason a frame gives an output given up on that nothing reached
/// (`Undriveable::Unreached`, ADR-0223's own word): neither its hand-back is
/// confirmed - a graphics card's cooler whose card has not reported the
/// policy it was found with (decided on 2026-11-18) - nor does it run at
/// full - a chip that refused both. Without a duty: where it stands is
/// whatever it was last given.
///
/// A reason and not a field beside `undriveable`, as `foreign_unreturned`
/// beside `foreign` (ADR-0272): the frame's row holds a duty and a reason
/// per output and the window, the command line and the alarm book read the
/// same row, each with its own words; `undriveable` without a duty said
/// "handed back" of both (found on 2026-11-20). The alarm
/// `control_undriveable` stands for either.
pub(crate) const UNDRIVEABLE_UNREACHED: &str = "undriveable_unreached";

/// The temperature each control's curve is holding and the sensor it was
/// read from, per control of the layout and in its order (ADR-0120) - beside
/// `applied`, the row [`duties`] made for the same cycle.
///
/// Only for a control that row says is following its curve. The loop keeps
/// asking a curve whose control is somewhere else - with a calibration, with
/// another program (ADR-0065), in its error behaviour - and under the
/// emergency rule it does not ask at all, so what the curve holds then says
/// nothing about the duty the frame shows. During the grace period of a
/// missing reading the row still says `curve`, and the held temperature is
/// exactly what the duty being held was read off.
///
/// Only a curve with a hysteresis holds one (`Curve::held_temperature`), and
/// the frame names it in every cycle, also where it is the reading
/// (ADR-0124).
pub(crate) fn held_temperatures(
    inventory: &Inventory,
    regulator: &Regulator,
    applied: &[(Option<f32>, String)],
) -> Vec<Option<(SensorId, f32)>> {
    let following = Reason::Curve.code();
    inventory
        .controls
        .iter()
        .zip(applied)
        .map(|(control, (_, reason))| {
            if reason != following {
                return None;
            }
            regulator
                .held_temperature(&control.id)
                .map(|(source, celsius)| (source.clone(), celsius))
        })
        .collect()
}

/// Takes on a plan, handing back whatever it no longer drives.
///
/// The hand-back happens here rather than at the next stop, and that is the
/// whole point of [`Plan::released`]: a fan taken off a curve and left alone
/// would otherwise hold the last duty it was written for as long as the
/// service ran, which is the one thing a fan controller must never do (F-006).
///
/// `keep` is a control that is not the plan's to hand back: the one being
/// calibrated, which is let go of when the calibration ends (see [`let_go`]).
pub(crate) fn take_on(
    machine: &Shared,
    plan: &Plan,
    driving: &mut HashSet<ControlId>,
    keep: Option<&ControlId>,
    unreturned: &mut logging::Faults<ControlId>,
) -> Regulator {
    hand_back_the_unplanned(machine, plan, driving, keep, unreturned);

    let mut regulator = Regulator::new();
    for assignment in &plan.assignments {
        regulator.assign(assignment.clone());
    }
    regulator
}

/// Lets go of a control a calibration has finished with.
///
/// If the plan drives it, its curve has it back in this same cycle and there
/// is nothing to do. If nothing does, it goes back to the board now - a fan
/// left at the last duty of a ramp, possibly stopped, is exactly what rule 1
/// is about.
fn let_go(
    machine: &Shared,
    control: &ControlId,
    plan: &Plan,
    driving: &mut HashSet<ControlId>,
    unreturned: &mut logging::Faults<ControlId>,
) {
    if plan
        .assignments
        .iter()
        .any(|assignment| assignment.control == *control)
    {
        return;
    }
    hand_back(machine, control, driving, unreturned);
}

/// Hands back whatever is driven but not in the plan, `keep` aside.
///
/// On every new plan, through [`take_on`] - and on every pass while something
/// could not be handed back: a control the plan no longer drives has no curve
/// left to come back through, so without this nothing would ask for it again
/// (ADR-0078).
fn hand_back_the_unplanned(
    machine: &Shared,
    plan: &Plan,
    driving: &mut HashSet<ControlId>,
    keep: Option<&ControlId>,
    unreturned: &mut logging::Faults<ControlId>,
) {
    let wanted: HashSet<&ControlId> = plan
        .assignments
        .iter()
        .map(|assignment| &assignment.control)
        .collect();
    let leaving: Vec<ControlId> = driving
        .iter()
        .filter(|control| !wanted.contains(control) && Some(*control) != keep)
        .cloned()
        .collect();
    for control in leaving {
        hand_back(machine, &control, driving, unreturned);
    }
}

/// What the log last said about a control's duty: the whole percent, and why.
///
/// Compared instead of the duty itself. A duty is an unrounded `f32`, and one
/// that follows a temperature moves by a few hundredths on almost every cycle -
/// so the `decision` line at `info` came once a second per control and pushed
/// everything else out of the buffer `log.tail` reads, the coded lines the
/// event page lives on included. What is worth
/// a line is a whole percent, or a different reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Said {
    percent: u8,
    reason: &'static str,
}

impl Said {
    fn of(duty: Duty, reason: &'static str) -> Self {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a duty is clamped to 0..=100 by `Duty::new`, so it fits a u8"
        )]
        let percent = duty.percent().round() as u8;
        Self { percent, reason }
    }
}

/// Hands one control back to the board - or, while that cannot be done, runs
/// it at full and leaves it to be tried again (ADR-0078).
///
/// It leaves `driving` only once the board has it. This used to take it out
/// first and try once: a hand-back refused because another process held the bus
/// was logged and never asked for again, and a fan that had been at nought
/// stayed there, in manual mode, with no reading to say whether that was
/// still right. Full speed is the one duty that is safe without knowing the
/// temperature, and the next pass - the blind branch, or the sweep over what
/// the plan no longer drives - asks again.
fn hand_back(
    machine: &Shared,
    control: &ControlId,
    driving: &mut HashSet<ControlId>,
    unreturned: &mut logging::Faults<ControlId>,
) {
    let refused = match machine.lock().restore(control) {
        Ok(()) => None,
        // The suspend handed it back already, and the wake has not looked at
        // the chip yet (`Machine::restore`, ADR-0067). Nothing to do and
        // nothing to report - least of all full speed, which would be a
        // write in the very window that refused this. It stays counted as
        // driven until the plan is made afresh after the wake, which counts
        // only what the suspend could not hand back
        // (`Machine::take_still_taken`).
        Err(DriveError::Suspending | DriveError::Waking) => return,
        // The board has it; only the state file still names it, and the next
        // save puts that right. Back is back.
        Err(error @ DriveError::NotCleared { .. }) => {
            warn!(control = control.as_str(), problem = %error, "handed back - the state file is behind");
            None
        }
        Err(problem) => Some(problem),
    };

    let Some(problem) = refused else {
        driving.remove(control);
        if unreturned.worked(control) {
            info!(
                control = control.as_str(),
                "handed back at last - nothing drives it now"
            );
        } else {
            info!(
                control = control.as_str(),
                "handed back - nothing drives it now"
            );
        }
        return;
    };

    let full = machine.lock().write(control, Duty::FULL);
    if unreturned.failed(control.clone(), problem.to_string()) {
        report!(
            Event::HandBackFailed,
            control = control.as_str(),
            occasion = "from the control loop",
            problem = %problem,
            at_full = full.is_ok(),
            "could not hand back - full speed until it can be"
        );
    }
}

/// How long each control's writes have failed in a row, in watched seconds,
/// and the last reason (ADR-0223).
///
/// Watched seconds as the alarms count them (`Step::watched`): a pass after
/// the machine slept stands for one cycle, so a wake cannot give up on an
/// output whose first write after it failed.
#[derive(Debug, Default)]
pub(crate) struct Failing(HashMap<ControlId, (f32, String)>);

impl Failing {
    /// Takes in one pass: `failed` are the controls whose write failed in it,
    /// `watched` seconds of it, and every other control starts from nought.
    /// Answers those that have failed for `patience_s` or longer, with the
    /// last reason.
    pub(crate) fn count(
        &mut self,
        failed: &[(ControlId, String)],
        watched: f32,
        patience_s: f32,
    ) -> Vec<(ControlId, String)> {
        self.0
            .retain(|control, _| failed.iter().any(|(failing, _)| failing == control));
        let mut due = Vec::new();
        for (control, problem) in failed {
            let (for_s, last) = self
                .0
                .entry(control.clone())
                .or_insert_with(|| (0.0, String::new()));
            *for_s += watched;
            last.clone_from(problem);
            if *for_s >= patience_s {
                due.push((control.clone(), problem.clone()));
            }
        }
        due
    }

    /// Forgets a control that has been given up on: its count is over.
    pub(crate) fn given_up(&mut self, control: &ControlId) {
        self.0.remove(control);
    }

    /// Forgets every count, for a plan made afresh: what failed was about the
    /// plan before.
    pub(crate) fn forget(&mut self) {
        self.0.clear();
    }
}

/// Whether a refused write counts towards giving the output up (ADR-0223):
/// every refusal but those that pass by themselves or are answered
/// elsewhere.
///
/// Not a run that may write nothing ([`DriveError::Blocked`] - its own state),
/// nor everything handed over on request, nor a loop
/// recovering from a stall: those refuse every write on purpose. Nor a bus
/// another program holds: that has its alarm, `bus_held` (ADR-0220), and the
/// output takes its curve again the moment the lock is free - giving it up
/// would keep it with the firmware until somebody takes it back, for an
/// ordinary update of another program.
pub(crate) fn counts_towards_giving_up(error: &DriveError) -> bool {
    !matches!(
        error,
        DriveError::Blocked(_)
            | DriveError::Released
            | DriveError::Recovering { .. }
            | DriveError::Backend(BackendError::Busy(_))
    )
}

/// Says what changed for an output given up on that was not with its
/// firmware yet (`Machine::retry_undriveable`), and stops counting it as
/// driven once its firmware has it.
fn say_retried(control: &ControlId, stands: Undriveable, driving: &mut HashSet<ControlId>) {
    match stands {
        Undriveable::WithFirmware => {
            driving.remove(control);
            info!(
                control = control.as_str(),
                "an output given up on is with its firmware at last - not driven until it is taken back"
            );
        }
        Undriveable::AtFull => warn!(
            control = control.as_str(),
            "an output given up on still cannot be handed back - it runs at full meanwhile"
        ),
        // Also a hand-back asked for that its hardware has not confirmed -
        // a graphics card's cooler (`Undriveable::Unreached`).
        Undriveable::Unreached => error!(
            control = control.as_str(),
            "an output given up on is neither back with its firmware nor at full - asking again"
        ),
    }
}

/// The duty an output is given for `decision`: the decision's own, or - for
/// an output with its firmware for want of a source of the rule (ADR-0223)
/// that has no firmware automatic to go back to - full.
///
/// Such an output is one of `unregulated`, the outputs whose backend says
/// nothing regulates them once handed back
/// (`ControlDescriptor::no_firmware_automatic`): a USB device's (ADR-0182),
/// whose hand-back sends the duty it was found at, and that duty knows
/// nothing of the temperature. Not `automatic_of_its_own`, which is about
/// the emergency rule, and false for a mainboard header, whose firmware
/// regulates.
pub(crate) fn given_for_a_lost_source(
    decision: &hwcockpit_engine::regulation::Decision,
    unregulated: &[ControlId],
) -> Option<Duty> {
    decision.duty.or_else(|| {
        (decision.reason == Reason::SourceLost && unregulated.contains(&decision.control))
            .then_some(Duty::FULL)
    })
}

/// The outputs nothing regulates once they are handed back, as their
/// backends say (`ControlDescriptor::no_firmware_automatic`, ADR-0223).
fn without_firmware_automatic(inventory: &Inventory) -> Vec<ControlId> {
    inventory
        .controls
        .iter()
        .filter(|control| control.no_firmware_automatic)
        .map(|control| control.id.clone())
        .collect()
}

/// Whether the controls are with their firmware for want of a source of the
/// rule (ADR-0223): the regulator says so, and it drives something. A
/// plan with nothing in it hands nothing back, and is not said to.
fn yields(regulator: &Regulator, plan: &Plan) -> bool {
    regulator.yielded() && !plan.assignments.is_empty()
}

/// Says once that every control went back to its firmware for want of a
/// source of the rule, and once that they are taken over again (ADR-0223) -
/// both events written to the Windows event log whatever the setting
/// says (`eventlog::ALWAYS`).
fn announce_yield(before: &mut bool, now: bool, source: Option<&SensorId>) {
    if *before == now {
        return;
    }
    *before = now;
    let sensor = source.map_or("", SensorId::as_str);
    if now {
        report!(
            Event::LostSourceHandback,
            sensor,
            "the emergency rule has had no source for its grace time - every fan goes back to its \
             firmware, a USB device's to full, until the source has delivered for as long again"
        );
    } else {
        report!(
            Event::LostSourceTakeover,
            sensor,
            "the emergency rule's source has delivered for its grace time again - the curves \
             decide again"
        );
    }
}

/// Says in the log what the service is about to do, and what it could not.
fn announce(plan: &Plan, cycle_ms: u32) {
    for complaint in &plan.complaints {
        // A ramp below the floor is not something this machine cannot do but
        // something the service does not do (decided 2026-10-09). At `warn`
        // all the same: the default log level shows it, and it is the one line
        // that says the fan runs other than the file says. The finding of the
        // check says the same at start and reload (`configuration_warned`),
        // but not after a save somebody confirmed.
        if let Complaint::RampLifted {
            control,
            ramp,
            found,
        } = complaint
        {
            warn!(
                control = control.as_str(),
                ramp = *ramp,
                found = *found,
                floor = hwcockpit_config::MIN_STEP_PER_S,
                "a ramp below the floor is run at the floor"
            );
            continue;
        }
        warn!(problem = %complaint, "the configuration asks for something this machine cannot do");
    }
    if plan.assignments.is_empty() {
        info!(
            released = plan.released.len(),
            "nothing is assigned - reading only"
        );
        return;
    }
    for assignment in &plan.assignments {
        info!(
            control = assignment.control.as_str(),
            follows = assignment
                .curve
                .sources()
                .iter()
                .map(|source| source.as_str())
                .collect::<Vec<_>>()
                .join(", "),
            "driving"
        );
    }
    info!(
        driving = plan.assignments.len(),
        released = plan.released.len(),
        cycle_ms,
        "control plan in force"
    );
}

/// Why the control loop has a new inventory to plan for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Afresh {
    /// The machine woke, and every control went back to its board before it
    /// slept - but those the hand-back could not reach, which come with it.
    Woke,
    /// A rescan was asked for, and every control went back first
    /// (ADR-0027) - with the same exception.
    Rescanned,
    /// A source that is only read came or went. Nothing went back.
    SensorsChanged,
    /// A writable backend that did not answer its enumeration has answered.
    /// Nothing went back.
    Answered,
}

impl Afresh {
    /// The language-neutral code, for the log and for a measurement that
    /// had to stop.
    fn code(self) -> &'static str {
        match self {
            Self::Woke => "machine_woke",
            Self::Rescanned => "rescanned",
            Self::SensorsChanged => "sensors_changed",
            Self::Answered => "backend_answered",
        }
    }

    /// Whether every control went back to its board before it, so that what
    /// was driven, and how, is over - for all but what is still taken over.
    fn handed_back(self) -> bool {
        matches!(self, Self::Woke | Self::Rescanned)
    }
}

/// The load of every core of the processor, whose mean tells a frozen
/// temperature from a steady one (ADR-0081, ADR-0049).
///
/// The sensors under `cpu/<n>/load/` alone: the processor offers other
/// shares in percent beside them - the time a power limit held it back,
/// `cpu/0/limited/package` -, and a share of time limited is no load.
fn processor_load(hardware: &Inventory) -> Vec<SensorId> {
    hardware
        .sensors
        .iter()
        .filter(|sensor| {
            let mut parts = sensor.id.as_str().split('/');
            sensor.kind == SensorKind::Load
                && parts.next() == Some("cpu")
                && parts.nth(1) == Some("load")
        })
        .map(|sensor| sensor.id.clone())
        .collect()
}

/// Says when a source of the emergency rule stops being believed, and when it
/// is again - once each, not every pass (ADR-0081).
fn say_doubts(doubts: &[(SensorId, Doubt)], doubted: &mut logging::Faults<SensorId>) {
    for (source, doubt) in doubts {
        if !doubted.failed(source.clone(), doubt.code().to_owned()) {
            continue;
        }
        match doubt {
            Doubt::OutOfRange { celsius } => warn!(
                sensor = source.as_str(),
                celsius,
                "the emergency rule's source reports a temperature no processor has - it counts as lost"
            ),
            Doubt::Frozen {
                celsius,
                load_swing,
            } => warn!(
                sensor = source.as_str(),
                celsius,
                load_swing,
                "the emergency rule's source has not moved for ten minutes while the load did - it counts as lost"
            ),
        }
    }
    for source in doubted.recovered(|source| doubts.iter().any(|(doubtful, _)| doubtful == source))
    {
        info!(
            sensor = source.as_str(),
            "the emergency rule's source is believed again"
        );
    }
}

/// A screen over every source the plan's curves follow, each with the kind
/// the inventory gives it (ADR-0206). A source the inventory does not list
/// is not checked: it has no reading to check either.
fn curve_screen(plan: &Plan, inventory: &Inventory) -> CurveScreen {
    CurveScreen::new(curve_sources(plan, inventory))
}

/// Every source the plan's curves follow, each with the kind the inventory
/// gives it; a source the inventory does not list is left out.
fn curve_sources(plan: &Plan, inventory: &Inventory) -> Vec<(SensorId, SensorKind)> {
    let sources: HashSet<&SensorId> = plan
        .assignments
        .iter()
        .flat_map(|assignment| assignment.curve.sources())
        .collect();
    inventory
        .sensors
        .iter()
        .filter(|sensor| sources.contains(&sensor.id))
        .map(|sensor| (sensor.id.clone(), sensor.kind))
        .collect()
}

/// Puts the curves' temperatures that stand still in the status, when the
/// list is not the one published last (ADR-0212): the board is written once
/// per change, not once per pass.
fn publish_frozen(board: &Board, frozen: &[(SensorId, f64)], published: &mut Vec<String>) {
    let ids: Vec<String> = frozen
        .iter()
        .map(|(source, _)| source.as_str().to_owned())
        .collect();
    if ids != *published {
        board.set_frozen(ids.clone());
        *published = ids;
    }
}

/// Whether this pass writes the drives' and interfaces' places down itself:
/// after an enumeration or a changed generation of the samplers, where
/// nobody else took the errand. `handed_over` gives it away
/// (`Anchored::handed_over`), and is asked only when there is one to give.
fn places_due(enumerated: bool, moved: bool, handed_over: impl FnOnce() -> bool) -> bool {
    (enumerated || moved) && !handed_over()
}

/// The code of the notice that a curve's temperature stands still
/// (ADR-0212), which the events page words.
pub(crate) const CURVE_SOURCE_FROZEN: &str = "curve_source_frozen";

/// The code of the notice that it moves again.
pub(crate) const CURVE_SOURCE_MOVING: &str = "curve_source_moving";

/// Says once that a curve's temperature has stood still for ten minutes
/// while the load swung, and once that it moves again (ADR-0212). With the
/// sensor's name, so that the events page can say which.
fn say_frozen(
    frozen: &[(SensorId, f64)],
    inventory: &Inventory,
    standing: &mut logging::Faults<SensorId>,
) {
    let name = |source: &SensorId| {
        inventory
            .sensors
            .iter()
            .find(|sensor| sensor.id == *source)
            .map_or_else(String::new, |sensor| sensor.name.clone())
    };
    for (source, celsius) in frozen {
        if standing.failed(source.clone(), CURVE_SOURCE_FROZEN.to_owned()) {
            warn!(
                code = CURVE_SOURCE_FROZEN,
                sensor = source.as_str(),
                name = name(source).as_str(),
                celsius,
                "a curve's temperature has not moved for ten minutes while the load did - the curve still follows it"
            );
        }
    }
    for source in standing.recovered(|source| frozen.iter().any(|(still, _)| still == source)) {
        info!(
            code = CURVE_SOURCE_MOVING,
            sensor = source.as_str(),
            name = name(&source).as_str(),
            "a curve's temperature moves again"
        );
    }
}

/// Says once that a curve's source reads what no sensor of its kind can,
/// and once that it is believed again (ADR-0206).
fn say_outside(outside: &[(SensorId, f64)], unbelieved: &mut logging::Faults<SensorId>) {
    for (source, value) in outside {
        if unbelieved.failed(source.clone(), "out_of_range".to_owned()) {
            warn!(
                sensor = source.as_str(),
                value,
                "a curve's source reads what no sensor of its kind can - it counts as failed"
            );
        }
    }
    for source in
        unbelieved.recovered(|source| outside.iter().any(|(doubtful, _)| doubtful == source))
    {
        info!(
            sensor = source.as_str(),
            "a curve's source is believed again"
        );
    }
}

/// Why nothing is being regulated, as a language-neutral code (NF-012).
///
/// Three different silences, and a person needs to be able to tell them apart:
/// a machine with no controls at all, one whose controls this build may not
/// write, and one where nobody has said yet what the fans should do.
///
/// `yielded` is a loop whose every output is with its firmware for want of a
/// source of the emergency rule (ADR-0223): `emergency_source_lost`,
/// after a release and before the plan is asked, because the plan still
/// names every output and none of them is regulated.
fn holding(
    inventory: &Inventory,
    plan: &Plan,
    unarmed: Option<&str>,
    (released, yielded): (bool, bool),
) -> Option<String> {
    // First of all, because it is a decision somebody made and every other
    // reason would be the wrong answer to "why is nothing regulating?" -
    // and before the plan is asked, since 2026-10-12: a release does not
    // make the plan afresh, so a plan that still names its outputs used to
    // answer that the loop regulates, for a machine whose fans the BIOS had,
    // and no window could say so or offer the way back (ADR-0037).
    // `released` is the fact as the machine holds it
    // (`Machine::is_released`).
    if released {
        return Some("released".to_owned());
    }
    if yielded {
        return Some(SOURCE_LOST.to_owned());
    }
    if !plan.assignments.is_empty() {
        return None;
    }
    if inventory.controls.is_empty() {
        return Some("no_control".to_owned());
    }
    if inventory.controls.iter().all(|control| !control.writable) {
        return Some("no_writable_control".to_owned());
    }
    // Before "nothing assigned": with no rule or no watchdog nothing would be
    // taken over however much were assigned, and saying so is the only way
    // somebody finds out why their curves do nothing (ADR-0020;
    // ADR-0082).
    if let Some(reason) = unarmed {
        return Some(reason.to_owned());
    }
    Some("nothing_assigned".to_owned())
}

/// Says each shared bus lock another process made before this one, with the
/// list it was found with (ADR-0220) - once, because the hardware
/// layer hands each over once.
///
/// A lock opened under somebody else's list may be one that any account can
/// hold, and a lock held by a process without elevation keeps every output
/// taken over at its last duty. Said every pass it is handed over: the locks
/// are opened when a source first needs them, at the start or on a sampler's
/// thread, and the loop is where every source has been asked by then.
fn say_found_locks(found: Vec<hwcockpit_hw::motherboard::bus_lock::Found>) {
    for lock in found {
        warn!(
            lock = lock.name,
            list = lock.list.as_deref().unwrap_or("unreadable"),
            "a shared bus lock was there already, made by another process under its own access list"
        );
    }
}

/// The sources among `busy` that have at least one output taken over - the
/// ones whose held bus keeps an output at its last duty (ADR-0220).
///
/// A source is named by its prefix, and an output belongs to it where its
/// identifier goes on from that prefix with a slash.
pub(crate) fn held_up(busy: &[String], driving: &HashSet<ControlId>) -> Vec<String> {
    busy.iter()
        .filter(|prefix| {
            driving.iter().any(|control| {
                control
                    .as_str()
                    .strip_prefix(prefix.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
            })
        })
        .cloned()
        .collect()
}

/// Why nothing may be taken over, as a language-neutral code, or `None` when
/// everything that has to stand by does.
///
/// One answer for the loop and for the protocol, which refuses a calibration
/// for the same reasons: `data_directory_unsafe` when the data directory
/// could not be made the service's own (ADR-0221), `unguarded` when the
/// watchdog or the suspend notification did not start (ADR-0082),
/// `emergency_unarmed` when the emergency rule has no source (ADR-0020).
/// The data directory first: without it there is no safe place for the
/// original state, and rule 1 of AGENTS.md forbids the first write. Then the
/// safeguard, because it is the service that is broken, and no sensor would
/// mend it.
pub(crate) fn unarmed(secured: bool, guarded: bool, armed: bool) -> Option<&'static str> {
    if !secured {
        Some("data_directory_unsafe")
    } else if !guarded {
        Some("unguarded")
    } else if !armed {
        Some("emergency_unarmed")
    } else {
        None
    }
}

/// [`unarmed`], with `state_unreadable` where the state file could not be
/// read at the start (ADR-0223, C): second after the data directory, because
/// like it the run may write nothing at all, and before the safeguards and
/// the rule, which nothing would help while it may not.
pub(crate) fn or_unreadable(unarmed: Option<&'static str>, readable: bool) -> Option<&'static str> {
    match unarmed {
        Some("data_directory_unsafe") => unarmed,
        _ if !readable => Some(STATE_UNREADABLE),
        other => other,
    }
}

/// The code of a run whose state file could not be read (ADR-0223, C): the
/// status's `holding`, a calibration's refusal and the alarm say it.
pub(crate) const STATE_UNREADABLE: &str = "state_unreadable";

/// The code of a loop whose outputs are with their firmware for want of a
/// source of the emergency rule (ADR-0223), as the status's `holding`.
pub(crate) const SOURCE_LOST: &str = "emergency_source_lost";

/// The backends a run works with.
///
/// One place, because both kinds of run have to offer the same set: whatever
/// a service run can take over, a recovery run has to be able to hand back.
/// They used to build their own, and a state file written by a run with the
/// simulator named a control the recovery had never heard of - which it
/// reported, correctly and uselessly, as a fan still being driven that only
/// ever existed in a process that had already ended.
///
/// The simulator is the workbench and nothing else (ADR-0044). It used to
/// stand in wherever no supported chip was found, which meant a delivered
/// service announced a case fan on machines that had none and regulated it
/// every second. Now it hangs on `--rehearse`, where somebody asked for it,
/// and a machine without a supported chip simply has no mainboard sensors.
/// Everything the machine offers, in one list.
///
/// The controls of the writable backends first, then the sensors of the
/// sources that are only read, each group in the order its sources were given.
/// The order is what the interface draws and what the history keeps its
/// columns in, so it must not follow the order in which devices happened to
/// answer (ADR-0035, same reason).
/// Says what the emergency rule runs with, when that is not what was last
/// said of it (ADR-0142).
///
/// Once at the start and once for every configuration that changes it -
/// not for every one: the regulator is armed again for a curve somebody
/// moved, and a line each time would say the same thresholds over and over.
///
/// A section that could not be followed on this machine is a warning with a
/// code, so that it stands in the file at the shipped level and on the
/// window's event page: somebody set something, and the rule runs with
/// something else.
fn announce_rule(said: &mut Option<InForce>, running: Option<&InForce>) {
    if said.as_ref() == running {
        return;
    }
    if let Some(running) = running {
        if running.refused {
            warn!(
                code = "emergency_thresholds_refused",
                enter_celsius = running.rule.enter_celsius,
                exit_celsius = running.rule.exit_celsius,
                hold_s = running.rule.hold_s,
                basis = running.basis.code(),
                "the emergency rule's thresholds as set cannot be followed on this machine - it runs by itself"
            );
        } else {
            info!(
                enter_celsius = running.rule.enter_celsius,
                exit_celsius = running.rule.exit_celsius,
                hold_s = running.rule.hold_s,
                basis = running.basis.code(),
                "emergency rule armed"
            );
        }
    }
    *said = running.cloned();
}

/// What one pass has to say of the sources that read on their own.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Word {
    /// Inside a read for longer than its values keep. News, so said once
    /// for as long as it lasts.
    Stuck {
        /// The source, or the source and its part.
        who: String,
        /// How long the read has been running.
        waited: Duration,
    },
    /// A read has ended that took longer than its interval (ADR-0140).
    Slow {
        /// The source, or the source and its part.
        who: String,
        /// How long it took.
        took: Duration,
        /// Whether that was longer than its values keep.
        stale: bool,
    },
}

impl Word {
    /// Writes it to the log.
    fn say(self) {
        match self {
            // The one thing a stale reading cannot say: whose fault it is.
            Self::Stuck { who, waited } => warn!(
                backend = who,
                waited_ms = waited.as_millis(),
                "source is still inside a read - its values are going stale"
            ),
            // And the one thing the line above cannot say: how long the read
            // took in the end (ADR-0140). A warning where its values were
            // stale before it came back, so that it stands in the file
            // beside the line that announced it.
            Self::Slow {
                who,
                took,
                stale: true,
            } => warn!(
                backend = who,
                took_ms = took.as_millis(),
                "a read took longer than its values keep"
            ),
            Self::Slow {
                who,
                took,
                stale: false,
            } => info!(
                backend = who,
                took_ms = took.as_millis(),
                "a read took longer than its interval"
            ),
        }
    }
}

/// What a source inside a read is written down as, for [`logging::Faults`].
///
/// Without a duration, so that a source that stays inside its read is the
/// same fault on every pass and said once.
const NO_ANSWER: &str = "no answer";

/// Sorts the samplers' reports: what is to be said now, who failed, and who
/// is inside a read.
///
/// `problems` gets a line per source whose last pass failed, beside those of
/// the hardware that is read in the loop; `stuck` gets everybody who is
/// inside a read past their patience. Both are what [`back`] goes by.
fn heard(
    reports: Vec<hwcockpit_engine::sampling::Report>,
    patience: Duration,
    unread: &mut logging::Faults<String>,
    problems: &mut Vec<(String, BackendError)>,
    stuck: &mut Vec<String>,
) -> Vec<Word> {
    let mut words = Vec::new();
    for report in reports {
        let who = report.who();
        if let Some(took) = report.slow {
            words.push(Word::Slow {
                who: who.clone(),
                took,
                stale: took > patience,
            });
        }
        if let Some(waited) = report.stuck_for {
            if unread.failed(who.clone(), NO_ANSWER.to_owned()) {
                words.push(Word::Stuck {
                    who: who.clone(),
                    waited,
                });
            }
            stuck.push(who);
            continue;
        }
        if let Some(error) = report.problem {
            problems.push((who, error));
        }
    }
    words
}

/// Who can be read again: was failing, and is neither failing now nor
/// inside a read.
///
/// The second half is what was missing until ADR-0140 was built. A source
/// inside a read is not among the `problems` - it has not failed, it has
/// not answered - so it counted as recovered on the very pass that said it
/// was stuck, and was news again on the next: a line a second where one was
/// meant.
fn back(
    unread: &mut logging::Faults<String>,
    problems: &[(String, BackendError)],
    stuck: &[String],
) -> Vec<String> {
    unread.recovered(|who| stuck.contains(who) || problems.iter().any(|(failed, _)| failed == who))
}

pub(crate) fn merged(driven: &Inventory, sampling: &Sampling) -> Inventory {
    let mut inventory = driven.clone();
    let sampled = sampling.inventory();
    inventory.sensors.extend(sampled.sensors);
    inventory.controls.extend(sampled.controls);
    inventory
}

/// How many outputs the emergency rule moved in the row a frame carries
/// (`duties`): those with the reason `emergency`, whatever their duty.
///
/// The rule moves an output one of two ways (`Regulator::tick` in
/// `crates/hwcockpit-engine/src/regulation.rs`): to 100 % - `(100, emergency)`
/// in the row - or, for an output whose device has an automatic control of
/// its own, back to that automatic - `(null, emergency)`, an NVIDIA card's
/// cooler (ADR-0041). Both count (ADR-0175): the rule acted on the
/// card, and a machine whose only driven output is a card would otherwise
/// say the rule holds "with nothing to move". Until 2026-10-19 only an
/// output with a duty counted.
///
/// **This is where it is decided whether the rule moves anything**
/// (ADR-0139), and so whether its holding is an emergency: the alarm
/// (`alarms::looks`), `emergency` and `emergency_controls` of the status
/// (`ipc::Board::status`) and the line in the log ([`announce_emergency`])
/// are handed this number, and the window, the tray and the command line
/// read the status.
///
/// Counted from the row and not from the plan's assignments, which is what
/// the log's line counted until 2026-10-12: the row is what the frame shows
/// at each fan, so an emergency is exactly the state in which a page shows
/// an output held for it, at 100 % or with its own automatic. The two
/// differ for an output another program wrote to (ADR-0065) - the plan
/// still names it, the regulator still decides for it, and it is with its
/// firmware, `foreign` in the row. They
/// agree on everything ADR-0139 lists as nothing to move: no control the
/// machine offers, none with a curve, all of them handed to the BIOS
/// (`Regulating::plan` empties the assignments for that), and no rule armed
/// at all.
///
/// The reason `emergency` is given only while the rule holds, and only to a
/// control the plan assigns (`Regulator::tick` in
/// `crates/hwcockpit-engine/src/regulation.rs`), so a number above nought
/// says both halves of "holds and moves something".
pub(crate) fn moved_by_the_rule(applied: &[(Option<f32>, String)]) -> usize {
    let emergency = Reason::Emergency.code();
    applied
        .iter()
        .filter(|(_, reason)| reason == emergency)
        .count()
}

/// How the emergency rule holds, while it does (ADR-0139).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hold {
    /// With nothing to move: the processor stands at the rule's threshold,
    /// the rule holds, and no fan does anything for it. Not an emergency.
    Nothing,
    /// With at least one output it moved - to 100 %, or back to the
    /// output's own automatic (ADR-0175): an emergency.
    Outputs,
}

impl Hold {
    /// How the rule holds in a pass: not at all, or in one of the two ways.
    pub(crate) const fn of(holds: bool, moved: usize) -> Option<Self> {
        match (holds, moved) {
            (false, _) => None,
            (true, 0) => Some(Self::Nothing),
            (true, _) => Some(Self::Outputs),
        }
    }
}

/// Says when the emergency rule takes hold and when it lets go - and, since
/// ADR-0139, in which of two ways it holds.
///
/// **With outputs it moved** it is the one thing in the loop that changes
/// what every regulated fan does without anybody asking, so it belongs in
/// the log as a warning and, where somebody switched that on, in the Windows
/// application log (ADR-0030): `emergency_on` and `emergency_off` as events,
/// through [`report!`], exactly as before.
///
/// **With nothing to move** nothing is done and nobody can do anything, and
/// until 2026-10-12 it was said the same way - 73 warnings in the log and in
/// the application log of one notebook in one day. Now every occurrence is
/// still said, as information: a notice with the same two codes and without
/// the target of the application log (ADR-0063), so the ring buffer keeps it
/// at every level (ADR-0057) and the window's event list has its line with
/// its duration (ADR-0075), and nothing goes to the application log. The
/// field `controls` is what the window words that line by.
///
/// **A change of the way while the rule holds** ends one stretch and begins
/// the other, each in its own kind, so that every `emergency_on` in either
/// log has its `emergency_off`:
///
/// - the last output handed to the BIOS: the emergency is over for every
///   program at that pass, although the rule has not let go - the event
///   `emergency_off`, then the notice that it holds on with nothing to move;
/// - an output regulated again: the notice that the quiet stretch is over,
///   then the event `emergency_on` - from that pass it is an emergency.
///
/// A change of how many outputs it holds, from one number above nought to
/// another, is not said: it is the same emergency.
///
/// At the file's shipped level `warn` the information does not reach the
/// file (`logging::file_directives`); it does from `info` down.
fn announce_emergency(before: &mut Option<Hold>, now: Option<Hold>, controls: usize) {
    let was = *before;
    if was == now {
        return;
    }
    *before = now;
    let (on, off) = (Event::EmergencyOn.code(), Event::EmergencyOff.code());
    match (was, now) {
        (None, Some(Hold::Outputs)) => report!(
            Event::EmergencyOn,
            controls,
            "the emergency rule took hold - every regulated control runs at full or is back with its own automatic"
        ),
        // What it does depends on what is regulated: with nothing to move
        // the rule moves no fan, and saying otherwise would be the untruth
        // ADR-0028 took out of every other place.
        (None, Some(Hold::Nothing)) => info!(
            code = on,
            controls,
            "the emergency rule took hold - HardwareCockpit regulates no control, so the hardware keeps the fans"
        ),
        (Some(Hold::Outputs), None) => report!(
            Event::EmergencyOff,
            "the emergency rule let go - the curves decide again"
        ),
        (Some(Hold::Nothing), None) => info!(
            code = off,
            "the emergency rule let go - it had no control to move"
        ),
        (Some(Hold::Outputs), Some(Hold::Nothing)) => {
            report!(
                Event::EmergencyOff,
                "the emergency is over - no control is regulated any more, and the rule holds on"
            );
            info!(
                code = on,
                controls,
                "the emergency rule holds with no control to move - the hardware keeps the fans"
            );
        }
        (Some(Hold::Nothing), Some(Hold::Outputs)) => {
            info!(
                code = off,
                "a control is regulated again while the emergency rule holds"
            );
            report!(
                Event::EmergencyOn,
                controls,
                "the emergency rule holds - every regulated control runs at full or is back with its own automatic"
            );
        }
        // Equal pairs returned above.
        (None, None)
        | (Some(Hold::Outputs), Some(Hold::Outputs))
        | (Some(Hold::Nothing), Some(Hold::Nothing)) => {}
    }
}

/// Says when a graphics card's or a drive's own rule takes hold and when it
/// lets go (ADR-0253), each device on lines of its own that name its
/// temperature in `sensor`.
///
/// As [`announce_emergency`] says the processor's, in the same two ways
/// (ADR-0139): with outputs it moved, the events `device_emergency_on` and
/// `device_emergency_off` (ADR-0063); with nothing to move, notices under
/// the same codes and without the target of the application log. A change
/// between the two while it holds ends one stretch and begins the other.
/// `holding` are the sources of the rules in force this pass, `standing`
/// those of the rules that stand through a gap in their reading, `controls`
/// the outputs the rules moved in it - the processor's among them, where it
/// holds as well: one row of reasons says both. A rule that stands is said
/// as it held before the gap ([`device_holds`]): its gap ends nothing and
/// the reading back begins nothing (decided on 2026-11-21).
fn announce_devices(
    before: &mut Vec<(SensorId, Hold)>,
    (holding, standing): (&[SensorId], &[SensorId]),
    controls: usize,
) {
    let now = device_holds(before, (holding, standing), controls);
    if *before == now {
        return;
    }
    let (on, off) = (
        Event::DeviceEmergencyOn.code(),
        Event::DeviceEmergencyOff.code(),
    );
    let mut sources: Vec<&SensorId> = before.iter().map(|(source, _)| source).collect();
    for (source, _) in &now {
        if !sources.contains(&source) {
            sources.push(source);
        }
    }
    for source in sources {
        let sensor = source.as_str();
        let was = before
            .iter()
            .find(|(held, _)| held == source)
            .map(|(_, hold)| *hold);
        let is = now
            .iter()
            .find(|(held, _)| held == source)
            .map(|(_, hold)| *hold);
        match (was, is) {
            (None, Some(Hold::Outputs)) => report!(
                Event::DeviceEmergencyOn,
                sensor,
                controls,
                "a device reached its own limit, and its emergency rule took hold - every regulated \
                 control runs at full or is back with its own automatic"
            ),
            (None, Some(Hold::Nothing)) => info!(
                code = on,
                sensor,
                controls,
                "a device reached its own limit, and its emergency rule took hold - HardwareCockpit \
                 regulates no control, so the hardware keeps the fans"
            ),
            (Some(Hold::Outputs), None) => report!(
                Event::DeviceEmergencyOff,
                sensor,
                "a device's emergency rule let go - the curves decide again"
            ),
            (Some(Hold::Nothing), None) => info!(
                code = off,
                sensor, "a device's emergency rule let go - it had no control to move"
            ),
            (Some(Hold::Outputs), Some(Hold::Nothing)) => {
                report!(
                    Event::DeviceEmergencyOff,
                    sensor,
                    "the emergency is over - no control is regulated any more, and the device's \
                     rule holds on"
                );
                info!(
                    code = on,
                    sensor,
                    controls,
                    "a device's emergency rule holds with no control to move - the hardware keeps \
                     the fans"
                );
            }
            (Some(Hold::Nothing), Some(Hold::Outputs)) => {
                info!(
                    code = off,
                    sensor, "a control is regulated again while a device's emergency rule holds"
                );
                report!(
                    Event::DeviceEmergencyOn,
                    sensor,
                    controls,
                    "a device's emergency rule holds - every regulated control runs at full or is \
                     back with its own automatic"
                );
            }
            (None, None)
            | (Some(Hold::Outputs), Some(Hold::Outputs))
            | (Some(Hold::Nothing), Some(Hold::Nothing)) => {}
        }
    }
    *before = now;
}

/// How each device's rule holds in a pass, for the log, the status and the
/// alarm alike: a rule in force by what the rules moved in it
/// ([`Hold::of`]), and a rule that stands through a gap in its reading
/// (`Outcome::standing` in `crates/hwcockpit-engine/src/regulation.rs`) as it
/// held in `said`, the pass before as the log said it - nothing is moved
/// for it in the gap, and taken from this pass's count its emergency would
/// end at every gap and begin again at the reading back (decided on
/// 2026-11-21). Rules that neither hold nor stand are not named.
fn device_holds(
    said: &[(SensorId, Hold)],
    (holding, standing): (&[SensorId], &[SensorId]),
    controls: usize,
) -> Vec<(SensorId, Hold)> {
    holding
        .iter()
        .filter_map(|source| Hold::of(true, controls).map(|hold| (source.clone(), hold)))
        .chain(
            standing
                .iter()
                .filter_map(|source| said.iter().find(|(held, _)| held == source).cloned()),
        )
        .collect()
}

/// Says the graphics cards' and the drives' own rules as they run, once
/// each, and again when one changes - a drive's own warning temperature
/// that arrived with its health page - or goes with its device (ADR-0253).
fn announce_device_rules(
    said: &mut Vec<crate::emergency::DeviceGiven>,
    given: &[crate::emergency::DeviceGiven],
) {
    if said.as_slice() == given {
        return;
    }
    for device in given {
        if said.contains(device) {
            continue;
        }
        info!(
            sensor = device.rule.source.as_str(),
            device = device.device.code(),
            enter_celsius = device.rule.enter_celsius,
            exit_celsius = device.rule.exit_celsius,
            hold_s = device.rule.hold_s,
            basis = device.basis.code(),
            "a device's emergency rule runs with these"
        );
    }
    for gone in said.iter().filter(|device| {
        !given
            .iter()
            .any(|now| now.rule.source == device.rule.source)
    }) {
        info!(
            sensor = gone.rule.source.as_str(),
            "a device's emergency rule is gone with its device"
        );
    }
    *said = given.to_vec();
}

/// Runs the control loop, and catches a panic inside it (ADR-0052).
///
/// The hook has already tried and failed: it runs on the thread that panicked,
/// and that thread is the one holding the hardware lock, so its `try_lock`
/// cannot succeed. By the time this catches, the unwinding has dropped the
/// guard - the lock is free, poisoned, and `Shared::lock` reads through the
/// poison on purpose.
///
/// Caught around the loop rather than inside each pass, which is what ADR-0052
/// sketches. The outcome it asks for is the same either way, because after a
/// panic this ends with code 3 and does not regulate again - and the body of
/// that loop carries a `break` and two `continue`s, so putting a closure around
/// it would mean rewriting the control flow of the most safety-critical code in
/// the service to gain nothing.
///
/// `panicked` hands every control back and **keeps** the claim, so
/// `state\restore.json` survives for the next start. The clean stop that would
/// delete it is not reached.
#[expect(
    clippy::exit,
    reason = "ADR-0052: after a panic the controls are handed back and the claim kept, and code 3 ends the run before the clean stop could delete the state file"
)]
pub(crate) fn regulate_catching_a_panic(
    regulating: &Regulating<'_>,
    inventory: &Inventory,
    stopping: &Stopping,
    machine: &Shared,
) {
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        regulating.run(inventory, stopping);
    }))
    .is_err()
    {
        machine.panicked();
        std::process::exit(exit::STUCK);
    }

    // The loop stopped of its own accord, which it also does when a thread
    // elsewhere has panicked. It has handed back by then; what is left is
    // to end with the same code rather than fall through to the clean stop,
    // which would delete `state\restore.json` and claim everything is
    // definitely back.
    if panic::faulted() {
        std::process::exit(exit::STUCK);
    }
}

/// Whether a thread of this service has panicked, handing back if so
/// (ADR-0052).
///
/// The IPC server, the watchdog and a calibration each run on their own thread.
/// A panic there unwinds that thread and leaves everything else regulating on,
/// one thread short and nobody told. Read at the top of every pass, because
/// stopping is more urgent than another pass over the hardware.
///
/// Hands back here and lets the caller end the process. The loop's job is to
/// regulate, not to decide that the program is over - and a loop that calls
/// `exit` cannot be run by a test at all, which is how this was found: the
/// test binary killed itself with code 3 the moment a hook test had set the
/// flag before a loop test ran.
///
/// Nothing of the configuration is written on the way out: its lock may be
/// poisoned by whatever went wrong, and the hardware is the only thing that has
/// to be put right.
fn a_thread_has_panicked(machine: &Shared) -> bool {
    if !panic::faulted() {
        return false;
    }
    // A panic, or a thread that gave up on the service (`panic::give_up`).
    error!("a thread of this service failed - handing back and stopping");
    machine.panicked();
    true
}

/// Starts the watchdog over the control loop, and says so.
///
/// A loop that stops running is worse than a service that never started: the
/// fans keep the last duty they were given and nothing says so. The watchdog
/// is the thing that notices (`security-model.md`, 2.2).
///
/// Counts the `heartbeat` the loop beats - the one [`watch_the_start`] gave -
/// and hands back the guard that stops the watching, which has to be held for
/// as long as there is a loop to watch.
pub(crate) fn watch_the_loop(
    machine: &Shared,
    heartbeat: &Heartbeat,
    cycle_ms: u32,
) -> watchdog::Running {
    let cycle = Duration::from_millis(u64::from(cycle_ms));
    let running = watchdog::start(
        watchdog::Watchdog::new(machine.clone(), heartbeat.clone(), cycle),
        cycle,
    );
    if running.watching() {
        info!(
            patience_cycles = watchdog::patience_for(cycle),
            cycle_ms, "watching the control loop"
        );
    }
    running
}

/// Starts the watch over a start that adopted outputs from the state file,
/// and says so (ADR-0256).
///
/// What a run before this one left driven stands at the duty it last gave
/// until the loop's first pass, and the watchdog over the loop starts only
/// right before it ([`watch_the_loop`]). This watches the adopted
/// outputs from the moment there is a machine to hand them back through until
/// the loop's first beat ([`watchdog::Watchdog::over_the_start`]).
///
/// Hands back the heartbeat the loop beats and the watchdog over it counts,
/// and the guard over the watch - `None` where nothing was adopted: a start
/// that drives nothing has nothing to watch (ADR-0256).
pub(crate) fn watch_the_start(machine: &Shared) -> (Heartbeat, Option<watchdog::Running>) {
    let heartbeat = Heartbeat::new();
    let adopted = machine.lock().held().len();
    if adopted == 0 {
        return (heartbeat, None);
    }
    let running = watchdog::start(
        watchdog::Watchdog::over_the_start(machine.clone(), heartbeat.clone()),
        watchdog::START_LOOK,
    );
    if running.watching() {
        info!(
            controls = adopted,
            longest_start_s = watchdog::LONGEST_START.as_secs(),
            "watching what a run before this one left driven until the control loop runs"
        );
    }
    (heartbeat, Some(running))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rule's plausibility check reads the processor's loads, and only
    /// them: not the board's duty, not the time a power limit held the
    /// processor back, which is a share in percent as well.
    #[test]
    fn the_processor_s_load_is_its_load_sensors_alone() {
        use hwcockpit_engine::backend::SensorDescriptor;
        let sensor = |id: &str, kind: SensorKind| SensorDescriptor {
            wiring: None,
            id: SensorId::new(id).expect("identifier"),
            kind,
            name: id.to_owned(),
        };
        let hardware = Inventory {
            sensors: vec![
                sensor("cpu/0/temp/package", SensorKind::Temperature),
                sensor("cpu/0/load/core-0", SensorKind::Load),
                sensor("cpu/0/load/core-1", SensorKind::Load),
                sensor("cpu/0/load/total", SensorKind::Load),
                sensor("cpu/0/limited/package", SensorKind::Load),
                sensor("cpu/0/limited/cores", SensorKind::Load),
                sensor("lpc/nct6779d/pwm/0", SensorKind::Load),
                sensor("gpu/nvidia/0/load/total", SensorKind::Load),
            ],
            controls: Vec::new(),
        };
        let loads: Vec<String> = processor_load(&hardware)
            .iter()
            .map(|id| id.as_str().to_owned())
            .collect();
        assert_eq!(
            loads,
            ["cpu/0/load/core-0", "cpu/0/load/core-1", "cpu/0/load/total"]
        );
    }

    /// ADR-0206, the loop's half: the screen covers what the plan's curves
    /// follow, by the kind the inventory gives - a board's input with no
    /// thermistor at 127 °C is refused, a sensor no curve follows is left as
    /// it reads, and so is one whose kind has no range.
    #[test]
    fn the_screen_covers_the_sources_the_curves_follow() {
        use hwcockpit_engine::backend::SensorDescriptor;
        use hwcockpit_engine::curve::Curve;
        use hwcockpit_engine::model::SensorValue;
        use hwcockpit_engine::regulation::{Assignment, ControlParameters, Origin, Output};
        let id = |id: &str| SensorId::new(id).expect("identifier");
        let sensor = |name: &str, kind: SensorKind| SensorDescriptor {
            wiring: None,
            id: id(name),
            kind,
            name: name.to_owned(),
        };
        let inventory = Inventory {
            sensors: vec![
                sensor("lpc/x/temp/1", SensorKind::Temperature),
                sensor("lpc/x/temp/2", SensorKind::Temperature),
                sensor("lpc/x/fan/1", SensorKind::Speed),
            ],
            controls: Vec::new(),
        };
        let follow = |source: &str| Assignment {
            control: ControlId::new("lpc/x/control/1").expect("identifier"),
            curve: Curve::Linear {
                source: id(source),
                min_celsius: 40.0,
                max_celsius: 80.0,
                min_percent: 0.0,
                max_percent: 100.0,
                hysteresis: 3.0,
                free_at_ends: false,
            },
            parameters: ControlParameters::default(),
            output: Output::default(),
            origin: Origin::Curve,
        };
        let plan = Plan {
            assignments: vec![follow("lpc/x/temp/1"), follow("lpc/x/fan/1")],
            released: Vec::new(),
            complaints: Vec::new(),
        };
        let mut readings = Readings::new();
        for name in ["lpc/x/temp/1", "lpc/x/temp/2"] {
            readings.set(id(name), SensorValue::valid(127.0));
        }
        readings.set(id("lpc/x/fan/1"), SensorValue::valid(90_000.0));

        let refused = curve_screen(&plan, &inventory).screen(&mut readings);

        assert_eq!(refused, vec![(id("lpc/x/temp/1"), 127.0)]);
        assert!(
            readings
                .get(&id("lpc/x/temp/1"))
                .and_then(SensorValue::as_valid)
                .is_none()
        );
        assert_eq!(
            readings
                .get(&id("lpc/x/temp/2"))
                .and_then(SensorValue::as_valid),
            Some(127.0),
            "no curve follows it"
        );
        assert_eq!(
            readings
                .get(&id("lpc/x/fan/1"))
                .and_then(SensorValue::as_valid),
            Some(90_000.0),
            "a speed has no range to be held to"
        );

        // ADR-0212: the still watch covers the same curves' temperatures,
        // and a temperature alone.
        let still = StillWatch::new(curve_sources(&plan, &inventory));
        assert!(still.watches(&id("lpc/x/temp/1")));
        assert!(!still.watches(&id("lpc/x/temp/2")), "no curve follows it");
        assert!(
            !still.watches(&id("lpc/x/fan/1")),
            "a speed does not freeze"
        );
    }

    /// ADR-0212: a curve's temperature that stands still is said once, with
    /// its name, as long as it stands - and once when it moves again, both
    /// as notices the events page words.
    #[test]
    fn a_still_curve_source_is_said_once_and_its_moving_once() {
        use hwcockpit_engine::backend::SensorDescriptor;
        use tracing_subscriber::layer::SubscriberExt as _;
        use tracing_subscriber::registry::Registry;

        let source = SensorId::new("lpc/x/temp/1").expect("identifier");
        let inventory = Inventory {
            sensors: vec![SensorDescriptor {
                wiring: None,
                id: source.clone(),
                kind: SensorKind::Temperature,
                name: "Gehäuse".to_owned(),
            }],
            controls: Vec::new(),
        };
        let buffer = crate::logbuffer::Buffer::default();
        buffer.keep_from(hwcockpit_config::LogLevel::default());
        tracing::subscriber::with_default(Registry::default().with(buffer.clone()), || {
            let mut standing = logging::Faults::default();
            for _ in 0..3 {
                say_frozen(&[(source.clone(), 52.0)], &inventory, &mut standing);
            }
            say_frozen(&[], &inventory, &mut standing);
            say_frozen(&[], &inventory, &mut standing);
        });

        let lines: Vec<(String, String)> = buffer
            .tail(tracing::Level::INFO, 100, true)
            .into_iter()
            .map(|line| (line.code.unwrap_or_default(), line.fields))
            .collect();
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert_eq!(lines[0].0, CURVE_SOURCE_FROZEN);
        assert!(lines[0].1.contains(r#"sensor="lpc/x/temp/1""#), "{lines:?}");
        assert!(lines[0].1.contains(r#"name="Gehäuse""#), "{lines:?}");
        assert!(lines[0].1.contains("celsius=52"), "{lines:?}");
        assert_eq!(lines[1].0, CURVE_SOURCE_MOVING);
    }

    /// A start with nothing adopted has nothing to watch and starts no watch
    /// (ADR-0256); one that adopted an output starts one, over
    /// the heartbeat it hands to the loop and ended by the loop's first beat.
    #[test]
    fn only_a_start_that_adopted_an_output_is_watched() {
        use crate::restore::{Driver, Store};
        use hwcockpit_engine::Backends;

        let scratch = crate::testing::Scratch::new();
        let mut backends = Backends::new();
        backends
            .add(Box::new(crate::testing::SharedMock::new()))
            .expect("the simulator is the only backend here");
        let (driver, _) = Driver::start(
            Store::at(scratch.store_path(), 1_700_000_000),
            &mut backends,
        );
        let fresh = Shared::new(machine::Machine::new(backends, driver));
        assert_eq!(fresh.lock().held(), [] as [ControlId; 0]);
        let (_, watch) = watch_the_start(&fresh);
        assert!(watch.is_none(), "nothing adopted, nothing watched");

        let scratch = crate::testing::Scratch::new();
        let (adopted, mock) = crate::testing::adopted(&scratch, Duty::new(20.0));
        let (heartbeat, watch) = watch_the_start(&adopted);
        let watch = watch.expect("the adopted output is watched");
        assert!(watch.watching());
        heartbeat.beat();
        assert!(
            crate::testing::waited_for(|| !watch.watching()),
            "the loop's first beat ends the watch"
        );
        assert_eq!(mock.with(|mock| mock.restore_calls), 0);
    }

    /// A machine with the simulator in it and its output written once, for
    /// the tests below of what the loop does with it.
    fn written_machine(
        scratch: &crate::testing::Scratch,
    ) -> (Shared, crate::testing::SharedMock, ControlId) {
        use crate::restore::{Driver, Store};
        use hwcockpit_engine::Backends;
        use hwcockpit_engine::backend::mock::MockBackend;

        let mock = crate::testing::SharedMock::new();
        let mut backends = Backends::new();
        backends
            .add(Box::new(mock.clone()))
            .expect("the simulator is the only backend here");
        let (driver, _) = Driver::start(
            Store::at(scratch.store_path(), 1_700_000_000),
            &mut backends,
        );
        let machine = Shared::new(machine::Machine::new(backends, driver));
        let _ = machine.lock().enumerate();
        let control = MockBackend::control_id();
        machine
            .lock()
            .write(&control, Duty::new(50.0))
            .expect("write");
        (machine, mock, control)
    }

    /// A plan whose one curve drives `control`.
    fn a_plan_for(control: &str) -> Plan {
        use hwcockpit_engine::curve::Curve;
        use hwcockpit_engine::regulation::{Assignment, ControlParameters, Origin, Output};
        Plan {
            assignments: vec![Assignment {
                control: ControlId::new(control).expect("identifier"),
                curve: Curve::Linear {
                    source: SensorId::new("lpc/x/temp/1").expect("identifier"),
                    min_celsius: 40.0,
                    max_celsius: 80.0,
                    min_percent: 0.0,
                    max_percent: 100.0,
                    hysteresis: 3.0,
                    free_at_ends: false,
                },
                parameters: ControlParameters::default(),
                output: Output::default(),
                origin: Origin::Curve,
            }],
            released: Vec::new(),
            complaints: Vec::new(),
        }
    }

    /// A thread that failed ends the loop's run, with every control handed
    /// back first; without one the loop goes on. Found by `cargo mutants` on
    /// 2026-10-25, which could make it answer `false` unnoticed.
    #[test]
    fn a_thread_that_failed_ends_the_loop_with_everything_handed_back() {
        // The flag is process-wide: no loop may run beside this.
        let _alone = panic::alone();
        panic::no_panic_is_remembered();
        let scratch = crate::testing::Scratch::new();
        let (machine, mock, _) = written_machine(&scratch);

        assert!(!a_thread_has_panicked(&machine));
        assert_eq!(mock.with(|mock| mock.restore_calls), 0);

        panic::give_up();
        let ended = a_thread_has_panicked(&machine);
        panic::no_panic_is_remembered();

        assert!(ended);
        assert_eq!(mock.with(|mock| mock.restore_calls), 1, "handed back");
    }

    /// An output a calibration lets go of goes to its curve where the plan
    /// has one for it, and back to its board where it has none - also when
    /// the plan drives other outputs. Found by `cargo mutants` on
    /// 2026-10-25: asked whether *any* assignment was another output's, it
    /// stayed taken over unnoticed.
    #[test]
    fn an_output_let_go_of_goes_to_its_curve_or_its_board() {
        let scratch = crate::testing::Scratch::new();
        let (machine, mock, control) = written_machine(&scratch);
        let mut driving: HashSet<ControlId> = HashSet::from([control.clone()]);
        let mut unreturned = logging::Faults::default();

        let_go(
            &machine,
            &control,
            &a_plan_for(control.as_str()),
            &mut driving,
            &mut unreturned,
        );
        assert_eq!(mock.with(|mock| mock.restore_calls), 0, "its curve has it");

        let_go(
            &machine,
            &control,
            &a_plan_for("lpc/x/control/9"),
            &mut driving,
            &mut unreturned,
        );
        assert_eq!(
            mock.with(|mock| mock.restore_calls),
            1,
            "back with its board"
        );
    }

    /// What each occasion of a new plan means for what was driven: a wake
    /// and a rescan handed everything back first, a changed sensor set and
    /// a late answer did not.
    #[test]
    fn a_wake_and_a_rescan_are_the_occasions_that_handed_back() {
        assert!(Afresh::Woke.handed_back());
        assert!(Afresh::Rescanned.handed_back());
        assert!(!Afresh::SensorsChanged.handed_back());
        assert!(!Afresh::Answered.handed_back());
    }

    /// ADR-0212: the status names the curves' temperatures that stand still
    /// as the watch finds them, and none once they move again.
    #[test]
    fn the_still_temperatures_are_published_as_they_change() {
        let board = Board::new();
        let source = SensorId::new("lpc/x/temp/1").expect("identifier");
        let mut published = Vec::new();

        publish_frozen(&board, &[(source.clone(), 52.0)], &mut published);
        assert_eq!(board.status().frozen, vec![source.as_str().to_owned()]);
        publish_frozen(&board, &[(source.clone(), 52.0)], &mut published);
        assert_eq!(board.status().frozen, vec![source.as_str().to_owned()]);

        publish_frozen(&board, &[], &mut published);
        assert_eq!(board.status().frozen, [] as [String; 0]);
    }

    /// The places are written down after an enumeration or a changed
    /// generation, where nobody took the errand - and the errand is offered
    /// only then.
    #[test]
    fn places_are_written_when_due_and_nobody_took_the_errand() {
        assert!(places_due(true, false, || false));
        assert!(places_due(false, true, || false));
        assert!(!places_due(true, true, || true), "the writer took it");
        assert!(
            !places_due(false, false, || panic!("offered with nothing to write")),
            "nothing to write"
        );
    }

    /// ADR-0151, the loop's half: a throttling point that moved gives the
    /// loop the rule reckoned again - once, and not while the rule holds.
    #[test]
    fn the_loop_takes_a_rule_reckoned_again_and_not_while_it_holds() {
        use crate::throttle::{Followed, Point};

        let source = SensorId::new("cpu/0/temp/package").expect("identifier");
        let followed = Followed::starting_at(Point {
            tj_max: 110.0,
            throttle: 110.0,
        });
        let given = crate::emergency::for_processor(
            source,
            hwcockpit_hw::cpu::Limit::Throttle(110.0),
            Some(110.0),
        )
        .following(followed.clone());

        assert_eq!(followed_rule(Some(&given), false), None, "nothing moved");
        assert_eq!(
            followed_rule(None, false),
            None,
            "no rule, nothing to follow"
        );

        followed.take(Point {
            tj_max: 110.0,
            throttle: 92.0,
        });
        assert_eq!(
            followed_rule(Some(&given), true),
            None,
            "a rule that holds lets go by the thresholds it took hold by"
        );
        let taken = followed_rule(Some(&given), false).expect("taken once it does not hold");
        assert_eq!(Some(taken.rule.enter_celsius), Some(105.0));
        assert_eq!(followed_rule(Some(&taken), false), None, "and only once");
    }

    /// What a temperature does to a duty from one cycle to the next is not a
    /// line; a whole percent or another reason is.
    #[test]
    fn only_a_whole_percent_or_a_new_reason_is_worth_a_line() {
        let before = Said::of(Duty::new(41.62), "curve");
        assert_eq!(Said::of(Duty::new(41.70), "curve"), before);
        assert_ne!(Said::of(Duty::new(42.60), "curve"), before);
        assert_ne!(Said::of(Duty::new(41.62), "blind"), before);
        assert_eq!(Said::of(Duty::FULL, "emergency").percent, 100);
        assert_eq!(Said::of(Duty::ZERO, "curve").percent, 0);
    }

    fn row(reasons: &[(Option<f32>, &str)]) -> Vec<(Option<f32>, String)> {
        reasons
            .iter()
            .map(|(duty, reason)| (*duty, (*reason).to_owned()))
            .collect()
    }

    /// ADR-0139: what the rule moves is what the frame's row holds for it -
    /// at 100 %, or handed back to its own automatic (ADR-0175) - and
    /// nothing else in the row counts, whatever the rule's own state is.
    #[test]
    fn the_rule_moves_the_outputs_the_row_holds_for_it() {
        assert_eq!(moved_by_the_rule(&[]), 0, "a machine without an output");
        assert_eq!(
            moved_by_the_rule(&row(&[(None, "hardware"), (None, "hardware")])),
            0,
            "none with a curve, or all handed to the BIOS"
        );
        assert_eq!(
            moved_by_the_rule(&row(&[(None, "foreign"), (None, "hardware")])),
            0,
            "the one the plan names is with another program"
        );
        assert_eq!(
            moved_by_the_rule(&row(&[
                (Some(100.0), "emergency"),
                (None, "hardware"),
                (Some(100.0), "emergency"),
                (None, "foreign"),
            ])),
            2
        );
        assert_eq!(
            moved_by_the_rule(&row(&[(Some(100.0), "curve"), (Some(40.0), "manual")])),
            0,
            "at full by its curve is not held by the rule"
        );
        // A card's cooler the rule handed back to the card's own automatic
        // (ADR-0041) has no duty in the row, and the rule moved it all
        // the same: the only driven output of a machine is enough.
        assert_eq!(
            moved_by_the_rule(&row(&[(None, "hardware"), (None, "emergency")])),
            1,
            "a card handed back is an output the rule moved"
        );
        assert_eq!(
            moved_by_the_rule(&row(&[
                (Some(100.0), "emergency"),
                (None, "emergency"),
                (None, "blind"),
            ])),
            2
        );
    }

    /// While everything is handed to the BIOS on request no output has what
    /// the regulator decided, and the row says so - also under the emergency
    /// rule, which then moves nothing (ADR-0139). An output another
    /// program wrote to keeps its reason.
    #[test]
    fn a_row_handed_over_shows_every_output_with_its_hardware() {
        let decided = row(&[
            (Some(100.0), "emergency"),
            (Some(42.0), "curve"),
            (None, "foreign"),
            (None, "blind"),
            (None, "hardware"),
        ]);
        assert_eq!(moved_by_the_rule(&decided), 1);
        let shown = handed_over(decided);
        assert_eq!(
            shown,
            row(&[
                (None, "hardware"),
                (None, "hardware"),
                (None, "foreign"),
                (None, "hardware"),
                (None, "hardware"),
            ])
        );
        assert_eq!(moved_by_the_rule(&shown), 0);
    }

    /// A release is said as the reason nothing is regulated before the plan
    /// is asked: the plan is not made afresh for it and still names its
    /// outputs.
    #[test]
    fn a_release_is_the_reason_whatever_the_plan_still_names() {
        let inventory = Inventory::default();
        assert_eq!(
            holding(&inventory, &Plan::default(), None, (true, false)).as_deref(),
            Some("released")
        );
        assert_eq!(
            holding(
                &inventory,
                &Plan::default(),
                Some("unguarded"),
                (true, false)
            )
            .as_deref(),
            Some("released")
        );
        assert_eq!(
            holding(&inventory, &Plan::default(), None, (false, false)).as_deref(),
            Some("no_control")
        );
    }

    /// ADR-0220: a busy source counts as holding something up
    /// only where an output of its own is taken over - by whole segments,
    /// so a chip whose name begins like another's is not mistaken for it.
    #[test]
    fn a_busy_source_holds_up_only_its_own_outputs_taken_over() {
        let driving: HashSet<ControlId> = ["lpc/nct6798d/fan/2", "hid/commander/0/fan/1"]
            .into_iter()
            .map(|id| ControlId::new(id).expect("a valid identifier"))
            .collect();
        let busy = vec![
            "lpc/nct6798d".to_owned(),
            "lpc/nct6798".to_owned(),
            "smbus/0".to_owned(),
        ];

        assert_eq!(held_up(&busy, &driving), ["lpc/nct6798d"]);
        assert!(
            held_up(&busy, &HashSet::new()).is_empty(),
            "nothing taken over"
        );
    }

    #[test]
    fn the_rule_holds_in_one_of_two_ways_or_not_at_all() {
        assert_eq!(Hold::of(false, 0), None);
        assert_eq!(Hold::of(true, 0), Some(Hold::Nothing));
        assert_eq!(Hold::of(true, 1), Some(Hold::Outputs));
        assert_eq!(Hold::of(true, 6), Some(Hold::Outputs));
    }

    /// What `announce_emergency` wrote, as the ring buffer kept it: the
    /// level, the code, whether the line is aimed at the Windows application
    /// log, and its fields. The buffer keeps from `warn` here, the shipped
    /// level, so that what is read back is what a window is shown on an
    /// untouched service.
    fn said(steps: &[(bool, usize)]) -> Vec<(String, String, bool, String)> {
        use tracing_subscriber::layer::SubscriberExt as _;
        use tracing_subscriber::registry::Registry;

        let buffer = crate::logbuffer::Buffer::default();
        buffer.keep_from(hwcockpit_config::LogLevel::default());
        tracing::subscriber::with_default(Registry::default().with(buffer.clone()), || {
            let mut before = None;
            for (holds, moved) in steps {
                announce_emergency(&mut before, Hold::of(*holds, *moved), *moved);
            }
        });
        buffer
            .tail(tracing::Level::INFO, 100, true)
            .into_iter()
            .map(|line| {
                (
                    line.level,
                    line.code.unwrap_or_default(),
                    line.target == crate::eventlog::TARGET,
                    line.fields,
                )
            })
            .collect()
    }

    fn line(level: &str, code: &str, event: bool, fields: &str) -> (String, String, bool, String) {
        (level.to_owned(), code.to_owned(), event, fields.to_owned())
    }

    /// With outputs at full everything is as it was before ADR-0139: a
    /// warning when the rule takes hold, information when it lets go, both
    /// for the Windows application log - and one line each, however long it
    /// holds and however many outputs it holds meanwhile.
    #[test]
    fn an_emergency_is_a_warning_for_the_application_log_as_before() {
        assert_eq!(
            said(&[(false, 0), (true, 4), (true, 4), (true, 2), (false, 0)]),
            vec![
                line("warn", "emergency_on", true, "controls=4"),
                line("info", "emergency_off", true, ""),
            ]
        );
    }

    /// ADR-0139: with nothing to move every occurrence is still
    /// said, as information and no longer as a warning, and not for the
    /// application log. It carries a code, so the buffer keeps it at the
    /// shipped level (ADR-0057), and `controls=0`, which is what the
    /// window's event list words its line by (ADR-0075).
    #[test]
    fn a_rule_with_nothing_to_move_is_information_and_not_for_the_application_log() {
        assert_eq!(
            said(&[
                (false, 0),
                (true, 0),
                (true, 0),
                (false, 0),
                (true, 0),
                (false, 0)
            ]),
            vec![
                line("info", "emergency_on", false, "controls=0"),
                line("info", "emergency_off", false, ""),
                line("info", "emergency_on", false, "controls=0"),
                line("info", "emergency_off", false, ""),
            ]
        );
    }

    /// ADR-0139: an output regulated again while the rule holds
    /// makes it an emergency from that pass - the quiet stretch ends as it
    /// began, as a notice, and the emergency begins as an event.
    #[test]
    fn an_output_regulated_again_while_the_rule_holds_begins_an_emergency() {
        assert_eq!(
            said(&[(true, 0), (true, 3), (false, 0)]),
            vec![
                line("info", "emergency_on", false, "controls=0"),
                line("info", "emergency_off", false, ""),
                line("warn", "emergency_on", true, "controls=3"),
                line("info", "emergency_off", true, ""),
            ]
        );
    }

    /// And every output handed to the BIOS while it holds ends the
    /// emergency at that pass: the application log gets its `emergency_off`
    /// although the rule has not let go, and what follows is the quiet
    /// stretch, said as one.
    #[test]
    fn the_last_output_handed_back_while_the_rule_holds_ends_the_emergency() {
        assert_eq!(
            said(&[(true, 2), (true, 0), (true, 0), (false, 0)]),
            vec![
                line("warn", "emergency_on", true, "controls=2"),
                line("info", "emergency_off", true, ""),
                line("info", "emergency_on", false, "controls=0"),
                line("info", "emergency_off", false, ""),
            ]
        );
    }

    /// What `announce_devices` wrote for these passes - each the sources of
    /// the rules in force, those of the rules standing through a gap, and
    /// the outputs moved -, as the ring buffer kept it at the shipped level:
    /// the level, the code and whether the line is aimed at the application
    /// log.
    fn said_of_devices(steps: &[(&[SensorId], &[SensorId], usize)]) -> Vec<(String, String, bool)> {
        use tracing_subscriber::layer::SubscriberExt as _;
        use tracing_subscriber::registry::Registry;

        let buffer = crate::logbuffer::Buffer::default();
        buffer.keep_from(hwcockpit_config::LogLevel::default());
        tracing::subscriber::with_default(Registry::default().with(buffer.clone()), || {
            let mut before = Vec::new();
            for (holding, standing, moved) in steps {
                announce_devices(&mut before, (holding, standing), *moved);
            }
        });
        buffer
            .tail(tracing::Level::INFO, 100, true)
            .into_iter()
            .map(|line| {
                (
                    line.level,
                    line.code.unwrap_or_default(),
                    line.target == crate::eventlog::TARGET,
                )
            })
            .collect()
    }

    /// Decided on 2026-11-21: a gap in a card's reading through which its
    /// rule stands ends nothing and its reading back begins nothing - one
    /// `device_emergency_on` and one `device_emergency_off` for the whole
    /// stretch, the off when the rule lets go under its exit. A rule that
    /// held with nothing to move stands as that, and says nothing either.
    #[test]
    fn a_gap_in_a_device_s_reading_ends_nothing_and_its_return_begins_nothing() {
        let card = [SensorId::new("gpu/nvidia/0/temp/core").expect("an identifier")];
        let none: [SensorId; 0] = [];
        assert_eq!(
            said_of_devices(&[
                (&card, &none, 2),
                (&none, &card, 0),
                (&card, &none, 2),
                (&none, &card, 0),
                (&none, &card, 0),
                (&none, &none, 0),
            ]),
            vec![
                ("warn".to_owned(), "device_emergency_on".to_owned(), true),
                ("info".to_owned(), "device_emergency_off".to_owned(), true),
            ]
        );
        assert_eq!(
            said_of_devices(&[(&card, &none, 0), (&none, &card, 0), (&card, &none, 0)]),
            vec![("info".to_owned(), "device_emergency_on".to_owned(), false)]
        );
        // What the status and the alarm read: standing, as it held.
        assert_eq!(
            device_holds(&[(card[0].clone(), Hold::Outputs)], (&none, &card), 0),
            vec![(card[0].clone(), Hold::Outputs)]
        );
        assert_eq!(device_holds(&[], (&none, &card), 0), vec![]);
    }

    /// A report as the samplers hand it over.
    fn a_report(
        part: Option<&str>,
        stuck_for: Option<Duration>,
        slow: Option<Duration>,
    ) -> hwcockpit_engine::sampling::Report {
        hwcockpit_engine::sampling::Report {
            prefix: "cpu/0".to_owned(),
            part: part.map(str::to_owned),
            problem: None,
            stuck_for,
            slow,
        }
    }

    /// Three intervals of a second, as the service runs.
    const KEPT: Duration = Duration::from_secs(3);

    /// One pass's worth of [`heard`] and [`back`], as the loop calls them.
    fn a_pass(
        unread: &mut logging::Faults<String>,
        reports: Vec<hwcockpit_engine::sampling::Report>,
    ) -> (Vec<Word>, Vec<String>) {
        let mut problems = Vec::new();
        let mut stuck = Vec::new();
        let words = heard(reports, KEPT, unread, &mut problems, &mut stuck);
        let returned = back(unread, &problems, &stuck);
        (words, returned)
    }

    /// The log of 2026-10-10 had 83 lines for 35 reads: a source inside a
    /// read counted as recovered on the pass that said it was stuck, and was
    /// news again on the next (ADR-0140).
    #[test]
    fn a_source_inside_a_read_is_said_once_and_said_to_be_back_once() {
        let mut unread = logging::Faults::default();
        let waited = |seconds| Some(Duration::from_secs(seconds));

        let (words, returned) = a_pass(&mut unread, vec![a_report(None, waited(4), None)]);
        assert_eq!(
            words,
            [Word::Stuck {
                who: "cpu/0".to_owned(),
                waited: Duration::from_secs(4)
            }]
        );
        assert!(returned.is_empty(), "it is not back while it is stuck");

        for seconds in 5..9 {
            let (words, returned) =
                a_pass(&mut unread, vec![a_report(None, waited(seconds), None)]);
            assert!(words.is_empty(), "a second later it is the same news");
            assert_eq!(returned, [] as [String; 0]);
        }

        // The read ends: how long it took is said, and that it is back.
        let took = Duration::from_secs(9);
        let (words, returned) = a_pass(&mut unread, vec![a_report(None, None, Some(took))]);
        assert_eq!(
            words,
            [Word::Slow {
                who: "cpu/0".to_owned(),
                took,
                stale: true
            }]
        );
        assert_eq!(returned, ["cpu/0"]);

        let (words, returned) = a_pass(&mut unread, vec![a_report(None, None, None)]);
        assert!(words.is_empty() && returned.is_empty(), "and then nothing");
    }

    /// A part and its source are two readers with two names: the cores being
    /// late says nothing about the package.
    #[test]
    fn a_part_inside_a_read_is_named_apart_from_its_source() {
        let mut unread = logging::Faults::default();
        let (words, _) = a_pass(
            &mut unread,
            vec![
                a_report(None, None, None),
                a_report(Some("cores"), Some(Duration::from_secs(5)), None),
            ],
        );
        assert_eq!(
            words,
            [Word::Stuck {
                who: "cpu/0 (cores)".to_owned(),
                waited: Duration::from_secs(5)
            }]
        );
    }

    /// Longer than the interval is worth a line; longer than the values keep
    /// is a different line.
    #[test]
    fn a_slow_pass_is_stale_only_past_what_its_values_keep() {
        let mut unread = logging::Faults::default();
        let slow = |took| vec![a_report(None, None, Some(took))];

        let (words, _) = a_pass(&mut unread, slow(Duration::from_millis(1_400)));
        assert!(matches!(words[..], [Word::Slow { stale: false, .. }]));
        let (words, _) = a_pass(&mut unread, slow(KEPT));
        assert!(matches!(words[..], [Word::Slow { stale: false, .. }]));
        let (words, _) = a_pass(&mut unread, slow(KEPT + Duration::from_millis(1)));
        assert!(matches!(words[..], [Word::Slow { stale: true, .. }]));
    }

    /// A pass that failed is a problem under the reader's own name, and one
    /// that is inside a read is not among the problems at all.
    #[test]
    fn a_failed_pass_is_a_problem_and_a_stuck_one_is_not() {
        let mut unread = logging::Faults::default();
        let mut problems = Vec::new();
        let mut stuck = Vec::new();
        let mut failed = a_report(Some("cores"), None, None);
        failed.problem = Some(BackendError::Access("refused".to_owned()));

        let words = heard(
            vec![failed, a_report(None, Some(Duration::from_secs(4)), None)],
            KEPT,
            &mut unread,
            &mut problems,
            &mut stuck,
        );

        assert_eq!(words.len(), 1);
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].0, "cpu/0 (cores)");
        assert_eq!(stuck, ["cpu/0"]);
    }

    /// A hand-back the loop asks for between the suspend and the look after
    /// the wake is refused (`Machine::restore`), and that refusal is not a
    /// hand-back that failed: no full speed, no report (found on 2026-10-19).
    #[test]
    fn a_hand_back_refused_for_the_sleep_is_no_failure() {
        use crate::restore::{Driver, Store};
        use crate::testing::{Scratch, SharedMock};
        use hwcockpit_engine::Backends;
        use hwcockpit_engine::backend::mock::MockBackend;
        use hwcockpit_platform::power::{PowerEvent, PowerHandler as _};

        let scratch = Scratch::new();
        let mock = SharedMock::new();
        let mut backends = Backends::new();
        backends
            .add(Box::new(mock.clone()))
            .expect("the simulator is the only backend here");
        let (driver, _) = Driver::start(
            Store::at(scratch.store_path(), 1_700_000_000),
            &mut backends,
        );
        let machine = Shared::new(machine::Machine::new(backends, driver));
        let _ = machine.lock().enumerate();
        let control = MockBackend::control_id();
        machine
            .lock()
            .write(&control, Duty::new(50.0))
            .expect("write");
        let mut driving: HashSet<ControlId> = HashSet::from([control.clone()]);
        let mut unreturned = logging::Faults::default();

        machine.on_power_event(PowerEvent::Suspending);
        hand_back(&machine, &control, &mut driving, &mut unreturned);
        machine.on_power_event(PowerEvent::Resumed);
        hand_back(&machine, &control, &mut driving, &mut unreturned);

        assert!(unreturned.is_empty(), "nothing to report");
        assert!(
            driving.contains(&control),
            "counted as driven until the plan is made afresh"
        );
        assert_eq!(
            mock.with(|mock| mock.restore_calls),
            1,
            "the suspend's hand-back, and no other"
        );
    }

    /// ADR-0223: a control's failed writes are counted in
    /// watched seconds, given up on at the patience, and a pass in which it
    /// did not fail starts the count again.
    #[test]
    fn failing_writes_are_counted_to_the_patience_and_from_nought_when_broken() {
        let fan = ControlId::new("lpc/x/control/1").expect("identifier");
        let other = ControlId::new("lpc/x/control/2").expect("identifier");
        let failed = |controls: &[&ControlId]| -> Vec<(ControlId, String)> {
            controls
                .iter()
                .map(|control| ((*control).clone(), "refused".to_owned()))
                .collect()
        };
        let mut failing = Failing::default();
        assert!(
            failing.count(&failed(&[&fan, &other]), 1.0, 3.0).is_empty(),
            "one second"
        );
        assert!(
            failing.count(&failed(&[&fan]), 1.0, 3.0).is_empty(),
            "two seconds"
        );
        assert_eq!(
            failing.count(&failed(&[&fan, &other]), 1.0, 3.0),
            [(fan.clone(), "refused".to_owned())],
            "three seconds for the one, one for the other, whose count broke"
        );
        failing.given_up(&fan);
        assert!(
            failing.count(&failed(&[&fan]), 1.0, 3.0).is_empty(),
            "counted afresh after it was given up on"
        );
        failing.forget();
        assert!(
            failing.count(&failed(&[&other]), 2.9, 3.0).is_empty(),
            "counted afresh after a new plan"
        );
    }

    /// What passes by itself, or has an answer of its own, does not count
    /// towards giving an output up (ADR-0223).
    #[test]
    fn only_a_write_that_fails_for_no_reason_of_its_own_counts() {
        assert!(counts_towards_giving_up(&DriveError::Backend(
            BackendError::Access("refused".to_owned())
        )));
        for passing in [
            DriveError::Blocked("unreadable".to_owned()),
            DriveError::Released,
            DriveError::Recovering { cycles: 3 },
            DriveError::Backend(BackendError::Busy("held".to_owned())),
        ] {
            assert!(!counts_towards_giving_up(&passing), "{passing}");
        }
    }

    /// The frame's row says `undriveable` for an output given up on: without
    /// a duty while its firmware has it or nothing reached it, at 100 while
    /// it runs at full - and `foreign` stays what it is (ADR-0223).
    /// A writable output of a board's chip, as a backend describes it.
    fn descriptor(id: &str) -> hwcockpit_engine::backend::ControlDescriptor {
        hwcockpit_engine::backend::ControlDescriptor {
            id: ControlId::new(id).expect("id"),
            name: id.to_owned(),
            min_duty: Duty::new(0.0),
            supports_zero: true,
            stopping_needs_release: false,
            automatic_of_its_own: false,
            no_firmware_automatic: false,
            calibrate_first: false,
            consent_first: false,
            prove_first: false,
            consented: false,
            writable: true,
            tachometer: None,
        }
    }

    #[test]
    fn an_output_given_up_on_is_marked_in_the_row() {
        let inventory = Inventory {
            sensors: Vec::new(),
            controls: [
                "lpc/x/control/1",
                "lpc/x/control/2",
                "lpc/x/control/3",
                "lpc/x/control/4",
            ]
            .into_iter()
            .map(descriptor)
            .collect(),
        };
        let row = vec![
            (Some(40.0), "curve".to_owned()),
            (Some(40.0), "curve".to_owned()),
            (None, "foreign".to_owned()),
            (Some(55.0), "curve".to_owned()),
        ];
        let given_up = [
            (inventory.controls[0].id.clone(), Undriveable::WithFirmware),
            (inventory.controls[1].id.clone(), Undriveable::AtFull),
            (inventory.controls[2].id.clone(), Undriveable::Unreached),
        ];
        assert_eq!(
            marked_undriveable(&inventory, row, &given_up),
            [
                (None, "undriveable".to_owned()),
                (Some(100.0), "undriveable".to_owned()),
                (None, "foreign".to_owned()),
                (Some(55.0), "curve".to_owned()),
            ]
        );
    }

    /// Found on 2026-11-20: an output given up on that nothing reached - its
    /// hand-back not confirmed, not at full - has a reason of its own, apart
    /// from one its firmware has, and keeps `foreign` where another program
    /// writes to it.
    #[test]
    fn an_output_given_up_on_that_nothing_reached_is_said_apart() {
        let inventory = Inventory {
            sensors: Vec::new(),
            controls: [
                "gpu/nvidia/0/cooler/0",
                "lpc/x/control/1",
                "lpc/x/control/2",
            ]
            .into_iter()
            .map(descriptor)
            .collect(),
        };
        let row = vec![
            (Some(60.0), "curve".to_owned()),
            (Some(40.0), "curve".to_owned()),
            (None, "foreign".to_owned()),
        ];
        let given_up = [
            (inventory.controls[0].id.clone(), Undriveable::Unreached),
            (inventory.controls[1].id.clone(), Undriveable::WithFirmware),
            (inventory.controls[2].id.clone(), Undriveable::Unreached),
        ];
        assert_eq!(
            marked_undriveable(&inventory, row, &given_up),
            [
                (None, "undriveable_unreached".to_owned()),
                (None, "undriveable".to_owned()),
                (None, "foreign".to_owned()),
            ]
        );
        assert_eq!(UNDRIVEABLE_UNREACHED, "undriveable_unreached");
    }

    /// Decided on 2026-11-20: the outputs that wait for a consent of their
    /// own are read off the configuration for every output, with a curve or
    /// without - a pump and an output without a speed sensor on a chip
    /// nothing has checked, not one agreed to, not one with a sensor
    /// somebody paired, not one of a proven chip
    /// (`hwcockpit_engine::plan::uncheckable`).
    #[test]
    fn the_outputs_waiting_for_their_consent_are_every_output_the_configuration_makes_so() {
        let unchecked = |id: &str| hwcockpit_engine::backend::ControlDescriptor {
            calibrate_first: true,
            tachometer: Some(SensorId::new(format!("{id}/fan")).expect("id")),
            ..descriptor(id)
        };
        let inventory = Inventory {
            sensors: Vec::new(),
            controls: vec![
                // A pump by its role, a sensor of its own notwithstanding.
                unchecked("lpc/it8688e/control/1"),
                // No speed sensor at all.
                hwcockpit_engine::backend::ControlDescriptor {
                    tachometer: None,
                    ..unchecked("lpc/it8688e/control/2")
                },
                // No sensor of the chip's, but one somebody paired.
                hwcockpit_engine::backend::ControlDescriptor {
                    tachometer: None,
                    ..unchecked("lpc/it8688e/control/3")
                },
                // Agreed to.
                hwcockpit_engine::backend::ControlDescriptor {
                    tachometer: None,
                    consented: true,
                    ..unchecked("lpc/it8688e/control/4")
                },
                // A fan with its sensor: calibrated first instead.
                unchecked("lpc/it8688e/control/5"),
                // A proven chip's output without a sensor.
                descriptor("lpc/nct6798d/control/1"),
            ],
        };
        let mut config = hwcockpit_config::Config::default();
        config.controls.insert(
            "lpc/it8688e/control/1".to_owned(),
            hwcockpit_config::ControlConfig {
                role: Some(hwcockpit_config::FanRole::Pump),
                ..hwcockpit_config::ControlConfig::default()
            },
        );
        config.controls.insert(
            "lpc/it8688e/control/3".to_owned(),
            hwcockpit_config::ControlConfig {
                paired_sensor: Some("lpc/it8688e/fan/3".to_owned()),
                ..hwcockpit_config::ControlConfig::default()
            },
        );
        let waiting = waiting_for_consent(&config, &inventory);
        assert_eq!(
            waiting.iter().map(ControlId::as_str).collect::<Vec<_>>(),
            ["lpc/it8688e/control/1", "lpc/it8688e/control/2"]
        );
    }

    /// One reason, the first, as the planner names it - now that the list is
    /// the status's as well (decided on 2026-11-21): an output without a
    /// speed sensor on a chip nothing has checked does not wait for a consent
    /// of its own where it is held back before that - this build does not
    /// write it, its chip behind an EC window waits for its own consent, or
    /// its USB device for its proof run.
    #[test]
    fn an_output_held_back_for_an_earlier_reason_waits_for_that_alone() {
        let bare = |id: &str| hwcockpit_engine::backend::ControlDescriptor {
            calibrate_first: true,
            tachometer: None,
            ..descriptor(id)
        };
        let inventory = Inventory {
            sensors: Vec::new(),
            controls: vec![
                hwcockpit_engine::backend::ControlDescriptor {
                    writable: false,
                    ..bare("lpc/it8688e/control/1")
                },
                hwcockpit_engine::backend::ControlDescriptor {
                    consent_first: true,
                    ..bare("lpc/nct6687d/control/1")
                },
                hwcockpit_engine::backend::ControlDescriptor {
                    prove_first: true,
                    ..bare("hid/arctic/control/1")
                },
                bare("lpc/it8688e/control/2"),
            ],
        };
        let waiting = waiting_for_consent(&hwcockpit_config::Config::default(), &inventory);
        assert_eq!(
            waiting.iter().map(ControlId::as_str).collect::<Vec<_>>(),
            ["lpc/it8688e/control/2"]
        );
    }

    /// In the frame: `all_full` for the outputs full speed on request was
    /// tried on, and for no other - one that waits for a consent of its own
    /// keeps its row, and so does one another program writes to, whatever
    /// the request tried.
    #[test]
    fn the_frame_says_all_full_for_what_was_run_at_full_and_nothing_else() {
        let inventory = Inventory {
            sensors: Vec::new(),
            controls: ["lpc/x/control/1", "lpc/x/control/2", "lpc/x/control/3"]
                .into_iter()
                .map(descriptor)
                .collect(),
        };
        let row = vec![
            (None, "hardware".to_owned()),
            (None, "hardware".to_owned()),
            (None, "foreign".to_owned()),
        ];
        let ran = [
            inventory.controls[0].id.clone(),
            inventory.controls[2].id.clone(),
        ];
        assert_eq!(
            at_full_on_request(&inventory, row, &ran),
            [
                (Some(100.0), "all_full".to_owned()),
                (None, "hardware".to_owned()),
                (None, "foreign".to_owned()),
            ]
        );
    }

    /// With its firmware for want of a source of the rule: a mainboard
    /// header goes back to the board's own regulation, an output whose
    /// backend says nothing regulates it once handed back - a USB device's,
    /// whose hand-back knows no temperature - runs at full (ADR-0223).
    /// By the descriptor's word, not by the front of the identifier.
    #[test]
    fn without_a_source_a_usb_output_runs_at_full_and_the_rest_go_back() {
        use hwcockpit_engine::regulation::Decision;
        let lost = |control: &str| Decision {
            control: ControlId::new(control).expect("id"),
            duty: None,
            reason: Reason::SourceLost,
        };
        let described =
            |id: &str, unregulated: bool| hwcockpit_engine::backend::ControlDescriptor {
                no_firmware_automatic: unregulated,
                ..descriptor(id)
            };
        let inventory = Inventory {
            sensors: Vec::new(),
            controls: vec![
                described("lpc/nct6798d/control/1", false),
                described("hid/arctic/0/control/3", true),
                described("hid/other/0/control/0", false),
                described("lpc/other/control/0", true),
            ],
        };
        let unregulated = without_firmware_automatic(&inventory);
        let given = |control: &str| given_for_a_lost_source(&lost(control), &unregulated);
        assert_eq!(given("lpc/nct6798d/control/1"), None);
        assert_eq!(given("hid/arctic/0/control/3"), Some(Duty::FULL));
        assert_eq!(
            given("hid/other/0/control/0"),
            None,
            "the prefix says nothing"
        );
        assert_eq!(given("lpc/other/control/0"), Some(Duty::FULL));
        // A blind USB output goes to its error behaviour as before.
        let blind = Decision {
            reason: Reason::Blind,
            ..lost("hid/arctic/0/control/3")
        };
        assert_eq!(given_for_a_lost_source(&blind, &unregulated), None);
    }

    /// A state file that could not be read is the reason nothing is taken
    /// over - after a data directory that is not the service's own, before
    /// everything else (ADR-0223, C).
    #[test]
    fn an_unreadable_state_file_is_the_second_reason_nothing_is_taken_over() {
        assert_eq!(
            or_unreadable(unarmed(false, false, false), false),
            Some("data_directory_unsafe")
        );
        assert_eq!(
            or_unreadable(unarmed(true, false, false), false),
            Some(STATE_UNREADABLE)
        );
        assert_eq!(
            or_unreadable(unarmed(true, true, true), false),
            Some(STATE_UNREADABLE)
        );
        assert_eq!(
            or_unreadable(unarmed(true, false, true), true),
            Some("unguarded")
        );
        assert_eq!(or_unreadable(unarmed(true, true, true), true), None);
    }

    /// Every output with its firmware for want of a source of the rule says
    /// so in the status's `holding` - after a release, before the plan
    /// (ADR-0223).
    #[test]
    fn a_loop_handed_back_for_a_lost_source_says_why() {
        let inventory = Inventory::default();
        let plan = Plan::default();
        assert_eq!(
            holding(&inventory, &plan, None, (false, true)).as_deref(),
            Some(SOURCE_LOST)
        );
        assert_eq!(
            holding(&inventory, &plan, None, (true, true)).as_deref(),
            Some("released")
        );
    }
}
