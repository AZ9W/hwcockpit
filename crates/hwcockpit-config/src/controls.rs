// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a control does with the duty its curve asks for (F-005), and what it
//! does when its curve has nothing to say (ADR-0025).
//!
//! Only what the control loop applies is stored.

#[cfg(feature = "schema")]
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Everything stored about one control, addressed by its identifier.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ControlConfig {
    /// A name given by the user, in place of the one the hardware reports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Speed sensor that belongs to this control (F-003).
    ///
    /// Stored rather than applied: the interface shows the fan of a control
    /// beside its duty. The loop does not need it. A successful calibration
    /// sets it to the sensor it measured by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paired_sensor: Option<String>,
    /// What the fan does in the case, as the person who heard it said
    /// (ADR-0018).
    ///
    /// The hardware cannot tell: a header is numbered, not labelled "CPU".
    /// Absent is no role at all, not a guess. The setup decides by it which
    /// curve a fan follows. One role is more than a label: a pump never
    /// stands still and is never calibrated, whatever else is stored
    /// (ADR-0019).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<FanRole>,
    /// How the duty of the curve is shaped before it is written.
    #[serde(default)]
    pub params: ControlParams,
    /// What this fan was measured to do (F-004).
    ///
    /// Absent until somebody has measured it, and that is not a detail: it is
    /// what decides whether a curve may work in rpm at all (F-017). Nothing
    /// here can be looked up - start duty, stop duty and the speeds between
    /// belong to one fan in one machine with one cable. A document in which
    /// a curve in rpm drives a control without one is refused (`validate.rs`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calibration: Option<Calibration>,
    /// Whether this control may stand still at 0 % (F-031, F-032).
    ///
    /// Three values, and each of them is a different sentence. `true` and
    /// `false` are decisions somebody made. Absent is not a decision at all,
    /// and then the hardware answers: on a mainboard header nought is off, on
    /// a graphics card zero RPM is a feature that is switched on. Storing a
    /// default here instead would turn the hardware's answer into a decision
    /// nobody made (`security-model.md`, 2.3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zero_rpm_allowed: Option<bool>,
    /// What the fan does when its curve has no valid reading (ADR-0025).
    ///
    /// Absent is the board's own control, the default: the fan goes
    /// back to the hardware until the reading returns. A fixed duty is above
    /// nought, at most a hundred and not below `params.minimum`; anything
    /// else is refused at `controls[<id>].on_error.fixed` (`validate.rs`). A
    /// pump runs at full whatever this says (ADR-0019).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_error: Option<OnError>,
    /// Whether somebody has said that no pump hangs on this header
    /// (ADR-0066).
    ///
    /// The protection of ADR-0019 hangs entirely on [`role`](Self::role), and
    /// a header says nothing about what is plugged into it: a mainboard
    /// connector reports that it can output nought, which is true of the chip
    /// and says nothing about the AIO pump on the other end. A pump nobody
    /// gave the role to could therefore be calibrated - and calibration drives
    /// an output down until it stops, by design and while nobody watches. It
    /// is the one path on which a pump stands still without anybody wanting it
    /// to.
    ///
    /// So calibration asks for this first. `Some(true)` is somebody having
    /// answered "no pump here"; absent is nobody having been asked, and then
    /// the answer is no. `Some(false)` is the same refusal said out loud - a
    /// header somebody marked as a pump belongs in [`role`](Self::role), and
    /// the validation says so.
    ///
    /// **A fact and not a permission**, which is why it is not called
    /// `calibration_allowed`: what was recorded is what somebody knows about
    /// their case, and a later decision about 0 % can rest on the same
    /// sentence without the name having to be rewritten.
    ///
    /// Curves are untouched by this. A curve point at 0 % is something a
    /// person typed on a page that shows what follows from it; the difference
    /// is who chose the value (ADR-0066).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pump_ruled_out: Option<bool>,
}

/// What a control does without a reading (ADR-0025).
///
/// Written `"hardware_auto"` or `{"fixed": 80}` (`data-model.md`, section
/// 3).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum OnError {
    /// Back to the board's own control until the reading returns.
    HardwareAuto,
    /// A fixed duty in percent - at least the control's minimum, never
    /// nought.
    Fixed(f32),
}

/// What a fan does in the case (ADR-0018).
///
/// Front, rear, top and side fans are all `Case` - to the regulation they
/// are the same, and where exactly one sits is what its name is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum FanRole {
    /// The fan on the processor's cooler.
    Cpu,
    /// A fan that moves air through the case.
    Case,
    /// A fan on the radiator of a liquid cooler.
    Radiator,
    /// The pump of a liquid cooler (ADR-0019).
    ///
    /// Not a fan with another curve: it must never stand still, and it is
    /// never calibrated, because a calibration runs down to a standstill.
    /// The planner, the check of the file and `calibration.start` all hold
    /// to that, whichever way a change arrives.
    Pump,
}

impl FanRole {
    /// Whether this is the pump, which must never stand still (ADR-0019).
    #[must_use]
    pub fn is_pump(self) -> bool {
        self == Self::Pump
    }
}

/// Whether the file lets an output stand still (F-031, ADR-0225), where
/// the hardware can stop and the output is not a pump - those two the
/// callers ask themselves, as each knows them differently.
///
/// What somebody decided in [`ControlConfig::zero_rpm_allowed`] holds. Where
/// nobody decided, the hardware answers: on a mainboard header nought is
/// off, on a graphics card - `stopping_needs_release` - zero RPM is a
/// feature that waits for a release. With one exception: the fan with the
/// role "CPU" stands still only where somebody allowed it, because it is
/// the one fan whose stopping heats the processor at once (ADR-0225).
/// Shared by the planner, the check of the heat and the window, so that
/// what the window shows is what the loop does.
#[must_use]
pub fn allowed_to_stand(entry: Option<&ControlConfig>, stopping_needs_release: bool) -> bool {
    match entry.and_then(|entry| entry.zero_rpm_allowed) {
        Some(decided) => decided,
        None => !stopping_needs_release && entry.and_then(|entry| entry.role) != Some(FanRole::Cpu),
    }
}

/// The parameters of F-005, in the order the loop applies them.
///
/// Every one of them is optional in the file and absent means "do nothing",
/// which is the same rule the engine follows: a control nobody has configured
/// follows its curve exactly.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ControlParams {
    /// Added to whatever the curve says.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub offset: f32,
    /// Duty the control never goes below while running.
    ///
    /// Raised to the hardware minimum when the two disagree: a chip that
    /// cannot drive below thirty percent is not argued with.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub minimum: f32,
    /// Largest increase per **second**, if the rise is to be limited.
    ///
    /// Per second and not per pass of the control loop. A pass is not a unit:
    /// its length is `general.cycle_ms`, and the loop waits that *after* doing
    /// its work, so the same number meant a different ramp on every machine
    /// and even on the same one under load (ADR-0060). No file
    /// is converted: the unit changed before any release, and the schema
    /// stayed at version 1 ([`crate::CURRENT_SCHEMA_VERSION`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step_up: Option<f32>,
    /// Largest decrease per **second**, if the fall is to be limited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step_down: Option<f32>,
    /// Duty needed to get the fan turning from standstill.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<f32>,
    /// Duty below which the fan is stopped instead of run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop: Option<f32>,
    /// How long a fan stays started or stopped before it may change again,
    /// in seconds (ADR-0205): [`crate::CONTROL_HOLD_S`] where it is absent.
    ///
    /// Without it a fan whose curve sits on its stop threshold starts and
    /// stops every second. Nought switches it off for this output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hold_s: Option<f32>,
}

/// What a fan was measured to do (F-004).
///
/// The shape of `data-model.md`, section 3: the two duties at which it
/// starts and gives up, the speeds at either end, and the measured curve
/// between them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Calibration {
    /// Lowest duty that gets the fan turning from standstill, in percent.
    pub start: f32,
    /// Duty at which a turning fan gives up, in percent.
    ///
    /// Lower than `start` on essentially every fan - that difference is the
    /// fan's own hysteresis, and it is why both numbers are measured.
    pub stop: f32,
    /// Speed at the lowest duty at which it still turned.
    pub rpm_min: u32,
    /// Speed at full duty.
    pub rpm_max: u32,
    /// Duty and speed at each measured point, from low to high.
    ///
    /// Written as pairs - `[40, 900]` - so the file stays readable when a fan
    /// has twenty of them.
    pub table: Vec<(f32, u32)>,
}

/// Whether a number is nought, for leaving it out of the file.
///
/// Free functions rather than `Option` for these two: a zero offset and a zero
/// minimum mean exactly what an absent one means, and an interface that had to
/// tell `null` from `0` for them would be making a distinction that does not
/// exist.
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde requires this signature for skip_serializing_if"
)]
fn is_zero(value: &f32) -> bool {
    *value == 0.0
}

#[cfg(test)]
mod on_error_tests {
    use super::*;

    /// The two spellings of `data-model.md`, and absent for the default.
    #[test]
    fn the_error_behaviour_is_read_as_written() {
        let board: ControlConfig =
            serde_json::from_str(r#"{ "on_error": "hardware_auto" }"#).expect("read");
        assert_eq!(board.on_error, Some(OnError::HardwareAuto));
        let fixed: ControlConfig =
            serde_json::from_str(r#"{ "on_error": { "fixed": 80 } }"#).expect("read");
        assert_eq!(fixed.on_error, Some(OnError::Fixed(80.0)));
        assert_eq!(
            serde_json::to_value(&fixed).expect("write")["on_error"],
            serde_json::json!({ "fixed": 80.0 })
        );
        let nothing: ControlConfig = serde_json::from_str("{}").expect("read");
        assert_eq!(nothing.on_error, None);
        assert!(
            serde_json::to_value(&nothing)
                .expect("write")
                .get("on_error")
                .is_none()
        );
        assert!(serde_json::from_str::<ControlConfig>(r#"{ "on_error": "hold" }"#).is_err());
    }

    /// Never nought, never below the control's minimum (ADR-0025).
    #[test]
    fn a_fixed_duty_is_at_least_the_minimum_and_never_nought() {
        let with = |percent: f32, minimum: f32| {
            let mut config = crate::Config::default();
            config.controls.insert(
                "lpc/x/control/1".to_owned(),
                ControlConfig {
                    on_error: Some(OnError::Fixed(percent)),
                    params: ControlParams {
                        minimum,
                        ..ControlParams::default()
                    },
                    ..ControlConfig::default()
                },
            );
            crate::check(&config)
                .into_iter()
                .map(|issue| issue.path)
                .collect::<Vec<_>>()
        };
        assert_eq!(with(80.0, 25.0), Vec::<String>::new());
        assert_eq!(
            with(0.0, 0.0),
            vec!["controls[lpc/x/control/1].on_error.fixed"]
        );
        assert_eq!(
            with(20.0, 25.0),
            vec!["controls[lpc/x/control/1].on_error.fixed"]
        );
        assert_eq!(
            with(120.0, 0.0),
            vec!["controls[lpc/x/control/1].on_error.fixed"]
        );
    }
}

#[cfg(test)]
mod standing_tests {
    use super::*;

    fn with(role: Option<FanRole>, zero_rpm_allowed: Option<bool>) -> ControlConfig {
        ControlConfig {
            role,
            zero_rpm_allowed,
            ..ControlConfig::default()
        }
    }

    /// ADR-0225: undecided is "may" on a header and "may not" on a
    /// card - and "may not" for the processor's fan wherever it hangs; a
    /// decision holds either way.
    #[test]
    fn a_processor_fan_stands_still_only_where_somebody_allowed_it() {
        assert!(allowed_to_stand(None, false), "a header nobody configured");
        assert!(!allowed_to_stand(None, true), "a card nobody released");
        let case = with(Some(FanRole::Case), None);
        assert!(allowed_to_stand(Some(&case), false));

        let processor = with(Some(FanRole::Cpu), None);
        assert!(!allowed_to_stand(Some(&processor), false));
        assert!(!allowed_to_stand(Some(&processor), true));

        let allowed = with(Some(FanRole::Cpu), Some(true));
        assert!(allowed_to_stand(Some(&allowed), false));
        assert!(allowed_to_stand(Some(&allowed), true));
        let forbidden = with(Some(FanRole::Case), Some(false));
        assert!(!allowed_to_stand(Some(&forbidden), false));
    }
}
