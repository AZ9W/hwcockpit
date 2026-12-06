// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Turning a sensor reading into a duty.
//!
//! A curve is the rule a fan follows. It has no state of its own beyond what
//! hysteresis needs, it touches no hardware, and it is the piece a user edits
//! most - so it is kept small enough to reason about.
//!
//! # Status
//!
//! All seven kinds: Flat (F-014), Linear (F-010), Graph (F-011), Mix
//! (F-012), Trigger (F-013), Sync (F-015) and Auto (F-016). Mix is here
//! because without it a fan cannot follow whichever of the processor and the
//! graphics card is hotter, and a machine with one fan and two heat sources
//! is the normal case, not an edge one.
//!
//! Response time from F-010 is not here: it needs a time base, which the loop
//! has and a curve does not, so it lives one level up as an asymmetric rate
//! limit.
//!
//! # Three of them remember, and they remember different things
//!
//! Most curves are a function of a reading. Three are not: a trigger
//! remembers which of its two duties it last had, a sync reads what another
//! control was just given, and an auto curve remembers the duty it has worked
//! its way to. Each keeps that in its [`CurveState`], and each says in its
//! own documentation what it does on the very first look, when there is
//! nothing to remember yet.
//!
//! # Time is handed in, not read
//!
//! The hold of a trigger curve is in seconds, counted from the [`Step`] each
//! evaluation is given (ADR-0060). A curve reads no clock - that is what makes
//! an hour of operation testable in a millisecond - so whoever drives it says
//! how much time has passed. It used to be a number of cycles, and the same
//! hold lasted a different time on every machine.
//!
//! # A curve without an input produces nothing
//!
//! [`Curve::evaluate`] returns `None` when its sensor has no valid reading.
//! That is not a failure to paper over with a plausible number - the caller
//! has to decide what a fan does when nobody can say how warm anything is, and
//! it can only decide that if it is told.

use crate::backend::Readings;
use crate::model::{ControlId, Driving, Duty, Percent, SensorId, SensorValue, Step};
use crate::regulation::Output;

/// One point of a graph curve.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    /// Temperature in degrees Celsius.
    pub celsius: f32,
    /// Duty at that temperature - or the speed, where the assignment reads
    /// the curve in rpm (F-017).
    pub percent: f32,
}

/// The points of a graph curve, coldest first (F-011).
///
/// Built only by [`Curve::graph`], which sorts them: interpolation assumes the
/// order, and while the points were a field anybody could fill, a graph could
/// be built out of order and answer from the wrong stretch. Outside this
/// module they can be read, not made:
///
/// ```compile_fail
/// use hwcockpit_engine::curve::{Point, Points};
///
/// let _ = Points(vec![Point { celsius: 70.0, percent: 100.0 }]);
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Points(Vec<Point>);

impl Points {
    /// The points, coldest first.
    #[must_use]
    pub fn as_slice(&self) -> &[Point] {
        &self.0
    }
}

/// What a curve worked out, in the unit its assignment reads it in (F-017).
///
/// A percentage - or, in rpm mode, a speed of a few thousand. The curve does
/// not know which: its numbers are the same whichever way they are meant,
/// and the unit belongs to the assignment, whose [`Output`] also holds the
/// measurements a speed needs to become a duty. So the number is handed out
/// as neither. It cannot be computed with or written to a fan, and the one
/// way to a percentage is [`Output::read`], which is the one place a speed
/// becomes a duty:
///
/// ```compile_fail
/// use hwcockpit_engine::curve::CurveValue;
/// use hwcockpit_engine::model::Percent;
///
/// // An offset applies to a percentage, and this is not one yet.
/// fn shifted(value: CurveValue, offset: Percent) -> Percent {
///     value + offset
/// }
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurveValue(f32);

impl CurveValue {
    /// Whether the curve worked out a number at all: an auto curve without
    /// limits answers one that is not.
    #[must_use]
    pub fn is_finite(self) -> bool {
        self.0.is_finite()
    }

    /// The number as it stands, for [`Output::read`] alone.
    pub(crate) fn number(self) -> f32 {
        self.0
    }
}

/// How several curves are combined into one (F-012).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mix {
    /// The highest of its inputs.
    ///
    /// The one that matters for cooling: a fan shared between a processor and
    /// a graphics card has to answer to whichever is hotter, and anything else
    /// lets one of them cook while the other looks fine.
    Max,
    /// The lowest of its inputs.
    Min,
    /// The mean of its inputs.
    Average,
    /// The inputs added together.
    Sum,
    /// The first input less all the others.
    Subtract,
}

/// How a sync curve shifts the duty it follows (F-015).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SyncOffset {
    /// Percentage points added, and negative to subtract: 40 % and 5 is 45 %.
    Absolute(f32),
    /// A factor: 40 % at 0.9 is 36 %.
    ///
    /// The useful one when two fans of different sizes should sound alike -
    /// the quieter one runs at a share of the other rather than a fixed
    /// distance from it.
    Proportional(f32),
}

/// How a control decides its duty.
#[derive(Debug, Clone, PartialEq)]
pub enum Curve {
    /// A fixed duty, whatever the sensors say (F-014).
    Flat {
        /// The duty to hold.
        percent: f32,
    },
    /// A straight line between two temperatures (F-010).
    Linear {
        /// Sensor this curve follows.
        source: SensorId,
        /// Temperature at or below which the duty is `min_percent`.
        min_celsius: f32,
        /// Temperature at or above which the duty is `max_percent`.
        max_celsius: f32,
        /// Duty at the cold end.
        min_percent: f32,
        /// Duty at the warm end.
        max_percent: f32,
        /// How far the temperature must move before the duty follows.
        hysteresis: f32,
        /// Whether hysteresis is skipped once the input is past either end.
        ///
        /// F-018; see the note on the graph variant.
        free_at_ends: bool,
    },
    /// Freely placed points with straight lines between them (F-011).
    ///
    /// Built with [`Curve::graph`], the one way to its [`Points`].
    Graph {
        /// Sensor this curve follows.
        source: SensorId,
        /// Points, coldest first.
        points: Points,
        /// How far the temperature must move before the duty follows.
        hysteresis: f32,
        /// Whether hysteresis is skipped once the input is past either end.
        ///
        /// F-018. Beyond the ends the output cannot move anyway, so holding
        /// the input back only delays reaching nought or full - which at the
        /// warm end is the delay that matters most.
        free_at_ends: bool,
    },
    /// Two duties with a gap between them (F-013).
    ///
    /// Below the idle temperature it asks for the idle duty, above the load
    /// temperature for the load duty, and in between it keeps whichever it
    /// last had. The gap is the hysteresis - there is no second one.
    Trigger {
        /// Sensor this curve follows.
        source: SensorId,
        /// At or below this temperature the curve asks for `idle_percent`.
        idle_celsius: f32,
        /// At or above this temperature it asks for `load_percent`.
        load_celsius: f32,
        /// The quiet duty.
        idle_percent: f32,
        /// The duty under load.
        load_percent: f32,
        /// How long the load state is kept before it may fall back, in
        /// seconds.
        ///
        /// It holds the fall and never the rise: delaying a fan that should
        /// speed up is the one thing a hold time must not do. Falling waits,
        /// so that a temperature sitting on the threshold does not switch the
        /// fan back and forth every second.
        hold_s: f32,
    },
    /// Works the duty towards a temperature rather than reading one off
    /// (F-016).
    ///
    /// A small control loop inside a curve: too warm and the duty goes up by
    /// a step, too cool and it comes down by one, and inside the dead band
    /// nothing moves. It is the kind to reach for when the right duty is not
    /// known but the right temperature is - a water loop held at 35 degrees,
    /// whatever the pump and the room are doing that day.
    ///
    /// **It has no answer for a single temperature**, which is what makes it
    /// different from every kind above: ask it what it does at 50 degrees and
    /// the honest reply is "that depends on how long it has been there".
    Auto {
        /// Sensor this curve holds.
        source: SensorId,
        /// The temperature it works towards.
        target_celsius: f32,
        /// How far from the target nothing is done, in kelvin.
        ///
        /// Without it the duty would move every cycle, chasing the last
        /// tenth of a degree, and the fan would never be still.
        deadband: f32,
        /// How far the duty moves per cycle when it does move.
        step_per_s: f32,
        /// The quietest this curve will ask for.
        min_percent: f32,
        /// The loudest.
        max_percent: f32,
    },
    /// Follows what another control is doing (F-015).
    ///
    /// The duty of the other control as the loop decided it this cycle -
    /// after its own minimum, its steps and its start and stop, because that
    /// is what its fan is actually running at. Following the curve behind it
    /// instead would follow something nobody can see.
    Sync {
        /// The control to follow.
        source: ControlId,
        /// How its duty is shifted on the way.
        offset: SyncOffset,
    },
    /// Several curves combined (F-012).
    Mix {
        /// How they are combined.
        operation: Mix,
        /// The curves being combined, in order - which `Subtract` depends on.
        inputs: Vec<Curve>,
    },
}

/// What a curve has to remember between cycles.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CurveState {
    /// The temperature the current duty was computed from.
    ///
    /// Hysteresis works on this rather than on the duty: holding the input
    /// steady keeps the output steady everywhere, including on a graph's flat
    /// stretches, where holding the output would let the input drift far
    /// before anything moved.
    held_celsius: Option<f32>,
    /// One state per input of a mix, in the same order.
    children: Vec<CurveState>,
    /// Whether a trigger curve is at its load duty.
    ///
    /// `None` until it has seen a reading. What it decides then is the
    /// conservative answer rather than a guess - see [`trigger`].
    triggered: Option<bool>,
    /// Seconds since a trigger curve last changed state.
    since_s: f32,
    /// The duty an auto curve has worked its way to.
    ///
    /// `None` until it has seen a reading; what it starts from then is read
    /// off the machine rather than guessed - see [`towards`].
    held_percent: Option<f32>,
}

impl Curve {
    /// A graph curve with its points put in order.
    ///
    /// Sorting here rather than trusting the caller means interpolation can
    /// assume order, and a configuration file with points in any sequence
    /// still behaves. The only way to a graph's [`Points`], so no graph is
    /// out of order.
    pub fn graph(
        source: SensorId,
        mut points: Vec<Point>,
        hysteresis: f32,
        free_at_ends: bool,
    ) -> Self {
        points.sort_by(|a, b| a.celsius.total_cmp(&b.celsius));
        Self::Graph {
            source,
            points: Points(points),
            hysteresis,
            free_at_ends,
        }
    }

    /// Every sensor this curve needs, a mix included.
    ///
    /// The loop uses this to know which readings a control depends on, and
    /// therefore which control is blind when one of them stops answering.
    pub fn sources(&self) -> Vec<&SensorId> {
        match self {
            Self::Flat { .. } | Self::Sync { .. } => Vec::new(),
            Self::Linear { source, .. }
            | Self::Graph { source, .. }
            | Self::Trigger { source, .. }
            | Self::Auto { source, .. } => vec![source],
            Self::Mix { inputs, .. } => inputs.iter().flat_map(Self::sources).collect(),
        }
    }

    /// Every control this curve follows, a mix included (F-015).
    ///
    /// The loop uses this to decide in an order where a control is settled
    /// before anything that follows it, and the planner uses it to refuse a
    /// configuration where two controls follow each other.
    pub fn follows(&self) -> Vec<&ControlId> {
        match self {
            Self::Flat { .. }
            | Self::Linear { .. }
            | Self::Graph { .. }
            | Self::Trigger { .. }
            | Self::Auto { .. } => Vec::new(),
            Self::Sync { source, .. } => vec![source],
            Self::Mix { inputs, .. } => inputs.iter().flat_map(Self::follows).collect(),
        }
    }

    /// Computes the duty for this cycle.
    ///
    /// `None` means the curve has no usable input; see the module notes. For
    /// a sync curve that includes a control nothing has decided yet, which is
    /// the same answer as a sensor that said nothing: there is no duty to
    /// follow, and inventing one would drive a fan from a number nobody
    /// measured.
    pub fn evaluate(
        &self,
        readings: &Readings,
        driving: &Driving,
        elapsed: Step,
        state: &mut CurveState,
    ) -> Option<Duty> {
        self.value(readings, driving, elapsed, state)
            .and_then(|value| Output::Percent.read(value))
            .map(Percent::to_duty)
    }

    /// The same, as the number the curve actually holds.
    ///
    /// A duty is a percentage between nought and a hundred, and in RPM mode
    /// (F-017) a curve holds neither: it holds a speed, which is a few
    /// thousand. Which of the two it is, the assignment says and the curve
    /// does not know, so the value comes out as a [`CurveValue`] and the
    /// assignment's [`Output::read`] decides what it means -
    /// [`evaluate`](Self::evaluate) reads it as a percentage, and the control
    /// loop through a fan's calibration where the assignment says so.
    pub fn value(
        &self,
        readings: &Readings,
        driving: &Driving,
        elapsed: Step,
        state: &mut CurveState,
    ) -> Option<CurveValue> {
        self.answer(readings, driving, elapsed, state)
            .map(CurveValue)
    }

    /// The number behind [`value`](Self::value), for a mix to combine.
    fn answer(
        &self,
        readings: &Readings,
        driving: &Driving,
        elapsed: Step,
        state: &mut CurveState,
    ) -> Option<f32> {
        let percent = match self {
            Self::Flat { percent } => *percent,
            Self::Linear {
                source,
                min_celsius,
                max_celsius,
                min_percent,
                max_percent,
                hysteresis,
                free_at_ends,
            } => {
                let ends = free_at_ends.then_some((*min_celsius, *max_celsius));
                let celsius = held(readings, source, state, *hysteresis, ends)?;
                interpolate(
                    celsius,
                    *min_celsius,
                    *max_celsius,
                    *min_percent,
                    *max_percent,
                )
            }
            Self::Graph {
                source,
                points,
                hysteresis,
                free_at_ends,
            } => {
                let points = points.as_slice();
                let ends = free_at_ends.then(|| ends_of(points)).flatten();
                let celsius = held(readings, source, state, *hysteresis, ends)?;
                on_graph(points, celsius)?
            }
            Self::Trigger {
                source,
                idle_celsius,
                load_celsius,
                idle_percent,
                load_percent,
                hold_s,
            } => {
                let celsius = readings.get(source).and_then(SensorValue::as_valid)?;
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "a temperature in degrees is far inside f32"
                )]
                let celsius = celsius as f32;
                if trigger(
                    celsius,
                    *idle_celsius,
                    *load_celsius,
                    *hold_s,
                    elapsed,
                    state,
                ) {
                    *load_percent
                } else {
                    *idle_percent
                }
            }
            Self::Auto {
                source,
                target_celsius,
                deadband,
                step_per_s,
                min_percent,
                max_percent,
            } => {
                let celsius = readings.get(source).and_then(SensorValue::as_valid)?;
                #[expect(
                    clippy::cast_possible_truncation,
                    reason = "a temperature in degrees is far inside f32"
                )]
                let celsius = celsius as f32;
                towards(
                    celsius,
                    (*target_celsius, *deadband),
                    (*step_per_s, elapsed),
                    (*min_percent, *max_percent),
                    state,
                )
            }
            Self::Sync { source, offset } => {
                let duty = driving.get(source)?.percent();
                match offset {
                    SyncOffset::Absolute(points) => duty + points,
                    SyncOffset::Proportional(factor) => duty * factor,
                }
            }
            Self::Mix { operation, inputs } => {
                mix(*operation, inputs, readings, driving, elapsed, state)?
            }
        };

        Some(percent)
    }

    /// The temperature this curve last acted on, and the sensor it was read
    /// from (ADR-0120) - what `state` holds after a pass through
    /// [`value`](Self::value), read and not changed.
    ///
    /// Only the two kinds whose hysteresis works by holding a temperature
    /// have one, the straight line and the graph: for them this is the
    /// number the duty of the last pass was read off, which is the reading
    /// itself whenever a reading was taken and an older one while the
    /// readings stay inside the band. `None` before the first reading.
    ///
    /// And only with a hysteresis above nought (ADR-0124). Without one the
    /// curve follows every reading and holds nothing a reader could tell
    /// from it; with one, the temperature is named in every pass, also in
    /// the one in which it is the reading - so that the band drawn round it
    /// stands for as long as the curve holds, instead of going whenever a
    /// sensor that reads in whole degrees lands on it.
    ///
    /// Every other kind answers `None`, and each for its own reason:
    ///
    /// - **Trigger:** the gap between its thresholds is a hysteresis, but
    ///   what it keeps is which of its two duties it is at, not a
    ///   temperature - it reads its sensor afresh every pass.
    /// - **Auto:** it holds a duty it has worked its way to, and compares
    ///   every reading with its target.
    /// - **Flat** and **sync:** they read no temperature at all.
    /// - **Mix:** each input holds one of its own, so there is no single
    ///   temperature to name (ADR-0120 leaves the combination out).
    #[must_use]
    pub fn held_temperature<'a>(&'a self, state: &CurveState) -> Option<(&'a SensorId, f32)> {
        match self {
            Self::Linear {
                source, hysteresis, ..
            }
            | Self::Graph {
                source, hysteresis, ..
            } if *hysteresis > 0.0 => state.held_celsius.map(|celsius| (source, celsius)),
            // Without a hysteresis, and every other kind (see above).
            Self::Linear { .. }
            | Self::Graph { .. }
            | Self::Flat { .. }
            | Self::Trigger { .. }
            | Self::Auto { .. }
            | Self::Sync { .. }
            | Self::Mix { .. } => None,
        }
    }
}

/// Works an auto curve's duty towards its target, and says where it is.
///
/// **The first look reads the machine rather than guessing.** A curve that
/// has never run has no duty to continue from, and the two obvious defaults
/// are both wrong: starting at the top means every restart is a few seconds
/// of full fans, starting at the bottom means a hot machine is answered with
/// silence. So the reading decides - above the target it starts at the top,
/// below it at the bottom. That is the direction it would work towards
/// anyway, and it is the one thing here that is measured rather than chosen.
///
/// Everything after that is one step per cycle, and the dead band is what
/// keeps a fan from chasing the last tenth of a degree for ever.
#[expect(
    clippy::disallowed_methods,
    reason = "a rate that is not a number moves nothing, like a negative one; a limit that is not a number gives way to the other, and two are caught just below"
)]
fn towards(
    celsius: f32,
    target: (f32, f32),
    (per_second, elapsed): (f32, Step),
    limits: (f32, f32),
    state: &mut CurveState,
) -> f32 {
    // What this pass is worth of a rate somebody gave in percent per second.
    // Per pass it was a different speed on every machine (ADR-0060).
    let moved = per_second.max(0.0) * elapsed.seconds();
    let (target_celsius, deadband) = target;
    let (min_percent, max_percent) = limits;
    let low = min_percent.min(max_percent);
    let high = min_percent.max(max_percent);
    // `f32::clamp` panics on a bound that is not a number, and both are only
    // when both limits are: no answer then, which the regulator takes for a
    // curve that cannot say.
    if low.is_nan() || high.is_nan() {
        return f32::NAN;
    }

    let Some(held) = state.held_percent else {
        let start = if celsius > target_celsius { high } else { low };
        state.held_percent = Some(start);
        return start;
    };

    let next = if celsius > target_celsius + deadband {
        held + moved
    } else if celsius < target_celsius - deadband {
        held - moved
    } else {
        held
    };

    let next = next.clamp(low, high);
    state.held_percent = Some(next);
    next
}

/// Moves a trigger curve between its two states, and says which it is in.
///
/// Two asymmetries, and both are deliberate:
///
/// **The first look.** Nothing is known about where this machine has been,
/// and a fan controller that has just started must not assume it is cool. So
/// anything above the idle temperature - the gap included - starts at load.
/// The fan may be louder than it needs to be for a few seconds; the other way
/// round it would be quieter than it should be, and nobody would notice.
///
/// **The hold.** It delays falling back to idle and never the rise to load.
/// A hold on the way up would be a fan that was told to cool and waited.
fn trigger(
    celsius: f32,
    idle: f32,
    load: f32,
    hold_s: f32,
    elapsed: Step,
    state: &mut CurveState,
) -> bool {
    state.since_s += elapsed.seconds();

    let Some(at_load) = state.triggered else {
        let starting = celsius > idle;
        state.triggered = Some(starting);
        state.since_s = 0.0;
        return starting;
    };

    let wants_load = if celsius >= load {
        true
    } else if celsius <= idle {
        false
    } else {
        at_load
    };

    if wants_load != at_load && (wants_load || state.since_s >= hold_s) {
        state.triggered = Some(wants_load);
        state.since_s = 0.0;
        return wants_load;
    }
    at_load
}

/// The coldest and warmest point of a graph.
fn ends_of(points: &[Point]) -> Option<(f32, f32)> {
    Some((points.first()?.celsius, points.last()?.celsius))
}

/// Combines the inputs of a mix.
///
/// Each input keeps its own state, because each may have its own hysteresis
/// and its own sensor.
///
/// **All or nothing** (ADR-0080): if one input has no answer, neither has the
/// mix, and the control's error behaviour takes over after its grace period.
/// An input with no reading used to be left out - which kept it from
/// dragging a `Min` down, and let a `Max` of processor and graphics card
/// follow the processor alone once the card's sensor had gone, with the
/// reason still saying "curve" and the error behaviour never reached. The
/// custom sensors had already decided it this way, for the same reason
/// (`custom.rs`).
///
/// Every input is still asked, the missing one included: each carries state,
/// such as a trigger's hold or an auto curve's position, that has to move with
/// the time whether or not this pass has an answer.
fn mix(
    operation: Mix,
    inputs: &[Curve],
    readings: &Readings,
    driving: &Driving,
    elapsed: Step,
    state: &mut CurveState,
) -> Option<f32> {
    state
        .children
        .resize_with(inputs.len(), CurveState::default);

    let answers: Vec<Option<f32>> = inputs
        .iter()
        .zip(&mut state.children)
        // Each input's number in percent, because a mix is always in percent:
        // the configuration gives a mix no mode of its own (`CurveDef::output`
        // in `crates/hwcockpit-config/src/curves.rs`), its check refuses an
        // input in rpm (`MixInputRpm` in `validate.rs` there), and the planner
        // refuses one in a file that arrives unchecked (`built_mix` in
        // `plan.rs`). Not read as duties all the same: that would clamp each
        // input before a `Sum` or a `Subtract`, where only the result is the
        // control loop's to clamp.
        .map(|(curve, child)| curve.answer(readings, driving, elapsed, child))
        .collect();
    let values: Vec<f32> = answers.into_iter().collect::<Option<_>>()?;
    // An input may also say it cannot answer by answering what is not a number
    // - an auto curve without limits does. `f32::max` and `f32::min` pass the
    // other operand through when one is `NaN`, so a `Max` or `Min` would
    // quietly follow the inputs that still answer: all or nothing holds for
    // that kind of silence as well.
    if values.iter().any(|value| !value.is_finite()) {
        return None;
    }

    let first = *values.first()?;
    Some(match operation {
        #[expect(
            clippy::disallowed_methods,
            reason = "every value is finite, held just above"
        )]
        Mix::Max => values.iter().copied().fold(first, f32::max),
        #[expect(
            clippy::disallowed_methods,
            reason = "every value is finite, held just above"
        )]
        Mix::Min => values.iter().copied().fold(first, f32::min),
        #[expect(
            clippy::cast_precision_loss,
            reason = "a mix has a handful of inputs, not millions"
        )]
        Mix::Average => values.iter().sum::<f32>() / values.len() as f32,
        Mix::Sum => values.iter().sum(),
        Mix::Subtract => values
            .iter()
            .skip(1)
            .fold(first, |left, right| left - right),
    })
}

/// Reads a sensor and applies hysteresis to the value.
///
/// `ends` carries the curve's cold and warm ends when hysteresis is to be
/// skipped past them (F-018).
fn held(
    readings: &Readings,
    source: &SensorId,
    state: &mut CurveState,
    hysteresis: f32,
    ends: Option<(f32, f32)>,
) -> Option<f32> {
    // Readings travel as f64 because some sensors need the range; a
    // temperature does not, and every curve computes in f32.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a temperature in Celsius is exact in f32 far beyond any range a chip reports"
    )]
    let celsius = readings.get(source).and_then(SensorValue::as_valid)? as f32;

    if let Some((cold, warm)) = ends
        && (celsius <= cold || celsius >= warm)
    {
        state.held_celsius = Some(celsius);
        return Some(celsius);
    }

    match state.held_celsius {
        // Still within the band, so nothing moves. This is the whole point of
        // hysteresis: a fan that hunts around a threshold is worse than a fan
        // that is half a degree out of date.
        Some(previous) if (celsius - previous).abs() < hysteresis => Some(previous),
        _ => {
            state.held_celsius = Some(celsius);
            Some(celsius)
        }
    }
}

/// A straight line between two points, flat outside them.
fn interpolate(value: f32, from: f32, to: f32, at_from: f32, at_to: f32) -> f32 {
    if value <= from {
        return at_from;
    }
    if value >= to {
        return at_to;
    }
    // `to` is strictly greater than `from` here, so the division is safe.
    let share = (value - from) / (to - from);
    at_from + share * (at_to - at_from)
}

/// Finds a temperature on a graph.
fn on_graph(points: &[Point], celsius: f32) -> Option<f32> {
    let first = points.first()?;
    let last = points.last()?;

    if celsius <= first.celsius {
        return Some(first.percent);
    }
    if celsius >= last.celsius {
        return Some(last.percent);
    }

    let upper = points.iter().position(|point| point.celsius >= celsius)?;
    let right = points.get(upper)?;
    let left = points.get(upper.checked_sub(1)?)?;
    Some(interpolate(
        celsius,
        left.celsius,
        right.celsius,
        left.percent,
        right.percent,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Limits that are not numbers are no answer, and not the panic
    /// `f32::clamp` gives them - on the first look and on every one after.
    #[test]
    fn an_auto_curve_without_limits_answers_nothing_and_does_not_panic() {
        let mut state = CurveState::default();
        let limits = (f32::NAN, f32::NAN);
        let step = (2.0, Step::of_seconds(1.0));
        assert!(towards(60.0, (50.0, 2.0), step, limits, &mut state).is_nan());
        assert!(towards(60.0, (50.0, 2.0), step, limits, &mut state).is_nan());
    }

    fn sensor() -> SensorId {
        SensorId::new("mock/board/temp/1").expect("id")
    }

    fn readings_at(celsius: f64) -> Readings {
        let mut readings = Readings::new();
        readings.set(sensor(), SensorValue::valid(celsius));
        readings
    }

    fn linear_with(hysteresis: f32, free_at_ends: bool) -> Curve {
        Curve::Linear {
            source: sensor(),
            min_celsius: 40.0,
            max_celsius: 80.0,
            min_percent: 20.0,
            max_percent: 100.0,
            hysteresis,
            free_at_ends,
        }
    }

    fn linear() -> Curve {
        linear_with(0.0, false)
    }

    fn trigger_with(hold_s: f32) -> Curve {
        Curve::Trigger {
            source: sensor(),
            idle_celsius: 40.0,
            load_celsius: 60.0,
            idle_percent: 20.0,
            load_percent: 80.0,
            hold_s,
        }
    }

    fn percent(curve: &Curve, celsius: f64, state: &mut CurveState) -> f32 {
        curve
            .evaluate(
                &readings_at(celsius),
                &Driving::new(),
                Step::of_seconds(1.0),
                state,
            )
            .expect("a reading was given")
            .percent()
    }

    /// The gap between the two thresholds is the whole hysteresis: inside it
    /// the curve keeps what it had, and nothing else holds it.
    #[test]
    fn a_trigger_keeps_its_state_between_the_thresholds() {
        let curve = trigger_with(0.0);
        let mut state = CurveState::default();

        // Cold enough to settle at idle, then warmer but still in the gap.
        assert!((percent(&curve, 30.0, &mut state) - 20.0).abs() < 0.001);
        assert!((percent(&curve, 55.0, &mut state) - 20.0).abs() < 0.001);
        // Past the load threshold, and back into the gap: now it stays up.
        assert!((percent(&curve, 61.0, &mut state) - 80.0).abs() < 0.001);
        assert!((percent(&curve, 45.0, &mut state) - 80.0).abs() < 0.001);
        assert!((percent(&curve, 39.0, &mut state) - 20.0).abs() < 0.001);
    }

    /// A service that has just started knows nothing about where the machine
    /// has been. Anything above idle therefore starts at load: too loud for a
    /// few seconds is a mistake somebody hears and forgives, too quiet is one
    /// nobody notices.
    #[test]
    fn a_trigger_starts_at_load_when_it_cannot_know() {
        let curve = trigger_with(0.0);
        let mut warm = CurveState::default();
        assert!((percent(&curve, 50.0, &mut warm) - 80.0).abs() < 0.001);

        let mut cold = CurveState::default();
        assert!((percent(&curve, 40.0, &mut cold) - 20.0).abs() < 0.001);
    }

    /// The hold delays falling back and never the rise. A fan that was told
    /// to cool and waited would be the one failure a hold time must not have.
    #[test]
    fn a_trigger_rises_at_once_and_falls_only_after_its_hold() {
        let curve = trigger_with(3.0);
        let mut state = CurveState::default();

        assert!((percent(&curve, 30.0, &mut state) - 20.0).abs() < 0.001);
        // Rising: immediate, hold or no hold.
        assert!((percent(&curve, 70.0, &mut state) - 80.0).abs() < 0.001);

        // Falling: three cycles at load before it may let go.
        assert!((percent(&curve, 30.0, &mut state) - 80.0).abs() < 0.001);
        assert!((percent(&curve, 30.0, &mut state) - 80.0).abs() < 0.001);
        assert!((percent(&curve, 30.0, &mut state) - 20.0).abs() < 0.001);
    }

    fn auto_with(step: f32) -> Curve {
        Curve::Auto {
            source: sensor(),
            target_celsius: 50.0,
            deadband: 2.0,
            step_per_s: step,
            min_percent: 20.0,
            max_percent: 100.0,
        }
    }

    /// The first look is read off the machine: above the target it starts at
    /// the top, below it at the bottom. Neither is a guess, and neither
    /// leaves a hot machine quiet or a cool one loud.
    #[test]
    fn an_auto_curve_starts_where_the_reading_points() {
        let curve = auto_with(5.0);

        let mut warm = CurveState::default();
        assert!((percent(&curve, 70.0, &mut warm) - 100.0).abs() < 0.001);

        let mut cool = CurveState::default();
        assert!((percent(&curve, 30.0, &mut cool) - 20.0).abs() < 0.001);
    }

    /// One step per cycle, and no further than the limits it was given.
    #[test]
    fn an_auto_curve_works_its_way_towards_the_target() {
        let curve = auto_with(5.0);
        let mut state = CurveState::default();

        // Cool at first, so it starts quiet.
        assert!((percent(&curve, 30.0, &mut state) - 20.0).abs() < 0.001);
        // Now too warm: up a step per cycle.
        assert!((percent(&curve, 60.0, &mut state) - 25.0).abs() < 0.001);
        assert!((percent(&curve, 60.0, &mut state) - 30.0).abs() < 0.001);

        // And it never goes past its limits, however long it is too warm.
        for _ in 0..100 {
            percent(&curve, 60.0, &mut state);
        }
        assert!((percent(&curve, 60.0, &mut state) - 100.0).abs() < 0.001);

        // Cool again: down the same way, and not below the floor.
        for _ in 0..100 {
            percent(&curve, 30.0, &mut state);
        }
        assert!((percent(&curve, 30.0, &mut state) - 20.0).abs() < 0.001);
    }

    /// Inside the dead band nothing moves. Without it the duty would chase
    /// the last tenth of a degree and the fan would never be still.
    #[test]
    fn an_auto_curve_holds_still_inside_its_dead_band() {
        let curve = auto_with(5.0);
        let mut state = CurveState::default();

        assert!((percent(&curve, 30.0, &mut state) - 20.0).abs() < 0.001);
        assert!((percent(&curve, 60.0, &mut state) - 25.0).abs() < 0.001);

        // Target 50, dead band 2: anything from 48 to 52 is close enough.
        for celsius in [48.0, 50.0, 52.0, 51.5] {
            assert!(
                (percent(&curve, celsius, &mut state) - 25.0).abs() < 0.001,
                "{celsius} degrees moved it"
            );
        }
    }

    /// Asked what it does at one temperature, an auto curve has no answer -
    /// that depends on how long it has been there. The editor draws no line
    /// for it, and this is the reason.
    #[test]
    fn an_auto_curve_without_a_reading_answers_nothing() {
        let mut state = CurveState::default();
        assert_eq!(
            auto_with(5.0).evaluate(
                &Readings::new(),
                &Driving::new(),
                Step::of_seconds(1.0),
                &mut state
            ),
            None
        );
    }

    #[test]
    fn a_sync_curve_follows_what_that_control_was_given() {
        let control = ControlId::new("mock/board/control/1").expect("id");
        let mut driving = Driving::new();
        driving.set(control.clone(), Duty::new(40.0));

        let plus = Curve::Sync {
            source: control.clone(),
            offset: SyncOffset::Absolute(5.0),
        };
        let share = Curve::Sync {
            source: control.clone(),
            offset: SyncOffset::Proportional(0.5),
        };

        let mut state = CurveState::default();
        assert_eq!(
            plus.evaluate(
                &Readings::new(),
                &driving,
                Step::of_seconds(1.0),
                &mut state
            ),
            Some(Duty::new(45.0))
        );
        assert_eq!(
            share.evaluate(
                &Readings::new(),
                &driving,
                Step::of_seconds(1.0),
                &mut state
            ),
            Some(Duty::new(20.0))
        );
    }

    /// A control nothing has decided is not a control at nought: there is no
    /// duty to follow, and the caller has to be told so rather than handed a
    /// number.
    #[test]
    fn a_sync_curve_with_nothing_to_follow_answers_nothing() {
        let curve = Curve::Sync {
            source: ControlId::new("mock/board/control/9").expect("id"),
            offset: SyncOffset::Absolute(0.0),
        };
        let mut state = CurveState::default();
        assert_eq!(
            curve.evaluate(
                &Readings::new(),
                &Driving::new(),
                Step::of_seconds(1.0),
                &mut state
            ),
            None
        );
    }

    #[test]
    fn a_flat_curve_needs_no_sensor_at_all() {
        let curve = Curve::Flat { percent: 42.0 };
        assert_eq!(curve.sources(), [] as [&SensorId; 0]);
        let mut state = CurveState::default();
        let duty = curve
            .evaluate(
                &Readings::new(),
                &Driving::new(),
                Step::of_seconds(1.0),
                &mut state,
            )
            .expect("a flat curve always answers");
        assert!((duty.percent() - 42.0).abs() < 0.001);
    }

    #[test]
    fn a_linear_curve_is_flat_outside_its_ends() {
        let curve = linear();
        for (celsius, expected) in [
            (20.0, 20.0),
            (40.0, 20.0),
            (60.0, 60.0),
            (80.0, 100.0),
            (95.0, 100.0),
        ] {
            let mut state = CurveState::default();
            let duty = curve
                .evaluate(
                    &readings_at(celsius),
                    &Driving::new(),
                    Step::of_seconds(1.0),
                    &mut state,
                )
                .expect("reading present");
            assert!(
                (duty.percent() - expected).abs() < 0.001,
                "{celsius} C gave {} %, expected {expected} %",
                duty.percent()
            );
        }
    }

    /// A mix of two sensors, one of which has gone (ADR-0080). It does not
    /// follow the other alone: it has no answer, which is what lets the
    /// control's error behaviour take over.
    #[test]
    fn a_mix_with_a_blind_input_answers_nothing() {
        let other = SensorId::new("mock/board/temp/2").expect("id");
        let second = Curve::Linear {
            source: other.clone(),
            min_celsius: 40.0,
            max_celsius: 80.0,
            min_percent: 0.0,
            max_percent: 100.0,
            hysteresis: 0.0,
            free_at_ends: false,
        };
        let curve = Curve::Mix {
            operation: Mix::Max,
            inputs: vec![linear(), second],
        };
        let mut state = CurveState::default();

        let mut both = readings_at(60.0);
        both.set(other.clone(), SensorValue::valid(70.0));
        let answer = curve.evaluate(&both, &Driving::new(), Step::of_seconds(1.0), &mut state);
        assert!(answer.is_some_and(|duty| (duty.percent() - 75.0).abs() < 0.01));

        let mut one_gone = readings_at(60.0);
        one_gone.set(other, SensorValue::unavailable());
        let answer = curve.evaluate(
            &one_gone,
            &Driving::new(),
            Step::of_seconds(1.0),
            &mut state,
        );
        assert_eq!(answer, None, "not the processor's 50 % alone");
    }

    /// An input that answers what is not a number - an auto curve without
    /// limits - is as blind as one without a reading, whichever operation the
    /// mix has and wherever the input stands in it.
    #[test]
    fn a_mix_with_an_input_that_answers_no_number_answers_nothing() {
        let blind = Curve::Auto {
            source: sensor(),
            target_celsius: 50.0,
            deadband: 2.0,
            step_per_s: 5.0,
            min_percent: f32::NAN,
            max_percent: f32::NAN,
        };
        let steady = Curve::Flat { percent: 30.0 };
        for operation in [Mix::Max, Mix::Min, Mix::Average, Mix::Sum, Mix::Subtract] {
            for inputs in [
                vec![blind.clone(), steady.clone()],
                vec![steady.clone(), blind.clone()],
            ] {
                let curve = Curve::Mix { operation, inputs };
                let mut state = CurveState::default();
                let answer = curve.value(
                    &readings_at(60.0),
                    &Driving::new(),
                    Step::of_seconds(1.0),
                    &mut state,
                );
                assert_eq!(
                    answer, None,
                    "{operation:?} followed the input that answers"
                );
            }
        }
    }

    #[test]
    fn a_curve_without_a_reading_answers_nothing() {
        // The caller has to decide what a fan does when nobody can say how
        // warm anything is. It can only decide that if it is told.
        let curve = linear();
        let mut state = CurveState::default();
        assert_eq!(
            curve.evaluate(
                &Readings::new(),
                &Driving::new(),
                Step::of_seconds(1.0),
                &mut state
            ),
            None
        );

        let mut readings = Readings::new();
        readings.set(sensor(), SensorValue::unavailable());
        assert_eq!(
            curve.evaluate(
                &readings,
                &Driving::new(),
                Step::of_seconds(1.0),
                &mut state
            ),
            None
        );
    }

    #[test]
    fn hysteresis_holds_the_output_until_the_input_really_moves() {
        let curve = linear_with(3.0, false);
        let mut state = CurveState::default();

        let first = curve
            .evaluate(
                &readings_at(60.0),
                &Driving::new(),
                Step::of_seconds(1.0),
                &mut state,
            )
            .expect("first");
        // Two degrees is inside the band: the fan must not chase it.
        let jitter = curve
            .evaluate(
                &readings_at(62.0),
                &Driving::new(),
                Step::of_seconds(1.0),
                &mut state,
            )
            .expect("jitter");
        assert_eq!(first, jitter);

        // Four degrees is a real change.
        let moved = curve
            .evaluate(
                &readings_at(64.0),
                &Driving::new(),
                Step::of_seconds(1.0),
                &mut state,
            )
            .expect("moved");
        assert!(moved.percent() > first.percent(), "{moved:?} vs {first:?}");
    }

    /// What the curve holds is handed out as it stands (ADR-0120): the
    /// reading it last took, for as long as the readings stay inside the
    /// band, and the new one once a reading has left it.
    #[test]
    fn a_curve_without_hysteresis_holds_no_temperature_to_name() {
        // ADR-0124: it follows every reading, so there is no band and
        // nothing held apart from what its sensor says.
        let curve = linear_with(0.0, false);
        let mut state = CurveState::default();
        percent(&curve, 60.0, &mut state);
        assert_eq!(curve.held_temperature(&state), None);

        let holding = linear_with(4.0, false);
        let mut held = CurveState::default();
        percent(&holding, 60.0, &mut held);
        assert_eq!(
            holding.held_temperature(&held),
            Some((&sensor(), 60.0)),
            "with a hysteresis the reading it took is named, though it is the reading"
        );
    }

    #[test]
    fn the_held_temperature_stays_inside_the_band_and_moves_once_a_reading_leaves_it() {
        let curve = linear_with(3.0, false);
        let mut state = CurveState::default();
        assert_eq!(
            curve.held_temperature(&state),
            None,
            "nothing is held before the first reading"
        );

        percent(&curve, 60.0, &mut state);
        assert_eq!(curve.held_temperature(&state), Some((&sensor(), 60.0)));

        // Two degrees either way is inside the band.
        percent(&curve, 62.0, &mut state);
        assert_eq!(curve.held_temperature(&state), Some((&sensor(), 60.0)));
        percent(&curve, 58.5, &mut state);
        assert_eq!(curve.held_temperature(&state), Some((&sensor(), 60.0)));

        // Three is not: the band is open at its edges.
        percent(&curve, 63.0, &mut state);
        assert_eq!(curve.held_temperature(&state), Some((&sensor(), 63.0)));

        // A pass without a reading changes nothing about what is held.
        assert_eq!(
            curve.evaluate(
                &Readings::new(),
                &Driving::new(),
                Step::of_seconds(1.0),
                &mut state
            ),
            None
        );
        assert_eq!(curve.held_temperature(&state), Some((&sensor(), 63.0)));
    }

    /// A graph holds its temperature the way a straight line does, and past
    /// its ends it holds the reading itself where hysteresis is skipped there
    /// (F-018).
    #[test]
    fn a_graph_holds_a_temperature_as_a_line_does() {
        let points = vec![
            Point {
                celsius: 40.0,
                percent: 20.0,
            },
            Point {
                celsius: 80.0,
                percent: 100.0,
            },
        ];
        let curve = Curve::graph(sensor(), points, 4.0, true);
        let mut state = CurveState::default();

        percent(&curve, 50.0, &mut state);
        percent(&curve, 53.0, &mut state);
        assert_eq!(curve.held_temperature(&state), Some((&sensor(), 50.0)));

        percent(&curve, 81.0, &mut state);
        assert_eq!(curve.held_temperature(&state), Some((&sensor(), 81.0)));
        percent(&curve, 82.0, &mut state);
        assert_eq!(
            curve.held_temperature(&state),
            Some((&sensor(), 82.0)),
            "past the end every reading is taken"
        );
    }

    /// A combination holds one temperature per input and names none
    /// (ADR-0120), although its inputs do hold theirs.
    #[test]
    fn a_mix_names_no_held_temperature() {
        let curve = Curve::Mix {
            operation: Mix::Max,
            inputs: vec![linear_with(3.0, false), linear_with(5.0, false)],
        };
        let mut state = CurveState::default();
        percent(&curve, 60.0, &mut state);
        percent(&curve, 62.0, &mut state);

        assert_eq!(curve.held_temperature(&state), None);
        let Curve::Mix { inputs, .. } = &curve else {
            panic!("mix");
        };
        assert_eq!(
            inputs[0].held_temperature(&state.children[0]),
            Some((&sensor(), 60.0)),
            "the input itself holds one"
        );
    }

    /// The kinds that do not work by holding a temperature name none: a
    /// trigger keeps a state, an auto curve a duty, and a flat or a sync
    /// curve reads no temperature.
    #[test]
    fn the_kinds_that_hold_no_temperature_name_none() {
        let other = ControlId::new("mock/board/control/1").expect("id");
        let mut driving = Driving::new();
        driving.set(other.clone(), Duty::new(40.0));
        let curves = [
            trigger_with(0.0),
            auto_with(5.0),
            Curve::Flat { percent: 50.0 },
            Curve::Sync {
                source: other,
                offset: SyncOffset::Absolute(0.0),
            },
        ];
        for curve in curves {
            let mut state = CurveState::default();
            for celsius in [50.0, 51.0] {
                curve
                    .evaluate(
                        &readings_at(celsius),
                        &driving,
                        Step::of_seconds(1.0),
                        &mut state,
                    )
                    .expect("an answer");
            }
            assert_eq!(curve.held_temperature(&state), None, "{curve:?}");
        }
    }

    #[test]
    fn hysteresis_does_not_delay_the_warm_end_when_that_is_switched_off() {
        // F-018. Past the end the output cannot move anyway, so holding the
        // input back only postpones full speed - at the one moment it matters.
        let curve = linear_with(5.0, true);
        let mut state = CurveState::default();

        curve
            .evaluate(
                &readings_at(60.0),
                &Driving::new(),
                Step::of_seconds(1.0),
                &mut state,
            )
            .expect("warm");
        let at_end = curve
            .evaluate(
                &readings_at(85.0),
                &Driving::new(),
                Step::of_seconds(1.0),
                &mut state,
            )
            .expect("end");
        assert!((at_end.percent() - 100.0).abs() < 0.001, "{at_end:?}");

        // With the option off the same jump is held back by the band.
        let cautious = linear_with(5.0, false);
        let mut state = CurveState::default();
        cautious
            .evaluate(
                &readings_at(60.0),
                &Driving::new(),
                Step::of_seconds(1.0),
                &mut state,
            )
            .expect("warm");
        let held_back = cautious
            .evaluate(
                &readings_at(63.0),
                &Driving::new(),
                Step::of_seconds(1.0),
                &mut state,
            )
            .expect("held");
        assert!(held_back.percent() < 100.0);
    }

    #[test]
    fn a_graph_interpolates_between_its_points() {
        let curve = Curve::graph(
            sensor(),
            vec![
                Point {
                    celsius: 30.0,
                    percent: 0.0,
                },
                Point {
                    celsius: 70.0,
                    percent: 100.0,
                },
                Point {
                    celsius: 50.0,
                    percent: 50.0,
                },
            ],
            0.0,
            false,
        );

        for (celsius, expected) in [
            (20.0, 0.0),
            (40.0, 25.0),
            (50.0, 50.0),
            (60.0, 75.0),
            (90.0, 100.0),
        ] {
            let mut state = CurveState::default();
            let duty = curve
                .evaluate(
                    &readings_at(celsius),
                    &Driving::new(),
                    Step::of_seconds(1.0),
                    &mut state,
                )
                .expect("reading present");
            assert!(
                (duty.percent() - expected).abs() < 0.001,
                "{celsius} C gave {} %, expected {expected} %",
                duty.percent()
            );
        }
    }

    #[test]
    fn graph_points_are_sorted_whatever_order_they_arrive_in() {
        // A configuration file is edited by hand, and a point dragged in the
        // editor can land anywhere in the list.
        let curve = Curve::graph(
            sensor(),
            vec![
                Point {
                    celsius: 70.0,
                    percent: 100.0,
                },
                Point {
                    celsius: 30.0,
                    percent: 0.0,
                },
            ],
            0.0,
            false,
        );
        let Curve::Graph { points, .. } = &curve else {
            panic!("graph");
        };
        let points = points.as_slice();
        assert!(points[0].celsius < points[1].celsius);
    }

    /// The constructor is the one way to a graph's points, and what
    /// it hands over is coldest first - shuffled points and two at the same
    /// temperature included, which keep the order they arrived in.
    #[test]
    fn a_graph_holds_its_points_coldest_first_however_they_arrive() {
        let point = |celsius: f32, percent: f32| Point { celsius, percent };
        let curve = Curve::graph(
            sensor(),
            vec![
                point(60.0, 70.0),
                point(20.0, 10.0),
                point(80.0, 100.0),
                point(40.0, 30.0),
                point(40.0, 35.0),
            ],
            0.0,
            false,
        );
        let Curve::Graph { points, .. } = &curve else {
            panic!("graph");
        };
        assert_eq!(
            points.as_slice(),
            [
                point(20.0, 10.0),
                point(40.0, 30.0),
                point(40.0, 35.0),
                point(60.0, 70.0),
                point(80.0, 100.0),
            ]
        );
    }

    /// What a curve works out is read in percent by `evaluate`
    /// through the same `Output::read` the control loop uses - the curve
    /// itself makes no duty of it.
    #[test]
    fn evaluate_reads_the_curve_through_its_output_in_percent() {
        let curve = Curve::Flat { percent: 42.0 };
        let mut state = CurveState::default();
        let value = curve
            .value(
                &Readings::new(),
                &Driving::new(),
                Step::of_seconds(1.0),
                &mut state,
            )
            .expect("a flat curve always answers");
        let read = Output::Percent.read(value).expect("percent reads as it is");
        assert_eq!(
            curve.evaluate(
                &Readings::new(),
                &Driving::new(),
                Step::of_seconds(1.0),
                &mut state
            ),
            Some(read.to_duty())
        );
        assert_eq!(read, Percent::new(42.0));
    }

    #[test]
    fn a_graph_with_one_point_is_that_point_everywhere() {
        let curve = Curve::graph(
            sensor(),
            vec![Point {
                celsius: 50.0,
                percent: 33.0,
            }],
            0.0,
            false,
        );
        for celsius in [0.0, 50.0, 100.0] {
            let mut state = CurveState::default();
            let duty = curve
                .evaluate(
                    &readings_at(celsius),
                    &Driving::new(),
                    Step::of_seconds(1.0),
                    &mut state,
                )
                .expect("point");
            assert!((duty.percent() - 33.0).abs() < 0.001, "{celsius} C");
        }
    }

    #[test]
    fn an_empty_graph_answers_nothing_rather_than_zero() {
        // Zero would be a decision to stop the fan, which an unfinished curve
        // has no business making.
        let curve = Curve::graph(sensor(), Vec::new(), 0.0, false);
        let mut state = CurveState::default();
        assert_eq!(
            curve.evaluate(
                &readings_at(50.0),
                &Driving::new(),
                Step::of_seconds(1.0),
                &mut state
            ),
            None
        );
    }
}
