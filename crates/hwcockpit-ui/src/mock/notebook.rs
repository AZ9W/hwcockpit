// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Whether the made-up machine is an ASUS notebook whose fans the service
//! reads through the firmware (ADR-0185).
//!
//! - `none`, without the parameter: the test machine's ASUS board, a
//!   desktop without the firmware's interface, so `system.info`'s
//!   `notebook_fans` says `no_interface` (`no_class`), and nothing is
//!   offered.
//! - `asus`: the notebook, listed - its two fans in the layout from the
//!   start, without a switch, under `acpi/asus/fan/cpu` and
//!   `acpi/asus/fan/gpu`: the CPU fan at 3600 rpm throughout, the second
//!   round 3500 and moving with the load, in steps of 100 rpm as the
//!   firmware gives them.
//! - `asus-unlisted`: another ASUS notebook, not listed - the settings page
//!   offers "Lüfter über die ASUS-Firmware lesen", off as the service ships
//!   it. Switching it takes the right "Verwalten"; switched on, the next
//!   layout carries the CPU fan and the middle fan, marked "from tables",
//!   and `state: "reading"`; switched off, they leave it.
//!
//! The board's Super I/O chip stays, so that the window keeps outputs to
//! show beside the fans. The fans come after the EC's in the layout, as the
//! service opens their source last.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use serde_json::{Value, json};

use super::address::NotebookWord;
use super::machine::{Probe, probe};
use super::signals::{cpu_load, jitter, quantise};

/// The prefix the fans start with (`NOTEBOOK_PREFIX`).
pub(crate) const NOTEBOOK_PREFIX: &str = "acpi/asus";

/// The maker every ASUS firmware names (`MAKER`).
const MAKER: &str = "ASUSTeK COMPUTER INC.";

/// The board each notebook's firmware names, as its SMBIOS table would.
pub(crate) fn board(notebook: NotebookWord) -> Option<Value> {
    let product = match notebook {
        NotebookWord::Asus => "S5606MA",
        NotebookWord::AsusUnlisted => "UX3405MA",
        NotebookWord::None => return None,
    };
    Some(json!({ "maker": MAKER, "product": product }))
}

/// A speed as the firmware gives it: whole hundreds of rpm (`hundreds`).
fn hundreds(rpm: f64) -> f64 {
    quantise(rpm, 100.0)
}

/// The fans the made-up firmware reports, under the names the service gives
/// them.
pub(crate) fn probes(notebook: NotebookWord) -> Vec<Probe> {
    let id = |key: &str| format!("{NOTEBOOK_PREFIX}/fan/{key}");
    match notebook {
        NotebookWord::Asus => vec![
            probe(&id("cpu"), "speed", "CPU Fan", |_| Some(3600.0)),
            probe(&id("gpu"), "speed", "Fan 2", |t| {
                Some(hundreds(
                    3300.0 + 300.0 * cpu_load(t) + 40.0 * jitter(t, 185.0),
                ))
            }),
        ],
        NotebookWord::AsusUnlisted => vec![
            probe(&id("cpu"), "speed", "CPU Fan", |t| {
                Some(hundreds(2600.0 + 1400.0 * cpu_load(t)))
            }),
            probe(&id("mid"), "speed", "Middle Fan", |t| {
                Some(hundreds(
                    2200.0 + 1000.0 * cpu_load(t) + 40.0 * jitter(t, 186.0),
                ))
            }),
        ],
        NotebookWord::None => Vec::new(),
    }
}

/// Whether the fans are read whatever the switch says: on a listed model.
pub(crate) fn listed(notebook: NotebookWord) -> bool {
    notebook == NotebookWord::Asus
}

/// What `system.info` says of the notebook's fans: `reading` on the listed
/// notebook, `off` or `reading` on the other as the switch stands, and
/// `no_interface` on the test machine's board.
pub(crate) fn info(notebook: NotebookWord, on: bool) -> Value {
    let Some(board) = board(notebook) else {
        return json!({
            "maker": MAKER,
            "model": "P8Z77-I DELUXE",
            "listed": false,
            "state": "no_interface",
            "reason": "no_class",
        });
    };
    let listed = listed(notebook);
    let reading = listed || on;
    let mut info = json!({
        "maker": board["maker"],
        "model": board["product"],
        "listed": listed,
        "firmware": if listed { "S5606MA.318" } else { "UX3405MA.305" },
    });
    if listed {
        info["same_firmware"] = json!(true);
    }
    info["state"] = json!(if reading { "reading" } else { "off" });
    if reading {
        info["sensors"] = probes(notebook)
            .iter()
            .map(|probe| json!(probe.id))
            .collect();
    }
    info
}

/// The trust the fans of a model not listed are declared at while they are
/// read: "from tables". The listed notebook's declare nothing.
pub(crate) fn sources(notebook: NotebookWord, on: bool) -> Vec<Value> {
    if notebook == NotebookWord::AsusUnlisted && on {
        vec![json!({ "prefix": format!("{NOTEBOOK_PREFIX}/"), "trust": "from-tables" })]
    } else {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::address::{Address, RightsWord};
    use crate::mock::service::MadeUp;
    use crate::words::Speech;

    const NOW: u64 = 1_790_000_000_000;

    fn opened(notebook: NotebookWord, rights: RightsWord) -> MadeUp {
        MadeUp::keeping(
            NOW,
            &*Speech::default(),
            Address {
                rights,
                notebook,
                ..Address::default()
            },
        )
        .expect("the made-up service")
    }

    fn fans(service: &MadeUp) -> Vec<String> {
        service.layout()["sensors"]
            .as_array()
            .expect("sensors")
            .iter()
            .filter_map(|sensor| sensor["id"].as_str())
            .filter(|id| id.starts_with(NOTEBOOK_PREFIX))
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn they_are_not_there_on_the_test_machine_s_board() {
        let service = opened(NotebookWord::None, RightsWord::Manage);
        let info = service.info(NOW);
        assert_eq!(info["notebook_fans"]["listed"], false);
        assert_eq!(info["notebook_fans"]["state"], "no_interface");
        assert_eq!(info["notebook_fans"]["reason"], "no_class");
        assert_eq!(fans(&service), Vec::<String>::new());
    }

    #[test]
    fn they_are_read_on_the_listed_notebook_from_the_start_without_a_switch() {
        let service = opened(NotebookWord::Asus, RightsWord::Operate);
        let info = service.info(NOW);
        assert_eq!(info["board"]["product"], "S5606MA");
        assert_eq!(info["notebook_fans"], self::info(NotebookWord::Asus, false));
        assert_eq!(info["notebook_fans"]["state"], "reading");
        assert_eq!(info["notebook_fans"]["same_firmware"], true);
        assert_eq!(fans(&service), ["acpi/asus/fan/cpu", "acpi/asus/fan/gpu"]);
        assert!(info.get("sources").is_none());
    }

    #[test]
    fn the_cpu_fan_reads_3600_and_the_second_round_3500_in_hundreds() {
        let probes = probes(NotebookWord::Asus);
        let none = |_: usize| 0.0;
        #[expect(clippy::cast_precision_loss, reason = "seconds since 1970")]
        let start = (NOW / 1000) as f64;
        for t in [start, start + 37.0, start + 600.0] {
            assert_eq!((probes[0].read)(t, &none), Some(3600.0));
            let rpm = (probes[1].read)(t, &none).expect("a reading");
            assert!(
                rpm % 100.0 == 0.0 && (3300.0..=3600.0).contains(&rpm),
                "{rpm}"
            );
        }
    }

    #[test]
    fn they_are_off_on_another_asus_notebook_and_the_switch_needs_manage() {
        let mut service = opened(NotebookWord::AsusUnlisted, RightsWord::Operate);
        let info = service.info(NOW);
        assert_eq!(info["notebook_fans"]["listed"], false);
        assert_eq!(info["notebook_fans"]["state"], "off");
        assert_eq!(fans(&service), Vec::<String>::new());
        let refused = service
            .switch("asus_firmware_fans", true, NOW)
            .expect_err("refused");
        assert_eq!(refused.data, Some(json!({ "required": "manage" })));
        assert_eq!(service.info(NOW)["notebook_fans"]["state"], "off");
    }

    #[test]
    fn they_come_once_switched_on_marked_from_tables_and_go_once_off() {
        let mut service = opened(NotebookWord::AsusUnlisted, RightsWord::Manage);
        service
            .switch("asus_firmware_fans", true, NOW)
            .expect("stored");
        let info = service.info(NOW);
        assert_eq!(info["notebook_fans"]["state"], "reading");
        assert_eq!(fans(&service), ["acpi/asus/fan/cpu", "acpi/asus/fan/mid"]);
        assert_eq!(
            info["sources"],
            json!([{ "prefix": "acpi/asus/", "trust": "from-tables" }])
        );
        service
            .switch("asus_firmware_fans", false, NOW)
            .expect("stored");
        assert_eq!(service.info(NOW)["notebook_fans"]["state"], "off");
        assert_eq!(fans(&service), Vec::<String>::new());
        assert!(service.info(NOW).get("sources").is_none());
    }
}
