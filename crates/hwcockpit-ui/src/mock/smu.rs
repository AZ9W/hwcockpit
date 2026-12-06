// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The made-up AMD processor's SMU table (ADR-0183).
//!
//! Under `--mock-cpu=amd` the made-up Ryzen is a Matisse, whose table layout
//! the service knows: `system.info` says `processor.smu` with `offered`,
//! off as the service ships it - `state: "off"`, and no sensor of the table
//! in the layout. Switched on, the layout carries the six values of version
//! `0x00240903` under the processor's prefix, after the hardware's sensors,
//! and `state: "reading"` names each one's sensor. The made-up table passes
//! the service's check of its memory clock (`check` in
//! `crates/hwcockpitd/src/smu.rs`): 1600 MHz, half the 3200 MT/s of the
//! made-up AMD's modules (`AMD_MEMORY_MODULES` in `machine.rs`).
//!
//! **The switch is the settings page's**: `general.smu_table`, stored with
//! `config.put` by somebody with the right "Verwalten" (`MadeUp::put`); the
//! simulation reads it from the stored configuration (`Simulation::smu_on`),
//! and switching it is a new layout.
//!
//! On the Intel there is no `smu` at all, as the service says none for a
//! processor that is not AMD's.

use serde_json::{Value, json};

use super::address::CpuWord;
use super::machine::{Probe, probe};
use super::signals::{cpu_heat, cpu_load, jitter, quantise, wave};

/// The made-up table's version: Zen 2's (`SMU_VERSION`).
pub(crate) const SMU_VERSION: u32 = 0x0024_0903;

/// The memory clock in MHz: half the made-up AMD's modules' 3200 MT/s
/// (`MEMORY_CLOCK`).
pub(crate) const MEMORY_CLOCK: f64 = 1600.0;

/// The six values, under the names and in the order the service offers them
/// (`Quantity` in `crates/hwcockpit-hw/src/cpu/smu.rs`): TDC and
/// EDC climbing with the load, the three clocks standing still at the
/// modules' half, and the SoC a few degrees over the room. None but on the
/// made-up Ryzen.
pub(crate) fn probes(cpu: CpuWord) -> Vec<Probe> {
    if cpu != CpuWord::Amd {
        return Vec::new();
    }
    vec![
        probe("cpu/0/current/tdc", "current", "CPU TDC", |t| {
            Some(quantise(
                4.0 + 52.0 * cpu_load(t) + 0.3 * jitter(t, 90.0),
                0.001,
            ))
        }),
        probe("cpu/0/current/edc", "current", "CPU EDC", |t| {
            Some(quantise(
                14.0 + 70.0 * cpu_load(t) + 0.6 * jitter(t, 91.0),
                0.001,
            ))
        }),
        probe("cpu/0/clock/fabric", "clock", "Fabric", |_| {
            Some(MEMORY_CLOCK)
        }),
        probe("cpu/0/clock/uncore", "clock", "Uncore", |_| {
            Some(MEMORY_CLOCK)
        }),
        probe("cpu/0/clock/memory", "clock", "Memory", |_| {
            Some(MEMORY_CLOCK)
        }),
        probe("cpu/0/temp/soc", "temperature", "SoC", |t| {
            Some(quantise(
                38.0 + 6.0 * cpu_heat(t) + 0.4 * wave(t, 420.0, 0.0),
                0.25,
            ))
        }),
    ]
}

/// What `system.info` says of the table: nothing on the Intel; on the made-up
/// Ryzen, offered, and `off` or `reading` as the switch stands.
pub(crate) fn info(cpu: CpuWord, on: bool) -> Option<Value> {
    if cpu != CpuWord::Amd {
        return None;
    }
    if !on {
        return Some(json!({ "offered": true, "state": "off", "code_name": "matisse" }));
    }
    Some(json!({
        "offered": true,
        "state": "reading",
        "code_name": "matisse",
        "version": SMU_VERSION,
        "tdc": "cpu/0/current/tdc",
        "edc": "cpu/0/current/edc",
        "fabric_clock": "cpu/0/clock/fabric",
        "uncore_clock": "cpu/0/clock/uncore",
        "memory_clock": "cpu/0/clock/memory",
        "soc_temperature": "cpu/0/temp/soc",
    }))
}

#[cfg(test)]
mod tests {
    //! What `system.info` and the layout say with the switch off and on, and
    //! the switch refused without the right "Verwalten" as the settings page
    //! stores it.

    use super::*;
    use crate::mock::address::Address;
    use crate::mock::service::MadeUp;
    use crate::words::Speech;

    /// A moment to read the machine at, in milliseconds.
    const NOW: u64 = 1_790_000_000_000;

    /// The table's sensors, in the order the service offers them.
    const TABLE: [&str; 6] = [
        "cpu/0/current/tdc",
        "cpu/0/current/edc",
        "cpu/0/clock/fabric",
        "cpu/0/clock/uncore",
        "cpu/0/clock/memory",
        "cpu/0/temp/soc",
    ];

    fn opened(cpu: CpuWord) -> MadeUp {
        MadeUp::keeping(
            NOW,
            &*Speech::default(),
            Address {
                cpu,
                ..Address::default()
            },
        )
        .expect("the made-up service")
    }

    fn table_sensors(service: &MadeUp) -> Vec<String> {
        service.layout()["sensors"]
            .as_array()
            .expect("sensors")
            .iter()
            .filter_map(|sensor| sensor["id"].as_str())
            .filter(|id| TABLE.contains(id))
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn it_is_nothing_on_the_intel_and_offers_nothing() {
        assert_eq!(info(CpuWord::Intel, true), None);
        assert!(probes(CpuWord::Intel).is_empty());
        let mut service = opened(CpuWord::Intel);
        assert!(service.info(NOW)["processor"].get("smu").is_none());
        service.switch_smu(true);
        assert_eq!(table_sensors(&service), Vec::<String>::new());
    }

    #[test]
    fn it_is_offered_and_off_on_the_made_up_ryzen_with_no_sensor_in_the_layout() {
        let service = opened(CpuWord::Amd);
        assert_eq!(
            service.info(NOW)["processor"]["smu"],
            json!({ "offered": true, "state": "off", "code_name": "matisse" })
        );
        assert_eq!(table_sensors(&service), Vec::<String>::new());
    }

    #[test]
    fn it_offers_its_six_values_once_switched_on_and_takes_them_back_once_off() {
        let mut service = opened(CpuWord::Amd);
        service.switch_smu(true);
        let smu = &service.info(NOW)["processor"]["smu"];
        assert_eq!(smu["state"], "reading");
        assert_eq!(smu["version"], SMU_VERSION);
        let named: Vec<&str> = [
            "tdc",
            "edc",
            "fabric_clock",
            "uncore_clock",
            "memory_clock",
            "soc_temperature",
        ]
        .iter()
        .filter_map(|field| smu[*field].as_str())
        .collect();
        assert_eq!(named, TABLE);
        assert_eq!(table_sensors(&service), TABLE);
        // After the hardware's, and read in every frame.
        let layout = service.layout();
        let ids: Vec<&str> = layout["sensors"]
            .as_array()
            .expect("sensors")
            .iter()
            .filter_map(|sensor| sensor["id"].as_str())
            .collect();
        let soc = ids.iter().position(|id| *id == "cpu/0/temp/soc");
        let custom = ids.iter().position(|id| *id == "custom/cpu-avg");
        assert!(soc < custom, "{ids:?}");
        let (_, frame) = service.tick(NOW + 1000).expect("a frame");
        let s = frame["s"].as_array().expect("readings");
        assert_eq!(s.len(), ids.len());
        let fabric = ids.iter().position(|id| *id == "cpu/0/clock/fabric");
        assert_eq!(fabric.map(|at| s[at].clone()), Some(json!(1600)));
        let read: hwcockpit_ipc::SystemInfo =
            serde_json::from_value(service.info(NOW)).expect("the protocol's type");
        assert!(read.processor.and_then(|processor| processor.smu).is_some());

        service.switch_smu(false);
        assert_eq!(service.info(NOW)["processor"]["smu"]["state"], "off");
        assert_eq!(table_sensors(&service), Vec::<String>::new());
    }

    #[test]
    fn it_refuses_the_switch_without_the_right_to_manage_and_names_the_right() {
        let mut service = opened(CpuWord::Amd);
        let refused = service
            .switch("smu_table", true, NOW)
            .expect_err("refused without the right");
        assert_eq!(refused.message, "unauthorized");
        assert_eq!(refused.data, Some(json!({ "required": "manage" })));
        assert_eq!(service.info(NOW)["processor"]["smu"]["state"], "off");
        let mut managing = MadeUp::keeping(
            NOW,
            &*Speech::default(),
            Address {
                cpu: CpuWord::Amd,
                rights: crate::mock::address::RightsWord::Manage,
                ..Address::default()
            },
        )
        .expect("the made-up service");
        managing
            .switch("smu_table", true, NOW)
            .expect("stored with the right");
        assert_eq!(managing.info(NOW)["processor"]["smu"]["state"], "reading");
    }

    #[test]
    fn its_memory_clock_passes_the_service_s_check_against_the_made_up_modules() {
        let info = opened(CpuWord::Amd).info(NOW);
        let speeds: Vec<f64> = info["memory_modules"]
            .as_array()
            .expect("modules")
            .iter()
            .filter(|module| module["bytes"].as_u64().unwrap_or(0) > 0)
            .filter_map(|module| module["configured"].as_f64())
            .collect();
        assert_eq!(speeds, [MEMORY_CLOCK * 2.0, MEMORY_CLOCK * 2.0]);
    }
}
