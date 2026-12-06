// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! From the stored configuration to what the loop actually runs.
//!
//! The file names curves by identifier and controls by identifier; the
//! regulator wants curves nested inside one another and controls that exist in
//! this machine. This module is the step between, and it is pure: a
//! configuration and an inventory go in, a plan comes out, and nothing on the
//! way reads a clock or touches hardware.
//!
//! # It never refuses as a whole
//!
//! A configuration that names a fan somebody has since unplugged is not
//! broken - it is a configuration for a machine that changed. So every
//! mismatch becomes a [`Complaint`] beside a plan that drives whatever is
//! left, rather than an error that would leave a machine with no regulation at
//! all (F-046).
//!
//! # A control nobody drives is handed back
//!
//! [`Plan::released`] names the controls this machine has and this plan does
//! not drive. The service needs that list: a control that was following a
//! curve until somebody set it to automatic has to be given back to the board,
//! and silence would leave it holding the last duty it was written (F-006).

use std::collections::BTreeSet;

use hwcockpit_config::{Config, CurveDef, Mode};

use crate::backend::{ControlDescriptor, Inventory};
use crate::calibration::Profile;
use crate::curve::{Curve, Mix, Point, SyncOffset};
use crate::model::{ControlId, Percent, PercentPerSecond, Seconds, SensorId};
use crate::regulation::{Assignment, ControlParameters, OnError, Origin, Output};

/// What the configuration asked for and could not be given.
///
/// Not `Eq`: [`Complaint::RampLifted`] carries the number the file said.
#[derive(Debug, Clone, PartialEq)]
pub enum Complaint {
    /// A profile drives a control this machine does not have.
    ///
    /// Kept in the file rather than dropped: a card that is out today may be
    /// back tomorrow (`data-model.md`, section 1).
    NoSuchControl {
        /// The control the profile named.
        control: String,
    },
    /// A profile names a curve that is not in the configuration.
    NoSuchCurve {
        /// The control that would have followed it.
        control: String,
        /// The curve that is missing.
        curve: String,
    },
    /// A curve could not be built - a mix input missing or in rpm, or a
    /// loop.
    Unresolvable {
        /// The curve that could not be built.
        curve: String,
    },
    /// A curve follows a sensor this machine does not report.
    ///
    /// The control is still driven: what happens when a curve has no reading
    /// is the error behaviour of the control, and that decision belongs to the
    /// regulator, not to this module.
    NoSuchSensor {
        /// The curve that follows it.
        curve: String,
        /// The sensor that is missing.
        sensor: String,
    },
    /// This build may not write to that control (AGENTS.md, rule 2).
    NotWritable {
        /// The control the profile named.
        control: String,
    },
    /// A curve works in rpm and the control it drives is not calibrated.
    ///
    /// A speed only becomes a duty through the measurements of one fan
    /// (F-004, F-017). Without them there is no conversion, and reading the
    /// speed as a percentage instead would send a fan asked for 1200 rpm
    /// straight to full. So the control is handed back to its hardware
    /// instead of driven.
    NotCalibrated {
        /// The curve that works in rpm.
        curve: String,
        /// The control that has no measurements.
        control: String,
    },
    /// A control of a family not yet proven on a machine, with a speed
    /// sensor, that has not been calibrated on this machine (ADR-0173).
    ///
    /// The calibration is the check that the fan follows its output: until it
    /// has passed, the board keeps the output.
    Unchecked {
        /// The control.
        control: String,
    },
    /// A control of a family not yet proven on a machine that its
    /// calibration cannot check - a pump, which is never calibrated
    /// (ADR-0019), or an output with neither a speed sensor of the chip's nor
    /// a paired one -, whose takeover nobody has agreed to on this machine
    /// (ADR-0252).
    ///
    /// Neither the calibration nor the read-back after a write sees a map
    /// that is wrong for such an output, so the board keeps it until somebody
    /// has agreed to its takeover or a proof run has passed on the chip on
    /// this machine, which takes the mark off every output of it.
    Uncheckable {
        /// The control.
        control: String,
    },
    /// A control of a chip behind an EC window whose first takeover on this
    /// machine nobody has agreed to yet (ADR-0173). The board keeps
    /// it until somebody has.
    Unconsented {
        /// The control.
        control: String,
    },
    /// A control of a USB device written on the template's word whose proof
    /// run has not passed on this machine (ADR-0182). The device
    /// keeps it until one has.
    Unproven {
        /// The control.
        control: String,
    },
    /// A curve follows a control that nothing in this plan drives (F-015).
    ///
    /// A sync curve follows the duty another control was given. A control on
    /// hardware automatic is not given one, so there is nothing to follow -
    /// and the fan that was meant to follow it ends up in the behaviour it
    /// has for a curve with no input.
    NotDriven {
        /// The curve that follows it.
        curve: String,
        /// The control it follows.
        control: String,
    },
    /// A ramp slower than [`hwcockpit_config::MIN_STEP_PER_S`], run at that
    /// floor instead (decided 2026-10-09).
    ///
    /// The control is still driven, with the floor in place of the stored
    /// number: a file written before the floor existed asks for a slower ramp
    /// than the service runs, and is not wrong for that - only slower than a
    /// fan may be held up for.
    RampLifted {
        /// The control whose ramp was lifted.
        control: String,
        /// Which ramp: `step_up` or `step_down`, as the file names it.
        ramp: &'static str,
        /// What the file said, in percent per second.
        found: f32,
    },
}

impl std::fmt::Display for Complaint {
    /// One line for a log or a diagnosis, in English like every other message
    /// the service writes.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoSuchControl { control } => {
                write!(formatter, "this machine has no control {control}")
            }
            Self::NoSuchCurve { control, curve } => write!(
                formatter,
                "{control} follows the curve {curve}, which is not in the configuration"
            ),
            Self::Unresolvable { curve } => {
                write!(formatter, "the curve {curve} could not be built")
            }
            Self::NoSuchSensor { curve, sensor } => write!(
                formatter,
                "the curve {curve} follows {sensor}, which this machine does not report"
            ),
            Self::NotWritable { control } => {
                write!(formatter, "this build may not write to {control}")
            }
            Self::NotCalibrated { curve, control } => write!(
                formatter,
                "the curve {curve} works in rpm and {control} has never been measured"
            ),
            Self::Unchecked { control } => write!(
                formatter,
                "{control} belongs to a family not yet proven on a machine and is regulated once \
                 it is calibrated on this machine"
            ),
            Self::Uncheckable { control } => write!(
                formatter,
                "{control} belongs to a family not yet proven on a machine, cannot be checked by a \
                 calibration and is regulated once its takeover is agreed to or a proof run has \
                 passed on its chip on this machine"
            ),
            Self::Unconsented { control } => write!(
                formatter,
                "{control} is behind an EC window and is written once its takeover is agreed to"
            ),
            Self::Unproven { control } => write!(
                formatter,
                "{control} is a USB device's output written on the template's word and is \
                 regulated once a proof run has passed on it on this machine"
            ),
            Self::NotDriven { curve, control } => write!(
                formatter,
                "the curve {curve} follows {control}, which nothing drives"
            ),
            Self::RampLifted {
                control,
                ramp,
                found,
            } => write!(
                formatter,
                "{ramp} of {control} is {found} percent per second and is run at {} instead",
                hwcockpit_config::MIN_STEP_PER_S
            ),
        }
    }
}

/// What the loop should run, and what it could not.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    /// Controls to drive, with the curve and the parameters each follows.
    pub assignments: Vec<Assignment>,
    /// Controls of this machine that this plan does not drive.
    pub released: Vec<ControlId>,
    /// Everything that did not work out, in the order it was found.
    pub complaints: Vec<Complaint>,
}

/// Works out what to run, from a configuration and the machine in front of it.
///
/// Controls appear in the order the inventory reports them, so two runs of the
/// same configuration produce the same plan.
///
/// # Examples
///
/// ```
/// use hwcockpit_config::Config;
/// use hwcockpit_engine::backend::Inventory;
///
/// // Nothing configured, nothing found: nothing to drive.
/// let plan = hwcockpit_engine::plan(&Config::default(), &Inventory::default());
/// assert!(plan.assignments.is_empty());
/// ```
pub fn plan(config: &Config, inventory: &Inventory) -> Plan {
    let mut plan = Plan::default();
    let known: BTreeSet<&str> = inventory
        .sensors
        .iter()
        .map(|sensor| sensor.id.as_str())
        .collect();

    let profile = config.active();
    for control in &inventory.controls {
        let mode = profile.and_then(|profile| profile.assignments.get(control.id.as_str()));
        match mode {
            None | Some(Mode::Auto) => plan.released.push(control.id.clone()),
            Some(Mode::Manual { percent }) => {
                // A duty somebody typed is a duty: the rpm mode of F-017
                // belongs to a curve, and this is not one.
                assign(
                    &mut plan,
                    config,
                    control,
                    Curve::Flat { percent: *percent },
                    Output::Percent,
                    Origin::Manual,
                );
            }
            Some(Mode::Curve { curve }) => match config.curve(curve) {
                None => {
                    plan.complaints.push(Complaint::NoSuchCurve {
                        control: control.id.as_str().to_owned(),
                        curve: curve.clone(),
                    });
                    plan.released.push(control.id.clone());
                }
                Some(stored) => {
                    let mut path = Vec::new();
                    match build(config, stored, &mut path) {
                        None => {
                            plan.complaints.push(Complaint::Unresolvable {
                                curve: curve.clone(),
                            });
                            plan.released.push(control.id.clone());
                        }
                        Some(built) => {
                            for sensor in built.sources() {
                                if !known.contains(sensor.as_str()) {
                                    plan.complaints.push(Complaint::NoSuchSensor {
                                        curve: curve.clone(),
                                        sensor: sensor.as_str().to_owned(),
                                    });
                                }
                            }
                            if let Some(output) = reading_of(config, stored, control) {
                                assign(&mut plan, config, control, built, output, Origin::Curve);
                            } else {
                                plan.complaints.push(Complaint::NotCalibrated {
                                    curve: curve.clone(),
                                    control: control.id.as_str().to_owned(),
                                });
                                plan.released.push(control.id.clone());
                            }
                        }
                    }
                }
            },
        }
    }

    // Curves that follow a control nothing drives. Checked once everything
    // else is settled, because a sync curve is only in trouble if its control
    // is missing from the finished plan - the order the controls happen to be
    // enumerated in must not decide whether it is reported.
    let driven: BTreeSet<&str> = plan
        .assignments
        .iter()
        .map(|assignment| assignment.control.as_str())
        .collect();
    let mut complaints = Vec::new();
    for assignment in &plan.assignments {
        for control in assignment.curve.follows() {
            if !driven.contains(control.as_str()) {
                complaints.push(Complaint::NotDriven {
                    curve: curve_of(config, profile, &assignment.control),
                    control: control.as_str().to_owned(),
                });
            }
        }
    }
    plan.complaints.extend(complaints);

    // Controls the configuration drives that this machine does not offer. Said
    // once per control, and only for the profile in force: the others are not
    // wrong, they are simply not in use.
    if let Some(profile) = profile {
        let present: BTreeSet<&str> = inventory
            .controls
            .iter()
            .map(|control| control.id.as_str())
            .collect();
        for (control, mode) in &profile.assignments {
            if *mode != Mode::Auto && !present.contains(control.as_str()) {
                plan.complaints.push(Complaint::NoSuchControl {
                    control: control.clone(),
                });
            }
        }
    }

    plan
}

/// The name of the curve driving that control, for a complaint.
///
/// A plan carries the built curve rather than the identifier it came from, so
/// the name is looked up again here. Falling back to the control itself keeps
/// the message useful even where the profile has moved on underneath.
fn curve_of(
    config: &Config,
    profile: Option<&hwcockpit_config::Profile>,
    control: &ControlId,
) -> String {
    profile
        .and_then(|profile| profile.assignments.get(control.as_str()))
        .and_then(|mode| match mode {
            Mode::Curve { curve } => config.curve(curve).map(|curve| curve.id().to_owned()),
            _ => None,
        })
        .unwrap_or_else(|| control.as_str().to_owned())
}

/// How the numbers of that curve are to be read on that control (F-017).
///
/// `None` means the curve works in rpm and this control has never been
/// measured, which is the one case where the plan gives up on it rather than
/// driving it from a number nobody can convert.
fn reading_of(config: &Config, curve: &CurveDef, control: &ControlDescriptor) -> Option<Output> {
    if curve.output() == hwcockpit_config::Output::Percent {
        return Some(Output::Percent);
    }
    let measured = config
        .controls
        .get(control.id.as_str())
        .and_then(|entry| entry.calibration.as_ref())?;
    Some(Output::Rpm(Profile {
        start_percent: measured.start,
        stop_percent: measured.stop,
        min_rpm: measured.rpm_min,
        max_rpm: measured.rpm_max,
        points: measured.table.clone(),
    }))
}

/// Whether a control waits for its calibration before it is regulated
/// (ADR-0173).
///
/// Only where the check can be made: a control with a speed sensor - the
/// hardware's candidate or the one somebody paired - and not a pump, which is
/// never calibrated (ADR-0019). A control without either waits for a consent
/// instead ([`uncheckable`], ADR-0252).
fn unchecked(config: &Config, control: &ControlDescriptor) -> bool {
    if !control.calibrate_first {
        return false;
    }
    let (pump, sensor) = pump_and_sensor(config, control);
    let calibrated = config
        .controls
        .get(control.id.as_str())
        .is_some_and(|entry| entry.calibration.is_some());
    sensor && !pump && !calibrated
}

/// Whether a control waits for somebody's consent before it is regulated
/// (ADR-0252).
///
/// The outputs of a chip of an unproven family with no proof on this board
/// that the calibration first (`unchecked`, [`Complaint::Unchecked`]) lets
/// through: a pump, and a control with neither a speed sensor of the chip's
/// nor a paired one - unless somebody agreed to its takeover, by a consent
/// to this output or to its chip behind an EC window
/// ([`ControlDescriptor::consented`]).
///
/// The planner asks it of a control it assigns a curve to
/// ([`Complaint::Uncheckable`]); the service asks it of every output the
/// machine offers, for every use but the plan's own: full speed on request in
/// a run whose state file cannot be read leaves such an output out (decided
/// on 2026-11-20), and the status names it, the consent is given for it and
/// its calibration and identification are refused until then, with a curve
/// or without (decided on 2026-11-21; `waiting_for_consent` in
/// `crates/hwcockpitd/src/control.rs`).
///
/// # Examples
///
/// ```
/// use hwcockpit_config::Config;
/// use hwcockpit_engine::backend::ControlDescriptor;
/// use hwcockpit_engine::model::{ControlId, Duty};
/// use hwcockpit_engine::plan::uncheckable;
///
/// let header = ControlDescriptor {
///     id: ControlId::new("lpc/it8688e/control/2").expect("an identifier"),
///     name: "SYS_FAN2".to_owned(),
///     min_duty: Duty::new(0.0),
///     supports_zero: true,
///     stopping_needs_release: false,
///     automatic_of_its_own: false,
///     no_firmware_automatic: false,
///     calibrate_first: true,
///     consent_first: false,
///     prove_first: false,
///     consented: false,
///     writable: true,
///     tachometer: None,
/// };
/// assert!(uncheckable(&Config::default(), &header), "no speed sensor");
/// let agreed = ControlDescriptor { consented: true, ..header };
/// assert!(!uncheckable(&Config::default(), &agreed));
/// ```
#[must_use]
pub fn uncheckable(config: &Config, control: &ControlDescriptor) -> bool {
    if !control.calibrate_first || control.consented {
        return false;
    }
    let (pump, sensor) = pump_and_sensor(config, control);
    pump || !sensor
}

/// Whether the configuration names the control a pump, and whether it has a
/// speed sensor - the hardware's candidate or the one somebody paired.
fn pump_and_sensor(config: &Config, control: &ControlDescriptor) -> (bool, bool) {
    let entry = config.controls.get(control.id.as_str());
    let pump = entry
        .and_then(|entry| entry.role)
        .is_some_and(hwcockpit_config::FanRole::is_pump);
    let sensor =
        control.tachometer.is_some() || entry.is_some_and(|entry| entry.paired_sensor.is_some());
    (pump, sensor)
}

impl Plan {
    /// The controls that wait for their calibration (ADR-0173), for the
    /// status a window reads.
    pub fn unchecked(&self) -> Vec<String> {
        self.complaints
            .iter()
            .filter_map(|complaint| match complaint {
                Complaint::Unchecked { control } => Some(control.clone()),
                _ => None,
            })
            .collect()
    }

    /// The controls this plan holds back because they wait for a consent to
    /// their takeover and nothing can check them beforehand (ADR-0252): those
    /// it would drive. The status a window reads names every output that
    /// waits so, with a curve or without (decided on 2026-11-21;
    /// `waiting_for_consent` in `crates/hwcockpitd/src/control.rs`).
    pub fn uncheckable(&self) -> Vec<String> {
        self.complaints
            .iter()
            .filter_map(|complaint| match complaint {
                Complaint::Uncheckable { control } => Some(control.clone()),
                _ => None,
            })
            .collect()
    }

    /// The controls that wait for consent (ADR-0173), for the
    /// status a window reads.
    pub fn unconsented(&self) -> Vec<String> {
        self.complaints
            .iter()
            .filter_map(|complaint| match complaint {
                Complaint::Unconsented { control } => Some(control.clone()),
                _ => None,
            })
            .collect()
    }

    /// The controls that wait for their device's proof run (ADR-0182), for the
    /// status a window reads.
    pub fn unproven(&self) -> Vec<String> {
        self.complaints
            .iter()
            .filter_map(|complaint| match complaint {
                Complaint::Unproven { control } => Some(control.clone()),
                _ => None,
            })
            .collect()
    }
}

/// Adds one control to the plan, with the parameters stored for it.
fn assign(
    plan: &mut Plan,
    config: &Config,
    control: &ControlDescriptor,
    curve: Curve,
    output: Output,
    origin: Origin,
) {
    if !control.writable {
        plan.complaints.push(Complaint::NotWritable {
            control: control.id.as_str().to_owned(),
        });
        plan.released.push(control.id.clone());
        return;
    }
    if control.consent_first {
        plan.complaints.push(Complaint::Unconsented {
            control: control.id.as_str().to_owned(),
        });
        plan.released.push(control.id.clone());
        return;
    }
    // Before the calibration's question: a USB device's output is not
    // regulated at all before its device has passed a proof run, and the
    // proof is what lifts the mark (ADR-0182).
    if control.prove_first {
        plan.complaints.push(Complaint::Unproven {
            control: control.id.as_str().to_owned(),
        });
        plan.released.push(control.id.clone());
        return;
    }
    // Beside the calibration's question, never with it: a control the
    // calibration cannot check is regulated only once somebody agreed to its
    // takeover, or a proof run has taken the chip's mark (ADR-0252).
    if uncheckable(config, control) {
        plan.complaints.push(Complaint::Uncheckable {
            control: control.id.as_str().to_owned(),
        });
        plan.released.push(control.id.clone());
        return;
    }
    if unchecked(config, control) {
        plan.complaints.push(Complaint::Unchecked {
            control: control.id.as_str().to_owned(),
        });
        plan.released.push(control.id.clone());
        return;
    }
    let parameters = parameters(config, control, &mut plan.complaints);
    plan.assignments.push(Assignment {
        control: control.id.clone(),
        curve,
        parameters,
        output,
        origin,
    });
}

/// A stored ramp, held to [`hwcockpit_config::MIN_STEP_PER_S`] at least.
///
/// The check of the file asks about a slower ramp rather than refusing it
/// (`params` in `crates/hwcockpit-config/src/validate.rs`), because one was
/// accepted before the floor existed and a file that was valid yesterday has
/// to load today (ADR-0039). This is what keeps such a file - or one that
/// arrives unchecked, with nought or not a number in it - from holding a fan
/// up for longer than 200 seconds. Lifted rather than refused, like the pump
/// floor: at run time there is nobody to tell, so it is said once per plan
/// as a [`Complaint::RampLifted`].
fn ramp(
    stored: Option<f32>,
    name: &'static str,
    control: &ControlDescriptor,
    complaints: &mut Vec<Complaint>,
) -> Option<PercentPerSecond> {
    let floor = hwcockpit_config::MIN_STEP_PER_S;
    match stored {
        Some(found) if found.is_nan() || found < floor => {
            complaints.push(Complaint::RampLifted {
                control: control.id.as_str().to_owned(),
                ramp: name,
                found,
            });
            Some(PercentPerSecond::new(floor))
        }
        other => other.map(PercentPerSecond::new),
    }
}

/// The parameters of one control, with the hardware given the last word.
///
/// A configuration may ask for a minimum of ten percent on a fan whose chip
/// cannot go below thirty. The chip wins - not because the file is wrong, but
/// because the alternative is a fan that is told to do something it cannot and
/// a reading that will never match (`security-model.md`, 2.3).
fn parameters(
    config: &Config,
    control: &ControlDescriptor,
    complaints: &mut Vec<Complaint>,
) -> ControlParameters {
    let entry = config.controls.get(control.id.as_str());
    let stored = entry.map(|entry| entry.params.clone()).unwrap_or_default();
    let pump = entry
        .and_then(|entry| entry.role)
        .is_some_and(hwcockpit_config::FanRole::is_pump);
    // A pump is never driven below its floor, however a file got here
    // (ADR-0079, ADR-0019): the check of the file refuses a lower fixed
    // duty, and this holds where a file arrives unchecked. Lifted rather than
    // refused, because at run time there is nobody to tell.
    let floor = if pump {
        hwcockpit_config::pump_floor(stored.minimum)
    } else {
        0.0
    };
    // Three things have to agree before a fan may stand still: the hardware
    // has to be able to, the user must not have forbidden it, and where the
    // hardware says standing still is a decision - a graphics card in zero RPM
    // mode - somebody has to have made it (F-031, F-032). Undecided means yes
    // on a mainboard header and no on a card, which is the difference between
    // "off" and "a feature that is switched on" - and no for the fan with the
    // role "CPU" wherever it hangs, the one fan whose stopping heats the
    // processor at once (ADR-0225; `hwcockpit_config::allowed_to_stand`).
    // And a pump never stands still, whatever the rest of the entry says
    // (ADR-0019): the check of the file refuses the contradiction, and this
    // holds even where a file arrives unchecked.
    let may_stop = control.supports_zero
        && !pump
        && hwcockpit_config::allowed_to_stand(entry, control.stopping_needs_release);
    #[expect(
        clippy::disallowed_methods,
        reason = "a stored minimum that is not a number gives way to the control's own and the floor, both numbers: the safe answer"
    )]
    let minimum = stored.minimum.max(control.min_duty.percent()).max(floor);
    // A fan that may not stand still is kept turning: no lower than where it
    // stalls, and not at nought for want of a minimum (ADR-0198). It used to
    // be lifted to its minimum only, which on a mainboard header is nought -
    // a curve at nought stood it still, and one under its stop threshold
    // stalled it. In the minimum, so that a
    // fixed duty without a reading is floored the same way.
    let minimum = if may_stop {
        minimum
    } else {
        hwcockpit_config::running_floor(minimum, stored.stop)
    };
    // The file's plain numbers become the regulator's units here; the file
    // itself keeps them plain.
    ControlParameters {
        minimum: Percent::new(minimum),
        on_error: on_error(
            entry.and_then(|entry| entry.on_error),
            minimum,
            pump,
            control.no_firmware_automatic,
        ),
        offset: Percent::new(stored.offset),
        step_up: ramp(stored.step_up, "step_up", control, complaints),
        step_down: ramp(stored.step_down, "step_down", control, complaints),
        start: stored.start.map(Percent::new),
        stop: stored.stop.map(Percent::new),
        may_stop,
        hold_s: hold(stored.hold_s),
        back_in_emergency: control.automatic_of_its_own,
        ..ControlParameters::default()
    }
}

/// How long a fan stays started or stopped (ADR-0205): what the file says,
/// [`hwcockpit_config::CONTROL_HOLD_S`] where it says nothing, and bounded
/// where a file arrives unchecked - a hold that is not a number is the
/// default, not a fan that never starts again.
fn hold(stored: Option<f32>) -> Seconds {
    Seconds::new(match stored {
        Some(hold_s) if hold_s.is_finite() => {
            hold_s.clamp(0.0, hwcockpit_config::MAX_CONTROL_HOLD_S)
        }
        _ => hwcockpit_config::CONTROL_HOLD_S,
    })
}

/// What a control does without a reading (ADR-0025).
///
/// The board by default. A fixed duty is never below the control's
/// minimum, the hardware's included, and never nought - the check of the
/// file refuses both, and this holds where a file arrives unchecked. A pump
/// runs at full, whatever is stored: it must not stand still, and what the
/// board does with it nobody knows (ADR-0019).
///
/// An output without an automatic of its own (`unregulated`, its backend's
/// [`ControlDescriptor::no_firmware_automatic`]) runs at full where the others
/// go back to the board: handed back, it keeps the duty it was found at, which
/// knows nothing of the heat (ADR-0250). A fixed duty stored for it still
/// wins.
fn on_error(
    stored: Option<hwcockpit_config::OnError>,
    minimum: f32,
    pump: bool,
    unregulated: bool,
) -> OnError {
    if pump {
        return OnError::Fixed(Percent::FULL);
    }
    match stored {
        #[expect(
            clippy::disallowed_methods,
            reason = "the stored duty is held to `is_finite` by the guard, and the minimum is the planner's, a number"
        )]
        Some(hwcockpit_config::OnError::Fixed(percent)) if percent.is_finite() && percent > 0.0 => {
            OnError::Fixed(Percent::new(percent.max(minimum).min(100.0)))
        }
        // Nought, or not a number: not a duty anybody could have meant, and
        // the board is the safer answer than a guess - or full, where there is
        // no board to go back to.
        Some(hwcockpit_config::OnError::Fixed(_) | hwcockpit_config::OnError::HardwareAuto)
        | None => {
            if unregulated {
                OnError::Fixed(Percent::FULL)
            } else {
                OnError::Hardware
            }
        }
    }
}

/// Builds one stored curve into an engine curve, inputs and all.
///
/// Answers `None` rather than a curve that is missing a part: a mix whose
/// input has been deleted would otherwise silently become a mix of one, and a
/// fan would follow a rule nobody wrote. `path` carries the identifiers this
/// call is already inside, which is what stops a mix that reaches itself -
/// [`hwcockpit_config::check`] rejects that before it is stored, but a plan is
/// also built from configurations that arrive by other routes.
fn build(config: &Config, curve: &CurveDef, path: &mut Vec<String>) -> Option<Curve> {
    if path.iter().any(|seen| seen == curve.id()) {
        return None;
    }
    path.push(curve.id().to_owned());
    let built = match curve {
        CurveDef::Flat { percent, .. } => Some(Curve::Flat { percent: *percent }),
        CurveDef::Graph {
            sensor,
            points,
            hysteresis,
            ..
        } => SensorId::new(sensor.clone())
            .ok()
            .map(|source| built_graph(source, points, *hysteresis)),
        CurveDef::Linear {
            sensor,
            min_celsius,
            max_celsius,
            min_percent,
            max_percent,
            hysteresis,
            ..
        } => SensorId::new(sensor.clone())
            .ok()
            .map(|source| Curve::Linear {
                source,
                min_celsius: *min_celsius,
                max_celsius: *max_celsius,
                min_percent: *min_percent,
                max_percent: *max_percent,
                hysteresis: hysteresis.celsius,
                free_at_ends: hysteresis.ignore_at_limits,
            }),
        CurveDef::Trigger {
            sensor,
            idle_celsius,
            load_celsius,
            idle_percent,
            load_percent,
            hold_s,
            ..
        } => SensorId::new(sensor.clone())
            .ok()
            .map(|source| Curve::Trigger {
                source,
                idle_celsius: *idle_celsius,
                load_celsius: *load_celsius,
                idle_percent: *idle_percent,
                load_percent: *load_percent,
                hold_s: *hold_s,
            }),
        CurveDef::Auto {
            sensor,
            target_celsius,
            deadband,
            step_per_s,
            min_percent,
            max_percent,
            ..
        } => SensorId::new(sensor.clone())
            .ok()
            .map(|source| Curve::Auto {
                source,
                target_celsius: *target_celsius,
                deadband: *deadband,
                // Per second in the file and in the engine, which moves the
                // duty by what each pass stands for (`towards` in `curve.rs`;
                // ADR-0060).
                step_per_s: *step_per_s,
                min_percent: *min_percent,
                max_percent: *max_percent,
            }),
        CurveDef::Sync {
            control, offset, ..
        } => ControlId::new(control.clone())
            .ok()
            .map(|source| Curve::Sync {
                source,
                offset: match offset {
                    hwcockpit_config::SyncOffset::Absolute { percent } => {
                        SyncOffset::Absolute(*percent)
                    }
                    hwcockpit_config::SyncOffset::Proportional { factor } => {
                        SyncOffset::Proportional(*factor)
                    }
                },
            }),
        CurveDef::Mix {
            operation, curves, ..
        } => built_mix(config, *operation, curves, path),
    };
    path.pop();
    built
}

/// Builds a graph curve, points and all.
///
/// The engine keeps its own `Point`, which is the same pair of numbers under
/// a different name - the stored one is written as an array so a file stays
/// readable, and the two types are deliberately not shared across that line.
fn built_graph(
    source: SensorId,
    points: &[hwcockpit_config::Point],
    hysteresis: hwcockpit_config::Hysteresis,
) -> Curve {
    Curve::graph(
        source,
        points
            .iter()
            .map(|point| Point {
                celsius: point.celsius,
                percent: point.percent,
            })
            .collect(),
        hysteresis.celsius,
        hysteresis.ignore_at_limits,
    )
}

/// Builds the inputs of a mix, in order.
///
/// All or nothing: a mix whose input has been deleted would otherwise
/// silently become a mix of fewer, and a fan would follow a rule nobody
/// wrote.
///
/// **And no input in rpm.** A mix is always in percent - the file gives it no
/// mode of its own (`CurveDef::output`) - so an input whose numbers are
/// speeds would be combined with duties as if it were one: the largest of 40
/// and 1200 is 1200, which is full, and 40 less 1200 is below nought
/// (F-017).
/// The check of the file refuses such an input (`MixInputRpm` in
/// `crates/hwcockpit-config/src/validate.rs`); this holds where a file
/// arrives unchecked, and refuses the mix rather than guessing which unit
/// was meant.
fn built_mix(
    config: &Config,
    operation: hwcockpit_config::MixOperation,
    curves: &[String],
    path: &mut Vec<String>,
) -> Option<Curve> {
    let mut inputs = Vec::with_capacity(curves.len());
    for id in curves {
        inputs.push(
            config
                .curve(id)
                .filter(|input| input.output() == hwcockpit_config::Output::Percent)
                .and_then(|input| build(config, input, path))?,
        );
    }
    Some(Curve::Mix {
        operation: mix(operation),
        inputs,
    })
}

/// The stored name of a mix operation, in the engine.
fn mix(operation: hwcockpit_config::MixOperation) -> Mix {
    match operation {
        hwcockpit_config::MixOperation::Max => Mix::Max,
        hwcockpit_config::MixOperation::Min => Mix::Min,
        hwcockpit_config::MixOperation::Average => Mix::Average,
        hwcockpit_config::MixOperation::Sum => Mix::Sum,
        hwcockpit_config::MixOperation::Subtract => Mix::Subtract,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::SensorDescriptor;
    use crate::model::{Duty, SensorKind};
    use hwcockpit_config::{Hysteresis, MixOperation, Mode, Point as StoredPoint};

    fn a_machine() -> Inventory {
        Inventory {
            sensors: vec![SensorDescriptor {
                wiring: None,
                id: SensorId::new("lpc/nct6791d/temp/0").unwrap(),
                kind: SensorKind::Temperature,
                name: "CPU".to_owned(),
            }],
            controls: vec![
                ControlDescriptor {
                    id: ControlId::new("lpc/nct6791d/control/0").unwrap(),
                    name: "CPU fan".to_owned(),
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
                },
                ControlDescriptor {
                    id: ControlId::new("lpc/nct6791d/control/1").unwrap(),
                    name: "Case fan".to_owned(),
                    min_duty: Duty::ZERO,
                    supports_zero: true,
                    // Stands in for a graphics card: it can stop, but not
                    // until somebody says so, and it has an automatic
                    // control of its own.
                    stopping_needs_release: true,
                    automatic_of_its_own: true,
                    no_firmware_automatic: false,
                    calibrate_first: false,
                    consent_first: false,
                    prove_first: false,
                    consented: false,
                    writable: true,
                    tachometer: None,
                },
            ],
        }
    }

    fn a_graph(id: &str, sensor: &str) -> CurveDef {
        CurveDef::Graph {
            id: id.to_owned(),
            name: id.to_owned(),
            profile: "standard".to_owned(),
            sensor: sensor.to_owned(),
            points: vec![
                StoredPoint {
                    celsius: 30.0,
                    percent: 20.0,
                },
                StoredPoint {
                    celsius: 80.0,
                    percent: 100.0,
                },
            ],
            hysteresis: Hysteresis::default(),
            output: hwcockpit_config::Output::Percent,
        }
    }

    fn drive(config: &mut Config, control: &str, mode: Mode) {
        config.profiles[0]
            .assignments
            .insert(control.to_owned(), mode);
    }

    #[test]
    fn a_control_on_a_curve_is_driven_and_the_rest_is_handed_back() {
        let mut config = Config::default();
        config.curves.push(a_graph("cpu", "lpc/nct6791d/temp/0"));
        drive(
            &mut config,
            "lpc/nct6791d/control/0",
            Mode::Curve {
                curve: "cpu".to_owned(),
            },
        );

        let plan = plan(&config, &a_machine());
        assert_eq!(plan.complaints, Vec::new());
        assert_eq!(plan.assignments.len(), 1);
        assert_eq!(
            plan.assignments[0].control.as_str(),
            "lpc/nct6791d/control/0"
        );
        // The one nobody assigned - and the loop has to know about it, or a
        // fan that used to follow a curve would keep its last duty for ever.
        assert_eq!(plan.released.len(), 1);
        assert_eq!(plan.released[0].as_str(), "lpc/nct6791d/control/1");
    }

    /// The chip has the last word on its own minimum.
    #[test]
    fn the_hardware_minimum_beats_a_lower_one_in_the_file() {
        let mut config = Config::default();
        config.curves.push(a_graph("cpu", "lpc/nct6791d/temp/0"));
        drive(
            &mut config,
            "lpc/nct6791d/control/0",
            Mode::Curve {
                curve: "cpu".to_owned(),
            },
        );
        config
            .controls
            .entry("lpc/nct6791d/control/0".to_owned())
            .or_default()
            .params
            .minimum = 5.0;

        let plan = plan(&config, &a_machine());
        assert_eq!(plan.assignments[0].parameters.minimum, Percent::new(20.0));
    }

    /// A file written before the floor of 2026-10-09, with a ramp of 0.1 per
    /// second, still loads - and is run at half a percent a second, so a fan
    /// is down from full in 200 seconds rather than in a quarter of an hour.
    #[test]
    fn an_old_file_with_a_slow_ramp_loads_and_is_run_at_the_floor() {
        let text = r#"{
          "schema_version": 1, "revision": 3,
          "general": { "cycle_ms": 1000, "history_minutes": 60 },
          "curves": [
            { "id": "cpu", "name": "CPU", "type": "graph",
              "sensor": "lpc/nct6791d/temp/0", "points": [[30, 20], [80, 100]],
              "hysteresis": { "celsius": 2, "ignore_at_limits": true } }
          ],
          "controls": {
            "lpc/nct6791d/control/0": { "params": { "step_up": 0.1, "step_down": 0.1 } }
          },
          "profiles": [
            { "id": "standard", "name": "Standard",
              "assignments": { "lpc/nct6791d/control/0": { "mode": "curve", "curve": "cpu" } } }
          ],
          "active_profile": "standard"
        }"#;
        let config = hwcockpit_config::from_json(text).expect("a file valid yesterday loads");

        let plan = plan(&config, &a_machine());
        let parameters = &plan.assignments[0].parameters;
        let floor = PercentPerSecond::new(hwcockpit_config::MIN_STEP_PER_S);
        assert_eq!(parameters.step_up, Some(floor));
        assert_eq!(parameters.step_down, Some(floor));
        assert_eq!(
            plan.complaints,
            vec![
                Complaint::RampLifted {
                    control: "lpc/nct6791d/control/0".to_owned(),
                    ramp: "step_up",
                    found: 0.1,
                },
                Complaint::RampLifted {
                    control: "lpc/nct6791d/control/0".to_owned(),
                    ramp: "step_down",
                    found: 0.1,
                },
            ]
        );
    }

    /// The floor and anything above it, and no limit at all, arrive as the
    /// file says them; what arrives unchecked below it is lifted as well.
    #[test]
    fn a_ramp_is_lifted_only_below_the_floor() {
        let floor = hwcockpit_config::MIN_STEP_PER_S;
        for (stored, run, lifted) in [
            (None, None, false),
            (Some(floor), Some(floor), false),
            (Some(8.0), Some(8.0), false),
            (Some(0.49), Some(floor), true),
            // Refused by the check of the file; held here all the same.
            (Some(0.0), Some(floor), true),
            (Some(-1.0), Some(floor), true),
            (Some(f32::NAN), Some(floor), true),
        ] {
            let mut config = Config::default();
            drive(
                &mut config,
                "lpc/nct6791d/control/0",
                Mode::Manual { percent: 50.0 },
            );
            let params = &mut config
                .controls
                .entry("lpc/nct6791d/control/0".to_owned())
                .or_default()
                .params;
            params.step_up = stored;
            params.step_down = stored;

            let plan = plan(&config, &a_machine());
            let parameters = &plan.assignments[0].parameters;
            let run = run.map(PercentPerSecond::new);
            assert_eq!(parameters.step_up, run, "{stored:?}");
            assert_eq!(parameters.step_down, run, "{stored:?}");
            assert_eq!(
                plan.complaints.len(),
                if lifted { 2 } else { 0 },
                "{stored:?}: {:?}",
                plan.complaints
            );
        }
    }

    /// ADR-0205: thirty seconds where the file says nothing, what it says
    /// otherwise - nought included -, and bounded where a file arrives
    /// unchecked.
    #[test]
    fn the_hold_time_is_thirty_seconds_unless_the_output_says() {
        for (stored, run) in [
            (None, hwcockpit_config::CONTROL_HOLD_S),
            (Some(0.0), 0.0),
            (Some(10.0), 10.0),
            (Some(9999.0), hwcockpit_config::MAX_CONTROL_HOLD_S),
            (Some(-5.0), 0.0),
            (Some(f32::NAN), hwcockpit_config::CONTROL_HOLD_S),
        ] {
            let mut config = Config::default();
            drive(
                &mut config,
                "lpc/nct6791d/control/0",
                Mode::Manual { percent: 50.0 },
            );
            config
                .controls
                .entry("lpc/nct6791d/control/0".to_owned())
                .or_default()
                .params
                .hold_s = stored;

            let plan = plan(&config, &a_machine());
            assert!(
                (plan.assignments[0].parameters.hold_s.get() - run).abs() < f32::EPSILON,
                "{stored:?}"
            );
        }
    }

    /// Hardware that cannot stop never stops, whatever anybody says.
    #[test]
    fn standing_still_needs_the_hardware_to_be_able_to() {
        let mut machine = a_machine();
        machine.controls[0].supports_zero = false;
        let mut config = Config::default();
        config
            .controls
            .entry("lpc/nct6791d/control/0".to_owned())
            .or_default()
            .zero_rpm_allowed = Some(true);
        drive(
            &mut config,
            "lpc/nct6791d/control/0",
            Mode::Manual { percent: 0.0 },
        );

        let plan = plan(&config, &machine);
        assert!(!plan.assignments[0].parameters.may_stop);
    }

    /// The difference between a case fan and a graphics card: nought is off
    /// on one and a feature on the other, so an undecided configuration
    /// answers differently (F-031).
    #[test]
    fn a_control_that_needs_a_release_does_not_stop_until_it_has_one() {
        let mut config = Config::default();
        config.curves.push(a_graph("cpu", "lpc/nct6791d/temp/0"));
        for control in ["lpc/nct6791d/control/0", "lpc/nct6791d/control/1"] {
            drive(
                &mut config,
                control,
                Mode::Curve {
                    curve: "cpu".to_owned(),
                },
            );
        }

        let machine = a_machine();
        let undecided = plan(&config, &machine);
        assert!(
            undecided.assignments[0].parameters.may_stop,
            "a header stops when its curve says nought"
        );
        assert!(
            !undecided.assignments[1].parameters.may_stop,
            "a card does not, until somebody releases it"
        );

        // And once somebody has said so, it does.
        config
            .controls
            .entry("lpc/nct6791d/control/1".to_owned())
            .or_default()
            .zero_rpm_allowed = Some(true);
        let released = plan(&config, &machine);
        assert!(released.assignments[1].parameters.may_stop);
    }

    /// ADR-0225: a processor fan on a mainboard header does not stand
    /// still because its curve reached nought - it is held at its running
    /// floor until somebody allows it to stand.
    #[test]
    fn a_processor_fan_stands_still_only_once_somebody_allowed_it() {
        let mut config = Config::default();
        config
            .controls
            .entry("lpc/nct6791d/control/0".to_owned())
            .or_default()
            .role = Some(hwcockpit_config::FanRole::Cpu);
        drive(
            &mut config,
            "lpc/nct6791d/control/0",
            Mode::Manual { percent: 0.0 },
        );
        let machine = a_machine();

        let undecided = plan(&config, &machine);
        let parameters = &undecided.assignments[0].parameters;
        assert!(
            !parameters.may_stop,
            "undecided is \"may not\" for a CPU fan"
        );
        assert!(
            (parameters.minimum.get() - hwcockpit_config::running_floor(20.0, None)).abs()
                < f32::EPSILON,
            "held at the running floor: {:?}",
            parameters.minimum
        );

        config
            .controls
            .get_mut("lpc/nct6791d/control/0")
            .expect("the entry")
            .zero_rpm_allowed = Some(true);
        let allowed = plan(&config, &machine);
        assert!(allowed.assignments[0].parameters.may_stop);
    }

    /// ADR-0041: whether the emergency rule hands a control back is the
    /// hardware's to say - a header has nothing to hand back to, a card has.
    #[test]
    fn the_hardware_says_which_control_goes_back_in_an_emergency() {
        let mut config = Config::default();
        config.curves.push(a_graph("cpu", "lpc/nct6791d/temp/0"));
        for control in ["lpc/nct6791d/control/0", "lpc/nct6791d/control/1"] {
            drive(
                &mut config,
                control,
                Mode::Curve {
                    curve: "cpu".to_owned(),
                },
            );
        }
        let plan = plan(&config, &a_machine());
        assert!(!plan.assignments[0].parameters.back_in_emergency);
        assert!(plan.assignments[1].parameters.back_in_emergency);
    }

    /// The other direction, and it is the reason the field is three-valued:
    /// a pump on a mainboard header that must never stand still.
    #[test]
    fn standing_still_can_be_forbidden_where_it_would_otherwise_be_allowed() {
        let mut config = Config::default();
        config
            .controls
            .entry("lpc/nct6791d/control/0".to_owned())
            .or_default()
            .zero_rpm_allowed = Some(false);
        drive(
            &mut config,
            "lpc/nct6791d/control/0",
            Mode::Manual { percent: 0.0 },
        );

        let plan = plan(&config, &a_machine());
        assert!(!plan.assignments[0].parameters.may_stop);
    }

    /// The board by default; a fixed duty raised to the control's minimum;
    /// a pump at full whatever is stored (ADR-0025).
    #[test]
    fn the_error_behaviour_is_planned_from_the_file() {
        assert_eq!(on_error(None, 20.0, false, false), OnError::Hardware);
        assert_eq!(
            on_error(
                Some(hwcockpit_config::OnError::HardwareAuto),
                20.0,
                false,
                false
            ),
            OnError::Hardware
        );
        assert_eq!(
            on_error(
                Some(hwcockpit_config::OnError::Fixed(15.0)),
                30.0,
                false,
                false
            ),
            OnError::Fixed(Percent::new(30.0))
        );
        assert_eq!(
            on_error(
                Some(hwcockpit_config::OnError::Fixed(0.0)),
                0.0,
                false,
                false
            ),
            OnError::Hardware
        );
        assert_eq!(
            on_error(
                Some(hwcockpit_config::OnError::HardwareAuto),
                20.0,
                true,
                false
            ),
            OnError::Fixed(Percent::FULL)
        );
    }

    /// ADR-0250: on an output without an automatic of its own, what would
    /// have been the board is full - nothing stored, "the board" stored, or a
    /// fixed duty nobody could have meant -, and a fixed duty stored still
    /// wins.
    #[test]
    fn an_output_without_an_automatic_of_its_own_runs_at_full_without_a_reading() {
        for stored in [
            None,
            Some(hwcockpit_config::OnError::HardwareAuto),
            Some(hwcockpit_config::OnError::Fixed(0.0)),
            Some(hwcockpit_config::OnError::Fixed(f32::NAN)),
        ] {
            assert_eq!(
                on_error(stored, 20.0, false, true),
                OnError::Fixed(Percent::FULL),
                "{stored:?}"
            );
        }
        assert_eq!(
            on_error(
                Some(hwcockpit_config::OnError::Fixed(45.0)),
                20.0,
                false,
                true
            ),
            OnError::Fixed(Percent::new(45.0))
        );
        assert_eq!(
            on_error(
                Some(hwcockpit_config::OnError::Fixed(15.0)),
                20.0,
                false,
                true
            ),
            OnError::Fixed(Percent::new(20.0)),
            "held to its minimum like any other"
        );
    }

    /// ADR-0250, through the plan and the regulator: a curve that goes blind
    /// runs a USB device's output at full once the grace time is over, its
    /// stored fixed duty where it has one, and hands a mainboard header back
    /// to the board.
    #[test]
    fn a_blind_curve_runs_a_usb_output_at_full_and_hands_a_header_back() {
        const USB: &str = "hid/arctic-fan-controller/0/control/3";
        const HEADER: &str = "lpc/nct6791d/control/0";
        let mut machine = a_machine();
        machine.controls.push(ControlDescriptor {
            id: ControlId::new(USB).unwrap(),
            name: "Arctic Fan Controller Fan 4".to_owned(),
            min_duty: Duty::ZERO,
            supports_zero: true,
            stopping_needs_release: false,
            automatic_of_its_own: false,
            no_firmware_automatic: true,
            calibrate_first: false,
            consent_first: false,
            prove_first: false,
            consented: false,
            writable: true,
            tachometer: None,
        });
        let mut config = Config::default();
        config.curves.push(a_graph("gpu", "gpu/nvidia/0/temp/0"));
        for control in [HEADER, USB] {
            drive(
                &mut config,
                control,
                Mode::Curve {
                    curve: "gpu".to_owned(),
                },
            );
        }

        // Without a reading for longer than the grace time.
        let blind = |config: &Config| {
            let plan = plan(config, &machine);
            let mut regulator = crate::regulation::Regulator::new();
            for assignment in &plan.assignments {
                regulator.assign(assignment.clone());
            }
            let mut outcome = None;
            for _ in 0..5 {
                outcome = Some(
                    regulator.tick(&crate::Readings::new(), crate::model::Step::of_seconds(1.0)),
                );
            }
            let outcome = outcome.expect("ticked");
            let duty_of = |id: &str| {
                outcome
                    .decisions
                    .iter()
                    .find(|decision| decision.control.as_str() == id)
                    .expect("decided")
                    .duty
                    .map(Duty::percent)
            };
            (duty_of(HEADER), duty_of(USB))
        };

        assert_eq!(blind(&config), (None, Some(100.0)));

        config.controls.entry(USB.to_owned()).or_default().on_error =
            Some(hwcockpit_config::OnError::Fixed(45.0));
        assert_eq!(blind(&config), (None, Some(45.0)));
    }

    /// A pump never stands still: not on a curve that asks for nought, and
    /// not even with a release to, which the check of the file would refuse
    /// but a plan must not rely on (ADR-0019).
    #[test]
    fn a_pump_never_stands_still() {
        let mut config = Config::default();
        let entry = config
            .controls
            .entry("lpc/nct6791d/control/0".to_owned())
            .or_default();
        entry.role = Some(hwcockpit_config::FanRole::Pump);
        entry.zero_rpm_allowed = Some(true);
        drive(
            &mut config,
            "lpc/nct6791d/control/0",
            Mode::Manual { percent: 0.0 },
        );

        let plan = plan(&config, &a_machine());
        assert!(!plan.assignments[0].parameters.may_stop);
    }

    /// Nought by hand on a pump, in a file that came past the check - and
    /// what reaches the chip is the floor, not nought (ADR-0079). The
    /// test before this one checked only that it may not stop, and nought
    /// got through all the same.
    #[test]
    fn a_pump_held_at_nought_is_driven_at_its_floor() {
        let mut config = Config::default();
        config
            .controls
            .entry("lpc/nct6791d/control/0".to_owned())
            .or_default()
            .role = Some(hwcockpit_config::FanRole::Pump);
        drive(
            &mut config,
            "lpc/nct6791d/control/0",
            Mode::Manual { percent: 0.0 },
        );

        let plan = plan(&config, &a_machine());
        let mut regulator = crate::regulation::Regulator::new();
        for assignment in &plan.assignments {
            regulator.assign(assignment.clone());
        }
        let outcome = regulator.tick(&crate::Readings::new(), crate::model::Step::of_seconds(1.0));
        let duty = outcome.decisions[0].duty.expect("a duty");
        assert!(
            (duty.percent() - hwcockpit_config::PUMP_FLOOR).abs() < 0.01,
            "{} %",
            duty.percent()
        );
    }

    #[test]
    fn a_manual_control_holds_its_duty() {
        let mut config = Config::default();
        drive(
            &mut config,
            "lpc/nct6791d/control/1",
            Mode::Manual { percent: 42.0 },
        );

        let plan = plan(&config, &a_machine());
        assert_eq!(plan.assignments.len(), 1);
        assert_eq!(plan.assignments[0].curve, Curve::Flat { percent: 42.0 });
        // Flat to the regulator, but not a curve anybody chose (F-001).
        assert_eq!(plan.assignments[0].origin, Origin::Manual);
    }

    /// A flat curve from the configuration is a curve, even though it looks
    /// the same to the regulator as a duty set by hand.
    #[test]
    fn a_flat_curve_is_still_a_curve() {
        let mut config = Config::default();
        config.curves.push(CurveDef::Flat {
            id: "steady".to_owned(),
            name: "Steady".to_owned(),
            profile: "standard".to_owned(),
            percent: 42.0,
            output: hwcockpit_config::Output::Percent,
        });
        drive(
            &mut config,
            "lpc/nct6791d/control/1",
            Mode::Curve {
                curve: "steady".to_owned(),
            },
        );

        let plan = plan(&config, &a_machine());
        assert_eq!(plan.assignments[0].origin, Origin::Curve);
    }

    /// Seconds in the file, seconds in the engine, whatever the cycle: the
    /// engine counts a hold in the time each pass stands for (ADR-0060), so the
    /// plan hands the number over as it stands.
    #[test]
    fn a_hold_in_seconds_stays_seconds_whatever_the_cycle() {
        let mut config = Config::default();
        config.general.cycle_ms = 500;
        config.curves.push(CurveDef::Trigger {
            id: "t".to_owned(),
            name: "T".to_owned(),
            profile: "standard".to_owned(),
            sensor: "lpc/nct6791d/temp/0".to_owned(),
            idle_celsius: 40.0,
            load_celsius: 60.0,
            idle_percent: 20.0,
            load_percent: 80.0,
            hold_s: 10.0,
            output: hwcockpit_config::Output::Percent,
        });
        drive(
            &mut config,
            "lpc/nct6791d/control/0",
            Mode::Curve {
                curve: "t".to_owned(),
            },
        );

        let plan = plan(&config, &a_machine());
        let Curve::Trigger { hold_s, .. } = &plan.assignments[0].curve else {
            panic!("a trigger should have been built");
        };
        // Ten seconds, whatever the cycle is. This asserted twenty passes at
        // half a second each before the hold counted in seconds, and that was
        // the bug: the same file meant a different hold on every machine.
        assert!((*hold_s - 10.0).abs() < f32::EPSILON, "{hold_s}");
    }

    /// ADR-0173: an output behind an EC window waits for the
    /// consent to its chip's first takeover before anything else - a
    /// calibration stored, and still released. The consent given, the backend
    /// says so of every output of the chip (`consented`), and it counts as
    /// the consent to an output nothing can check (ADR-0252): this
    /// one, without a speed sensor, is regulated without a second question.
    #[test]
    fn an_output_behind_an_ec_window_waits_for_consent_before_anything() {
        let mut machine = a_machine();
        machine.controls[0].consent_first = true;
        machine.controls[0].calibrate_first = true;
        let mut config = Config::default();
        config.curves.push(a_graph("cpu", "lpc/nct6791d/temp/0"));
        drive(
            &mut config,
            "lpc/nct6791d/control/0",
            Mode::Curve {
                curve: "cpu".to_owned(),
            },
        );
        let entry = config
            .controls
            .entry("lpc/nct6791d/control/0".to_owned())
            .or_default();
        entry.calibration = Some(measured());

        let waiting = plan(&config, &machine);
        assert!(
            waiting.assignments.is_empty(),
            "calibrated, and still waiting"
        );
        assert_eq!(
            waiting.unconsented(),
            vec!["lpc/nct6791d/control/0".to_owned()]
        );
        assert!(waiting.unchecked().is_empty(), "one reason, the first");
        assert!(waiting.uncheckable().is_empty(), "one reason, the first");

        machine.controls[0].consent_first = false;
        machine.controls[0].consented = true;
        let given = plan(&config, &machine);
        assert_eq!(given.assignments.len(), 1);
        assert_eq!(given.uncheckable(), [] as [String; 0], "asked once");
    }

    /// ADR-0182: a USB device's output stays with its device until
    /// a proof run has passed on it - a profile that drives it, a calibration
    /// stored, and still released; the proof lifts it.
    #[test]
    fn a_usb_output_waits_for_its_device_s_proof_before_anything_else() {
        let mut machine = a_machine();
        machine.controls[0].prove_first = true;
        machine.controls[0].calibrate_first = true;
        // With its speed sensor, so that the proof alone is what it waits
        // for: without one, a mark still on it would ask for a consent
        // (ADR-0252).
        machine.controls[0].tachometer = Some(SensorId::new("lpc/nct6791d/fan/0").unwrap());
        let mut config = Config::default();
        config.curves.push(a_graph("cpu", "lpc/nct6791d/temp/0"));
        drive(
            &mut config,
            "lpc/nct6791d/control/0",
            Mode::Curve {
                curve: "cpu".to_owned(),
            },
        );
        let entry = config
            .controls
            .entry("lpc/nct6791d/control/0".to_owned())
            .or_default();
        entry.calibration = Some(measured());

        let waiting = plan(&config, &machine);
        assert!(waiting.assignments.is_empty(), "calibrated, and unproven");
        assert!(
            waiting
                .released
                .contains(&ControlId::new("lpc/nct6791d/control/0").expect("an id")),
            "with its device"
        );
        assert_eq!(
            waiting.unproven(),
            vec!["lpc/nct6791d/control/0".to_owned()]
        );
        assert!(waiting.unchecked().is_empty(), "one reason, the first");
        assert_eq!(waiting.unconsented(), [] as [String; 0]);

        machine.controls[0].prove_first = false;
        let proven = plan(&config, &machine);
        assert_eq!(proven.assignments.len(), 1);
        assert_eq!(proven.unproven(), [] as [String; 0]);
    }

    /// The log's line for a USB device's output that waits for its proof,
    /// word for word: one space between each two words, as in every other
    /// complaint - its string broke its line without the backslash that
    /// joins it, and carried a run of spaces into the log.
    #[test]
    fn a_complaint_reads_as_one_line_with_single_spaces() {
        let control = "hid/arctic/0/control/3".to_owned();
        assert_eq!(
            Complaint::Unproven {
                control: control.clone()
            }
            .to_string(),
            "hid/arctic/0/control/3 is a USB device's output written on the template's word \
             and is regulated once a proof run has passed on it on this machine"
        );
        for complaint in [
            Complaint::Unchecked {
                control: control.clone(),
            },
            Complaint::Uncheckable {
                control: control.clone(),
            },
            Complaint::Unconsented {
                control: control.clone(),
            },
            Complaint::Unproven { control },
        ] {
            let line = complaint.to_string();
            assert!(!line.contains("  "), "{line}");
        }
    }

    /// ADR-0173: an output of a family written before it is proven
    /// waits for its calibration where it has a speed sensor; calibrated, it
    /// is regulated. A pump, never calibrated, and an output without a
    /// sensor are the other way round since ADR-0252: they wait for a
    /// consent, [`uncheckable`].
    #[test]
    fn an_unproven_output_with_a_sensor_waits_for_its_calibration() {
        let mut machine = a_machine();
        machine.controls[0].calibrate_first = true;
        machine.controls[0].tachometer = Some(SensorId::new("lpc/it8688e/fan/0").unwrap());
        let mut config = Config::default();
        config.curves.push(a_graph("cpu", "lpc/nct6791d/temp/0"));
        drive(
            &mut config,
            "lpc/nct6791d/control/0",
            Mode::Curve {
                curve: "cpu".to_owned(),
            },
        );

        let waiting = plan(&config, &machine);
        assert_eq!(waiting.assignments, [] as [Assignment; 0]);
        assert_eq!(
            waiting.unchecked(),
            vec!["lpc/nct6791d/control/0".to_owned()]
        );

        let entry = config
            .controls
            .entry("lpc/nct6791d/control/0".to_owned())
            .or_default();
        entry.calibration = Some(measured());
        let calibrated = plan(&config, &machine);
        assert_eq!(
            calibrated.assignments.len(),
            1,
            "calibrated, it is regulated"
        );
        assert_eq!(calibrated.unchecked(), [] as [String; 0]);
        assert_eq!(calibrated.uncheckable(), [] as [String; 0]);
    }

    /// ADR-0252: on a chip of an unproven family with no proof on
    /// this board, a pump - with a speed sensor or without - and an output
    /// with neither a speed sensor of the chip's nor a paired one are held
    /// back with a complaint of their own and released to the board, a curve
    /// on them and all, and a fixed duty as well; once a consent to them is
    /// stored they are regulated, and they never wait for a calibration
    /// instead.
    #[test]
    fn a_pump_or_an_output_without_a_speed_sensor_waits_for_a_consent() {
        const OUTPUT: &str = "lpc/nct6791d/control/0";
        let mut config = Config::default();
        config.curves.push(a_graph("cpu", "lpc/nct6791d/temp/0"));
        drive(
            &mut config,
            OUTPUT,
            Mode::Curve {
                curve: "cpu".to_owned(),
            },
        );
        let mut pump = config.clone();
        pump.controls.entry(OUTPUT.to_owned()).or_default().role =
            Some(hwcockpit_config::FanRole::Pump);
        let mut fixed = config.clone();
        drive(&mut fixed, OUTPUT, Mode::Manual { percent: 60.0 });

        let mut sensed = a_machine();
        sensed.controls[0].calibrate_first = true;
        sensed.controls[0].tachometer = Some(SensorId::new("lpc/nct6791d/fan/0").unwrap());
        let mut blind = a_machine();
        blind.controls[0].calibrate_first = true;

        for (case, config, machine) in [
            ("a pump", &pump, &sensed),
            ("a pump without a sensor", &pump, &blind),
            ("without a sensor", &config, &blind),
            ("a fixed duty without a sensor", &fixed, &blind),
        ] {
            let waiting = plan(config, machine);
            assert_eq!(waiting.assignments, [] as [Assignment; 0], "{case}");
            assert_eq!(
                waiting.complaints,
                vec![Complaint::Uncheckable {
                    control: OUTPUT.to_owned()
                }],
                "{case}"
            );
            assert_eq!(waiting.uncheckable(), vec![OUTPUT.to_owned()], "{case}");
            assert!(
                waiting
                    .released
                    .contains(&ControlId::new(OUTPUT).expect("an id")),
                "{case}: with its board"
            );
            assert_eq!(waiting.unchecked(), [] as [String; 0], "{case}");

            let mut agreed = machine.clone();
            agreed.controls[0].consented = true;
            let given = plan(config, &agreed);
            assert_eq!(given.assignments.len(), 1, "{case}: agreed to");
            assert_eq!(given.uncheckable(), [] as [String; 0], "{case}");
            assert_eq!(given.unchecked(), [] as [String; 0], "{case}");
        }

        // A sensor somebody paired is a sensor: such an output waits for its
        // calibration, not for a consent.
        let mut paired = config.clone();
        paired
            .controls
            .entry(OUTPUT.to_owned())
            .or_default()
            .paired_sensor = Some("lpc/nct6791d/fan/1".to_owned());
        let checked = plan(&paired, &blind);
        assert_eq!(checked.uncheckable(), [] as [String; 0]);
        assert_eq!(checked.unchecked(), vec![OUTPUT.to_owned()]);
    }

    /// ADR-0252: a chip proven on a machine, or one a proof run passed on
    /// with this board - the backend no longer marks its outputs
    /// `calibrate_first` -, asks nothing of a pump or of an output without a
    /// speed sensor: both are regulated from the first start, consented to
    /// or not.
    #[test]
    fn a_proven_chip_asks_nothing_of_a_pump_or_an_output_without_a_sensor() {
        const OUTPUT: &str = "lpc/nct6791d/control/0";
        let mut config = Config::default();
        config.curves.push(a_graph("cpu", "lpc/nct6791d/temp/0"));
        drive(
            &mut config,
            OUTPUT,
            Mode::Curve {
                curve: "cpu".to_owned(),
            },
        );
        let mut pump = config.clone();
        pump.controls.entry(OUTPUT.to_owned()).or_default().role =
            Some(hwcockpit_config::FanRole::Pump);
        let proven = a_machine();
        assert!(!proven.controls[0].calibrate_first && !proven.controls[0].consented);

        for (case, config) in [("a pump", &pump), ("without a sensor", &config)] {
            let regulated = plan(config, &proven);
            assert_eq!(regulated.assignments.len(), 1, "{case}");
            assert_eq!(regulated.complaints, Vec::new(), "{case}");
        }
    }

    fn measured() -> hwcockpit_config::Calibration {
        hwcockpit_config::Calibration {
            start: 25.0,
            stop: 18.0,
            rpm_min: 400,
            rpm_max: 2000,
            table: vec![(20.0, 400), (100.0, 2000)],
        }
    }

    fn in_rpm(id: &str, sensor: &str) -> CurveDef {
        let mut curve = a_graph(id, sensor);
        let CurveDef::Graph { output, .. } = &mut curve else {
            panic!("a_graph builds a graph");
        };
        *output = hwcockpit_config::Output::Rpm;
        curve
    }

    /// A calibrated control can be driven in rpm, and the plan carries the
    /// measurements that make the conversion possible.
    #[test]
    fn a_calibrated_control_is_driven_in_rpm() {
        let mut config = Config::default();
        config.curves.push(in_rpm("cpu", "lpc/nct6791d/temp/0"));
        config
            .controls
            .entry("lpc/nct6791d/control/0".to_owned())
            .or_default()
            .calibration = Some(measured());
        drive(
            &mut config,
            "lpc/nct6791d/control/0",
            Mode::Curve {
                curve: "cpu".to_owned(),
            },
        );

        let plan = plan(&config, &a_machine());
        assert_eq!(plan.complaints, Vec::new());
        let Output::Rpm(profile) = &plan.assignments[0].output else {
            panic!("the plan should carry the measurements");
        };
        assert_eq!(profile.max_rpm, 2000);
    }

    /// Without them the control is handed back rather than driven. Reading a
    /// speed as a percentage would send a fan asked for 1200 rpm to full.
    #[test]
    fn an_uncalibrated_control_is_not_driven_in_rpm() {
        let mut config = Config::default();
        config.curves.push(in_rpm("cpu", "lpc/nct6791d/temp/0"));
        drive(
            &mut config,
            "lpc/nct6791d/control/0",
            Mode::Curve {
                curve: "cpu".to_owned(),
            },
        );

        let plan = plan(&config, &a_machine());
        assert_eq!(plan.assignments, [] as [Assignment; 0]);
        assert_eq!(
            plan.complaints,
            vec![Complaint::NotCalibrated {
                curve: "cpu".to_owned(),
                control: "lpc/nct6791d/control/0".to_owned()
            }]
        );
        assert!(
            plan.released
                .iter()
                .any(|control| control.as_str() == "lpc/nct6791d/control/0")
        );
    }

    /// A sync curve follows a duty. A control on hardware automatic is never
    /// given one, so there is nothing to follow - and that is worth saying
    /// out loud rather than leaving a fan to find out.
    #[test]
    fn a_sync_curve_that_follows_an_undriven_control_is_reported() {
        let mut config = Config::default();
        config.curves.push(CurveDef::Sync {
            id: "second".to_owned(),
            name: "Zweiter".to_owned(),
            profile: "standard".to_owned(),
            control: "lpc/nct6791d/control/0".to_owned(),
            offset: hwcockpit_config::SyncOffset::Absolute { percent: 0.0 },
        });
        drive(
            &mut config,
            "lpc/nct6791d/control/1",
            Mode::Curve {
                curve: "second".to_owned(),
            },
        );

        let plan = plan(&config, &a_machine());
        // Still driven: what a control does without an input is the
        // regulator's decision, not this module's.
        assert_eq!(plan.assignments.len(), 1);
        assert_eq!(
            plan.complaints,
            vec![Complaint::NotDriven {
                curve: "second".to_owned(),
                control: "lpc/nct6791d/control/0".to_owned()
            }]
        );
    }

    /// And once the other control is driven too, there is nothing to report.
    #[test]
    fn a_sync_curve_that_follows_a_driven_control_is_quiet() {
        let mut config = Config::default();
        config.curves.push(a_graph("cpu", "lpc/nct6791d/temp/0"));
        config.curves.push(CurveDef::Sync {
            id: "second".to_owned(),
            name: "Zweiter".to_owned(),
            profile: "standard".to_owned(),
            control: "lpc/nct6791d/control/0".to_owned(),
            offset: hwcockpit_config::SyncOffset::Proportional { factor: 0.8 },
        });
        drive(
            &mut config,
            "lpc/nct6791d/control/0",
            Mode::Curve {
                curve: "cpu".to_owned(),
            },
        );
        drive(
            &mut config,
            "lpc/nct6791d/control/1",
            Mode::Curve {
                curve: "second".to_owned(),
            },
        );

        let plan = plan(&config, &a_machine());
        assert_eq!(plan.complaints, Vec::new());
        assert_eq!(plan.assignments.len(), 2);
    }

    #[test]
    fn a_mix_is_built_from_its_inputs() {
        let mut config = Config::default();
        config.curves.push(a_graph("cpu", "lpc/nct6791d/temp/0"));
        config.curves.push(CurveDef::Flat {
            id: "floor".to_owned(),
            name: "Floor".to_owned(),
            profile: "standard".to_owned(),
            percent: 30.0,
            output: hwcockpit_config::Output::Percent,
        });
        config.curves.push(CurveDef::Mix {
            id: "both".to_owned(),
            name: "Both".to_owned(),
            profile: "standard".to_owned(),
            operation: MixOperation::Max,
            curves: vec!["cpu".to_owned(), "floor".to_owned()],
        });
        drive(
            &mut config,
            "lpc/nct6791d/control/0",
            Mode::Curve {
                curve: "both".to_owned(),
            },
        );

        let plan = plan(&config, &a_machine());
        let Curve::Mix { operation, inputs } = &plan.assignments[0].curve else {
            panic!("a mix should have been built");
        };
        assert_eq!(*operation, Mix::Max);
        assert_eq!(inputs.len(), 2);
    }

    /// Nothing in this module may loop, whatever it is handed - the check in
    /// `hwcockpit-config` runs before a file is stored, and a plan is also
    /// built from configurations that never went through it.
    #[test]
    fn a_mix_that_reaches_itself_is_refused_rather_than_followed() {
        let mut config = Config::default();
        config.curves.push(CurveDef::Mix {
            id: "a".to_owned(),
            name: "A".to_owned(),
            profile: "standard".to_owned(),
            operation: MixOperation::Max,
            curves: vec!["b".to_owned()],
        });
        config.curves.push(CurveDef::Mix {
            id: "b".to_owned(),
            name: "B".to_owned(),
            profile: "standard".to_owned(),
            operation: MixOperation::Max,
            curves: vec!["a".to_owned()],
        });
        drive(
            &mut config,
            "lpc/nct6791d/control/0",
            Mode::Curve {
                curve: "a".to_owned(),
            },
        );

        let plan = plan(&config, &a_machine());
        assert_eq!(plan.assignments, [] as [Assignment; 0]);
        assert_eq!(
            plan.complaints,
            vec![Complaint::Unresolvable {
                curve: "a".to_owned()
            }]
        );
        assert_eq!(plan.released.len(), 2);
    }

    /// A mix is always in percent, so an input in rpm - which the
    /// check of the file refuses - is not combined with duties when a file
    /// arrives unchecked: the mix is refused, and its control goes back to
    /// the board. The same input on its own is driven, through the fan's
    /// measurements.
    #[test]
    fn a_mix_with_an_input_in_rpm_is_refused_rather_than_built() {
        let mut config = Config::default();
        config.curves.push(in_rpm("speed", "lpc/nct6791d/temp/0"));
        config.curves.push(CurveDef::Flat {
            id: "floor".to_owned(),
            name: "Floor".to_owned(),
            profile: "standard".to_owned(),
            percent: 30.0,
            output: hwcockpit_config::Output::Percent,
        });
        config.curves.push(CurveDef::Mix {
            id: "both".to_owned(),
            name: "Both".to_owned(),
            profile: "standard".to_owned(),
            operation: MixOperation::Max,
            curves: vec!["floor".to_owned(), "speed".to_owned()],
        });
        config
            .controls
            .entry("lpc/nct6791d/control/0".to_owned())
            .or_default()
            .calibration = Some(measured());
        drive(
            &mut config,
            "lpc/nct6791d/control/0",
            Mode::Curve {
                curve: "both".to_owned(),
            },
        );
        assert!(
            hwcockpit_config::check(&config)
                .iter()
                .any(|issue| issue.code.as_deref() == Some("mix_input_rpm")),
            "a file the check refuses, and so one that only arrives unchecked"
        );

        let refused = plan(&config, &a_machine());
        assert_eq!(refused.assignments, [] as [Assignment; 0]);
        assert_eq!(
            refused.complaints,
            vec![Complaint::Unresolvable {
                curve: "both".to_owned()
            }]
        );
        assert!(
            refused
                .released
                .contains(&ControlId::new("lpc/nct6791d/control/0").expect("an id")),
            "with the board"
        );

        // The rpm curve itself, driven alone, is no trouble.
        drive(
            &mut config,
            "lpc/nct6791d/control/0",
            Mode::Curve {
                curve: "speed".to_owned(),
            },
        );
        let alone = plan(&config, &a_machine());
        assert_eq!(alone.complaints, Vec::new());
        assert!(matches!(alone.assignments[0].output, Output::Rpm(_)));
    }

    #[test]
    fn hardware_that_is_gone_is_said_once_and_the_rest_still_runs() {
        let mut config = Config::default();
        config.curves.push(a_graph("cpu", "lpc/nct6791d/temp/0"));
        config.curves.push(a_graph("water", "ext/aquaero/temp/0"));
        drive(
            &mut config,
            "lpc/nct6791d/control/0",
            Mode::Curve {
                curve: "cpu".to_owned(),
            },
        );
        drive(
            &mut config,
            "lpc/nct6791d/control/1",
            Mode::Curve {
                curve: "water".to_owned(),
            },
        );
        drive(
            &mut config,
            "usb/aquaero/control/0",
            Mode::Manual { percent: 50.0 },
        );

        let plan = plan(&config, &a_machine());
        // Both controls of this machine are still driven, including the one
        // whose sensor is missing: what a control does without a reading is
        // the regulator's decision, not this module's.
        assert_eq!(plan.assignments.len(), 2);
        assert_eq!(
            plan.complaints,
            vec![
                Complaint::NoSuchSensor {
                    curve: "water".to_owned(),
                    sensor: "ext/aquaero/temp/0".to_owned()
                },
                Complaint::NoSuchControl {
                    control: "usb/aquaero/control/0".to_owned()
                },
            ]
        );
    }

    #[test]
    fn a_control_this_build_may_not_write_is_not_driven() {
        let mut machine = a_machine();
        machine.controls[0].writable = false;
        let mut config = Config::default();
        drive(
            &mut config,
            "lpc/nct6791d/control/0",
            Mode::Manual { percent: 60.0 },
        );

        let plan = plan(&config, &machine);
        assert_eq!(plan.assignments, [] as [Assignment; 0]);
        assert_eq!(
            plan.complaints,
            vec![Complaint::NotWritable {
                control: "lpc/nct6791d/control/0".to_owned()
            }]
        );
    }

    /// No active profile is not an error and not a reason to keep driving:
    /// every control goes back to the board.
    #[test]
    fn without_a_profile_nothing_is_driven() {
        let config = Config {
            active_profile: None,
            ..Config::default()
        };

        let plan = plan(&config, &a_machine());
        assert_eq!(plan.assignments, [] as [Assignment; 0]);
        assert_eq!(plan.complaints, [] as [Complaint; 0]);
        assert_eq!(plan.released.len(), 2);
    }
}
