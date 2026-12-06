// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The alarms the service holds (ADR-0105).
//!
//! Fixed alarms and nothing a user configures, held here in the
//! service so that the window, the command line and a window opened after the
//! fact all see the same list. The six of ADR-0105, the held bus of
//! ADR-0220, and the two of ADR-0223:
//!
//! | Alarm | Priority | Raised when | Cleared when |
//! |---|---|---|---|
//! | `emergency` | high | the emergency rule holds and puts at least one output to 100 % - the processor's, or a graphics card's or a drive's own (ADR-0253), each an alarm of its own | it lets go, or holds none any more - a device's rule not for a gap in its reading shorter than the grace of a lost source |
//! | `pump_stopped` | high | a stopped fan on an output with the role pump, or a start without effect | speed above 0 for 5 s |
//! | `fan_stopped` | medium, high for the role CPU | a stopped fan, or a start without effect | speed above 0 for 5 s |
//! | `emergency_source_lost` | high | the rule's source is lost (ADR-0081) | it returns |
//! | `sensor_failed` | medium | an output reports `blind` or `implausible` for 10 s | the reading is back for 10 s |
//! | `foreign_writer` | medium | an output reports `foreign`, or `foreign_unreturned` | it is reclaimed or released |
//! | `bus_held` | high | another program holds the bus of a source with an output taken over, for longer than the watchdog's patience | the source can be read again, or has nothing taken over |
//! | `control_undriveable` | high | an output reports `undriveable`, or `undriveable_unreached`: its writes kept failing, and it was given up on | it is taken back, and reports something else |
//! | `state_unreadable` | high | the state file could not be read at the start, so the run writes nothing | never in that run |
//!
//! **An output that cannot be driven** (ADR-0223): its writes failed for
//! longer than the watchdog's patience, and the loop handed it back - or ran
//! it at full where that was refused. The event `control_undriveable` was
//! written when that happened, with where the output stands
//! (`control::Regulating::give_up_on`); the alarm stands while the frame says
//! so - `undriveable`, or `undriveable_unreached` while nothing reached the
//! output (`control::UNDRIVEABLE_UNREACHED`) -, and its end is the event
//! `control_driven_again`. For the second it carries `unreached`, so that a
//! window says that neither the hand-back nor full speed has reached the
//! output instead of that HardwareCockpit gave it back (decided on 2026-11-18);
//! followed while it stands and kept once it has cleared, as `unreturned`
//! below.
//!
//! **Another program's output that could not be handed back** (ADR-0272):
//! the frame says `foreign_unreturned` rather than `foreign`, the alarm is
//! `foreign_writer` all the same, and it carries `unreturned`, so that a
//! window says that the other program alone drives the output instead of
//! that HardwareCockpit gave it to the BIOS. Followed while it stands - a later
//! hand-back that goes through makes it `foreign` again - and kept as it was
//! once it has cleared.
//!
//! **A state file that could not be read** (ADR-0223): an earlier run of
//! this boot may have left outputs in manual mode, and this one may write
//! nothing to them. Raised on the first pass and held for the run; the event
//! was written at the start (`startup::report_start`).
//!
//! **The held bus** (ADR-0220): every write, every handback and the
//! full speed of ADR-0078 wait for the same lock, so an output taken over on a
//! source whose bus another program holds stays at its last duty until the
//! lock is free. Raised per source, after the watchdog's patience
//! (`watchdog::patience_for`), so that an ordinary update of another program
//! is not one; the busy bus alone is the notice of ADR-0083 and no alarm.
//!
//! **The emergency is the rule moving something** (ADR-0139, 2026-10-12).
//! Until then the first row read "the emergency rule takes hold", and the
//! alarm was raised on a machine where the rule has no output to move as
//! well - some seventy times a day on a notebook that runs at its throttling
//! point by design. While the rule holds and moves nothing, no alarm is
//! raised; the moment an output is regulated again while it holds, one is,
//! and the moment the last one is handed to the BIOS, it clears. How many
//! outputs the rule holds is counted once per pass from the frame's row
//! (`control::moved_by_the_rule`) and handed over in [`Watch::moved`].
//!
//! **A graphics card's or a drive's own rule** (ADR-0253) is an emergency
//! rule as the processor's is, and moves what it moves under the same reason:
//! its alarm is `emergency` as well, with the device's temperature as its
//! source - the processor's has none -, so that each names what brought it
//! about and a card and the processor at their limits at once are two
//! alarms ([`Watch::devices`]). A gap in the device's reading shorter than
//! the grace of a lost source, through which its rule stands, neither clears
//! it nor raises it again ([`DeviceStand::Stands`]; decided on 2026-11-21).
//!
//! **What counts as a stopped fan**: its duty at or above the start
//! threshold - the calibrated `calibration.start`, or 40 % where none was
//! measured - and its paired tachometer at 0 rpm, for 20 seconds. Only an
//! output with a tachometer can raise it; one without has nothing to say
//! whether it turns, and its card says so already.
//!
//! **A start without effect** (ADR-0255) raises the same
//! alarm, at the same priority: a fan started from standstill whose
//! tachometer still reads 0 rpm twenty seconds later, even where its curve
//! has taken it below its start threshold since. The stopped-fan count alone
//! never saw such a fan - one an uncalibrated curve keeps at thirty stood
//! unnoticed for as long as it stood. A start without a stored start duty, and
//! so without a kick, counts as a start as well. The book tells a start from
//! the rows it is handed, and keeps what it needs for that from one pass to
//! the next (`starts_of`): a duty above nought for an output that had none in the
//! pass before.
//!
//! **The two that reach the regulation** (ADR-0255): while a `pump_stopped`,
//! or a `fan_stopped` at high priority - the processor's fan -, stands, every
//! output the regulation drives runs at full, the standing one included,
//! until the alarm clears ([`Book::stall_full`]). The book does not drive
//! anything for it: the control loop asks it before each pass and hands the
//! answer to the regulator (`Regulator::set_stall_full`; `run` in
//! `control.rs`). The book judges a pass after that pass has published, so
//! the reaction starts the pass after the one that raised the alarm, and ends
//! the pass after the one that cleared it.
//!
//! # Pure
//!
//! Nothing in here touches hardware or reads a clock. The control loop hands
//! over what one pass saw ([`Watch`]), how many seconds of it were watched,
//! and the moment it was published; [`Book::observe`] answers with what was
//! raised and what cleared, and the loop says those in the log ([`say`]).
//! The seconds are the ones the emergency rule's hold counts (`Step::watched`):
//! a pass after the machine slept stands for one cycle and not for the night,
//! so a fan cannot be declared stopped by a wake-up.
//!
//! # The lifecycle
//!
//! Active and unacknowledged, then active and acknowledged, then gone when it
//! clears. One that clears before anybody acknowledged it stays as cleared and
//! unacknowledged until somebody does - which is what replaces the window's
//! latch of ADR-0034: an emergency of seconds is still on the list when
//! somebody comes back to the machine, and it is the service that remembers
//! it, not one window. One that comes back before it was acknowledged is the
//! same alarm, active again.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use hwcockpit_config::{Config, FanRole};
use hwcockpit_engine::Readings;
use hwcockpit_engine::backend::Inventory;
use hwcockpit_engine::model::{SensorId, SensorValue};
use hwcockpit_engine::regulation::EmergencyState;
use hwcockpit_ipc::Alarm;
use tracing::{info, warn};

use crate::control::{FOREIGN_UNRETURNED, UNDRIVEABLE_UNREACHED};
use crate::eventlog::{Event, report};

/// How long a fan has to stand still at or above its start before it counts
/// as stopped, in seconds (ADR-0105).
///
/// Twenty and not nought: a large, slow fan spun up from standstill takes
/// seconds before its tachometer reports a pulse, and an alarm on every
/// spin-up is one people learn to acknowledge without reading.
pub(crate) const STALL_S: f32 = 20.0;

/// How long a stopped fan has to turn again before the alarm clears, in
/// seconds (ADR-0105).
pub(crate) const TURNING_S: f32 = 5.0;

/// The start threshold of a fan nobody calibrated, in percent (ADR-0105).
///
/// Nearly every fan turns at forty; one that does not is one whose start
/// should be measured, and the calibration then replaces this.
pub(crate) const UNCALIBRATED_START: f32 = 40.0;

/// How long an output has to report `blind` before its sensor counts as
/// failed, and how long the reading has to be back before that clears, in
/// seconds (ADR-0105).
pub(crate) const BLIND_S: f32 = 10.0;

/// The alarms: the six of ADR-0105, and those added since.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    /// The emergency rule holds, and has moved at least one output - to
    /// 100 %, or back to its own automatic (ADR-0139, ADR-0175).
    Emergency,
    /// An output with the role pump stands still although it is driven.
    PumpStopped,
    /// Any other output with a tachometer does.
    FanStopped,
    /// The emergency rule has lost its source.
    EmergencySourceLost,
    /// An output's curve has had no reading for a while.
    SensorFailed,
    /// Another program wrote to an output (ADR-0065).
    ForeignWriter,
    /// Another program holds the bus of a source with an output taken over
    /// (ADR-0220).
    BusHeld,
    /// An output's writes kept failing, and it was given up on (ADR-0223).
    ControlUndriveable,
    /// The state file could not be read at the start (ADR-0223).
    StateUnreadable,
}

impl Kind {
    /// The language-neutral code, as `system.status` carries it.
    pub(crate) const fn code(self) -> &'static str {
        match self {
            Self::Emergency => "emergency",
            Self::PumpStopped => "pump_stopped",
            Self::FanStopped => "fan_stopped",
            Self::EmergencySourceLost => "emergency_source_lost",
            Self::SensorFailed => "sensor_failed",
            Self::ForeignWriter => "foreign_writer",
            Self::BusHeld => "bus_held",
            Self::ControlUndriveable => "control_undriveable",
            Self::StateUnreadable => "state_unreadable",
        }
    }
}

/// How urgent an alarm is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Priority {
    /// Hardware is at risk now.
    High,
    /// Something is not as it should be, and the machine is not at risk yet.
    Medium,
}

impl Priority {
    /// The code on the wire.
    pub(crate) const fn code(self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Medium => "medium",
        }
    }
}

/// Where an alarm stands (ADR-0105, lifecycle).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum State {
    /// Raised, and nobody has acknowledged it.
    ActiveUnacknowledged,
    /// Raised, and somebody has.
    ActiveAcknowledged,
    /// Cleared before anybody acknowledged it.
    ClearedUnacknowledged,
}

impl State {
    /// The code on the wire.
    pub(crate) const fn code(self) -> &'static str {
        match self {
            Self::ActiveUnacknowledged => "active_unacknowledged",
            Self::ActiveAcknowledged => "active_acknowledged",
            Self::ClearedUnacknowledged => "cleared_unacknowledged",
        }
    }

    fn active(self) -> bool {
        !matches!(self, Self::ClearedUnacknowledged)
    }
}

/// What the tachometer paired with an output said this pass.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Speed {
    /// No tachometer is paired with it, so it cannot raise a stall.
    Unpaired,
    /// One is, and it gave no valid reading - which says neither that the
    /// fan stands nor that it turns.
    Unread,
    /// One is, and it read this many revolutions a minute.
    Rpm(f64),
}

/// One writable output as one pass saw it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Output {
    /// Its identifier.
    pub(crate) control: String,
    /// The reason the frame gives for its duty (`ipc.md`, section 5).
    pub(crate) reason: String,
    /// The duty it was given, or `None` where it is with its hardware.
    pub(crate) duty: Option<f32>,
    /// Its tachometer.
    pub(crate) speed: Speed,
    /// The duty from which it should turn.
    pub(crate) start: f32,
    /// What it does in the case (ADR-0018).
    pub(crate) role: Option<FanRole>,
}

/// What one pass of the control loop saw, as far as the alarms ask.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Watch {
    /// What the emergency rule was doing.
    pub(crate) emergency: EmergencyState,
    /// How many outputs the rule moved in this pass - to 100 %, or back to
    /// their own automatic (`control::moved_by_the_rule`, ADR-0175).
    /// Nought while it does not hold, and
    /// nought while it holds and has nothing to move - which is no
    /// emergency (ADR-0139).
    pub(crate) moved: usize,
    /// The rule's source, for the alarm that says it was lost.
    pub(crate) source: Option<String>,
    /// Every writable output.
    pub(crate) outputs: Vec<Output>,
    /// The sources whose bus another program holds while at least one of
    /// their outputs is taken over (ADR-0220), by their prefix.
    pub(crate) held: Vec<String>,
    /// How long that has to last before it is an alarm, in watched seconds:
    /// the watchdog's patience (`watchdog::patience_for`).
    pub(crate) held_after: f32,
    /// Whether the state file could not be read at the start (ADR-0223).
    pub(crate) unreadable: bool,
    /// The devices' own rules, by their source, and how each stood this
    /// pass (ADR-0253): every rule armed, so that one that lets go clears
    /// its alarm as the processor's does rather than as gone.
    pub(crate) devices: Vec<(String, DeviceStand)>,
}

/// How a graphics card's or a drive's own rule stood in a pass, as its alarm
/// reads it (ADR-0253).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DeviceStand {
    /// It does not hold: its alarm clears.
    Free,
    /// It holds: an emergency while the rules move something
    /// ([`Watch::moved`]), as the processor's rule is.
    Holds,
    /// It held, and its reading is missing for less than the grace of a lost
    /// source (`Outcome::standing` in
    /// `crates/hwcockpit-engine/src/regulation.rs`; decided on 2026-11-21):
    /// its alarm stands as it stood, neither raised nor cleared, so that a
    /// gap does not end the device's emergency and the reading back does
    /// not begin a new one.
    Stands,
}

/// An alarm raised or cleared by one pass.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Change {
    /// Which alarm.
    pub(crate) kind: Kind,
    /// The output or sensor it is about.
    pub(crate) source: Option<String>,
    /// Raised, or cleared.
    pub(crate) raised: bool,
    /// Its priority.
    pub(crate) priority: Priority,
    /// The duty it was raised at, for a stall.
    pub(crate) duty: Option<f32>,
    /// The start threshold that duty was held against, for a stall.
    pub(crate) start: Option<f32>,
}

/// One alarm on the list.
#[derive(Debug, Clone, PartialEq)]
struct Entry {
    id: u64,
    kind: Kind,
    source: Option<String>,
    priority: Priority,
    state: State,
    since: u64,
    cleared: Option<u64>,
    duty: Option<f32>,
    start: Option<f32>,
    held_s: Option<f32>,
    unreturned: bool,
    unreached: bool,
}

impl Entry {
    fn on_the_wire(&self) -> Alarm {
        Alarm {
            id: self.id,
            code: self.kind.code().to_owned(),
            priority: self.priority.code().to_owned(),
            state: self.state.code().to_owned(),
            since: self.since,
            cleared: self.cleared,
            source: self.source.clone(),
            duty: self.duty,
            start: self.start,
            held_s: self.held_s,
            unreturned: self.unreturned,
            unreached: self.unreached,
        }
    }
}

/// Which alarm, about what: one entry and one pair of timers per key.
type Key = (Kind, Option<String>);

/// How long the condition to raise and the one to clear have held, in
/// watched seconds.
#[derive(Debug, Clone, Copy, Default)]
struct Timer {
    raising: f32,
    clearing: f32,
}

/// What one key looks like this pass: whether it would raise, whether it
/// would clear, and after how long each.
#[expect(
    clippy::struct_excessive_bools,
    reason = "two conditions and what two kinds of alarm carry on the wire, each a fact of \
              its own - the shape of `hwcockpit_ipc::Alarm`, not a state an enum would name better"
)]
struct Look {
    key: Key,
    raise: bool,
    raise_after: f32,
    clear: bool,
    clear_after: f32,
    priority: Priority,
    duty: Option<f32>,
    start: Option<f32>,
    /// For `foreign_writer`: the output's hand-back after the foreign write
    /// did not go through (ADR-0272).
    unreturned: bool,
    /// For `control_undriveable`: nothing has reached the output given up
    /// on - its hand-back is not confirmed, and it does not run at full
    /// (`undriveable_unreached`; decided on 2026-11-18).
    unreached: bool,
}

/// What the book keeps of one output from one pass to the next, to tell a
/// start from standstill (ADR-0255; `starts_of`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Start {
    /// Whether it was given a duty above nought.
    driven: bool,
    /// Whether a start is under way: a duty above nought since a pass that
    /// gave it none, and no speed above nought read since.
    under_way: bool,
}

/// How long a stall has to last before it is an alarm, and how long the fan
/// has to turn before that clears, in watched seconds: [`STALL_S`] and
/// [`TURNING_S`].
#[derive(Debug, Clone, Copy)]
struct Times {
    stall_s: f32,
    turning_s: f32,
}

impl Default for Times {
    fn default() -> Self {
        Self {
            stall_s: STALL_S,
            turning_s: TURNING_S,
        }
    }
}

/// The alarm list and what it takes to keep it.
#[derive(Debug, Default)]
pub(crate) struct Book {
    /// The number the next new alarm gets.
    next: u64,
    /// The list, in the order the alarms were first raised.
    entries: Vec<Entry>,
    /// How long each condition has held.
    timers: HashMap<Key, Timer>,
    /// Each output as the pass before left it, for a start (ADR-0255).
    starts: HashMap<String, Start>,
    /// How long a stall takes; shorter only in the loop's tests.
    times: Times,
}

impl Book {
    /// Takes in one pass: `watched` seconds of it, published at `at`
    /// (milliseconds since the Unix epoch). Answers what was raised and what
    /// cleared, in that order of the list.
    pub(crate) fn observe(&mut self, watch: &Watch, watched: f32, at: u64) -> Vec<Change> {
        let watched = if watched.is_finite() && watched > 0.0 {
            watched
        } else {
            0.0
        };
        // Before the looks, which ask it: the start of this pass is decided
        // against the duty of the one before.
        self.starts = starts_of(&self.starts, watch);
        let looks = looks(watch, &self.starts, self.times);
        let mut changes = Vec::new();

        for look in &looks {
            let timer = self.timers.entry(look.key.clone()).or_default();
            timer.raising = if look.raise {
                timer.raising + watched
            } else {
                0.0
            };
            timer.clearing = if look.clear {
                timer.clearing + watched
            } else {
                0.0
            };
            let (raising, clearing) = (timer.raising, timer.clearing);

            let active = self.entries.iter_mut().find(|entry| {
                entry.state.active() && (entry.kind, &entry.source) == (look.key.0, &look.key.1)
            });
            // What the alarm says of a foreign writer's output follows the
            // row while it stands: a later hand-back that goes through gives
            // it to its firmware after all (ADR-0272). So does what it says
            // of an output given up on: a hand-back its hardware confirms at
            // last has it with its firmware (decided on 2026-11-18).
            let active = match active {
                Some(entry) => {
                    if look.raise {
                        entry.unreturned = look.unreturned;
                        entry.unreached = look.unreached;
                    }
                    true
                }
                None => false,
            };
            if !active && look.raise && raising >= look.raise_after {
                self.raise(look, at);
                changes.push(change(look, true));
            } else if active && look.clear && clearing >= look.clear_after {
                self.clear(&look.key, at);
                changes.push(change(look, false));
            }
        }

        // An output that left the layout, or lost its tachometer, has nothing
        // left to say about its alarms. What it raised clears now: an alarm
        // nothing can ever clear would stand on the list for the rest of the
        // run.
        let seen: Vec<&Key> = looks.iter().map(|look| &look.key).collect();
        let orphaned: Vec<Entry> = self
            .entries
            .iter()
            .filter(|entry| entry.state.active())
            .filter(|entry| !seen.contains(&&(entry.kind, entry.source.clone())))
            .cloned()
            .collect();
        for entry in orphaned {
            let key = (entry.kind, entry.source.clone());
            self.clear(&key, at);
            changes.push(Change {
                kind: entry.kind,
                source: entry.source,
                raised: false,
                priority: entry.priority,
                duty: None,
                start: None,
            });
        }
        self.timers.retain(|key, _| seen.contains(&key));

        changes
    }

    /// Acknowledges the alarms of these numbers, or every one with `all`.
    /// Answers the numbers this acknowledged.
    ///
    /// An active alarm stays on the list, acknowledged; a cleared one is gone.
    /// A number not on the list, or already acknowledged, is passed over.
    pub(crate) fn acknowledge(&mut self, ids: &[u64], all: bool) -> Vec<u64> {
        let mut done = Vec::new();
        for entry in &mut self.entries {
            if !(all || ids.contains(&entry.id)) {
                continue;
            }
            match entry.state {
                State::ActiveUnacknowledged => {
                    entry.state = State::ActiveAcknowledged;
                    done.push(entry.id);
                }
                State::ClearedUnacknowledged => done.push(entry.id),
                State::ActiveAcknowledged => {}
            }
        }
        self.entries.retain(|entry| {
            !(entry.state == State::ClearedUnacknowledged && done.contains(&entry.id))
        });
        done
    }

    /// The list as the protocol carries it.
    pub(crate) fn list(&self) -> Vec<Alarm> {
        self.entries.iter().map(Entry::on_the_wire).collect()
    }

    /// Whether a pump or the processor's fan stands although it is driven:
    /// a `pump_stopped`, or a `fan_stopped` at high priority - which only the
    /// role CPU has -, raised and not cleared, acknowledged or not
    /// (ADR-0255).
    ///
    /// While one does, every output the regulation drives runs at full until
    /// it clears - the speed above nought for [`TURNING_S`] -
    /// which the loop has the regulator do (`Regulator::set_stall_full`). A
    /// cleared alarm nobody has acknowledged yet stays on the list and no
    /// longer counts: the fan turns again.
    pub(crate) fn stall_full(&self) -> bool {
        self.entries.iter().any(|entry| {
            entry.state.active()
                && (entry.kind == Kind::PumpStopped
                    || (entry.kind == Kind::FanStopped && entry.priority == Priority::High))
        })
    }

    /// The same book, in which a stall is an alarm after `stall_s` watched
    /// seconds and clears after `turning_s`: for the loop's tests, which run
    /// in real time and cannot wait twenty seconds for each stall.
    #[cfg(test)]
    pub(crate) fn hurry_stalls(&mut self, stall_s: f32, turning_s: f32) {
        self.times = Times { stall_s, turning_s };
    }

    fn raise(&mut self, look: &Look, at: u64) {
        let held_s = (look.raise_after > 0.0).then_some(look.raise_after);
        // Cleared and not acknowledged yet: the same alarm, active again
        // (ADR-0105). It keeps its number, so a window that is about to
        // acknowledge it acknowledges what it sees.
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| (entry.kind, &entry.source) == (look.key.0, &look.key.1))
        {
            entry.state = State::ActiveUnacknowledged;
            entry.priority = look.priority;
            entry.since = at;
            entry.cleared = None;
            entry.duty = look.duty;
            entry.start = look.start;
            entry.held_s = held_s;
            entry.unreturned = look.unreturned;
            entry.unreached = look.unreached;
            return;
        }
        self.next += 1;
        self.entries.push(Entry {
            id: self.next,
            kind: look.key.0,
            source: look.key.1.clone(),
            priority: look.priority,
            state: State::ActiveUnacknowledged,
            since: at,
            cleared: None,
            duty: look.duty,
            start: look.start,
            held_s,
            unreturned: look.unreturned,
            unreached: look.unreached,
        });
    }

    fn clear(&mut self, key: &Key, at: u64) {
        let Some(at_index) = self.entries.iter().position(|entry| {
            entry.state.active() && (entry.kind, &entry.source) == (key.0, &key.1)
        }) else {
            return;
        };
        let Some(entry) = self.entries.get_mut(at_index) else {
            return;
        };
        // Somebody has seen it, and it is over: nothing left to say.
        if entry.state == State::ActiveAcknowledged {
            self.entries.remove(at_index);
        } else {
            entry.state = State::ClearedUnacknowledged;
            entry.cleared = Some(at);
        }
    }
}

/// The change a look made.
fn change(look: &Look, raised: bool) -> Change {
    Change {
        kind: look.key.0,
        source: look.key.1.clone(),
        raised,
        priority: look.priority,
        duty: look.duty,
        start: look.start,
    }
}

/// What every alarm looks like this pass, with the starts under way
/// (`starts_of`) and how long a stall takes.
fn looks(watch: &Watch, starts: &HashMap<String, Start>, times: Times) -> Vec<Look> {
    // An emergency is the rule moving something (ADR-0139): it holds, and at
    // least one output is at 100 % for it or back with its own automatic
    // (ADR-0175). Both halves are asked although
    // the second cannot be true without the first - the regulator gives the
    // reason `emergency` only while the rule holds - because this is where
    // the alarm is decided, and it should read as the decision does.
    let emergency = watch.emergency == EmergencyState::Active && watch.moved > 0;
    let mut looks = vec![
        Look {
            key: (Kind::Emergency, None),
            raise: emergency,
            raise_after: 0.0,
            clear: !emergency,
            clear_after: 0.0,
            priority: Priority::High,
            duty: None,
            start: None,
            unreturned: false,
            unreached: false,
        },
        Look {
            key: (Kind::EmergencySourceLost, watch.source.clone()),
            raise: watch.emergency == EmergencyState::SourceLost,
            raise_after: 0.0,
            clear: watch.emergency != EmergencyState::SourceLost,
            clear_after: 0.0,
            priority: Priority::High,
            duty: None,
            start: None,
            unreturned: false,
            unreached: false,
        },
    ];
    looks.extend(device_looks(watch));
    // Only while it lasts: a source whose bus is free again, or that has
    // nothing taken over any more, has no look, and what it raised clears
    // as gone (`Book::observe`).
    looks.push(Look {
        key: (Kind::StateUnreadable, None),
        raise: watch.unreadable,
        raise_after: 0.0,
        clear: !watch.unreadable,
        clear_after: 0.0,
        priority: Priority::High,
        duty: None,
        start: None,
        unreturned: false,
        unreached: false,
    });
    looks.extend(watch.held.iter().map(|source| Look {
        key: (Kind::BusHeld, Some(source.clone())),
        raise: true,
        raise_after: watch.held_after,
        clear: false,
        clear_after: 0.0,
        priority: Priority::High,
        duty: None,
        start: None,
        unreturned: false,
        unreached: false,
    }));
    for output in &watch.outputs {
        // An output without a tachometer has no stall look at all, so
        // whatever it raised before it lost one is cleared as gone
        // (`Book::observe`).
        let started = starts
            .get(&output.control)
            .is_some_and(|start| start.under_way);
        looks.extend(stall(output, started, times));
        // A source refused for its range is as failed as a silent one
        // (ADR-0206).
        let blind = matches!(output.reason.as_str(), "blind" | "implausible");
        looks.push(Look {
            key: (Kind::SensorFailed, Some(output.control.clone())),
            raise: blind,
            raise_after: BLIND_S,
            clear: !blind,
            clear_after: BLIND_S,
            priority: Priority::Medium,
            duty: None,
            start: None,
            unreturned: false,
            unreached: false,
        });
        // Handed back after the other program's write or not, it is the
        // same alarm; where the hand-back failed it says so (ADR-0272).
        let unreturned = output.reason == FOREIGN_UNRETURNED;
        let foreign = output.reason == "foreign" || unreturned;
        looks.push(Look {
            key: (Kind::ForeignWriter, Some(output.control.clone())),
            raise: foreign,
            raise_after: 0.0,
            clear: !foreign,
            clear_after: 0.0,
            priority: Priority::Medium,
            duty: None,
            start: None,
            unreturned,
            unreached: false,
        });
        // High, as a stopped pump is: the output may stand where its last
        // write left it, and the curves no longer reach it (ADR-0223) -
        // with its firmware, at full, or reached by neither, which it says
        // (`unreached`; decided on 2026-11-18).
        let unreached = output.reason == UNDRIVEABLE_UNREACHED;
        let undriveable = output.reason == "undriveable" || unreached;
        looks.push(Look {
            key: (Kind::ControlUndriveable, Some(output.control.clone())),
            raise: undriveable,
            raise_after: 0.0,
            clear: !undriveable,
            clear_after: 0.0,
            priority: Priority::High,
            duty: output.duty,
            start: None,
            unreturned: false,
            unreached,
        });
    }
    looks
}

/// Each device's own rule, as the processor's: an emergency while it holds
/// and the rules move something (ADR-0253), keyed by the device's
/// temperature. `moved` counts every output with the reason `emergency`,
/// which a device's rule gives as the processor's does.
///
/// A rule that stands through a gap in its reading neither raises nor
/// clears ([`DeviceStand::Stands`]; decided on 2026-11-21): in that pass no
/// output carries the reason for it, and `moved` would clear an alarm the
/// next reading raised again.
fn device_looks(watch: &Watch) -> impl Iterator<Item = Look> + '_ {
    watch.devices.iter().map(|(source, stand)| {
        let emergency = *stand == DeviceStand::Holds && watch.moved > 0;
        let standing = *stand == DeviceStand::Stands;
        Look {
            key: (Kind::Emergency, Some(source.clone())),
            raise: emergency,
            raise_after: 0.0,
            clear: !emergency && !standing,
            clear_after: 0.0,
            priority: Priority::High,
            duty: None,
            start: None,
            unreturned: false,
            unreached: false,
        }
    })
}

/// Whether an output stands still at a duty it should turn at (ADR-0105),
/// or although it was `started` from standstill (ADR-0255;
/// `starts_of`) - at any duty above nought, its start threshold or below.
///
/// An output being calibrated is passed over: the calibration drives it down
/// to a standstill on purpose. So is one whose tachometer gave no reading -
/// that says neither that it stands nor that it turns, so it neither counts
/// towards the twenty seconds nor towards the five that clear it.
///
/// Nothing for an output without a tachometer: it cannot raise this alarm.
fn stall(output: &Output, started: bool, times: Times) -> Option<Look> {
    let pump = output.role.is_some_and(FanRole::is_pump);
    let kind = if pump {
        Kind::PumpStopped
    } else {
        Kind::FanStopped
    };
    let priority = if pump || output.role == Some(FanRole::Cpu) {
        Priority::High
    } else {
        Priority::Medium
    };
    let (raise, clear) = match output.speed {
        Speed::Unpaired => return None,
        Speed::Unread => (false, false),
        Speed::Rpm(rpm) => {
            let judged = output.reason != "calibration";
            let at_start = judged && output.duty.is_some_and(|duty| duty >= output.start);
            // One condition and one timer for both: a start kicked to its
            // start duty and then let fall below it by its curve is one
            // stall, counted from the start.
            ((at_start || (judged && started)) && rpm <= 0.0, rpm > 0.0)
        }
    };
    Some(Look {
        key: (kind, Some(output.control.clone())),
        raise,
        raise_after: times.stall_s,
        clear,
        clear_after: times.turning_s,
        priority,
        duty: output.duty,
        start: Some(output.start),
        unreturned: false,
        unreached: false,
    })
}

/// Each output of this pass with whether a start from standstill is under
/// way for it (ADR-0255), from what the pass before left.
///
/// The book knows only the rows it is handed, so a start is read off them:
/// a duty above nought for an output that had none in the pass before -
/// nought, with its hardware (`None`), or not watched yet. That is where the
/// regulator starts a fan as well: from a standstill on its curve, from its
/// board, from its device's own automatic or from its firmware, kicked to
/// its start duty where one is stored (`settle_running` and `on_error` in
/// `crates/hwcockpit-engine/src/regulation.rs`). A start without a stored
/// start duty is not kicked and is a start all the same - the case ADR-0255
/// names, since such a fan may well never turn at what its curve asks.
///
/// It is under way until the tachometer reads a speed above nought - the
/// start did what it was for, and a later stop below the threshold is the
/// stopped-fan count's question, not this one's - or until the duty is nought
/// again: the fan is told to stand. A tachometer without a valid reading says
/// neither and leaves it under way, as it leaves a stopped fan (`stall`).
///
/// A duty a calibration gives counts as none: the calibration drives the fan
/// down to a standstill on purpose (`stall`), so nothing is under way while
/// it runs, and the pass that hands the fan back to its curve is a start.
fn starts_of(before: &HashMap<String, Start>, watch: &Watch) -> HashMap<String, Start> {
    watch
        .outputs
        .iter()
        .map(|output| {
            let was = before.get(&output.control).copied().unwrap_or_default();
            let driven =
                output.reason != "calibration" && output.duty.is_some_and(|duty| duty > 0.0);
            let turning = matches!(output.speed, Speed::Rpm(rpm) if rpm > 0.0);
            let under_way = driven && !turning && (!was.driven || was.under_way);
            (output.control.clone(), Start { driven, under_way })
        })
        .collect()
}

/// What one pass saw, from what the loop has at hand after it published.
///
/// `applied` is the frame's row of duties and reasons, in the order of
/// `inventory.controls` (`control::duties`). The tachometer is the one the
/// configuration pairs with the output, else the one the hardware reports
/// for it - the same choice the window makes (`tachometer_of` in
/// `crates/hwcockpit-ui/src/owed.rs`; F-003, ADR-0016).
pub(crate) fn watch_of(
    config: &Config,
    inventory: &Inventory,
    readings: &Readings,
    applied: &[(Option<f32>, String)],
    (emergency, moved, source): (EmergencyState, usize, Option<&SensorId>),
) -> Watch {
    let outputs = inventory
        .controls
        .iter()
        .enumerate()
        .filter(|(_, control)| control.writable)
        .map(|(at, control)| {
            let (duty, reason) = applied
                .get(at)
                .cloned()
                .unwrap_or_else(|| (None, "hardware".to_owned()));
            let stored = config.controls.get(control.id.as_str());
            let paired = stored
                .and_then(|stored| stored.paired_sensor.as_deref())
                .and_then(|sensor| SensorId::new(sensor).ok())
                .or_else(|| control.tachometer.clone());
            let speed = match paired {
                None => Speed::Unpaired,
                Some(sensor) => readings
                    .get(&sensor)
                    .and_then(SensorValue::as_valid)
                    .map_or(Speed::Unread, Speed::Rpm),
            };
            Output {
                control: control.id.as_str().to_owned(),
                reason,
                duty,
                speed,
                start: stored
                    .and_then(|stored| stored.calibration.as_ref())
                    .map_or(UNCALIBRATED_START, |calibration| calibration.start),
                role: stored.and_then(|stored| stored.role),
            }
        })
        .collect();
    Watch {
        emergency,
        moved,
        source: source.map(|sensor| sensor.as_str().to_owned()),
        outputs,
        held: Vec::new(),
        held_after: 0.0,
        unreadable: false,
        devices: Vec::new(),
    }
}

impl Watch {
    /// The same pass, in a run whose state file could not be read or not
    /// (ADR-0223).
    #[must_use]
    pub(crate) fn unreadable(self, unreadable: bool) -> Self {
        Self { unreadable, ..self }
    }

    /// The same pass, with the devices' own rules and how each stood
    /// (ADR-0253).
    #[must_use]
    pub(crate) fn devices(self, devices: Vec<(String, DeviceStand)>) -> Self {
        Self { devices, ..self }
    }

    /// The same pass, with the sources whose bus another program holds while
    /// an output of theirs is taken over, and how long that has to last
    /// before it is an alarm (ADR-0220).
    #[must_use]
    pub(crate) fn holding_up(self, held: Vec<String>, after: f32) -> Self {
        Self {
            held,
            held_after: after,
            ..self
        }
    }
}

/// Says a change in the log - in the Windows application log as well for
/// the three ADR-0105 sends there and the held bus of ADR-0220, as a notice
/// for the other two.
///
/// The emergency and the foreign writer are said elsewhere already, at the
/// moment they happen: `emergency_on` and `emergency_off` by the control loop
/// (`control::announce_emergency`, which says the rule holding with nothing
/// to move as well, for which there is no alarm - ADR-0139), `foreign_write`
/// where the write was noticed (`hardware.rs`). A second line for each would be the same
/// occasion twice on the events page. What is said here for the foreign
/// writer is only that it is over.
pub(crate) fn say(change: &Change) {
    let source = change.source.as_deref().unwrap_or_default();
    let duty = change.duty.map(|duty| format!("{duty:.0}"));
    let start = change.start.map(|start| format!("{start:.0}"));
    match (change.kind, change.raised) {
        // The two of ADR-0223 were said when they happened: the event
        // `control_undriveable` by the loop as it gave up on the output, with
        // where it stands, and `state_unreadable` at the start. A run whose
        // file could not be read does not end being one.
        (
            Kind::Emergency
            | Kind::ForeignWriter
            | Kind::ControlUndriveable
            | Kind::StateUnreadable,
            true,
        )
        | (Kind::Emergency | Kind::StateUnreadable, false) => {}
        // Written whatever the setting says, as its beginning was
        // (`eventlog::ALWAYS`, ADR-0223).
        (Kind::ControlUndriveable, false) => report!(
            Event::ControlDrivenAgain,
            control = source,
            "an output given up on is taken back - the curves decide again"
        ),
        // A pump and the processor's fan bring every output the regulation
        // drives to full until they turn again (ADR-0255), and their lines
        // say so.
        (Kind::PumpStopped, true) => report!(
            Event::PumpStopped,
            control = source,
            duty,
            start,
            "a pump stands still although it is driven - nothing carries the heat away, and every \
             output HardwareCockpit drives runs at full until it turns again"
        ),
        (Kind::PumpStopped, false) => report!(
            Event::PumpTurnsAgain,
            control = source,
            "the pump turns again - the outputs no longer run at full for it"
        ),
        (Kind::FanStopped, true) => say_fan_stopped(change, source),
        (Kind::FanStopped, false) if change.priority == Priority::High => report!(
            Event::FanTurnsAgain,
            control = source,
            "the processor's fan turns again - the outputs no longer run at full for it"
        ),
        (Kind::FanStopped, false) => report!(
            Event::FanTurnsAgain,
            control = source,
            "the fan turns again"
        ),
        (Kind::EmergencySourceLost, true) => report!(
            Event::EmergencySourceLost,
            sensor = source,
            "the emergency rule has lost its source - it could not take hold now"
        ),
        (Kind::EmergencySourceLost, false) => report!(
            Event::EmergencySourceBack,
            sensor = source,
            "the emergency rule has its source back"
        ),
        // Notices and not events (ADR-0105): the card at the fan says them
        // while the window is open, and the alarm list keeps them after.
        (Kind::SensorFailed, true) => warn!(
            code = SENSOR_FAILED,
            control = source,
            "the curve of an output has had no reading for ten seconds"
        ),
        (Kind::SensorFailed, false) => info!(
            code = SENSOR_BACK,
            control = source,
            "the curve of an output has its reading back"
        ),
        (Kind::ForeignWriter, false) => info!(
            code = FOREIGN_WRITER_GONE,
            control = source,
            "an output another program wrote to is no longer with its firmware for that reason"
        ),
        // Written to the application log whatever the setting says, both of
        // them (`eventlog::ALWAYS`, ADR-0220).
        (Kind::BusHeld, true) => report!(
            Event::BusHeld,
            backend = source,
            "another program holds the bus of a source with outputs taken over - they stay at \
             their last duty until it is free, and neither full speed nor the handback reaches \
             them"
        ),
        (Kind::BusHeld, false) => report!(
            Event::BusFree,
            backend = source,
            "the bus is free again, or nothing on it is taken over any more"
        ),
    }
}

/// Says a raised `fan_stopped` ([`say`]): the processor's fan with the full
/// speed it brings (ADR-0255), and below its start as a start without effect,
/// which is the only thing that raises it there.
fn say_fan_stopped(change: &Change, source: &str) {
    let duty = change.duty.map(|duty| format!("{duty:.0}"));
    let start = change.start.map(|start| format!("{start:.0}"));
    let priority = change.priority.code();
    match (change.priority, started_below(change)) {
        (Priority::High, false) => report!(
            Event::FanStopped,
            control = source,
            priority,
            duty,
            start,
            "the processor's fan stands still although it is driven at or above its start - \
             every output HardwareCockpit drives runs at full until it turns again"
        ),
        (Priority::High, true) => report!(
            Event::FanStopped,
            control = source,
            priority,
            duty,
            start,
            "the processor's fan has not turned since it was started from standstill - every \
             output HardwareCockpit drives runs at full until it turns again"
        ),
        (Priority::Medium, false) => report!(
            Event::FanStopped,
            control = source,
            priority,
            duty,
            start,
            "a fan stands still although it is driven at or above its start"
        ),
        (Priority::Medium, true) => report!(
            Event::FanStopped,
            control = source,
            priority,
            duty,
            start,
            "a fan has not turned since it was started from standstill"
        ),
    }
}

/// Whether a stall was raised at a duty below the start it was held
/// against - which only a start without effect does (ADR-0255;
/// `stall`).
fn started_below(change: &Change) -> bool {
    matches!((change.duty, change.start), (Some(duty), Some(start)) if duty < start)
}

/// The notice of a failed sensor (ADR-0105; a notice, not an event,
/// ADR-0063).
pub(crate) const SENSOR_FAILED: &str = "sensor_failed";

/// The notice that its reading is back.
pub(crate) const SENSOR_BACK: &str = "sensor_back";

/// The notice that an output is no longer with its firmware because of
/// another program - reclaimed, or released with the rest.
pub(crate) const FOREIGN_WRITER_GONE: &str = "foreign_writer_gone";

/// The book, shared between the control loop that writes it and the protocol
/// that reads and acknowledges.
///
/// A lock of its own and not the hardware's: acknowledging must never wait
/// for a pass over the hardware, and a pass must never wait for a client
/// (`ipc.md`).
#[derive(Debug, Clone, Default)]
pub(crate) struct Alarms(Arc<Mutex<Book>>);

impl Alarms {
    /// See [`Book::observe`].
    pub(crate) fn observe(&self, watch: &Watch, watched: f32, at: u64) -> Vec<Change> {
        self.book().observe(watch, watched, at)
    }

    /// See [`Book::acknowledge`].
    pub(crate) fn acknowledge(&self, ids: &[u64], all: bool) -> Vec<u64> {
        self.book().acknowledge(ids, all)
    }

    /// See [`Book::list`].
    pub(crate) fn list(&self) -> Vec<Alarm> {
        self.book().list()
    }

    /// See [`Book::stall_full`].
    pub(crate) fn stall_full(&self) -> bool {
        self.book().stall_full()
    }

    /// See [`Book::hurry_stalls`].
    #[cfg(test)]
    pub(crate) fn hurry_stalls(&self, stall_s: f32, turning_s: f32) {
        self.book().hurry_stalls(stall_s, turning_s);
    }

    fn book(&self) -> MutexGuard<'_, Book> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CASE: &str = "lpc/nct6798d/control/2";

    fn output(reason: &str, duty: Option<f32>, speed: Speed) -> Output {
        Output {
            control: CASE.to_owned(),
            reason: reason.to_owned(),
            duty,
            speed,
            start: UNCALIBRATED_START,
            role: None,
        }
    }

    fn watch(outputs: Vec<Output>) -> Watch {
        Watch {
            emergency: EmergencyState::Armed,
            moved: 0,
            source: Some("cpu/0/temp/package".to_owned()),
            outputs,
            held: Vec::new(),
            held_after: 0.0,
            unreadable: false,
            devices: Vec::new(),
        }
    }

    /// ADR-0253: a card's own rule that holds an output at full is an
    /// emergency of its own, naming the card's temperature as its source,
    /// while the processor's rule is only armed; the processor's rule at its
    /// limit beside it is a second alarm, without a source. The card's
    /// clears when its rule lets go, and a rule that holds and moves nothing
    /// raises none (ADR-0139).
    #[test]
    fn a_device_s_rule_is_an_emergency_that_names_its_device() {
        const CARD: &str = "gpu/nvidia/0/temp/core";
        const DRIVE: &str = "storage/0/temp/composite";
        let card = |holds: bool, moved: usize| Watch {
            moved,
            devices: vec![
                (
                    CARD.to_owned(),
                    if holds {
                        DeviceStand::Holds
                    } else {
                        DeviceStand::Free
                    },
                ),
                (DRIVE.to_owned(), DeviceStand::Free),
            ],
            ..watch(Vec::new())
        };
        let mut book = Book::default();
        let changes = book.observe(&card(true, 2), 1.0, 1_000);
        assert_eq!(changes.len(), 1, "{changes:?}");
        assert_eq!(changes[0].kind, Kind::Emergency);
        assert_eq!(changes[0].source.as_deref(), Some(CARD));
        let listed = book.list();
        assert_eq!(listed[0].code, "emergency");
        assert_eq!(listed[0].priority, "high");
        assert_eq!(listed[0].source.as_deref(), Some(CARD));

        // The processor's rule at its limit as well: its own alarm beside.
        let both = Watch {
            emergency: EmergencyState::Active,
            ..card(true, 2)
        };
        let changes = book.observe(&both, 1.0, 2_000);
        assert_eq!(changes.len(), 1, "{changes:?}");
        assert_eq!(changes[0].source, None, "the processor's");
        assert_eq!(book.list().len(), 2);

        // The card's rule lets go: its alarm clears, unacknowledged.
        let changes = book.observe(&card(false, 0), 1.0, 3_000);
        let cleared: Vec<Option<&str>> = changes
            .iter()
            .filter(|change| !change.raised)
            .map(|change| change.source.as_deref())
            .collect();
        assert!(cleared.contains(&Some(CARD)), "{changes:?}");
        assert!(
            book.list()
                .iter()
                .any(|alarm| alarm.source.as_deref() == Some(CARD)
                    && alarm.state == "cleared_unacknowledged")
        );

        // Holding with nothing to move: no emergency.
        let mut quiet = Book::default();
        assert_eq!(run(&mut quiet, &card(true, 0), 0, 5), [] as [Change; 0]);
    }

    /// Decided on 2026-11-21: a card's rule that stands through a gap in
    /// its reading keeps its alarm as it stood - in that pass nothing is
    /// moved for it, and the alarm neither clears nor, at the reading back,
    /// is raised again: the same alarm, the same number, the same moment.
    /// It clears when the rule lets go after the gap. A rule that held
    /// with nothing to move and stands raises none.
    #[test]
    fn a_device_s_alarm_stands_through_a_gap_in_its_reading() {
        const CARD: &str = "gpu/nvidia/0/temp/core";
        let card = |stand: DeviceStand, moved: usize| Watch {
            moved,
            devices: vec![(CARD.to_owned(), stand)],
            ..watch(Vec::new())
        };
        let mut book = Book::default();
        assert_eq!(
            book.observe(&card(DeviceStand::Holds, 1), 1.0, 1_000).len(),
            1
        );
        let raised = book.list();

        // The gap: nothing moved, the alarm as it was.
        let gap = book.observe(&card(DeviceStand::Stands, 0), 1.0, 2_000);
        assert_eq!(gap, [] as [Change; 0], "nothing cleared in the gap");
        assert_eq!(book.list(), raised);
        // The reading back: nothing raised, the alarm as it was.
        let back = book.observe(&card(DeviceStand::Holds, 1), 1.0, 3_000);
        assert_eq!(
            back,
            [] as [Change; 0],
            "nothing raised at the reading back"
        );
        assert_eq!(book.list(), raised);

        // A gap, then the reading under its exit: the alarm clears then.
        assert_eq!(
            book.observe(&card(DeviceStand::Stands, 0), 1.0, 4_000),
            [] as [Change; 0]
        );
        let let_go = book.observe(&card(DeviceStand::Free, 0), 1.0, 5_000);
        assert_eq!(let_go.len(), 1, "{let_go:?}");
        assert!(!let_go[0].raised);
        assert_eq!(book.list()[0].state, "cleared_unacknowledged");

        // Held with nothing to move, standing: still nothing.
        let mut quiet = Book::default();
        assert_eq!(
            run(&mut quiet, &card(DeviceStand::Holds, 0), 0, 2),
            [] as [Change; 0]
        );
        assert_eq!(
            run(&mut quiet, &card(DeviceStand::Stands, 0), 2, 2),
            [] as [Change; 0]
        );
    }

    /// The rule in this state on a machine with one regulated output: while
    /// it is active it holds that output at 100 %, as the loop counts it.
    fn rule(state: EmergencyState) -> Watch {
        Watch {
            emergency: state,
            moved: usize::from(state == EmergencyState::Active),
            ..watch(Vec::new())
        }
    }

    /// The rule holding with nothing to move (ADR-0139).
    fn holding_nothing() -> Watch {
        Watch {
            emergency: EmergencyState::Active,
            ..watch(Vec::new())
        }
    }

    /// Runs `passes` passes of one watched second each, starting at `from_s`
    /// seconds: the twentieth pass is the twentieth second.
    fn run(book: &mut Book, seen: &Watch, from_s: u64, passes: u64) -> Vec<Change> {
        let mut changes = Vec::new();
        for pass in 0..passes {
            changes.extend(book.observe(seen, 1.0, (from_s + pass) * 1000));
        }
        changes
    }

    fn states(book: &Book) -> Vec<(&'static str, &'static str)> {
        book.entries
            .iter()
            .map(|entry| (entry.kind.code(), entry.state.code()))
            .collect()
    }

    #[test]
    fn the_emergency_is_an_alarm_from_the_pass_it_takes_hold() {
        let mut book = Book::default();
        let changes = book.observe(&rule(EmergencyState::Active), 0.0, 5_000);
        assert_eq!(changes.len(), 1);
        assert!(changes[0].raised);
        assert_eq!(changes[0].priority, Priority::High);
        let listed = book.list();
        assert_eq!(listed[0].code, "emergency");
        assert_eq!(listed[0].since, 5_000);
        assert_eq!(listed[0].state, "active_unacknowledged");
    }

    /// ADR-0139: while the rule holds and moves nothing there is no
    /// emergency - no alarm is raised, however long it lasts, and nothing is
    /// left on the list when it lets go.
    #[test]
    fn a_rule_that_moves_nothing_raises_no_alarm() {
        let mut book = Book::default();
        assert_eq!(run(&mut book, &holding_nothing(), 0, 30), [] as [Change; 0]);
        assert_eq!(book.list(), [] as [Alarm; 0]);
        assert_eq!(
            book.observe(&rule(EmergencyState::Armed), 1.0, 31_000),
            [] as [Change; 0]
        );
        assert_eq!(book.list(), [] as [Alarm; 0]);
    }

    /// ADR-0139: the moment an output is regulated again while the
    /// rule holds, it is an emergency, from that pass.
    #[test]
    fn an_output_regulated_again_while_the_rule_holds_raises_the_alarm() {
        let mut book = Book::default();
        book.observe(&holding_nothing(), 1.0, 1_000);
        let changes = book.observe(&rule(EmergencyState::Active), 1.0, 2_000);
        assert_eq!(changes.len(), 1);
        assert!(changes[0].raised);
        assert_eq!(changes[0].kind, Kind::Emergency);
        assert_eq!(book.list()[0].since, 2_000);
    }

    /// And the other way: every output handed to the BIOS while the rule
    /// holds ends the emergency for every program at that pass, although the
    /// rule has not let go. Unacknowledged, it stays as cleared; and when
    /// the rule lets go afterwards, nothing more happens.
    #[test]
    fn the_alarm_clears_when_what_the_rule_moves_goes_to_none() {
        let mut book = Book::default();
        let mut seen = rule(EmergencyState::Active);
        seen.moved = 3;
        book.observe(&seen, 1.0, 1_000);
        seen.moved = 1;
        assert!(
            book.observe(&seen, 1.0, 2_000).is_empty(),
            "fewer is still an emergency"
        );

        let changes = book.observe(&holding_nothing(), 1.0, 3_000);
        assert_eq!(changes.len(), 1);
        assert!(!changes[0].raised);
        assert_eq!(changes[0].kind, Kind::Emergency);
        let listed = book.list();
        assert_eq!(listed[0].state, "cleared_unacknowledged");
        assert_eq!(listed[0].cleared, Some(3_000));

        assert_eq!(
            book.observe(&rule(EmergencyState::Armed), 1.0, 4_000),
            [] as [Change; 0]
        );
        assert_eq!(book.list().len(), 1);
    }

    /// The latch of ADR-0034, now in the service: an emergency of seconds
    /// stays on the list until somebody acknowledges it.
    #[test]
    fn an_emergency_that_lets_go_unacknowledged_stays_until_it_is_acknowledged() {
        let mut book = Book::default();
        book.observe(&rule(EmergencyState::Active), 1.0, 1_000);
        let changes = book.observe(&rule(EmergencyState::Armed), 1.0, 4_000);
        assert_eq!(changes.len(), 1);
        assert!(!changes[0].raised);
        let listed = book.list();
        assert_eq!(listed[0].state, "cleared_unacknowledged");
        assert_eq!(listed[0].cleared, Some(4_000));

        let id = listed[0].id;
        assert_eq!(book.acknowledge(&[id], false), vec![id]);
        assert!(book.list().is_empty(), "acknowledged and cleared is gone");
    }

    #[test]
    fn an_acknowledged_alarm_stays_while_active_and_goes_when_it_clears() {
        let mut book = Book::default();
        book.observe(&rule(EmergencyState::Active), 1.0, 1_000);
        let id = book.list()[0].id;
        assert_eq!(book.acknowledge(&[id], false), vec![id]);
        assert_eq!(book.list()[0].state, "active_acknowledged");
        // Twice is once: the second asking has what it wanted.
        assert_eq!(book.acknowledge(&[id], false), [] as [u64; 0]);

        book.observe(&rule(EmergencyState::Armed), 1.0, 2_000);
        assert_eq!(book.list(), [] as [Alarm; 0]);
    }

    #[test]
    fn one_that_comes_back_before_it_was_acknowledged_is_the_same_alarm() {
        let mut book = Book::default();
        book.observe(&rule(EmergencyState::Active), 1.0, 1_000);
        book.observe(&rule(EmergencyState::Armed), 1.0, 2_000);
        let id = book.list()[0].id;
        book.observe(&rule(EmergencyState::Active), 1.0, 3_000);
        let listed = book.list();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, id);
        assert_eq!(listed[0].state, "active_unacknowledged");
        assert_eq!(listed[0].since, 3_000);
        assert_eq!(listed[0].cleared, None);
    }

    #[test]
    fn acknowledging_all_takes_every_unacknowledged_one_and_names_them() {
        let mut book = Book::default();
        let mut seen = watch(vec![output("foreign", None, Speed::Unpaired)]);
        seen.emergency = EmergencyState::Active;
        seen.moved = 1;
        book.observe(&seen, 1.0, 1_000);
        // The emergency clears, the foreign writer stays.
        seen.emergency = EmergencyState::Armed;
        seen.moved = 0;
        book.observe(&seen, 1.0, 2_000);
        assert_eq!(
            states(&book),
            vec![
                ("emergency", "cleared_unacknowledged"),
                ("foreign_writer", "active_unacknowledged"),
            ]
        );

        let done = book.acknowledge(&[], true);
        assert_eq!(done.len(), 2);
        assert_eq!(
            states(&book),
            vec![("foreign_writer", "active_acknowledged")]
        );
        // A number nobody holds is passed over, not refused.
        assert_eq!(book.acknowledge(&[999], false), [] as [u64; 0]);
    }

    #[test]
    fn a_lost_source_is_a_high_alarm_that_clears_when_it_returns() {
        let mut book = Book::default();
        let changes = book.observe(&rule(EmergencyState::SourceLost), 1.0, 1_000);
        assert_eq!(changes[0].kind, Kind::EmergencySourceLost);
        assert_eq!(changes[0].priority, Priority::High);
        assert_eq!(book.list()[0].source.as_deref(), Some("cpu/0/temp/package"));

        let changes = book.observe(&rule(EmergencyState::Armed), 1.0, 2_000);
        assert_eq!(changes.len(), 1);
        assert!(!changes[0].raised);
    }

    /// A stopped fan: twenty seconds at or above the start, at nought rpm.
    #[test]
    fn a_fan_counts_as_stopped_after_twenty_seconds_and_not_before() {
        let mut book = Book::default();
        let seen = watch(vec![output("curve", Some(60.0), Speed::Rpm(0.0))]);
        assert!(run(&mut book, &seen, 0, 19).is_empty(), "{:?}", book.list());
        let changes = run(&mut book, &seen, 19, 1);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].kind, Kind::FanStopped);
        assert_eq!(changes[0].priority, Priority::Medium);
        let listed = book.list();
        assert_eq!(listed[0].source.as_deref(), Some(CASE));
        assert_eq!(listed[0].duty, Some(60.0));
        assert_eq!(listed[0].start, Some(UNCALIBRATED_START));
        assert_eq!(listed[0].held_s, Some(STALL_S));
    }

    /// A spin-up from standstill is not a stall: one pulse inside the twenty
    /// seconds starts the count again.
    #[test]
    fn a_fan_that_turns_within_the_twenty_seconds_raises_nothing() {
        let mut book = Book::default();
        let still = watch(vec![output("curve", Some(60.0), Speed::Rpm(0.0))]);
        let turning = watch(vec![output("curve", Some(60.0), Speed::Rpm(450.0))]);
        assert_eq!(run(&mut book, &still, 0, 15), [] as [Change; 0]);
        assert_eq!(run(&mut book, &turning, 15, 1), [] as [Change; 0]);
        assert_eq!(run(&mut book, &still, 16, 15), [] as [Change; 0]);
        assert_eq!(book.list(), [] as [Alarm; 0]);
    }

    /// Below its start, a fan that turned and then stands is the stopped-fan
    /// count's question, and it does not ask it. The one pass of turning first
    /// is what makes it that fan: without it the book would see a start that
    /// never turned (ADR-0255; the tests below).
    #[test]
    fn below_its_start_a_still_fan_is_a_fan_told_to_stand() {
        let mut book = Book::default();
        let mut slow = output("curve", Some(35.0), Speed::Rpm(0.0));
        let turned = output("curve", Some(35.0), Speed::Rpm(400.0));
        assert_eq!(
            run(&mut book, &watch(vec![turned]), 0, 1),
            [] as [Change; 0]
        );
        assert_eq!(
            run(&mut book, &watch(vec![slow.clone()]), 1, 60),
            [] as [Change; 0]
        );

        // The calibrated start decides where one was measured.
        slow.start = 30.0;
        assert_eq!(run(&mut book, &watch(vec![slow]), 61, 21).len(), 1);
    }

    /// An output with this role, at this duty and speed.
    fn with_role(role: Option<FanRole>, duty: f32, rpm: f64) -> Output {
        Output {
            role,
            ..output("curve", Some(duty), Speed::Rpm(rpm))
        }
    }

    /// ADR-0255: a stopped pump has every output run at full from the
    /// moment its alarm is raised - acknowledged or not - until it clears,
    /// after five seconds of turning.
    #[test]
    fn a_stopped_pump_has_every_output_run_at_full_until_it_turns_for_five_seconds() {
        let mut book = Book::default();
        let still = watch(vec![with_role(Some(FanRole::Pump), 70.0, 0.0)]);
        let turning = watch(vec![with_role(Some(FanRole::Pump), 100.0, 900.0)]);

        run(&mut book, &still, 0, 19);
        assert!(!book.stall_full(), "nineteen seconds are no alarm yet");
        let raised = run(&mut book, &still, 19, 1);
        assert_eq!(raised.len(), 1, "{raised:?}");
        assert_eq!(raised[0].kind, Kind::PumpStopped);
        assert!(book.stall_full());

        let id = book.list()[0].id;
        book.acknowledge(&[id], false);
        assert!(book.stall_full(), "acknowledged, it still stands");

        run(&mut book, &turning, 20, 4);
        assert!(book.stall_full(), "four seconds of turning are not five");
        let cleared = run(&mut book, &turning, 24, 1);
        assert_eq!(cleared.len(), 1, "{cleared:?}");
        assert!(!cleared[0].raised);
        assert!(!book.stall_full());
    }

    /// The processor's fan does as the pump does; a case fan, the
    /// emergency and an alarm that cleared unacknowledged do not.
    #[test]
    fn only_a_pump_and_the_processor_s_fan_have_every_output_run_at_full() {
        let mut cpu = Book::default();
        run(
            &mut cpu,
            &watch(vec![with_role(Some(FanRole::Cpu), 70.0, 0.0)]),
            0,
            21,
        );
        assert_eq!(cpu.list()[0].priority, "high");
        assert!(cpu.stall_full());
        // Cleared and nobody has acknowledged it: on the list, and over.
        run(
            &mut cpu,
            &watch(vec![with_role(Some(FanRole::Cpu), 100.0, 900.0)]),
            21,
            5,
        );
        assert_eq!(cpu.list()[0].state, "cleared_unacknowledged");
        assert!(!cpu.stall_full());

        let mut case = Book::default();
        run(&mut case, &watch(vec![with_role(None, 70.0, 0.0)]), 0, 21);
        assert_eq!(case.list()[0].code, "fan_stopped");
        assert_eq!(case.list()[0].priority, "medium");
        assert!(!case.stall_full());

        let mut hot = Book::default();
        hot.observe(&rule(EmergencyState::Active), 1.0, 1_000);
        assert_eq!(hot.list()[0].code, "emergency");
        assert!(!hot.stall_full());
    }

    /// ADR-0255: a fan started from standstill that has not
    /// turned twenty seconds later is stopped, below its start threshold
    /// as well - kicked to its start duty first and let fall below it by
    /// its curve, or with no stored start duty and so no kick at all. One
    /// count from the start, at the stopped fan's priority.
    #[test]
    fn a_start_without_effect_below_the_threshold_raises_after_twenty_seconds() {
        for kick in [None, Some(60.0)] {
            let mut book = Book::default();
            let standing = watch(vec![with_role(None, 0.0, 0.0)]);
            let low = watch(vec![with_role(None, 30.0, 0.0)]);
            assert_eq!(run(&mut book, &standing, 0, 30), [] as [Change; 0]);

            // The start at the thirtieth second, the first of the twenty.
            let first = kick.map_or_else(
                || low.clone(),
                |kick| watch(vec![with_role(None, kick, 0.0)]),
            );
            assert_eq!(run(&mut book, &first, 30, 1), [] as [Change; 0]);
            assert_eq!(run(&mut book, &low, 31, 18), [] as [Change; 0]);
            let raised = run(&mut book, &low, 49, 1);
            assert_eq!(raised.len(), 1, "{kick:?}: {raised:?}");
            assert_eq!(raised[0].kind, Kind::FanStopped);
            assert_eq!(raised[0].priority, Priority::Medium);
            assert_eq!(raised[0].duty, Some(30.0));
            assert_eq!(raised[0].start, Some(UNCALIBRATED_START));
            assert!(started_below(&raised[0]));
        }
    }

    /// And for the processor's fan it is high, as a stopped fan's is, and has
    /// every output run at full.
    #[test]
    fn a_processor_fan_that_never_starts_is_high_and_has_every_output_run_at_full() {
        let mut book = Book::default();
        run(
            &mut book,
            &watch(vec![with_role(Some(FanRole::Cpu), 0.0, 0.0)]),
            0,
            5,
        );
        let changes = run(
            &mut book,
            &watch(vec![with_role(Some(FanRole::Cpu), 25.0, 0.0)]),
            5,
            20,
        );
        assert_eq!(changes.len(), 1, "{changes:?}");
        assert_eq!(changes[0].priority, Priority::High);
        assert!(book.stall_full());
    }

    /// A start that turns has done what it was for: when the fan stands
    /// again later below its threshold, that is not this alarm.
    #[test]
    fn a_start_that_turns_raises_nothing() {
        let mut book = Book::default();
        let standing = watch(vec![with_role(None, 0.0, 0.0)]);
        let low = watch(vec![with_role(None, 30.0, 0.0)]);
        let turning = watch(vec![with_role(None, 30.0, 420.0)]);
        assert_eq!(run(&mut book, &standing, 0, 5), [] as [Change; 0]);
        assert_eq!(run(&mut book, &low, 5, 3), [] as [Change; 0]);
        assert_eq!(run(&mut book, &turning, 8, 1), [] as [Change; 0]);
        assert_eq!(run(&mut book, &low, 9, 60), [] as [Change; 0]);
        assert_eq!(book.list(), [] as [Alarm; 0]);
    }

    /// A fan told to stand again ends the start; the next one counts from
    /// its own beginning.
    #[test]
    fn a_fan_told_to_stand_again_starts_the_count_again() {
        let mut book = Book::default();
        let standing = watch(vec![with_role(None, 0.0, 0.0)]);
        let low = watch(vec![with_role(None, 30.0, 0.0)]);
        run(&mut book, &standing, 0, 1);
        assert_eq!(run(&mut book, &low, 1, 15), [] as [Change; 0]);
        assert_eq!(run(&mut book, &standing, 16, 1), [] as [Change; 0]);
        assert_eq!(run(&mut book, &low, 17, 19), [] as [Change; 0]);
        assert_eq!(run(&mut book, &low, 36, 1).len(), 1);
    }

    /// A calibration drives a fan down to a standstill on purpose: nothing is
    /// started while it runs, and the pass that gives the fan back to its
    /// curve is a start.
    #[test]
    fn a_calibration_is_no_start_and_its_end_is_one() {
        let mut book = Book::default();
        let measured = watch(vec![output("calibration", Some(30.0), Speed::Rpm(0.0))]);
        let low = watch(vec![with_role(None, 30.0, 0.0)]);
        assert_eq!(run(&mut book, &measured, 0, 120), [] as [Change; 0]);
        assert_eq!(run(&mut book, &low, 120, 19), [] as [Change; 0]);
        assert_eq!(run(&mut book, &low, 139, 1).len(), 1);
    }

    #[test]
    fn a_stopped_fan_clears_after_turning_for_five_seconds() {
        let mut book = Book::default();
        let still = watch(vec![output("curve", Some(60.0), Speed::Rpm(0.0))]);
        let turning = watch(vec![output("curve", Some(60.0), Speed::Rpm(800.0))]);
        run(&mut book, &still, 0, 21);
        assert_eq!(book.list().len(), 1);

        // Four seconds of turning, a flicker that starts the count again,
        // and then five.
        assert_eq!(run(&mut book, &turning, 21, 4), [] as [Change; 0]);
        assert_eq!(run(&mut book, &still, 25, 1), [] as [Change; 0]);
        assert_eq!(run(&mut book, &turning, 26, 4), [] as [Change; 0]);
        let changes = run(&mut book, &turning, 30, 1);
        assert_eq!(changes.len(), 1);
        assert!(!changes[0].raised);
        assert_eq!(book.list()[0].state, "cleared_unacknowledged");
    }

    #[test]
    fn a_pump_that_stops_is_its_own_alarm_and_high() {
        let mut book = Book::default();
        let mut pump = output("curve", Some(70.0), Speed::Rpm(0.0));
        pump.role = Some(FanRole::Pump);
        let changes = run(&mut book, &watch(vec![pump]), 0, 21);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].kind, Kind::PumpStopped);
        assert_eq!(changes[0].priority, Priority::High);
        assert_eq!(book.list()[0].code, "pump_stopped");
    }

    #[test]
    fn the_processor_fan_stopping_is_high_and_a_case_fan_medium() {
        let mut book = Book::default();
        let mut cpu = output("curve", Some(70.0), Speed::Rpm(0.0));
        cpu.role = Some(FanRole::Cpu);
        let changes = run(&mut book, &watch(vec![cpu]), 0, 21);
        assert_eq!(changes[0].kind, Kind::FanStopped);
        assert_eq!(changes[0].priority, Priority::High);
        assert_eq!(book.list()[0].priority, "high");
    }

    #[test]
    fn without_a_tachometer_there_is_no_stall_alarm() {
        let mut book = Book::default();
        let blind = watch(vec![output("curve", Some(100.0), Speed::Unpaired)]);
        assert_eq!(run(&mut book, &blind, 0, 120), [] as [Change; 0]);
        assert_eq!(book.list(), [] as [Alarm; 0]);
    }

    /// A tachometer that says nothing says neither that the fan stands nor
    /// that it turns.
    #[test]
    fn an_unread_tachometer_neither_raises_nor_clears() {
        let mut book = Book::default();
        let unread = watch(vec![output("curve", Some(100.0), Speed::Unread)]);
        assert_eq!(run(&mut book, &unread, 0, 120), [] as [Change; 0]);

        run(
            &mut book,
            &watch(vec![output("curve", Some(100.0), Speed::Rpm(0.0))]),
            120,
            21,
        );
        assert_eq!(book.list().len(), 1);
        assert_eq!(run(&mut book, &unread, 141, 60), [] as [Change; 0]);
        assert_eq!(book.list()[0].state, "active_unacknowledged");
    }

    #[test]
    fn a_fan_being_calibrated_is_not_a_stopped_fan() {
        let mut book = Book::default();
        let measured = watch(vec![output("calibration", Some(45.0), Speed::Rpm(0.0))]);
        assert_eq!(run(&mut book, &measured, 0, 120), [] as [Change; 0]);
    }

    #[test]
    fn a_fan_with_its_hardware_is_not_judged() {
        let mut book = Book::default();
        let board = watch(vec![output("hardware", None, Speed::Rpm(0.0))]);
        assert_eq!(run(&mut book, &board, 0, 120), [] as [Change; 0]);
    }

    /// The seconds that count are the watched ones: a pass after a night of
    /// sleep stands for one cycle.
    #[test]
    fn a_long_pass_counts_only_what_was_watched() {
        let mut book = Book::default();
        let still = watch(vec![output("curve", Some(60.0), Speed::Rpm(0.0))]);
        assert_eq!(book.observe(&still, 1.0, 0), [] as [Change; 0]);
        assert_eq!(book.observe(&still, 1.0, 3_600_000), [] as [Change; 0]);
        assert_eq!(book.list(), [] as [Alarm; 0]);
    }

    #[test]
    fn a_sensor_counts_as_failed_after_ten_seconds_blind_and_back_after_ten_more() {
        let mut book = Book::default();
        let blind = watch(vec![output("blind", None, Speed::Unpaired)]);
        let seeing = watch(vec![output("curve", Some(40.0), Speed::Unpaired)]);
        assert_eq!(run(&mut book, &blind, 0, 9), [] as [Change; 0]);
        let changes = run(&mut book, &blind, 9, 1);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].kind, Kind::SensorFailed);
        assert_eq!(changes[0].priority, Priority::Medium);
        assert_eq!(book.list()[0].held_s, Some(BLIND_S));

        // Back for nine seconds, blind once, back again: the ten start over.
        assert_eq!(run(&mut book, &seeing, 10, 9), [] as [Change; 0]);
        assert_eq!(run(&mut book, &blind, 19, 1), [] as [Change; 0]);
        assert_eq!(run(&mut book, &seeing, 20, 9), [] as [Change; 0]);
        let changes = run(&mut book, &seeing, 29, 1);
        assert_eq!(changes.len(), 1);
        assert!(!changes[0].raised);
    }

    #[test]
    fn a_foreign_writer_is_an_alarm_at_once_and_clears_when_reclaimed() {
        let mut book = Book::default();
        let changes = book.observe(
            &watch(vec![output("foreign", None, Speed::Unpaired)]),
            0.0,
            0,
        );
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].kind, Kind::ForeignWriter);
        let changes = book.observe(
            &watch(vec![output("curve", Some(50.0), Speed::Unpaired)]),
            1.0,
            1_000,
        );
        assert_eq!(changes.len(), 1);
        assert!(!changes[0].raised);
    }

    /// ADR-0272: an output whose hand-back after the foreign write failed -
    /// `foreign_unreturned` - raises the same alarm, and the alarm carries
    /// that the other program alone drives it. A later hand-back that goes
    /// through makes the row `foreign` again, and the alarm follows it; once
    /// it has cleared it keeps what it said last.
    #[test]
    fn a_foreign_writer_whose_hand_back_failed_says_so_while_it_stands() {
        let mut book = Book::default();
        let changes = book.observe(
            &watch(vec![output("foreign_unreturned", None, Speed::Unpaired)]),
            0.0,
            0,
        );
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].kind, Kind::ForeignWriter);
        assert!(changes[0].raised);
        let raised = book.list();
        assert_eq!(raised[0].code, "foreign_writer");
        assert!(raised[0].unreturned, "{raised:?}");

        // Handed back after all - a sleep's hand-back, say: the same alarm,
        // and no longer `unreturned`.
        let changes = book.observe(
            &watch(vec![output("foreign", None, Speed::Unpaired)]),
            1.0,
            1_000,
        );
        assert_eq!(changes, [] as [Change; 0]);
        let followed = book.list();
        assert_eq!(followed.len(), 1);
        assert_eq!(followed[0].id, raised[0].id);
        assert!(!followed[0].unreturned, "{followed:?}");

        // Unreturned again, then taken back: cleared, as it last said.
        book.observe(
            &watch(vec![output("foreign_unreturned", None, Speed::Unpaired)]),
            1.0,
            2_000,
        );
        let changes = book.observe(
            &watch(vec![output("curve", Some(50.0), Speed::Unpaired)]),
            1.0,
            3_000,
        );
        assert_eq!(changes.len(), 1);
        assert!(!changes[0].raised);
        let cleared = book.list();
        assert_eq!(cleared[0].state, "cleared_unacknowledged");
        assert!(cleared[0].unreturned, "{cleared:?}");
        // And a plain foreign writer's alarm never carries it.
        let mut plain = Book::default();
        plain.observe(
            &watch(vec![output("foreign", None, Speed::Unpaired)]),
            0.0,
            0,
        );
        assert!(!plain.list()[0].unreturned);
    }

    /// An output that left the layout cannot clear its alarm by itself.
    #[test]
    fn an_output_that_is_gone_clears_what_it_raised() {
        let mut book = Book::default();
        book.observe(
            &watch(vec![output("foreign", None, Speed::Unpaired)]),
            0.0,
            0,
        );
        let changes = book.observe(&watch(Vec::new()), 1.0, 1_000);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].kind, Kind::ForeignWriter);
        assert!(!changes[0].raised);
        assert_eq!(book.list()[0].state, "cleared_unacknowledged");
    }

    #[test]
    fn numbers_are_never_handed_out_twice() {
        let mut book = Book::default();
        book.observe(&rule(EmergencyState::Active), 0.0, 0);
        let first = book.list()[0].id;
        book.acknowledge(&[first], false);
        book.observe(&rule(EmergencyState::Armed), 1.0, 1_000);
        book.observe(&rule(EmergencyState::Active), 1.0, 2_000);
        assert_ne!(book.list()[0].id, first);
    }

    #[test]
    fn the_watch_takes_the_paired_tachometer_the_calibrated_start_and_the_role() {
        use hwcockpit_config::{Calibration, ControlConfig};
        use hwcockpit_engine::backend::ControlDescriptor;
        use hwcockpit_engine::model::{ControlId, Duty};

        let control = |id: &str, tachometer: Option<&str>, writable: bool| ControlDescriptor {
            id: ControlId::new(id).expect("id"),
            name: id.to_owned(),
            min_duty: Duty::ZERO,
            supports_zero: true,
            stopping_needs_release: false,
            automatic_of_its_own: false,
            no_firmware_automatic: false,
            calibrate_first: false,
            consent_first: false,
            prove_first: false,
            consented: false,
            writable,
            tachometer: tachometer.map(|sensor| SensorId::new(sensor).expect("id")),
        };
        let inventory = Inventory {
            sensors: Vec::new(),
            controls: vec![
                control("mock/control/1", Some("mock/fan/1"), true),
                control("mock/control/2", None, true),
                control("mock/control/3", Some("mock/fan/3"), true),
                control("mock/control/4", Some("mock/fan/4"), false),
            ],
        };
        let mut config = Config::default();
        let paired = ControlConfig {
            paired_sensor: Some("mock/fan/2".to_owned()),
            role: Some(FanRole::Pump),
            calibration: Some(Calibration {
                start: 28.0,
                stop: 20.0,
                rpm_min: 300,
                rpm_max: 2000,
                table: Vec::new(),
            }),
            ..ControlConfig::default()
        };
        config.controls.insert("mock/control/2".to_owned(), paired);

        let mut readings = Readings::new();
        readings.set(
            SensorId::new("mock/fan/1").expect("id"),
            SensorValue::valid(900.0),
        );
        readings.set(
            SensorId::new("mock/fan/2").expect("id"),
            SensorValue::valid(0.0),
        );

        let applied = vec![
            (Some(50.0), "curve".to_owned()),
            (Some(60.0), "curve".to_owned()),
            (None, "blind".to_owned()),
        ];
        let seen = watch_of(
            &config,
            &inventory,
            &readings,
            &applied,
            (EmergencyState::Armed, 0, None),
        );

        assert_eq!(seen.outputs.len(), 3, "the read-only output is not judged");
        assert_eq!(seen.outputs[0].speed, Speed::Rpm(900.0));
        assert!((seen.outputs[0].start - UNCALIBRATED_START).abs() < f32::EPSILON);
        assert_eq!(
            seen.outputs[1].speed,
            Speed::Rpm(0.0),
            "the configuration pairs it"
        );
        assert!((seen.outputs[1].start - 28.0).abs() < f32::EPSILON);
        assert_eq!(seen.outputs[1].role, Some(FanRole::Pump));
        assert_eq!(seen.outputs[2].speed, Speed::Unread);
        assert_eq!(seen.outputs[2].reason, "blind");
    }

    /// ADR-0220: a bus held while an output of its source is taken
    /// over is a high alarm once it has lasted the watchdog's patience, not
    /// before - and it clears the moment the source is no longer held up.
    #[test]
    fn a_held_bus_is_an_alarm_after_the_patience_and_clears_when_it_is_free() {
        let mut book = Book::default();
        let held = watch(Vec::new()).holding_up(vec!["lpc/nct6798d".to_owned()], 5.0);

        assert!(
            run(&mut book, &held, 0, 4).is_empty(),
            "four seconds are not five"
        );
        let raised = run(&mut book, &held, 4, 1);
        assert_eq!(raised.len(), 1, "{raised:?}");
        assert_eq!(raised[0].kind, Kind::BusHeld);
        assert!(raised[0].raised);
        assert_eq!(raised[0].priority, Priority::High);
        assert_eq!(raised[0].source.as_deref(), Some("lpc/nct6798d"));
        assert_eq!(book.list()[0].code, "bus_held");
        assert!(run(&mut book, &held, 5, 10).is_empty(), "raised once");

        let free = watch(Vec::new()).holding_up(Vec::new(), 5.0);
        let cleared = run(&mut book, &free, 15, 1);
        assert_eq!(cleared.len(), 1, "{cleared:?}");
        assert_eq!(cleared[0].kind, Kind::BusHeld);
        assert!(!cleared[0].raised);
    }

    /// A held bus that lets go before the patience is over starts again
    /// from nought: an ordinary update of another program is no alarm.
    #[test]
    fn a_bus_held_for_a_moment_and_again_counts_from_nought() {
        let mut book = Book::default();
        let held = watch(Vec::new()).holding_up(vec!["lpc/nct6798d".to_owned()], 5.0);
        let free = watch(Vec::new()).holding_up(Vec::new(), 5.0);

        assert_eq!(run(&mut book, &held, 0, 4), []);
        assert_eq!(run(&mut book, &free, 4, 1), []);
        assert!(run(&mut book, &held, 5, 4).is_empty(), "counted afresh");
        assert_eq!(run(&mut book, &held, 9, 1).len(), 1);
    }

    /// ADR-0223: an output the frame calls `undriveable` is a high alarm
    /// at once, about that output, and it clears when the output reports
    /// something else.
    #[test]
    fn an_output_given_up_on_is_a_high_alarm_until_it_is_taken_back() {
        let mut book = Book::default();
        let given_up = watch(vec![output("undriveable", None, Speed::Unpaired)]);
        let raised = run(&mut book, &given_up, 0, 1);
        assert_eq!(raised.len(), 1, "{raised:?}");
        assert_eq!(raised[0].kind, Kind::ControlUndriveable);
        assert_eq!(raised[0].priority, Priority::High);
        assert_eq!(raised[0].source.as_deref(), Some(CASE));
        assert!(run(&mut book, &given_up, 1, 5).is_empty(), "raised once");

        let back = watch(vec![output("curve", Some(40.0), Speed::Unpaired)]);
        let cleared = run(&mut book, &back, 6, 1);
        assert_eq!(cleared.len(), 1, "{cleared:?}");
        assert_eq!(cleared[0].kind, Kind::ControlUndriveable);
        assert!(!cleared[0].raised);
    }

    /// Found on 2026-11-20: an output given up on that nothing reached is
    /// the same alarm, and a change between the two reasons - its hand-back
    /// confirmed at last - neither clears it nor raises it again.
    #[test]
    fn an_output_given_up_on_that_nothing_reached_is_the_same_alarm() {
        let mut book = Book::default();
        let unreached = watch(vec![output("undriveable_unreached", None, Speed::Unpaired)]);
        let raised = run(&mut book, &unreached, 0, 1);
        assert_eq!(raised.len(), 1, "{raised:?}");
        assert_eq!(raised[0].kind, Kind::ControlUndriveable);
        assert_eq!(raised[0].priority, Priority::High);

        let with_firmware = watch(vec![output("undriveable", None, Speed::Unpaired)]);
        assert!(
            run(&mut book, &with_firmware, 1, 5).is_empty(),
            "neither cleared nor raised again"
        );
    }

    /// Decided on 2026-11-18, the alarm's half: while the frame says
    /// `undriveable_unreached`, `control_undriveable` carries `unreached`, so
    /// that no window claims a hand-back that did not happen. It follows the
    /// row while it stands - the hand-back confirmed at last, it says so no
    /// more -, keeps what it said last once it has cleared, and an output
    /// with its firmware never carries it.
    #[test]
    fn an_output_given_up_on_that_nothing_reached_says_so_while_it_stands() {
        let mut book = Book::default();
        let unreached = watch(vec![output("undriveable_unreached", None, Speed::Unpaired)]);
        let with_firmware = watch(vec![output("undriveable", None, Speed::Unpaired)]);
        run(&mut book, &unreached, 0, 1);
        let raised = book.list();
        assert_eq!(raised[0].code, "control_undriveable");
        assert!(raised[0].unreached, "{raised:?}");
        assert!(!raised[0].unreturned);

        run(&mut book, &with_firmware, 1, 1);
        let followed = book.list();
        assert_eq!(followed.len(), 1);
        assert_eq!(followed[0].id, raised[0].id, "the same alarm");
        assert!(!followed[0].unreached, "{followed:?}");

        // Unreached again, then taken back: cleared, as it last said.
        run(&mut book, &unreached, 2, 1);
        let back = watch(vec![output("curve", Some(50.0), Speed::Unpaired)]);
        assert_eq!(run(&mut book, &back, 3, 1).len(), 1);
        let cleared = book.list();
        assert_eq!(cleared[0].state, "cleared_unacknowledged");
        assert!(cleared[0].unreached, "{cleared:?}");

        let mut plain = Book::default();
        run(&mut plain, &with_firmware, 0, 1);
        assert!(!plain.list()[0].unreached);
    }

    /// ADR-0223: a run whose state file could not be read is a high
    /// alarm from its first pass, with no output named.
    #[test]
    fn an_unreadable_state_file_is_a_high_alarm_from_the_first_pass() {
        let mut book = Book::default();
        let held = watch(Vec::new()).unreadable(true);
        let raised = run(&mut book, &held, 0, 1);
        assert_eq!(raised.len(), 1, "{raised:?}");
        assert_eq!(raised[0].kind, Kind::StateUnreadable);
        assert_eq!(raised[0].priority, Priority::High);
        assert_eq!(raised[0].source, None);
        assert_eq!(book.list()[0].code, "state_unreadable");
        assert!(run(&mut book, &held, 1, 10).is_empty(), "raised once");
    }
}
