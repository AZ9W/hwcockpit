// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What keeps an output with its board or its device once a profile drives
//! it: the parts that "Lüfter dieser Kurve" reads (`owed_by`,
//! `proof_owed_by`, `consent_owed_by`, `calibration_owed_by`, `Waits`,
//! `consent_asked`, `tachometer_of`), and what the stored configuration says
//! of an output (`Known`, built out of the draft).
//!
//! In the order the service asks (`assign` in
//! `crates/hwcockpit-engine/src/plan.rs`): the consent to a chip's first
//! takeover (ADR-0173), the device's proof (ADR-0182, ADR-0188), the
//! calibration (ADR-0173). Each reads what the status's lists say and what the
//! description and the layout already say, because an output given a curve just
//! now is in the status's lists only from their next poll.
//!
//! The control page's cards and their pieces are `outputs.rs` (`state_of`)
//! and `pages/control/`.

use hwcockpit_config::{Config, FanRole};
use hwcockpit_ipc::{ChipInfo, ControlInfo, SystemStatus};

use crate::pages::graphics::unit::proof_opens_writing;

/// One thing an output waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wait {
    Consent,
    Proof,
    Calibration,
}

/// The status's lists of waiting outputs and the chips the description asks
/// about, by their prefixes (`Waits`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Waits {
    pub(crate) unchecked: Vec<String>,
    /// The outputs that wait for a consent of their own (ADR-0252): from
    /// the status alone, as whether somebody agreed to one is kept by the
    /// service and said nowhere else.
    pub(crate) uncheckable: Vec<String>,
    pub(crate) awaiting: Vec<String>,
    pub(crate) asking: Vec<String>,
    pub(crate) unproven: Vec<String>,
}

impl Waits {
    /// What the status and the description say, as the curve editor reads
    /// them; nothing from a service that sends none of it.
    pub(crate) fn of(status: Option<&SystemStatus>, chips: &[ChipInfo]) -> Self {
        Self {
            unchecked: status.map_or_else(Vec::new, |status| status.unchecked.clone()),
            uncheckable: status.map_or_else(Vec::new, |status| status.uncheckable.clone()),
            awaiting: status.map_or_else(Vec::new, |status| status.awaiting_consent.clone()),
            asking: consent_asked(chips),
            unproven: status.map_or_else(Vec::new, |status| status.unproven.clone()),
        }
    }
}

/// The prefixes of the chips the description marks as waiting for consent
/// to their first takeover, in its order.
pub(crate) fn consent_asked(chips: &[ChipInfo]) -> Vec<String> {
    chips
        .iter()
        .filter(|chip| chip.consent.as_deref() == Some("awaiting"))
        .map(|chip| chip.prefix.clone())
        .collect()
}

/// What the stored configuration says of an output (`Known`), read out of
/// the draft: the page edits none of it, so draft and
/// stored document say the same.
#[derive(Clone, Copy)]
pub(crate) struct Known<'a> {
    pub(crate) config: Option<&'a Config>,
    /// What an output is called: the given name, else the hardware's.
    pub(crate) name: &'a dyn Fn(&ControlInfo) -> String,
}

impl Known<'_> {
    /// What an output is called.
    pub(crate) fn display_name(&self, control: &ControlInfo) -> String {
        (self.name)(control)
    }

    fn entry(&self, id: &str) -> Option<&hwcockpit_config::ControlConfig> {
        self.config.and_then(|config| config.controls.get(id))
    }

    /// Whether it was measured (`calibration`).
    pub(crate) fn calibrated(&self, id: &str) -> bool {
        self.entry(id)
            .is_some_and(|entry| entry.calibration.is_some())
    }

    /// What somebody said it is (`role`).
    pub(crate) fn role(&self, id: &str) -> Option<FanRole> {
        self.entry(id).and_then(|entry| entry.role)
    }

    /// The tachometer it is paired with, as stored (`tachometer`).
    pub(crate) fn tachometer(&self, id: &str) -> Option<&str> {
        self.entry(id)
            .and_then(|entry| entry.paired_sensor.as_deref())
    }
}

/// The speed sensor an output is paired with, or the hardware's
/// (`tachometer_of`, F-003).
pub(crate) fn tachometer_of(control: &ControlInfo, known: &Known<'_>) -> Option<String> {
    known
        .tachometer(&control.id)
        .map(str::to_owned)
        .or_else(|| control.tachometer.clone())
}

/// Whether an output waits for its device's proof run: the status lists it,
/// or it is a USB device's output the layout marks.
pub(crate) fn proof_owed_by(control: &ControlInfo, unproven: &[String]) -> bool {
    unproven.contains(&control.id)
        || (control.id.starts_with("hid/") && control.writing.as_deref() == Some("unproven"))
}

/// Whether an output waits for consent to its chip's first takeover
/// (`consent_owed_by`): the status lists it, or its chip is asked about.
pub(crate) fn consent_owed_by(
    control: &ControlInfo,
    awaiting: &[String],
    asking: &[String],
) -> bool {
    awaiting.contains(&control.id)
        || asking
            .iter()
            .any(|prefix| control.id.starts_with(&format!("{prefix}/")))
}

/// Whether an output waits for its calibration: the status lists it, or the
/// planner's own test holds - an unproven chip, not a USB device's nor a
/// card's cooler, a speed sensor, no pump, and no stored calibration.
pub(crate) fn calibration_owed_by(
    control: &ControlInfo,
    unchecked: &[String],
    known: &Known<'_>,
) -> bool {
    if unchecked.contains(&control.id) {
        return true;
    }
    control.writing.as_deref() == Some("unproven")
        && !control.id.starts_with("hid/")
        && !control.id.starts_with("gpu/")
        && tachometer_of(control, known).is_some()
        && known.role(&control.id) != Some(FanRole::Pump)
        && !known.calibrated(&control.id)
}

/// Everything that keeps an output with its board or its device once a
/// profile drives it, in the service's order; empty where the
/// mode applies at once.
pub(crate) fn owed_by(control: &ControlInfo, waits: &Waits, known: &Known<'_>) -> Vec<Wait> {
    let mut owed = Vec::new();
    // The consent to the chip, or to the output alone where nothing can
    // check it beforehand (ADR-0252) - one word for both.
    if consent_owed_by(control, &waits.awaiting, &waits.asking)
        || waits.uncheckable.contains(&control.id)
    {
        owed.push(Wait::Consent);
    }
    if proof_owed_by(control, &waits.unproven) || proof_opens_writing(control) {
        owed.push(Wait::Proof);
    }
    if calibration_owed_by(control, &waits.unchecked, known) {
        owed.push(Wait::Calibration);
    }
    owed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn control(id: &str, extra: &serde_json::Value) -> ControlInfo {
        let mut value = serde_json::json!({
            "id": id, "name": id, "min_duty": 0.0, "supports_zero": true,
            "stopping_needs_release": false, "writable": true
        });
        if let (Some(base), Some(more)) = (value.as_object_mut(), extra.as_object()) {
            base.extend(more.clone());
        }
        serde_json::from_value(value).expect("a control")
    }

    /// The three waits in the service's order, each read from the status
    /// and from what the description and the layout say.
    #[test]
    fn an_output_waits_in_the_service_s_order() {
        let name = |control: &ControlInfo| control.name.clone();
        let known = Known {
            config: None,
            name: &name,
        };
        let side = control(
            "lpc/nct6798d/pwm/2",
            &serde_json::json!({ "writing": "unproven", "tachometer": "lpc/nct6798d/fan/2" }),
        );
        let none = Waits::default();
        assert_eq!(owed_by(&side, &none, &known), [Wait::Calibration]);
        let asked = Waits {
            asking: vec!["lpc/nct6798d".to_owned()],
            ..Waits::default()
        };
        assert_eq!(
            owed_by(&side, &asked, &known),
            [Wait::Consent, Wait::Calibration]
        );
        let card = control(
            "gpu/nvidia/0/cooler/0",
            &serde_json::json!({ "writable": false, "writing": "unproven" }),
        );
        assert_eq!(owed_by(&card, &none, &known), [Wait::Proof]);
        let plain = control("lpc/nct6798d/pwm/0", &serde_json::json!({}));
        assert_eq!(owed_by(&plain, &none, &known).len(), 0);
        let listed = Waits {
            unchecked: vec!["lpc/nct6798d/pwm/0".to_owned()],
            ..Waits::default()
        };
        assert_eq!(owed_by(&plain, &listed, &known), [Wait::Calibration]);
    }

    /// ADR-0252: an output the status lists as waiting for a consent of its
    /// own waits for consent, as one whose chip is asked about; not before
    /// the status says so, as whether a consent is stored is the service's
    /// to know.
    #[test]
    fn an_output_the_status_lists_for_a_consent_of_its_own_waits_for_consent() {
        let name = |control: &ControlInfo| control.name.clone();
        let known = Known {
            config: None,
            name: &name,
        };
        let pump = control(
            "lpc/it8688e/control/3",
            &serde_json::json!({ "writing": "unproven" }),
        );
        assert_eq!(owed_by(&pump, &Waits::default(), &known).len(), 0);
        let listed = Waits {
            uncheckable: vec!["lpc/it8688e/control/3".to_owned()],
            ..Waits::default()
        };
        assert_eq!(owed_by(&pump, &listed, &known), [Wait::Consent]);
    }

    // The cases of "what keeps an output with its board or its device once a
    // profile drives it" and "the chips the control page asks about", the
    // test above did not hold.

    const CHIP: &str = "lpc/nct6798d/control/1";
    const FAN: &str = "lpc/nct6798d/fan/1";
    const DEVICE: &str = "hid/kraken-x/0/control/0";

    /// What the file's `known()` says: nothing stored.
    fn nothing(test: impl FnOnce(&Known<'_>)) {
        let name = |control: &ControlInfo| control.id.clone();
        test(&Known {
            config: None,
            name: &name,
        });
    }

    /// What `known({ ... })` says: this entry stored for the output.
    fn stored(id: &str, entry: &serde_json::Value, test: impl FnOnce(&Known<'_>)) {
        let config = crate::curves::fixtures::a_config(serde_json::json!({
            "controls": { id: entry }
        }));
        let name = |control: &ControlInfo| control.id.clone();
        test(&Known {
            config: Some(&config),
            name: &name,
        });
    }

    /// "owes it with a paired sensor as well, and not without one".
    #[test]
    fn owes_it_with_a_paired_sensor_as_well_and_not_without_one() {
        let output = control(CHIP, &serde_json::json!({ "writing": "unproven" }));
        nothing(|known| assert!(!calibration_owed_by(&output, &[], known)));
        stored(
            CHIP,
            &serde_json::json!({ "paired_sensor": FAN }),
            |known| {
                assert!(calibration_owed_by(&output, &[], known));
            },
        );
    }

    /// "owes none for a pump, a calibrated output, a proven chip or a USB
    /// device's output".
    #[test]
    fn owes_none_for_a_pump_a_calibrated_output_a_proven_chip_or_a_usb_device_s_output() {
        let output = control(
            CHIP,
            &serde_json::json!({ "writing": "unproven", "tachometer": FAN }),
        );
        stored(CHIP, &serde_json::json!({ "role": "pump" }), |known| {
            assert!(!calibration_owed_by(&output, &[], known));
        });
        stored(
            CHIP,
            &serde_json::json!({ "calibration": {
                "start": 30, "stop": 20, "rpm_min": 500, "rpm_max": 1500,
                "table": [[20, 500], [60, 1000], [100, 1500]]
            } }),
            |known| assert!(!calibration_owed_by(&output, &[], known)),
        );
        nothing(|known| {
            assert!(!calibration_owed_by(
                &control(CHIP, &serde_json::json!({ "tachometer": FAN })),
                &[],
                known
            ));
            assert!(!calibration_owed_by(
                &control(
                    DEVICE,
                    &serde_json::json!({ "writing": "unproven", "tachometer": FAN })
                ),
                &[],
                known
            ));
        });
    }

    /// "owes a graphics card's cooler no calibration, before its proof or
    /// after it (ADR-0188)".
    #[test]
    fn owes_a_graphics_card_s_cooler_no_calibration_before_its_proof_or_after_it() {
        const CARD: &str = "gpu/nvidia/0/cooler/0";
        let unproven = control(
            CARD,
            &serde_json::json!({ "writing": "unproven", "writable": false,
                                 "tachometer": "gpu/nvidia/0/fan/0" }),
        );
        let writable = ControlInfo {
            writable: true,
            ..unproven.clone()
        };
        let none = Waits::default();
        nothing(|known| {
            assert!(!calibration_owed_by(&unproven, &[], known));
            assert!(!calibration_owed_by(&writable, &[], known));
            // Its proof it does owe (ADR-0190), and nothing once that has
            // made it writable.
            assert_eq!(owed_by(&unproven, &none, known), [Wait::Proof]);
            assert_eq!(owed_by(&writable, &none, known), []);
            // What the status lists still counts, as for every output.
            assert!(calibration_owed_by(&unproven, &[CARD.to_owned()], known));
        });
    }

    /// "owes a USB device's output its proof alone, and nothing once it is
    /// proven".
    #[test]
    fn owes_a_usb_device_s_output_its_proof_alone_and_nothing_once_it_is_proven() {
        let none = Waits::default();
        nothing(|known| {
            assert_eq!(
                owed_by(
                    &control(
                        DEVICE,
                        &serde_json::json!({ "writing": "unproven", "tachometer": FAN })
                    ),
                    &none,
                    known
                ),
                [Wait::Proof]
            );
            assert_eq!(
                owed_by(
                    &control(DEVICE, &serde_json::json!({ "tachometer": FAN })),
                    &none,
                    known
                ),
                []
            );
        });
    }

    /// The two chips of "the chips the control page asks about": one behind
    /// an EC window, asking or not as `consent` says, and the board's.
    fn chips(consent: Option<&str>) -> Vec<ChipInfo> {
        serde_json::from_value(serde_json::json!([
            { "model": "NCT6798D", "prefix": "lpc/nct6798d", "writable": true,
              "trust": "read-verified" },
            { "model": "NCT6687D", "prefix": "lpc/nct6687d", "writable": true,
              "trust": "from-tables", "consent": consent }
        ]))
        .expect("chips")
    }

    /// The consent is asked once per chip that waits, by the prefix alone, as
    /// the waits are read by it - the page's band names the chip from the
    /// description's own entry (`bands.rs`).
    #[test]
    fn asks_once_per_chip_that_waits() {
        assert_eq!(consent_asked(&chips(Some("awaiting"))), ["lpc/nct6687d"]);
    }

    /// "asks nothing once the consent is given, nor of a chip that asks
    /// nothing".
    #[test]
    fn asks_nothing_once_the_consent_is_given_nor_of_a_chip_that_asks_nothing() {
        assert_eq!(consent_asked(&chips(Some("given"))), Vec::<String>::new());
        assert_eq!(consent_asked(&chips(None)), Vec::<String>::new());
    }
}
