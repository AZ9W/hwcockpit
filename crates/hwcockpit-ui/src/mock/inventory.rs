// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the made-up service answers about its drives and its interfaces -
//! `drives` and `interfaces`, as `storage.list` and `network.list` answer,
//! the SATA port's drive by `--mock-drive=` and the wireless interface by
//! `--mock-wifi=` (ADR-0157) - and the battery of `--mock-battery=`
//! (ADR-0186): the notebook's on mains, the same unplugged, one in no
//! unit, the notebook's nearly empty and critical, its sensors under
//! `battery/0`, or two, the second's under `battery/1` - last of the
//! hardware's - and `system.info`'s `batteries`.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use serde_json::{Value, json};

use super::address::{BatteryWord, DriveWord, WifiWord};
use super::machine::Probe;
use super::signals::{cpu_heat, cpu_load, disk_activity, jitter, number, quantise, round};

/// A gibibyte, in bytes.
pub(super) const GIB: f64 = 1_073_741_824.0;

/// So many gibibytes in whole bytes: what Windows counts a drive letter in
/// (`gib`).
pub(super) fn gib(count: f64) -> Value {
    number(round(count * GIB))
}

/// So many mebibytes in whole bytes (`mib`).
pub(super) fn mib(count: f64) -> f64 {
    count * 1024.0 * 1024.0
}

/// One partition as `storage.list` names it (`partition`).
pub(super) fn partition(number_of: u32, bytes: f64, kind: &str, letter: Option<&str>) -> Value {
    let mut partition = json!({ "number": number_of, "bytes": number(bytes), "kind": kind });
    if let Some(letter) = letter {
        partition["letter"] = json!(letter);
    }
    partition
}

/// One row of an NVMe drive's health page (`nvme`).
fn nvme(key: &str, quantity: &str, raw: f64) -> Value {
    json!({ "key": key, "quantity": quantity, "raw": number(raw) })
}

/// The drives as `storage.list` answers, read at `now_ms`; `started` is
/// the second the made-up service started (`drives`): the NVMe drive with
/// two letters, the SATA port's drive with one, and a card reader with no
/// medium. In `limited` the SATA port's drive answered nothing (`silent`).
pub(crate) fn drives(now_ms: u64, started: i64, drive: DriveWord, silent: bool) -> Value {
    #[expect(clippy::cast_precision_loss, reason = "milliseconds since 1970")]
    let now = now_ms as f64;
    let t = (now / 1000.0).floor();
    #[expect(clippy::cast_precision_loss, reason = "seconds since 1970")]
    let since = t - started as f64;
    let temperature = round(36.0 + 9.0 * disk_activity(t) + 3.0 * cpu_heat(t));
    let ssd = json!({
        "prefix": "storage/0",
        "number": 0,
        "model": "Samsung SSD 970 EVO Plus 500GB",
        "serial": "S0000000000000A",
        "bus": "nvme",
        "bytes": 500_107_862_016_u64,
        "removable": false,
        "spins": false,
        "volumes": [
            { "letter": "C", "total": gib(250.0), "free": gib(61.3) },
            { "letter": "D", "total": gib(214.9), "free": gib(133.6) },
        ],
        "firmware": "2B2QEXM7",
        "partition_style": "gpt",
        "partitions": [
            partition(1, mib(100.0), "efi", None),
            partition(2, mib(16.0), "reserved", None),
            partition(3, round(250.0 * GIB) + mib(8.0), "data", Some("C")),
            partition(4, mib(750.0), "recovery", None),
            partition(5, round(214.9 * GIB) + mib(8.0), "data", Some("D")),
        ],
        "warning": 85,
        "critical": 86,
        "read_at": number(now - 23_000.0),
        "attributes": [
            nvme("critical-warning", "flags", 0.0),
            nvme("composite-temperature", "kelvin", temperature + 273.0),
            nvme("available-spare", "percent", 100.0),
            nvme("available-spare-threshold", "percent", 10.0),
            nvme("percentage-used", "percent", 3.0),
            nvme("data-read", "bytes", quantise(41.9e12 + 2.9e6 * since, 512_000.0)),
            nvme("data-written", "bytes", quantise(28.4e12 + 1.6e6 * since, 512_000.0)),
            nvme("host-reads", "count", 512_874_331.0),
            nvme("host-writes", "count", 398_120_442.0),
            nvme("controller-busy-time", "minutes", 1_284.0),
            nvme("power-cycles", "count", 1_906.0),
            nvme("power-on-hours", "hours", 9_412.0),
            nvme("unsafe-shutdowns", "count", 57.0),
            nvme("media-errors", "count", 0.0),
            nvme("error-log-entries", "count", 2_118.0),
            nvme("warning-temperature-time", "minutes", 0.0),
            nvme("critical-temperature-time", "minutes", 0.0),
        ],
    });
    // The SATA port's drive: the hard disk, or what `--mock-drive=` puts
    // there (`drive.rs`).
    #[expect(clippy::cast_precision_loss, reason = "seconds since 1970")]
    let disk = super::drive::sata(now, t, started as f64, drive, silent);
    // A card reader with no card in it: no size, no letter, no table and no
    // sensor, and `medium: false` - or a USB stick in its place under
    // `stick` (`drive.rs`).
    let reader = if drive == DriveWord::Stick {
        super::drive::stick()
    } else {
        json!({
            "prefix": "storage/2",
            "number": 2,
            "model": "Generic STORAGE DEVICE",
            "bus": "usb",
            "removable": true,
            "medium": false,
            "why": "drive_silent",
        })
    };
    json!({ "drives": [ssd, disk, reader] })
}

/// The link speeds of the wireless interface while it is associated, in
/// bits a second (`WIRELESS_IN`, `WIRELESS_OUT`): what an HE radio with two
/// streams on an 80-MHz channel reports a room away from its access point.
pub(super) const WIRELESS_IN: f64 = 573.5e6;
pub(super) const WIRELESS_OUT: f64 = 480.4e6;

/// The network interfaces as `network.list` answers (`interfaces`): the
/// wired one connected, and the wireless one as `wifi` has it - associated
/// with nothing, or connected on channel 116 naming its standard or, under
/// `withheld`, why it names none (ADR-0157). Associated, the adapter is one
/// whose radio can do that: the machine's own is an 802.11n card for
/// 2.4 GHz.
pub(crate) fn interfaces(wifi: WifiWord) -> Value {
    let wireless = if wifi.associated() {
        let mut wireless = json!({
            "prefix": "network/1",
            "number": 1,
            "name": "WLAN",
            "adapter": "Intel(R) Wi-Fi 6 AX200 160MHz",
            "medium": "wireless",
            "connected": true,
            "link_in": number(WIRELESS_IN),
            "link_out": number(WIRELESS_OUT),
            "channel": 116,
        });
        if wifi == WifiWord::Withheld {
            wireless["standard_missing"] = json!("location");
        } else {
            wireless["standard"] = json!("wifi6");
        }
        wireless
    } else {
        json!({
            "prefix": "network/1",
            "number": 1,
            "name": "WLAN",
            "adapter": "Qualcomm Atheros AR9485WB-EG Wireless Network Adapter",
            "medium": "wireless",
            "connected": false,
        })
    };
    json!({
        "interfaces": [
            {
                "prefix": "network/0",
                "number": 0,
                "name": "Ethernet",
                "adapter": "Intel(R) 82579V Gigabit Network Connection",
                "medium": "ethernet",
                "connected": true,
                "link_in": 1_000_000_000_u64,
                "link_out": 1_000_000_000_u64,
            },
            wireless,
        ],
    })
}

/// Where the battery's sensors' identifiers begin (`BATTERY_PREFIX`).
const BATTERY_PREFIX: &str = "battery/0";

/// Where the second battery's begin, under `--mock-battery=two`
/// (`SECOND_PREFIX`).
const SECOND_PREFIX: &str = "battery/1";

/// The second battery's level, on mains and not charging (`SECOND_LEVEL`).
const SECOND_LEVEL: f64 = 64.0;

/// The notebook battery's full charge, in watt-hours (`FULL_WH`).
const FULL_WH: f64 = 75.034;

/// Its design capacity (`design_wh` of `battery_info`).
const DESIGN_WH: f64 = 75.002;

/// How full the battery is at `t`, in per cent of the full charge
/// (`level_at`): on mains since `started`, filling towards a hundred; the
/// second of two standing still on mains; nearly empty and draining; else
/// draining, a little faster as the processor works.
fn level_at(battery: BatteryWord, started: f64, t: f64) -> f64 {
    let since = t - started;
    let level = match battery {
        BatteryWord::Notebook => 100.0 - 38.0 * (-since / 5000.0).exp(),
        BatteryWord::Two => SECOND_LEVEL,
        BatteryWord::Critical => 4.6 - 0.0002 * since,
        _ => 80.0 - 0.0035 * since - 0.4 * (since / 400.0).sin(),
    };
    level.clamp(3.0, 100.0)
}

/// The rate at `t`, in W: positive charging, nought for the second of two,
/// which stands still on mains, negative discharging, some 7 to 14 W as the
/// processor works.
fn rate_at(battery: BatteryWord, started: f64, t: f64) -> f64 {
    match battery {
        BatteryWord::Notebook => quantise(
            20.5 * (-(t - started) / 5000.0).exp() + 0.3 * jitter(t, 301.0),
            0.001,
        ),
        BatteryWord::Two => 0.0,
        _ => quantise(-(7.5 + 6.0 * cpu_load(t) + 0.2 * jitter(t, 302.0)), 0.001),
    }
}

/// The batteries' sensors, in the order the service offers them
/// (`battery_probes`); none on a desktop, and no energy and no rate for a
/// battery in no unit. Of two, the notebook's first and the second after
/// it.
pub(crate) fn battery_probes(battery: BatteryWord, started: f64) -> Vec<Probe> {
    match battery {
        BatteryWord::None => Vec::new(),
        BatteryWord::Two => {
            let mut probes = one_battery(BATTERY_PREFIX, BatteryWord::Notebook, started);
            probes.extend(one_battery(SECOND_PREFIX, BatteryWord::Two, started));
            probes
        }
        _ => one_battery(BATTERY_PREFIX, battery, started),
    }
}

/// One battery's sensors under `prefix`, as `battery` has it: under `Two`
/// the second battery's, on mains and not charging.
fn one_battery(prefix: &'static str, battery: BatteryWord, started: f64) -> Vec<Probe> {
    let probe = |id: &str,
                 kind: &'static str,
                 name: &str,
                 read: Box<dyn Fn(f64) -> Option<f64> + Send + Sync>| {
        let id = format!("{prefix}/{id}");
        Probe {
            info: json!({ "id": id, "kind": kind, "name": name }),
            id,
            kind,
            read: Box::new(move |t, _| read(t)),
        }
    };
    let level = move |t: f64| level_at(battery, started, t);
    let remaining_wh = move |t: f64| quantise(FULL_WH * level(t) / 100.0, 0.001);
    let mut probes = vec![probe(
        "level/charge",
        "level",
        "Charge Level",
        Box::new(move |t| Some(quantise(level(t), 0.001))),
    )];
    if battery != BatteryWord::Relative {
        probes.extend([
            probe(
                "energy/remaining",
                "energy",
                "Remaining Energy",
                Box::new(move |t| Some(remaining_wh(t))),
            ),
            probe(
                "energy/full",
                "energy",
                "Full Charge Energy",
                Box::new(|_| Some(FULL_WH)),
            ),
            probe(
                "power/rate",
                "power",
                "Charge Rate",
                Box::new(move |t| Some(rate_at(battery, started, t))),
            ),
        ]);
    }
    let lift = if battery == BatteryWord::Notebook {
        0.3
    } else {
        0.0
    };
    probes.extend([
        probe(
            "volt/terminal",
            "voltage",
            "Voltage",
            Box::new(move |t| Some(quantise(14.9 + 2.05 * level(t) / 100.0 + lift, 0.001))),
        ),
        // Windows knows no time left on mains: the sensor is there and reads
        // nothing, as the service offers it (`BATTERY_UNKNOWN_TIME`).
        probe(
            "duration/remaining",
            "duration",
            "Remaining Time",
            Box::new(move |t| {
                (!matches!(battery, BatteryWord::Notebook | BatteryWord::Two)).then(|| {
                    round(remaining_wh(t) / rate_at(battery, started, t).abs().max(0.5) * 3600.0)
                })
            }),
        ),
    ]);
    probes
}

/// What `system.info` says of the batteries, where there is one: the
/// notebook's battery charging, unplugged, or unplugged and critical; one
/// in no unit with a chemistry Microsoft names and a cycle count; or two,
/// the notebook's charging and the second on mains and not charging.
pub(crate) fn battery_info(battery: BatteryWord) -> Option<Value> {
    // The notebook's battery under `prefix`, in `state`.
    let notebook = |prefix: &str, state: &str, critical: bool| {
        json!({
            "prefix": prefix,
            "relative": false,
            "design_wh": DESIGN_WH,
            "full_wh": FULL_WH,
            "full_percent": FULL_WH * 100.0 / DESIGN_WH,
            "state": state,
            "on_mains": state != "discharging",
            "critical": critical,
            "saver": false,
        })
    };
    match battery {
        BatteryWord::None => None,
        BatteryWord::Notebook => Some(json!([notebook(BATTERY_PREFIX, "charging", false)])),
        BatteryWord::Discharging => Some(json!([notebook(BATTERY_PREFIX, "discharging", false)])),
        BatteryWord::Critical => Some(json!([notebook(BATTERY_PREFIX, "discharging", true)])),
        BatteryWord::Two => Some(json!([
            notebook(BATTERY_PREFIX, "charging", false),
            notebook(SECOND_PREFIX, "idle", false),
        ])),
        BatteryWord::Relative => Some(json!([{
            "prefix": BATTERY_PREFIX,
            "chemistry": "lithium_ion",
            "relative": true,
            "full_percent": 87,
            "cycles": 312,
            "state": "discharging",
            "on_mains": false,
            "critical": false,
            "saver": true,
        }])),
    }
}

#[cfg(test)]
mod tests {
    use hwcockpit_ipc::{DriveList, NetworkList};

    use super::*;

    #[test]
    fn the_lists_read_as_the_protocol_s_types() {
        let drives: DriveList = serde_json::from_value(drives(
            1_791_788_765_000,
            1_791_788_760,
            DriveWord::Plain,
            false,
        ))
        .expect("storage.list");
        assert_eq!(drives.drives.len(), 3);
        assert_eq!(drives.drives[0].volumes.len(), 2);
        assert_eq!(drives.drives[2].medium, Some(false));
        assert_eq!(
            drives.drives[1]
                .judged
                .as_ref()
                .map(|judged| judged.verdict.as_str()),
            Some("healthy")
        );
        let interfaces: NetworkList =
            serde_json::from_value(interfaces(WifiWord::Disconnected)).expect("network.list");
        assert_eq!(interfaces.interfaces.len(), 2);
        assert!(!interfaces.interfaces[1].connected);
    }

    /// Associated, channel 116 and Wi-Fi 6 - or why there is no standard - on
    /// an adapter that can do both.
    #[test]
    fn the_wireless_interface_stands_as_the_word_says() {
        let listed = |wifi| -> NetworkList {
            serde_json::from_value(interfaces(wifi)).expect("network.list")
        };
        let connected = listed(WifiWord::Connected);
        let air = &connected.interfaces[1];
        assert!(air.connected);
        assert_eq!(air.channel, Some(116));
        assert_eq!(air.standard.as_deref(), Some("wifi6"));
        assert_eq!(
            (air.link_in, air.link_out),
            (Some(573_500_000), Some(480_400_000))
        );
        assert_eq!(air.adapter, "Intel(R) Wi-Fi 6 AX200 160MHz");
        let withheld = listed(WifiWord::Withheld);
        let air = &withheld.interfaces[1];
        assert_eq!(air.standard, None);
        assert_eq!(air.standard_missing.as_deref(), Some("location"));
        assert_eq!(air.channel, Some(116));
        let quiet = listed(WifiWord::Disconnected);
        assert_eq!(quiet.interfaces[1].channel, None);
        // The wired one stands as it does without the word.
        assert_eq!(connected.interfaces[0], quiet.interfaces[0]);
    }

    /// The made-up battery unplugged: the rate negative and a time left; in
    /// no unit, no energy and no rate.
    #[test]
    fn the_other_batteries_drain_with_a_time_left() {
        let probes = battery_probes(BatteryWord::Discharging, 1000.0);
        let ids: Vec<&str> = probes.iter().map(|probe| probe.id.as_str()).collect();
        assert_eq!(ids.len(), 6);
        let read = |at: usize| (probes[at].read)(1000.0, &|_| 0.0);
        assert!(read(0).is_some_and(|level| (level - 80.0).abs() < 1e-9));
        assert!(read(3).is_some_and(|rate| (-14.0..=-7.0).contains(&rate)));
        assert!(read(5).is_some_and(|seconds| seconds > 0.0));
        let relative = battery_probes(BatteryWord::Relative, 1000.0);
        let ids: Vec<&str> = relative.iter().map(|probe| probe.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "battery/0/level/charge",
                "battery/0/volt/terminal",
                "battery/0/duration/remaining"
            ]
        );
        let info: Vec<hwcockpit_ipc::BatteryInfo> =
            serde_json::from_value(battery_info(BatteryWord::Relative).expect("a battery"))
                .expect("batteries");
        assert!(info[0].relative);
        assert_eq!(
            (info[0].cycles, info[0].full_percent),
            (Some(312), Some(87.0))
        );
        let info: Vec<hwcockpit_ipc::BatteryInfo> =
            serde_json::from_value(battery_info(BatteryWord::Discharging).expect("a battery"))
                .expect("batteries");
        assert_eq!(info[0].state, "discharging");
        assert!(!info[0].on_mains);
    }

    #[test]
    fn the_notebook_s_battery_charges_on_mains_with_no_time_left() {
        let probes = battery_probes(BatteryWord::Notebook, 1000.0);
        assert_eq!(probes.len(), 6);
        assert_eq!(probes[0].id, "battery/0/level/charge");
        let level = (probes[0].read)(1000.0, &|_| 0.0).expect("a level");
        assert!((level - 62.0).abs() < 1e-9, "{level}");
        assert_eq!((probes[5].read)(1000.0, &|_| 0.0), None);
        assert!(battery_probes(BatteryWord::None, 1000.0).is_empty());
        let info: Vec<hwcockpit_ipc::BatteryInfo> =
            serde_json::from_value(battery_info(BatteryWord::Notebook).expect("a battery"))
                .expect("batteries");
        assert_eq!(info[0].state, "charging");
        assert_eq!(battery_info(BatteryWord::None), None);
    }

    /// For the overview's band (ADR-0276): the notebook's battery nearly
    /// empty, unplugged and critical with a time left; and two batteries,
    /// the second under `battery/1` on mains, standing still, without a
    /// time left.
    #[test]
    fn a_critical_battery_and_two_batteries() {
        let critical = battery_probes(BatteryWord::Critical, 1000.0);
        assert_eq!(critical.len(), 6);
        let read = |probes: &[Probe], id: &str| {
            probes
                .iter()
                .find(|probe| probe.id == id)
                .and_then(|probe| (probe.read)(1000.0, &|_| 0.0))
        };
        let level = read(&critical, "battery/0/level/charge");
        assert!(
            level.is_some_and(|level| (3.0..5.0).contains(&level)),
            "{level:?}"
        );
        assert!(read(&critical, "battery/0/duration/remaining").is_some_and(|s| s > 0.0));
        let info: Vec<hwcockpit_ipc::BatteryInfo> =
            serde_json::from_value(battery_info(BatteryWord::Critical).expect("a battery"))
                .expect("batteries");
        assert_eq!(
            info.iter()
                .map(|battery| (battery.state.as_str(), battery.critical))
                .collect::<Vec<_>>(),
            [("discharging", true)]
        );
        let two = battery_probes(BatteryWord::Two, 1000.0);
        assert_eq!(two.len(), 12);
        assert_eq!(read(&two, "battery/1/level/charge"), Some(SECOND_LEVEL));
        assert_eq!(read(&two, "battery/1/power/rate"), Some(0.0));
        assert_eq!(read(&two, "battery/1/duration/remaining"), None);
        let info: Vec<hwcockpit_ipc::BatteryInfo> =
            serde_json::from_value(battery_info(BatteryWord::Two).expect("batteries"))
                .expect("batteries");
        assert_eq!(
            info.iter()
                .map(|battery| (battery.prefix.as_str(), battery.state.as_str()))
                .collect::<Vec<_>>(),
            [("battery/0", "charging"), ("battery/1", "idle")]
        );
    }

    /// The made-up machine with the battery and the wireless interface
    /// asked for, the configuration as it opens.
    fn machine(battery: BatteryWord, wifi: WifiWord) -> super::super::simulation::Simulation {
        super::super::simulation::Simulation::new(
            1_790_000_000.0,
            serde_json::from_value(super::super::config::initial_config(
                &*crate::words::Speech::default(),
            ))
            .expect("the made-up configuration"),
            super::super::address::Address {
                battery,
                wifi,
                ..super::super::address::Address::default()
            },
        )
    }

    /// The notebook's battery, its sensors last as the service offers them.
    #[test]
    fn the_notebook_s_battery_comes_last_of_the_hardware_as_the_service_offers_it() {
        let ids = machine(BatteryWord::Notebook, WifiWord::Disconnected).all_ids();
        let battery: Vec<&str> = ids
            .iter()
            .map(String::as_str)
            .filter(|id| id.starts_with("battery/"))
            .collect();
        assert_eq!(
            battery,
            [
                "battery/0/level/charge",
                "battery/0/energy/remaining",
                "battery/0/energy/full",
                "battery/0/power/rate",
                "battery/0/volt/terminal",
                "battery/0/duration/remaining",
            ]
        );
        let hardware: Vec<&str> = ids
            .iter()
            .map(String::as_str)
            .filter(|id| !id.starts_with("custom/"))
            .collect();
        let first = hardware
            .iter()
            .position(|id| *id == "battery/0/level/charge")
            .expect("the battery");
        assert_eq!(hardware[first..], battery);
        let info = battery_info(BatteryWord::Notebook).expect("a battery");
        let info = &info[0];
        assert_eq!(info["design_wh"], json!(75.002));
        assert_eq!(info["full_wh"], json!(75.034));
        assert!(
            info["full_percent"]
                .as_f64()
                .is_some_and(|full| full > 100.0)
        );
        assert_eq!(info["state"], "charging");
        assert!(info.get("cycles").is_none_or(Value::is_null), "{info}");
    }

    /// "carries traffic each way, and a load against its link speeds": the
    /// connected interface's sensors all read, the signal in dBm round -55
    /// and the rest nought or more.
    #[test]
    fn the_connected_wireless_interface_carries_traffic_and_a_load() {
        let simulation = machine(BatteryWord::None, WifiWord::Connected);
        let ids: Vec<String> = simulation
            .all_ids()
            .into_iter()
            .filter(|id| id.starts_with("network/1/"))
            .collect();
        assert!(ids.len() > 1, "{ids:?}");
        let at = 1_790_000_000;
        let hour = simulation.history_between(at, at, &ids);
        for series in hour["series"].as_array().into_iter().flatten() {
            let id = series["id"].as_str().unwrap_or_default();
            let last = series["values"]
                .as_array()
                .and_then(|values| values.last())
                .and_then(Value::as_f64);
            let lowest = if id == "network/1/signal" { -60.0 } else { 0.0 };
            assert!(last.is_some_and(|last| last >= lowest), "{id}: {last:?}");
        }
    }
}
