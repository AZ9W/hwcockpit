// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the page works out to put fans on a curve and take them off, under
//! "Lüfter dieser Kurve" (ADR-0193).
//!
//! Every curve belongs to one profile, so the fans of a curve are the
//! outputs that follow it there, and the selection behind "+" adds to that
//! profile and to no other. This is what that selection says of each output
//! before anything is ticked: what it does in that profile now, whether it
//! can be written at all, and what it will wait for - read off the draft,
//! not what is stored, so that an output moved a moment ago follows its new
//! curve here as it does in the list. What the service decides is only
//! said, never decided here (`assign` in `crates/hwcockpit-engine/src/plan.rs`).
//!
//! Which profiles a curve is offered to, and which curves are shown, is
//! `profile_tabs.rs`'s, with the tabs.

use hwcockpit_config::{Config, Mode};
use hwcockpit_ipc::ControlInfo;

use crate::owed::{Known, Wait, Waits, owed_by};
use crate::pages::graphics::unit::proof_opens_writing;
use crate::pages::overview::figures::short;

/// One output as the selection offers it (`Offer`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Offer {
    /// The output's identifier, which is what is ticked.
    pub(crate) id: String,
    /// What it is called on screen.
    pub(crate) name: String,
    /// What the profile tells it in the draft; `auto` where it names nothing.
    pub(crate) mode: Mode,
    /// The name of the curve it follows there, where that is another one:
    /// ticking it moves it.
    pub(crate) follows: Option<String>,
    /// Whether this build only reads it, and no proof would change that: it
    /// cannot be ticked, and the row says why.
    pub(crate) read_only: bool,
    /// What it will wait for once a profile drives it, in the service's
    /// order.
    pub(crate) owed: Vec<Wait>,
}

/// Every output of the machine that does not follow this curve in that
/// profile yet, in the order of the layout, with what the selection says of
/// it. The outputs that follow it already stand under "Lüfter
/// dieser Kurve" with their bin, and are left out.
pub(crate) fn offers_of(
    curve: &str,
    config: Option<&Config>,
    profile: Option<&str>,
    controls: &[ControlInfo],
    waits: &Waits,
    known: &Known<'_>,
) -> Vec<Offer> {
    let assignments = config
        .and_then(|config| {
            config
                .profiles
                .iter()
                .find(|each| Some(each.id.as_str()) == profile)
        })
        .map(|profile| &profile.assignments);
    let curve_name = |id: &str| {
        config
            .and_then(|config| config.curves.iter().find(|each| each.id() == id))
            .map_or_else(|| short(id), |each| each.name().to_owned())
    };
    controls
        .iter()
        .filter_map(|control| {
            let mode = assignments
                .and_then(|assignments| assignments.get(&control.id))
                .cloned()
                .unwrap_or(Mode::Auto);
            if matches!(&mode, Mode::Curve { curve: followed } if followed == curve) {
                return None;
            }
            let read_only = !control.writable && !proof_opens_writing(control);
            let follows = match &mode {
                Mode::Curve { curve } => Some(curve_name(curve)),
                _ => None,
            };
            Some(Offer {
                id: control.id.clone(),
                name: known.display_name(control),
                mode,
                follows,
                read_only,
                owed: if read_only {
                    Vec::new()
                } else {
                    owed_by(control, waits, known)
                },
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A default configuration with these parts of it in place.
    fn config_with(parts: &serde_json::Value) -> Config {
        let mut base = serde_json::to_value(Config::default()).expect("a configuration");
        if let (Some(base), Some(parts)) = (base.as_object_mut(), parts.as_object()) {
            base.extend(parts.clone());
        }
        serde_json::from_value(base).expect("a configuration")
    }
    const FRONT: &str = "lpc/nct6798d/pwm/0";
    const REAR: &str = "lpc/nct6798d/pwm/1";
    const SIDE: &str = "lpc/nct6798d/pwm/2";
    const FAN: &str = "lpc/nct6798d/fan/2";
    const CARD: &str = "gpu/nvidia/0/cooler/0";
    const PUMP: &str = "hid/kraken-x/0/control/0";
    const READ: &str = "gpu/amd/0/fan/0";

    /// c1 "Leise" is on the workbench; in p1 FRONT follows it and REAR c2.
    pub(crate) fn config() -> Config {
        config_with(&serde_json::json!({
            "curves": [
                { "type": "graph", "id": "c1", "name": "Leise", "profile": "p1",
                  "sensor": "temp/0", "points": [[30, 20], [70, 60]] },
                { "type": "graph", "id": "c2", "name": "Laut", "profile": "p1",
                  "sensor": "temp/0", "points": [[30, 20], [70, 60]] }
            ],
            "profiles": [
                { "id": "p1", "name": "Ausgewogen", "assignments": {
                    FRONT: { "mode": "curve", "curve": "c1" },
                    REAR: { "mode": "curve", "curve": "c2" },
                    PUMP: { "mode": "manual", "percent": 70 }
                } },
                { "id": "p2", "name": "Leistung", "assignments": {} }
            ],
            "active_profile": "p1"
        }))
    }

    fn control(id: &str, name: &str, extra: &serde_json::Value) -> ControlInfo {
        let mut value = serde_json::json!({
            "id": id, "name": name, "min_duty": 0.0, "supports_zero": true,
            "stopping_needs_release": false, "writable": true
        });
        if let (Some(base), Some(more)) = (value.as_object_mut(), extra.as_object()) {
            base.extend(more.clone());
        }
        serde_json::from_value(value).expect("a control")
    }

    fn controls() -> Vec<ControlInfo> {
        vec![
            control(FRONT, "CPU Fan", &serde_json::json!({})),
            control(REAR, "System Fan #1", &serde_json::json!({})),
            control(
                SIDE,
                "System Fan #2",
                &serde_json::json!({ "writing": "unproven", "tachometer": FAN }),
            ),
            control(
                CARD,
                "GPU Fan",
                &serde_json::json!({ "writable": false, "writing": "unproven" }),
            ),
            control(
                PUMP,
                "Kraken",
                &serde_json::json!({ "writing": "unproven" }),
            ),
            control(
                READ,
                "Radeon Fan",
                &serde_json::json!({ "writable": false }),
            ),
        ]
    }

    fn offered(profile: &str, from: &Config, waits: &Waits) -> Vec<Offer> {
        let name = |control: &ControlInfo| control.name.clone();
        let known = Known {
            config: Some(from),
            name: &name,
        };
        offers_of("c1", Some(from), Some(profile), &controls(), waits, &known)
    }

    fn one<'a>(offers: &'a [Offer], id: &str) -> &'a Offer {
        offers.iter().find(|offer| offer.id == id).expect("offered")
    }

    /// What follows the curve is left out, the rest in
    /// the layout's order; in a profile naming nothing, everything.
    #[test]
    fn what_follows_the_curve_is_left_out() {
        let config = config();
        let none = Waits::default();
        let ids: Vec<String> = offered("p1", &config, &none)
            .into_iter()
            .map(|offer| offer.id)
            .collect();
        assert_eq!(ids, [REAR, SIDE, CARD, PUMP, READ]);
        assert_eq!(offered("p2", &config, &none).len(), controls().len());
    }

    /// The curve an output follows is named; its mode is the draft's, `auto`
    /// where the profile names nothing.
    #[test]
    fn the_curve_an_output_follows_is_named() {
        let config = config();
        let none = Waits::default();
        let p1 = offered("p1", &config, &none);
        assert_eq!(one(&p1, REAR).follows.as_deref(), Some("Laut"));
        assert_eq!(one(&offered("p2", &config, &none), REAR).follows, None);
        assert_eq!(one(&p1, PUMP).mode, Mode::Manual { percent: 70.0 });
        assert_eq!(one(&p1, SIDE).mode, Mode::Auto);
    }

    /// Greyed where only read, and waiting for nothing then; a card's cooler
    /// waits for its proof, a chip's output for its calibration until one is
    /// stored, a USB device's for its device's proof; the status's lists
    /// count as well.
    #[test]
    fn what_an_output_waits_for_is_said() {
        let config = config();
        let none = Waits::default();
        let p1 = offered("p1", &config, &none);
        assert!(one(&p1, READ).read_only);
        assert_eq!(one(&p1, READ).owed.len(), 0);
        assert!(!one(&p1, CARD).read_only);
        assert_eq!(one(&p1, CARD).owed, [Wait::Proof]);
        assert_eq!(one(&p1, SIDE).owed, [Wait::Calibration]);
        let mut calibrated = config.clone();
        calibrated.controls.insert(
            SIDE.to_owned(),
            serde_json::from_value(serde_json::json!({
                "calibration": { "start": 30, "stop": 20, "rpm_min": 400,
                                 "rpm_max": 1600, "table": [[20, 400], [100, 1600]] }
            }))
            .expect("an entry"),
        );
        assert_eq!(one(&offered("p1", &calibrated, &none), SIDE).owed.len(), 0);
        assert_eq!(one(&p1, PUMP).owed, [Wait::Proof]);
        let listed = Waits {
            unchecked: vec![REAR.to_owned()],
            ..Waits::default()
        };
        assert_eq!(
            one(&offered("p1", &config, &listed), REAR).owed,
            [Wait::Calibration]
        );
    }

    /// Nothing without a layout; everything without a profile.
    #[test]
    fn nothing_is_offered_without_a_layout() {
        let config = config();
        let name = |control: &ControlInfo| control.name.clone();
        let known = Known {
            config: Some(&config),
            name: &name,
        };
        let none = Waits::default();
        assert_eq!(
            offers_of("c1", Some(&config), Some("p1"), &[], &none, &known).len(),
            0
        );
        assert_eq!(
            offers_of("c1", None, None, &controls(), &none, &known).len(),
            controls().len()
        );
    }
}
