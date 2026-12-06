// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The board the control loop writes and the clients read.
//!
//! The one piece of shared state between the loop and the protocol, and the
//! reason a client can never delay a hand-back: a request reads from here, not
//! from the machine (`docs/02-architecture/ipc.md`).
//!
//! Cut out of `ipc.rs` by ADR-0070.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use hwcockpit_engine::Readings;
use hwcockpit_engine::backend::Inventory;
use hwcockpit_engine::model::{SensorId, SensorKind, SensorStatus};
use hwcockpit_engine::regulation::EmergencyState;
use hwcockpit_ipc::{
    ControlInfo, Frame, HeldTemperature, Layout, Notification, SensorInfo, SensorWiring,
    SystemStatus, ValueQuality, ValueState,
};

use crate::alarms::Alarms;

/// What the control loop publishes and the clients read.
#[derive(Debug)]
struct Published {
    /// Counter of the layout. Changes when the hardware does.
    layout: u64,
    /// The sensors and controls, in frame order.
    inventory: Inventory,
    /// The last cycle's readings.
    readings: Readings,
    /// Per sensor: the time of the last cycle in which its reading was
    /// valid, for a frame to say since when a value is stale or missing
    /// (ADR-0117).
    ///
    /// Kept across a new layout and never pruned. An identifier is a stable
    /// path and names the same sensor in every layout (`conventions.md`), so
    /// a sensor that comes back after waking or a rescan still has the time
    /// it was last read - the truth, where a cleared entry would claim it had
    /// never been valid in this run. It grows only by identifiers this
    /// machine has reported, which is the layout and the custom sensors
    /// anybody ever named.
    last_valid: HashMap<SensorId, u64>,
    /// Per control: the duty applied and why.
    applied: Vec<(Option<f32>, String)>,
    /// Per control, beside `applied`: the temperature its curve is holding
    /// and the sensor that was read from, where the control follows a curve
    /// that holds one (ADR-0120).
    ///
    /// With the sensor, because a frame names the temperature only where it
    /// is not the reading, and the readings are here.
    held: Vec<Option<(SensorId, f32)>>,
    /// Cycle counter, so a client can tell a gap from a repeat.
    seq: u64,
    /// When the cycle happened, in milliseconds since the Unix epoch.
    ///
    /// Taken when the readings were taken, not when a frame is sent: a client
    /// that appends live frames to a piece of history needs both to sit on the
    /// same time base, and sending happens whenever a connection gets round
    /// to it.
    at: u64,
    /// Whether the loop is regulating.
    regulating: bool,
    /// Why it is not, as a language-neutral code.
    holding: Option<String>,
    /// Outputs that are with their firmware because another program wrote to
    /// them (ADR-0065).
    ///
    /// Published here rather than asked of the hardware, like everything else
    /// on this board: a request must never take the hardware lock, or a client
    /// could delay a hand-back (`ipc.md`).
    displaced: Vec<String>,
    /// The sources whose bus another program holds (ADR-0083).
    busy: Vec<String>,
    /// The outputs that wait for their calibration (ADR-0173).
    unchecked: Vec<String>,
    /// The outputs that wait for a consent to their takeover because
    /// nothing can check them beforehand (ADR-0252).
    uncheckable: Vec<String>,
    /// The outputs that wait for consent (ADR-0173).
    awaiting_consent: Vec<String>,
    /// The USB outputs waiting for their device's proof run (ADR-0182).
    unproven: Vec<String>,
    /// The curves' temperatures that stand still (ADR-0212).
    frozen: Vec<String>,
    /// Outputs given up on after their writes kept failing (ADR-0223).
    undriveable: Vec<String>,
    /// Whether every output was run at full on request without a saved
    /// state (ADR-0223).
    all_full: bool,
    /// The current cycle's frame as it goes on the wire, and the cycle it
    /// belongs to.
    ///
    /// Built by the first connection that asks for this cycle and handed to
    /// every other one as it stands. Each connection used to build the frame
    /// and serialise it twice, under this lock, every cycle; now one does it
    /// once, and nobody does when nobody is subscribed.
    encoded: Option<(u64, Arc<[u8]>)>,
    /// What the emergency rule is doing (ADR-0020, ADR-0059).
    ///
    /// The state and not a flag: "in force" is one of four things it can be,
    /// and the other three were invisible to a client until ADR-0059. The
    /// protocol's `emergency_state` is this, and its `emergency` is read off
    /// this and the count below together (`Board::status`), so they cannot
    /// disagree.
    emergency: EmergencyState,
    /// How many outputs the rule moved in the cycle published - to 100 %, or
    /// back to their own automatic (`control::moved_by_the_rule`, ADR-0139,
    /// ADR-0175). Set together with the state
    /// above, and what the status's `emergency` and `emergency_controls`
    /// are read off: an emergency is the rule holding with this above
    /// nought - or a device's rule standing through a gap after it moved
    /// outputs (`emergency_bridged` below).
    emergency_moved: usize,
    /// The sources of the devices' rules that held in the cycle published
    /// (ADR-0253), or stood through a gap in their reading (decided on
    /// 2026-11-21): an emergency as the processor's rule is, while it moves
    /// something - set together with the two above.
    emergency_devices: Vec<String>,
    /// Whether a device's rule that stands through a gap in its reading had
    /// outputs moved before the gap (`control::device_holds`; decided on
    /// 2026-11-21): the emergency stands, although nothing is moved for it
    /// in the cycle published and the count above may be nought.
    emergency_bridged: bool,
    /// When the service started.
    started: Instant,
}

impl Published {
    /// Notes the cycle's time for every sensor of the layout whose reading
    /// is valid in it (ADR-0117).
    ///
    /// Every cycle, whether anybody is subscribed or not: a window that
    /// connects while a sensor is stale is to be told since when, and only
    /// the cycles can say. Allocates only for an identifier seen valid for
    /// the first time, so a steady cycle does not (NF-004).
    fn remember_valid(&mut self) {
        let Self {
            inventory,
            readings,
            last_valid,
            at,
            ..
        } = self;
        for sensor in &inventory.sensors {
            if readings
                .get(&sensor.id)
                .is_some_and(|reading| reading.status == SensorStatus::Valid)
            {
                match last_valid.get_mut(&sensor.id) {
                    Some(when) => *when = *at,
                    None => {
                        last_valid.insert(sensor.id.clone(), *at);
                    }
                }
            }
        }
    }
}

/// The board the control loop writes to and the clients read from.
#[derive(Debug, Clone)]
pub(crate) struct Board {
    published: Arc<Mutex<Published>>,
    /// Set when a cycle is published, so a connection can sleep on it.
    ///
    /// A connection thread has to notice two unrelated things: a request
    /// arriving on its pipe, and a fresh frame appearing here. The first is a
    /// handle the kernel signals; a `Mutex` is not, which is why this loop used
    /// to wake fifty times a second and look. With an event beside the mutex,
    /// both are handles and the thread can be handed the pair and put to
    /// sleep.
    ///
    /// One event per connection, set by the loop and reset by its connection
    /// only.
    ///
    /// It was one event for all of them, manual reset so that every
    /// connection would hear it - and every connection reset it before it
    /// read. A connection that reset it while another had not woken yet took
    /// the news from the other, which then slept until its patience ran out:
    /// a second and a half of a chart standing still, and a frame skipped.
    /// Held weakly: a connection that ends drops its event, and the next
    /// cycle forgets it.
    ///
    /// A connection the system would not give an event has none here, and
    /// paces itself the way it did before - which is worse and not wrong.
    #[cfg(windows)]
    listeners: Arc<Mutex<Vec<std::sync::Weak<hwcockpit_platform::waitable::Event>>>>,
    /// The alarms the service holds (ADR-0105).
    ///
    /// On the board because both sides reach it here: the loop raises and
    /// clears them, a client reads them with the status and acknowledges them.
    /// Behind a lock of its own and not the one above, so that acknowledging
    /// does not wait for a frame to be built.
    alarms: Alarms,
    /// Whether somebody asked for every output at full without a saved state
    /// (`controls.full`, ADR-0223), until the loop takes the request.
    ///
    /// Here because both sides reach the board, as with the alarms: the
    /// protocol leaves the request, the loop carries it out at the top of
    /// its next pass under the hardware lock, and no protocol thread touches
    /// the hardware.
    full_asked: Arc<AtomicBool>,
}

impl Board {
    /// A board with nothing on it yet.
    pub(crate) fn new() -> Self {
        Self {
            #[cfg(windows)]
            listeners: Arc::new(Mutex::new(Vec::new())),
            alarms: Alarms::default(),
            full_asked: Arc::new(AtomicBool::new(false)),
            published: Arc::new(Mutex::new(Published {
                layout: 0,
                inventory: Inventory::default(),
                readings: Readings::new(),
                last_valid: HashMap::new(),
                applied: Vec::new(),
                held: Vec::new(),
                seq: 0,
                at: 0,
                regulating: false,
                holding: Some("starting".to_owned()),
                displaced: Vec::new(),
                busy: Vec::new(),
                unchecked: Vec::new(),
                uncheckable: Vec::new(),
                awaiting_consent: Vec::new(),
                unproven: Vec::new(),
                frozen: Vec::new(),
                undriveable: Vec::new(),
                all_full: false,
                encoded: None,
                emergency: EmergencyState::Unarmed,
                emergency_moved: 0,
                emergency_devices: Vec::new(),
                emergency_bridged: false,
                started: Instant::now(),
            })),
        }
    }

    /// An event of this connection's own, set with every cycle published.
    ///
    /// The connection resets it at the top of a pass, before it reads the
    /// board, so that a cycle published while it reads is still signalled
    /// when it comes to sleep - and resetting its own touches nobody else's.
    #[cfg(windows)]
    pub(crate) fn listen(&self) -> Option<Arc<hwcockpit_platform::waitable::Event>> {
        let event = Arc::new(hwcockpit_platform::waitable::Event::create().ok()?);
        self.listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Arc::downgrade(&event));
        Some(event)
    }

    /// Publishes what the hardware offers, which is also the frame order.
    ///
    /// Bumps the layout counter, so that a client holding the old order stops
    /// reading values against it (`ipc.md`, section 5).
    pub(crate) fn set_layout(&self, inventory: Inventory) {
        let mut published = self.write();
        published.layout += 1;
        published.inventory = inventory;
        published.applied.clear();
        published.held.clear();
    }

    /// Publishes a new order, unless it is the one already published.
    ///
    /// The configuration is saved for many reasons, and most of them leave
    /// the custom sensors - and so the order - as they were (ADR-0022). A
    /// client sent to ask for an order that did not change would only ask for
    /// nothing. Answers whether it changed.
    pub(crate) fn update_layout(&self, inventory: Inventory) -> bool {
        let mut published = self.write();
        if published.inventory == inventory {
            return false;
        }
        published.layout += 1;
        published.inventory = inventory;
        published.applied.clear();
        published.held.clear();
        true
    }

    /// Whether the sensor of that identifier is a temperature - `None` when
    /// this machine does not report it.
    pub(crate) fn is_temperature(&self, id: &str) -> Option<bool> {
        self.read()
            .inventory
            .sensors
            .iter()
            .find(|sensor| sensor.id.as_str() == id)
            .map(|sensor| sensor.kind == SensorKind::Temperature)
    }

    /// The identifiers of every temperature this machine reports.
    ///
    /// For the limits of ADR-0109: a drive reports its warning temperature
    /// for itself, and it holds for each of its temperatures.
    pub(crate) fn temperatures(&self) -> Vec<String> {
        self.read()
            .inventory
            .sensors
            .iter()
            .filter(|sensor| sensor.kind == SensorKind::Temperature)
            .map(|sensor| sensor.id.as_str().to_owned())
            .collect()
    }

    /// Publishes one cycle.
    pub(crate) fn set_cycle(
        &self,
        at: u64,
        readings: Readings,
        applied: Vec<(Option<f32>, String)>,
        held: Vec<Option<(SensorId, f32)>>,
        regulating: bool,
        (holding, displaced): (Option<String>, Vec<String>),
    ) {
        let mut published = self.write();
        published.seq += 1;
        published.at = at;
        published.readings = readings;
        published.remember_valid();
        published.applied = applied;
        published.held = held;
        published.regulating = regulating;
        published.holding = holding;
        published.displaced = displaced;
        drop(published);

        // After the lock, not under it: whoever wakes wants to read what was
        // just written, and waking them while it is still held would have them
        // queue for it.
        #[cfg(windows)]
        self.listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|listener| {
                listener.upgrade().is_some_and(|event| {
                    event.set();
                    true
                })
            });
    }

    /// The outputs another program has taken over (ADR-0065).
    pub(crate) fn displaced(&self) -> Vec<String> {
        self.read().displaced.clone()
    }

    /// What the last cycle published per control, for a test to look at.
    ///
    /// The frame is assembled per connection; this is the row it is assembled
    /// from, so a test can ask what a window would be shown without opening a
    /// pipe.
    #[cfg(test)]
    pub(crate) fn read_for_test(&self) -> Vec<(Option<f32>, String)> {
        self.read().applied.clone()
    }

    /// Publishes what the processor's emergency rule is doing (ADR-0059),
    /// which devices' rules hold or stand through a gap in their reading
    /// (ADR-0253; decided on 2026-11-21), how many outputs the rules moved
    /// (ADR-0139, ADR-0175), and whether a rule that stands moved some
    /// before its gap - all of one cycle, under one lock, so that no status
    /// can pair the state of one with the count of another.
    pub(crate) fn set_emergency(
        &self,
        state: EmergencyState,
        devices: Vec<String>,
        (moved, bridged): (usize, bool),
    ) {
        let mut published = self.write();
        published.emergency = state;
        published.emergency_devices = devices;
        published.emergency_moved = moved;
        published.emergency_bridged = bridged;
    }

    /// Asks for every output at full without a saved state (`controls.full`,
    /// ADR-0223). Asking twice before the loop gets round to it is one
    /// request.
    pub(crate) fn ask_all_full(&self) {
        self.full_asked.store(true, Ordering::Release);
    }

    /// Whether every output at full was asked for since the last look, and
    /// forgets it.
    pub(crate) fn take_all_full(&self) -> bool {
        self.full_asked.swap(false, Ordering::AcqRel)
    }

    /// The alarms, for the loop to keep and a client to acknowledge
    /// (ADR-0105).
    pub(crate) fn alarms(&self) -> &Alarms {
        &self.alarms
    }

    /// Publishes which sources' bus another program holds (ADR-0083).
    pub(crate) fn set_busy(&self, busy: Vec<String>) {
        self.write().busy = busy;
    }

    /// The sources whose bus another program holds, as last published.
    pub(crate) fn busy(&self) -> Vec<String> {
        self.read().busy.clone()
    }

    /// Publishes which outputs wait for their calibration (ADR-0173).
    pub(crate) fn set_unchecked(&self, unchecked: Vec<String>) {
        self.write().unchecked = unchecked;
    }

    /// Publishes which outputs wait for a consent to their takeover because
    /// nothing can check them beforehand (ADR-0252): every output of the
    /// machine that does, with a curve or without
    /// (`crate::control::waiting_for_consent`, decided on 2026-11-21).
    pub(crate) fn set_uncheckable(&self, uncheckable: Vec<String>) {
        self.write().uncheckable = uncheckable;
    }

    /// Whether `control` was published last as waiting until somebody agrees
    /// to its takeover (ADR-0252) - what `controls.consent` asks before it
    /// keeps a consent to one output, and what refuses its calibration and
    /// its identification (`uncheckable` in `handlers/calibration.rs`).
    pub(crate) fn waits_for_consent(&self, control: &str) -> bool {
        self.read()
            .uncheckable
            .iter()
            .any(|waiting| waiting == control)
    }

    /// Publishes which outputs wait for consent (ADR-0173).
    pub(crate) fn set_awaiting_consent(&self, awaiting: Vec<String>) {
        self.write().awaiting_consent = awaiting;
    }

    /// The USB outputs that wait for their device's proof run before they
    /// are regulated (ADR-0182), as the plan names them.
    pub(crate) fn set_unproven(&self, unproven: Vec<String>) {
        self.write().unproven = unproven;
    }

    /// The temperatures the curves follow that stand still (ADR-0212), as
    /// the loop's watch finds them.
    pub(crate) fn set_frozen(&self, frozen: Vec<String>) {
        self.write().frozen = frozen;
    }

    /// Publishes the outputs given up on after their writes kept failing,
    /// and whether every output was run at full on request without a saved
    /// state (ADR-0223) - both as the machine holds them, read
    /// under the lock the loop took for the frame.
    pub(crate) fn set_undriveable(&self, undriveable: Vec<String>, all_full: bool) {
        let mut published = self.write();
        published.undriveable = undriveable;
        published.all_full = all_full;
    }

    /// The outputs given up on after their writes kept failing, as last
    /// published (ADR-0223): what `controls.reclaim` takes back beside
    /// the displaced ones.
    pub(crate) fn undriveable(&self) -> Vec<String> {
        self.read().undriveable.clone()
    }

    fn read(&self) -> MutexGuard<'_, Published> {
        self.published
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self) -> MutexGuard<'_, Published> {
        self.published
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The layout as the protocol describes it.
    pub(super) fn layout(&self) -> Layout {
        let published = self.read();
        Layout {
            layout: published.layout,
            sensors: published
                .inventory
                .sensors
                .iter()
                .map(|sensor| SensorInfo {
                    id: sensor.id.as_str().to_owned(),
                    kind: kind_name(sensor.kind).to_owned(),
                    name: sensor.name.clone(),
                    // Filled in by `marked`, which knows the chips; the board
                    // itself does not.
                    trust: None,
                    wiring: sensor.wiring.as_ref().map(|wired| SensorWiring {
                        pin: wired.pin.clone(),
                        unconnected: wired.unconnected,
                        divided: wired.divided,
                    }),
                })
                .collect(),
            controls: published
                .inventory
                .controls
                .iter()
                .map(|control| ControlInfo {
                    id: control.id.as_str().to_owned(),
                    name: control.name.clone(),
                    min_duty: control.min_duty.percent(),
                    supports_zero: control.supports_zero,
                    stopping_needs_release: control.stopping_needs_release,
                    no_firmware_automatic: control.no_firmware_automatic,
                    writable: control.writable,
                    // Filled in by `marked`, as for the sensors.
                    trust: None,
                    writing: None,
                    tachometer: control
                        .tachometer
                        .as_ref()
                        .map(|sensor| sensor.as_str().to_owned()),
                })
                .collect(),
        }
    }

    /// The cycle counter, for a client that is starting to watch.
    ///
    /// An accessor rather than a look inside: the cut of ADR-0070 showed the
    /// protocol reaching into `Published` for two numbers, and a field that
    /// leaves this file is a field that grows callers.
    pub(super) fn seq(&self) -> u64 {
        self.read().seq
    }

    /// The layout counter, which changes when the hardware does.
    pub(crate) fn layout_number(&self) -> u64 {
        self.read().layout
    }

    /// The frame to send, if this client has not had this one already.
    ///
    /// The sequence number decides before anything is built, and under the
    /// same lock rather than in a second look. Building a frame is a lookup
    /// per sensor, a vector of them, and a string per control - and a
    /// connection thread asks every 20 ms while the loop publishes once a
    /// second, so forty-nine out of fifty frames used to be built and thrown
    /// away, per connected client.
    ///
    /// That is why the question is asked here and not at the call site: the
    /// cheap half and the expensive half belong together, or the next caller
    /// along writes the expensive one on its own again.
    ///
    /// The frame comes as the bytes that go on the wire - a framed
    /// `sensors.frame` notification - and the same bytes for every connection
    /// that asks for this cycle. `None` as well in the case that
    /// cannot happen with this model, a frame that cannot be serialised: a
    /// cycle without a frame is followed by the next one.
    pub(crate) fn frame_after(&self, sent: u64) -> Option<(u64, Arc<[u8]>)> {
        let mut published = self.write();
        if published.seq == sent {
            return None;
        }
        if let Some((seq, bytes)) = &published.encoded
            && *seq == published.seq
        {
            return Some((*seq, Arc::clone(bytes)));
        }
        let (seq, frame) = Self::frame_of(&published);
        let notification = Notification::new("sensors.frame", serde_json::to_value(&frame).ok()?);
        let payload = serde_json::to_vec(&notification).ok()?;
        let bytes: Arc<[u8]> = hwcockpit_ipc::encode(&payload).ok()?.into();
        published.encoded = Some((seq, Arc::clone(&bytes)));
        Some((seq, bytes))
    }

    /// The current frame, and the sequence number it belongs to.
    ///
    /// Crate-wide so a test of the loop can read what a window would, and so
    /// `proof.start` can see where an output stands and who drives it
    /// (ADR-0173).
    pub(crate) fn frame(&self) -> (u64, Frame) {
        Self::frame_of(&self.read())
    }

    /// The frame a published state describes.
    ///
    /// `s` holds a number for a valid reading and `null` for any other,
    /// exactly as before ADR-0117, so a client that reads only `s` is told
    /// what it always was. What is the matter with each `null` goes beside
    /// it in `q`: stale with its last value, or missing, and since when the
    /// sensor has not been valid.
    ///
    /// `c` likewise is what it was before ADR-0120, and `h` beside it names
    /// the temperature an output's curve is holding - in every cycle in which
    /// it holds one, also where that is what its sensor reads (ADR-0124):
    /// whether there is one to name is the curve's to say (only a curve with
    /// a hysteresis has one, `Curve::held_temperature`), and the frame
    /// names what it is handed. Until ADR-0124 an entry that equalled the
    /// reading was left out, and the band drawn round it went and came back
    /// every few seconds on a sensor that reads in whole degrees.
    fn frame_of(published: &Published) -> (u64, Frame) {
        let sensors = &published.inventory.sensors;
        let mut values = Vec::with_capacity(sensors.len());
        let mut quality = Vec::new();
        for (index, sensor) in sensors.iter().enumerate() {
            let reading = published.readings.get(&sensor.id);
            let (state, last) = match reading {
                Some(reading) if reading.status == SensorStatus::Valid => {
                    values.push(Some(reading.value));
                    continue;
                }
                // A stale reading keeps the value it had (`sampling.rs`,
                // `plausibility.rs`). One without a number - which neither
                // of them makes - would be a stale nothing, and is said as
                // what it is: missing.
                Some(reading)
                    if reading.status == SensorStatus::Stale && reading.value.is_finite() =>
                {
                    (ValueState::Stale, Some(reading.value))
                }
                _ => (ValueState::Missing, None),
            };
            values.push(None);
            quality.push(ValueQuality {
                index,
                state,
                last,
                since: published.last_valid.get(&sensor.id).copied(),
            });
        }

        let mut held = Vec::new();
        for (index, entry) in published.held.iter().enumerate() {
            let Some((_, celsius)) = entry else {
                continue;
            };
            held.push(HeldTemperature {
                index,
                celsius: *celsius,
            });
        }

        (
            published.seq,
            Frame {
                seq: published.seq,
                t: published.at,
                layout: published.layout,
                s: values,
                c: published.applied.clone(),
                q: quality,
                h: held,
            },
        )
    }

    /// The status as the protocol describes it.
    pub(crate) fn status(&self) -> SystemStatus {
        let published = self.read();
        // An emergency is the rule moving something (ADR-0139). While it
        // holds and holds no output, `emergency` is `false` and the state
        // below still says `active`: that pair is what lets a page say the
        // processor is at the rule's threshold without any program raising
        // an emergency. The count is nought unless the rule holds - only
        // then does a frame's row carry the reason it is counted from - and
        // it is asked beside the state all the same, so that this line
        // reads as the decision does. A device's rule that holds is a rule
        // that holds (ADR-0253). And one that stands through a gap in its
        // reading after it moved outputs is still that emergency, with
        // nothing moved for it in this cycle - the one case of `emergency`
        // beside a count of nought (decided on 2026-11-21).
        let moved = if published.emergency == EmergencyState::Active
            || !published.emergency_devices.is_empty()
        {
            published.emergency_moved
        } else {
            0
        };
        SystemStatus {
            regulating: published.regulating,
            holding: published.holding.clone(),
            emergency: moved > 0 || published.emergency_bridged,
            emergency_state: published.emergency.code().to_owned(),
            // Always said, also as nought: its presence is how a client
            // knows a service that decides (`SystemStatus` in
            // `crates/hwcockpit-ipc/src/protocol.rs`).
            emergency_controls: Some(u32::try_from(moved).unwrap_or(u32::MAX)),
            emergency_devices: published.emergency_devices.clone(),
            uptime_s: published.started.elapsed().as_secs(),
            cycles: published.seq,
            // Not the board's to know: the profile is configuration, and the
            // dispatcher adds it from there. Same for the seal.
            active_profile: None,
            config_sealed: None,
            config_too_new: None,
            busy: published.busy.clone(),
            unchecked: published.unchecked.clone(),
            uncheckable: published.uncheckable.clone(),
            awaiting_consent: published.awaiting_consent.clone(),
            unproven: published.unproven.clone(),
            frozen: published.frozen.clone(),
            undriveable: published.undriveable.clone(),
            all_full: published.all_full,
            alarms: self.alarms.list(),
            // Not the board's either: a fact about the process, asked of
            // Windows when the status is (`status_of`, ADR-0137).
            process_memory_bytes: None,
        }
    }
}

/// Name of a sensor kind on the wire.
fn kind_name(kind: SensorKind) -> &'static str {
    match kind {
        SensorKind::Temperature => "temperature",
        SensorKind::Speed => "speed",
        SensorKind::Voltage => "voltage",
        SensorKind::Load => "load",
        SensorKind::Clock => "clock",
        SensorKind::Power => "power",
        SensorKind::Throughput => "throughput",
        SensorKind::Data => "data",
        SensorKind::Count => "count",
        SensorKind::Duration => "duration",
        SensorKind::Signal => "signal",
        SensorKind::Current => "current",
        SensorKind::Flow => "flow",
        SensorKind::Energy => "energy",
        SensorKind::Level => "level",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use hwcockpit_engine::model::SensorValue;

    /// ADR-0212: the curves' temperatures that stand still reach the
    /// status, and leave it again; none is no field at all.
    #[test]
    fn the_still_sources_are_in_the_status() {
        let board = Board::new();
        assert_eq!(board.status().frozen, [] as [String; 0]);

        board.set_frozen(vec!["lpc/x/temp/1".to_owned()]);
        let status = serde_json::to_value(board.status()).expect("serialises");
        assert_eq!(status["frozen"], serde_json::json!(["lpc/x/temp/1"]));

        board.set_frozen(Vec::new());
        let status = serde_json::to_value(board.status()).expect("serialises");
        assert!(status.get("frozen").is_none(), "{status}");
    }

    /// Every connection hears a cycle, whichever of them is first to read it.
    #[test]
    #[cfg(windows)]
    fn one_connection_taking_the_news_leaves_it_for_the_others() {
        let board = Board::new();
        let first = board.listen().expect("an event");
        let second = board.listen().expect("an event");

        board.set_cycle(
            1,
            Readings::new(),
            Vec::new(),
            Vec::new(),
            true,
            (None, Vec::new()),
        );
        first.reset();
        assert!(second.is_set(), "the second has not read it yet");
        assert!(!first.is_set());

        // A connection that has ended is forgotten, not set for ever.
        drop(second);
        board.set_cycle(
            2,
            Readings::new(),
            Vec::new(),
            Vec::new(),
            true,
            (None, Vec::new()),
        );
        assert!(first.is_set());
        assert_eq!(
            board
                .listeners
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .len(),
            1
        );
    }

    const TEMP: &str = "mock/board/temp/1";
    const FAN: &str = "mock/board/fan/1";

    fn id(text: &str) -> SensorId {
        SensorId::new(text).expect("identifier")
    }

    /// A board laid out with a temperature and a fan, in that order.
    fn two_sensors() -> Board {
        use hwcockpit_engine::backend::SensorDescriptor;

        let board = Board::new();
        board.set_layout(Inventory {
            sensors: [(TEMP, SensorKind::Temperature), (FAN, SensorKind::Speed)]
                .into_iter()
                .map(|(sensor, kind)| SensorDescriptor {
                    wiring: None,
                    id: id(sensor),
                    kind,
                    name: "Sensor".to_owned(),
                })
                .collect(),
            controls: Vec::new(),
        });
        board
    }

    /// One cycle at `at` with the readings given; a sensor left out has none.
    fn cycle(board: &Board, at: u64, readings: &[(&str, SensorValue)]) -> Frame {
        let mut set = Readings::new();
        for (sensor, value) in readings {
            set.set(id(sensor), *value);
        }
        board.set_cycle(at, set, Vec::new(), Vec::new(), true, (None, Vec::new()));
        board.frame().1
    }

    fn stale(value: f64) -> SensorValue {
        SensorValue {
            value,
            status: SensorStatus::Stale,
        }
    }

    /// The frame as a client reads it off the pipe.
    fn on_the_wire(board: &Board) -> serde_json::Value {
        let (_, bytes) = board.frame_after(0).expect("a frame is due");
        let mut decoder = hwcockpit_ipc::Decoder::new();
        decoder.push(&bytes);
        let payload = decoder.next_frame().expect("framed").expect("whole");
        let notification: Notification = serde_json::from_slice(&payload).expect("notification");
        notification.params
    }

    /// A healthy machine's frame is the frame it was before ADR-0117: no
    /// `q`, not even an empty one.
    #[test]
    fn a_frame_of_valid_values_says_nothing_more() {
        let board = two_sensors();
        let frame = cycle(
            &board,
            1000,
            &[
                (TEMP, SensorValue::valid(47.5)),
                (FAN, SensorValue::valid(1210.0)),
            ],
        );
        assert_eq!(frame.s, vec![Some(47.5), Some(1210.0)]);
        assert_eq!(frame.q, [] as [ValueQuality; 0]);

        let wire = on_the_wire(&board);
        assert!(wire.get("q").is_none(), "{wire}");
    }

    /// A stale value stays `null` in `s` and is said in `q`, with its last
    /// value and the time of the last frame in which it was valid.
    #[test]
    fn a_stale_value_says_its_last_value_and_since_when() {
        let board = two_sensors();
        cycle(
            &board,
            1000,
            &[
                (TEMP, SensorValue::valid(47.0)),
                (FAN, SensorValue::valid(1210.0)),
            ],
        );
        cycle(
            &board,
            2000,
            &[
                (TEMP, SensorValue::valid(47.5)),
                (FAN, SensorValue::valid(1210.0)),
            ],
        );
        let frame = cycle(
            &board,
            3000,
            &[(TEMP, stale(47.5)), (FAN, SensorValue::valid(1200.0))],
        );

        assert_eq!(frame.s, vec![None, Some(1200.0)], "s is as it was");
        assert_eq!(
            frame.q,
            vec![ValueQuality {
                index: 0,
                state: ValueState::Stale,
                last: Some(47.5),
                since: Some(2000),
            }]
        );

        // Still the last valid frame's time a cycle later, not the stale one's.
        let later = cycle(
            &board,
            4000,
            &[(TEMP, stale(47.5)), (FAN, SensorValue::valid(1200.0))],
        );
        assert_eq!(later.q[0].since, Some(2000));

        let wire = on_the_wire(&board);
        assert_eq!(
            wire["q"],
            serde_json::json!([{"index": 0, "state": "stale", "last": 47.5, "since": 2000}])
        );
    }

    /// A value that has never been there is missing, with no time; one that
    /// went away says when it was last valid.
    #[test]
    fn a_missing_value_says_since_when_only_if_it_ever_was_valid() {
        let board = two_sensors();
        let frame = cycle(
            &board,
            1000,
            &[
                (TEMP, SensorValue::valid(47.5)),
                (FAN, SensorValue::unavailable()),
            ],
        );
        assert_eq!(frame.s, vec![Some(47.5), None]);
        assert_eq!(
            frame.q,
            vec![ValueQuality {
                index: 1,
                state: ValueState::Missing,
                last: None,
                since: None,
            }]
        );
        let wire = on_the_wire(&board);
        assert_eq!(
            wire["q"],
            serde_json::json!([{"index": 1, "state": "missing"}])
        );

        // Not in the readings at all is missing too; the temperature was
        // valid a cycle ago.
        let frame = cycle(&board, 2000, &[]);
        assert_eq!(frame.s, vec![None, None]);
        assert_eq!(frame.q[0].state, ValueState::Missing);
        assert_eq!(frame.q[0].since, Some(1000));
        assert_eq!(frame.q[1].since, None);
    }

    /// A value valid again leaves `q`; nothing of its trouble lingers.
    #[test]
    fn a_value_valid_again_leaves_the_list() {
        let board = two_sensors();
        cycle(
            &board,
            1000,
            &[
                (TEMP, SensorValue::valid(47.5)),
                (FAN, SensorValue::valid(1210.0)),
            ],
        );
        let troubled = cycle(&board, 2000, &[(TEMP, stale(47.5))]);
        assert_eq!(troubled.q.len(), 2);

        let healthy = cycle(
            &board,
            3000,
            &[
                (TEMP, SensorValue::valid(48.0)),
                (FAN, SensorValue::valid(1190.0)),
            ],
        );
        assert_eq!(healthy.s, vec![Some(48.0), Some(1190.0)]);
        assert_eq!(healthy.q, [] as [ValueQuality; 0]);
    }

    /// The time a sensor was last valid survives a new layout: its
    /// identifier names the same sensor there, and the indices follow the
    /// new order.
    #[test]
    fn since_when_survives_a_new_layout() {
        use hwcockpit_engine::backend::SensorDescriptor;

        let board = two_sensors();
        cycle(
            &board,
            1000,
            &[
                (TEMP, SensorValue::valid(47.5)),
                (FAN, SensorValue::valid(1210.0)),
            ],
        );
        // Detected again in the other order, as after waking.
        board.set_layout(Inventory {
            sensors: [(FAN, SensorKind::Speed), (TEMP, SensorKind::Temperature)]
                .into_iter()
                .map(|(sensor, kind)| SensorDescriptor {
                    wiring: None,
                    id: id(sensor),
                    kind,
                    name: "Sensor".to_owned(),
                })
                .collect(),
            controls: Vec::new(),
        });
        let frame = cycle(&board, 2000, &[(FAN, SensorValue::valid(1200.0))]);
        assert_eq!(
            frame.q,
            vec![ValueQuality {
                index: 1,
                state: ValueState::Missing,
                last: None,
                since: Some(1000),
            }]
        );
    }

    /// A board laid out with a temperature and two outputs, which the tests
    /// of ADR-0120 publish cycles on.
    fn two_outputs() -> Board {
        use hwcockpit_engine::backend::{ControlDescriptor, SensorDescriptor};
        use hwcockpit_engine::model::{ControlId, Duty};

        let board = Board::new();
        board.set_layout(Inventory {
            sensors: vec![SensorDescriptor {
                wiring: None,
                id: id(TEMP),
                kind: SensorKind::Temperature,
                name: "Sensor".to_owned(),
            }],
            controls: ["mock/board/control/1", "mock/board/control/2"]
                .into_iter()
                .map(|control| ControlDescriptor {
                    id: ControlId::new(control).expect("identifier"),
                    name: "Fan".to_owned(),
                    min_duty: Duty::new(20.0),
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
                })
                .collect(),
        });
        board
    }

    /// One cycle in which both outputs follow a curve, the temperature reads
    /// `reading` and the outputs' curves hold what `held` says.
    fn holding(board: &Board, reading: SensorValue, held: [Option<f32>; 2]) -> Frame {
        let mut readings = Readings::new();
        readings.set(id(TEMP), reading);
        board.set_cycle(
            1000,
            readings,
            vec![(Some(40.0), "curve".to_owned()); 2],
            held.into_iter()
                .map(|celsius| celsius.map(|celsius| (id(TEMP), celsius)))
                .collect(),
            true,
            (None, Vec::new()),
        );
        board.frame().1
    }

    /// The layout carries what the backend says of an output's hand-back
    /// (ADR-0223): `no_firmware_automatic` where it is set, and nothing
    /// where it is not.
    #[test]
    fn the_layout_says_which_output_nothing_regulates_once_handed_back() {
        use hwcockpit_engine::backend::ControlDescriptor;
        use hwcockpit_engine::model::{ControlId, Duty};

        let board = Board::new();
        board.set_layout(Inventory {
            sensors: Vec::new(),
            controls: [("lpc/x/control/0", false), ("hid/y/0/control/0", true)]
                .into_iter()
                .map(|(control, unregulated)| ControlDescriptor {
                    id: ControlId::new(control).expect("identifier"),
                    name: "Fan".to_owned(),
                    min_duty: Duty::new(20.0),
                    supports_zero: true,
                    stopping_needs_release: false,
                    automatic_of_its_own: false,
                    no_firmware_automatic: unregulated,
                    calibrate_first: false,
                    consent_first: false,
                    prove_first: false,
                    consented: false,
                    writable: true,
                    tachometer: None,
                })
                .collect(),
        });
        let layout = board.layout();
        assert!(!layout.controls[0].no_firmware_automatic);
        assert!(layout.controls[1].no_firmware_automatic);
        let wire = serde_json::to_value(&layout).expect("serialises");
        assert!(
            wire["controls"][0].get("no_firmware_automatic").is_none(),
            "{wire}"
        );
        assert_eq!(wire["controls"][1]["no_firmware_automatic"], true);
    }

    /// A frame in which no curve holds anything is the frame it was before
    /// ADR-0120: no `h`, not even an empty one - and it reads as a frame
    /// that holds nothing.
    #[test]
    fn a_frame_in_which_nothing_is_held_says_nothing_more() {
        let board = two_outputs();
        let frame = holding(&board, SensorValue::valid(52.0), [None, None]);
        assert_eq!(frame.h, [] as [HeldTemperature; 0]);

        let wire = on_the_wire(&board);
        assert!(wire.get("h").is_none(), "{wire}");
        let read: Frame = serde_json::from_value(wire).expect("a frame without the field");
        assert_eq!(read.held(0), None);
    }

    /// A curve that holds a temperature other than the reading is named, by
    /// its output's position in `c` and with the degrees it holds.
    #[test]
    fn a_held_temperature_apart_from_the_reading_is_named() {
        let board = two_outputs();
        let frame = holding(&board, SensorValue::valid(53.5), [None, Some(52.0)]);
        assert_eq!(
            frame.h,
            vec![HeldTemperature {
                index: 1,
                celsius: 52.0,
            }]
        );
        assert_eq!(frame.c.len(), 2, "c is as it was");

        let wire = on_the_wire(&board);
        assert_eq!(
            wire["h"],
            serde_json::json!([{"index": 1, "celsius": 52.0}])
        );
    }

    /// A curve that holds exactly what its sensor reads is named all the
    /// same (ADR-0124): it still holds it, and the band round it is to stand
    /// for as long as it does. Until then it was left out, and the band went
    /// whenever the reading landed on what was held.
    #[test]
    fn a_held_temperature_that_is_the_reading_is_named_as_well() {
        let board = two_outputs();
        let frame = holding(&board, SensorValue::valid(47.3), [Some(47.3), Some(47.3)]);
        assert_eq!(frame.held(0), Some(47.3));
        assert_eq!(frame.held(1), Some(47.3));

        let wire = on_the_wire(&board);
        assert_eq!(wire["h"].as_array().map(Vec::len), Some(2), "{wire}");
    }

    /// Where the sensor has no valid reading, what the curve holds is named:
    /// during the grace period it is the only thing that says what the duty
    /// was read off.
    #[test]
    fn a_held_temperature_is_named_while_its_sensor_has_no_valid_reading() {
        let board = two_outputs();
        let aged = holding(&board, stale(52.0), [Some(52.0), None]);
        assert_eq!(aged.held(0), Some(52.0), "a stale reading is not a reading");

        let missing = holding(&board, SensorValue::unavailable(), [Some(52.0), None]);
        assert_eq!(missing.held(0), Some(52.0));
    }

    /// A new layout drops what the last cycle held: its positions belong to
    /// an order that is gone.
    #[test]
    fn a_new_layout_drops_the_held_temperatures() {
        let board = two_outputs();
        holding(&board, SensorValue::valid(53.5), [Some(52.0), None]);
        board.set_layout(Inventory::default());
        assert_eq!(board.frame().1.h, [] as [HeldTemperature; 0]);
    }
}
