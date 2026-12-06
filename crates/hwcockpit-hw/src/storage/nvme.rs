// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from DiskInfoToolkit, the storage layer
// LibreHardwareMonitor uses today, and therefore stays under the Mozilla
// Public License 2.0 (ADR-0003, ADR-0033).
// Copyright (c) 2026 Florian K.
//
// Source:  DiskInfoToolkit, commit a6ea726b6118d4469d1228e19b5db0f3437864dc
//          DiskInfoToolkit/Probes/NvmeProbe.cs
//            - TryStorageQueryNvmeSmartLog(), lines 220-233: the query for
//              log page 02h, and the namespace values a driver may want
//            - ExecuteNvmeStorageQuery(), lines 235-285: one buffer for the
//              query and its answer, and where the payload begins
//          DiskInfoToolkit/Probes/NvmeSmartLogParser.cs
//            - BuildSmartAttributes(), lines 100-152: every offset of the
//              health page
// Checked against:
//          Microsoft Learn, "Working with NVMe Drives": the query, and the
//            rule that a log page request reads at least 512 bytes
//
//! What an NVMe drive says about its health (F-034, ADR-0033).
//!
//! Log page 02h, the SMART / Health Information page, is the one page every
//! NVMe controller has to answer. It carries the temperature, how much of
//! the drive's life is used up, how much has been written to it and the
//! counters a failing drive shows first.
//!
//! It comes through `IOCTL_STORAGE_QUERY_PROPERTY`, not through the
//! pass-through: Microsoft reserves the pass-through for vendor-specific
//! commands, and says these queries are answered while I/O keeps running.
//!
//! Everything below the query is arithmetic on a byte array, which is why
//! the parsing is testable without a drive.

use super::{Attribute, Health, Quantity};

/// Log page 02h, SMART / Health Information.
pub(super) const HEALTH_PAGE: u32 = 0x02;

/// What a health page has to hold before it is worth reading: up to and
/// including the error log entry count (offset 176 plus its 16 bytes).
const SHORTEST: usize = 192;

/// One data unit of the counters at offsets 32 and 48: a thousand blocks of
/// 512 bytes each (NVMe base specification, Data Units Read / Written).
const DATA_UNIT: u64 = 1000 * 512;

/// Kelvin at nought degrees Celsius.
///
/// Whole Kelvin is all the page carries, and the storage stack of Windows
/// itself subtracts the whole 273 rather than 273.15.
const ZERO_CELSIUS: u16 = 273;

/// What the page says, turned into readings and into the table the interface
/// shows.
///
/// A page shorter than [`SHORTEST`] is no page: the drive answered, but not
/// with this. Single values that a drive does not keep read as nought, and a
/// nought that cannot be true - a temperature of absolute zero, a life of
/// which nothing is used - stays missing rather than becoming a reading.
pub(super) fn health(page: &[u8]) -> Option<Health> {
    if page.len() < SHORTEST {
        return None;
    }

    let composite = u16_at(page, 1);
    let spare = u8_at(page, 3);
    let used = u8_at(page, 5);

    Some(Health {
        temperature: (composite > 0).then(|| celsius(composite)),
        warning: None,
        critical: None,
        others: sensors(page),
        life_left: Some(life_left(used)),
        spare: Some(f64::from(spare)),
        read_bytes: Some(bytes_of(u64_at(page, 32))),
        written_bytes: Some(bytes_of(u64_at(page, 48))),
        power_on_hours: Some(u64_at(page, 128)),
        power_cycles: Some(u64_at(page, 112)),
        errors: Some(u64_at(page, 160)),
        attributes: table(page),
        // Named by the standard, not by a maker's profile (ADR-0162).
        derived: None,
        judged: None,
    })
}

/// Every field of the page, row by row, in the order the page keeps them.
///
/// A drive fills in as much of the page as it keeps; the later blocks are
/// optional, which is why each is only read once the page is long enough to
/// hold it.
fn table(page: &[u8]) -> Vec<Attribute> {
    let mut rows = vec![
        row(
            "critical-warning",
            Quantity::Flags,
            u64::from(u8_at(page, 0)),
        ),
        row(
            "composite-temperature",
            Quantity::Kelvin,
            u64::from(u16_at(page, 1)),
        ),
        row(
            "available-spare",
            Quantity::Percent,
            u64::from(u8_at(page, 3)),
        ),
        row(
            "available-spare-threshold",
            Quantity::Percent,
            u64::from(u8_at(page, 4)),
        ),
        row(
            "percentage-used",
            Quantity::Percent,
            u64::from(u8_at(page, 5)),
        ),
        row("data-read", Quantity::Bytes, bytes_of(u64_at(page, 32))),
        row("data-written", Quantity::Bytes, bytes_of(u64_at(page, 48))),
        row("host-reads", Quantity::Count, u64_at(page, 64)),
        row("host-writes", Quantity::Count, u64_at(page, 80)),
        row("controller-busy-time", Quantity::Minutes, u64_at(page, 96)),
        row("power-cycles", Quantity::Count, u64_at(page, 112)),
        row("power-on-hours", Quantity::Hours, u64_at(page, 128)),
        row("unsafe-shutdowns", Quantity::Count, u64_at(page, 144)),
        row("media-errors", Quantity::Count, u64_at(page, 160)),
        row("error-log-entries", Quantity::Count, u64_at(page, 176)),
    ];

    if page.len() >= 200 {
        rows.push(row(
            "warning-temperature-time",
            Quantity::Minutes,
            u64::from(u32_at(page, 192)),
        ));
        rows.push(row(
            "critical-temperature-time",
            Quantity::Minutes,
            u64::from(u32_at(page, 196)),
        ));
    }

    for (sensor, kelvin) in sensor_values(page) {
        rows.push(row(
            format!("temperature-sensor-{sensor}"),
            Quantity::Kelvin,
            u64::from(kelvin),
        ));
    }

    if page.len() >= 232 {
        rows.push(row(
            "thermal-transitions-1",
            Quantity::Count,
            u64::from(u32_at(page, 216)),
        ));
        rows.push(row(
            "thermal-transitions-2",
            Quantity::Count,
            u64::from(u32_at(page, 220)),
        ));
        rows.push(row(
            "thermal-time-1",
            Quantity::Seconds,
            u64::from(u32_at(page, 224)),
        ));
        rows.push(row(
            "thermal-time-2",
            Quantity::Seconds,
            u64::from(u32_at(page, 228)),
        ));
    }

    rows
}

/// The drive's own sensors, in degrees Celsius.
fn sensors(page: &[u8]) -> Vec<(u8, f64)> {
    sensor_values(page)
        .into_iter()
        .filter_map(|(number, kelvin)| Some((u8::try_from(number).ok()?, celsius(kelvin))))
        .collect()
}

/// Sensors one to eight, each two bytes from offset 200, paired with their
/// number.
///
/// Nought means the drive has no such sensor, not a drive at absolute zero.
fn sensor_values(page: &[u8]) -> Vec<(usize, u16)> {
    if page.len() < 216 {
        return Vec::new();
    }
    (0..8_usize)
        .map(|sensor| (sensor + 1, u16_at(page, 200 + sensor * 2)))
        .filter(|(_, kelvin)| *kelvin != 0)
        .collect()
}

/// One row of the table, as this page fills them: a named field with no
/// number, no normalised value and no threshold of its own.
fn row(key: impl Into<String>, quantity: Quantity, raw: u64) -> Attribute {
    Attribute {
        key: key.into(),
        number: None,
        quantity,
        raw,
        current: None,
        worst: None,
        threshold: None,
    }
}

/// What is left of the drive's life, in percent.
///
/// The page counts the other way round, and it is allowed to count past a
/// hundred: a drive worn beyond its rating keeps working and keeps counting.
/// Below nought there is nothing left to say.
fn life_left(used: u8) -> f64 {
    f64::from(100_u8.saturating_sub(used))
}

/// Data units as bytes.
fn bytes_of(units: u64) -> u64 {
    units.saturating_mul(DATA_UNIT)
}

/// Whole Kelvin as degrees Celsius.
fn celsius(kelvin: u16) -> f64 {
    f64::from(kelvin) - f64::from(ZERO_CELSIUS)
}

/// One byte, or nought past the end.
fn u8_at(page: &[u8], at: usize) -> u8 {
    page.get(at).copied().unwrap_or(0)
}

/// Two bytes, least significant first.
fn u16_at(page: &[u8], at: usize) -> u16 {
    page.get(at..at + 2)
        .and_then(|bytes| bytes.try_into().ok())
        .map_or(0, u16::from_le_bytes)
}

/// Four bytes, least significant first.
fn u32_at(page: &[u8], at: usize) -> u32 {
    page.get(at..at + 4)
        .and_then(|bytes| bytes.try_into().ok())
        .map_or(0, u32::from_le_bytes)
}

/// The lower eight bytes of a counter.
///
/// The page keeps these counters in sixteen bytes. The upper eight would
/// need a drive that has written some ten billion terabytes; the lower eight
/// carry every value a drive reaches.
fn u64_at(page: &[u8], at: usize) -> u64 {
    page.get(at..at + 8)
        .and_then(|bytes| bytes.try_into().ok())
        .map_or(0, u64::from_le_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page as a drive fills it: 512 bytes, with the fields this crate
    /// reads set to values that are told apart at a glance.
    fn page() -> Vec<u8> {
        let mut page = vec![0_u8; 512];
        page[0] = 0; // no warning
        page[1..3].copy_from_slice(&(ZERO_CELSIUS + 41).to_le_bytes());
        page[3] = 100; // spare
        page[4] = 10; // spare threshold
        page[5] = 7; // seven percent used up
        page[32..40].copy_from_slice(&50_000_000_u64.to_le_bytes()); // read
        page[48..56].copy_from_slice(&70_000_000_u64.to_le_bytes()); // written
        page[64..72].copy_from_slice(&1_234_u64.to_le_bytes());
        page[80..88].copy_from_slice(&2_345_u64.to_le_bytes());
        page[96..104].copy_from_slice(&99_u64.to_le_bytes());
        page[112..120].copy_from_slice(&842_u64.to_le_bytes()); // power cycles
        page[128..136].copy_from_slice(&5_123_u64.to_le_bytes()); // hours
        page[144..152].copy_from_slice(&3_u64.to_le_bytes());
        page[160..168].copy_from_slice(&0_u64.to_le_bytes()); // media errors
        page[176..184].copy_from_slice(&12_u64.to_le_bytes());
        page[192..196].copy_from_slice(&0_u32.to_le_bytes());
        page[196..200].copy_from_slice(&0_u32.to_le_bytes());
        page[200..202].copy_from_slice(&(ZERO_CELSIUS + 39).to_le_bytes()); // sensor 1
        page[202..204].copy_from_slice(&(ZERO_CELSIUS + 55).to_le_bytes()); // sensor 2
        page
    }

    #[test]
    fn a_page_becomes_the_readings_the_engine_wants() {
        let health = health(&page()).expect("a full page");

        assert_eq!(health.temperature, Some(41.0));
        assert_eq!(health.life_left, Some(93.0), "seven percent used up");
        assert_eq!(health.spare, Some(100.0));
        assert_eq!(health.power_on_hours, Some(5_123));
        assert_eq!(health.power_cycles, Some(842));
        assert_eq!(health.errors, Some(0));
        assert_eq!(
            health.written_bytes,
            Some(70_000_000 * 512_000),
            "data units are a thousand blocks of 512 bytes"
        );
        assert_eq!(
            health.others,
            vec![(1, 39.0), (2, 55.0)],
            "two sensors, six silent"
        );
    }

    #[test]
    fn the_table_holds_what_the_drive_said_not_what_we_made_of_it() {
        let health = health(&page()).expect("a full page");
        let find = |key: &str| {
            health
                .attributes
                .iter()
                .find(|attribute| attribute.key == key)
                .expect("the key is in the table")
        };

        let temperature = find("composite-temperature");
        assert_eq!(temperature.raw, u64::from(ZERO_CELSIUS + 41));
        assert_eq!(temperature.quantity, Quantity::Kelvin);

        let used = find("percentage-used");
        assert_eq!(
            used.raw, 7,
            "the page counts what is used up, not what is left"
        );

        assert!(
            health
                .attributes
                .iter()
                .all(|attribute| attribute.number.is_none()),
            "NVMe has named fields, not numbered attributes"
        );
    }

    #[test]
    fn a_drive_past_its_rating_has_nothing_left_rather_than_less_than_nothing() {
        assert_eq!(life_left(0), 100.0);
        assert_eq!(life_left(100), 0.0);
        assert_eq!(life_left(255), 0.0);
    }

    #[test]
    fn an_answer_too_short_to_be_a_page_is_no_page() {
        assert!(health(&[]).is_none());
        assert!(health(&[0_u8; SHORTEST - 1]).is_none());
        assert!(health(&[0_u8; SHORTEST]).is_some());
    }

    #[test]
    fn a_drive_without_a_temperature_reports_none_rather_than_absolute_zero() {
        let health = health(&[0_u8; 512]).expect("a page of noughts is still a page");

        assert_eq!(health.temperature, None);
        assert!(health.others.is_empty(), "nought means no such sensor");
    }
}
