// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The firmware's SMBIOS table - the board and the memory - as a capture that
//! can stand in `docs/03-hardware/register-dumps/` as a fixture (ADR-0154,
//! ADR-0159): the section of `examples/capture-smbios.rs`.
//!
//! # What it keeps, and what it leaves out
//!
//! The Baseboard (type 2), the Physical Memory Array (type 16), every Memory
//! Device (type 17) and an end-of-table structure (type 127), in the format
//! of the notebook's capture
//! (`docs/03-hardware/register-dumps/smbios-memory-asus-vivobook-s16-s5606ma-2026-10-15.txt`):
//! comment lines, then hex bytes sixteen to a line from the 8-byte header
//! on, the header's length fitted to what is kept. Everything else in the
//! table - the system's serial number and UUID among it - is left out. The
//! board's serial number and asset tag (type 2, offsets 07h and 08h) and
//! each module's (type 17, offsets 18h and 19h) are replaced by "00000000"
//! and "AssetTag", as `README.md` in that directory asks.
//!
//! The offsets are the SMBIOS specification's (DMTF DSP0134), and the
//! template reads the same: `SMBios.cs`, the Baseboard's and the Memory
//! Device's constructors.
//!
//! # What it does to the machine
//!
//! Nothing but asking Windows for the table (`GetSystemFirmwareTable`): no
//! driver, no elevation. It reads once; there is nothing to tick.

use std::fmt::Write;

use super::Section;

/// The structures kept, by type.
const KEPT: [u8; 3] = [2, 16, 17];

/// Where a structure's serial number and asset tag stand, by type: the
/// offsets of the bytes that name their strings.
fn private_strings(kind: u8) -> &'static [(usize, &'static str)] {
    match kind {
        2 => &[(0x07, "00000000"), (0x08, "AssetTag")],
        17 => &[(0x18, "00000000"), (0x19, "AssetTag")],
        _ => &[],
    }
}

/// One structure: its formatted part and its strings.
struct Structure {
    formatted: Vec<u8>,
    strings: Vec<Vec<u8>>,
}

impl Structure {
    /// Its type.
    fn kind(&self) -> u8 {
        self.formatted.first().copied().unwrap_or(0)
    }

    /// The structure as bytes again: the formatted part, each string with
    /// its nought, and the nought that ends the set - two where there is
    /// none.
    fn bytes(&self) -> Vec<u8> {
        let mut out = self.formatted.clone();
        if self.strings.is_empty() {
            out.extend_from_slice(&[0, 0]);
        } else {
            for string in &self.strings {
                out.extend_from_slice(string);
                out.push(0);
            }
            out.push(0);
        }
        out
    }
}

/// The structures of a table after its 8-byte header.
fn structures(table: &[u8]) -> Vec<Structure> {
    let mut found = Vec::new();
    let mut at = 8usize;
    while at.saturating_add(4) <= table.len() {
        let Some((&kind, &length)) = table.get(at).zip(table.get(at.saturating_add(1))) else {
            break;
        };
        let length = usize::from(length);
        let end = at.saturating_add(length);
        if length < 4 || end > table.len() {
            break;
        }
        let Some(formatted) = table.get(at..end) else {
            break;
        };
        let formatted = formatted.to_vec();
        let mut cursor = end;
        let mut strings = Vec::new();
        // The string set: noughts end each string, two end the set.
        loop {
            let Some(rest) = table.get(cursor..) else {
                return found;
            };
            let Some(nought) = rest.iter().position(|&byte| byte == 0) else {
                return found;
            };
            if nought == 0 {
                cursor = cursor.saturating_add(1);
                if strings.is_empty() {
                    // A structure without strings ends with two noughts.
                    cursor = cursor.saturating_add(1);
                }
                break;
            }
            if let Some(string) = rest.get(..nought) {
                strings.push(string.to_vec());
            }
            cursor = cursor.saturating_add(nought).saturating_add(1);
        }
        found.push(Structure { formatted, strings });
        at = cursor;
        if kind == 127 {
            break;
        }
    }
    found
}

/// The structures kept, with their private strings replaced.
fn kept(table: &[u8]) -> Vec<Structure> {
    let mut kept: Vec<Structure> = structures(table)
        .into_iter()
        .filter(|structure| KEPT.contains(&structure.kind()))
        .collect();
    for structure in &mut kept {
        for &(offset, replacement) in private_strings(structure.kind()) {
            let Some(&index) = structure.formatted.get(offset) else {
                continue;
            };
            if let Some(string) = usize::from(index)
                .checked_sub(1)
                .and_then(|index| structure.strings.get_mut(index))
            {
                *string = replacement.as_bytes().to_vec();
            }
        }
    }
    kept.push(Structure {
        formatted: vec![127, 4, 0xFF, 0xFF],
        strings: Vec::new(),
    });
    kept
}

/// The capture as text: comment lines, then the bytes.
pub fn capture(table: &[u8], board: &str) -> String {
    let body: Vec<u8> = kept(table).iter().flat_map(Structure::bytes).collect();
    let mut bytes = table.get(..4).map_or_else(|| vec![0; 4], <[u8]>::to_vec);
    bytes.extend_from_slice(&u32::try_from(body.len()).unwrap_or(0).to_le_bytes());
    bytes.extend_from_slice(&body);

    let version = match table.get(1..3) {
        Some(&[major, minor]) => format!("{major}.{minor}"),
        _ => String::new(),
    };
    let mut text = String::new();
    say!(
        text,
        "# SMBIOS board and memory structures (types 2, 16 and 17), {board}"
    );
    say!(text, "#");
    say!(
        text,
        "# Origin:    GetSystemFirmwareTable('RSMB', 0) without elevation, as RawSMBIOSData:"
    );
    say!(
        text,
        "#            an 8-byte header (calling method, major, minor, DMI revision,"
    );
    say!(
        text,
        "#            length of the table) and the structures. SMBIOS {version}."
    );
    say!(text, "# Recorded:  {} (UTC)", utc_date());
    say!(text, "#");
    say!(
        text,
        "# Only the Baseboard (type 2), the Physical Memory Array (type 16) and the"
    );
    say!(
        text,
        "# Memory Devices (type 17) are kept, followed by an end-of-table structure"
    );
    say!(
        text,
        "# (type 127); the rest of the table - the system's serial number and UUID"
    );
    say!(
        text,
        "# among it - is left out. Serial numbers are replaced by \"00000000\", asset"
    );
    say!(
        text,
        "# tags by \"AssetTag\" (README.md in this directory); the header's length is"
    );
    say!(
        text,
        "# that of what is kept. Otherwise the bytes are as read."
    );
    say!(text, "#");
    say!(text, "# Hex bytes, sixteen to a line, from the header on.");
    for line in bytes.chunks(16) {
        let hex: Vec<String> = line.iter().map(|byte| format!("{byte:02x}")).collect();
        say!(text, "{}", hex.join(" "));
    }
    text
}

/// The capture of this machine and the board it names: what the probe
/// writes to its file.
///
/// # Errors
///
/// The words of the [`HwError::Access`](crate::HwError::Access) that
/// [`raw_table`](crate::memory::firmware::raw_table) gives up with when
/// Windows hands out no table. A board the firmware does not name is no error.
pub fn read() -> Result<(String, String), String> {
    let table = crate::memory::firmware::raw_table().map_err(|problem| problem.to_string())?;
    let board = match crate::memory::firmware::read_board() {
        Ok(Some(board)) => format!(
            "{} {}",
            board.maker.unwrap_or_default(),
            board.product.unwrap_or_default()
        )
        .trim()
        .to_owned(),
        _ => "(the firmware names no board)".to_owned(),
    };
    Ok((capture(&table, &board), board))
}

/// The capture's section: the capture in the report, once.
#[derive(Debug, Default)]
pub struct Smbios;

impl Smbios {
    /// The section.
    pub fn open() -> Self {
        Self
    }
}

impl Section for Smbios {
    fn head(&mut self, out: &mut dyn Write) {
        match read() {
            Ok((text, _)) => {
                let _ = out.write_str(&text);
            }
            Err(problem) => say!(out, "the SMBIOS table could not be read: {problem}"),
        }
    }

    fn tick(&mut self, _out: &mut dyn Write, _second: u64) {}

    fn tail(&mut self, _out: &mut dyn Write) {}

    fn ticks(&self) -> bool {
        false
    }
}

/// Today's date in UTC, as `YYYY-MM-DD` - days since 1970 turned into a
/// civil date by the proleptic Gregorian calendar. Until 2026-10-19 the
/// record said "(date)" here, literally.
fn utc_date() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let days = i64::try_from(seconds / 86_400).unwrap_or(0);
    let (year, month, day) = civil(days);
    format!("{year:04}-{month:02}-{day:02}")
}

/// A day count since 1970-01-01 as year, month and day.
fn civil(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let of_era = shifted.rem_euclid(146_097);
    let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let day_of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (
        year,
        u32::try_from(month).unwrap_or(1),
        u32::try_from(day).unwrap_or(1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A table of a board with a serial, a system structure with a UUID,
    /// and one module with a serial: only the board and the module stay, and
    /// neither serial does.
    #[test]
    fn the_board_and_the_memory_stay_and_their_serials_do_not() {
        let mut table = vec![0, 3, 6, 0, 0, 0, 0, 0];
        // Type 1, the system: left out whole.
        table.extend_from_slice(&[1, 8, 1, 0, 1, 2, 3, 4]);
        table.extend_from_slice(b"UUID-SECRET\0\0");
        // Type 2, the board: maker, product, version, serial, asset tag.
        table.extend_from_slice(&[2, 9, 2, 0, 1, 2, 3, 4, 5]);
        table.extend_from_slice(b"ASUSTeK\0P8Z77-I DELUXE\0Rev 1\0MT7SERIAL\0Tag 1\0\0");
        // Type 17, a module, its serial and asset tag at 18h and 19h.
        let mut module = vec![0u8; 0x1B];
        module[0] = 17;
        module[1] = 0x1B;
        module[0x17] = 1;
        module[0x18] = 2;
        module[0x19] = 3;
        table.extend_from_slice(&module);
        table.extend_from_slice(b"G.Skill\0SERIAL17\0MyTag\0\0");
        table.extend_from_slice(&[127, 4, 0, 0, 0, 0]);

        let text = capture(&table, "ASUSTeK P8Z77-I DELUXE");
        let bytes: Vec<u8> = text
            .lines()
            .filter(|line| !line.starts_with('#'))
            .flat_map(str::split_whitespace)
            .map(|byte| u8::from_str_radix(byte, 16).expect("hex"))
            .collect();
        let kept = String::from_utf8_lossy(&bytes);
        assert!(kept.contains("P8Z77-I DELUXE"));
        assert!(kept.contains("G.Skill"));
        for secret in ["UUID-SECRET", "MT7SERIAL", "SERIAL17", "MyTag", "Tag 1"] {
            assert!(!kept.contains(secret), "{secret} kept");
        }
        // The header's length is that of what follows it.
        let length = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
        assert_eq!(length as usize, bytes.len() - 8);
        // And it reads back as the board it was.
        let structures = structures(&bytes);
        assert_eq!(
            structures.iter().map(Structure::kind).collect::<Vec<_>>(),
            vec![2, 17, 127]
        );
    }

    /// A table cut short ends the walk instead of reading past it.
    #[test]
    fn a_table_cut_short_ends_the_walk() {
        let mut table = vec![0, 3, 6, 0, 0, 0, 0, 0];
        table.extend_from_slice(&[2, 9, 2, 0]);
        assert!(structures(&table).is_empty());
        table.extend_from_slice(&[1, 2, 3, 4, 5]);
        table.extend_from_slice(b"ASUSTeK");
        assert!(structures(&table).is_empty());
    }

    #[test]
    fn a_day_count_is_its_calendar_date() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(11_016), (2000, 2, 29));
        assert_eq!(civil(20_745), (2026, 10, 19));
    }
}
