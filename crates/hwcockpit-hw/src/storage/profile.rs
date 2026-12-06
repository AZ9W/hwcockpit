// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from DiskInfoToolkit and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003, ADR-0162).
// Copyright (c) 2026 Florian K.
//
// Source:  DiskInfoToolkit, commit 87ffc498301c92ef61d2b8c3066928bf4cf51409
//          DiskInfoToolkit/Smart/SmartAttributeProfileResolver.cs
//            - Resolve(), lines 43-108: the order the makers are tried in,
//              up to Samsung
//            - ResolveSanDisk, lines 567-646, and ResolveSeagate, 648-680:
//              whether a drive is one, not which of their tables it takes
//            - IsAdataIndustrial, lines 290-299; IsIndilinx, 332-335;
//              IsIntel, 337-356; IsIntelDc, 358-363; IsJMicron60x, 365-368;
//              IsJMicron61x, 370-373; IsJMicron66x, 375-379; IsMtron,
//              469-473; IsSamsung, 692-701; IsToshiba, 742-752; IsWdc,
//              754-770; LooksLikeSsdModel, 777-799; IsGeneralSsdModel,
//              317-330; MatchPrefix, 801-815
//          DiskInfoToolkit/Smart/SmartAttributeCatalog.cs
//            - the Samsung table, lines 209-243
//            - the generic table (`Smart`), lines 21-81, and the generic
//              SSD table (`SSD`), lines 115-138 (ADR-0166)
//            - GetDefinition(), lines 1525-1547: the maker's table first,
//              then the SSD table for a drive of no maker, then the generic
//          DiskInfoToolkit/Smart/SmartAttributeSummaryReader.cs
//            - GetLifeFromSpecialAttribute, line 646 on: life from 177's
//              current value, else 233's
//            - GetHostWrites, line 220 on, and GetHostReads, line 141 on:
//              241 and 242
//          DiskInfoToolkit/Smart/SmartAttributeSummarySettingsResolver.cs
//            - lines 33-36: Samsung counts them in units of 512 bytes
//
//! What a SATA drive's attributes mean, by its maker (ADR-0162).
//!
//! An attribute's number is standard and its meaning is the maker's
//! (`ata.rs`, header). A **profile** says which maker a drive is, from its
//! model and the numbers it keeps, and with it what the numbers mean.
//!
//! **Samsung only, for now** (ADR-0162): its names, its life (the current value
//! of 177, or of 233) and its amounts (241 and 242, in units of 512 bytes). The
//! thirteen makers the template tries before Samsung are ported for **detection
//! only**: without them a drive of one of those makers whose list begins like
//! one of Samsung's would be read as a Samsung. A drive resolved to one of them
//! keeps its numbers, as every drive did before.
//!
//! Until 2026-10-17 the port had eleven: SanDisk and Seagate, which the
//! template tries second and fourth, were missing, and ADR-0162 counts
//! eleven as well. Neither could have been taken for a Samsung as far as
//! read - SanDisk is found by its name, Seagate's lists begin with 01h where
//! Samsung's begin with 05h or 09h - so no drive was named wrongly by it.
//! Each stands here as one profile, where the template tells eight SanDisk
//! and three Seagate tables apart: which table is a question for the day
//! their meanings are ported.
//!
//! Everything a profile gives carries its name (`Derived::profile`), so that
//! the window can say where a figure comes from.

use super::{Derived, Quantity};

/// The makers the template tries, in its order, as far as they are ported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    /// ADATA's industrial range.
    AdataIndustrial,
    /// SanDisk, every one of the template's eight tables for it.
    SanDisk,
    /// Western Digital.
    Wdc,
    /// Seagate, every one of the template's three tables for it.
    Seagate,
    /// Mtron.
    Mtron,
    /// Toshiba.
    Toshiba,
    /// JMicron 66x controllers.
    JMicron66x,
    /// JMicron 61x controllers.
    JMicron61x,
    /// JMicron 60x controllers.
    JMicron60x,
    /// Indilinx controllers.
    Indilinx,
    /// Intel's data centre range.
    IntelDc,
    /// Intel.
    Intel,
    /// Samsung - the one whose meanings are ported.
    Samsung,
}

impl Profile {
    /// A language-neutral code for the profile, as the protocol carries it.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::AdataIndustrial => "adata-industrial",
            Self::SanDisk => "sandisk",
            Self::Wdc => "wdc",
            Self::Seagate => "seagate",
            Self::Mtron => "mtron",
            Self::Toshiba => "toshiba",
            Self::JMicron66x => "jmicron-66x",
            Self::JMicron61x => "jmicron-61x",
            Self::JMicron60x => "jmicron-60x",
            Self::Indilinx => "indilinx",
            Self::IntelDc => "intel-dc",
            Self::Intel => "intel",
            Self::Samsung => "samsung",
        }
    }
}

/// The profile of a drive: by its model (the template's model and its
/// "combined" text alike - this crate has the model and the firmware) and
/// the attribute numbers it keeps, in the order it keeps them. Nothing
/// where none of the ported profiles matches.
#[must_use]
pub fn resolve(model: &str, firmware: &str, ids: &[u8]) -> Option<Profile> {
    let combined = format!("{model} {firmware}");
    let tests: [(Profile, bool); 13] = [
        (Profile::AdataIndustrial, adata_industrial(model, &combined)),
        (Profile::SanDisk, sandisk(model, &combined)),
        (Profile::Wdc, wdc(model, &combined)),
        (Profile::Seagate, seagate(model, &combined, ids)),
        (Profile::Mtron, mtron(model, ids)),
        (Profile::Toshiba, toshiba(model, &combined)),
        (Profile::JMicron66x, jmicron_66x(model, ids)),
        (Profile::JMicron61x, jmicron_61x(ids)),
        (Profile::JMicron60x, jmicron_60x(ids)),
        (Profile::Indilinx, indilinx(ids)),
        (Profile::IntelDc, intel_dc(model, &combined)),
        (Profile::Intel, intel(model, &combined, ids)),
        (Profile::Samsung, samsung(model, &combined, ids)),
    ];
    tests
        .into_iter()
        .find(|(_, matched)| *matched)
        .map(|(profile, _)| profile)
}

/// Whether the drive's list begins with these numbers.
fn starts(ids: &[u8], prefix: &[u8]) -> bool {
    ids.starts_with(prefix)
}

/// Case-blind containment, as the template's `ContainsOrdinalIgnoreCase`.
fn contains(text: &str, value: &str) -> bool {
    text.to_ascii_uppercase()
        .contains(&value.to_ascii_uppercase())
}

/// Case-blind beginning, as the template's `ModelStartsWith`.
fn begins(text: &str, value: &str) -> bool {
    text.to_ascii_uppercase()
        .starts_with(&value.to_ascii_uppercase())
}

fn adata_industrial(model: &str, combined: &str) -> bool {
    [
        "ADATA_IM2S",
        "ADATA_IMSS",
        "ADATA_ISSS",
        "IM2S",
        "IMSS",
        "ISSS",
    ]
    .iter()
    .any(|start| begins(model, start))
        || contains(combined, "ADATA INDUSTRIAL")
}

/// `ResolveSanDisk`: every model it goes on to tell apart passes this first
/// test, and the eight tables it chooses between are all SanDisk's.
fn sandisk(model: &str, combined: &str) -> bool {
    ["SanDisk", "SD Ultra", "SDLF1"]
        .iter()
        .any(|part| contains(model, part))
        || contains(combined, "SANDISK")
        || contains(combined, "SDLF1")
}

/// `ResolveSeagate`: two lists of numbers, two names, and a model that looks
/// like an SSD's and is Seagate's - "ST" but not "STT" at its start.
fn seagate(model: &str, combined: &str, ids: &[u8]) -> bool {
    starts(
        ids,
        &[
            0x01, 0x05, 0x09, 0x0C, 0x64, 0x66, 0x67, 0xAA, 0xAB, 0xAC, 0xAD, 0xAE, 0xB1, 0xB7,
            0xBB,
        ],
    ) || starts(
        ids,
        &[
            0x01, 0x09, 0x0C, 0x10, 0x11, 0xA8, 0xAA, 0xAD, 0xAE, 0xB1, 0xC0, 0xC2, 0xDA, 0xE7,
            0xE8, 0xE9, 0xEB, 0xF1, 0xF2,
        ],
    ) || contains(model, "BarraCuda")
        || contains(combined, "BARRACUDA")
        || contains(model, "IronWolf")
        || contains(combined, "IRONWOLF")
        || (looks_like_ssd(model, combined)
            && (begins(model, "Seagate")
                || (begins(model, "ST") && !begins(model, "STT"))
                || contains(model, "ZA")
                || contains(combined, "SEAGATE")))
}

fn wdc(model: &str, combined: &str) -> bool {
    ["WDS", "WDC ", "WD "]
        .iter()
        .any(|start| begins(model, start))
        || ["SA530", "WD BLUE", "WD GREEN", "WD RED"]
            .iter()
            .any(|part| contains(model, part))
        || contains(combined, "WD SSD")
        || (looks_like_ssd(model, combined) && contains(combined, "WESTERN DIGITAL"))
}

fn mtron(model: &str, ids: &[u8]) -> bool {
    ids == [0xBB] || begins(model, "MTRON")
}

fn toshiba(model: &str, combined: &str) -> bool {
    [
        "THNSNC", "THNSNJ", "THNSNK", "KSG60", "TL100", "TR150", "TR200",
    ]
    .iter()
    .any(|part| contains(model, part))
        || (looks_like_ssd(model, combined) && contains(combined, "TOSHIBA"))
}

fn jmicron_66x(model: &str, ids: &[u8]) -> bool {
    starts(
        ids,
        &[
            0x01, 0x02, 0x03, 0x05, 0x07, 0x08, 0x09, 0x0A, 0x0C, 0xA7, 0xA8, 0xA9, 0xAA, 0xAD,
            0xAF,
        ],
    ) || begins(model, "ADATA SU700")
}

fn jmicron_61x(ids: &[u8]) -> bool {
    starts(
        ids,
        &[
            0x01, 0x02, 0x03, 0x05, 0x07, 0x08, 0x09, 0x0A, 0x0C, 0xA8, 0xAF, 0xC0, 0xC2,
        ],
    )
}

fn jmicron_60x(ids: &[u8]) -> bool {
    starts(ids, &[0x0C, 0x09, 0xC2, 0xE5, 0xE8, 0xE9])
}

fn indilinx(ids: &[u8]) -> bool {
    starts(ids, &[0x01, 0x09, 0x0C, 0xB8, 0xC3, 0xC4])
}

fn intel_dc(model: &str, combined: &str) -> bool {
    contains(model, "INTEL SSDSCKHB")
        || contains(combined, "INTEL SSD DC")
        || contains(combined, "INTEL DC")
}

fn intel(model: &str, combined: &str, ids: &[u8]) -> bool {
    if starts(ids, &[0x03, 0x04, 0x05, 0x09, 0x0C]) {
        let at = |index: usize| ids.get(index).copied();
        if (at(5), at(6), at(7)) == (Some(0xC0), Some(0xE8), Some(0xE9))
            || (at(5), at(6)) == (Some(0xC0), Some(0xE1))
            || (at(5), at(6), at(7)) == (Some(0xAA), Some(0xAB), Some(0xAC))
        {
            return true;
        }
    }
    contains(combined, "INTEL") || contains(combined, "SOLIDIGM") || begins(model, "INTEL")
}

fn samsung(model: &str, combined: &str, ids: &[u8]) -> bool {
    starts(
        ids,
        &[0x05, 0x09, 0x0C, 0xAA, 0xAB, 0xAC, 0xAD, 0xAE, 0xB2, 0xB4],
    ) || starts(ids, &[0x09, 0x0C, 0xB2, 0xB3, 0xB4])
        || starts(ids, &[0x09, 0x0C, 0xB1, 0xB2, 0xB3, 0xB4, 0xB7])
        || starts(ids, &[0x09, 0x0C, 0xAF, 0xB0, 0xB1, 0xB2, 0xB3, 0xB4])
        || starts(ids, &[0x05, 0x09, 0x0C, 0xB1, 0xB3, 0xB5, 0xB6])
        || contains(model, "MZ-")
        || (looks_like_ssd(model, combined) && contains(combined, "SAMSUNG"))
}

fn general_ssd_model(model: &str, combined: &str) -> bool {
    [
        "ADATA SP580",
        "OCZ",
        "SPCC",
        "PATRIOT",
        "PHOTOFAST",
        "STT_FTM",
        "Super Talent",
    ]
    .iter()
    .any(|start| begins(model, start))
        || [" SSD ", "SSD", "SOLID", "SILICONHARDDISK"]
            .iter()
            .any(|part| contains(combined, part))
}

fn looks_like_ssd(model: &str, combined: &str) -> bool {
    general_ssd_model(model, combined)
        || [
            "MZ-",
            "NVME",
            "SATA SSD",
            "SOLID STATE",
            "TRION",
            "VECTOR",
            "KC600",
            "DC500",
            "SA400",
            "SUV400",
            "SUV500",
            "BX500",
            "MX500",
            "TL100",
            "TR150",
            "TR200",
            "SC311",
            "SC401",
        ]
        .iter()
        .any(|part| contains(model, part))
        || contains(combined, "SSD")
}

/// What one attribute means under a profile: a language-neutral key the
/// window translates, and the quantity its raw value is in. Nothing where
/// the profile does not name the number - and every profile but Samsung
/// names none yet.
#[must_use]
pub fn meaning(profile: Profile, number: u8) -> Option<(&'static str, Quantity)> {
    if profile != Profile::Samsung {
        return None;
    }
    // `SmartAttributeCatalog.cs`, the Samsung table, lines 209-243.
    let key = match number {
        0x05 => "reallocated-sectors",
        0xAA | 0xB4 => "unused-reserved-blocks",
        0xAB | 0xAF | 0xB5 => "program-fails",
        0xAC | 0xB0 | 0xB6 => "erase-fails",
        0xAD | 0xB1 => "wear-leveling",
        0xAE => "unexpected-power-loss",
        0xB2 | 0xB3 => "used-reserved-blocks",
        0xB7 => "runtime-bad-blocks",
        0xB8 => "error-detection",
        0xBB => "uncorrectable-errors",
        0xBE => "airflow-temperature",
        0xC2 => "temperature",
        0xC3 => "ecc-error-rate",
        0xC6 => "offline-uncorrectable",
        0xC7 => "crc-errors",
        0xC9 => "supercap-status",
        0xCA => "ssd-mode-status",
        0xE9 => "media-wearout",
        0xEB => "por-recoveries",
        0xF1 => "host-written",
        0xF2 => "host-read",
        _ => return None,
    };
    Some((key, Quantity::Count))
}

/// Which table a drive's rows are named from (ADR-0166, decision C1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Naming {
    /// A hard disk: the generic table, whatever maker it is taken for. The
    /// template takes Western Digital's hard disks for its WDC profile, an
    /// SSD's table (`IsWdc`, line 754), and a wrong name is read before the
    /// number beside it.
    HardDisk,
    /// An SSD of a maker whose table is ported: that table, then the
    /// generic one, as `GetDefinition` falls back.
    Maker(Profile),
    /// An SSD of no maker the template knows: the generic SSD table, then
    /// the generic one - the template's `SSD` and `Unknown` path.
    NoMaker,
    /// An SSD of a maker whose table is not ported: its numbers. The
    /// generic table would name its own rows wrongly - E1h is load and
    /// unload cycles there and the amount written on an Intel SSD.
    Numbers,
}

/// The table a drive's rows are named from: by whether it is a hard disk
/// ([`super::Drive::hard_disk`]) and the profile it resolved to.
#[must_use]
pub fn naming(profile: Option<Profile>, hard_disk: bool) -> Naming {
    match (hard_disk, profile) {
        (true, _) => Naming::HardDisk,
        (false, None) => Naming::NoMaker,
        (false, Some(Profile::Samsung)) => Naming::Maker(Profile::Samsung),
        (false, Some(_)) => Naming::Numbers,
    }
}

/// What one row is called under a naming, or nothing where it keeps its
/// number. The temperature, the hours and the power cycles are named by
/// `ata.rs` before this is asked.
#[must_use]
pub fn name(naming: Naming, number: u8) -> Option<(&'static str, Quantity)> {
    match naming {
        Naming::HardDisk => generic(number),
        Naming::Maker(profile) => meaning(profile, number).or_else(|| generic(number)),
        Naming::NoMaker => generic_ssd(number).or_else(|| generic(number)),
        Naming::Numbers => None,
    }
}

/// The template's generic SSD table where it differs from the generic one
/// (`SmartAttributeCatalog.cs`, lines 115-138): C0h is unsafe shutdowns on
/// an SSD and FFh its remaining life. Every other number of that table
/// means there what it means in the generic one.
fn generic_ssd(number: u8) -> Option<(&'static str, Quantity)> {
    match number {
        0xC0 => Some(("unsafe-shutdowns", Quantity::Count)),
        0xFF => Some(("remaining-life", Quantity::Count)),
        _ => None,
    }
}

/// The template's generic table, a hard disk's standard attributes
/// (`SmartAttributeCatalog.cs`, lines 21-81). The keys are HardwareCockpit's; a key
/// another table already has keeps its spelling where the meaning is the
/// same. The window says each with its number beside it.
fn generic(number: u8) -> Option<(&'static str, Quantity)> {
    let key = match number {
        0x01 => "read-error-rate",
        0x02 => "throughput-performance",
        0x03 => "spin-up-time",
        0x04 => "start-stop-count",
        0x05 => "reallocated-sectors",
        0x06 => "read-channel-margin",
        0x07 => "seek-error-rate",
        0x08 => "seek-time-performance",
        0x0A => "spin-retry-count",
        0x0B => "recalibration-retries",
        0x0D | 0xC9 => "soft-read-error-rate",
        0x16 => "helium-level",
        0x17 => "helium-condition-lower",
        0x18 => "helium-condition-upper",
        0x1B => "mamr-health",
        0xB8 => "end-to-end-errors",
        0xBB => "uncorrectable-errors",
        0xBC => "command-timeouts",
        0xBD => "high-fly-writes",
        0xBF | 0xDD => "g-sense-error-rate",
        0xC0 | 0xE4 => "power-off-retracts",
        0xC1 | 0xDF | 0xE1 => "load-unload-cycles",
        0xC3 => "hardware-ecc-recovered",
        0xC4 => "reallocation-events",
        0xC5 => "pending-sectors",
        0xC6 => "uncorrectable-sectors",
        0xC7 => "crc-errors",
        0xC8 => "write-error-rate",
        0xCA => "data-address-mark-errors",
        0xCB => "run-out-cancel",
        0xCC => "soft-ecc-corrections",
        0xCD => "thermal-asperity-rate",
        0xCE => "flying-height",
        0xCF => "spin-high-current",
        0xD0 => "spin-buzz",
        0xD1 => "offline-seek-performance",
        0xD3 => "vibration-during-write",
        0xD4 => "shock-during-write",
        0xDC => "disk-shift",
        0xDE => "loaded-hours",
        0xE0 => "load-friction",
        0xE2 => "load-in-time",
        0xE3 => "torque-amplification-count",
        0xE6 => "gmr-head-amplitude",
        0xE7 => "temperature",
        0xF0 => "head-flying-hours",
        0xF1 => "host-written",
        0xF2 => "host-read",
        0xFA => "read-error-retry-rate",
        0xFE => "free-fall-protection",
        _ => return None,
    };
    Some((key, Quantity::Count))
}

/// The bytes one unit of Samsung's 241 and 242 stands for.
pub const SAMSUNG_UNIT_BYTES: u64 = 512;

/// One attribute row, as far as a profile reads it: its number, its
/// normalised value and its raw value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kept {
    /// The attribute number.
    pub number: u8,
    /// The normalised value, counting down.
    pub value: u8,
    /// The raw value.
    pub raw: u64,
}

/// What a maker's profile reads out of a drive's rows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Readings {
    /// Life left, in percent.
    pub life: Option<f64>,
    /// Bytes written by the host.
    pub written: Option<u64>,
    /// Bytes read by the host.
    pub read: Option<u64>,
    /// The profile and the attribute each reading came from; nothing where
    /// the profile has no meanings ported.
    pub derived: Option<Derived>,
}

/// The readings a profile with meanings gives - Samsung's, for now: life as
/// the current value of 177, or of 233 where there is no 177, held to
/// nought to a hundred; written and read as 241 and 242 in units of 512
/// bytes (`SmartAttributeSummaryReader.cs`, `GetLifeFromSpecialAttribute`,
/// `GetHostWrites` and `GetHostReads`; the unit in
/// `SmartAttributeSummarySettingsResolver.cs`, lines 33-36).
#[must_use]
pub fn readings(profile: Option<Profile>, rows: &[Kept]) -> Readings {
    if profile != Some(Profile::Samsung) {
        return Readings::default();
    }
    let row = |number: u8| rows.iter().find(|row| row.number == number);
    let life_row = row(0xB1).or_else(|| row(0xE9));
    let amount = |number: u8| row(number).and_then(|row| row.raw.checked_mul(SAMSUNG_UNIT_BYTES));
    let written = amount(0xF1);
    let read = amount(0xF2);
    Readings {
        life: life_row.map(|row| f64::from(row.value.min(100))),
        written,
        read,
        derived: Some(Derived {
            profile: Profile::Samsung.code(),
            life: life_row.map(|row| row.number),
            written: written.map(|_| 0xF1),
            read: read.map(|_| 0xF2),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The test machine's Samsung SSD 830, by the numbers it keeps, in its
    /// order (its drive page, 2026-10-17).
    const SSD_830: [u8; 14] = [
        0x05, 0x09, 0x0C, 0xB1, 0xB3, 0xB5, 0xB6, 0xB7, 0xBB, 0xBE, 0xC3, 0xC7, 0xEB, 0xF1,
    ];

    #[test]
    fn the_test_machine_s_drive_is_a_samsung() {
        assert_eq!(
            resolve("SAMSUNG SSD 830 Series", "", &SSD_830),
            Some(Profile::Samsung)
        );
    }

    /// By its numbers alone, and by a Samsung model alone.
    #[test]
    fn a_samsung_is_known_by_either_its_numbers_or_its_model() {
        assert_eq!(resolve("", "", &SSD_830), Some(Profile::Samsung));
        assert_eq!(
            resolve("Samsung SSD 870 EVO 500GB", "", &[0x01, 0x09]),
            Some(Profile::Samsung)
        );
        assert_eq!(resolve("MZ-7KE256", "", &[]), Some(Profile::Samsung));
    }

    /// The order counts: an Intel drive is Intel, whatever it shares with a
    /// Samsung, and a drive no profile knows has none.
    #[test]
    fn the_makers_before_samsung_are_tried_first() {
        assert_eq!(
            resolve("INTEL SSDSC2BW240A4", "", &SSD_830),
            Some(Profile::Intel)
        );
        assert_eq!(resolve("WDS500G2B0A", "", &SSD_830), Some(Profile::Wdc));
        assert_eq!(resolve("ST2000DM008-2FR102", "0001", &[0x01, 0x03]), None);
    }

    /// The two the port lacked until 2026-10-17, in the template's places:
    /// SanDisk second, by its name, before Western Digital; Seagate after
    /// it, by its numbers, its names or an SSD's model. A Seagate hard disk
    /// by its model number alone is none of them, as in the template.
    #[test]
    fn sandisk_and_seagate_are_tried_in_the_template_s_places() {
        assert_eq!(
            resolve("SanDisk SDSSDH3 500G", "", &SSD_830),
            Some(Profile::SanDisk)
        );
        assert_eq!(
            resolve("WDC WDS500G2B0A-00SM50", "SANDISK", &[]),
            Some(Profile::SanDisk),
            "SanDisk comes before Western Digital"
        );
        let iron_wolf = [
            0x01, 0x05, 0x09, 0x0C, 0x64, 0x66, 0x67, 0xAA, 0xAB, 0xAC, 0xAD, 0xAE, 0xB1, 0xB7,
            0xBB,
        ];
        assert_eq!(resolve("", "", &iron_wolf), Some(Profile::Seagate));
        assert_eq!(
            resolve("ST4000VN008-2DR166 IronWolf", "", &[0x01]),
            Some(Profile::Seagate)
        );
        assert_eq!(
            resolve("ST500LM034 SSD", "", &[0x01]),
            Some(Profile::Seagate),
            "an SSD's model beginning ST"
        );
        assert_eq!(
            resolve("STT_FTM28GX25H SSD", "", &[0x01]),
            None,
            "STT is not Seagate's"
        );
    }

    /// ADR-0166: a hard disk takes the generic table whatever maker it is taken
    /// for - a WD hard disk is "WDC ..." and resolves to the WDC profile -, an
    /// SSD of a ported maker its maker's table first, an SSD of no maker the
    /// SSD table first, and an SSD of a maker not ported keeps its numbers.
    #[test]
    fn rows_are_named_by_whether_the_drive_spins() {
        let wd_red = naming(resolve("WDC WD30EFRX-68EUZN0", "", &[0x01, 0x03]), true);
        assert_eq!(wd_red, Naming::HardDisk);
        assert_eq!(
            name(wd_red, 0x05).map(|(key, _)| key),
            Some("reallocated-sectors")
        );
        assert_eq!(
            name(wd_red, 0xC5).map(|(key, _)| key),
            Some("pending-sectors")
        );
        assert_eq!(
            name(wd_red, 0xC0).map(|(key, _)| key),
            Some("power-off-retracts")
        );

        let samsung = naming(Some(Profile::Samsung), false);
        assert_eq!(
            name(samsung, 0xB1).map(|(key, _)| key),
            Some("wear-leveling")
        );
        assert_eq!(
            name(samsung, 0x01).map(|(key, _)| key),
            Some("read-error-rate"),
            "the generic table behind the maker's"
        );

        let nobody = naming(None, false);
        assert_eq!(
            name(nobody, 0xC0).map(|(key, _)| key),
            Some("unsafe-shutdowns")
        );
        assert_eq!(
            name(nobody, 0xC5).map(|(key, _)| key),
            Some("pending-sectors")
        );

        let intel = naming(Some(Profile::Intel), false);
        assert_eq!(
            name(intel, 0xE1),
            None,
            "E1h is the amount written on an Intel"
        );
    }

    #[test]
    fn only_samsung_s_numbers_have_meanings_yet() {
        assert_eq!(
            meaning(Profile::Samsung, 177).map(|(key, _)| key),
            Some("wear-leveling")
        );
        assert_eq!(
            meaning(Profile::Samsung, 241).map(|(key, _)| key),
            Some("host-written")
        );
        assert_eq!(meaning(Profile::Samsung, 9), None, "the standard ones stay");
        assert_eq!(meaning(Profile::Intel, 177), None);
    }
}
