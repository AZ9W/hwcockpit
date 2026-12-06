// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The control loop: readings in, duties out.
//!
//! One tick per cycle. It touches no hardware and reads no clock - everything
//! it needs is in its arguments and its own state, which is what lets a whole
//! hour of operation be tested in a millisecond.
//!
//! # Order of operations
//!
//! The order is not arbitrary, and getting it wrong produces a fan that
//! behaves almost right:
//!
//! 1. The **emergency rule** is checked first and overrides everything - for
//!    the controls this regulator drives. One no profile regulates is not in
//!    it and stays with its firmware (ADR-0028). Beside the processor's rule
//!    each graphics card and each drive has one of its own, with its own
//!    thresholds and its own hold, and doing to the controls what the
//!    processor's does ([`DeviceRule`], ADR-0253). After them, and in the same
//!    way, the **stall reaction**: while the caller says a pump or the
//!    processor's fan stands although it is driven, every control runs at
//!    full ([`Regulator::set_stall_full`], ADR-0255).
//! 2. The **curve** produces a target, or produces nothing.
//! 3. The **offset** shifts it (F-005).
//! 4. **Nought is read as a decision** - a fan that may stand still is
//!    stopped rather than lifted (F-031, F-032).
//! 5. The **minimum** raises everything else (F-005), and never below what
//!    the hardware can do (`security-model.md`, 2.3).
//! 6. **Start and stop** decide whether the fan turns at all (F-005).
//! 7. The **step limits** bound how fast the duty may change (F-005), and are
//!    the discrete form of the response time in F-010.
//!
//! # Nought and the minimum are not the same question
//!
//! A curve that asks for ten percent on a fan that cannot go below thirty is
//! asking for the slowest the fan can turn - so it turns at thirty. A curve
//! that asks for nought is asking for silence, and lifting that to thirty
//! would answer a question nobody asked. The two readings differ only at the
//! one value, and that one value is the whole of zero RPM.
//!
//! Whether a fan may stand still at all is [`ControlParameters::may_stop`],
//! and it is false unless something says otherwise: a fan that stops when it
//! should not is a failure nobody hears until the hardware is warm.
//!
//! Steps five and six are where the care is. A start kick that is rate limited
//! never starts anything, and a fan told to run below its stop threshold sits
//! there stalled, drawing current and moving no air.
//!
//! # Two additions beyond the requirements
//!
//! Both earn their place by preventing a failure that the listed parameters
//! alone allow:
//!
//! - **A hold time around starting and stopping.** Without it a fan whose
//!   target sits on its stop threshold starts and stops every cycle. That is
//!   audible, it wears the bearing, and no combination of the specified
//!   parameters prevents it. Thirty seconds unless the output says
//!   otherwise (ADR-0205; `hold` in `crate::plan`). A stopped fan whose curve
//!   asks for [`hwcockpit_config::CLEAR_REQUEST`] or more is not that case,
//!   and starts at once (ADR-0257; `settle_running`).
//! - **A grace period before a blind control goes to its error behaviour.** A
//!   control whose sensor stops answering has to end up somewhere safe, but a
//!   single dropped sample is not a failure. And the way back is as long as
//!   the way there (ADR-0025): a sensor that flickers must not move a fan
//!   between the board and HardwareCockpit every other cycle.
//!
//! # Without a reading
//!
//! Where a control goes then is its [`OnError`] (ADR-0025): back to the board
//! by default, or a fixed duty. Either way the reason is [`Reason::Blind`]
//! (ADR-0026): the reason says why, the duty says where. Back to the board
//! has no duty to report - HardwareCockpit does not know what the board does - so a
//! [`Decision`] carries its duty as an `Option`, and `None` means "hand it
//! back", never a number that could be written by mistake.

use std::collections::HashMap;

use crate::backend::Readings;
use crate::calibration::Profile;
use crate::curve::{Curve, CurveState, CurveValue};
use crate::model::{
    ControlId, Driving, Duty, Percent, PercentPerSecond, Rpm, Seconds, SensorId, SensorValue, Step,
};

/// What a control does when its curve has no reading (ADR-0025).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum OnError {
    /// Back to the board's own control until the reading returns - the
    /// default.
    #[default]
    Hardware,
    /// A fixed duty in percent. The plan keeps it at or above the control's
    /// minimum and never at nought, and gives a pump a hundred - and an
    /// output without an automatic of its own, where nothing is stored, too
    /// (ADR-0250).
    ///
    /// A [`Percent`] rather than a [`Duty`], so that the loop's arithmetic
    /// with it stays what it was: `on_error` clamps it as it always did and
    /// holds the result as the duty the curve takes the fan back from - a
    /// `NaN` stays one there instead of becoming the hundred of `Duty::new`.
    Fixed(Percent),
}

/// What a control does with the duty its curve asks for (F-005).
///
/// Percentages, rates and times each in a type of their own - [`Percent`],
/// [`PercentPerSecond`], [`Seconds`] - so that none can be given where
/// another is meant:
///
/// ```compile_fail
/// use hwcockpit_engine::model::Percent;
/// use hwcockpit_engine::regulation::ControlParameters;
///
/// // A hold time is seconds, not a duty.
/// let _ = ControlParameters {
///     hold_s: Percent::new(30.0),
///     ..ControlParameters::default()
/// };
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct ControlParameters {
    /// Duty the control never goes below while running.
    pub minimum: Percent,
    /// Added to whatever the curve says, in percentage points; negative to
    /// subtract.
    pub offset: Percent,
    /// Largest increase per second, if the rise is to be limited.
    pub step_up: Option<PercentPerSecond>,
    /// Largest decrease per second, if the fall is to be limited.
    pub step_down: Option<PercentPerSecond>,
    /// Duty needed to get the fan turning from standstill.
    pub start: Option<Percent>,
    /// Duty below which the fan is stopped instead of run.
    pub stop: Option<Percent>,
    /// Whether this control may stand still (F-031, F-032).
    ///
    /// Set from what the hardware reports it can do. Without it a curve
    /// asking for nought is treated like any other value below the minimum
    /// and lifted to it, because a fan that must keep turning has to keep
    /// turning whatever the curve says.
    pub may_stop: bool,
    /// How long a fan stays started or stopped before it may change again,
    /// in seconds.
    ///
    /// Beyond the requirements; see the module notes.
    pub hold_s: Seconds,
    /// How long a control may be without a reading before it goes to its
    /// error behaviour, in seconds.
    ///
    /// Beyond the requirements; see the module notes.
    pub blind_grace_s: Seconds,
    /// Where it goes then (ADR-0025).
    pub on_error: OnError,
    /// How long readings have to keep arriving before it follows its curve
    /// again, in seconds.
    pub recover_s: Seconds,
    /// Whether the emergency rule hands it back to the device's own
    /// automatic control instead of pulling it to 100 % (ADR-0041).
    ///
    /// Set from what the hardware reports
    /// (`ControlDescriptor::automatic_of_its_own`), never from the file.
    pub back_in_emergency: bool,
}

impl Default for ControlParameters {
    /// Parameters that do as little as possible.
    ///
    /// No offset, no limits, no stopping: a control configured this way
    /// follows its curve exactly. Every deviation from that is something
    /// somebody chose.
    fn default() -> Self {
        Self {
            minimum: Percent::ZERO,
            offset: Percent::ZERO,
            step_up: None,
            step_down: None,
            start: None,
            stop: None,
            may_stop: false,
            hold_s: Seconds::ZERO,
            blind_grace_s: Seconds::new(3.0),
            on_error: OnError::Hardware,
            recover_s: Seconds::new(3.0),
            back_in_emergency: false,
        }
    }
}

/// How the numbers a curve produces are to be read (F-017).
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Output {
    /// Duties in percent, which is what a curve holds unless it says
    /// otherwise.
    #[default]
    Percent,
    /// Speeds in rpm, turned into duties by this fan's own measurements.
    ///
    /// Only a calibrated control can be driven this way, and that is not a
    /// formality: a speed means nothing until somebody has found out which
    /// duty produces it on this fan, in this machine, with this cable
    /// (F-004). Without the profile there is no honest conversion, so a
    /// control that has none is not driven in rpm at all.
    Rpm(Profile),
}

impl Output {
    /// Reads the number a curve produced as a duty in percent.
    ///
    /// In rpm mode this is where a speed becomes something a chip can be
    /// told, and the one place it does: a [`CurveValue`] is no percentage to
    /// anything else. It can fail - a profile
    /// with no measurements in it answers nothing, and nothing is the right
    /// answer: a fan asked for a speed nobody has measured would otherwise be
    /// given a number invented on the spot.
    ///
    /// The percentage comes out as it stands, not clamped and not checked:
    /// a curve may ask for more than full, and what is not a number is for
    /// the caller to catch (`drive` does).
    #[must_use]
    pub fn read(&self, value: CurveValue) -> Option<Percent> {
        match self {
            Self::Percent => Some(Percent::new(value.number())),
            Self::Rpm(profile) => {
                let rpm = Rpm::new(value.number());
                profile.duty_for_rpm(rpm.whole()).map(Percent::from)
            }
        }
    }
}

/// What a control is assigned to do.
#[derive(Debug, Clone, PartialEq)]
pub struct Assignment {
    /// The control being driven.
    pub control: ControlId,
    /// The rule it follows.
    pub curve: Curve,
    /// How that rule is applied.
    pub parameters: ControlParameters,
    /// What the numbers of the curve mean.
    pub output: Output,
    /// Where the rule comes from - a curve, or a duty somebody set.
    pub origin: Origin,
}

/// Where an assignment's rule comes from.
///
/// A fixed duty (F-001) is planned as a flat curve, because that is all it
/// is to the regulator. But it is not what anybody chose, and a window that
/// said "curve" for it would describe a rule that does not exist. So the
/// assignment carries where it came from, and the decision reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// A curve from the configuration.
    Curve,
    /// A duty set by hand in the profile (`manual`).
    Manual,
}

/// The rule that overrides every curve (`security-model.md`, 2.3).
///
/// Thresholds are deliberately not defaulted here. They belong to the hardware
/// (TjMax on Intel, the Tctl limit per AMD family) and the safety model leaves
/// them open until M1. A guess would either fire in normal operation or never
/// fire at all.
#[derive(Debug, Clone, PartialEq)]
pub struct Emergency {
    /// Sensors that may trigger it.
    ///
    /// Hardware sensors only. A program's sensors can neither trigger the
    /// rule nor hold it off, because a program that stops delivering must
    /// not be able to disable a thermal safeguard.
    pub sources: Vec<SensorId>,
    /// Temperature at or above which the rule takes hold.
    pub enter_celsius: f32,
    /// Temperature every source must fall below before it lets go.
    pub exit_celsius: f32,
    /// Seconds a source must stay at or above `enter_celsius` before the
    /// rule takes hold (ADR-0020; ADR-0076), counted in watched time
    /// ([`Step::watched`]) and started again by a single cool reading. A
    /// pass in which no source gives a reading neither counts nor starts it
    /// again, unless the silence lasts as long as the grace of a lost source
    /// ([`SOURCE_LOST_GRACE_S`]; ADR-0258). The pass that sees the heat
    /// counts towards it, so at a cycle of one second zero and one both mean
    /// at once.
    ///
    /// A single boost spike lands in one reading; a processor that is
    /// actually at its limit stays there. Letting go is not delayed: that
    /// already waits for every source to be well below.
    pub hold_s: f32,
}

/// The emergency rule of one device with a limit of its own: a graphics
/// card or a drive (ADR-0253).
///
/// Beside the processor's [`Emergency`] and not one of its sources: each
/// device has its own entry, its own exit and its own hold, so that a cool
/// drive never starts the hold of a hot card again, and a device whose
/// reading is missing neither takes hold nor keeps its rule holding. What
/// the rule does when it holds is the processor's: every control at full, or
/// back with its device's own automatic where it has one (ADR-0041), with
/// the reason [`Reason::Emergency`].
///
/// A missing reading is neither hot nor cool (ADR-0253): a hard
/// disk asleep, a card in its lowest state. A pass without one does not
/// count towards the hold and does not start it again, as for the
/// processor's rule (ADR-0258), and a silence as long as the grace of a lost
/// source ([`SOURCE_LOST_GRACE_S`]) starts it again; but the rule does not
/// hold through it, and nothing is handed to its firmware for it - no rule
/// of this kind is armed or lost in the sense of ADR-0020, or of
/// ADR-0223. After a gap shorter than that grace, a rule that held
/// before it carries on where it stood: a reading at or above its exit
/// takes it up again at once, and one under its exit lets it go and starts
/// the hold again (decided on 2026-11-21). Through the gap such a rule
/// stands ([`Outcome::standing`]): not in force, but not let go either, so
/// that its emergency is said to a person until it really lets go
/// (decided on 2026-11-21).
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceRule {
    /// The device's temperature: a hardware sensor, as for the processor's
    /// rule.
    pub source: SensorId,
    /// Temperature at or above which it takes hold.
    pub enter_celsius: f32,
    /// Temperature its source must fall below before it lets go.
    pub exit_celsius: f32,
    /// Seconds its source must stay at or above `enter_celsius` before it
    /// takes hold, counted as [`Emergency::hold_s`] is.
    pub hold_s: f32,
}

/// How one device's rule stands, from one pass to the next (ADR-0253).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct DeviceHold {
    /// Watched seconds the source has been read at or above the entry:
    /// cleared by a reading below it, and by a silence as long as the grace
    /// of a lost source; left as it stands by a pass without a reading.
    over_s: f32,
    /// Watched seconds in a row without a reading.
    silent_s: f32,
    /// Whether the rule held this pass.
    holding: bool,
    /// Whether the rule held in the pass before its reading went missing,
    /// for as long as the silence since is shorter than the grace of a lost
    /// source: the next reading takes it up again where it stood.
    held_before_gap: bool,
}

/// Whether a fan is turning, and for how long it has been that way.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Spin {
    Stopped { for_s: f32 },
    Running { for_s: f32 },
}

/// What one control remembers between cycles.
#[derive(Debug, Clone, PartialEq)]
struct State {
    curve: CurveState,
    spin: Spin,
    duty: Percent,
    blind_s: f32,
    /// Whether its curve has ever produced a target.
    started: bool,
    /// In its error behaviour, until readings have kept arriving long enough.
    fault: bool,
    /// How long they have been arriving while it is in it, in seconds.
    good_s: f32,
}

impl Default for State {
    fn default() -> Self {
        Self {
            curve: CurveState::default(),
            // A control starts from the assumption that nothing is turning,
            // and that it has been that way long enough to start at once: the
            // first pass that wants movement pays for a start kick. Assuming
            // the opposite would skip it and leave a fan stalled.
            spin: Spin::Stopped { for_s: f32::MAX },
            duty: Percent::ZERO,
            blind_s: 0.0,
            started: false,
            fault: false,
            good_s: 0.0,
        }
    }
}

/// Why a control ended up at the duty it did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// Its curve produced a target and it followed.
    Curve,
    /// It holds the duty set for it by hand (F-001).
    Manual,
    /// Its curve had no usable reading and the grace period has run out: it
    /// is in its error behaviour (ADR-0025) - with the board where the duty
    /// is `None`, at its fixed duty where there is one (ADR-0026).
    Blind,
    /// The emergency rule is in force. Only ever given to a control the
    /// regulator drives (ADR-0028): at 100 %, or with the duty `None` where
    /// the device has an automatic control of its own (ADR-0041).
    Emergency,
    /// As [`Reason::Blind`], and why: a source of its curve reads outside what
    /// its kind of sensor can give, and is not believed (ADR-0206).
    Implausible,
    /// The emergency rule has had no source for [`SOURCE_LOST_GRACE_S`], and
    /// every control it stands behind goes back to its firmware with the duty
    /// `None` until a source has delivered for as long again (ADR-0223;
    /// ADR-0059). What the caller does for an output with no firmware
    /// automatic to go back to - run it at full - is the caller's: the
    /// regulator knows controls, not devices.
    SourceLost,
    /// A pump or the processor's fan stands although it is driven, and every
    /// control runs at full until it turns again - the standing one included
    /// (ADR-0255; [`Regulator::set_stall_full`]). As under
    /// [`Reason::Emergency`]: at 100 %, or with the duty `None` where the
    /// device has an automatic control of its own (ADR-0041).
    StallFull,
}

impl Reason {
    /// The code a frame and the log carry for it (`ipc.md`, section 5).
    ///
    /// Spelt out rather than read off the variant's name, so that renaming a
    /// variant cannot quietly change the protocol.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::Curve => "curve",
            Self::Manual => "manual",
            Self::Blind => "blind",
            Self::Emergency => "emergency",
            Self::Implausible => "implausible",
            Self::SourceLost => "source_lost",
            Self::StallFull => "stall_full",
        }
    }
}

/// How long the emergency rule may be without a source before every control
/// it stands behind is handed back to its firmware, and how long a source has
/// to deliver again before they are taken over again, in watched seconds
/// (ADR-0223).
///
/// Thirty: three times the rule's hold time of ADR-0076, so that a reading
/// that drops out for a few passes - a sampler late after a wake, a driver
/// that answers slowly once - moves no fan, and short enough that a curve
/// does not hold a case fan at nought for long with no rule behind it.
/// ADR-0059 decided the hand-back and left this number open.
pub const SOURCE_LOST_GRACE_S: f32 = 30.0;

/// What one control was told to do this cycle.
#[derive(Debug, Clone, PartialEq)]
pub struct Decision {
    /// The control.
    pub control: ControlId,
    /// The duty it was given - or `None`: hand it back to the board.
    pub duty: Option<Duty>,
    /// Why.
    pub reason: Reason,
}

/// The result of one cycle.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outcome {
    /// One decision per control, in the order the controls were added.
    pub decisions: Vec<Decision>,
    /// Whether an emergency rule was in force: the processor's, or one of a
    /// device's ([`Outcome::devices`], ADR-0253).
    pub emergency: bool,
    /// What the processor's emergency rule was doing this cycle (ADR-0059).
    /// [`EmergencyState::Active`] for that rule alone: a device's rule in
    /// force is [`Outcome::devices`].
    pub emergency_state: EmergencyState,
    /// The sources of the device rules in force this cycle, in the order
    /// they were set ([`Regulator::set_device_rules`], ADR-0253).
    pub devices: Vec<SensorId>,
    /// The sources of the device rules that stand through a gap in their
    /// reading this cycle, in the same order: each held in the pass before
    /// its reading went missing, and the silence since is shorter than the
    /// grace of a lost source ([`SOURCE_LOST_GRACE_S`]; decided on
    /// 2026-11-21).
    ///
    /// Not in force, and not in [`Outcome::devices`]: the controls follow
    /// their curves for the pass, as ADR-0253 has it, and the
    /// decisions say so. But such a rule has not let go - the next reading at
    /// or above its exit takes it up again at once -, so whoever says the
    /// device's emergency to a person keeps saying it through the gap, and
    /// ends it only when the rule does: at a reading under its exit, or when
    /// the silence reaches the grace and the rule leaves this list.
    pub standing: Vec<SensorId>,
}

/// What the emergency rule is doing, cycle by cycle (ADR-0059).
///
/// The rule is the only safeguard for "set it and walk away", and until this
/// existed it could stop working without anybody being told: whether it was
/// armed was decided once at startup, and a source that went quiet afterwards
/// left the curves running and the safeguard silently gone.
///
/// This says what is true *this cycle*, and a state that reports what it sees
/// cannot be wrong about it. How long silence has to last before the controls
/// go back to their firmware - ADR-0059's open number - is answered beside it,
/// by [`SOURCE_LOST_GRACE_S`] and [`Regulator::yielded`] (ADR-0223).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum EmergencyState {
    /// No rule: no source was found to arm it with (ADR-0020).
    #[default]
    Unarmed,
    /// Armed, and at least one source is being read.
    Armed,
    /// In force right now - every regulated control is at full, or back with
    /// its device's own automatic where it has one (ADR-0041).
    Active,
    /// Armed, but not one of its sources gave a reading this cycle.
    ///
    /// The rule cannot take hold while this holds: entering needs a valid
    /// reading over the threshold, and there is none.
    SourceLost,
}

impl EmergencyState {
    /// The language-neutral code the interface translates (NF-012).
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::Unarmed => "unarmed",
            Self::Armed => "armed",
            Self::Active => "active",
            Self::SourceLost => "source_lost",
        }
    }
}

/// The control loop.
#[derive(Debug, Clone, Default)]
pub struct Regulator {
    entries: Vec<(Assignment, State)>,
    emergency: Option<Emergency>,
    emergency_active: bool,
    /// What the rule is doing, as the interface has to be able to say it
    /// (ADR-0059). Kept on the regulator and not only on the outcome so that
    /// it survives a cycle nobody asked about.
    emergency_state: EmergencyState,
    /// Watched seconds some source has been read at or above the threshold:
    /// cleared by a reading below it, left as it stands by a pass without
    /// any reading until the silence reaches the grace of a lost source
    /// (ADR-0258; `check_emergency`).
    emergency_over_s: f32,
    /// What has been decided so far this cycle, for the curves that follow
    /// another control (F-015). Kept between ticks only to save the
    /// allocation; it is emptied at the top of every one.
    driving: Driving,
    /// The order the entries are decided in, once worked out; `None` after
    /// an assignment, until the next tick works it out again.
    order: Option<Vec<usize>>,
    /// The sensors not believed this pass (ADR-0206): a control left blind
    /// by one of them says so ([`Reason::Implausible`]).
    doubted: std::collections::HashSet<SensorId>,
    /// How the rule has stood towards its sources, for the hand-back of
    /// ADR-0223.
    grace: Grace,
    /// Whether a pump or the processor's fan stands although it is driven,
    /// as the caller said it last (ADR-0255; [`Regulator::set_stall_full`]).
    stall_full: bool,
    /// The rules of the devices with a limit of their own, and how each
    /// stands (ADR-0253; [`Regulator::set_device_rules`]).
    devices: Vec<(DeviceRule, DeviceHold)>,
}

/// How long the emergency rule has been without a source, or with one again,
/// and whether its controls are with their firmware for it (ADR-0223).
#[derive(Debug, Clone, Copy)]
struct Grace {
    /// Watched seconds in a row without a source.
    lost_s: f32,
    /// Watched seconds in a row with one, after the hand-back.
    back_s: f32,
    /// Whether the controls are handed back for want of a source.
    yielded: bool,
    /// How long each of the two has to last ([`SOURCE_LOST_GRACE_S`], shorter
    /// in the service's tests, whose loop runs in real time).
    after_s: f32,
}

impl Default for Grace {
    fn default() -> Self {
        Self {
            lost_s: 0.0,
            back_s: 0.0,
            yielded: false,
            after_s: SOURCE_LOST_GRACE_S,
        }
    }
}

impl Grace {
    /// Takes in one pass of the rule's state, `watched` seconds of it.
    ///
    /// The rule in force counts as a source that delivers: it holds only on
    /// a reading, every output it stands behind is at full or with its own
    /// automatic already, and while it holds without one - its sources gone
    /// after it took hold - it lets nothing go, which is the safer of the two
    /// (`check_emergency`).
    fn pass(&mut self, state: EmergencyState, watched: f32) {
        match state {
            EmergencyState::Unarmed => {
                // No rule, no hand-back for it: a loop without a rule takes
                // nothing over in the first place (ADR-0020).
                *self = Self {
                    after_s: self.after_s,
                    ..Self::default()
                };
            }
            EmergencyState::SourceLost => {
                self.back_s = 0.0;
                self.lost_s += watched;
                if !self.yielded && self.lost_s >= self.after_s {
                    self.yielded = true;
                }
            }
            EmergencyState::Armed | EmergencyState::Active => {
                self.lost_s = 0.0;
                if self.yielded {
                    self.back_s += watched;
                    if self.back_s >= self.after_s {
                        self.yielded = false;
                        self.back_s = 0.0;
                    }
                }
            }
        }
    }

    /// Whether one more pass without a source, `watched` seconds of it,
    /// brings the silence to the grace time: the pass in which
    /// [`Grace::pass`] hands the controls back, or one after it. Asked
    /// before that pass is taken in, by the hold of the rule, which starts
    /// again there (ADR-0258, its open point; `check_emergency`).
    fn silence_reaches(&self, watched: f32) -> bool {
        self.lost_s + watched >= self.after_s
    }
}

impl Regulator {
    /// A loop with nothing assigned.
    pub fn new() -> Self {
        Self::default()
    }

    /// The sensors not believed for the passes that follow, until the next
    /// call: the ones a [`crate::plausibility::CurveScreen`] took the validity
    /// from (ADR-0206).
    pub fn doubting(&mut self, sensors: impl IntoIterator<Item = SensorId>) {
        self.doubted.clear();
        self.doubted.extend(sensors);
    }

    /// Puts a control under this loop.
    pub fn assign(&mut self, assignment: Assignment) {
        self.entries.push((assignment, State::default()));
        // Who follows whom may have changed with it.
        self.order = None;
    }

    /// Arms the emergency rule.
    pub fn set_emergency(&mut self, emergency: Emergency) {
        self.emergency = Some(emergency);
    }

    /// The rules of the devices with a limit of their own, for the passes
    /// that follow until the next call (ADR-0253).
    ///
    /// A rule whose source was set before keeps where it stood - its hold,
    /// whether it holds - and takes the thresholds given here from the next
    /// pass: a drive whose own warning temperature arrives a minute after
    /// its first reading (`FULL_EVERY` in `crates/hwcockpitd/src/storage.rs`)
    /// does not start its hold again for it. A rule whose source is not
    /// given any more is gone, and with it whatever it held. The processor's
    /// rule is not touched ([`Regulator::set_emergency`]).
    pub fn set_device_rules(&mut self, rules: Vec<DeviceRule>) {
        let before = std::mem::take(&mut self.devices);
        self.devices = rules
            .into_iter()
            .map(|rule| {
                let kept = before
                    .iter()
                    .find(|(old, _)| old.source == rule.source)
                    .map(|(_, hold)| *hold)
                    .unwrap_or_default();
                (rule, kept)
            })
            .collect();
    }

    /// The device rules as last set ([`Regulator::set_device_rules`]).
    pub fn device_rules(&self) -> impl Iterator<Item = &DeviceRule> {
        self.devices.iter().map(|(rule, _)| rule)
    }

    /// The sources of the device rules that held in the last pass
    /// (ADR-0253).
    pub fn devices_holding(&self) -> Vec<SensorId> {
        self.devices
            .iter()
            .filter(|(_, hold)| hold.holding)
            .map(|(rule, _)| rule.source.clone())
            .collect()
    }

    /// Whether a pump or the processor's fan stands although it is driven,
    /// for the passes that follow until the next call (ADR-0255).
    ///
    /// While it does, every control runs at full - the standing one
    /// included, which may start again at full - or goes back
    /// to its device's own automatic where it has one, as in an emergency
    /// (ADR-0041), with the reason [`Reason::StallFull`]. The emergency
    /// rule comes first: while it holds, the reason is its own. When it is
    /// cleared, every control takes up its curve from where the reaction
    /// left it, as after an emergency: from full through its step limit, and
    /// from its device's automatic with a start, kick and all.
    ///
    /// The regulator knows controls and not alarms. Which alarm this is and
    /// when it stands is the caller's: the service's book of alarms, whose
    /// `pump_stopped` and high `fan_stopped` are the condition, and which
    /// clears them after five seconds of turning
    /// (`crates/hwcockpitd/src/alarms.rs`).
    pub fn set_stall_full(&mut self, standing: bool) {
        self.stall_full = standing;
    }

    /// Whether every control runs at full for a pump or the processor's fan
    /// that stands although it is driven, as last set
    /// ([`Regulator::set_stall_full`]).
    #[must_use]
    pub fn stall_full(&self) -> bool {
        self.stall_full
    }

    /// Whether the emergency rule is currently in force.
    pub fn emergency_active(&self) -> bool {
        self.emergency_active
    }

    /// What the emergency rule is doing (ADR-0059).
    #[must_use]
    pub fn emergency_state(&self) -> EmergencyState {
        self.emergency_state
    }

    /// Whether every control is with its firmware because the rule has had no
    /// source for the grace time (ADR-0223): from the pass the silence
    /// reaches [`SOURCE_LOST_GRACE_S`] until a source has delivered for as
    /// long again. Every decision meanwhile is [`Reason::SourceLost`] with
    /// the duty `None`, unless the rule itself holds.
    #[must_use]
    pub fn yielded(&self) -> bool {
        self.grace.yielded
    }

    /// How long the rule may be without a source before the controls go back
    /// to their firmware, and how long one has to deliver before they are
    /// taken over again, in watched seconds: [`SOURCE_LOST_GRACE_S`] unless
    /// this is called.
    ///
    /// For the service's tests, whose loop runs in real time and cannot wait
    /// a minute for both halves; the service itself leaves it as it is.
    pub fn set_source_grace(&mut self, seconds: f32) {
        if seconds.is_finite() && seconds >= 0.0 {
            self.grace.after_s = seconds;
        }
    }

    /// Takes over where another loop's emergency rule stands.
    ///
    /// For a loop built afresh - a new configuration, a machine that woke -
    /// while the old one was in an emergency, or on its way to one. Starting
    /// from calm would let the fans go for a cycle at the worst moment, and
    /// start the count towards entering from nought.
    ///
    /// The hand-back for want of a source carries too (ADR-0223): a saved
    /// curve must not take every fan back from its board while the rule
    /// still has nothing to read, nor start the thirty seconds again. The
    /// grace time is this loop's own.
    ///
    /// And the device rules come with it, each as it stands (ADR-0253): they
    /// are not the configuration's, so the old loop's are this one's until
    /// the caller sets them again ([`Regulator::set_device_rules`]).
    pub fn carry_emergency_from(&mut self, previous: &Self) {
        self.emergency_active = previous.emergency_active;
        self.emergency_state = previous.emergency_state;
        self.emergency_over_s = previous.emergency_over_s;
        self.grace = Grace {
            after_s: self.grace.after_s,
            ..previous.grace
        };
        self.devices.clone_from(&previous.devices);
    }

    /// Carries on where `previous` left each control both loops drive.
    ///
    /// For a loop built afresh for a saved configuration. The fans have not
    /// gone anywhere: one running at 60 % still runs at 60 %, one that stopped
    /// a moment ago is still within its hold time, and one in its error
    /// behaviour has still not had its readings back for long enough.
    /// Starting each from nothing made the first pass a start kick past every
    /// step limit (F-005), let a running fan stop without its hold time, and
    /// cut a recovery short - on every save, including the ones the service
    /// makes itself when it writes down where a drive sits.
    ///
    /// Three things are remembered, and each carries as far as it is true:
    ///
    /// - **What the fan is doing** - turning or not, for how long, at which
    ///   duty - carries always. It is about the hardware, not the rule.
    /// - **What its inputs have done** - whether they ever answered, how long
    ///   they have been silent, whether the control is in its error
    ///   behaviour: that carries while the curve reads the same inputs. A
    ///   curve pointed at a sensor this machine does not have has never
    ///   answered, and is not owed the grace period of one that dropped a
    ///   sample: it goes to its error behaviour at once, as on the first
    ///   pass.
    /// - **What the curve has worked out** - the temperature its hysteresis
    ///   holds, the duty an auto curve has worked its way to, the state of
    ///   each input of a mix - carries only for the same curve, because it is
    ///   no other curve's memory.
    ///
    /// Not for a machine that woke or was enumerated again: every control
    /// went back to its board before that, and what the board did meanwhile
    /// is not known.
    pub fn carry_states_from(&mut self, previous: &Self) {
        for (assignment, state) in &mut self.entries {
            let Some((before, kept)) = previous
                .entries
                .iter()
                .find(|(before, _)| before.control == assignment.control)
            else {
                continue;
            };
            state.spin = kept.spin;
            state.duty = kept.duty;
            if before.curve.sources() == assignment.curve.sources()
                && before.curve.follows() == assignment.curve.follows()
            {
                state.started = kept.started;
                state.blind_s = kept.blind_s;
                state.fault = kept.fault;
                state.good_s = kept.good_s;
            }
            if before.curve == assignment.curve {
                state.curve = kept.curve.clone();
            }
        }
    }

    /// Every sensor any assigned control depends on.
    pub fn sources(&self) -> Vec<&SensorId> {
        self.entries
            .iter()
            .flat_map(|(assignment, _)| assignment.curve.sources())
            .collect()
    }

    /// The temperature the curve of `control` last acted on, and the sensor
    /// it was read from (ADR-0120): [`Curve::held_temperature`] over the
    /// state this loop keeps for that control. `None` for a control this
    /// loop does not drive.
    ///
    /// It is the curve's memory and nothing more. Whether the control was
    /// given what its curve said this pass is the decision's to say
    /// ([`Decision::reason`]): under the emergency rule, and while a pump or
    /// the processor's fan stands ([`Reason::StallFull`]), the curve is not
    /// asked at all and what it holds is as old as the last pass before, and
    /// in its error behaviour a control does not follow what its curve
    /// works out.
    #[must_use]
    pub fn held_temperature(&self, control: &ControlId) -> Option<(&SensorId, f32)> {
        self.entries
            .iter()
            .find(|(assignment, _)| assignment.control == *control)
            .and_then(|(assignment, state)| assignment.curve.held_temperature(&state.curve))
    }

    /// Runs one pass, standing for `step` of elapsed time.
    ///
    /// The step is how long it has been since the last one, measured by the
    /// caller and bounded by it (see [`Step`]). It is what every hold, every
    /// grace period and every rate limit is counted in - a pass is not a unit
    /// of anything (ADR-0060).
    ///
    /// # Examples
    ///
    /// ```
    /// use hwcockpit_engine::Readings;
    /// use hwcockpit_engine::curve::Curve;
    /// use hwcockpit_engine::model::{ControlId, Step};
    /// use hwcockpit_engine::regulation::{
    ///     Assignment, ControlParameters, Origin, Output, Regulator,
    /// };
    ///
    /// let fan = ControlId::new("lpc/nct6798d/control/1").expect("an identifier");
    /// let mut regulator = Regulator::new();
    /// regulator.assign(Assignment {
    ///     control: fan.clone(),
    ///     curve: Curve::Flat { percent: 40.0 },
    ///     parameters: ControlParameters::default(),
    ///     output: Output::default(),
    ///     origin: Origin::Manual,
    /// });
    ///
    /// let outcome = regulator.tick(&Readings::new(), Step::of_seconds(1.0));
    /// assert_eq!(outcome.decisions[0].control, fan);
    /// assert_eq!(outcome.decisions[0].duty.map(|duty| duty.percent()), Some(40.0));
    /// ```
    pub fn tick(&mut self, readings: &Readings, elapsed: Step) -> Outcome {
        self.emergency_active = self.check_emergency(readings, elapsed);
        if self.emergency_active {
            self.emergency_state = EmergencyState::Active;
        }
        // The devices' rules beside it, each by itself (ADR-0253). After the
        // processor's, whose grace they read for a long silence, and before
        // that grace takes this pass in - as the processor's hold does.
        let (devices, standing) = self.check_devices(readings, elapsed);
        self.grace.pass(self.emergency_state, elapsed.watched());
        let yielded = self.grace.yielded;
        // The emergency rules, and after them a pump or the processor's fan
        // that stands although it is driven, which every control answers as
        // it answers the rule (ADR-0255) - over the hand-back for want of a
        // source as well, as the rule is: full speed is the safe side of
        // both. A device's rule does to the controls what the processor's
        // does, and under the same reason (ADR-0253): it is an emergency
        // rule, and what is called an emergency is a rule moving something
        // (ADR-0139).
        let full = if self.emergency_active || !devices.is_empty() {
            Some(Reason::Emergency)
        } else if self.stall_full {
            Some(Reason::StallFull)
        } else {
            None
        };
        self.driving.clear();

        // Decided in dependency order, reported in the order the controls
        // were added: a client reads the values of a frame by position, and
        // that position must not depend on who follows whom.
        let mut decisions: Vec<Option<Decision>> = vec![None; self.entries.len()];
        let order = match self.order.take() {
            Some(order) => order,
            None => self.order(),
        };
        for &index in &order {
            // The order names every entry once, and only those there are.
            let Some((assignment, state)) = self.entries.get_mut(index) else {
                continue;
            };
            let decision = {
                if let Some(reason) = full.filter(|_| assignment.parameters.back_in_emergency) {
                    // Back to the device's own automatic control, which knows
                    // its own temperature (ADR-0041). Its duty is the
                    // device's from here, so the state keeps the last one, as
                    // a control handed back to the board does when it is blind.
                    // For a standing pump or processor fan as for the rule:
                    // ADR-0255 drives every output "as it does in an
                    // emergency" and names no other answer for a card.
                    //
                    // And as there, what the device does with the fan
                    // meanwhile is not known - it may stop it. So the way
                    // back is a start, kick and all (`on_error`). Taken for
                    // running, the fan was
                    // stepped from its old duty to whatever the curve asked,
                    // and one between its stop and its start stayed standing,
                    // under where the stall alarm looks (`stall` in
                    // `crates/hwcockpitd/src/alarms.rs`).
                    state.spin = Spin::Stopped { for_s: f32::MAX };
                    Decision {
                        control: assignment.control.clone(),
                        duty: None,
                        reason,
                    }
                } else if let Some(reason) = full {
                    // Straight to full, past every limit. A step limit exists
                    // to keep a fan quiet; nothing about that is worth a
                    // degree at this point. Running from here: once it ends,
                    // the curve takes the fan down from full through its step
                    // limit, with no kick it does not need.
                    state.duty = Percent::FULL;
                    state.spin = Spin::Running { for_s: 0.0 };
                    Decision {
                        control: assignment.control.clone(),
                        duty: Some(Duty::FULL),
                        reason,
                    }
                } else if yielded {
                    // With its firmware, for want of a source of the rule
                    // (ADR-0223), as a control in its error behaviour is
                    // with its board: the state keeps the last duty, and the
                    // curve takes the fan back once the source has been back
                    // for the grace time - with a start, kick and all, since
                    // the firmware may have stopped it meanwhile (`on_error`).
                    // A fan that may stand still and
                    // whose curve then asks for nought stays standing.
                    state.spin = Spin::Stopped { for_s: f32::MAX };
                    Decision {
                        control: assignment.control.clone(),
                        duty: None,
                        reason: Reason::SourceLost,
                    }
                } else {
                    let (duty, reason) = drive(assignment, state, readings, &self.driving, elapsed);
                    // Blind, because a source of its curve was not believed
                    // - and said as such (ADR-0206).
                    let reason = if reason == Reason::Blind
                        && !self.doubted.is_empty()
                        && assignment
                            .curve
                            .sources()
                            .iter()
                            .any(|source| self.doubted.contains(*source))
                    {
                        Reason::Implausible
                    } else {
                        reason
                    };
                    Decision {
                        control: assignment.control.clone(),
                        duty: duty.map(Percent::to_duty),
                        reason,
                    }
                }
            };
            // Whatever it was given, and whyever - a sync curve follows the
            // fan, not the reasoning behind it. A fan with the board has no
            // duty HardwareCockpit knows, and one that follows it has nothing to
            // follow: it goes blind itself.
            if let Some(duty) = decision.duty {
                self.driving.set(decision.control.clone(), duty);
            }
            if let Some(slot) = decisions.get_mut(index) {
                *slot = Some(decision);
            }
        }

        self.order = Some(order);

        Outcome {
            decisions: decisions.into_iter().flatten().collect(),
            emergency: self.emergency_active || !devices.is_empty(),
            emergency_state: self.emergency_state,
            devices,
            standing,
        }
    }

    /// The order the entries are decided in.
    ///
    /// A control that another one follows is decided first (F-015), so that
    /// the follower sees this cycle rather than the last one. Worked out once
    /// and kept until the next assignment, which is the only thing that
    /// changes it: an order built for assignments that have since changed is
    /// what working it out every tick used to guard against, at the price of
    /// a map and a vector every pass.
    ///
    /// **Entries in a loop come last**, in the order they were added. Two
    /// controls following each other cannot both be second, so the first of
    /// them finds no duty to follow and goes where a control with no input
    /// goes - full, once its grace has run out - and the others then follow
    /// that. Nothing is invented on the way: every duty in the chain is one
    /// that was really given this cycle. The configuration is refused before
    /// it is stored and again when a plan is built, so this is the third net
    /// and it only has to end somewhere safe.
    fn order(&self) -> Vec<usize> {
        let position: HashMap<&ControlId, usize> = self
            .entries
            .iter()
            .enumerate()
            .map(|(index, (assignment, _))| (&assignment.control, index))
            .collect();

        let needs: Vec<Vec<usize>> = self
            .entries
            .iter()
            .map(|(assignment, _)| {
                let mut wanted: Vec<usize> = assignment
                    .curve
                    .follows()
                    .into_iter()
                    .filter_map(|control| position.get(control).copied())
                    .collect();
                wanted.sort_unstable();
                wanted.dedup();
                wanted
            })
            .collect();

        let mut order = Vec::with_capacity(self.entries.len());
        let mut settled = vec![false; self.entries.len()];
        // One pass settles at least one entry or nothing is left that can be,
        // so there can never be more passes than entries.
        for _ in 0..self.entries.len() {
            let mut moved = false;
            for (index, wanted) in needs.iter().enumerate() {
                let ready = settled.get(index) == Some(&false)
                    && wanted
                        .iter()
                        .all(|other| settled.get(*other) == Some(&true));
                if !ready {
                    continue;
                }
                if let Some(slot) = settled.get_mut(index) {
                    *slot = true;
                }
                order.push(index);
                moved = true;
            }
            if !moved {
                break;
            }
        }
        order.extend(
            settled
                .iter()
                .enumerate()
                .filter(|(_, settled)| !**settled)
                .map(|(index, _)| index),
        );
        order
    }

    /// Decides whether the emergency rule holds this cycle.
    ///
    /// Entering takes one source over the threshold; leaving takes every one
    /// of them below the lower threshold. A source with no reading cannot
    /// release the rule, because a sensor that goes quiet while a machine is
    /// hot is the last thing that should end a safeguard.
    ///
    /// **The run is cleared when the rule lets go**, and that is the whole of
    /// what makes the run mean anything the second time. Without it the count
    /// stands at the number that made the rule take hold, so the next single
    /// reading over the threshold puts it straight back - and the rule that
    /// is meant to ignore a spike reacts to every one of them. Measured on a
    /// notebook in modern standby, 2026-09-24: twenty times in sixteen
    /// minutes, each release followed by a hold one second later.
    ///
    /// **A pass without a reading pauses the run** (ADR-0258): it neither
    /// adds to it nor clears it, until the silence reaches the grace of a
    /// lost source ([`SOURCE_LOST_GRACE_S`]) and clears it after all. A
    /// reading below the threshold clears it as before.
    fn check_emergency(&mut self, readings: &Readings, elapsed: Step) -> bool {
        let Some(rule) = &self.emergency else {
            self.emergency_over_s = 0.0;
            self.emergency_state = EmergencyState::Unarmed;
            return false;
        };

        let temperatures: Vec<Option<f64>> = rule
            .sources
            .iter()
            .map(|source| readings.get(source).and_then(SensorValue::as_valid))
            .collect();
        // Whether any source gave a valid reading this pass. A pass without a
        // reading is one in which none did; one in which some did is decided
        // by those, below, and the others say nothing.
        let read = temperatures.iter().any(Option::is_some);

        // Decided before the rule is, because it describes what the rule had
        // to work with. `Active` is written over it below when the rule holds.
        self.emergency_state = if read {
            EmergencyState::Armed
        } else {
            EmergencyState::SourceLost
        };

        if self.emergency_active {
            let all_cool = temperatures
                .iter()
                .all(|value| value.is_some_and(|celsius| celsius < f64::from(rule.exit_celsius)));
            if all_cool {
                self.emergency_over_s = 0.0;
            }
            return !all_cool;
        }

        let over = temperatures
            .iter()
            .any(|value| value.is_some_and(|celsius| celsius >= f64::from(rule.enter_celsius)));
        // Watched time, not elapsed time: the hold is a run of readings, and
        // a pass after a stall must not count the seconds nobody read.
        //
        // What a pass does to the hold depends on what it read (ADR-0258):
        //
        // - A source at or over the entry adds the pass, whatever the others
        //   read or do not.
        // - Sources read and none of them over starts it again: the valid
        //   readings decide, as before, and a source without one says
        //   nothing.
        // - Not one source read leaves it as it stands. A missing reading is
        //   neither hot nor cool, and taken for cool, a source that dropped a
        //   reading every few seconds kept the rule out on a hot processor.
        //   Unless the silence has
        //   reached the grace of a lost source, the pass the controls go to
        //   their firmware (ADR-0223): from there it starts again too, so
        //   that a reading from before the silence does not count with one
        //   after it.
        self.emergency_over_s = if over {
            self.emergency_over_s + elapsed.watched()
        } else if read || self.grace.silence_reaches(elapsed.watched()) {
            0.0
        } else {
            self.emergency_over_s
        };
        // At or past the hold, and a hold of nought still needs this pass to
        // have seen it: `over` decided that above.
        over && self.emergency_over_s >= rule.hold_s
    }

    /// Decides for each device's rule whether it holds this pass, and
    /// answers the sources of those that do (ADR-0253) and of those that
    /// stand through a gap in their reading ([`Outcome::standing`]).
    ///
    /// Each by its own reading and its own thresholds, so that one device
    /// never decides for another: a cool drive does not start a hot card's
    /// hold again, and a drive asleep does not keep the card's rule from
    /// letting go.
    ///
    /// - **A reading at or over the entry** adds the pass to the hold; at or
    ///   past it, the rule takes hold - the pass that sees the heat counts,
    ///   as for the processor's rule.
    /// - **A reading under the entry** starts the hold again; while the rule
    ///   holds, it lets go under the exit and holds on above it, and the
    ///   hold starts again when it lets go.
    /// - **No reading** neither holds the rule nor counts towards it nor
    ///   starts it again: a hard disk asleep, a card in its lowest
    ///   state. Unlike the processor's rule, whose silent source keeps it
    ///   holding, the rule does not hold through the gap; the hold it had
    ///   earned stays, so that one dropped reading of a card still over its
    ///   entry costs one pass and not ten seconds - until the silence is as
    ///   long as the grace of a lost source, which starts it again, as
    ///   ADR-0258's open point does for the processor.
    /// - **The reading back after a gap shorter than that grace** finds the
    ///   rule where it stood before the gap (decided on 2026-11-21): one
    ///   that held takes hold again at once at or above its exit - a reading
    ///   that flickers between its exit and its entry no longer hands the
    ///   outputs back to their curves at every gap and asks ten seconds over
    ///   the entry again -, and lets go under its exit, starting the hold
    ///   again. After the full grace it starts from nought.
    /// - **Through such a gap** a rule that held stands
    ///   ([`Outcome::standing`]; decided on 2026-11-21): not in force, and
    ///   named beside those that are, from the first pass without a reading
    ///   to the reading back or the pass the silence reaches the grace.
    fn check_devices(
        &mut self,
        readings: &Readings,
        elapsed: Step,
    ) -> (Vec<SensorId>, Vec<SensorId>) {
        let watched = elapsed.watched();
        let after_s = self.grace.after_s;
        let mut holding = Vec::new();
        let mut standing = Vec::new();
        for (rule, hold) in &mut self.devices {
            let reading = readings.get(&rule.source).and_then(SensorValue::as_valid);
            let Some(celsius) = reading else {
                // Where it stood when the reading went: kept through the
                // gap, while the rule itself lets go for it.
                hold.held_before_gap |= hold.holding;
                hold.holding = false;
                hold.silent_s += watched;
                if hold.silent_s >= after_s {
                    hold.over_s = 0.0;
                    hold.held_before_gap = false;
                }
                if hold.held_before_gap {
                    standing.push(rule.source.clone());
                }
                continue;
            };
            hold.silent_s = 0.0;
            let held = std::mem::take(&mut hold.held_before_gap) || hold.holding;
            if held {
                hold.holding = celsius >= f64::from(rule.exit_celsius);
                if !hold.holding {
                    hold.over_s = 0.0;
                }
            } else if celsius >= f64::from(rule.enter_celsius) {
                hold.over_s += watched;
                hold.holding = hold.over_s >= rule.hold_s;
            } else {
                hold.over_s = 0.0;
            }
            if hold.holding {
                holding.push(rule.source.clone());
            }
        }
        (holding, standing)
    }
}

/// Works out one control's duty for this cycle; `None` is "hand it back".
fn drive(
    assignment: &Assignment,
    state: &mut State,
    readings: &Readings,
    driving: &Driving,
    elapsed: Step,
) -> (Option<Percent>, Reason) {
    let parameters = &assignment.parameters;
    // What following the rule is called: a curve, or a duty set by hand.
    let following = match assignment.origin {
        Origin::Curve => Reason::Curve,
        Origin::Manual => Reason::Manual,
    };

    // Three ways to have no answer, and they end in the same place: the curve
    // could not say, it said a speed this fan has never been measured at, or
    // it said something that is not a number. The last cannot come from a
    // reading made with `SensorValue::valid`, but the fields of a reading are
    // public - and below, `f32::max` would quietly turn a `NaN` into the
    // minimum and, under a stop threshold, a fan that stands.
    //
    // Checked before the conversion as well as after it: a speed of `NaN`
    // went through `as u32` as nought revolutions and came out as the
    // slowest measured duty, a number.
    let target = assignment
        .curve
        .value(readings, driving, elapsed, &mut state.curve)
        .filter(|value| value.is_finite())
        .and_then(|value| assignment.output.read(value))
        .filter(|target| target.is_finite());

    let Some(target) = target else {
        state.good_s = 0.0;
        if !state.started {
            // Nothing to ride out yet: the grace period holds what the fan
            // was already doing, and this one has not been doing anything -
            // holding would write a nought it was never given. It goes
            // straight to its error behaviour, and follows its curve from
            // the first reading on, since nothing has flickered yet.
            return on_error(parameters, state);
        }
        if !state.fault {
            state.blind_s += elapsed.seconds();
            if state.blind_s <= parameters.blind_grace_s.get() {
                // Ride out a dropped sample at whatever duty was already set.
                return (Some(state.duty), following);
            }
            state.fault = true;
        }
        // Out of grace. Nobody can say how warm anything is, so the fan goes
        // where its error behaviour says (ADR-0025).
        return on_error(parameters, state);
    };
    state.blind_s = 0.0;
    state.started = true;
    if state.fault {
        // Back only after readings have kept arriving as long as it took to
        // leave: a sensor that flickers must not move the fan between the
        // board and its curve every other pass.
        state.good_s += elapsed.seconds();
        if state.good_s < parameters.recover_s.get() {
            return on_error(parameters, state);
        }
        state.fault = false;
        state.good_s = 0.0;
    }

    let asked = (target + parameters.offset).bounded();
    // Nought is a decision rather than a small number: a curve that asks for
    // nothing is asking the fan to stand still, and lifting that to the
    // minimum is the one reading of it nobody meant (F-031, F-032).
    let standing = asked <= Percent::ZERO && parameters.may_stop;
    let wanted = asked.max(parameters.minimum).bounded();

    let duty = if standing {
        // While it is not yet allowed to stop, it is a fan that may not stand
        // still, and is held where such a fan is floored (ADR-0198): its stop
        // threshold or its minimum, whichever is higher, and thirty where it
        // has neither - the slowest it turns, never the nought it is heading
        // for. Held at its minimum instead, a fan with a minimum of nought -
        // every mainboard header's - was written nought while still counted
        // as running, and started again without its kick (the thirty
        // without a threshold decided on 2026-11-13).
        let held = Percent::new(hwcockpit_config::running_floor(
            parameters.minimum.get(),
            parameters.stop.map(Percent::get),
        ));
        settle_stopped(state, parameters, held, elapsed)
    } else {
        match parameters.stop {
            // Below the stop threshold the fan does not run at a low duty -
            // it stalls there. Either it turns or it does not. But only where
            // it may: `may_stop` is the one answer to whether this fan is
            // ever written nought, and a threshold somebody typed must not
            // reach past it. A fan that may not stand still runs at the
            // slowest it can instead, which is the safe way to be wrong.
            Some(stop) if wanted < stop && parameters.may_stop => {
                settle_stopped(state, parameters, stop, elapsed)
            }
            _ => settle_running(state, parameters, asked, wanted, elapsed),
        }
    };

    state.duty = duty;
    (Some(duty), following)
}

/// A control without a reading, doing what its error behaviour says.
///
/// From there the curve takes it back through its step limits, starting at
/// the fixed duty - or, after the board, with a start, kick and all: what
/// the board did meanwhile is not known. The two other hand-backs, to a
/// device's own automatic in an emergency or for a standing pump or
/// processor fan (ADR-0255), and to the firmware for want of a source of the
/// rule, end the same way (`Regulator::tick`).
fn on_error(parameters: &ControlParameters, state: &mut State) -> (Option<Percent>, Reason) {
    match parameters.on_error {
        OnError::Fixed(percent) => {
            let percent = percent.bounded();
            state.duty = percent;
            state.spin = Spin::Running { for_s: 0.0 };
            (Some(percent), Reason::Blind)
        }
        OnError::Hardware => {
            // What the board did with the fan meanwhile is not known - it
            // may have stopped it. So the way back is a start, kick and all,
            // and not a fan taken for running at a duty under where it starts.
            state.spin = Spin::Stopped { for_s: f32::MAX };
            (None, Reason::Blind)
        }
    }
}

/// Handles a control whose target has fallen below its stop threshold.
fn settle_stopped(
    state: &mut State,
    parameters: &ControlParameters,
    stop: Percent,
    elapsed: Step,
) -> Percent {
    match state.spin {
        Spin::Stopped { for_s } => {
            state.spin = Spin::Stopped {
                for_s: for_s + elapsed.seconds(),
            };
            Percent::ZERO
        }
        Spin::Running { for_s } if for_s >= parameters.hold_s.get() => {
            state.spin = Spin::Stopped { for_s: 0.0 };
            Percent::ZERO
        }
        // Running, but not long enough to be allowed to stop. Hold it at the
        // threshold rather than below it: a fan told to do less than its stop
        // duty is a fan that stalls.
        Spin::Running { for_s } => {
            state.spin = Spin::Running {
                for_s: for_s + elapsed.seconds(),
            };
            stop
        }
    }
}

/// What a curve has to ask for, at or above, for a fan stopped within its
/// hold time to start at once, with its kick:
/// [`hwcockpit_config::CLEAR_REQUEST`] (ADR-0257).
const CLEAR_REQUEST: Percent = Percent::new(hwcockpit_config::CLEAR_REQUEST);

/// Handles a control whose target is high enough to run.
///
/// `asked` is what its curve asks for, with the offset and held to the
/// percentages; `wanted` is what it is to run at, that lifted to its minimum
/// (`drive`). The fan is driven at `wanted`; `asked` decides only whether a
/// stopped fan may start before its hold has run out (ADR-0257).
fn settle_running(
    state: &mut State,
    parameters: &ControlParameters,
    asked: Percent,
    wanted: Percent,
    elapsed: Step,
) -> Percent {
    match state.spin {
        Spin::Running { for_s } => {
            state.spin = Spin::Running {
                for_s: for_s + elapsed.seconds(),
            };
            limit_step(state.duty, wanted, parameters, elapsed)
        }
        // Stopped long enough - or stopped at all, for a fan that may not
        // stand still. The hold keeps a fan that may stop from starting again
        // too soon; it is no reason to keep one standing that must turn.
        // Such a fan is found stopped where a save carried the state of one
        // that stopped on its curve over to parameters that no longer let it
        // (`carry_states_from`): "may stand still" switched off, the role CPU
        // or pump given - and the hold wrote it nought for up to its length
        // (ADR-0198).
        //
        // Nor is it a reason to keep one standing whose curve asks for
        // `CLEAR_REQUEST` or more (ADR-0257). The hold was made for a fan
        // whose curve sits on its stop threshold (ADR-0205); one whose curve
        // asks for that much is no such fan, and stood for up to its hold -
        // five minutes where somebody set the most - while a load came on.
        // The curve's request decides, not the duty after the minimum: a
        // minimum lifts a fan, it asks for nothing, and a fan held at sixty
        // whose curve asks for ten is as near its threshold as any. Its hold
        // before a stop is untouched (`settle_stopped`), so it still starts
        // this way at most once per hold.
        Spin::Stopped { for_s }
            if for_s >= parameters.hold_s.get()
                || !parameters.may_stop
                || asked >= CLEAR_REQUEST =>
        {
            state.spin = Spin::Running { for_s: 0.0 };
            // The kick, and deliberately past the step limit: a start that is
            // rate limited from zero never starts anything.
            parameters.start.map_or(wanted, |start| wanted.max(start))
        }
        // Stopped, not long enough to be allowed to start again, and its
        // curve asking for less than that.
        Spin::Stopped { for_s } => {
            state.spin = Spin::Stopped {
                for_s: for_s + elapsed.seconds(),
            };
            Percent::ZERO
        }
    }
}

/// Bounds how far a duty may move in the time one pass stands for (F-005,
/// and F-010's response time in discrete form).
///
/// The limits are percent **per second**, so what a pass is allowed is the
/// limit over the time it stands for ([`PercentPerSecond::over`]). Per pass
/// they were a different speed on every machine: the same `step_up: 8` meant
/// eight points a second at a cycle of 1000 ms and sixteen at 500.
fn limit_step(
    from: Percent,
    to: Percent,
    parameters: &ControlParameters,
    elapsed: Step,
) -> Percent {
    if to > from {
        parameters
            .step_up
            .map_or(to, |rate| to.min(from + rate.over(elapsed)))
    } else {
        parameters
            .step_down
            .map_or(to, |rate| to.max(from - rate.over(elapsed)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curve::{Curve, SyncOffset};

    /// The claim in one test: the same configuration behaves the
    /// same however often the loop runs.
    ///
    /// Before this, every hold and every rate counted passes. A machine with a
    /// cycle of half a second reached its limits twice as fast from the same
    /// file - the ramp was twice as steep, the grace period half as long, the
    /// emergency fired in half the time. Nobody chose any of that.
    #[test]
    fn a_shorter_cycle_does_not_change_what_a_configuration_does() {
        // A fan already running at 20 %, asked for a hundred, allowed ten
        // points a second. The first pass of a takeover is the start kick and
        // goes straight past every limit on purpose - so the ramp is measured
        // from the pass after it.
        let ramp = |seconds_per_pass: f32, passes: u32| {
            let mut regulator = regulator(ControlParameters {
                step_up: Some(PercentPerSecond::new(10.0)),
                ..ControlParameters::default()
            });
            let step = Step::of_seconds(seconds_per_pass);
            // 48 degrees on a curve from 40 to 80 is twenty percent.
            let settled = duty_of(&regulator.tick(&readings_at(48.0), step));
            assert!((settled - 20.0).abs() < 0.001, "{settled}");

            let mut last = settled;
            for _ in 0..passes {
                last = duty_of(&regulator.tick(&readings_at(80.0), step));
            }
            last
        };

        // Two seconds of running, reached three ways.
        let slow = ramp(1.0, 2);
        let quick = ramp(0.5, 4);
        let quicker = ramp(0.25, 8);

        assert!(
            (slow - quick).abs() < 0.001 && (quick - quicker).abs() < 0.001,
            "two seconds is two seconds: {slow} / {quick} / {quicker}"
        );
        // And it is the ramp somebody asked for: twenty percent plus ten
        // points a second for two seconds.
        assert!((slow - 40.0).abs() < 0.001, "{slow}");
    }

    /// A grace period is a length of time too, and the same one everywhere.
    #[test]
    fn a_control_goes_blind_after_the_same_time_whatever_the_cycle() {
        let blind_after = |seconds_per_pass: f32| {
            let mut regulator = regulator(ControlParameters {
                blind_grace_s: Seconds::new(3.0),
                on_error: OnError::Fixed(Percent::new(70.0)),
                ..ControlParameters::default()
            });
            let step = Step::of_seconds(seconds_per_pass);
            // One good reading, so there is something to ride out.
            regulator.tick(&readings_at(50.0), step);

            let mut elapsed = 0.0;
            for _ in 0..1000 {
                let outcome = regulator.tick(&Readings::new(), step);
                elapsed += seconds_per_pass;
                if outcome.decisions[0].reason == Reason::Blind {
                    return elapsed;
                }
            }
            f32::MAX
        };

        let slow = blind_after(1.0);
        let quick = blind_after(0.25);
        assert!(
            (slow - quick).abs() <= 1.0,
            "three seconds of silence is three seconds: {slow} / {quick}"
        );
        assert!(slow > 3.0 && slow < 5.0, "{slow}");
    }

    fn sensor() -> SensorId {
        SensorId::new("mock/board/temp/1").expect("id")
    }

    fn control() -> ControlId {
        ControlId::new("mock/board/control/1").expect("id")
    }

    fn readings_at(celsius: f64) -> Readings {
        let mut readings = Readings::new();
        readings.set(sensor(), SensorValue::valid(celsius));
        readings
    }

    fn linear() -> Curve {
        Curve::Linear {
            source: sensor(),
            min_celsius: 40.0,
            max_celsius: 80.0,
            min_percent: 0.0,
            max_percent: 100.0,
            hysteresis: 0.0,
            free_at_ends: false,
        }
    }

    fn regulator(parameters: ControlParameters) -> Regulator {
        let mut regulator = Regulator::new();
        regulator.assign(Assignment {
            control: control(),
            origin: Origin::Curve,
            curve: linear(),
            parameters,
            output: Output::default(),
        });
        regulator
    }

    /// A duty set by hand says so: the window must not call it a curve
    /// (F-001). Planned as a flat curve, reported as what it is.
    #[test]
    fn a_duty_set_by_hand_is_reported_as_manual() {
        let mut regulator = Regulator::new();
        regulator.assign(Assignment {
            control: control(),
            curve: Curve::Flat { percent: 70.0 },
            parameters: ControlParameters::default(),
            output: Output::default(),
            origin: Origin::Manual,
        });

        let outcome = regulator.tick(&readings_at(40.0), Step::of_seconds(1.0));

        assert_eq!(outcome.decisions[0].reason, Reason::Manual);
        assert_eq!(outcome.decisions[0].reason.code(), "manual");
        assert!((duty_of(&outcome) - 70.0).abs() < 0.01);
    }

    fn duty_of(outcome: &Outcome) -> f32 {
        outcome.decisions[0].duty.expect("a duty").percent()
    }

    /// The loop hands out what a control's curve holds (ADR-0120), per
    /// control and without changing it: the reading the duty was read off,
    /// which stays while the readings stay inside the band.
    #[test]
    fn the_loop_says_which_temperature_a_curve_holds() {
        let mut regulator = Regulator::new();
        assert_eq!(regulator.held_temperature(&control()), None, "not driven");
        regulator.assign(Assignment {
            control: control(),
            origin: Origin::Curve,
            curve: Curve::Linear {
                source: sensor(),
                min_celsius: 40.0,
                max_celsius: 80.0,
                min_percent: 0.0,
                max_percent: 100.0,
                hysteresis: 3.0,
                free_at_ends: false,
            },
            parameters: ControlParameters::default(),
            output: Output::default(),
        });
        let step = Step::of_seconds(1.0);
        assert_eq!(
            regulator.held_temperature(&control()),
            None,
            "nothing before the first reading"
        );

        let first = duty_of(&regulator.tick(&readings_at(60.0), step));
        assert_eq!(
            regulator.held_temperature(&control()),
            Some((&sensor(), 60.0))
        );

        // Inside the band: the duty and what it was read off both stay.
        let inside = duty_of(&regulator.tick(&readings_at(62.0), step));
        assert!((inside - first).abs() < 0.001, "{inside} vs {first}");
        assert_eq!(
            regulator.held_temperature(&control()),
            Some((&sensor(), 60.0))
        );

        regulator.tick(&readings_at(64.0), step);
        assert_eq!(
            regulator.held_temperature(&control()),
            Some((&sensor(), 64.0))
        );

        let other = ControlId::new("mock/board/control/2").expect("id");
        assert_eq!(regulator.held_temperature(&other), None);
    }

    /// The point of the ordering: a sync curve sees this cycle, not the
    /// last one. Assigned the wrong way round on purpose - the follower
    /// first - because that is what the order has to survive.
    #[test]
    fn a_sync_curve_follows_the_duty_of_this_very_cycle() {
        let follower = ControlId::new("mock/board/control/2").expect("id");
        let mut regulator = Regulator::new();
        regulator.assign(Assignment {
            control: follower.clone(),
            origin: Origin::Curve,
            curve: Curve::Sync {
                source: control(),
                offset: SyncOffset::Absolute(5.0),
            },
            parameters: ControlParameters::default(),
            output: Output::default(),
        });
        regulator.assign(Assignment {
            control: control(),
            origin: Origin::Curve,
            curve: linear(),
            parameters: ControlParameters::default(),
            output: Output::default(),
        });

        // At 60 degrees the linear curve is halfway: fifty percent.
        let outcome = regulator.tick(&readings_at(60.0), Step::of_seconds(1.0));
        let leader = outcome
            .decisions
            .iter()
            .find(|decision| decision.control == control())
            .expect("the leader");
        let following = outcome
            .decisions
            .iter()
            .find(|decision| decision.control == follower)
            .expect("the follower");
        assert!((leader.duty.expect("a duty").percent() - 50.0).abs() < 0.001);
        assert!(
            (following.duty.expect("a duty").percent() - 55.0).abs() < 0.001,
            "{} %",
            following.duty.expect("a duty").percent()
        );

        // And the report is in the order the controls were added, whatever
        // order they were decided in.
        assert_eq!(outcome.decisions[0].control, follower);
        assert_eq!(outcome.decisions[1].control, control());
    }

    /// Two controls following each other have no answer. Somebody has to go
    /// first, and the one that does has nothing to follow: it goes blind, to
    /// full, and the other follows that. Every number in the chain is one
    /// that was really given this cycle - none of it is invented - and the
    /// pair ends up where a fan controller that cannot say what to do should
    /// end up.
    #[test]
    fn two_controls_that_follow_each_other_end_up_at_full() {
        let one = control();
        let two = ControlId::new("mock/board/control/2").expect("id");
        let mut regulator = Regulator::new();
        for (control, source) in [(one.clone(), two.clone()), (two.clone(), one.clone())] {
            regulator.assign(Assignment {
                control,
                origin: Origin::Curve,
                curve: Curve::Sync {
                    source,
                    offset: SyncOffset::Absolute(0.0),
                },
                parameters: ControlParameters {
                    blind_grace_s: Seconds::new(1.0),
                    on_error: OnError::Fixed(Percent::FULL),
                    ..ControlParameters::default()
                },
                output: Output::default(),
            });
        }

        // The grace absorbs the first cycle; after it, nobody can say what
        // either fan should do, and a fan that nobody can speak for runs at
        // the duty its error behaviour holds - here a hundred.
        regulator.tick(&readings_at(50.0), Step::of_seconds(1.0));
        let outcome = regulator.tick(&readings_at(50.0), Step::of_seconds(1.0));
        assert_eq!(
            outcome.decisions[0].reason,
            Reason::Blind,
            "the first of the loop has nothing to follow"
        );
        assert!(
            outcome
                .decisions
                .iter()
                .all(|decision| decision.duty == Some(Duty::FULL)),
            "{:?}",
            outcome.decisions
        );
    }

    /// A curve in rpm holds a speed, and the fan's own measurements are the
    /// only thing that can turn that into a duty (F-017).
    #[test]
    fn a_curve_in_rpm_is_read_through_the_fan_that_was_measured() {
        let profile = Profile {
            start_percent: 25.0,
            stop_percent: 18.0,
            min_rpm: 400,
            max_rpm: 2000,
            points: vec![(20.0, 400), (100.0, 2000)],
        };
        let mut regulator = Regulator::new();
        regulator.assign(Assignment {
            control: control(),
            origin: Origin::Curve,
            // Twelve hundred revolutions, which is halfway up this fan.
            curve: Curve::Flat { percent: 1200.0 },
            parameters: ControlParameters::default(),
            output: Output::Rpm(profile),
        });

        let outcome = regulator.tick(&readings_at(50.0), Step::of_seconds(1.0));
        assert!(
            (duty_of(&outcome) - 60.0).abs() < 0.001,
            "{} %",
            duty_of(&outcome)
        );
    }

    /// The same number without a profile would be a fan at full speed: 1200
    /// read as a percentage is anything but 1200 rpm. A profile with nothing
    /// measured in it therefore answers nothing at all.
    #[test]
    fn a_speed_nobody_measured_leaves_the_control_blind() {
        let mut regulator = Regulator::new();
        regulator.assign(Assignment {
            control: control(),
            origin: Origin::Curve,
            curve: Curve::Flat { percent: 1200.0 },
            parameters: ControlParameters {
                blind_grace_s: Seconds::ZERO,
                on_error: OnError::Fixed(Percent::FULL),
                ..ControlParameters::default()
            },
            output: Output::Rpm(Profile {
                start_percent: 0.0,
                stop_percent: 0.0,
                min_rpm: 0,
                max_rpm: 0,
                points: Vec::new(),
            }),
        });

        let outcome = regulator.tick(&readings_at(50.0), Step::of_seconds(1.0));
        assert_eq!(outcome.decisions[0].reason, Reason::Blind);
        assert_eq!(outcome.decisions[0].duty, Some(Duty::FULL));
    }

    /// A speed that is not a number is no speed - not nought
    /// revolutions, which this fan's table answers with its slowest duty.
    #[test]
    fn a_speed_that_is_not_a_number_leaves_the_control_blind() {
        let mut regulator = Regulator::new();
        regulator.assign(Assignment {
            control: control(),
            origin: Origin::Curve,
            curve: Curve::Flat { percent: f32::NAN },
            parameters: ControlParameters {
                blind_grace_s: Seconds::ZERO,
                on_error: OnError::Fixed(Percent::FULL),
                ..ControlParameters::default()
            },
            output: Output::Rpm(Profile {
                start_percent: 25.0,
                stop_percent: 18.0,
                min_rpm: 400,
                max_rpm: 2000,
                points: vec![(20.0, 400), (100.0, 2000)],
            }),
        });

        let outcome = regulator.tick(&readings_at(50.0), Step::of_seconds(1.0));
        assert_eq!(outcome.decisions[0].reason, Reason::Blind);
        assert_eq!(outcome.decisions[0].duty, Some(Duty::FULL));
    }

    /// `Output::read` is where a curve's number becomes a percentage,
    /// and where a speed becomes a duty - through the fan's measurements,
    /// and through nothing else. In percent the number comes out as it
    /// stands, neither clamped nor checked: that is `drive`'s.
    #[test]
    fn a_curve_s_number_becomes_a_percentage_only_through_its_output() {
        let value_of = |number: f32| {
            Curve::Flat { percent: number }
                .value(
                    &Readings::new(),
                    &Driving::new(),
                    Step::of_seconds(1.0),
                    &mut CurveState::default(),
                )
                .expect("a flat curve always answers")
        };
        let profile = Profile {
            start_percent: 25.0,
            stop_percent: 18.0,
            min_rpm: 400,
            max_rpm: 2000,
            points: vec![(20.0, 400), (100.0, 2000)],
        };
        let in_rpm = Output::Rpm(profile.clone());

        assert_eq!(
            Output::Percent.read(value_of(1200.0)),
            Some(Percent::new(1200.0)),
            "read in percent, a speed's number is not clamped to a duty"
        );
        assert_eq!(
            in_rpm.read(value_of(1200.0)),
            profile.duty_for_rpm(1200).map(Percent::from)
        );
        assert_eq!(in_rpm.read(value_of(1200.0)), Some(Percent::new(60.0)));
        assert_eq!(
            Output::Percent.read(value_of(-15.0)),
            Some(Percent::new(-15.0))
        );
        // Below the slowest measured speed, nought revolutions included:
        // the slowest measured duty, as the table answers.
        assert_eq!(in_rpm.read(value_of(-300.0)), Some(Percent::new(20.0)));
        let empty = Output::Rpm(Profile {
            points: Vec::new(),
            ..profile
        });
        assert_eq!(empty.read(value_of(1200.0)), None);
    }

    /// Back from the board, a fan is started again - the board may
    /// have stopped it, and a duty under its start would leave it standing.
    #[test]
    fn a_fan_back_from_its_board_is_started_with_its_kick() {
        let mut regulator = regulator(ControlParameters {
            start: Some(Percent::new(35.0)),
            blind_grace_s: Seconds::ZERO,
            recover_s: Seconds::ZERO,
            ..ControlParameters::default()
        });
        // Running on its curve, then blind and with the board.
        let _ = regulator.tick(&readings_at(60.0), Step::of_seconds(1.0));
        let blind = regulator.tick(&Readings::new(), Step::of_seconds(1.0));
        assert_eq!(blind.decisions[0].duty, None, "the board's");

        // Back, asking 25 %: kicked to its start first.
        let back = regulator.tick(&readings_at(50.0), Step::of_seconds(1.0));
        assert!(
            (duty_of(&back) - 35.0).abs() < 0.001,
            "{} %",
            duty_of(&back)
        );
    }

    /// ADR-0206: a control left blind by a source that is not believed
    /// says why; one left blind by a source that is simply gone says blind.
    #[test]
    fn a_source_not_believed_is_given_as_the_reason() {
        let mut regulator = regulator(ControlParameters {
            blind_grace_s: Seconds::ZERO,
            ..ControlParameters::default()
        });
        let mut gone = Readings::new();
        gone.set(
            sensor(),
            SensorValue {
                value: 127.0,
                status: crate::model::SensorStatus::Unavailable,
            },
        );

        regulator.doubting([sensor()]);
        let outcome = regulator.tick(&gone, Step::of_seconds(1.0));
        assert_eq!(outcome.decisions[0].reason, Reason::Implausible);
        assert_eq!(outcome.decisions[0].reason.code(), "implausible");
        assert_eq!(outcome.decisions[0].duty, None, "its error behaviour");

        regulator.doubting([]);
        let outcome = regulator.tick(&gone, Step::of_seconds(1.0));
        assert_eq!(outcome.decisions[0].reason, Reason::Blind);
    }

    #[test]
    fn a_control_follows_its_curve() {
        let mut regulator = regulator(ControlParameters::default());
        let outcome = regulator.tick(&readings_at(60.0), Step::of_seconds(1.0));
        assert!((duty_of(&outcome) - 50.0).abs() < 0.001, "{outcome:?}");
        assert_eq!(outcome.decisions[0].reason, Reason::Curve);
    }

    #[test]
    fn the_minimum_lifts_a_curve_that_asks_for_less() {
        let mut regulator = regulator(ControlParameters {
            minimum: Percent::new(30.0),
            ..ControlParameters::default()
        });
        // Twenty percent, which is less than this fan can turn at.
        let outcome = regulator.tick(&readings_at(48.0), Step::of_seconds(1.0));
        assert!(
            (duty_of(&outcome) - 30.0).abs() < 0.001,
            "{}",
            duty_of(&outcome)
        );
    }

    /// The one value where lifting would be wrong: a curve at nought is
    /// asking for silence, not for the slowest the fan can turn (F-031).
    #[test]
    fn a_curve_that_asks_for_nothing_stops_a_fan_that_may_stand_still() {
        let mut regulator = regulator(ControlParameters {
            minimum: Percent::new(30.0),
            may_stop: true,
            ..ControlParameters::default()
        });
        let outcome = regulator.tick(&readings_at(40.0), Step::of_seconds(1.0));
        assert!((duty_of(&outcome)).abs() < 0.001, "{} %", duty_of(&outcome));
    }

    /// And the other half of it: a fan that must keep turning keeps turning,
    /// whatever the curve says. This is the default, because a fan that stops
    /// when it should not is a failure nobody hears.
    #[test]
    fn a_fan_that_may_not_stand_still_runs_at_its_minimum_instead() {
        let mut regulator = regulator(ControlParameters {
            minimum: Percent::new(30.0),
            ..ControlParameters::default()
        });
        let outcome = regulator.tick(&readings_at(40.0), Step::of_seconds(1.0));
        assert!(
            (duty_of(&outcome) - 30.0).abs() < 0.001,
            "{}",
            duty_of(&outcome)
        );
    }

    /// Standing still and starting again, in that order and with the kick.
    #[test]
    fn a_stopped_fan_starts_again_when_the_curve_asks_for_something() {
        let mut regulator = regulator(ControlParameters {
            minimum: Percent::new(30.0),
            may_stop: true,
            start: Some(Percent::new(45.0)),
            ..ControlParameters::default()
        });
        assert!(duty_of(&regulator.tick(&readings_at(40.0), Step::of_seconds(1.0))).abs() < 0.001);

        // Warmer: the curve asks for twenty, the minimum makes it thirty, and
        // the kick past it is what gets the fan turning at all.
        let outcome = regulator.tick(&readings_at(48.0), Step::of_seconds(1.0));
        assert!(
            (duty_of(&outcome) - 45.0).abs() < 0.001,
            "{}",
            duty_of(&outcome)
        );

        // And once it is turning, the kick is over.
        let outcome = regulator.tick(&readings_at(48.0), Step::of_seconds(1.0));
        assert!(
            (duty_of(&outcome) - 30.0).abs() < 0.001,
            "{}",
            duty_of(&outcome)
        );
    }

    #[test]
    fn a_step_limit_bounds_how_fast_a_fan_changes() {
        let mut regulator = regulator(ControlParameters {
            step_up: Some(PercentPerSecond::new(10.0)),
            ..ControlParameters::default()
        });
        // Cold first, so the control is running and at a low duty.
        regulator.tick(&readings_at(41.0), Step::of_seconds(1.0));
        let jump = regulator.tick(&readings_at(80.0), Step::of_seconds(1.0));
        assert!(duty_of(&jump) <= 12.5, "{} %", duty_of(&jump));
    }

    #[test]
    fn a_start_kick_is_not_rate_limited() {
        // The failure this guards against: with a step limit of five per cent
        // and a start duty of forty, a rate limited kick never reaches the
        // duty that gets the fan turning, and the fan stays still forever.
        let mut regulator = regulator(ControlParameters {
            step_up: Some(PercentPerSecond::new(5.0)),
            start: Some(Percent::new(40.0)),
            stop: Some(Percent::new(20.0)),
            // A fan that may stop is the only one that has to be started.
            may_stop: true,
            ..ControlParameters::default()
        });

        // Below the stop threshold: nothing turns.
        let cold = regulator.tick(&readings_at(40.0), Step::of_seconds(1.0));
        assert!((duty_of(&cold)).abs() < 0.001, "{} %", duty_of(&cold));

        // Now the curve asks for thirty, which is above stop but below start.
        let warm = regulator.tick(&readings_at(52.0), Step::of_seconds(1.0));
        assert!(
            duty_of(&warm) >= 40.0,
            "the kick has to reach the start duty, got {} %",
            duty_of(&warm)
        );
    }

    /// The loop a saved configuration builds, carried on from `previous`.
    fn rebuilt(previous: &Regulator, curve: Curve, parameters: ControlParameters) -> Regulator {
        let mut regulator = Regulator::new();
        regulator.assign(Assignment {
            control: control(),
            origin: Origin::Curve,
            curve,
            parameters,
            output: Output::default(),
        });
        regulator.carry_states_from(previous);
        regulator
    }

    /// A save is not a start: a running fan keeps its step limit across a
    /// new configuration rather than being kicked to wherever its curve
    /// points (F-005).
    #[test]
    fn a_saved_configuration_keeps_a_fan_within_its_step_limit() {
        let parameters = ControlParameters {
            step_up: Some(PercentPerSecond::new(10.0)),
            ..ControlParameters::default()
        };
        let mut before = regulator(parameters.clone());
        before.tick(&readings_at(41.0), Step::of_seconds(1.0));

        let mut after = rebuilt(&before, linear(), parameters);
        let jump = after.tick(&readings_at(80.0), Step::of_seconds(1.0));
        assert!(duty_of(&jump) <= 12.5, "{} %", duty_of(&jump));
    }

    /// Nor does a save let a running fan stop before its hold time is up.
    #[test]
    fn a_saved_configuration_does_not_stop_a_fan_within_its_hold_time() {
        let parameters = ControlParameters {
            stop: Some(Percent::new(30.0)),
            start: Some(Percent::new(40.0)),
            hold_s: Seconds::new(5.0),
            may_stop: true,
            ..ControlParameters::default()
        };
        let mut before = regulator(parameters.clone());
        before.tick(&readings_at(70.0), Step::of_seconds(1.0));

        let mut after = rebuilt(&before, linear(), parameters);
        let held = after.tick(&readings_at(41.0), Step::of_seconds(1.0));
        assert!(duty_of(&held) > 0.0, "{} %", duty_of(&held));
    }

    /// A fan that stopped on its curve and is then told it may not
    /// stand still - "may stand still" switched off, the role CPU given -
    /// starts at once, kick and all. The stopped state carries over the save,
    /// and the hold time wrote nought to a fan that must turn, for up to its
    /// length.
    #[test]
    fn a_fan_that_may_no_longer_stand_still_is_not_held_stopped() {
        let may = ControlParameters {
            stop: Some(Percent::new(30.0)),
            start: Some(Percent::new(40.0)),
            hold_s: Seconds::new(2.0),
            may_stop: true,
            ..ControlParameters::default()
        };
        let mut before = regulator(may.clone());
        before.tick(&readings_at(70.0), Step::of_seconds(1.0));
        // Below the curve's start, past the hold: it stops.
        for _ in 0..4 {
            before.tick(&readings_at(30.0), Step::of_seconds(1.0));
        }
        assert!(duty_of(&before.tick(&readings_at(30.0), Step::of_seconds(1.0))) <= 0.0);

        // As the planner hands such a fan over: never stopped, floored
        // where it stalls (ADR-0198).
        let must_turn = ControlParameters {
            may_stop: false,
            hold_s: Seconds::new(30.0),
            minimum: Percent::new(hwcockpit_config::running_floor(
                0.0,
                may.stop.map(Percent::get),
            )),
            ..may
        };
        let mut after = rebuilt(&before, linear(), must_turn);
        let first = after.tick(&readings_at(30.0), Step::of_seconds(1.0));
        assert!(
            duty_of(&first) >= 40.0,
            "started with its kick, got {} %",
            duty_of(&first)
        );
    }

    /// Nor does a save cut short the way back from the error behaviour
    /// (ADR-0025): one reading after it is still one reading.
    #[test]
    fn a_saved_configuration_does_not_cut_a_recovery_short() {
        let mut before = regulator(ControlParameters::default());
        before.tick(&readings_at(50.0), Step::of_seconds(1.0));
        for _ in 0..4 {
            before.tick(&Readings::new(), Step::of_seconds(1.0));
        }

        let mut after = rebuilt(&before, linear(), ControlParameters::default());
        let first = after.tick(&readings_at(50.0), Step::of_seconds(1.0));
        assert_eq!(first.decisions[0].reason, Reason::Blind);
    }

    /// A curve pointed at another sensor is not owed the grace period of the
    /// one before: with no reading it goes to its error behaviour at once,
    /// as on a first pass - while the fan keeps its duty and its step limit.
    #[test]
    fn a_curve_on_another_sensor_has_no_grace_from_the_one_before() {
        let mut before = regulator(ControlParameters::default());
        before.tick(&readings_at(50.0), Step::of_seconds(1.0));

        let elsewhere = Curve::Linear {
            source: SensorId::new("mock/board/temp/9").expect("id"),
            min_celsius: 40.0,
            max_celsius: 80.0,
            min_percent: 0.0,
            max_percent: 100.0,
            hysteresis: 0.0,
            free_at_ends: false,
        };
        let mut after = rebuilt(&before, elsewhere, ControlParameters::default());
        let first = after.tick(&readings_at(50.0), Step::of_seconds(1.0));
        assert_eq!(first.decisions[0].duty, None);
        assert_eq!(first.decisions[0].reason, Reason::Blind);
    }

    /// What a curve has worked out carries for the same curve and for no
    /// other: the temperature a hysteresis holds belongs to its curve.
    #[test]
    fn the_memory_of_a_curve_carries_only_for_the_same_curve() {
        let held = |max_percent: f32| Curve::Linear {
            source: sensor(),
            min_celsius: 40.0,
            max_celsius: 80.0,
            min_percent: 0.0,
            max_percent,
            hysteresis: 5.0,
            free_at_ends: false,
        };
        let mut before = Regulator::new();
        before.assign(Assignment {
            control: control(),
            origin: Origin::Curve,
            curve: held(100.0),
            parameters: ControlParameters::default(),
            output: Output::default(),
        });
        before.tick(&readings_at(60.0), Step::of_seconds(1.0));
        let still = before.tick(&readings_at(58.0), Step::of_seconds(1.0));
        assert!(
            (duty_of(&still) - 50.0).abs() < 0.01,
            "{} %",
            duty_of(&still)
        );

        let mut same = rebuilt(&before, held(100.0), ControlParameters::default());
        let carried = same.tick(&readings_at(58.0), Step::of_seconds(1.0));
        assert!(
            (duty_of(&carried) - 50.0).abs() < 0.01,
            "{} %",
            duty_of(&carried)
        );

        let mut changed = rebuilt(&before, held(90.0), ControlParameters::default());
        let afresh = changed.tick(&readings_at(58.0), Step::of_seconds(1.0));
        assert!(
            (duty_of(&afresh) - 40.5).abs() < 0.01,
            "{} %",
            duty_of(&afresh)
        );
    }

    #[test]
    fn a_fan_told_to_do_less_than_its_stop_duty_is_stopped_instead() {
        // Running below the stop threshold does not turn a fan slowly; it
        // stalls it, drawing current and moving no air.
        let mut regulator = regulator(ControlParameters {
            stop: Some(Percent::new(25.0)),
            may_stop: true,
            ..ControlParameters::default()
        });
        let outcome = regulator.tick(&readings_at(44.0), Step::of_seconds(1.0));
        assert!((duty_of(&outcome)).abs() < 0.001, "{} %", duty_of(&outcome));
    }

    /// A curve that answers with something that is not a number has not
    /// answered. The reading is built past `SensorValue::valid` on
    /// purpose - its fields are public - because this is the path that used
    /// to end in a standing fan: `f32::max` turned the `NaN` into the minimum
    /// of nought, and the stop threshold did the rest.
    #[test]
    fn a_curve_that_answers_with_no_number_has_not_answered() {
        let mut regulator = regulator(ControlParameters {
            stop: Some(Percent::new(25.0)),
            may_stop: true,
            ..ControlParameters::default()
        });
        let mut readings = Readings::new();
        readings.set(
            sensor(),
            SensorValue {
                value: f64::NAN,
                status: crate::model::SensorStatus::Valid,
            },
        );

        let outcome = regulator.tick(&readings, Step::of_seconds(1.0));

        // Its error behaviour, which by default is the board's own control -
        // not a duty, and certainly not nought.
        assert_eq!(outcome.decisions[0].reason, Reason::Blind);
        assert_eq!(outcome.decisions[0].duty, None);
    }

    /// The threshold is a statement about how a fan behaves at low duties,
    /// not a permission to stop it. A fan that may not stand still - a pump,
    /// or a card nobody released - keeps turning at the slowest it can.
    #[test]
    fn a_stop_threshold_cannot_stop_a_fan_that_may_not_stand_still() {
        let mut regulator = regulator(ControlParameters {
            stop: Some(Percent::new(25.0)),
            minimum: Percent::new(20.0),
            ..ControlParameters::default()
        });
        let outcome = regulator.tick(&readings_at(44.0), Step::of_seconds(1.0));
        assert!(
            (duty_of(&outcome) - 20.0).abs() < 0.001,
            "{} %",
            duty_of(&outcome)
        );
    }

    #[test]
    fn a_hold_time_stops_a_fan_cycling_on_its_threshold() {
        // Without it, a target sitting exactly on the stop threshold starts
        // and stops the fan every single cycle - audible, and hard on the
        // bearing. No combination of the specified parameters prevents it.
        let mut regulator = regulator(ControlParameters {
            stop: Some(Percent::new(30.0)),
            start: Some(Percent::new(40.0)),
            hold_s: Seconds::new(5.0),
            may_stop: true,
            ..ControlParameters::default()
        });

        // Get it running.
        regulator.tick(&readings_at(70.0), Step::of_seconds(1.0));
        // Now ask for less than the stop threshold, repeatedly.
        let mut duties = Vec::new();
        for _ in 0..4 {
            duties.push(duty_of(
                &regulator.tick(&readings_at(41.0), Step::of_seconds(1.0)),
            ));
        }
        assert!(
            duties.iter().all(|duty| *duty > 0.0),
            "it must not stop within the hold time: {duties:?}"
        );

        // Past the hold time it may stop.
        for _ in 0..4 {
            regulator.tick(&readings_at(41.0), Step::of_seconds(1.0));
        }
        let stopped = regulator.tick(&readings_at(41.0), Step::of_seconds(1.0));
        assert!((duty_of(&stopped)).abs() < 0.001, "{} %", duty_of(&stopped));
    }

    /// A fan that may stand still, with the default hold of thirty seconds
    /// and a start above anything its curve asks for here, that stopped on
    /// its curve in the pass before.
    fn stopped_a_moment_ago() -> Regulator {
        let mut regulator = regulator(ControlParameters {
            stop: Some(Percent::new(25.0)),
            start: Some(Percent::new(80.0)),
            hold_s: Seconds::new(hwcockpit_config::CONTROL_HOLD_S),
            may_stop: true,
            ..ControlParameters::default()
        });
        // Started from standstill, kicked to its start ...
        let started = regulator.tick(&readings_at(70.0), Step::of_seconds(1.0));
        assert!(
            (duty_of(&started) - 80.0).abs() < 0.001,
            "{} %",
            duty_of(&started)
        );
        // ... then asked for less than its stop threshold: held there for its
        // hold, and stopped once that has run out.
        for second in 1..=30 {
            let held = regulator.tick(&readings_at(41.0), Step::of_seconds(1.0));
            assert!(
                (duty_of(&held) - 25.0).abs() < 0.001,
                "{second} s after the start, {} %",
                duty_of(&held)
            );
        }
        let stopped = regulator.tick(&readings_at(41.0), Step::of_seconds(1.0));
        assert!(duty_of(&stopped).abs() < 0.001, "{} %", duty_of(&stopped));
        regulator
    }

    /// ADR-0257: a fan stopped one second ago whose curve asks for seventy
    /// percent starts at once, kicked to its start, rather than standing for
    /// the rest of its hold - and then runs where its curve says.
    #[test]
    fn a_fan_stopped_a_second_ago_asked_for_seventy_starts_at_once_with_its_kick() {
        let mut regulator = stopped_a_moment_ago();
        // 68 degrees on a curve from 40 to 80 is seventy percent.
        let started = regulator.tick(&readings_at(68.0), Step::of_seconds(1.0));
        assert!(
            (duty_of(&started) - 80.0).abs() < 0.001,
            "kicked to its start, got {} %",
            duty_of(&started)
        );
        let running = regulator.tick(&readings_at(68.0), Step::of_seconds(1.0));
        assert!(
            (duty_of(&running) - 70.0).abs() < 0.001,
            "{} %",
            duty_of(&running)
        );
    }

    /// ... and one whose curve asks for thirty percent still waits for its
    /// hold: near its threshold the hold works as it did, so that the fan
    /// does not start and stop every second (ADR-0205).
    #[test]
    fn a_fan_stopped_a_second_ago_asked_for_thirty_still_waits_for_its_hold() {
        let mut regulator = stopped_a_moment_ago();
        // 52 degrees is thirty percent: over its stop threshold, under the
        // margin.
        for second in 1..=30 {
            let waiting = regulator.tick(&readings_at(52.0), Step::of_seconds(1.0));
            assert!(
                duty_of(&waiting).abs() < 0.001,
                "{second} s after the stop, {} %",
                duty_of(&waiting)
            );
        }
        let started = regulator.tick(&readings_at(52.0), Step::of_seconds(1.0));
        assert!(
            (duty_of(&started) - 80.0).abs() < 0.001,
            "started with its kick once the hold has run out, got {} %",
            duty_of(&started)
        );
    }

    #[test]
    fn a_dropped_reading_is_ridden_out() {
        let mut regulator = regulator(ControlParameters {
            blind_grace_s: Seconds::new(3.0),
            ..ControlParameters::default()
        });
        let warm = duty_of(&regulator.tick(&readings_at(60.0), Step::of_seconds(1.0)));

        // One missing sample must not put the fan to full.
        let gap = regulator.tick(&Readings::new(), Step::of_seconds(1.0));
        assert!((duty_of(&gap) - warm).abs() < 0.001, "{gap:?}");
        assert_eq!(gap.decisions[0].reason, Reason::Curve);
    }

    #[test]
    fn a_sensor_that_stays_silent_puts_the_fan_to_its_fixed_duty() {
        // The other half of the grace period. Nobody can say how warm anything
        // is, so the fan goes where its error behaviour says - and says why.
        let mut regulator = regulator(ControlParameters {
            blind_grace_s: Seconds::new(2.0),
            on_error: OnError::Fixed(Percent::FULL),
            ..ControlParameters::default()
        });
        regulator.tick(&readings_at(50.0), Step::of_seconds(1.0));

        let mut last = None;
        for _ in 0..4 {
            last = Some(regulator.tick(&Readings::new(), Step::of_seconds(1.0)));
        }
        let outcome = last.expect("ticks");
        assert!((duty_of(&outcome) - 100.0).abs() < 0.001);
        assert_eq!(outcome.decisions[0].reason, Reason::Blind);
    }

    /// By default the fan goes back to the board after the grace period
    /// (ADR-0025): no duty, and the reason says where it is.
    #[test]
    fn by_default_a_silent_sensor_hands_the_fan_back_to_the_board() {
        let mut regulator = regulator(ControlParameters::default());
        regulator.tick(&readings_at(50.0), Step::of_seconds(1.0));

        let reasons: Vec<(Option<Duty>, Reason)> = (0..4)
            .map(|_| {
                let outcome = regulator.tick(&Readings::new(), Step::of_seconds(1.0));
                (outcome.decisions[0].duty, outcome.decisions[0].reason)
            })
            .collect();
        // Three cycles of grace at the duty it had, then the board.
        assert!(
            reasons[..3]
                .iter()
                .all(|(duty, reason)| duty.is_some() && *reason == Reason::Curve)
        );
        assert_eq!(reasons[3], (None, Reason::Blind));
        assert_eq!(Reason::Blind.code(), "blind");
    }

    /// A control whose curve has never had a reading has nothing to hold:
    /// it stays with the board rather than being written a nought, and
    /// follows its curve from the first reading.
    #[test]
    fn a_control_that_never_had_a_reading_is_not_written_a_nought() {
        let mut regulator = regulator(ControlParameters::default());
        let first = regulator.tick(&Readings::new(), Step::of_seconds(1.0));
        assert_eq!(first.decisions[0].duty, None);
        assert_eq!(first.decisions[0].reason, Reason::Blind);

        let reading = regulator.tick(&readings_at(50.0), Step::of_seconds(1.0));
        assert_eq!(reading.decisions[0].reason, Reason::Curve);
        assert!(reading.decisions[0].duty.is_some());
    }

    /// And back to the curve only after three valid readings in a row
    /// (ADR-0025): one reading in between is not a sensor that works.
    #[test]
    fn the_way_back_is_as_long_as_the_way_there() {
        let mut regulator = regulator(ControlParameters::default());
        regulator.tick(&readings_at(50.0), Step::of_seconds(1.0));
        for _ in 0..4 {
            regulator.tick(&Readings::new(), Step::of_seconds(1.0));
        }

        // A flicker: one valid reading, then none again.
        let flicker = regulator.tick(&readings_at(50.0), Step::of_seconds(1.0));
        assert_eq!(flicker.decisions[0].reason, Reason::Blind);
        let gone = regulator.tick(&Readings::new(), Step::of_seconds(1.0));
        assert_eq!(
            gone.decisions[0].reason,
            Reason::Blind,
            "no new grace while in it"
        );

        let back: Vec<Reason> = (0..3)
            .map(|_| {
                regulator
                    .tick(&readings_at(50.0), Step::of_seconds(1.0))
                    .decisions[0]
                    .reason
            })
            .collect();
        assert_eq!(back, vec![Reason::Blind, Reason::Blind, Reason::Curve]);
    }

    /// The emergency rule comes first, also for a fan that is with the board
    /// (ADR-0025): it is taken back and runs at full.
    #[test]
    fn the_emergency_rule_takes_a_fan_back_from_the_board() {
        let mut regulator = regulator(ControlParameters::default());
        regulator.set_emergency(Emergency {
            sources: vec![sensor()],
            enter_celsius: 95.0,
            exit_celsius: 85.0,
            hold_s: 0.0,
        });
        regulator.tick(&readings_at(50.0), Step::of_seconds(1.0));
        for _ in 0..4 {
            regulator.tick(&Readings::new(), Step::of_seconds(1.0));
        }
        let hot = regulator.tick(&readings_at(99.0), Step::of_seconds(1.0));
        assert_eq!(hot.decisions[0].reason, Reason::Emergency);
        assert_eq!(hot.decisions[0].duty, Some(Duty::FULL));
    }

    /// ADR-0041: a control whose device has an automatic control of its
    /// own goes back to it in an emergency, not to 100 %, and follows its
    /// curve again once the rule lets go.
    #[test]
    fn the_emergency_rule_hands_a_card_back_to_its_own_automatic() {
        let mut regulator = regulator(ControlParameters {
            back_in_emergency: true,
            ..ControlParameters::default()
        });
        regulator.set_emergency(Emergency {
            sources: vec![sensor()],
            enter_celsius: 95.0,
            exit_celsius: 85.0,
            hold_s: 0.0,
        });
        let hot = (0..5)
            .map(|_| regulator.tick(&readings_at(99.0), Step::of_seconds(1.0)))
            .find(|outcome| outcome.emergency)
            .expect("the rule takes hold");
        assert_eq!(hot.decisions[0].reason, Reason::Emergency);
        assert_eq!(hot.decisions[0].duty, None);

        let cool = (0..5)
            .map(|_| regulator.tick(&readings_at(50.0), Step::of_seconds(1.0)))
            .find(|outcome| !outcome.emergency)
            .expect("the rule lets go");
        assert_eq!(cool.decisions[0].reason, Reason::Curve);
        assert!(cool.decisions[0].duty.is_some());
    }

    /// Back from its device's own automatic
    /// once the rule lets go, a fan is started again - the device may have
    /// stopped it, and the fifty its curve asks for is under where it
    /// starts.
    #[test]
    fn a_fan_back_from_its_own_automatic_after_an_emergency_is_started_with_its_kick() {
        let mut regulator = regulator(ControlParameters {
            back_in_emergency: true,
            ..between_stop_and_start()
        });
        regulator.set_emergency(Emergency {
            sources: vec![sensor()],
            enter_celsius: 95.0,
            exit_celsius: 85.0,
            hold_s: 0.0,
        });
        let _ = regulator.tick(&readings_at(60.0), Step::of_seconds(1.0));
        let running = regulator.tick(&readings_at(60.0), Step::of_seconds(1.0));
        assert!(
            (duty_of(&running) - 50.0).abs() < 0.001,
            "{} %",
            duty_of(&running)
        );

        let hot = regulator.tick(&readings_at(99.0), Step::of_seconds(1.0));
        assert!(hot.emergency);
        assert_eq!(hot.decisions[0].duty, None, "its own automatic's");

        // The rule lets go: its start first, past the step limit ...
        let cool = regulator.tick(&readings_at(60.0), Step::of_seconds(1.0));
        assert!(!cool.emergency);
        assert_eq!(cool.decisions[0].reason, Reason::Curve);
        assert!(
            (duty_of(&cool) - 60.0).abs() < 0.001,
            "kicked to its start, got {} %",
            duty_of(&cool)
        );
        // ... and then what its curve asks for.
        let after = regulator.tick(&readings_at(60.0), Step::of_seconds(1.0));
        assert!(
            (duty_of(&after) - 50.0).abs() < 0.001,
            "{} %",
            duty_of(&after)
        );
    }

    /// ADR-0059: the rule says what it is doing, every cycle.
    ///
    /// Before this, a source that went quiet left the curves running and the
    /// safeguard gone, and nothing anywhere said so - whether the rule was
    /// armed had been decided once, at startup.
    #[test]
    fn the_emergency_rule_says_when_its_source_has_gone_quiet() {
        let mut regulator = regulator(ControlParameters::default());
        assert_eq!(
            regulator
                .tick(&readings_at(50.0), Step::of_seconds(1.0))
                .emergency_state,
            EmergencyState::Unarmed,
            "no rule was armed"
        );

        regulator.set_emergency(Emergency {
            sources: vec![sensor()],
            enter_celsius: 95.0,
            exit_celsius: 85.0,
            hold_s: 0.0,
        });

        assert_eq!(
            regulator
                .tick(&readings_at(50.0), Step::of_seconds(1.0))
                .emergency_state,
            EmergencyState::Armed
        );
        // The source stops answering. The rule is still configured and still
        // cannot fire, which is the whole point of saying so.
        let quiet = regulator.tick(&Readings::new(), Step::of_seconds(1.0));
        assert_eq!(quiet.emergency_state, EmergencyState::SourceLost);
        assert!(!quiet.emergency, "it cannot take hold without a reading");

        assert_eq!(
            regulator
                .tick(&readings_at(50.0), Step::of_seconds(1.0))
                .emergency_state,
            EmergencyState::Armed,
            "a source that comes back arms it again"
        );

        let hot = regulator.tick(&readings_at(99.0), Step::of_seconds(1.0));
        assert_eq!(hot.emergency_state, EmergencyState::Active);
        assert!(hot.emergency);

        // Hot and then silent: the rule holds, because a sensor going quiet
        // while a machine is hot must not release a safeguard. `active` is
        // then the true answer, not `source_lost`.
        let held = regulator.tick(&Readings::new(), Step::of_seconds(1.0));
        assert_eq!(held.emergency_state, EmergencyState::Active);
        assert!(held.emergency);
    }

    /// ADR-0028: the rule drives what the plan drives. A control nobody
    /// assigned is not the regulator's, and gets no decision - it stays
    /// with its firmware.
    #[test]
    fn the_emergency_rule_decides_only_for_the_assigned_controls() {
        let mut regulator = regulator(ControlParameters::default());
        regulator.set_emergency(Emergency {
            sources: vec![sensor()],
            enter_celsius: 95.0,
            exit_celsius: 85.0,
            hold_s: 0.0,
        });

        let hot = regulator.tick(&readings_at(99.0), Step::of_seconds(1.0));

        assert!(hot.emergency);
        assert_eq!(hot.decisions.len(), 1, "{hot:?}");
        assert_eq!(hot.decisions[0].control, control());
        assert_eq!(hot.decisions[0].reason, Reason::Emergency);
    }

    #[test]
    fn the_emergency_rule_overrides_everything_and_holds_until_it_is_cool() {
        let mut regulator = regulator(ControlParameters {
            step_up: Some(PercentPerSecond::new(1.0)),
            minimum: Percent::new(20.0),
            ..ControlParameters::default()
        });
        regulator.set_emergency(Emergency {
            sources: vec![sensor()],
            enter_celsius: 95.0,
            exit_celsius: 85.0,
            hold_s: 0.0,
        });

        regulator.tick(&readings_at(50.0), Step::of_seconds(1.0));

        // Over the threshold: full, and the step limit does not apply.
        let hot = regulator.tick(&readings_at(96.0), Step::of_seconds(1.0));
        assert!((duty_of(&hot) - 100.0).abs() < 0.001, "{} %", duty_of(&hot));
        assert_eq!(hot.decisions[0].reason, Reason::Emergency);
        assert!(regulator.emergency_active());

        // Between the thresholds it keeps holding.
        let warm = regulator.tick(&readings_at(90.0), Step::of_seconds(1.0));
        assert!((duty_of(&warm) - 100.0).abs() < 0.001);
        assert!(regulator.emergency_active());

        // Below the lower threshold it lets go and the curve takes over.
        // Read well down the curve rather than just under the threshold: at
        // 80 degrees this curve asks for full speed anyway, so that would
        // prove nothing.
        let cool = regulator.tick(&readings_at(60.0), Step::of_seconds(1.0));
        assert!(!regulator.emergency_active(), "{cool:?}");
        assert_eq!(cool.decisions[0].reason, Reason::Curve);
        assert!(
            (duty_of(&cool) - 50.0).abs() < 0.001,
            "{} %",
            duty_of(&cool)
        );
    }

    #[test]
    fn a_silent_sensor_cannot_end_an_emergency() {
        // A sensor going quiet while a machine is hot is the last thing that
        // should release a thermal safeguard.
        let mut regulator = regulator(ControlParameters::default());
        regulator.set_emergency(Emergency {
            sources: vec![sensor()],
            enter_celsius: 95.0,
            exit_celsius: 85.0,
            hold_s: 0.0,
        });

        regulator.tick(&readings_at(96.0), Step::of_seconds(1.0));
        assert!(regulator.emergency_active());

        regulator.tick(&Readings::new(), Step::of_seconds(1.0));
        assert!(
            regulator.emergency_active(),
            "silence is not the same as cool"
        );
    }

    /// A single spike does not bring every fan to full (ADR-0020): the
    /// rule takes hold at the third reading in a row, and a cool one in
    /// between starts the count again.
    #[test]
    fn the_emergency_rule_waits_for_three_readings_in_a_row() {
        let mut regulator = regulator(ControlParameters::default());
        regulator.set_emergency(Emergency {
            sources: vec![sensor()],
            enter_celsius: 95.0,
            exit_celsius: 85.0,
            hold_s: 3.0,
        });

        assert!(
            !regulator
                .tick(&readings_at(96.0), Step::of_seconds(1.0))
                .emergency
        );
        assert!(
            !regulator
                .tick(&readings_at(96.0), Step::of_seconds(1.0))
                .emergency
        );
        assert!(
            !regulator
                .tick(&readings_at(60.0), Step::of_seconds(1.0))
                .emergency,
            "a spike"
        );
        assert!(
            !regulator
                .tick(&readings_at(96.0), Step::of_seconds(1.0))
                .emergency
        );
        assert!(
            !regulator
                .tick(&readings_at(96.0), Step::of_seconds(1.0))
                .emergency
        );
        let third = regulator.tick(&readings_at(96.0), Step::of_seconds(1.0));
        assert!(third.emergency, "the third in a row");
        assert_eq!(third.decisions[0].reason, Reason::Emergency);
    }

    /// A pass after a stall counts one cycle of watching towards the hold,
    /// not the seconds nobody read.
    ///
    /// Five seconds without a pass - the bound the loop allows - and then
    /// one reading over the threshold: that is one reading, and the hold
    /// asks for a run of them. It used to count five seconds, and with a
    /// hold of three one hot reading after a stall brought every fan to
    /// full.
    #[test]
    fn a_stall_does_not_hold_the_threshold_for_the_rule() {
        let mut regulator = regulator(ControlParameters::default());
        regulator.set_emergency(Emergency {
            sources: vec![sensor()],
            enter_celsius: 95.0,
            exit_celsius: 85.0,
            hold_s: 3.0,
        });
        let cycle = std::time::Duration::from_secs(1);
        let after_a_stall =
            Step::between(std::time::Duration::from_secs(5), cycle * 5).watched_at_most(cycle);
        assert!(
            (after_a_stall.seconds() - 5.0).abs() < 0.001,
            "it stands for five"
        );

        regulator.tick(&readings_at(50.0), Step::of_seconds(1.0));
        let first = regulator.tick(&readings_at(96.0), after_a_stall);
        assert!(!first.emergency, "one reading is not a run");
        assert!(!regulator.tick(&readings_at(96.0), after_a_stall).emergency);
        assert!(
            regulator.tick(&readings_at(96.0), after_a_stall).emergency,
            "the third in a row, as without a stall"
        );
    }

    /// The run of three counts again after the rule has let go once.
    ///
    /// Found on a notebook in modern standby: the processor
    /// crossed the threshold over and over, and the log read "took hold,
    /// let go" twenty times in sixteen minutes, each hold one second after
    /// the release. The count that makes the rule ignore a spike stood at
    /// the number which had made it take hold, so one hot reading was
    /// enough to bring it straight back.
    #[test]
    fn letting_go_starts_the_count_again() {
        let mut regulator = regulator(ControlParameters::default());
        regulator.set_emergency(Emergency {
            sources: vec![sensor()],
            enter_celsius: 95.0,
            exit_celsius: 85.0,
            hold_s: 3.0,
        });

        for _ in 0..3 {
            regulator.tick(&readings_at(96.0), Step::of_seconds(1.0));
        }
        assert!(regulator.emergency_active(), "three in a row, so it holds");

        assert!(
            !regulator
                .tick(&readings_at(84.0), Step::of_seconds(1.0))
                .emergency,
            "and lets go"
        );

        // The very next reading is over the threshold again. Once is a
        // spike, and a spike is what the run of three exists to ignore -
        // before the first hold and after it alike.
        assert!(
            !regulator
                .tick(&readings_at(96.0), Step::of_seconds(1.0))
                .emergency,
            "one reading is a spike, not an emergency"
        );
        assert!(
            !regulator
                .tick(&readings_at(96.0), Step::of_seconds(1.0))
                .emergency,
            "two"
        );
        assert!(
            regulator
                .tick(&readings_at(96.0), Step::of_seconds(1.0))
                .emergency,
            "three in a row, and it holds again"
        );
    }

    /// A loop behind a rule on the curve's own sensor that waits ten seconds,
    /// as the service's does (`HOLD_S` in `crates/hwcockpitd/src/emergency.rs`).
    fn behind_a_ten_second_hold() -> Regulator {
        let mut regulator = regulator(ControlParameters::default());
        regulator.set_emergency(Emergency {
            sources: vec![sensor()],
            enter_celsius: 95.0,
            exit_celsius: 85.0,
            hold_s: 10.0,
        });
        regulator
    }

    /// Hot, hot, silent, and again: the rule's source with every third
    /// reading missing.
    fn every_third_silent(pass: u32, celsius: f64) -> Readings {
        if pass.is_multiple_of(3) {
            Readings::new()
        } else {
            readings_at(celsius)
        }
    }

    /// ADR-0258: a pass without a reading pauses the hold. A hot source that
    /// is silent every third pass brings the rule in once it has been read at
    /// the threshold for ten seconds, the gaps not counted. Taken for cool,
    /// every gap started the hold again and the rule never took hold.
    #[test]
    fn a_hot_source_silent_every_third_pass_takes_hold_after_ten_seconds_of_readings() {
        let mut regulator = behind_a_ten_second_hold();
        // Nine hot readings in thirteen passes ...
        for pass in 1..=13 {
            let outcome = regulator.tick(&every_third_silent(pass, 96.0), Step::of_seconds(1.0));
            assert!(!outcome.emergency, "pass {pass}");
        }
        // ... and the fourteenth is the tenth.
        let tenth = regulator.tick(&every_third_silent(14, 96.0), Step::of_seconds(1.0));
        assert!(
            tenth.emergency,
            "ten seconds of heat read, four passes without"
        );
        assert_eq!(tenth.decisions[0].reason, Reason::Emergency);
    }

    /// And on a cool machine the same flicker moves nothing: a missing
    /// reading pauses the hold, it is not taken for heat (ADR-0258).
    #[test]
    fn a_cool_source_silent_every_third_pass_does_not_take_hold() {
        let mut regulator = behind_a_ten_second_hold();
        for pass in 1..=60 {
            let outcome = regulator.tick(&every_third_silent(pass, 60.0), Step::of_seconds(1.0));
            assert!(!outcome.emergency, "pass {pass}");
            assert_eq!(outcome.decisions[0].reason, Reason::Curve, "pass {pass}");
        }
        assert!(!regulator.yielded());
    }

    /// A reading below the entry still starts the hold again (ADR-0258):
    /// nine seconds of heat read, gap and all, then a cool reading, and the
    /// ten seconds count from nought.
    #[test]
    fn a_reading_below_the_entry_still_starts_the_hold_again() {
        let mut regulator = behind_a_ten_second_hold();
        let nine_seconds_of_heat = |regulator: &mut Regulator| {
            for pass in 0..10 {
                let readings = if pass == 5 {
                    Readings::new()
                } else {
                    readings_at(96.0)
                };
                let outcome = regulator.tick(&readings, Step::of_seconds(1.0));
                assert!(!outcome.emergency, "pass {pass}");
            }
        };

        nine_seconds_of_heat(&mut regulator);
        assert!(
            !regulator
                .tick(&readings_at(60.0), Step::of_seconds(1.0))
                .emergency,
            "a cool reading"
        );
        // Without the cool reading in between, the first of these would have
        // been the tenth second.
        nine_seconds_of_heat(&mut regulator);
        assert!(
            regulator
                .tick(&readings_at(96.0), Step::of_seconds(1.0))
                .emergency,
            "the tenth second of heat since the cool reading"
        );
    }

    /// The open point of ADR-0258: a silence as long as the grace of a lost
    /// source - the pass the controls go to their firmware - starts the hold
    /// again, so that a reading from before it does not count with one after
    /// it. A second shorter, the silence only pauses it.
    #[test]
    fn a_silence_as_long_as_the_grace_of_a_lost_source_starts_the_hold_again() {
        // Nine seconds of heat, then the source gone for `silent` seconds.
        let after_silence = |silent: usize| {
            let mut regulator = behind_a_ten_second_hold();
            for _ in 0..9 {
                regulator.tick(&readings_at(96.0), Step::of_seconds(1.0));
            }
            for _ in 0..silent {
                regulator.tick(&Readings::new(), Step::of_seconds(1.0));
            }
            regulator
        };

        // Twenty-nine seconds, one short of the grace of thirty: paused, and
        // the next hot reading is the tenth.
        let mut paused = after_silence(29);
        assert!(!paused.yielded());
        assert!(
            paused
                .tick(&readings_at(96.0), Step::of_seconds(1.0))
                .emergency,
            "nine seconds before the silence and one after it"
        );

        // Thirty: the controls go to their firmware, and the hold starts
        // again.
        let mut started_again = after_silence(30);
        assert!(started_again.yielded());
        for second in 1..10 {
            assert!(
                !started_again
                    .tick(&readings_at(96.0), Step::of_seconds(1.0))
                    .emergency,
                "{second} s of heat since the silence"
            );
        }
        let tenth = started_again.tick(&readings_at(96.0), Step::of_seconds(1.0));
        assert!(tenth.emergency, "ten seconds of heat since the silence");
        assert_eq!(tenth.decisions[0].reason, Reason::Emergency);
    }

    /// A loop built afresh in the middle of an emergency stays in it, and
    /// one built on the way to one keeps counting.
    #[test]
    fn a_new_loop_carries_the_emergency_on() {
        let rule = Emergency {
            sources: vec![sensor()],
            enter_celsius: 95.0,
            exit_celsius: 85.0,
            hold_s: 3.0,
        };
        let mut old = regulator(ControlParameters::default());
        old.set_emergency(rule.clone());
        for _ in 0..3 {
            old.tick(&readings_at(96.0), Step::of_seconds(1.0));
        }
        assert!(old.emergency_active());

        let mut new = regulator(ControlParameters::default());
        new.set_emergency(rule.clone());
        new.carry_emergency_from(&old);
        let first = new.tick(&readings_at(90.0), Step::of_seconds(1.0));
        assert!(first.emergency, "still between the thresholds");

        let mut counting = regulator(ControlParameters::default());
        counting.set_emergency(rule.clone());
        counting.tick(&readings_at(96.0), Step::of_seconds(1.0));
        counting.tick(&readings_at(96.0), Step::of_seconds(1.0));
        let mut rebuilt = regulator(ControlParameters::default());
        rebuilt.set_emergency(rule);
        rebuilt.carry_emergency_from(&counting);
        assert!(
            rebuilt
                .tick(&readings_at(96.0), Step::of_seconds(1.0))
                .emergency,
            "the third"
        );
    }

    #[test]
    fn an_unconfigured_emergency_rule_never_fires() {
        let mut regulator = regulator(ControlParameters::default());
        let outcome = regulator.tick(&readings_at(120.0), Step::of_seconds(1.0));
        assert!(!outcome.emergency);
    }

    /// A loop whose curve follows the board's temperature, behind a rule on
    /// the processor's (`cpu`), as on a machine whose case fans follow the
    /// board.
    fn behind_the_processor() -> Regulator {
        behind_the_processor_with(ControlParameters::default())
    }

    /// The same, with parameters of its own.
    fn behind_the_processor_with(parameters: ControlParameters) -> Regulator {
        let mut regulator = regulator(parameters);
        regulator.set_emergency(Emergency {
            sources: vec![SensorId::new("cpu/0/temp/package").expect("id")],
            enter_celsius: 95.0,
            exit_celsius: 85.0,
            hold_s: 0.0,
        });
        regulator
    }

    /// The board's temperature, and the processor's where there is one.
    fn board_and(processor: Option<f64>) -> Readings {
        board_at(60.0, processor)
    }

    /// The board at `board` degrees, and the processor where there is one.
    fn board_at(board: f64, processor: Option<f64>) -> Readings {
        let mut readings = readings_at(board);
        if let Some(celsius) = processor {
            readings.set(
                SensorId::new("cpu/0/temp/package").expect("id"),
                SensorValue::valid(celsius),
            );
        }
        readings
    }

    /// ADR-0223, the test ADR-0059 asked for: the rule's source taken
    /// away while a control is taken over. Its curve goes on for the grace
    /// time - a case fan following the board - and then the control goes
    /// back to its firmware; once the source has delivered for the grace
    /// time again, the curve has it back.
    #[test]
    fn a_rule_without_its_source_for_the_grace_time_hands_every_control_back() {
        let mut regulator = behind_the_processor();
        let first = regulator.tick(&board_and(Some(50.0)), Step::of_seconds(1.0));
        assert_eq!(first.decisions[0].reason, Reason::Curve);
        assert!(!regulator.yielded());

        // Twenty-nine seconds without the processor: the curve still has
        // the fan, and the rule says it has lost its source.
        for _ in 0..29 {
            let quiet = regulator.tick(&board_and(None), Step::of_seconds(1.0));
            assert_eq!(quiet.emergency_state, EmergencyState::SourceLost);
            assert_eq!(quiet.decisions[0].reason, Reason::Curve);
        }
        // The thirtieth: back to the firmware.
        let handed = regulator.tick(&board_and(None), Step::of_seconds(1.0));
        assert!(regulator.yielded());
        assert_eq!(handed.decisions[0].reason, Reason::SourceLost);
        assert_eq!(handed.decisions[0].duty, None);

        // The source back for less than the grace time: still with the
        // firmware, so that a source that flickers does not move the fans
        // every second.
        for _ in 0..29 {
            let back = regulator.tick(&board_and(Some(50.0)), Step::of_seconds(1.0));
            assert_eq!(back.emergency_state, EmergencyState::Armed);
            assert_eq!(back.decisions[0].reason, Reason::SourceLost);
        }
        let again = regulator.tick(&board_and(Some(50.0)), Step::of_seconds(1.0));
        assert!(!regulator.yielded());
        assert_eq!(again.decisions[0].reason, Reason::Curve);
        assert!(again.decisions[0].duty.is_some());
    }

    /// A source that comes back in the middle of the silence starts the
    /// thirty seconds again, and so does one that drops out again before it
    /// has delivered for thirty.
    #[test]
    fn the_grace_time_counts_from_nought_when_it_is_broken() {
        let mut regulator = behind_the_processor();
        for _ in 0..20 {
            regulator.tick(&board_and(None), Step::of_seconds(1.0));
        }
        regulator.tick(&board_and(Some(50.0)), Step::of_seconds(1.0));
        for _ in 0..20 {
            regulator.tick(&board_and(None), Step::of_seconds(1.0));
        }
        assert!(!regulator.yielded(), "twenty and twenty are not thirty");
        for _ in 0..10 {
            regulator.tick(&board_and(None), Step::of_seconds(1.0));
        }
        assert!(regulator.yielded());

        for _ in 0..20 {
            regulator.tick(&board_and(Some(50.0)), Step::of_seconds(1.0));
        }
        regulator.tick(&board_and(None), Step::of_seconds(1.0));
        for _ in 0..20 {
            regulator.tick(&board_and(Some(50.0)), Step::of_seconds(1.0));
        }
        assert!(regulator.yielded(), "the return counts afresh too");
    }

    /// The rule that comes back over its threshold while the controls are
    /// with their firmware takes hold at once: it has a reading, and full
    /// speed is the rule's to give, not the grace time's.
    #[test]
    fn the_rule_takes_hold_while_the_controls_are_with_their_firmware() {
        let mut regulator = behind_the_processor();
        for _ in 0..30 {
            regulator.tick(&board_and(None), Step::of_seconds(1.0));
        }
        assert!(regulator.yielded());
        let hot = regulator.tick(&board_and(Some(99.0)), Step::of_seconds(1.0));
        assert!(hot.emergency);
        assert_eq!(hot.decisions[0].reason, Reason::Emergency);
        assert_eq!(hot.decisions[0].duty, Some(Duty::FULL));
    }

    /// A loop built afresh - a saved curve - carries the hand-back over, and
    /// the count towards it: a save must not take the fans back from their
    /// boards while the rule still has nothing to read.
    #[test]
    fn the_hand_back_for_want_of_a_source_carries_into_a_new_loop() {
        let mut old = behind_the_processor();
        for _ in 0..30 {
            old.tick(&board_and(None), Step::of_seconds(1.0));
        }
        assert!(old.yielded());
        let mut new = behind_the_processor();
        new.carry_emergency_from(&old);
        let first = new.tick(&board_and(None), Step::of_seconds(1.0));
        assert_eq!(first.decisions[0].reason, Reason::SourceLost);

        let mut counting = behind_the_processor();
        for _ in 0..29 {
            counting.tick(&board_and(None), Step::of_seconds(1.0));
        }
        let mut rebuilt = behind_the_processor();
        rebuilt.carry_emergency_from(&counting);
        rebuilt.tick(&board_and(None), Step::of_seconds(1.0));
        assert!(rebuilt.yielded(), "the thirtieth second, in the new loop");
    }

    /// A shorter grace time where one is set, as the service's tests set it.
    #[test]
    fn the_grace_time_can_be_set_shorter() {
        let mut regulator = behind_the_processor();
        regulator.set_source_grace(2.0);
        regulator.tick(&board_and(None), Step::of_seconds(1.0));
        assert!(!regulator.yielded());
        regulator.tick(&board_and(None), Step::of_seconds(1.0));
        assert!(regulator.yielded());
        regulator.set_source_grace(f32::NAN);
        regulator.tick(&board_and(Some(50.0)), Step::of_seconds(1.0));
        regulator.tick(&board_and(Some(50.0)), Step::of_seconds(1.0));
        assert!(
            !regulator.yielded(),
            "a grace time that is no number is not taken"
        );
    }

    /// A fan between its stop and its start: the curve asks for fifty at the
    /// board's sixty degrees, it stops below forty and starts at sixty - and
    /// it may rise by only a point a second, which a kick goes past.
    fn between_stop_and_start() -> ControlParameters {
        ControlParameters {
            start: Some(Percent::new(60.0)),
            stop: Some(Percent::new(40.0)),
            may_stop: true,
            step_up: Some(PercentPerSecond::new(1.0)),
            ..ControlParameters::default()
        }
    }

    /// Taken back from its firmware once the
    /// rule's source has returned, a fan is started again - the firmware may
    /// have stopped it, and the fifty its curve asks for is under where it
    /// starts. Taken for running, it was given the fifty and stood, below
    /// where the stall alarm looks.
    #[test]
    fn a_fan_taken_back_after_the_rule_s_source_returns_is_started_with_its_kick() {
        let mut regulator = behind_the_processor_with(between_stop_and_start());
        // Started, then running on its curve at fifty.
        let _ = regulator.tick(&board_and(Some(50.0)), Step::of_seconds(1.0));
        let running = regulator.tick(&board_and(Some(50.0)), Step::of_seconds(1.0));
        assert!(
            (duty_of(&running) - 50.0).abs() < 0.001,
            "{} %",
            duty_of(&running)
        );

        for _ in 0..30 {
            regulator.tick(&board_and(None), Step::of_seconds(1.0));
        }
        assert!(regulator.yielded());
        for _ in 0..29 {
            regulator.tick(&board_and(Some(50.0)), Step::of_seconds(1.0));
        }
        assert!(regulator.yielded());

        // Taken back: its start first, past the step limit ...
        let back = regulator.tick(&board_and(Some(50.0)), Step::of_seconds(1.0));
        assert!(!regulator.yielded());
        assert_eq!(back.decisions[0].reason, Reason::Curve);
        assert!(
            (duty_of(&back) - 60.0).abs() < 0.001,
            "kicked to its start, got {} %",
            duty_of(&back)
        );
        // ... and then what its curve asks for.
        let after = regulator.tick(&board_and(Some(50.0)), Step::of_seconds(1.0));
        assert!(
            (duty_of(&after) - 50.0).abs() < 0.001,
            "{} %",
            duty_of(&after)
        );
    }

    /// And a fan that may stand still, whose curve asks for nought when the
    /// source has returned, stays standing: nothing is kicked that is meant
    /// to be silent, nor held at its floor for a hold time it never ran.
    #[test]
    fn a_fan_whose_curve_asks_for_nought_stays_standing_when_the_source_returns() {
        let mut regulator = behind_the_processor_with(ControlParameters {
            minimum: Percent::new(30.0),
            hold_s: Seconds::new(30.0),
            ..between_stop_and_start()
        });
        let _ = regulator.tick(&board_and(Some(50.0)), Step::of_seconds(1.0));
        let running = regulator.tick(&board_and(Some(50.0)), Step::of_seconds(1.0));
        assert!(duty_of(&running) > 0.0, "{} %", duty_of(&running));

        for _ in 0..30 {
            regulator.tick(&board_and(None), Step::of_seconds(1.0));
        }
        assert!(regulator.yielded());
        // The board has cooled meanwhile: thirty-five degrees on a curve
        // from forty is nought.
        for _ in 0..29 {
            regulator.tick(&board_at(35.0, Some(50.0)), Step::of_seconds(1.0));
        }

        for _ in 0..3 {
            let back = regulator.tick(&board_at(35.0, Some(50.0)), Step::of_seconds(1.0));
            assert!(!regulator.yielded());
            assert_eq!(back.decisions[0].reason, Reason::Curve);
            assert!(duty_of(&back).abs() < 0.001, "{} %", duty_of(&back));
        }
    }

    /// A loop of two controls on the board's curve: a fan that may rise by
    /// a point a second and fall by ten, and a card's fan with an automatic
    /// of its own that starts at sixty (`between_stop_and_start`).
    fn a_fan_and_a_card() -> (Regulator, ControlId, ControlId) {
        let fan = control();
        let card = ControlId::new("gpu/nvidia/0/control/1").expect("id");
        let mut regulator = Regulator::new();
        regulator.assign(Assignment {
            control: fan.clone(),
            curve: linear(),
            parameters: ControlParameters {
                step_up: Some(PercentPerSecond::new(1.0)),
                step_down: Some(PercentPerSecond::new(10.0)),
                ..ControlParameters::default()
            },
            output: Output::default(),
            origin: Origin::Curve,
        });
        regulator.assign(Assignment {
            control: card.clone(),
            curve: linear(),
            parameters: ControlParameters {
                back_in_emergency: true,
                ..between_stop_and_start()
            },
            output: Output::default(),
            origin: Origin::Curve,
        });
        (regulator, fan, card)
    }

    /// The duty and the reason of each decision, in order.
    fn duties_of(outcome: &Outcome) -> Vec<(Option<f32>, Reason)> {
        outcome
            .decisions
            .iter()
            .map(|decision| (decision.duty.map(Duty::percent), decision.reason))
            .collect()
    }

    /// ADR-0255: while a pump or the processor's fan stands, every control
    /// runs at full past its step limit, with a reason of its own - and a
    /// card's fan goes back to its own automatic, as in an emergency
    /// (ADR-0041).
    #[test]
    fn a_standing_pump_runs_every_control_at_full_as_an_emergency_does() {
        let (mut regulator, fan, card) = a_fan_and_a_card();
        let _ = regulator.tick(&readings_at(60.0), Step::of_seconds(1.0));
        let calm = regulator.tick(&readings_at(60.0), Step::of_seconds(1.0));
        assert_eq!(
            duties_of(&calm),
            [(Some(50.0), Reason::Curve), (Some(50.0), Reason::Curve)]
        );

        regulator.set_stall_full(true);
        assert!(regulator.stall_full());
        let standing = regulator.tick(&readings_at(60.0), Step::of_seconds(1.0));
        assert_eq!(standing.decisions[0].control, fan);
        assert_eq!(standing.decisions[1].control, card);
        assert_eq!(
            duties_of(&standing),
            [(Some(100.0), Reason::StallFull), (None, Reason::StallFull)],
            "full past the step limit of a point a second; the card with its automatic"
        );
        assert_eq!(Reason::StallFull.code(), "stall_full");
        assert!(!standing.emergency, "it is no emergency");
        assert_eq!(standing.emergency_state, EmergencyState::Unarmed);
        // And it holds for as long as it is said.
        let still = regulator.tick(&readings_at(60.0), Step::of_seconds(1.0));
        assert_eq!(duties_of(&still), duties_of(&standing));
    }

    /// When it turns again, every control takes up its curve as after an
    /// emergency: the fan from full through its step limit, with no kick it
    /// does not need; the card back from its own automatic with its kick,
    /// since that may have stopped it.
    #[test]
    fn once_it_turns_again_the_controls_go_back_to_their_curves_as_after_an_emergency() {
        let (mut regulator, ..) = a_fan_and_a_card();
        let _ = regulator.tick(&readings_at(60.0), Step::of_seconds(1.0));
        let _ = regulator.tick(&readings_at(60.0), Step::of_seconds(1.0));
        regulator.set_stall_full(true);
        let _ = regulator.tick(&readings_at(60.0), Step::of_seconds(1.0));

        regulator.set_stall_full(false);
        let back = regulator.tick(&readings_at(60.0), Step::of_seconds(1.0));
        assert_eq!(
            duties_of(&back),
            [(Some(90.0), Reason::Curve), (Some(60.0), Reason::Curve)],
            "ten points down from full; the card kicked to its start"
        );
        let after = regulator.tick(&readings_at(60.0), Step::of_seconds(1.0));
        assert_eq!(
            duties_of(&after),
            [(Some(80.0), Reason::Curve), (Some(50.0), Reason::Curve)]
        );
    }

    /// The emergency rule is the stronger reason: while it holds, a standing
    /// pump changes nothing, and the outputs say the rule's reason.
    #[test]
    fn the_emergency_rule_s_reason_comes_before_a_standing_pump() {
        let mut regulator = behind_the_processor();
        regulator.set_stall_full(true);
        let hot = regulator.tick(&board_and(Some(99.0)), Step::of_seconds(1.0));
        assert!(hot.emergency);
        assert_eq!(hot.decisions[0].reason, Reason::Emergency);
        assert_eq!(hot.decisions[0].duty, Some(Duty::FULL));

        let cool = regulator.tick(&board_and(Some(50.0)), Step::of_seconds(1.0));
        assert!(!cool.emergency);
        assert_eq!(cool.decisions[0].reason, Reason::StallFull);
        assert_eq!(cool.decisions[0].duty, Some(Duty::FULL));
    }

    /// As the rule does, the reaction takes the controls back from their
    /// firmware while it lacks a source (ADR-0223): full speed is the
    /// safe side of both.
    #[test]
    fn a_standing_pump_takes_the_controls_back_from_a_rule_without_a_source() {
        let mut regulator = behind_the_processor();
        for _ in 0..30 {
            regulator.tick(&board_and(None), Step::of_seconds(1.0));
        }
        assert!(regulator.yielded());
        regulator.set_stall_full(true);
        let standing = regulator.tick(&board_and(None), Step::of_seconds(1.0));
        assert_eq!(standing.decisions[0].reason, Reason::StallFull);
        assert_eq!(standing.decisions[0].duty, Some(Duty::FULL));

        regulator.set_stall_full(false);
        let yielded = regulator.tick(&board_and(None), Step::of_seconds(1.0));
        assert_eq!(yielded.decisions[0].reason, Reason::SourceLost);
        assert_eq!(yielded.decisions[0].duty, None);
    }

    /// The emergency rules of a graphics card and a drive (ADR-0253).
    mod devices {
        use super::*;

        /// A card's temperature, as an NVIDIA card's is called.
        fn card() -> SensorId {
            SensorId::new("gpu/nvidia/0/temp/core").expect("id")
        }

        /// A drive's composite temperature.
        fn drive() -> SensorId {
            SensorId::new("storage/0/temp/composite").expect("id")
        }

        /// The card's rule at its throttling point of a GTX 1650, 83 °C, out
        /// at 73, after the service's ten seconds (`HOLD_S`).
        fn card_rule() -> DeviceRule {
            DeviceRule {
                source: card(),
                enter_celsius: 83.0,
                exit_celsius: 73.0,
                hold_s: 10.0,
            }
        }

        /// The drive's rule at a warning temperature of 70.
        fn drive_rule() -> DeviceRule {
            DeviceRule {
                source: drive(),
                enter_celsius: 70.0,
                exit_celsius: 60.0,
                hold_s: 10.0,
            }
        }

        /// The board at sixty - its curve asks fifty there - and the card
        /// and the drive where they read.
        fn at(card_celsius: Option<f64>, drive_celsius: Option<f64>) -> Readings {
            let mut readings = readings_at(60.0);
            if let Some(celsius) = card_celsius {
                readings.set(card(), SensorValue::valid(celsius));
            }
            if let Some(celsius) = drive_celsius {
                readings.set(drive(), SensorValue::valid(celsius));
            }
            readings
        }

        /// A fan on the board's curve, with both rules.
        fn guarded() -> Regulator {
            let mut regulator = regulator(ControlParameters::default());
            regulator.set_device_rules(vec![card_rule(), drive_rule()]);
            regulator
        }

        /// The test ADR-0253 asked for: a card at its throttling point takes
        /// every control to full after ten seconds there, and lets go ten
        /// kelvin under it - holding on in between. The processor's rule
        /// has no part in it: there is none here.
        #[test]
        fn a_hot_card_takes_hold_after_ten_seconds_and_lets_go_ten_kelvin_under() {
            let mut regulator = guarded();
            for second in 1..10 {
                let outcome = regulator.tick(&at(Some(85.0), Some(40.0)), Step::of_seconds(1.0));
                assert!(!outcome.emergency, "{second} s");
                assert_eq!(outcome.decisions[0].reason, Reason::Curve, "{second} s");
            }
            let tenth = regulator.tick(&at(Some(85.0), Some(40.0)), Step::of_seconds(1.0));
            assert!(tenth.emergency, "ten seconds at its limit");
            assert_eq!(tenth.devices, vec![card()]);
            assert_eq!(tenth.decisions[0].reason, Reason::Emergency);
            assert_eq!(tenth.decisions[0].duty, Some(Duty::FULL));
            assert_eq!(regulator.devices_holding(), vec![card()]);
            // The processor's rule is not in force: its state says so.
            assert_eq!(tenth.emergency_state, EmergencyState::Unarmed);
            assert!(!regulator.emergency_active());

            let between = regulator.tick(&at(Some(78.0), Some(40.0)), Step::of_seconds(1.0));
            assert!(between.emergency, "above its exit it holds on");
            let at_exit = regulator.tick(&at(Some(73.0), Some(40.0)), Step::of_seconds(1.0));
            assert!(at_exit.emergency, "at its exit it holds on as well");
            let under = regulator.tick(&at(Some(72.9), Some(40.0)), Step::of_seconds(1.0));
            assert!(!under.emergency, "under its exit it lets go");
            assert_eq!(under.devices, Vec::<SensorId>::new());
            assert_eq!(under.decisions[0].reason, Reason::Curve);

            // And the hold starts again from nought.
            let again = regulator.tick(&at(Some(85.0), Some(40.0)), Step::of_seconds(1.0));
            assert!(!again.emergency, "one reading is a spike again");
        }

        /// The multi-source case found with ADR-0258: each device holds by
        /// its own reading. A hot card whose reading drops out every third
        /// pass, beside a drive that reads cool every pass, takes hold after
        /// ten seconds of its own heat read - in one rule over both, each
        /// gap of the card was a pass with a reading and none over the
        /// entry, and started the hold again. The drive's own rule does not
        /// take hold.
        #[test]
        fn a_cool_drive_does_not_start_a_hot_card_s_hold_again() {
            let mut regulator = guarded();
            let mut hot = 0;
            for pass in 1..=14 {
                let card_celsius = (pass % 3 != 0).then_some(90.0);
                hot += usize::from(card_celsius.is_some());
                let outcome = regulator.tick(&at(card_celsius, Some(40.0)), Step::of_seconds(1.0));
                assert_eq!(
                    outcome.emergency,
                    hot >= 10 && card_celsius.is_some(),
                    "pass {pass}"
                );
            }
            assert_eq!(hot, 10, "the fourteenth pass is the tenth reading");
            let tenth = regulator.tick(&at(Some(90.0), Some(40.0)), Step::of_seconds(1.0));
            assert!(tenth.emergency);
            assert_eq!(tenth.devices, vec![card()], "the card's rule alone");

            // A hot drive beside it is its own rule, with its own hold.
            let mut both = regulator.tick(&at(Some(90.0), Some(75.0)), Step::of_seconds(1.0));
            assert_eq!(both.devices, vec![card()]);
            for _ in 0..9 {
                both = regulator.tick(&at(Some(90.0), Some(75.0)), Step::of_seconds(1.0));
            }
            assert_eq!(both.devices, vec![card(), drive()]);

            // The card cools; the drive's rule goes on holding by itself.
            let card_cool = regulator.tick(&at(Some(50.0), Some(75.0)), Step::of_seconds(1.0));
            assert_eq!(card_cool.devices, vec![drive()]);
            assert!(card_cool.emergency);
        }

        /// ADR-0253: a device without a reading neither takes hold
        /// nor keeps its rule holding, and its silence takes nothing over -
        /// no hand-back. A hold earned before a gap is not lost to
        /// it, until the gap is as long as the grace of a lost source.
        #[test]
        fn a_device_without_a_reading_neither_takes_hold_nor_holds_its_rule() {
            let mut regulator = guarded();
            // A minute of silence: the curves decide, nothing is handed back.
            for _ in 0..60 {
                let outcome = regulator.tick(&at(None, None), Step::of_seconds(1.0));
                assert!(!outcome.emergency);
                assert_eq!(outcome.decisions[0].reason, Reason::Curve);
            }
            assert!(!regulator.yielded(), "no hand-back for a device's silence");

            // Five seconds hot, three silent, five hot: ten seconds of heat
            // read, the gap not counted and not starting it again.
            for _ in 0..5 {
                assert!(
                    !regulator
                        .tick(&at(Some(85.0), None), Step::of_seconds(1.0))
                        .emergency
                );
            }
            for _ in 0..3 {
                assert!(
                    !regulator
                        .tick(&at(None, None), Step::of_seconds(1.0))
                        .emergency
                );
            }
            for _ in 0..4 {
                assert!(
                    !regulator
                        .tick(&at(Some(85.0), None), Step::of_seconds(1.0))
                        .emergency
                );
            }
            let held = regulator.tick(&at(Some(85.0), None), Step::of_seconds(1.0));
            assert!(held.emergency, "ten seconds of heat read");

            // The reading drops out: the rule does not hold through it.
            let gap = regulator.tick(&at(None, None), Step::of_seconds(1.0));
            assert!(!gap.emergency, "no reading, no rule holding");
            assert_eq!(gap.devices, Vec::<SensorId>::new());
            assert_eq!(gap.decisions[0].reason, Reason::Curve);
            // Back over its entry, it holds again at once: the hold it had
            // earned was not taken away by one gap.
            let back = regulator.tick(&at(Some(85.0), None), Step::of_seconds(1.0));
            assert!(back.emergency);

            // A silence as long as the grace of a lost source starts it
            // again: what was read before it does not count after it.
            for _ in 0..30 {
                regulator.tick(&at(None, None), Step::of_seconds(1.0));
            }
            for second in 1..10 {
                let outcome = regulator.tick(&at(Some(85.0), None), Step::of_seconds(1.0));
                assert!(!outcome.emergency, "{second} s after the silence");
            }
            assert!(
                regulator
                    .tick(&at(Some(85.0), None), Step::of_seconds(1.0))
                    .emergency
            );
        }

        /// The card at 80 °C, between its exit of 73 and its entry of 83,
        /// with its rule holding.
        fn holding_at_eighty() -> Regulator {
            let mut regulator = guarded();
            for _ in 0..10 {
                regulator.tick(&at(Some(85.0), None), Step::of_seconds(1.0));
            }
            let between = regulator.tick(&at(Some(80.0), None), Step::of_seconds(1.0));
            assert!(between.emergency, "above its exit it holds on");
            regulator
        }

        /// Decided on 2026-11-21: a rule that held before a gap shorter
        /// than the grace of a lost source carries on where it stood. The
        /// card holding at 80 °C - entry 83, exit 73 - loses one reading:
        /// the rule lets go for that pass, as ADR-0253 has it, and the next
        /// 80 °C takes it up again at once, with no new ten seconds; so does
        /// one after 29 seconds of silence. A reading under the exit after
        /// the gap lets it go and starts the hold again.
        #[test]
        fn a_rule_that_held_carries_on_after_a_gap_shorter_than_the_grace() {
            let mut regulator = holding_at_eighty();
            let gap = regulator.tick(&at(None, None), Step::of_seconds(1.0));
            assert!(!gap.emergency, "no reading, no rule holding");
            assert_eq!(gap.devices, Vec::<SensorId>::new());
            assert_eq!(gap.decisions[0].reason, Reason::Curve);
            let back = regulator.tick(&at(Some(80.0), None), Step::of_seconds(1.0));
            assert!(back.emergency, "taken up again at once");
            assert_eq!(back.devices, vec![card()]);
            assert_eq!(back.decisions[0].reason, Reason::Emergency);
            assert_eq!(back.decisions[0].duty, Some(Duty::FULL));

            for _ in 0..29 {
                assert!(
                    !regulator
                        .tick(&at(None, None), Step::of_seconds(1.0))
                        .emergency
                );
            }
            assert!(
                regulator
                    .tick(&at(Some(80.0), None), Step::of_seconds(1.0))
                    .emergency,
                "29 seconds are shorter than the grace"
            );

            // Under its exit after the gap: let go, and the hold from nought.
            let mut cooled = holding_at_eighty();
            cooled.tick(&at(None, None), Step::of_seconds(1.0));
            let under = cooled.tick(&at(Some(72.0), None), Step::of_seconds(1.0));
            assert!(!under.emergency, "under its exit it lets go");
            for second in 1..10 {
                let outcome = cooled.tick(&at(Some(85.0), None), Step::of_seconds(1.0));
                assert!(!outcome.emergency, "{second} s over the entry again");
            }
            assert!(
                cooled
                    .tick(&at(Some(85.0), None), Step::of_seconds(1.0))
                    .emergency
            );
        }

        /// After a silence of the full grace of a lost source the rule starts
        /// from nought, also one that held before it: 80 °C, under the
        /// entry, takes it up no more.
        #[test]
        fn a_rule_that_held_starts_from_nought_after_the_full_grace() {
            let mut regulator = holding_at_eighty();
            for _ in 0..30 {
                regulator.tick(&at(None, None), Step::of_seconds(1.0));
            }
            let back = regulator.tick(&at(Some(80.0), None), Step::of_seconds(1.0));
            assert!(!back.emergency, "thirty seconds of silence start it again");
            assert_eq!(back.decisions[0].reason, Reason::Curve);
            for second in 1..10 {
                let outcome = regulator.tick(&at(Some(85.0), None), Step::of_seconds(1.0));
                assert!(!outcome.emergency, "{second} s over the entry");
            }
            assert!(
                regulator
                    .tick(&at(Some(85.0), None), Step::of_seconds(1.0))
                    .emergency
            );
        }

        /// Decided on 2026-11-21: a rule that held stands through a gap in
        /// its reading, so that its emergency is said until it really lets
        /// go. In the gap it is not in force - the control on its curve, the
        /// rule not in `devices` - and it is named in `standing`; the drive
        /// beside it, which never held, is not. Back at or above its exit it
        /// is in force and no longer standing; under its exit after the gap,
        /// or after a silence of the full grace of a lost source, it is
        /// neither, and a gap after that has nothing standing.
        #[test]
        fn a_rule_that_held_stands_through_a_gap_until_it_really_lets_go() {
            let mut regulator = holding_at_eighty();
            let gap = regulator.tick(&at(None, None), Step::of_seconds(1.0));
            assert!(!gap.emergency, "not in force for the pass");
            assert_eq!(gap.devices, Vec::<SensorId>::new());
            assert_eq!(gap.decisions[0].reason, Reason::Curve);
            assert_eq!(gap.standing, vec![card()], "the card stands, the drive not");
            let back = regulator.tick(&at(Some(80.0), None), Step::of_seconds(1.0));
            assert_eq!(back.devices, vec![card()]);
            assert_eq!(back.standing, Vec::<SensorId>::new(), "in force again");

            // Under its exit after a gap: it lets go, and stands no more.
            let second_gap = regulator.tick(&at(None, None), Step::of_seconds(1.0));
            assert_eq!(second_gap.standing, vec![card()]);
            let under = regulator.tick(&at(Some(72.0), None), Step::of_seconds(1.0));
            assert_eq!(under.devices, Vec::<SensorId>::new());
            assert_eq!(
                under.standing,
                Vec::<SensorId>::new(),
                "let go under its exit"
            );
            let after = regulator.tick(&at(None, None), Step::of_seconds(1.0));
            assert_eq!(
                after.standing,
                Vec::<SensorId>::new(),
                "nothing held before"
            );

            // Twenty-nine seconds of silence it stands, at thirty it is gone.
            let mut silent = holding_at_eighty();
            for second in 1..30 {
                let outcome = silent.tick(&at(None, None), Step::of_seconds(1.0));
                assert_eq!(outcome.standing, vec![card()], "{second} s of silence");
            }
            let thirtieth = silent.tick(&at(None, None), Step::of_seconds(1.0));
            assert_eq!(
                thirtieth.standing,
                Vec::<SensorId>::new(),
                "the silence reached the grace"
            );
            assert_eq!(thirtieth.devices, Vec::<SensorId>::new());
        }

        /// A card's own fan goes back to its driver under a device's rule, as
        /// under the processor's (ADR-0041), and is started with its kick
        /// once the rule lets go; a board's fan runs at full and steps down.
        #[test]
        fn a_card_s_own_fan_goes_back_to_its_driver_under_a_device_s_rule() {
            let (mut regulator, ..) = a_fan_and_a_card();
            regulator.set_device_rules(vec![DeviceRule {
                hold_s: 0.0,
                ..card_rule()
            }]);
            let _ = regulator.tick(&at(Some(50.0), None), Step::of_seconds(1.0));
            let _ = regulator.tick(&at(Some(50.0), None), Step::of_seconds(1.0));

            let hot = regulator.tick(&at(Some(90.0), None), Step::of_seconds(1.0));
            assert!(hot.emergency);
            assert_eq!(
                duties_of(&hot),
                [(Some(100.0), Reason::Emergency), (None, Reason::Emergency)],
                "the fan at full, the card's fan with its driver"
            );

            let cool = regulator.tick(&at(Some(50.0), None), Step::of_seconds(1.0));
            assert!(!cool.emergency);
            assert_eq!(
                duties_of(&cool),
                [(Some(90.0), Reason::Curve), (Some(60.0), Reason::Curve)],
                "ten points down from full; the card kicked to its start"
            );
        }

        /// The processor's rule is as it was beside the devices' rules: its
        /// state is its own, its silent source still hands every control
        /// back after the grace time - and a device's rule in force takes
        /// them back to full over that hand-back, as the processor's own
        /// rule does.
        #[test]
        fn the_processor_s_rule_is_as_it_was_beside_the_devices_rules() {
            let mut regulator = behind_the_processor();
            regulator.set_device_rules(vec![DeviceRule {
                hold_s: 0.0,
                ..card_rule()
            }]);
            let mut readings = at(Some(90.0), None);
            readings.set(
                SensorId::new("cpu/0/temp/package").expect("id"),
                SensorValue::valid(50.0),
            );
            let card_hot = regulator.tick(&readings, Step::of_seconds(1.0));
            assert!(card_hot.emergency);
            assert_eq!(card_hot.emergency_state, EmergencyState::Armed);
            assert!(
                !regulator.emergency_active(),
                "the processor's is not in force"
            );

            // The processor's source goes quiet for the grace time while the
            // card cools: every control back to its firmware, as before.
            for _ in 0..30 {
                regulator.tick(&at(Some(50.0), None), Step::of_seconds(1.0));
            }
            assert!(regulator.yielded());
            let yielded = regulator.tick(&at(Some(50.0), None), Step::of_seconds(1.0));
            assert_eq!(yielded.emergency_state, EmergencyState::SourceLost);
            assert_eq!(yielded.decisions[0].reason, Reason::SourceLost);

            // The card at its limit again: full, over the hand-back.
            let over = regulator.tick(&at(Some(90.0), None), Step::of_seconds(1.0));
            assert_eq!(over.decisions[0].reason, Reason::Emergency);
            assert_eq!(over.decisions[0].duty, Some(Duty::FULL));
        }

        /// A loop built afresh carries the devices' rules on as they stand
        /// (`carry_emergency_from`), and new thresholds for a source keep
        /// its hold (`set_device_rules`).
        #[test]
        fn a_new_loop_carries_the_device_rules_on() {
            let mut old = guarded();
            for _ in 0..10 {
                old.tick(&at(Some(85.0), None), Step::of_seconds(1.0));
            }
            assert_eq!(old.devices_holding(), vec![card()]);

            let mut new = regulator(ControlParameters::default());
            new.carry_emergency_from(&old);
            let first = new.tick(&at(Some(78.0), None), Step::of_seconds(1.0));
            assert!(first.emergency, "still above the card's exit");

            // Five seconds counted, then the thresholds of the drive move up
            // and the card's stay: the card's count goes on.
            let mut counting = guarded();
            for _ in 0..5 {
                counting.tick(&at(Some(85.0), None), Step::of_seconds(1.0));
            }
            counting.set_device_rules(vec![
                card_rule(),
                DeviceRule {
                    enter_celsius: 80.0,
                    exit_celsius: 70.0,
                    ..drive_rule()
                },
            ]);
            for _ in 0..4 {
                assert!(
                    !counting
                        .tick(&at(Some(85.0), None), Step::of_seconds(1.0))
                        .emergency
                );
            }
            assert!(
                counting
                    .tick(&at(Some(85.0), None), Step::of_seconds(1.0))
                    .emergency
            );
            // A rule taken away takes what it held with it.
            counting.set_device_rules(vec![drive_rule()]);
            assert!(
                !counting
                    .tick(&at(Some(85.0), None), Step::of_seconds(1.0))
                    .emergency
            );
        }
    }
}
