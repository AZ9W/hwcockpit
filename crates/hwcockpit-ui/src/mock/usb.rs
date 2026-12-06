// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The made-up machine's USB devices (`--mock-usb=`, ADR-0182), as
//! `--mock-usb=cooler`.
//!
//! An NZXT Kraken X, read under `hid/kraken-x/0` - its liquid's
//! temperature, its pump and its fans, marked "from tables" -, and an NZXT
//! GRID+ V3 the service knows by vendor and product and does not read: the
//! sensors page stands it as a line, "wird von HardwareCockpit nicht gelesen". The
//! Kraken's pump and fans are outputs as well, after the card's, marked as
//! written before they are proven on a machine and driven by no profile of
//! the made-up configuration, so that they stay with their device.
//!
//! A proof run on one of the outputs is measured by [`speed_at`]; once one
//! passed, both lose their mark (`Simulation::prove_usb`). Their readings
//! follow no duty: nothing of the made-up configuration drives them.
//!
//! `--mock-usb=firmware` is the same machine with the Kraken X of firmware
//! 4.0.2 (ADR-0288): its two outputs are not writable and marked
//! `writing: "firmware"`, and no proof run takes that mark. The cooler of
//! `--mock-usb=cooler` reports 6.2.0, the version that is written.

use serde_json::{Value, json};

use super::address::UsbWord;
use super::machine::{Probe, probe};
use super::signals::{cpu_heat, jitter, quantise, round, wave};

/// The Kraken's prefix (`KRAKEN`).
pub(crate) const KRAKEN: &str = "hid/kraken-x/0";

/// The liquid's temperature at a moment: the processor's heat a few
/// kelvin over the room, slowly (`liquid`).
fn liquid(t: f64) -> f64 {
    quantise(
        29.0 + 6.0 * cpu_heat(t) + 0.6 * wave(t, 900.0, 0.0) + 0.1 * jitter(t, 90.0),
        0.1,
    )
}

/// The Kraken's sensors, after the network's.
pub(crate) fn probes(usb: UsbWord) -> Vec<Probe> {
    if usb == UsbWord::None {
        return Vec::new();
    }
    vec![
        probe(
            &format!("{KRAKEN}/temp/liquid"),
            "temperature",
            "Liquid",
            |t| Some(liquid(t)),
        ),
        probe(&format!("{KRAKEN}/fan/pump"), "speed", "Pump", |t| {
            Some(round(
                2550.0 + 12.0 * (liquid(t) - 29.0) + 6.0 * jitter(t, 91.0),
            ))
        }),
        probe(&format!("{KRAKEN}/fan/0"), "speed", "Fans", |t| {
            Some(round(
                820.0 + 95.0 * (liquid(t) - 29.0) + 9.0 * jitter(t, 92.0),
            ))
        }),
    ]
}

/// What the cooler's pump or fans turn at for a proof run's figures: at
/// the cooler's own pace where nothing drives them, else following the duty
/// - a straight line from a floor.
pub(crate) fn speed_at(control: &str, t: f64, duty: Option<f64>, salt: f64) -> f64 {
    let pump = control.ends_with("/pump");
    let Some(duty) = duty else {
        let own = if pump {
            2550.0 + 12.0 * (liquid(t) - 29.0)
        } else {
            820.0 + 95.0 * (liquid(t) - 29.0)
        };
        return round(own + 6.0 * jitter(t, salt));
    };
    let driven = if pump {
        1500.0 + 14.0 * duty
    } else {
        400.0 + 14.0 * duty
    };
    round(driven + 6.0 * jitter(t, salt))
}

/// What `system.info` lists of the USB devices.
pub(crate) fn devices(usb: UsbWord) -> Option<Value> {
    (usb != UsbWord::None).then(|| {
        let firmware = if usb == UsbWord::Firmware {
            "4.0.2"
        } else {
            "6.2.0"
        };
        json!([
            { "name": "NZXT Kraken X", "prefix": KRAKEN, "vendor_id": 0x1e71, "product_id": 0x170e, "firmware": firmware },
            { "name": "NZXT GRID+ V3", "absent": "not_read", "vendor_id": 0x1e71, "product_id": 0x1711 },
        ])
    })
}

/// What declares its trust.
pub(crate) fn sources(usb: UsbWord) -> Option<Value> {
    (usb != UsbWord::None)
        .then(|| json!([{ "prefix": format!("{KRAKEN}/"), "trust": "from-tables" }]))
}

/// The Kraken's two outputs, after the card's, marked until proven - and, as
/// the service says of every USB device's output, with nothing to regulate them
/// once handed back (`no_firmware_automatic`, ADR-0223).
pub(crate) fn controls(usb: UsbWord) -> Vec<Value> {
    if usb == UsbWord::None {
        return Vec::new();
    }
    // A cooler of another firmware is read and never written (ADR-0288).
    let (writable, writing) = if usb == UsbWord::Firmware {
        (false, "firmware")
    } else {
        (true, "unproven")
    };
    vec![
        json!({
            "id": format!("{KRAKEN}/control/pump"),
            "name": "NZXT Kraken X Pump",
            "min_duty": 60,
            "supports_zero": false,
            "stopping_needs_release": false,
            "writable": writable,
            "no_firmware_automatic": true,
            "trust": "from-tables",
            "tachometer": format!("{KRAKEN}/fan/pump"),
            "writing": writing,
        }),
        json!({
            "id": format!("{KRAKEN}/control/0"),
            "name": "NZXT Kraken X Fans",
            "min_duty": 0,
            "supports_zero": true,
            "stopping_needs_release": false,
            "writable": writable,
            "no_firmware_automatic": true,
            "trust": "from-tables",
            "tachometer": format!("{KRAKEN}/fan/0"),
            "writing": writing,
        }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::address::{Address, ProofWord};
    use crate::mock::config::initial_config;
    use crate::mock::service::MadeUp;
    use crate::mock::signals::moment;
    use crate::mock::simulation::Simulation;
    use crate::words::Speech;

    /// What the cooler adds.
    #[test]
    fn the_cooler_brings_three_sensors_two_devices_and_two_outputs() {
        let ids: Vec<String> = probes(UsbWord::Cooler)
            .into_iter()
            .map(|probe| probe.id)
            .collect();
        assert_eq!(
            ids,
            [
                "hid/kraken-x/0/temp/liquid",
                "hid/kraken-x/0/fan/pump",
                "hid/kraken-x/0/fan/0"
            ]
        );
        assert!(probes(UsbWord::None).is_empty());
        let listed = devices(UsbWord::Cooler).expect("the devices");
        assert_eq!(listed[1]["absent"], "not_read");
        assert_eq!(devices(UsbWord::None), None);
        assert_eq!(
            sources(UsbWord::Cooler),
            Some(json!([{ "prefix": "hid/kraken-x/0/", "trust": "from-tables" }]))
        );
        assert_eq!(controls(UsbWord::Cooler).len(), 2);
        assert!(
            controls(UsbWord::Cooler)
                .iter()
                .all(|control| control["no_firmware_automatic"] == true),
            "as the service says of a USB device's outputs"
        );
    }

    /// ADR-0288: the cooler of another firmware is listed with the version
    /// it reported, and its outputs are marked and not writable.
    #[test]
    fn the_cooler_of_another_firmware_is_read_and_not_written() {
        let listed = devices(UsbWord::Firmware).expect("the devices");
        assert_eq!(listed[0]["firmware"], "4.0.2");
        assert_eq!(
            devices(UsbWord::Cooler).expect("the devices")[0]["firmware"],
            "6.2.0"
        );
        assert_eq!(probes(UsbWord::Firmware).len(), 3, "read as ever");
        let marked = controls(UsbWord::Firmware);
        assert_eq!(marked.len(), 2);
        for control in &marked {
            assert_eq!(control["writable"], false);
            assert_eq!(control["writing"], "firmware");
        }
        for control in controls(UsbWord::Cooler) {
            assert_eq!(control["writable"], true);
            assert_eq!(control["writing"], "unproven");
        }
    }

    /// The liquid round 29 °C plus the processor's heat, the pump round
    /// 2550 rpm and the fans round 820 more with the liquid.
    #[test]
    fn the_readings_follow_the_liquid() {
        let at = 1_760_252_760.0;
        let probes = probes(UsbWord::Cooler);
        let read = |index: usize| (probes[index].read)(at, &|_| 0.0).expect("a reading");
        let liquid = read(0);
        assert!((29.0..37.0).contains(&liquid), "{liquid}");
        assert!((read(1) - (2550.0 + 12.0 * (liquid - 29.0))).abs() <= 6.5);
        assert!((read(2) - (820.0 + 95.0 * (liquid - 29.0))).abs() <= 9.5);
    }

    // The cooler's outputs (ADR-0182), on the made-up machine and on the
    // made-up service's workbench.

    /// A moment to read the machine at, a whole second (`NOW`).
    const NOW: i64 = 1_790_000_000;

    /// The pump's output and the fans' (`PUMP`, `FANS_OUT`).
    fn pump() -> String {
        format!("{KRAKEN}/control/pump")
    }
    fn fans_out() -> String {
        format!("{KRAKEN}/control/0")
    }

    /// The cooler's outputs with a profile that drives both, the pump by
    /// hand at 80 % and the fans at 50 (`driven`).
    fn driven() -> Simulation {
        let mut config = serde_json::to_value(
            serde_json::from_value::<hwcockpit_config::Config>(initial_config(&*Speech::default()))
                .expect("the made-up configuration"),
        )
        .expect("a configuration");
        let active = config["active_profile"].clone();
        for profile in config["profiles"].as_array_mut().expect("profiles") {
            if profile["id"] == active {
                profile["assignments"][pump()] = json!({ "mode": "manual", "percent": 80 });
                profile["assignments"][fans_out()] = json!({ "mode": "manual", "percent": 50 });
            }
        }
        Simulation::new(
            moment(NOW),
            serde_json::from_value(config).expect("still a configuration"),
            Address {
                usb: UsbWord::Cooler,
                ..Address::default()
            },
        )
    }

    /// The outputs as a layout lists them.
    fn outputs_of(simulation: &Simulation) -> Vec<Value> {
        simulation.layout(1)["controls"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    /// What the pump's output does this second.
    fn pump_at(simulation: &Simulation) -> (Option<f64>, &'static str) {
        let (at, _) = simulation.output(&pump()).expect("the pump's output");
        simulation.readings_at(NOW).1[at]
    }

    #[test]
    fn the_outputs_come_last_the_pump_at_60_per_cent_at_least_and_both_marked() {
        let controls = outputs_of(&driven());
        let last = &controls[controls.len() - 2..];
        assert_eq!(
            last.iter()
                .map(|control| control["id"].clone())
                .collect::<Vec<_>>(),
            [json!(pump()), json!(fans_out())]
        );
        assert_eq!(last[0]["min_duty"], 60);
        assert_eq!(last[0]["supports_zero"], false);
        assert_eq!(last[1]["supports_zero"], true);
        assert!(last.iter().all(|control| control["writing"] == "unproven"));
        assert!(last.iter().all(|control| control["writable"] == true));
        assert_eq!(last[0]["tachometer"], format!("{KRAKEN}/fan/pump"));
    }

    #[test]
    fn the_outputs_stay_with_the_cooler_while_it_is_unproven_whatever_the_profile_says() {
        let simulation = driven();
        assert_eq!(simulation.unproven(), [pump(), fans_out()]);
        assert_eq!(simulation.unchecked(), Vec::<String>::new());
        assert_eq!(pump_at(&simulation), (None, "hardware"));
    }

    #[test]
    fn the_outputs_follow_the_profile_once_the_cooler_is_proven() {
        let mut simulation = driven();
        simulation.prove_usb();
        assert_eq!(simulation.unproven(), Vec::<String>::new());
        assert!(
            outputs_of(&simulation)
                .iter()
                .all(|control| control.get("writing").is_none())
        );
        assert_eq!(pump_at(&simulation), (Some(80.0), "manual"));
    }

    /// ADR-0250, as the planner runs it: a curve whose sensor is gone runs
    /// the fans' output at full, there being nothing to hand it back to -
    /// and at the fixed duty stored for it, where there is one.
    #[test]
    fn a_blind_curve_runs_the_cooler_s_output_at_full_unless_a_fixed_duty_is_stored() {
        let blind = |on_error: Value| {
            let mut config = serde_json::to_value(driven().config().clone()).expect("a config");
            config["curves"]
                .as_array_mut()
                .expect("curves")
                .push(json!({
                    "id": "lost", "name": "Lost", "type": "graph", "sensor": "gone/temp/0",
                    "points": [[30, 20], [80, 100]]
                }));
            let active = config["active_profile"].clone();
            for profile in config["profiles"].as_array_mut().expect("profiles") {
                if profile["id"] == active {
                    profile["assignments"][fans_out()] =
                        json!({ "mode": "curve", "curve": "lost" });
                }
            }
            if !on_error.is_null() {
                config["controls"][fans_out()] = json!({ "on_error": on_error });
            }
            let mut simulation = Simulation::new(
                moment(NOW),
                serde_json::from_value(config).expect("still a configuration"),
                Address {
                    usb: UsbWord::Cooler,
                    ..Address::default()
                },
            );
            simulation.prove_usb();
            let (at, _) = simulation.output(&fans_out()).expect("the fans' output");
            simulation.readings_at(NOW).1[at]
        };
        assert_eq!(blind(Value::Null), (Some(100.0), "blind"));
        assert_eq!(blind(json!({ "fixed": 45 })), (Some(45.0), "blind"));
    }

    /// The start of the made-up service, in milliseconds.
    const AT: u64 = 1_790_000_000_000;

    fn cooler(proof: ProofWord) -> MadeUp {
        MadeUp::keeping(
            AT,
            &*Speech::default(),
            Address {
                usb: UsbWord::Cooler,
                proof,
                ..Address::default()
            },
        )
        .expect("the made-up service")
    }

    /// Runs the made-up proof of the fans' output to its end, the clock
    /// moved on in steps of 50 ms; what it answered at the start.
    fn proved(made: &mut MadeUp) -> Value {
        let started = made.prove(&fans_out(), None, AT, true).expect("begun");
        for ms in (0..=20_000).step_by(50) {
            made.advance(AT + ms);
        }
        started
    }

    #[test]
    fn an_identification_before_the_proof_is_refused_with_unproven() {
        let refused = cooler(ProofWord::Passes)
            .identify(&fans_out(), AT)
            .expect_err("refused");
        assert_eq!(refused.message, "unsupported");
        assert_eq!(
            refused.data.and_then(|data| data.get("reason").cloned()),
            Some(json!("unproven"))
        );
    }

    #[test]
    fn the_proof_passes_drives_to_full_and_takes_the_marks_away_from_both_outputs() {
        let mut made = cooler(ProofWord::Passes);
        let started = proved(&mut made);
        assert_eq!(started["duty"], 100);
        assert_eq!(started["tachometer"], format!("{KRAKEN}/fan/0"));
        let (_, end) = made.progress_since(0).last().expect("its end").clone();
        assert_eq!(end["state"], "done");
        let rpm = |key: &str| end[key].as_f64().unwrap_or(f64::NAN);
        assert!(rpm("driven_rpm") > rpm("before_rpm"), "{end}");
        assert!(
            end["record"]
                .as_str()
                .is_some_and(|record| record.contains("# Device:   NZXT Kraken X")),
            "{end}"
        );
        assert!(
            end["record_file"]
                .as_str()
                .is_some_and(|file| file.starts_with("proof-kraken-x-0-")),
            "{end}"
        );
        assert_eq!(made.relisted(), 1);
        let layout = made.layout();
        let marks: Vec<Option<&Value>> = layout["controls"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|control| {
                control["id"]
                    .as_str()
                    .is_some_and(|id| id.starts_with("hid/"))
            })
            .map(|control| control.get("writing"))
            .collect();
        assert_eq!(marks, [None, None]);
    }

    #[test]
    fn the_proof_under_fails_ends_with_did_not_move_and_the_marks_stay() {
        let mut made = cooler(ProofWord::Fails);
        proved(&mut made);
        let (_, end) = made.progress_since(0).last().expect("its end").clone();
        assert_eq!(end["problem"], "did_not_move");
        assert_eq!(made.relisted(), 0);
        let layout = made.layout();
        assert!(
            layout["controls"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|control| control["id"]
                    .as_str()
                    .is_some_and(|id| id.starts_with("hid/")))
                .all(|control| control["writing"] == "unproven"),
            "{layout}"
        );
    }
}
