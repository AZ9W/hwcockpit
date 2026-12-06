// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A memory module's maker, where the firmware names it by its JEDEC code
//! (ADR-0168).
//!
//! SMBIOS keeps a module's maker as a string (DMTF DSP0134, Memory Device,
//! type 17, offset 17h), and many firmwares write the JEDEC code of the
//! module's memory there instead of a name: "04CD" on the test machine. The
//! template reads the string and keeps it as it is
//! (`LibreHardwareMonitorLib/Hardware/SMBios.cs`, `MemoryDevice`, line
//! 1085). The code is JEDEC's manufacturer identification (JEP106) in two
//! bytes:
//!
//! - **The bank:** how many continuation codes (7Fh) come before the
//!   maker's code, in the low seven bits, with an odd parity bit on top.
//!   "04" is four of them, so bank five.
//! - **The code** within that bank, again with its odd parity bit: CDh.
//!
//! Both bytes have odd parity, and a code of nought or 7Fh is none. A string
//! whose bytes are not so is no code and stays what the firmware
//! wrote.
//!
//! **Every maker of JEP106, and a brand before it.** The list is generated
//! (`jep106.rs`, by `scripts/generate-jep106.mjs` from the list of the crate
//! `jep106`, checking each place's bank and code). For the makers of memory
//! modules the brand the modules
//! are sold under stands before JEP106's name of the company (`BRANDS`:
//! "A-DATA Technology" is ADATA, "G Skill Intl" G.Skill), because the brand
//! is what is printed on the module beside the part number. A code that is
//! in neither stays as the firmware wrote it - a name guessed would be
//! worse.

use super::jep106::MAKERS;

/// The brands of the makers of memory modules, by bank (one for the first)
/// and code with its parity bit, named as sold - each a code of [`MAKERS`],
/// but for the one the list lacks (`BRANDS_THE_LIST_LACKS` in the tests).
const BRANDS: &[(u8, u8, &str)] = &[
    (1, 0xCE, "Samsung"),
    (1, 0xAD, "SK hynix"),
    (1, 0x2C, "Micron"),
    (1, 0xC1, "Infineon"),
    (2, 0x98, "Kingston"),
    (2, 0x32, "Mushkin"),
    (2, 0xBA, "PNY"),
    (2, 0x4F, "Transcend"),
    (2, 0x7A, "Apacer"),
    (2, 0x94, "Smart Modular"),
    (3, 0x9E, "Corsair"),
    (3, 0xFE, "Elpida"),
    (4, 0x0B, "Nanya"),
    (4, 0x94, "Mushkin"),
    (4, 0x25, "Kingmax"),
    (5, 0xCD, "G.Skill"),
    (5, 0xCB, "ADATA"),
    (5, 0xEF, "Team Group"),
    (5, 0xB0, "OCZ"),
    (5, 0x43, "Ramaxel"),
    (6, 0x9B, "Crucial"),
    (6, 0x02, "Patriot"),
    (6, 0x51, "Qimonda"),
    (7, 0xD3, "Silicon Power"),
    (7, 0x5E, "Lexar"),
    (7, 0x6D, "V-Color"),
    (7, 0x34, "Super Talent"),
    (7, 0x16, "Avexir"),
    (8, 0x5D, "Wilk Elektronik"),
    (8, 0x46, "Gloway"),
    (8, 0xEA, "Transcend"),
    (9, 0x98, "Essencore"),
    (9, 0x13, "Gloway"),
    (9, 0xF1, "Asgard"),
    (10, 0xF7, "Netac"),
    (11, 0xC2, "Thermaltake"),
    (11, 0x02, "KingSpec"),
    (11, 0x31, "Biwin"),
    (11, 0x91, "CXMT"),
    (11, 0x76, "Lexar"),
    (12, 0x92, "Kingbank"),
    (13, 0x26, "Timetec"),
    (13, 0xAB, "Biwin"),
];

/// Whether a byte has the odd parity every JEP106 byte has.
fn odd_parity(byte: u8) -> bool {
    byte.count_ones() % 2 == 1
}

/// The bank and code a maker string stands for, where it is a JEDEC code.
///
/// The code is the string's first four hex digits. Some firmwares write it
/// twice or pad it with noughts ("802C0000802C"), so a longer string of hex
/// digits, in pairs, counts by its first two bytes.
fn code_of(raw: &str) -> Option<(u8, u8)> {
    let text = raw.trim();
    if text.len() < 4
        || !text.len().is_multiple_of(2)
        || !text.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return None;
    }
    let bank_byte = u8::from_str_radix(text.get(0..2)?, 16).ok()?;
    let code = u8::from_str_radix(text.get(2..4)?, 16).ok()?;
    let valid = odd_parity(bank_byte) && odd_parity(code) && !matches!(code & 0x7F, 0x00 | 0x7F);
    // The bank is one more than the count of continuation codes before it.
    valid.then_some(((bank_byte & 0x7F) + 1, code))
}

/// The maker a string names, where the firmware wrote a JEDEC code that is
/// known; nothing where it wrote a name, or a code nobody knows.
#[must_use]
pub fn maker_of(raw: &str) -> Option<&'static str> {
    let (bank, code) = code_of(raw)?;
    let find = |list: &[(u8, u8, &'static str)]| {
        list.iter()
            .find(|(in_bank, with_code, _)| *in_bank == bank && *with_code == code)
            .map(|(_, _, name)| *name)
    };
    find(BRANDS).or_else(|| {
        MAKERS
            .binary_search_by_key(&(bank, code), |(in_bank, with_code, _)| {
                (*in_bank, *with_code)
            })
            .ok()
            .and_then(|at| MAKERS.get(at))
            .map(|(_, _, name)| *name)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_test_machine_s_modules_are_named() {
        // "04CD" is what its firmware writes: bank five, code CDh.
        assert_eq!(maker_of("04CD"), Some("G.Skill"));
    }

    #[test]
    fn the_bank_is_read_from_the_continuation_count_and_its_parity_bit() {
        assert_eq!(maker_of("80CE"), Some("Samsung"));
        assert_eq!(maker_of("80AD"), Some("SK hynix"));
        assert_eq!(maker_of("0198"), Some("Kingston"));
        assert_eq!(maker_of("029E"), Some("Corsair"));
        // Five continuation codes take the parity bit: 85h.
        assert_eq!(maker_of("859B"), Some("Crucial"));
        assert_eq!(maker_of("802C0000802C"), Some("Micron"), "written twice");
    }

    #[test]
    fn every_other_maker_is_named_as_jep106_names_it() {
        assert_eq!(maker_of("8001"), Some("AMD"));
    }

    #[test]
    fn a_name_or_a_code_that_is_none_names_nothing() {
        assert_eq!(maker_of("G.Skill"), None);
        assert_eq!(maker_of("Samsung"), None);
        assert_eq!(maker_of("CD"), None, "two digits are no code");
        assert_eq!(maker_of("002C"), None, "even parity");
        assert_eq!(maker_of("807F"), None, "7Fh is the continuation code");
        assert_eq!(maker_of("04C"), None, "an odd number of digits");
    }

    /// The brands whose code the generated list does not have: Silicon
    /// Power's, bank seven, code D3h. The brand names it all the same.
    const BRANDS_THE_LIST_LACKS: &[(u8, u8)] = &[(7, 0xD3)];

    /// Each brand stands for a code the list has, so a brand is never
    /// given to a code JEP106 does not know - but for those named above,
    /// and each of those is held to be lacking, so that a newer list that
    /// has it says so here.
    #[test]
    fn every_brand_is_a_code_of_the_list() {
        for (bank, code, brand) in BRANDS {
            let listed = MAKERS
                .iter()
                .any(|(in_bank, with_code, _)| in_bank == bank && with_code == code);
            let lacking = BRANDS_THE_LIST_LACKS.contains(&(*bank, *code));
            assert_ne!(listed, lacking, "{brand}: bank {bank}, code {code:02X}");
        }
    }

    #[test]
    fn a_brand_the_list_lacks_is_named_all_the_same() {
        // Bank seven: six continuation codes, which take the parity bit, 86h.
        assert_eq!(maker_of("86D3"), Some("Silicon Power"));
    }

    #[test]
    fn the_list_is_sorted_for_the_search() {
        assert!(
            MAKERS
                .windows(2)
                .all(|pair| (pair[0].0, pair[0].1) < (pair[1].0, pair[1].1))
        );
    }
}
