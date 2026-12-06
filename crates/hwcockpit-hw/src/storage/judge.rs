// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from DiskInfoToolkit and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003, ADR-0166).
// Copyright (c) 2026 Florian K.
//
// Source:  DiskInfoToolkit, commit 87ffc498301c92ef61d2b8c3066928bf4cf51409
//          DiskInfoToolkit/Smart/StorageHealthStatusReader.cs
//            - GetAtaLikeStatus(), lines 100-158: the branch for a drive that
//              is not an SSD, and "no verdict" where nothing is known
//            - HasDuplicateAttributeIds, line 236 on
//            - HasHddThresholdFailure, lines 301-319, and
//              IsHddThresholdMonitoredAttribute, lines 376-389
//            - HasHddSectorCaution, lines 339-356, and
//              IsHddSectorCautionAttribute, lines 371-374
//
//! How a hard disk stands, by its attributes (ADR-0166, decision B1).
//!
//! An NVMe drive and an SSD with a maker's profile are judged by the window
//! from their life, spare and errors (`verdict` in
//! `crates/hwcockpit-ui-core/src/drives.rs`). A hard disk gives none of the three,
//! so it is judged here, by the rule the template has for a drive that is not
//! an SSD:
//!
//! - **serious** where an attribute of a fixed list has a threshold above
//!   nought and its current value is below it - the drive's own verdict
//!   that this attribute has failed;
//! - **watch** where the raw value of 05h (reallocated sectors), C5h
//!   (pending sectors) or C6h (uncorrectable sectors) is above nought;
//! - **healthy** otherwise;
//! - **nothing** where the drive keeps none of those attributes, or keeps
//!   one number twice, which the template does not judge either.
//!
//! Each verdict but healthy names the attribute it rests on, so that the
//! window can say why.

use super::Verdict;

/// One attribute as the rule reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    /// The attribute number.
    pub number: u8,
    /// The normalised value, counting down.
    pub value: u8,
    /// The threshold the drive keeps for it; nought for none.
    pub threshold: u8,
    /// The raw value.
    pub raw: u64,
}

/// What a hard disk's attributes say about it, and which attribute says so.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Judged {
    /// How it stands.
    pub verdict: Verdict,
    /// The attribute the verdict rests on; nothing for healthy.
    pub attribute: Option<u8>,
}

/// Whether the drive's own threshold of this attribute is one the rule
/// reads (`IsHddThresholdMonitoredAttribute`).
fn monitored(number: u8) -> bool {
    matches!(
        number,
        0x01..=0x0D
            | 0x16
            | 0xBB..=0xBD
            | 0xBF..=0xC1
            | 0xC3..=0xD1
            | 0xD3..=0xD4
            | 0xDC..=0xE4
            | 0xE6..=0xE7
            | 0xF0
            | 0xFA
            | 0xFE
    )
}

/// The three that count sectors (`IsHddSectorCautionAttribute`).
fn counts_sectors(number: u8) -> bool {
    matches!(number, 0x05 | 0xC5 | 0xC6)
}

/// How a hard disk stands, or nothing where its attributes do not say.
#[must_use]
pub fn hard_disk(rows: &[Row]) -> Option<Judged> {
    // A number kept twice: the template judges nothing then.
    let mut seen = [false; 256];
    for row in rows {
        // One place for every value of a byte: always there.
        let slot = seen.get_mut(usize::from(row.number))?;
        if *slot {
            return None;
        }
        *slot = true;
    }

    if let Some(failed) = rows
        .iter()
        .find(|row| monitored(row.number) && row.threshold != 0 && row.value < row.threshold)
    {
        return Some(Judged {
            verdict: Verdict::Serious,
            attribute: Some(failed.number),
        });
    }

    // The low four bytes, as the template reads them (`GetRawUInt32`), and
    // all ones is a value the drive did not fill in.
    let counted = |row: &&Row| {
        let low = row.raw & 0xFFFF_FFFF;
        counts_sectors(row.number) && low != 0 && low != 0xFFFF_FFFF
    };
    if let Some(sectors) = rows.iter().find(counted) {
        return Some(Judged {
            verdict: Verdict::Watch,
            attribute: Some(sectors.number),
        });
    }

    let known = rows
        .iter()
        .any(|row| (monitored(row.number) && row.threshold != 0) || counts_sectors(row.number));
    known.then_some(Judged {
        verdict: Verdict::Healthy,
        attribute: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(number: u8, value: u8, threshold: u8, raw: u64) -> Row {
        Row {
            number,
            value,
            threshold,
            raw,
        }
    }

    #[test]
    fn a_disk_with_nothing_counted_is_healthy() {
        let rows = [
            row(0x01, 200, 51, 0),
            row(0x05, 200, 140, 0),
            row(0xC5, 200, 0, 0),
        ];
        assert_eq!(
            hard_disk(&rows),
            Some(Judged {
                verdict: Verdict::Healthy,
                attribute: None
            })
        );
    }

    #[test]
    fn a_counted_sector_is_worth_watching() {
        let rows = [row(0x05, 200, 140, 0), row(0xC5, 200, 0, 3)];
        assert_eq!(
            hard_disk(&rows),
            Some(Judged {
                verdict: Verdict::Watch,
                attribute: Some(0xC5)
            })
        );
        // All ones is a value the drive left unfilled, not four billion.
        assert_eq!(
            hard_disk(&[row(0xC6, 100, 0, 0xFFFF_FFFF)]).map(|judged| judged.verdict),
            Some(Verdict::Healthy)
        );
    }

    #[test]
    fn a_value_below_its_threshold_is_serious_whatever_else_is_counted() {
        let rows = [row(0xC5, 200, 0, 8), row(0x03, 20, 21, 0)];
        assert_eq!(
            hard_disk(&rows),
            Some(Judged {
                verdict: Verdict::Serious,
                attribute: Some(0x03)
            })
        );
        // A threshold of nought is none, and a number off the list is not read.
        assert_eq!(
            hard_disk(&[row(0x03, 0, 0, 0), row(0xF1, 1, 50, 0)]),
            None,
            "neither tells anything"
        );
    }

    #[test]
    fn a_number_kept_twice_is_not_judged() {
        assert_eq!(
            hard_disk(&[row(0x05, 100, 10, 0), row(0x05, 5, 10, 0)]),
            None
        );
    }
}
