// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What a SATA drive says about itself, through SMART (ADR-0033).
//!
//! # Where this comes from
//!
//! **Not from LibreHardwareMonitor.** Its 0.9.6 storage code delegates SMART
//! to a third party package (`DiskInfoToolkit.Smart`), so there is no file of
//! its own to port from and nothing of it is taken here. What this needs
//! instead is public twice over:
//!
//! - The way in is Microsoft's, documented in `ntdddisk.h` and exposed by the
//!   `windows` crate with its own names: `SMART_RCV_DRIVE_DATA` carrying a
//!   [`SENDCMDINPARAMS`](windows::Win32::System::Ioctl::SENDCMDINPARAMS), the
//!   command `SMART_CMD` (`0xB0`) with the feature `READ_ATTRIBUTES`
//!   (`0xD0`), and the two magic cylinder bytes `SMART_CYL_LOW` (`0x4F`) and
//!   `SMART_CYL_HI` (`0xC2`) that tell a drive this is a SMART command and
//!   not a read.
//! - The 512 bytes that come back are the ATA/ATAPI standard's attribute
//!   table: two bytes of revision, then thirty entries of twelve bytes.
//!
//! # What is read, and what is deliberately left alone
//!
//! An attribute's **number** is standard; its **meaning** very often is not.
//! Attribute 9 is power on hours on every drive ever made, and attribute 231
//! is the remaining life on one make and the drive temperature on another.
//! ADR-0014 says both mistakes this project has made were mistakes of
//! meaning on correctly copied addresses, so only the numbers that mean one
//! thing everywhere become readings:
//!
//! | Attribute | Meaning |
//! |---|---|
//! | 9 | power on hours |
//! | 12 | power cycle count |
//! | 194 | drive temperature |
//! | 190 | airflow temperature, where 194 is absent |
//!
//! # A hard disk is not woken (ADR-0166)
//!
//! Reading these attributes spins a sleeping disk up. ADR-0033 asked for
//! ATA `CHECK POWER MODE` (`E5h`) first, which the legacy SMART control code
//! cannot carry - it accepts SMART commands and nothing else. ADR-0166 asks
//! Windows instead, before this file is reached: whether the drive spins
//! (`StorageDeviceSeekPenaltyProperty`) and, where it does or Windows does
//! not say, whether it is running (`GetDevicePowerState` on a handle opened
//! for queries alone; `storage::awake`). Only a disk Windows says is
//! running is read. Not measured on a real hard disk yet.
//!
//! Everything else travels as the **table**, which ADR-0033 wanted anyway:
//! number, value, worst, threshold and the raw bytes, exactly as the drive
//! keeps them.
//!
//! # A maker's meanings, where its profile is ported
//!
//! Since ADR-0162 a drive whose maker is known by its profile
//! (`profile.rs`, ported from DiskInfoToolkit) has its rows named and its
//! life and amounts read the maker's way - Samsung only, for now. Every
//! such figure carries its profile and the attribute it came from
//! ([`super::Derived`]), and a drive no ported profile knows is read as
//! before: the four numbers above and the bare table.

use windows::Win32::System::Ioctl::READ_ATTRIBUTE_BUFFER_SIZE;

use super::judge;
use super::profile::{self, Naming};
use super::{Attribute, Health, Quantity};

/// The feature that asks for the attribute values, `0xD0`.
///
/// Written out because a register takes one byte and the crate keeps these
/// as words. The assertion below is what makes writing it out safe: it is
/// Microsoft's value or it does not compile.
pub(super) const READ_ATTRIBUTES: u8 = 0xD0;
const _: () = assert!(windows::Win32::System::Ioctl::READ_ATTRIBUTES == READ_ATTRIBUTES as u32);

/// The SMART feature that reads the thresholds, one sector beside the
/// attributes (`READ_THRESHOLDS` in `ntdddisk.h`). Microsoft's value or it
/// does not compile.
pub(super) const READ_THRESHOLDS: u8 = 0xD1;
const _: () = assert!(windows::Win32::System::Ioctl::READ_THRESHOLDS == READ_THRESHOLDS as u32);
const _: () = assert!(windows::Win32::System::Ioctl::READ_THRESHOLD_BUFFER_SIZE as usize == ANSWER);

/// Length of the answer: one sector.
pub(super) const ANSWER: usize = READ_ATTRIBUTE_BUFFER_SIZE as usize;

/// Bytes before the first attribute: the data structure revision.
const FIRST: usize = 2;

/// Bytes per attribute entry.
const ENTRY: usize = 12;

/// Entries the table holds.
const ENTRIES: usize = 30;

/// An entry that is all zero is an empty slot, not an attribute numbered nought.
const EMPTY: u8 = 0;

/// Power on hours - the one attribute every drive keeps the same way.
const POWER_ON_HOURS: u8 = 9;

/// How often the drive has been switched on.
const POWER_CYCLES: u8 = 12;

/// Drive temperature.
const TEMPERATURE: u8 = 194;

/// Airflow temperature, read only where there is no 194.
const AIRFLOW_TEMPERATURE: u8 = 190;

/// A temperature that no drive is at, in either direction.
///
/// The raw field of a temperature attribute holds more than the temperature
/// on many drives - minimum and maximum live in its upper bytes - so the low
/// byte is what is read, and a value outside this range means the guess was
/// wrong rather than that the drive is on fire.
const PLAUSIBLE: std::ops::RangeInclusive<i32> = -40..=120;

/// One row of the table, as the drive keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Row {
    /// The attribute number.
    pub number: u8,
    /// The normalised value: how healthy the drive calls this, counting down.
    pub value: u8,
    /// The worst that value has ever been.
    pub worst: u8,
    /// Below which the drive calls the attribute failed.
    pub threshold: u8,
    /// The six raw bytes, little endian, as read.
    pub raw: u64,
}

/// Reads the attribute table out of one sector.
///
/// `None` for an answer that is not one: a sector that is too short, or one
/// with no attribute in it at all. A drive that answers with an empty table
/// has nothing to say, and saying nothing is the honest report of that.
pub(super) fn rows(sector: &[u8]) -> Option<Vec<Row>> {
    if sector.len() < FIRST + ENTRIES * ENTRY {
        return None;
    }

    let rows: Vec<Row> = sector
        .get(FIRST..FIRST + ENTRIES * ENTRY)
        .unwrap_or_default()
        .as_chunks::<ENTRY>()
        .0
        .iter()
        .filter_map(|entry| {
            // Bytes 1 and 2 are the status flags, which say whether the
            // attribute is pre-failure or merely counted. Kept out: it
            // describes the attribute, not the drive's state. Byte 11 is
            // reserved, and not the threshold it was read as until 2026-10-24:
            // the thresholds come in a sector of their own
            // ([`with_thresholds`]).
            let [number, _, _, value, worst, r0, r1, r2, r3, r4, r5, _] = *entry;
            if number == EMPTY {
                return None;
            }
            Some(Row {
                number,
                value,
                worst,
                threshold: 0,
                raw: u64::from(r0)
                    | u64::from(r1) << 8
                    | u64::from(r2) << 16
                    | u64::from(r3) << 24
                    | u64::from(r4) << 32
                    | u64::from(r5) << 40,
            })
        })
        .collect();

    (!rows.is_empty()).then_some(rows)
}

/// Puts each attribute's threshold into its row, out of the sector the
/// feature `READ_THRESHOLDS` answers with.
///
/// That sector has the attribute table's shape - two bytes of revision, then
/// thirty entries of twelve bytes - with the attribute's number in the first
/// byte of an entry and its threshold in the second; the other ten are
/// reserved. Matched by number rather than by position: nothing promises the
/// two tables list their attributes in the same order. A row the sector does
/// not name keeps nought, which is how [`Row::threshold`] says "none".
///
/// Without it every threshold was nought, and the drive's own verdict - a value
/// fallen under its threshold - was never seen (ADR-0166).
pub(super) fn with_thresholds(mut rows: Vec<Row>, sector: &[u8]) -> Vec<Row> {
    let Some(table) = sector.get(FIRST..FIRST + ENTRIES * ENTRY) else {
        return rows;
    };
    for &[number, threshold, ..] in table.as_chunks::<ENTRY>().0 {
        if number == EMPTY {
            continue;
        }
        if let Some(row) = rows.iter_mut().find(|row| row.number == number) {
            row.threshold = threshold;
        }
    }
    rows
}

/// Turns the rows into the readings every drive class shares.
///
/// The four attributes that mean one thing on every drive, and what the
/// drive's maker's profile says beside them where it is ported (ADR-0162).
/// `model` and `firmware` are what the drive calls itself, for the profile;
/// `hard_disk` says whether it spins, as far as Windows says
/// ([`super::Drive::hard_disk`]), which chooses the names of its rows and
/// whether it is judged here (ADR-0166).
pub(super) fn health(rows: &[Row], model: &str, firmware: &str, hard_disk: bool) -> Health {
    let raw_of = |number: u8| {
        rows.iter()
            .find(|row| row.number == number)
            .map(|row| row.raw)
    };
    let ids: Vec<u8> = rows.iter().map(|row| row.number).collect();
    let profile = profile::resolve(model, firmware, &ids);
    let kept: Vec<profile::Kept> = rows
        .iter()
        .map(|row| profile::Kept {
            number: row.number,
            value: row.value,
            raw: row.raw,
        })
        .collect();
    let maker = profile::readings(profile, &kept);

    let degrees = |number: u8| {
        raw_of(number).and_then(|raw| {
            // The low byte, because the upper ones carry the lifetime
            // minimum and maximum on drives that keep them.
            let low = u8::try_from(raw & 0xFF).unwrap_or(0);
            let celsius = i32::from(low);
            PLAUSIBLE.contains(&celsius).then(|| f64::from(celsius))
        })
    };

    Health {
        temperature: degrees(TEMPERATURE).or_else(|| degrees(AIRFLOW_TEMPERATURE)),
        warning: None,
        critical: None,
        others: Vec::new(),
        life_left: maker.life,
        spare: None,
        read_bytes: maker.read,
        written_bytes: maker.written,
        power_on_hours: raw_of(POWER_ON_HOURS),
        power_cycles: raw_of(POWER_CYCLES),
        errors: None,
        // What the drive said, beside what this made of it (ADR-0033).
        attributes: table(rows, profile::naming(profile, hard_disk)),
        derived: maker.derived,
        judged: hard_disk
            .then(|| {
                let judged: Vec<judge::Row> = rows
                    .iter()
                    .map(|row| judge::Row {
                        number: row.number,
                        value: row.value,
                        threshold: row.threshold,
                        raw: row.raw,
                    })
                    .collect();
                judge::hard_disk(&judged)
            })
            .flatten(),
    }
}

/// The table as the interface shows it, one line per attribute.
///
/// The key is a language neutral code where the number means one thing
/// everywhere, or where the table the drive is named from names it
/// (`profile::naming`: a maker's, ADR-0162, or the generic one, ADR-0166),
/// and empty where neither does. An empty key is the interface's cue to show
/// the bare number instead of inventing a name for it
/// (`docs/02-architecture/ipc.md`).
pub(super) fn table(rows: &[Row], naming: Naming) -> Vec<Attribute> {
    rows.iter()
        .map(|row| {
            let (key, quantity) = match row.number {
                POWER_ON_HOURS => ("power-on-hours", Quantity::Hours),
                POWER_CYCLES => ("power-cycles", Quantity::Count),
                TEMPERATURE | AIRFLOW_TEMPERATURE => ("temperature", Quantity::Count),
                number => profile::name(naming, number).unwrap_or(("", Quantity::Count)),
            };
            Attribute {
                key: key.to_owned(),
                number: Some(row.number),
                quantity,
                raw: row.raw,
                current: Some(row.value),
                worst: Some(row.worst),
                threshold: Some(row.threshold),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Derived;

    /// Builds a sector holding the given attributes.
    fn sector(attributes: &[(u8, u8, u8, u8, u64)]) -> Vec<u8> {
        let mut sector = vec![0u8; ANSWER];
        sector[0] = 0x10; // revision, as drives report it
        for (index, &(number, value, worst, threshold, raw)) in attributes.iter().enumerate() {
            let at = FIRST + index * ENTRY;
            sector[at] = number;
            sector[at + 1] = 0x00;
            sector[at + 2] = 0x00;
            sector[at + 3] = value;
            sector[at + 4] = worst;
            for byte in 0..6 {
                sector[at + 5 + byte] = ((raw >> (8 * byte)) & 0xFF) as u8;
            }
            // Byte 11 is reserved: something a drive may fill, and that is no
            // threshold.
            sector[at + 11] = threshold.wrapping_add(1);
        }
        sector
    }

    /// Builds the sector `READ_THRESHOLDS` answers with: number and
    /// threshold, the other ten bytes of an entry reserved.
    fn limits(thresholds: &[(u8, u8)]) -> Vec<u8> {
        let mut sector = vec![0u8; ANSWER];
        sector[0] = 0x10;
        for (index, &(number, threshold)) in thresholds.iter().enumerate() {
            let at = FIRST + index * ENTRY;
            sector[at] = number;
            sector[at + 1] = threshold;
        }
        sector
    }

    /// A threshold is read from the drive's threshold sector and matched by
    /// number, and the attribute sector's reserved byte is not one. A hard disk
    /// whose reallocated sectors fell under their threshold is then judged by
    /// that, as it says itself (ADR-0166).
    #[test]
    fn the_thresholds_come_from_their_own_sector() {
        let attributes = sector(&[
            (5, 3, 3, 0, 1_200),
            (9, 97, 97, 0, 11_000),
            (194, 70, 60, 0, 30),
        ]);
        let rows = rows(&attributes).expect("three attributes");
        assert!(
            rows.iter().all(|row| row.threshold == 0),
            "nothing from byte 11"
        );

        // In another order than the attributes, as nothing forbids.
        let rows = with_thresholds(rows, &limits(&[(9, 0), (194, 0), (5, 36)]));
        let threshold = |number: u8| {
            rows.iter()
                .find(|row| row.number == number)
                .map(|row| row.threshold)
        };
        assert_eq!(threshold(5), Some(36));
        assert_eq!(threshold(9), Some(0));

        // Serious, by the drive's own verdict - read with every threshold
        // nought, the pending sectors alone made it one to watch.
        let health = health(&rows, "", "", true);
        assert_eq!(
            health
                .judged
                .map(|judged| (judged.verdict, judged.attribute)),
            Some((crate::storage::Verdict::Serious, Some(5)))
        );
        let table = table(&rows, Naming::Numbers);
        assert_eq!(table[0].threshold, Some(36));
    }

    /// A threshold sector that is not one leaves the rows as they were.
    #[test]
    fn a_short_threshold_sector_changes_nothing() {
        let rows = rows(&sector(&[(5, 3, 3, 0, 1)])).expect("one");
        let kept = with_thresholds(rows.clone(), &[5, 36]);
        assert_eq!(kept, rows);
    }

    /// The values of the drive this was written for.
    ///
    /// A SAMSUNG SSD 830 on the test machine, as readings recorded on that
    /// machine on 2026-09-25 show it: 35 °C, 11361 hours, 3031 power cycles. The
    /// numbers are the point - a layout that slipped by one byte would still
    /// produce plausible looking values, and only a known drive catches it.
    #[test]
    fn a_known_drive_reads_as_it_was_recorded() {
        let sector = sector(&[
            (9, 99, 99, 0, 11_361),
            (12, 99, 99, 0, 3_031),
            (194, 68, 60, 0, 35),
            (177, 92, 92, 0, 92),
        ]);
        let rows = rows(&sector).expect("four attributes");
        assert_eq!(rows.len(), 4);

        let health = health(&rows, "", "", false);
        assert_eq!(health.temperature, Some(35.0));
        assert_eq!(health.power_on_hours, Some(11_361));
        assert_eq!(health.power_cycles, Some(3_031));

        // Without a model and with a list no profile knows, attribute 177
        // stays a row and does not become a reading (ADR-0162: only a
        // drive whose maker is known gets the maker's meanings).
        assert_eq!(health.life_left, None, "no meaning claimed for 177");
        assert_eq!(health.derived, None);
        assert_eq!(
            table(&rows, Naming::Numbers).len(),
            4,
            "but it is in the table"
        );
    }

    /// The test machine's Samsung SSD 830 in full, as its drive page showed
    /// it on 2026-10-17: number, value, worst,
    /// threshold and raw value of its fourteen attributes, no serial number.
    /// Its profile names the rows and gives life and amount written
    /// (ADR-0162).
    #[test]
    fn the_test_machine_s_samsung_reads_by_its_profile() {
        let sector = sector(&[
            (5, 100, 100, 0, 0),
            (9, 97, 97, 0, 11_374),
            (12, 96, 96, 0, 3_036),
            (177, 92, 92, 0, 279),
            (179, 100, 100, 0, 0),
            (181, 100, 100, 0, 0),
            (182, 100, 100, 0, 0),
            (183, 100, 100, 0, 0),
            (187, 100, 100, 0, 0),
            (190, 62, 56, 0, 38),
            (195, 200, 200, 0, 0),
            (199, 253, 253, 0, 0),
            (235, 99, 99, 0, 202),
            (241, 99, 99, 0, 40_551_293_619),
        ]);
        let rows = rows(&sector).expect("fourteen attributes");
        let health = health(&rows, "SAMSUNG SSD 830 Series", "", false);

        // The current value of 177; 241 in units of 512 bytes; no 242.
        assert_eq!(health.life_left, Some(92.0));
        assert_eq!(health.written_bytes, Some(40_551_293_619 * 512));
        assert_eq!(health.read_bytes, None);
        assert_eq!(
            health.derived,
            Some(Derived {
                profile: "samsung",
                life: Some(177),
                written: Some(241),
                read: None,
            })
        );
        // The standard readings as before.
        assert_eq!(health.power_on_hours, Some(11_374));
        assert_eq!(health.temperature, Some(38.0), "190, there being no 194");

        let keys: Vec<&str> = health
            .attributes
            .iter()
            .map(|row| row.key.as_str())
            .collect();
        assert_eq!(
            keys,
            [
                "reallocated-sectors",
                "power-on-hours",
                "power-cycles",
                "wear-leveling",
                "used-reserved-blocks",
                "program-fails",
                "erase-fails",
                "runtime-bad-blocks",
                "uncorrectable-errors",
                "temperature",
                "ecc-error-rate",
                "crc-errors",
                "por-recoveries",
                "host-written",
            ]
        );
    }

    /// A temperature attribute that carries its minimum and maximum too.
    ///
    /// Many drives pack the lifetime extremes into the upper raw bytes. Read
    /// whole, this drive would be at 2.3 million degrees.
    #[test]
    fn only_the_low_byte_of_a_temperature_is_the_temperature() {
        // The six raw bytes as such a drive keeps them: 35 degrees now, 20
        // at its coldest, 54 at its hottest.
        let packed = u64::from_le_bytes([35, 0, 20, 0, 54, 0, 0, 0]);
        let rows = rows(&sector(&[(194, 68, 60, 0, packed)])).expect("one attribute");
        assert_eq!(health(&rows, "", "", false).temperature, Some(35.0));
    }

    /// Where 194 is missing, 190 stands in - and not the other way round.
    #[test]
    fn airflow_temperature_is_the_fallback_and_not_the_first_choice() {
        let only_airflow = rows(&sector(&[(190, 70, 70, 0, 41)])).expect("one");
        assert_eq!(health(&only_airflow, "", "", false).temperature, Some(41.0));

        let both = rows(&sector(&[(190, 70, 70, 0, 41), (194, 68, 60, 0, 35)])).expect("two");
        assert_eq!(
            health(&both, "", "", false).temperature,
            Some(35.0),
            "194 wins"
        );
    }

    /// An implausible temperature is no temperature.
    #[test]
    fn a_temperature_no_drive_reaches_is_not_reported() {
        let rows = rows(&sector(&[(194, 68, 60, 0, 200)])).expect("one");
        assert_eq!(health(&rows, "", "", false).temperature, None);
    }

    /// An empty slot is not an attribute numbered nought.
    #[test]
    fn empty_slots_are_not_attributes() {
        let mut filled = sector(&[(9, 99, 99, 0, 100)]);
        // Leave a gap and put something after it, the way a drive does.
        let at = FIRST + 5 * ENTRY;
        filled[at] = 194;
        filled[at + 5] = 35;

        let rows = rows(&filled).expect("two attributes across a gap");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].number, 9);
        assert_eq!(rows[1].number, 194);
    }

    /// A sector that is not one is refused rather than read.
    #[test]
    fn a_short_answer_is_no_answer() {
        assert!(rows(&[0u8; 64]).is_none());
        assert!(rows(&[]).is_none());
        // Long enough, but with nothing in it.
        assert!(rows(&vec![0u8; ANSWER]).is_none());
    }
}
