// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Which drive the made-up machine has on its SATA port (`--mock-drive=`), as
//! `--mock-drive=samsung|asleep|pending| protected`, for the drives' page and
//! the overview's card of the drives - or, as `stick`, a USB stick in the
//! card reader's place.
//!
//! - Without the switch, the hard disk: its rows named by the generic table
//!   (ADR-0166), no wear counted, judged "healthy" by the
//!   service from its attributes.
//! - `samsung`: the test machine's Samsung SSD 830 in its place, with the
//!   fourteen attributes its page showed on 2026-10-17, the names Samsung's
//!   profile gives them, the life the profile reads out of 177 and the
//!   amount written out of 241, and `profile` naming both (ADR-0162).
//! - `asleep`: the hard disk asleep since four minutes before the mock began
//!   (ADR-0166): `asleep_since`, its table and verdict as last
//!   read forty seconds before it fell asleep, its running time held there,
//!   and no valid temperature nor activity from that moment on.
//! - `pending`: the hard disk counting eight pending sectors (197), the
//!   service's verdict "watch", resting on that attribute.
//! - `protected`: the hard disk whose power state Windows cannot name, never
//!   read: `why: "asleep_protected"`, no table, no verdict and no sensors -
//!   only what Windows describes without asking the disk.
//! - `stick`: the hard disk running, and in the card reader's place a USB
//!   stick with a medium and one letter, F:, that passes no health on
//!   (`why: "drive_silent"`): the service lays out no temperature sensor for
//!   it and the three of what it is doing (ADR-0216), which it asks of every
//!   drive (`counters` in `crates/hwcockpit-hw/src/storage.rs`). For the
//!   overview's card, which shows such a drive's ring, its rows and its
//!   activity and nothing else (asked for on 2026-11-21).
//!
//! The SATA port's sensors are [`sata_probes`] (`sata_probes`), its entry of
//! `storage.list` is [`sata`] (the hard disk or `ssd830` of `drives`); the
//! stick's are [`stick_probes`] and [`stick`]. The scenario `normal` without
//! the switch is what it was: the same probes in the same order, the same
//! figures.

#![expect(
    clippy::indexing_slicing,
    reason = "indexes from before the lint; replaced by `get` and iterators when this file is next worked on"
)]
use serde_json::{Value, json};

use super::address::DriveWord;
use super::inventory::{GIB, gib, mib, partition};
use super::machine::{Probe, hourly, probe};
use super::signals::{jitter, number, round, wave};

/// How long before the mock began the hard disk fell asleep under `asleep`,
/// in seconds (`ASLEEP_BEFORE_START`): a few minutes, so that "schläft
/// seit" names a time just before the window opened.
pub(crate) const ASLEEP_BEFORE_START: f64 = 4.0 * 60.0;

/// The life the Samsung's profile reads: the current value of 177
/// (`SAMSUNG_LIFE`).
const SAMSUNG_LIFE: u8 = 92;

/// The raw value of the Samsung's 241, in units of 512 bytes
/// (`SAMSUNG_241`), and the amount written the profile reads out of it,
/// some 20.8 TB (`SAMSUNG_WRITTEN`).
const SAMSUNG_241: u64 = 40_551_293_619;
#[expect(clippy::cast_precision_loss, reason = "a drive's counter")]
const SAMSUNG_WRITTEN: f64 = SAMSUNG_241 as f64 * 512.0;

/// The SATA port's sensors, in the order the service lists them
/// (`sata_probes`): none for a disk the service never read, and none of them
/// reading anything where it answered nothing (`silent`, the scenario
/// `limited`).
pub(crate) fn sata_probes(started: f64, drive: DriveWord, silent: bool) -> Vec<Probe> {
    if drive == DriveWord::Protected {
        return Vec::new();
    }
    let samsung = drive == DriveWord::Samsung;
    let asleep_at = started - ASLEEP_BEFORE_START;
    let asleep = move |t: f64| drive == DriveWord::Asleep && t >= asleep_at;
    // Counted from the moment it fell asleep, so that it stands at the hours
    // its table says it had then.
    let powered_on = move |t: f64| {
        if drive == DriveWord::Asleep {
            t.min(asleep_at) - asleep_at
        } else {
            t - started
        }
    };
    let mut probes = vec![probe(
        "storage/1/temp/composite",
        "temperature",
        "Drive 1 Temperature",
        move |t| {
            (!asleep(t)).then(|| {
                round(
                    if samsung { 38.0 } else { 34.0 }
                        + 0.8 * wave(t, 4000.0, 0.0)
                        + 0.3 * jitter(t, 21.0),
                )
            })
        },
    )];
    if samsung {
        probes.push(probe(
            "storage/1/load/life",
            "load",
            "Drive 1 Life Left",
            |_| Some(f64::from(SAMSUNG_LIFE)),
        ));
        probes.push(probe(
            "storage/1/data/written",
            "data",
            "Drive 1 Data Written",
            |_| Some(SAMSUNG_WRITTEN),
        ));
    }
    probes.extend([
        probe(
            "storage/1/duration/power-on",
            "duration",
            "Drive 1 Power On Time",
            move |t| {
                Some(hourly(
                    if samsung { 11_374.0 } else { 31_207.0 } * 3600.0 + powered_on(t),
                ))
            },
        ),
        probe(
            "storage/1/count/power-cycles",
            "count",
            "Drive 1 Power Cycles",
            move |_| Some(if samsung { 3_036.0 } else { 2_418.0 }),
        ),
        // An ATA drive counts no media errors the service reads; the hard
        // disk keeps the nought it has had here.
        probe(
            "storage/1/count/errors",
            "count",
            "Drive 1 Errors",
            move |_| (!samsung).then_some(0.0),
        ),
        // What it is doing (ADR-0216); asleep it is not counted.
        probe(
            "storage/1/load/activity",
            "load",
            "Drive 1 Activity",
            move |t| (!asleep(t)).then(|| round(10.0 * (0.6 + 0.5 * jitter(t, 25.0))) / 10.0),
        ),
        probe(
            "storage/1/throughput/read",
            "throughput",
            "Drive 1 Read Rate",
            move |t| (!asleep(t)).then(|| round(0.0_f64.max(40_000.0 * jitter(t, 26.0)))),
        ),
        probe(
            "storage/1/throughput/write",
            "throughput",
            "Drive 1 Write Rate",
            move |t| (!asleep(t)).then(|| round(0.0_f64.max(12_000.0 * jitter(t, 27.0)))),
        ),
    ]);
    // A drive that answered nothing has no value in any of its sensors.
    if silent {
        for probe in &mut probes {
            probe.read = Box::new(|_, _| None);
        }
    }
    probes
}

/// The USB stick's sensors under `stick` (`stick_probes`): what it is doing
/// and nothing else - a share busy of a few per cent and rates of a stick
/// read from and written to now and then; none without the word.
pub(crate) fn stick_probes(drive: DriveWord) -> Vec<Probe> {
    if drive != DriveWord::Stick {
        return Vec::new();
    }
    vec![
        probe("storage/2/load/activity", "load", "Drive 2 Activity", |t| {
            Some(round(10.0 * (3.0 + 2.5 * jitter(t, 28.0))) / 10.0)
        }),
        probe(
            "storage/2/throughput/read",
            "throughput",
            "Drive 2 Read Rate",
            |t| Some(round(0.0_f64.max(2_400_000.0 * jitter(t, 29.0)))),
        ),
        probe(
            "storage/2/throughput/write",
            "throughput",
            "Drive 2 Write Rate",
            |t| Some(round(0.0_f64.max(600_000.0 * jitter(t, 30.0)))),
        ),
    ]
}

/// The USB stick's entry of `storage.list` under `stick`, in the card
/// reader's place (`stick`): a medium, one letter, no table - it passes no
/// health on - and so no verdict.
pub(crate) fn stick() -> Value {
    json!({
        "prefix": "storage/2",
        "number": 2,
        "model": "USB DISK 3.0",
        "bus": "usb",
        "bytes": 61_530_439_680_u64,
        "removable": true,
        "medium": true,
        "volumes": [{ "letter": "F", "total": gib(57.3), "free": gib(41.8) }],
        "partition_style": "mbr",
        "partitions": [partition(1, round(57.3 * GIB), "data", Some("F"))],
        "why": "drive_silent",
    })
}

/// One row of an ATA attribute table (`ata`).
fn ata(
    number_of: u8,
    key: &str,
    quantity: &str,
    raw: u64,
    current: u8,
    worst: u8,
    threshold: u8,
) -> Value {
    json!({
        "key": key, "number": number_of, "quantity": quantity, "raw": raw,
        "current": current, "worst": worst, "threshold": threshold,
    })
}

/// The made-up hard disk's table, `pending` the raw value of 197.
fn hard_disk_rows(pending: u64) -> Vec<Value> {
    vec![
        ata(1, "read-error-rate", "count", 0, 200, 200, 51),
        ata(3, "spin-up-time", "count", 6_183, 177, 175, 21),
        ata(4, "start-stop-count", "count", 2_431, 98, 98, 0),
        ata(5, "reallocated-sectors", "count", 0, 200, 200, 140),
        ata(7, "seek-error-rate", "count", 0, 200, 200, 0),
        ata(9, "power-on-hours", "hours", 31_207, 58, 58, 0),
        ata(10, "spin-retry-count", "count", 0, 100, 100, 0),
        ata(12, "power-cycles", "count", 2_418, 98, 98, 0),
        ata(194, "temperature", "count", 34, 116, 103, 0),
        ata(196, "reallocation-events", "count", 0, 200, 200, 0),
        ata(197, "pending-sectors", "count", pending, 200, 200, 0),
        ata(198, "uncorrectable-sectors", "count", 0, 100, 253, 0),
        ata(199, "crc-errors", "count", 0, 200, 200, 0),
        ata(200, "write-error-rate", "count", 0, 200, 200, 0),
    ]
}

/// What the service makes of those rows: healthy, and worth watching once 197
/// counts a sector.
fn hard_disk_judged(pending: u64) -> Value {
    if pending > 0 {
        json!({ "verdict": "watch", "attribute": 197 })
    } else {
        json!({ "verdict": "healthy" })
    }
}

/// The Samsung SSD 830's fourteen attributes in its order, its temperature
/// row following the drive's sensor.
fn samsung_rows(temperature: u64) -> Vec<Value> {
    vec![
        ata(5, "reallocated-sectors", "count", 0, 100, 100, 0),
        ata(9, "power-on-hours", "hours", 11_374, 97, 97, 0),
        ata(12, "power-cycles", "count", 3_036, 96, 96, 0),
        ata(
            177,
            "wear-leveling",
            "count",
            279,
            SAMSUNG_LIFE,
            SAMSUNG_LIFE,
            0,
        ),
        ata(179, "used-reserved-blocks", "count", 0, 100, 100, 0),
        ata(181, "program-fails", "count", 0, 100, 100, 0),
        ata(182, "erase-fails", "count", 0, 100, 100, 0),
        ata(183, "runtime-bad-blocks", "count", 0, 100, 100, 0),
        ata(187, "uncorrectable-errors", "count", 0, 100, 100, 0),
        ata(190, "temperature", "count", temperature, 62, 56, 0),
        ata(195, "ecc-error-rate", "count", 0, 200, 200, 0),
        ata(199, "crc-errors", "count", 0, 253, 253, 0),
        ata(235, "por-recoveries", "count", 202, 99, 99, 0),
        ata(241, "host-written", "count", SAMSUNG_241, 99, 99, 0),
    ]
}

/// The SATA port's entry of `storage.list`, read at `now` milliseconds and
/// second `t`; `started` is the second the made-up service started.
pub(crate) fn sata(now: f64, t: f64, started: f64, drive: DriveWord, silent: bool) -> Value {
    if drive == DriveWord::Samsung {
        // The same port, number and letter, a drive a tenth the size, no
        // serial, and a table a maker's profile names.
        let temperature = round(38.0 + 0.8 * wave(t, 4000.0, 0.0));
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a drive's temperature in whole degrees"
        )]
        let temperature = temperature.max(0.0) as u64;
        let mut ssd = json!({
            "prefix": "storage/1",
            "number": 1,
            "model": "SAMSUNG SSD 830 Series",
            "bus": "ata",
            "bytes": 256_060_514_304_u64,
            "removable": false,
            "spins": false,
            "volumes": [{ "letter": "E", "total": gib(237.9), "free": gib(88.4) }],
            "firmware": "CXM03B1Q",
            "partition_style": "mbr",
            "partitions": [partition(1, round(238.0 * GIB), "data", Some("E"))],
        });
        // Silent (`limited`), the reason in place of the table it read.
        if silent {
            ssd["why"] = json!("drive_silent");
        } else {
            ssd["read_at"] = number(now - 41_000.0);
            ssd["attributes"] = json!(samsung_rows(temperature));
            ssd["profile"] = json!({ "name": "samsung", "life": 177, "written": 241 });
        }
        return ssd;
    }
    let mut disk = json!({
        "prefix": "storage/1",
        "number": 1,
        "model": "WDC WD30EFRX-68EUZN0",
        "serial": "WD-EXAMPLE00000",
        "bus": "ata",
        "bytes": 3_000_592_982_016_u64,
        "removable": false,
        "spins": true,
        "volumes": [{ "letter": "E", "total": gib(2794.4), "free": gib(1231.7) }],
        "firmware": "82.00A82",
        "partition_style": "gpt",
        "partitions": [
            partition(1, mib(16.0), "reserved", None),
            partition(2, round(2794.45 * GIB), "data", Some("E")),
        ],
    });
    // Asleep it keeps the table, the age and the verdict of its last
    // reading; never read it has the reason in their place.
    let pending = if drive == DriveWord::Pending { 8 } else { 0 };
    let asleep_since = (started - ASLEEP_BEFORE_START) * 1000.0;
    if silent {
        // The scenario `limited`: the drive answered nothing.
        disk["why"] = json!("drive_silent");
    } else if drive == DriveWord::Protected {
        disk["why"] = json!("asleep_protected");
    } else {
        disk["read_at"] = number(if drive == DriveWord::Asleep {
            asleep_since - 40_000.0
        } else {
            now - 41_000.0
        });
        disk["attributes"] = json!(hard_disk_rows(pending));
        disk["judged"] = hard_disk_judged(pending);
        if drive == DriveWord::Asleep {
            disk["asleep_since"] = number(asleep_since);
        }
    }
    disk
}

#[cfg(test)]
mod tests {
    use hwcockpit_ipc::DriveInfo;

    use super::*;

    const STARTED: f64 = 1_791_788_760.0;
    const NOW: f64 = (STARTED + 5.0) * 1000.0;

    fn sata_of(drive: DriveWord) -> DriveInfo {
        serde_json::from_value(sata(NOW, STARTED + 5.0, STARTED, drive, false))
            .unwrap_or_else(|error| panic!("{error}"))
    }

    fn ids(drive: DriveWord) -> Vec<String> {
        sata_probes(STARTED, drive, false)
            .into_iter()
            .map(|probe| probe.id)
            .collect()
    }

    #[test]
    fn the_samsung_is_named_by_its_maker_s_profile_with_its_life_and_amount_written() {
        let samsung = sata_of(DriveWord::Samsung);
        assert_eq!(samsung.model, "SAMSUNG SSD 830 Series");
        assert_eq!(samsung.attributes.len(), 14);
        assert_eq!(samsung.serial, None);
        let profile = samsung.profile.unwrap_or_else(|| panic!("a profile"));
        assert_eq!(
            (profile.life, profile.written, profile.read),
            (Some(177), Some(241), None)
        );
        assert_eq!(samsung.spins, Some(false));
        let sensors = ids(DriveWord::Samsung);
        assert_eq!(
            &sensors[1..3],
            ["storage/1/load/life", "storage/1/data/written"]
        );
        let errors = sata_probes(STARTED, DriveWord::Samsung, false)
            .into_iter()
            .find(|probe| probe.id == "storage/1/count/errors")
            .and_then(|probe| (probe.read)(STARTED, &|_| 0.0));
        assert_eq!(errors, None);
    }

    #[test]
    fn the_hard_disk_spins_is_judged_healthy_and_watched_with_pending_sectors() {
        let disk = sata_of(DriveWord::Plain);
        assert_eq!(disk.spins, Some(true));
        assert_eq!(
            disk.judged.as_ref().map(|judged| judged.verdict.as_str()),
            Some("healthy")
        );
        assert_eq!(disk.asleep_since, None);
        let pending = sata_of(DriveWord::Pending);
        let row = pending
            .attributes
            .iter()
            .find(|row| row.number == Some(197))
            .unwrap_or_else(|| panic!("197"));
        assert_eq!((row.key.as_str(), row.raw), ("pending-sectors", 8));
        let judged = pending.judged.unwrap_or_else(|| panic!("a verdict"));
        assert_eq!(
            (judged.verdict.as_str(), judged.attribute),
            ("watch", Some(197))
        );
        assert_eq!(ids(DriveWord::Pending), ids(DriveWord::Plain));
    }

    #[test]
    fn the_hard_disk_asleep_keeps_its_last_reading_and_reads_nothing_since() {
        let asleep = sata_of(DriveWord::Asleep);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "milliseconds"
        )]
        let since = ((STARTED - ASLEEP_BEFORE_START) * 1000.0) as u64;
        assert_eq!(asleep.asleep_since, Some(since));
        assert_eq!(asleep.read_at, Some(since - 40_000));
        assert_eq!(ids(DriveWord::Asleep), ids(DriveWord::Plain));
        let probes = sata_probes(STARTED, DriveWord::Asleep, false);
        let read = |id: &str, t: f64| {
            probes
                .iter()
                .find(|probe| probe.id == id)
                .and_then(|probe| (probe.read)(t, &|_| 0.0))
        };
        assert_eq!(read("storage/1/temp/composite", STARTED), None);
        assert!(read("storage/1/temp/composite", STARTED - 600.0).is_some());
        assert_eq!(read("storage/1/load/activity", STARTED), None);
        // Its running time stands where it was when it fell asleep.
        assert_eq!(
            read("storage/1/duration/power-on", STARTED),
            Some(31_207.0 * 3600.0)
        );
    }

    #[test]
    fn the_hard_disk_windows_cannot_say_runs_is_never_read() {
        let protected = sata_of(DriveWord::Protected);
        assert_eq!(protected.why.as_deref(), Some("asleep_protected"));
        assert_eq!(protected.attributes.len(), 0);
        assert_eq!((protected.read_at, protected.judged), (None, None));
        assert_eq!(ids(DriveWord::Protected).len(), 0);
        assert_eq!(protected.volumes.len(), 1);
    }

    /// `stick`: a USB stick with a medium and a letter, that passes no
    /// health on, with what it is doing and no temperature - and the hard
    /// disk on the SATA port as without the word; nothing of it without the
    /// word.
    #[test]
    fn the_stick_has_a_letter_and_its_activity_and_no_temperature_nor_health() {
        let stick: DriveInfo =
            serde_json::from_value(stick()).unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(
            (stick.prefix.as_str(), stick.bus.as_str()),
            ("storage/2", "usb")
        );
        assert_eq!((stick.medium, stick.removable), (Some(true), true));
        assert_eq!(stick.volumes.len(), 1);
        assert_eq!(stick.why.as_deref(), Some("drive_silent"));
        assert_eq!((stick.attributes.len(), stick.judged), (0, None));
        let sensors: Vec<String> = stick_probes(DriveWord::Stick)
            .into_iter()
            .map(|probe| probe.id)
            .collect();
        assert_eq!(
            sensors,
            [
                "storage/2/load/activity",
                "storage/2/throughput/read",
                "storage/2/throughput/write",
            ]
        );
        for probe in stick_probes(DriveWord::Stick) {
            assert!((probe.read)(STARTED, &|_| 0.0).is_some(), "{}", probe.id);
        }
        assert_eq!(stick_probes(DriveWord::Plain).len(), 0);
        assert_eq!(ids(DriveWord::Stick), ids(DriveWord::Plain));
        assert_eq!(sata_value(DriveWord::Stick), sata_value(DriveWord::Plain));
    }

    /// The SATA port's drive as `storage.list` sends it, as it stands.
    fn sata_value(drive: DriveWord) -> Value {
        sata(NOW, STARTED + 5.0, STARTED, drive, false)
    }

    /// A drive's rows by their number and key.
    fn keys(drive: &Value) -> Vec<(u64, String)> {
        drive["attributes"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|row| {
                (
                    row["number"].as_u64().unwrap_or_default(),
                    row["key"].as_str().unwrap_or_default().to_owned(),
                )
            })
            .collect()
    }

    /// A row of a drive's table, by its number.
    fn row(drive: &Value, number_of: u64) -> Value {
        drive["attributes"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|row| row["number"] == number_of)
            .cloned()
            .unwrap_or_else(|| panic!("no row {number_of}"))
    }

    /// What one of the port's sensors reads at the start.
    fn read_at_start(drive: DriveWord, id: &str) -> Option<f64> {
        sata_probes(STARTED, drive, false)
            .into_iter()
            .find(|probe| probe.id == id)
            .and_then(|probe| (probe.read)(STARTED, &|_| 0.0))
    }

    #[test]
    fn the_hard_disk_is_on_its_sata_port_with_no_profile_as_before() {
        let disk = sata_of(DriveWord::Plain);
        assert_eq!(disk.model, "WDC WD30EFRX-68EUZN0");
        assert_eq!(disk.profile, None);
        // The same drive an address without the parameter gives.
        assert_eq!(DriveWord::default(), DriveWord::Plain);
    }

    #[test]
    fn the_hard_disk_lists_four_sensors_and_no_life_or_amount_then_what_it_is_doing() {
        assert_eq!(
            ids(DriveWord::Plain),
            [
                "storage/1/temp/composite",
                "storage/1/duration/power-on",
                "storage/1/count/power-cycles",
                "storage/1/count/errors",
                "storage/1/load/activity",
                "storage/1/throughput/read",
                "storage/1/throughput/write",
            ]
        );
    }

    #[test]
    fn the_hard_disk_s_rows_are_keyed_by_the_generic_table() {
        let keyed: Vec<(u64, &str)> = vec![
            (1, "read-error-rate"),
            (3, "spin-up-time"),
            (4, "start-stop-count"),
            (5, "reallocated-sectors"),
            (7, "seek-error-rate"),
            (9, "power-on-hours"),
            (10, "spin-retry-count"),
            (12, "power-cycles"),
            (194, "temperature"),
            (196, "reallocation-events"),
            (197, "pending-sectors"),
            (198, "uncorrectable-sectors"),
            (199, "crc-errors"),
            (200, "write-error-rate"),
        ];
        let said = keys(&sata_value(DriveWord::Plain));
        assert_eq!(
            said.iter()
                .map(|(number_of, key)| (*number_of, key.as_str()))
                .collect::<Vec<_>>(),
            keyed
        );
    }

    #[test]
    fn the_830_keeps_its_fourteen_attributes_in_its_order_keyed_by_its_profile() {
        let ssd = sata_value(DriveWord::Samsung);
        let keyed: Vec<(u64, &str)> = vec![
            (5, "reallocated-sectors"),
            (9, "power-on-hours"),
            (12, "power-cycles"),
            (177, "wear-leveling"),
            (179, "used-reserved-blocks"),
            (181, "program-fails"),
            (182, "erase-fails"),
            (183, "runtime-bad-blocks"),
            (187, "uncorrectable-errors"),
            (190, "temperature"),
            (195, "ecc-error-rate"),
            (199, "crc-errors"),
            (235, "por-recoveries"),
            (241, "host-written"),
        ];
        let said = keys(&ssd);
        assert_eq!(
            said.iter()
                .map(|(number_of, key)| (*number_of, key.as_str()))
                .collect::<Vec<_>>(),
            keyed
        );
        let wear = row(&ssd, 177);
        assert_eq!(
            [
                &wear["current"],
                &wear["worst"],
                &wear["threshold"],
                &wear["raw"]
            ],
            [&json!(92), &json!(92), &json!(0), &json!(279)]
        );
        assert_eq!(row(&ssd, 241)["raw"], json!(40_551_293_619_u64));
        let airflow = row(&ssd, 190);
        assert_eq!(
            [&airflow["current"], &airflow["worst"]],
            [&json!(62), &json!(56)]
        );
    }

    #[test]
    fn the_830_reads_the_life_of_177_and_the_amount_of_241_in_512_byte_units() {
        let read = |id: &str| read_at_start(DriveWord::Samsung, id);
        assert_eq!(read("storage/1/load/life"), Some(92.0));
        assert_eq!(
            read("storage/1/data/written"),
            Some(40_551_293_619.0 * 512.0)
        );
        assert_eq!(read("storage/1/count/power-cycles"), Some(3_036.0));
        // An ATA drive counts no errors the service reads.
        assert_eq!(read("storage/1/count/errors"), None);
        let temperature = read("storage/1/temp/composite").unwrap_or(f64::NAN);
        assert!((temperature - 38.0).abs() <= 2.0, "{temperature}");
    }

    /// The firmware and the partitions every made-up drive is sent with
    /// (ADR-0042), held to what a real table can be, for every drive the
    /// SATA port may have.
    #[test]
    fn the_partitions_fit_the_drive_and_carry_its_letters_for_every_word() {
        for drive in [
            DriveWord::Plain,
            DriveWord::Samsung,
            DriveWord::Asleep,
            DriveWord::Pending,
            DriveWord::Protected,
        ] {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "milliseconds and seconds since 1970"
            )]
            let listed = super::super::inventory::drives(NOW as u64, STARTED as i64, drive, false);
            for info in listed["drives"].as_array().into_iter().flatten() {
                let model = &info["model"];
                let partitions = info["partitions"].as_array().cloned().unwrap_or_default();
                if info["partition_style"].is_null() {
                    assert_eq!(partitions, Vec::<Value>::new(), "{drive:?} {model}");
                    continue;
                }
                assert!(
                    info["firmware"]
                        .as_str()
                        .is_some_and(|firmware| !firmware.is_empty()),
                    "{drive:?} {model}"
                );
                let sum: f64 = partitions
                    .iter()
                    .filter_map(|part| part["bytes"].as_f64())
                    .sum();
                assert!(
                    sum <= info["bytes"].as_f64().unwrap_or_default(),
                    "{drive:?} {model}"
                );
                for volume in info["volumes"].as_array().into_iter().flatten() {
                    let under = partitions
                        .iter()
                        .find(|part| part["letter"] == volume["letter"])
                        .unwrap_or_else(|| panic!("{drive:?} {model} {}:", volume["letter"]));
                    assert!(
                        under["bytes"].as_f64().unwrap_or_default()
                            >= volume["total"].as_f64().unwrap_or_default(),
                        "{drive:?} {model} {}:",
                        volume["letter"]
                    );
                }
            }
        }
    }

    /// The drives and the SATA port's sensors under
    /// `--mock-scenario=limited`: the drive answered nothing - the reason in
    /// place of its table and its verdict, and no value in any of its
    /// sensors, whichever drive it is.
    #[test]
    fn a_drive_that_answered_nothing_has_its_reason_and_no_reading() {
        for drive in [DriveWord::Plain, DriveWord::Samsung] {
            let silent: DriveInfo =
                serde_json::from_value(sata(NOW, STARTED + 5.0, STARTED, drive, true))
                    .unwrap_or_else(|error| panic!("{error}"));
            assert_eq!(silent.why.as_deref(), Some("drive_silent"));
            assert_eq!(silent.attributes.len(), 0);
            assert_eq!((silent.read_at, silent.judged), (None, None));
            assert_eq!(silent.profile, None);
            let probes = sata_probes(STARTED, drive, true);
            assert_eq!(probes.len(), ids(drive).len());
            for probe in &probes {
                assert_eq!((probe.read)(STARTED + 5.0, &|_| 0.0), None, "{}", probe.id);
            }
        }
    }
}
