// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Finding the telemetry regions: the telemetry DVSEC in configuration
//! space, the discovery table it points to in BAR0, and per entry a GUID
//! and where its region lies.
//!
//! # The source
//!
//! Intel, *Intel Platform Monitoring Technology (Intel PMT) Technical
//! Specification*, document 710389, revision 3.4 (February 2026), read on
//! 2026-10-20:
//!
//! - **The DVSEC** (section 10.2.2, tables 10-1 to 10-4): a designated
//!   vendor-specific extended capability of vendor 8086h; at its offset plus
//!   8h the entry size in DWORDs (bits 31:24), the number of entries (23:16)
//!   and the DVSEC ID (15:0) - 2h for an aggregator, 3h a watcher, 4h a crash
//!   log (section 10.5.1); at plus Ch the table's offset (31:3) in the BAR the
//!   table BIR (2:0) names, 0 for BAR0.
//! - **A discovery entry** (section 7.1, table 7-1 and tables 7-2 to 7-5):
//!   its first DWORD the access type (3:0), the telemetry type (7:4: 0
//!   standard, 2 fixed), the version (11:8), the record count (27:12) and
//!   the record size in DWORDs (31:28); the second the GUID; the third, for
//!   access type 2 ("BAR ID plus offset"), the BAR (2:0) and the region's
//!   offset into it with those three bits cleared; the fourth the telemetry
//!   definition, defined for the fixed type alone.
//! - **Access type 3** ("local") gives an offset relative to the end of the
//!   discovery structure; access type 1 a region in another function. The
//!   notebook's four entries are all of type 2, and the other two are not
//!   read ([`NotRead::AccessType`]): what "the end of the discovery
//!   structure" is for a table of several entries the section leaves open,
//!   and a region in another device is not what the module maps.
//!
//! The notebook's table agrees: entry size 4, four entries at BAR0 `0x9000`,
//! each of access type 2 and BAR 0 (seen on 2026-10-20).
//!
//! # What is not read
//!
//! A region whose GUID is not in the table ([`NotRead::UnknownGuid`]), of an
//! access type other than 2, in another BAR, or whose end - its offset plus
//! the size Intel's index gives the GUID - lies past the 64 KiB the module
//! maps ([`NotRead::PastWindow`]): each is named, with its GUID, in the
//! hardware report. The watcher's and the crash log's DVSECs are never
//! followed: only the aggregator's (ADR-0184).
//!
//! The record count and record size are reported, not used: on the notebook
//! the record size reads nought, and the counts of the two fixed regions (149
//! and 33) are smaller than the sizes Intel's index gives them (704 and 200
//! bytes) - the end is taken from the index.

use super::table::{self, Family, Layout};
use super::{Capability, DESIGNATED_VENDOR_SPECIFIC, LAST_CONFIG_OFFSET, VendorHeader};
use crate::HwError;

/// Intel's vendor ID, as a DVSEC's first header carries it.
pub const INTEL: u16 = 0x8086;

/// The DVSEC ID of a telemetry aggregator (table 10-3).
pub const AGGREGATOR: u16 = 0x2;

/// The access type "BAR ID plus offset in the same function" (table 7-1).
pub const BAR_AND_OFFSET: u8 = 0x2;

/// The fewest DWORDs a version 0 entry has (section 7.1.2).
const ENTRY_DWORDS: u8 = 4;

/// The telemetry DVSEC's words past its two headers (table 10-3 and 10-4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dvsec {
    /// Where the capability is in configuration space.
    pub at: u16,
    /// The DVSEC ID: 2 for an aggregator.
    pub id: u16,
    /// How many entries the discovery table has.
    pub entries: u8,
    /// How many DWORDs each entry has.
    pub entry_dwords: u8,
    /// The BAR the table is in: 0 for BAR0.
    pub bar: u8,
    /// The table's offset in that BAR.
    pub offset: u32,
}

impl Dvsec {
    /// Decodes the words at the capability's offset plus 8h and plus Ch.
    #[must_use]
    pub fn decode(at: u16, discovery: u32, table: u32) -> Self {
        Self {
            at,
            id: u16::try_from(discovery & 0xFFFF).unwrap_or(0),
            entries: u8::try_from((discovery >> 16) & 0xFF).unwrap_or(0),
            entry_dwords: u8::try_from(discovery >> 24).unwrap_or(0),
            bar: u8::try_from(table & 0x7).unwrap_or(0),
            offset: table & !0x7,
        }
    }
}

/// One entry of the discovery table (table 7-1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    /// Where it is in BAR0.
    pub at: u32,
    /// Its access type: 2 for "BAR ID plus offset".
    pub access: u8,
    /// Its telemetry type: 0 standard, 2 fixed.
    pub kind: u8,
    /// Its version: 0 for an entry of four DWORDs.
    pub version: u8,
    /// Its record count, as reported.
    pub records: u16,
    /// Its record size in DWORDs, as reported.
    pub record_dwords: u8,
    /// The GUID of its region.
    pub guid: u32,
    /// For access type 2: the BAR its region is in.
    pub bar: u8,
    /// For access type 2: the region's offset in that BAR.
    pub offset: u32,
}

impl Entry {
    /// Decodes its first three DWORDs.
    #[must_use]
    pub fn decode(at: u32, words: [u32; 3]) -> Self {
        let [header, guid, address] = words;
        let field = |shift: u32, mask: u32| (header >> shift) & mask;
        Self {
            at,
            access: u8::try_from(field(0, 0xF)).unwrap_or(0),
            kind: u8::try_from(field(4, 0xF)).unwrap_or(0),
            version: u8::try_from(field(8, 0xF)).unwrap_or(0),
            records: u16::try_from(field(12, 0xFFFF)).unwrap_or(0),
            record_dwords: u8::try_from(field(28, 0xF)).unwrap_or(0),
            guid,
            bar: u8::try_from(address & 0x7).unwrap_or(0),
            offset: address & !0x7,
        }
    }
}

/// Why a region is not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotRead {
    /// Its GUID is not in the table.
    UnknownGuid,
    /// Its access type is not 2.
    AccessType(u8),
    /// It is in a BAR other than BAR0, the one the module maps.
    Bar(u8),
    /// Its end lies past the window the module maps.
    PastWindow {
        /// Its offset plus its size, in BAR0.
        end: u64,
    },
    /// A region of the same GUID came first.
    Duplicate,
    /// Its pair's other region is not read: a normal region without its
    /// heartbeat, or a fixed one without its samples.
    Unpaired,
}

impl NotRead {
    /// A language-neutral code, for the log and `system.info`.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::UnknownGuid => "unknown_guid",
            Self::AccessType(_) => "access_type",
            Self::Bar(_) => "other_bar",
            Self::PastWindow { .. } => "past_window",
            Self::Duplicate => "duplicate",
            Self::Unpaired => "unpaired",
        }
    }
}

/// One region the discovery table names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    /// Its entry.
    pub entry: Entry,
    /// Its layout, where the table has one for its GUID.
    pub layout: Option<&'static Layout>,
    /// Why it is not read; `None` where it is.
    pub not_read: Option<NotRead>,
}

/// What the discovery found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Discovery {
    /// The telemetry DVSEC, where there is one.
    pub dvsec: Option<Dvsec>,
    /// Why the table was not walked, where it was not: a language-neutral
    /// code.
    pub problem: Option<&'static str>,
    /// Every entry of the table, in its order.
    pub regions: Vec<Region>,
}

/// A pair of regions that is read: a family's normal region at `normal`,
/// its fixed one at `fixed`, both offsets in BAR0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Found {
    /// The pair as the table has it.
    pub family: &'static Family,
    /// The normal region's offset in BAR0.
    pub normal: u32,
    /// The fixed region's offset in BAR0.
    pub fixed: u32,
}

impl Discovery {
    /// The pairs whose two regions are both read.
    #[must_use]
    pub fn found(&self) -> Vec<Found> {
        table::FAMILIES
            .iter()
            .filter_map(|family| {
                let read = |layout: &Layout| {
                    self.regions
                        .iter()
                        .find(|region| {
                            region.entry.guid == layout.guid && region.not_read.is_none()
                        })
                        .map(|region| region.entry.offset)
                };
                Some(Found {
                    family,
                    normal: read(family.normal)?,
                    fixed: read(family.fixed)?,
                })
            })
            .collect()
    }
}

/// Finds the telemetry's regions: the aggregator's DVSEC among
/// `capabilities` (read from configuration space with `config`), its table
/// in BAR0 (read with `bar`), and each entry judged against the table and
/// the `mapped` bytes. Only the aggregator's DVSEC is followed.
///
/// # Errors
///
/// Whatever `config` or `bar` reports for a word read. A DVSEC or a table that
/// cannot be used is no error: it is the [`Discovery`]'s `problem`.
pub fn discover(
    capabilities: &[Capability],
    mut config: impl FnMut(u16) -> Result<u32, HwError>,
    mut bar: impl FnMut(u32) -> Result<u32, HwError>,
    mapped: u32,
) -> Result<Discovery, HwError> {
    let mut dvsec = None;
    for capability in capabilities {
        if capability.id != DESIGNATED_VENDOR_SPECIFIC {
            continue;
        }
        let at = capability.at;
        if at.saturating_add(0xC) > LAST_CONFIG_OFFSET {
            continue;
        }
        let header = VendorHeader::decode(config(at + 4)?);
        if header.id != INTEL {
            continue;
        }
        let found = Dvsec::decode(at, config(at + 8)?, config(at + 0xC)?);
        if found.id == AGGREGATOR {
            dvsec = Some(found);
            break;
        }
    }
    let Some(dvsec) = dvsec else {
        return Ok(Discovery {
            dvsec: None,
            problem: Some("no_telemetry"),
            regions: Vec::new(),
        });
    };
    let refused = |problem: &'static str| Discovery {
        dvsec: Some(dvsec),
        problem: Some(problem),
        regions: Vec::new(),
    };
    if dvsec.bar != 0 {
        return Ok(refused("other_bar"));
    }
    if dvsec.entry_dwords < ENTRY_DWORDS {
        return Ok(refused("entry_size"));
    }
    let stride = u64::from(dvsec.entry_dwords) * 4;
    let end = u64::from(dvsec.offset) + stride * u64::from(dvsec.entries);
    if end > u64::from(mapped) {
        return Ok(refused("past_window"));
    }

    let mut regions: Vec<Region> = Vec::with_capacity(usize::from(dvsec.entries));
    for index in 0..u64::from(dvsec.entries) {
        let at = u32::try_from(u64::from(dvsec.offset) + stride * index).unwrap_or(u32::MAX);
        let entry = Entry::decode(at, [bar(at)?, bar(at + 4)?, bar(at + 8)?]);
        let layout = table::layout(entry.guid);
        let not_read = judge(&entry, layout, mapped, &regions);
        regions.push(Region {
            entry,
            layout,
            not_read,
        });
    }
    pair(&mut regions);
    Ok(Discovery {
        dvsec: Some(dvsec),
        problem: None,
        regions,
    })
}

/// Why `entry` is not read, by itself; `None` where it may be.
fn judge(
    entry: &Entry,
    layout: Option<&'static Layout>,
    mapped: u32,
    before: &[Region],
) -> Option<NotRead> {
    let Some(layout) = layout else {
        return Some(NotRead::UnknownGuid);
    };
    if entry.access != BAR_AND_OFFSET {
        return Some(NotRead::AccessType(entry.access));
    }
    if entry.bar != 0 {
        return Some(NotRead::Bar(entry.bar));
    }
    let end = u64::from(entry.offset) + u64::from(layout.bytes);
    if end > u64::from(mapped) {
        return Some(NotRead::PastWindow { end });
    }
    if before
        .iter()
        .any(|region| region.entry.guid == entry.guid && region.not_read.is_none())
    {
        return Some(NotRead::Duplicate);
    }
    None
}

/// Marks the regions of a pair whose other half is not read.
fn pair(regions: &mut [Region]) {
    let readable = |regions: &[Region], guid: u32| {
        regions
            .iter()
            .any(|region| region.entry.guid == guid && region.not_read.is_none())
    };
    let mut unpaired = Vec::new();
    for (index, region) in regions.iter().enumerate() {
        if region.not_read.is_some() {
            continue;
        }
        let partner = table::FAMILIES.iter().find_map(|family| {
            if family.normal.guid == region.entry.guid {
                Some(family.fixed.guid)
            } else if family.fixed.guid == region.entry.guid {
                Some(family.normal.guid)
            } else {
                None
            }
        });
        if partner.is_some_and(|guid| !readable(regions, guid)) {
            unpaired.push(index);
        }
    }
    for index in unpaired {
        if let Some(region) = regions.get_mut(index) {
            region.not_read = Some(NotRead::Unpaired);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cpu::telemetry::image::{discovered, header, notebook};

    /// The notebook's table: the two Punit regions read, the two DMU regions
    /// past the window, and Meteor Lake found as a pair.
    #[test]
    fn the_notebook_s_table_is_walked_as_its_dump_shows() {
        let found = discovered(&notebook());
        assert_eq!(
            found.dvsec,
            Some(Dvsec {
                at: 0x100,
                id: 2,
                entries: 4,
                entry_dwords: 4,
                bar: 0,
                offset: 0x9000
            })
        );
        let judged: Vec<(u32, u32, Option<NotRead>)> = found
            .regions
            .iter()
            .map(|region| (region.entry.guid, region.entry.offset, region.not_read))
            .collect();
        assert_eq!(
            judged,
            [
                (0x1306_70B2, 0x62E8, None),
                (0x1A06_7002, 0x1_60C8, Some(NotRead::UnknownGuid)),
                (0x1306_71B2, 0x6000, None),
                (0x1A06_7102, 0x1_6000, Some(NotRead::UnknownGuid)),
            ]
        );
        assert_eq!(found.regions[0].entry.records, 838);
        assert_eq!(found.regions[2].entry.kind, 2);
        let pairs = found.found();
        assert_eq!(pairs.len(), 1);
        assert_eq!(pairs[0].family.slug, "meteor_lake");
        assert_eq!((pairs[0].normal, pairs[0].fixed), (0x62E8, 0x6000));
    }

    /// A region whose end lies past the 64 KiB is not read, nor is its pair.
    #[test]
    fn a_region_past_the_window_is_not_read() {
        let mut image = notebook();
        // Meteor Lake's normal region 3336 bytes from 0xF800: its end at
        // 0x10508.
        image.put(0x9008, 0xF800);
        let found = discovered(&image);
        assert_eq!(
            found.regions[0].not_read,
            Some(NotRead::PastWindow { end: 0x1_0508 })
        );
        assert_eq!(found.regions[2].not_read, Some(NotRead::Unpaired));
        assert_eq!(found.found(), [] as [Found; 0]);
    }

    /// Another access type or another BAR is named and not read.
    #[test]
    fn another_access_type_or_bar_is_not_read() {
        let mut image = notebook();
        image.put(0x9000, header(3, 0, 838));
        let found = discovered(&image);
        assert_eq!(found.regions[0].not_read, Some(NotRead::AccessType(3)));
        let mut image = notebook();
        image.put(0x9008, 0x62E8 | 1);
        let found = discovered(&image);
        assert_eq!(found.regions[0].not_read, Some(NotRead::Bar(1)));
        assert_eq!(found.found(), [] as [Found; 0]);
    }

    /// A GUID the table does not have is named and not read; the known pair
    /// beside it is read.
    #[test]
    fn an_unknown_guid_is_not_read() {
        let mut image = notebook();
        image.put(0x9024, 0x1234_5678);
        let found = discovered(&image);
        assert_eq!(found.regions[2].entry.guid, 0x1234_5678);
        assert_eq!(found.regions[2].not_read, Some(NotRead::UnknownGuid));
        assert_eq!(found.regions[0].not_read, Some(NotRead::Unpaired));
    }

    /// Without the aggregator's DVSEC nothing is walked; a table outside the
    /// window or in another BAR is not walked either. The watcher's DVSEC is
    /// never taken for it.
    #[test]
    fn only_the_aggregator_s_dvsec_is_followed() {
        let mut image = notebook();
        image.config.retain(|(at, _)| *at >= 0x110);
        // The chain now starts at the watcher's: rebuild it from 100h.
        image
            .config
            .push((0x100, (0x110 << 20) | (1 << 16) | 0x000B));
        image.config.push((0x104, 0));
        let found = discovered(&image);
        assert_eq!(found.dvsec, None);
        assert_eq!(found.problem, Some("no_telemetry"));

        let mut image = notebook();
        image.set_config(0x10C, 0xFFF8);
        assert_eq!(discovered(&image).problem, Some("past_window"));

        let mut image = notebook();
        image.set_config(0x10C, 0x9001);
        assert_eq!(discovered(&image).problem, Some("other_bar"));
    }

    #[test]
    fn an_entry_is_cut_as_the_specification_has_it() {
        let entry = Entry::decode(0x9020, [0x0009_5022, 0x1306_71B2, 0x0000_6000]);
        assert_eq!(
            entry,
            Entry {
                at: 0x9020,
                access: 2,
                kind: 2,
                version: 0,
                records: 0x95,
                record_dwords: 0,
                guid: 0x1306_71B2,
                bar: 0,
                offset: 0x6000,
            }
        );
        let dvsec = Dvsec::decode(0x100, 0x0404_0002, 0x0000_9000);
        assert_eq!((dvsec.entry_dwords, dvsec.entries, dvsec.id), (4, 4, 2));
        assert_eq!(NotRead::PastWindow { end: 0 }.code(), "past_window");
    }
}
