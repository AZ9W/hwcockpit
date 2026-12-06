// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Whether the made-up board is one whose embedded controller the service
//! has a map for (ADR-0181).
//!
//! `--mock-ec=asus`: the made-up board is a ROG CROSSHAIR VIII HERO, which
//! the service's table lists, so `system.info` says `listed` with the prefix
//! `ec/asus`, and the settings page has the switch "Sensoren des Embedded
//! Controllers lesen". It starts off, as the service ships it: `state:
//! "off"`, and no sensor of the EC in the layout. Switched on - which takes
//! the right "Verwalten", so with `--mock-rights=manage` - the next layout
//! carries five of the EC's sensors - the water in and out of a loop, the
//! VRM, the chipset and the flow - and `state: "reading"`; switched off
//! again, they leave it. They come after the SMU table's, as the service's
//! EC source is opened after the hardware.
//!
//! Without the word the board is the test machine's ASUS P8Z77-I DELUXE,
//! which the table does not list: `state: "unlisted"`, and no switch.

use serde_json::{Value, json};

use super::address::EcWord;
use super::machine::{Probe, probe};
use super::signals::{cpu_heat, cpu_load, jitter, quantise, wave};

/// The prefix the EC's sensors start with (`EC_PREFIX`).
pub(crate) const EC_PREFIX: &str = "ec/asus";

/// The board the firmware names under `asus`, as its SMBIOS table would
/// (`LISTED_BOARD`).
pub(crate) const LISTED_BOARD: (&str, &str) = ("ASUSTeK COMPUTER INC.", "ROG CROSSHAIR VIII HERO");

/// The loop's water as it enters the radiator: slow, some degrees over the
/// room.
fn water_in(t: f64) -> f64 {
    quantise(30.0 + 5.0 * cpu_heat(t) + 0.5 * wave(t, 840.0, 0.0), 1.0)
}

/// Five of the Hero's twelve, under the names the service gives them:
/// whole degrees, as the EC reports them, and the flow in
/// litres an hour - 42 pulses a litre a minute, so steps of 60/42.
pub(crate) fn probes(ec: EcWord) -> Vec<Probe> {
    if ec == EcWord::None {
        return Vec::new();
    }
    vec![
        probe(
            &format!("{EC_PREFIX}/temp/chipset"),
            "temperature",
            "Chipset",
            |t| Some(quantise(52.0 + 2.0 * wave(t, 600.0, 0.0), 1.0)),
        ),
        probe(
            &format!("{EC_PREFIX}/temp/vrm"),
            "temperature",
            "VRM",
            |t| {
                Some(quantise(
                    44.0 + 14.0 * cpu_load(t) + 0.4 * jitter(t, 120.0),
                    1.0,
                ))
            },
        ),
        probe(
            &format!("{EC_PREFIX}/flow/water"),
            "flow",
            "Water Flow",
            |t| {
                Some(quantise(
                    (84.0 + 2.0 * jitter(t, 121.0)).round() * (60.0 / 42.0),
                    0.01,
                ))
            },
        ),
        probe(
            &format!("{EC_PREFIX}/temp/water-in"),
            "temperature",
            "Water In",
            |t| Some(water_in(t)),
        ),
        probe(
            &format!("{EC_PREFIX}/temp/water-out"),
            "temperature",
            "Water Out",
            |t| Some(quantise(water_in(t) - 3.0 + 0.4 * wave(t, 300.0, 0.0), 1.0)),
        ),
    ]
}

/// What `system.info` says of the EC: unlisted on the test
/// machine's board, and on the listed one `off` or `reading` as the switch
/// stands.
pub(crate) fn info(ec: EcWord, on: bool) -> Value {
    if ec == EcWord::None {
        return json!({ "listed": false, "state": "unlisted" });
    }
    json!({
        "listed": true,
        "model": "ROG_CROSSHAIR_VIII_HERO",
        "state": if on { "reading" } else { "off" },
        "prefix": EC_PREFIX,
    })
}

#[cfg(test)]
mod tests {
    //! The board as the address names it, and the switch through
    //! `config.put`.

    use super::*;
    use crate::mock::address::{Address, RightsWord};
    use crate::mock::service::MadeUp;
    use crate::words::Speech;

    const NOW: u64 = 1_790_000_000_000;

    fn opened(ec: EcWord, rights: RightsWord) -> MadeUp {
        MadeUp::keeping(
            NOW,
            &*Speech::default(),
            Address {
                rights,
                ec,
                ..Address::default()
            },
        )
        .expect("the made-up service")
    }

    fn ec_sensors(service: &MadeUp) -> Vec<String> {
        service.layout()["sensors"]
            .as_array()
            .expect("sensors")
            .iter()
            .filter_map(|sensor| sensor["id"].as_str())
            .filter(|id| id.starts_with(EC_PREFIX))
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn it_is_unlisted_on_the_test_machine_s_board_and_nothing_of_it_is_offered() {
        let service = opened(EcWord::None, RightsWord::Manage);
        let info = service.info(NOW);
        assert_eq!(
            info["embedded_controller"],
            json!({ "listed": false, "state": "unlisted" })
        );
        assert_eq!(info["board"]["product"], "P8Z77-I DELUXE");
        assert_eq!(ec_sensors(&service), Vec::<String>::new());
    }

    #[test]
    fn it_is_listed_and_off_on_the_rog_board_with_no_sensor_in_the_layout() {
        let service = opened(EcWord::Asus, RightsWord::Operate);
        let info = service.info(NOW);
        assert_eq!(info["board"]["product"], LISTED_BOARD.1);
        assert_eq!(info["embedded_controller"], self::info(EcWord::Asus, false));
        assert_eq!(ec_sensors(&service), Vec::<String>::new());
    }

    #[test]
    fn it_refuses_the_switch_without_the_right_to_manage_and_names_the_right() {
        let mut service = opened(EcWord::Asus, RightsWord::Operate);
        let refused = service
            .switch("embedded_controller", true, NOW)
            .expect_err("refused");
        assert_eq!(refused.message, "unauthorized");
        assert_eq!(refused.data, Some(json!({ "required": "manage" })));
        assert_eq!(service.info(NOW)["embedded_controller"]["state"], "off");
    }

    #[test]
    fn it_offers_its_sensors_once_switched_on_and_takes_them_back_once_off() {
        let mut service = opened(EcWord::Asus, RightsWord::Manage);
        let before = service.layout()["layout"].clone();
        service
            .switch("embedded_controller", true, NOW)
            .expect("stored");
        assert_eq!(service.info(NOW)["embedded_controller"]["state"], "reading");
        assert_eq!(
            ec_sensors(&service),
            [
                "ec/asus/temp/chipset",
                "ec/asus/temp/vrm",
                "ec/asus/flow/water",
                "ec/asus/temp/water-in",
                "ec/asus/temp/water-out",
            ]
        );
        assert_ne!(service.layout()["layout"], before);
        service
            .switch("embedded_controller", false, NOW)
            .expect("stored");
        assert_eq!(service.info(NOW)["embedded_controller"]["state"], "off");
        assert_eq!(ec_sensors(&service), Vec::<String>::new());
    }
}
