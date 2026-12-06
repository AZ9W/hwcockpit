// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The memory devices the firmware names (F-035, ADR-0154).
//!
//! What a module **is** - its place, size, kind and speed - is not a reading
//! and needs no bus: the firmware lists it in its SMBIOS table, one Memory
//! Device structure (type 17) per socket or soldered package. Windows hands
//! the whole table to any program through `GetSystemFirmwareTable` with the
//! provider `RSMB`, as `RawSMBIOSData` - an 8-byte header and the
//! structures (Microsoft Learn, "GetSystemFirmwareTable function"). Read
//! without elevation on a notebook on 2026-10-15
//! (`docs/03-hardware/register-dumps/smbios-memory-asus-vivobook-s16-s5606ma-2026-10-15.txt`).
//!
//! # Where the fields are
//!
//! From the specification, DMTF DSP0134 3.7.0, 7.18 "Memory Device (Type
//! 17)", Table 75: size at 0Ch, form factor 0Eh (Table 76), device locator
//! 10h, bank locator 11h, memory type 12h (Table 77), speed 15h, maker 17h,
//! part number 1Ah, extended size 1Ch, configured memory speed 20h,
//! extended speed 54h and extended configured memory speed 58h. A field is
//! read only where the structure is long enough to hold it: an older
//! firmware writes a shorter one.
//!
//! The template reads the same offsets
//! (`LibreHardwareMonitorLib/Hardware/SMBios.cs`, class `MemoryDevice`;
//! the table through `LibreHardwareMonitorLib/Hardware/FirmwareTable.cs`).
//! It takes the size as megabytes always and ignores bit 15. The
//! specification does not: nought is no device, FFFFh unknown, bit 15 set
//! means kilobytes, 7FFFh means the extended size at 1Ch where the structure
//! reaches it - and that is what is done here.
//!
//! # What is not read
//!
//! The serial number (18h) and the asset tag (19h): the window shows
//! neither, as it does not show the machine's serial (ADR-0154). Neither
//! is read, so neither can leave the service.
//!
//! Nothing here touches hardware: a table the firmware wrote at boot,
//! handed out by Windows.
//!
//! # The board's name
//!
//! The same table names the board in its Baseboard structure (type 2, DSP0134
//! 7.3, Table 13): the maker at 04h and the product at 05h, both strings
//! ([`Board`], ADR-0159). The template reads the same two (`SMBios.cs`,
//! `BaseBoardInformation`, lines 834-840). The board's serial number at 07h and
//! its asset tag at 08h are not read, for the reason the modules' are not.
//!
//! The firmware's own version is the version string of its BIOS Information
//! structure (type 0, DSP0134 7.1, Table 6, 05h; [`firmware_version`]), the
//! record of which firmware a notebook's tables were read on (ADR-0185).
//!
//! # The maker
//!
//! The maker field at 17h holds a name, a JEDEC code (ADR-0168) or a
//! placeholder the firmware's vendor left in: "Unknown", "Not Specified",
//! "Manufacturer00", noughts. A placeholder is no maker (`placeholder`),
//! and the part number at 1Ah is read by the same rule. Where neither a name
//! nor a code gives the maker, the part number may: a closed list of the
//! prefixes the makers put before their modules' part numbers
//! (`PART_PREFIXES`), and the module says the maker came from there
//! (`maker_from_part`). The Ryzen machine's firmware writes "Unknown" for
//! the maker of its Corsair modules
//! (`docs/03-hardware/register-dumps/smbios-gigabyte-b550i-aorus-pro-ax-2026-10-21.txt`).

/// One Memory Device structure, as the firmware fills it (ADR-0154).
///
/// Missing stays missing (ADR-0026): a field the firmware leaves empty,
/// nought or "unknown" is `None`, never a made-up value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Module {
    /// Where it sits, in the firmware's own words: `Controller0-ChannelA`,
    /// `DIMM_A1`. Device locator, 10h.
    pub place: Option<String>,
    /// The bank, in the firmware's words: `BANK 0`. Bank locator, 11h.
    pub bank: Option<String>,
    /// Its size in bytes; `Some(0)` where the socket is empty, `None` where
    /// the firmware says the size is unknown.
    pub bytes: Option<u64>,
    /// The form, as a language-neutral code from Table 76: `dimm`,
    /// `sodimm`, `row_of_chips`, `chip` … `None` for "other" and "unknown".
    pub form: Option<&'static str>,
    /// The kind of memory as Table 77 names it: `DDR4`, `LPDDR5` … `None`
    /// for "other" and "unknown".
    pub kind: Option<&'static str>,
    /// The fastest it is rated for, in MT/s.
    pub speed: Option<u32>,
    /// The speed it is configured to, in MT/s.
    pub configured: Option<u32>,
    /// The maker by name: as the firmware names it, or the maker its JEDEC
    /// code stands for where it wrote one (ADR-0168, `jedec::maker_of`), or,
    /// where it wrote neither but a placeholder or nothing, the maker the
    /// part number's prefix stands for (`PART_PREFIXES`).
    pub maker: Option<String>,
    /// The JEDEC code the firmware wrote for the maker, where it wrote one
    /// that is known and `maker` is named after it: `04CD`.
    pub maker_code: Option<String>,
    /// Whether `maker` comes from the part number's prefix rather than from
    /// the firmware's maker field.
    pub maker_from_part: bool,
    /// The part number, as the firmware names it.
    pub part: Option<String>,
}

/// The type of a Memory Device structure.
const MEMORY_DEVICE: u8 = 17;

/// The type of a Baseboard structure.
const BASEBOARD: u8 = 2;

/// The board, as the firmware names it in its Baseboard structure.
///
/// Either may be missing (ADR-0026): a firmware that leaves the string
/// empty, or a board-less machine whose table has no such structure.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Board {
    /// The maker: `ASUSTeK COMPUTER INC.`. 04h.
    pub maker: Option<String>,
    /// The product: `P8Z77-I DELUXE`. 05h.
    pub product: Option<String>,
}

/// The type of the structure that ends the table.
const END_OF_TABLE: u8 = 127;

/// The Memory Devices of a raw SMBIOS table, in the order the firmware
/// lists them.
///
/// `raw` is what `GetSystemFirmwareTable('RSMB')` returns: an 8-byte header
/// whose last four bytes are the table's length, then the table. A table
/// that is shorter than it says, a structure that runs past its end or one
/// shorter than its own header ends the walk with what was read so far -
/// never a panic, never a guess.
#[must_use]
pub fn modules(raw: &[u8]) -> Vec<Module> {
    let mut found = Vec::new();
    walk(raw, |kind, formatted, strings| {
        if kind == MEMORY_DEVICE {
            found.push(module(formatted, strings));
        }
    });
    found
}

/// The board of a raw SMBIOS table: its first Baseboard structure, where it
/// has one.
#[must_use]
pub fn board(raw: &[u8]) -> Option<Board> {
    let mut found = None;
    walk(raw, |kind, formatted, strings| {
        if kind == BASEBOARD && found.is_none() {
            found = Some(Board {
                maker: string_at(formatted, strings, 0x04),
                product: string_at(formatted, strings, 0x05),
            });
        }
    });
    found
}

/// The type of a BIOS Information structure.
const BIOS_INFORMATION: u8 = 0;

/// The firmware's version as its BIOS Information structure gives it (type 0,
/// DSP0134 7.1, Table 6: the version string at 05h): `S5606MA.318`. The
/// first such structure, where the table has one and the string is not empty.
///
/// For the record of which firmware a table of models was read on
/// (ADR-0185); nothing is decided on it.
#[must_use]
pub fn firmware_version(raw: &[u8]) -> Option<String> {
    let mut found = None;
    let mut seen = false;
    walk(raw, |kind, formatted, strings| {
        if kind == BIOS_INFORMATION && !seen {
            seen = true;
            found = string_at(formatted, strings, 0x05);
        }
    });
    found
}

/// The type of a Processor Information structure.
const PROCESSOR_INFORMATION: u8 = 4;

/// The socket or package of the first processor, as the firmware's Processor
/// Information structure names it (type 4, DSP0134 7.5, Table 21: the processor
/// upgrade at 19h, its values in 7.5.5, Table 25): `AM4`, `LGA1700`, `BGA1744`
/// (ADR-0285).
///
/// The template reads the same byte (`SMBios.cs`, `ProcessorInformation`,
/// line 909). The names are the specification's, DSP0134 3.9.0, Table 25,
/// held against it on 2026-11-28: the template's enumeration has no entry
/// for 3Ah, BGA1392, so every name after it stands one value early there,
/// and it ends before LGA1200. `None` where the table has no such structure, where the
/// structure is too short to hold the byte, and for "other", "unknown" and
/// the values that name a kind of mounting rather than a socket.
///
/// The structure's serial number (20h), asset tag (21h) and part number
/// (22h) are not read.
#[must_use]
pub fn processor_socket(raw: &[u8]) -> Option<&'static str> {
    let mut found = None;
    let mut seen = false;
    walk(raw, |kind, formatted, _| {
        if kind == PROCESSOR_INFORMATION && !seen {
            seen = true;
            found = formatted.get(0x19).copied().and_then(socket_of);
        }
    });
    found
}

/// A processor upgrade by its value in DSP0134 3.9.0, 7.5.5, Table 25: 01h
/// to 57h.
fn socket_of(value: u8) -> Option<&'static str> {
    Some(match value {
        0x0D => "Socket 423",
        0x0E => "Socket A",
        0x0F => "Socket 478",
        0x10 => "Socket 754",
        0x11 => "Socket 940",
        0x12 => "Socket 939",
        0x13 => "mPGA604",
        0x14 => "LGA771",
        0x15 => "LGA775",
        0x16 => "S1",
        0x17 => "AM2",
        0x18 => "Socket F",
        0x19 => "LGA1366",
        0x1A => "G34",
        0x1B => "AM3",
        0x1C => "C32",
        0x1D => "LGA1156",
        0x1E => "LGA1567",
        0x1F => "PGA988A",
        0x20 => "BGA1288",
        0x21 => "rPGA988B",
        0x22 => "BGA1023",
        0x23 => "BGA1224",
        0x24 => "LGA1155",
        0x25 => "LGA1356",
        0x26 => "LGA2011",
        0x27 => "FS1",
        0x28 => "FS2",
        0x29 => "FM1",
        0x2A => "FM2",
        0x2B => "LGA2011-3",
        0x2C => "LGA1356-3",
        0x2D => "LGA1150",
        0x2E => "BGA1168",
        0x2F => "BGA1234",
        0x30 => "BGA1364",
        0x31 => "AM4",
        0x32 => "LGA1151",
        0x33 => "BGA1356",
        0x34 => "BGA1440",
        0x35 => "BGA1515",
        0x36 => "LGA3647-1",
        0x37 => "SP3",
        0x38 => "SP3r2",
        0x39 => "LGA2066",
        0x3A => "BGA1392",
        0x3B => "BGA1510",
        0x3C => "BGA1528",
        0x3D => "LGA4189",
        0x3E => "LGA1200",
        0x3F => "LGA4677",
        0x40 => "LGA1700",
        0x41 => "BGA1744",
        0x42 => "BGA1781",
        0x43 => "BGA1211",
        0x44 => "BGA2422",
        0x45 => "LGA1211",
        0x46 => "LGA2422",
        0x47 => "LGA5773",
        0x48 => "BGA5773",
        0x49 => "AM5",
        0x4A => "SP5",
        0x4B => "SP6",
        0x4C => "BGA883",
        0x4D => "BGA1190",
        0x4E => "BGA4129",
        0x4F => "LGA4710",
        0x50 => "LGA7529",
        0x51 => "BGA1964",
        0x52 => "BGA1792",
        0x53 => "BGA2049",
        0x54 => "BGA2551",
        0x55 => "LGA1851",
        0x56 => "BGA2114",
        0x57 => "BGA2833",
        // 01h other, 02h unknown, 03h to 0Ch the kinds of mounting and the
        // sockets older than any processor read here, and whatever a later
        // table adds.
        _ => return None,
    })
}

/// The socket the firmware names for the processor ([`processor_socket`]).
///
/// # Errors
///
/// [`crate::HwError`] where Windows hands out no table.
#[cfg(windows)]
pub fn read_processor_socket() -> Result<Option<&'static str>, crate::HwError> {
    Ok(processor_socket(&table()?))
}

/// Not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn read_processor_socket() -> Result<Option<&'static str>, crate::HwError> {
    Err(crate::HwError::Unsupported(
        "SMBIOS on Windows only".to_owned(),
    ))
}

/// Every structure of a raw SMBIOS table, by its type, its formatted part
/// and its strings, in the order the firmware lists them; the walk of
/// [`modules`].
fn walk(raw: &[u8], mut visit: impl FnMut(u8, &[u8], &[&[u8]])) {
    let Some(length) = raw
        .get(4..8)
        .and_then(|bytes| bytes.try_into().ok())
        .map(u32::from_le_bytes)
    else {
        return;
    };
    let table = raw.get(8..).unwrap_or_default();
    let table = table
        .get(..table.len().min(length as usize))
        .unwrap_or_default();

    let mut at = 0usize;
    while let (Some(&kind), Some(&len)) = (table.get(at), table.get(at + 1)) {
        let len = usize::from(len);
        if len < 4 {
            break;
        }
        let Some(formatted) = table.get(at..at + len) else {
            break;
        };
        // The strings follow the formatted part and end with two noughts.
        let Some(strings_end) = table
            .get(at + len..)
            .and_then(|rest| rest.windows(2).position(|pair| pair == [0, 0]))
            .map(|offset| at + len + offset)
        else {
            break;
        };
        let strings: Vec<&[u8]> = table
            .get(at + len..strings_end)
            .unwrap_or_default()
            .split(|&byte| byte == 0)
            .collect();
        visit(kind, formatted, &strings);
        if kind == END_OF_TABLE {
            break;
        }
        at = strings_end + 2;
    }
}

/// A structure's string by the number in its byte at `offset`, from one;
/// nought is "none", and so is a string of nothing but spaces.
fn string_at(formatted: &[u8], strings: &[&[u8]], offset: usize) -> Option<String> {
    let number = usize::from(*formatted.get(offset)?);
    let raw = strings.get(number.checked_sub(1)?)?;
    let said = String::from_utf8_lossy(raw).trim().to_owned();
    (!said.is_empty()).then_some(said)
}

/// One Memory Device from its formatted part and its strings.
fn module(formatted: &[u8], strings: &[&[u8]]) -> Module {
    let byte = |offset: usize| formatted.get(offset).copied();
    let word = |offset: usize| {
        formatted
            .get(offset..offset + 2)
            .and_then(|bytes| bytes.try_into().ok())
            .map(u16::from_le_bytes)
    };
    let dword = |offset: usize| {
        formatted
            .get(offset..offset + 4)
            .and_then(|bytes| bytes.try_into().ok())
            .map(u32::from_le_bytes)
    };
    let text = |offset: usize| string_at(formatted, strings, offset);
    // Speed and configured speed: nought is unknown, FFFFh means the
    // extended field says it (7.18.14).
    let speed = |offset: usize, extended: usize| match word(offset)? {
        0 => None,
        0xFFFF => dword(extended).filter(|&value| value != 0),
        value => Some(u32::from(value)),
    };
    // The maker by name where the firmware wrote its JEDEC code (ADR-0168);
    // a placeholder is no maker, and a part number of one no part number.
    let written = text(0x17).filter(|said| !placeholder(said));
    let part = text(0x1A).filter(|said| !placeholder(said));
    let named = written.as_deref().and_then(super::jedec::maker_of);
    // The part number's prefix, only where the firmware's field gives no
    // maker at all.
    let by_part = match written {
        None => part.as_deref().and_then(maker_by_part),
        Some(_) => None,
    };
    Module {
        place: text(0x10),
        bank: text(0x11),
        bytes: word(0x0C).and_then(|size| size_of(size, dword(0x1C))),
        form: byte(0x0E).and_then(form_of),
        kind: byte(0x12).and_then(kind_of),
        speed: speed(0x15, 0x54),
        configured: speed(0x20, 0x58),
        maker: named
            .map(str::to_owned)
            .or(written.clone())
            .or(by_part.map(str::to_owned)),
        maker_code: named.and(written),
        maker_from_part: by_part.is_some(),
        part,
    }
}

/// The words firmware vendors leave in a string they did not fill, compared
/// trimmed and without regard to case.
const PLACEHOLDERS: &[&str] = &[
    "unknown",
    "undefined",
    "not specified",
    "not available",
    "to be filled by o.e.m.",
    "default string",
    "none",
    "n/a",
];

/// Whether a string the firmware wrote is a placeholder rather than what the
/// field is for: empty, nothing but noughts, one of [`PLACEHOLDERS`], or
/// "Manufacturer" with nothing or a number after it (`Manufacturer00` to
/// `Manufacturer07`, one per socket, on some boards).
fn placeholder(said: &str) -> bool {
    let said = said.trim();
    let lower = said.to_ascii_lowercase();
    said.is_empty()
        || said.bytes().all(|byte| byte == b'0')
        || PLACEHOLDERS.contains(&lower.as_str())
        || lower
            .strip_prefix("manufacturer")
            .is_some_and(|rest| rest.trim().bytes().all(|byte| byte.is_ascii_digit()))
}

/// The makers by the prefix of their modules' part numbers, matched at the
/// start of the trimmed part number without regard to case.
///
/// A closed list of the prefixes the makers use for their retail and OEM
/// modules, consulted only where the firmware's maker field names no maker,
/// neither by name nor by JEDEC code. A part number that starts with none
/// of them leaves the maker absent; nothing else is guessed. A prefix seen
/// to name the wrong maker is removed rather than worked around. The names
/// are the brands `jedec::maker_of` gives the same makers.
const PART_PREFIXES: &[(&str, &str)] = &[
    ("CM", "Corsair"),
    ("F3-", "G.Skill"),
    ("F4-", "G.Skill"),
    ("F5-", "G.Skill"),
    ("KF", "Kingston"),
    ("KHX", "Kingston"),
    ("KVR", "Kingston"),
    ("KCP", "Kingston"),
    ("KSM", "Kingston"),
    ("CT", "Crucial"),
    ("BL", "Crucial"),
    ("MTA", "Micron"),
    ("M378", "Samsung"),
    ("M471", "Samsung"),
    ("M391", "Samsung"),
    ("M393", "Samsung"),
    ("M474", "Samsung"),
    ("M425", "Samsung"),
    ("M321", "Samsung"),
    ("M323", "Samsung"),
    ("HMA", "SK hynix"),
    ("HMT", "SK hynix"),
    ("HMC", "SK hynix"),
    ("AD4", "ADATA"),
    ("AX4", "ADATA"),
    ("AD5", "ADATA"),
    ("AX5", "ADATA"),
];

/// The maker a part number's prefix stands for ([`PART_PREFIXES`]); `None`
/// where it starts with none of them.
fn maker_by_part(part: &str) -> Option<&'static str> {
    let part = part.trim().as_bytes();
    PART_PREFIXES
        .iter()
        .find(|(prefix, _)| {
            part.get(..prefix.len())
                .is_some_and(|head| head.eq_ignore_ascii_case(prefix.as_bytes()))
        })
        .map(|(_, maker)| *maker)
}

/// The size field at 0Ch, with the extended one at 1Ch where it is there.
///
/// DSP0134 7.18: nought is no device installed; FFFFh unknown; bit 15 set
/// means the other fifteen bits count kilobytes, clear megabytes; 7FFFh
/// means the size is in the extended field, in megabytes in its bits 30 to
/// nought. Where the structure is too short to hold the extended field,
/// 7FFFh is taken as megabytes.
fn size_of(size: u16, extended: Option<u32>) -> Option<u64> {
    const KIB: u64 = 1 << 10;
    const MIB: u64 = 1 << 20;
    match size {
        0 => Some(0),
        0xFFFF => None,
        _ if size & 0x8000 != 0 => Some(u64::from(size & 0x7FFF) * KIB),
        0x7FFF => Some(u64::from(extended.map_or(0x7FFF, |value| value & 0x7FFF_FFFF)) * MIB),
        _ => Some(u64::from(size) * MIB),
    }
}

/// Table 76, the form factor, as a code the window translates.
fn form_of(value: u8) -> Option<&'static str> {
    Some(match value {
        0x03 => "simm",
        0x04 => "sip",
        0x05 => "chip",
        0x06 => "dip",
        0x07 => "zip",
        0x08 => "proprietary_card",
        0x09 => "dimm",
        0x0A => "tsop",
        0x0B => "row_of_chips",
        0x0C => "rimm",
        0x0D => "sodimm",
        0x0E => "srimm",
        0x0F => "fb_dimm",
        0x10 => "die",
        // 01h other, 02h unknown, and whatever a later table adds.
        _ => return None,
    })
}

/// Table 77, the memory type, by the specification's names.
fn kind_of(value: u8) -> Option<&'static str> {
    Some(match value {
        0x03 => "DRAM",
        0x04 => "EDRAM",
        0x05 => "VRAM",
        0x06 => "SRAM",
        0x07 => "RAM",
        0x08 => "ROM",
        0x09 => "FLASH",
        0x0A => "EEPROM",
        0x0B => "FEPROM",
        0x0C => "EPROM",
        0x0D => "CDRAM",
        0x0E => "3DRAM",
        0x0F => "SDRAM",
        0x10 => "SGRAM",
        0x11 => "RDRAM",
        0x12 => "DDR",
        0x13 => "DDR2",
        0x14 => "DDR2 FB-DIMM",
        0x18 => "DDR3",
        0x19 => "FBD2",
        0x1A => "DDR4",
        0x1B => "LPDDR",
        0x1C => "LPDDR2",
        0x1D => "LPDDR3",
        0x1E => "LPDDR4",
        0x1F => "Logical non-volatile device",
        0x20 => "HBM",
        0x21 => "HBM2",
        0x22 => "DDR5",
        0x23 => "LPDDR5",
        0x24 => "HBM3",
        // 01h other, 02h unknown, 15h to 17h reserved, and whatever a later
        // table adds.
        _ => return None,
    })
}

/// The firmware's SMBIOS table, as `GetSystemFirmwareTable('RSMB')` returns
/// it, and its Memory Devices.
///
/// # Errors
///
/// [`crate::HwError`] where Windows hands out no table.
#[cfg(windows)]
pub fn read() -> Result<Vec<Module>, crate::HwError> {
    Ok(modules(&table()?))
}

/// The firmware's SMBIOS table and the board it names (ADR-0159).
///
/// # Errors
///
/// [`crate::HwError`] where Windows hands out no table.
#[cfg(windows)]
pub fn read_board() -> Result<Option<Board>, crate::HwError> {
    Ok(board(&table()?))
}

/// The firmware's SMBIOS table and the board it names with the firmware's
/// version ([`firmware_version`]), from one reading of the table - for the
/// gate of the notebook's fans, which keys on both (ADR-0185).
///
/// # Errors
///
/// [`crate::HwError`] where Windows hands out no table.
#[cfg(windows)]
pub fn read_board_and_firmware() -> Result<(Option<Board>, Option<String>), crate::HwError> {
    let raw = table()?;
    Ok((board(&raw), firmware_version(&raw)))
}

/// The raw table, as `GetSystemFirmwareTable('RSMB')` returns it: an
/// 8-byte header and the structures. For a tool that captures it as a
/// fixture (`probe::smbios`, for `examples/capture-smbios.rs` and the
/// detailed hardware report); it carries the machine's serial numbers and
/// UUID, which such a tool leaves out.
///
/// # Errors
///
/// [`crate::HwError`] where Windows hands out no table.
#[cfg(windows)]
pub fn raw_table() -> Result<Vec<u8>, crate::HwError> {
    table()
}

/// The raw table, as `GetSystemFirmwareTable('RSMB')` returns it.
#[cfg(windows)]
fn table() -> Result<Vec<u8>, crate::HwError> {
    use windows::Win32::System::SystemInformation::{
        FIRMWARE_TABLE_PROVIDER, GetSystemFirmwareTable,
    };
    /// The provider of the raw SMBIOS table, 'RSMB' as a big-endian number.
    const RSMB: FIRMWARE_TABLE_PROVIDER = FIRMWARE_TABLE_PROVIDER(0x5253_4D42);

    // SAFETY: asked with no buffer, the call writes nothing and returns the
    // size the table needs, nought on failure.
    let size = unsafe { GetSystemFirmwareTable(RSMB, 0, None) };
    if size == 0 {
        return Err(crate::HwError::Access(
            "the firmware's SMBIOS table could not be read".to_owned(),
        ));
    }
    let mut raw = vec![0u8; size as usize];
    // SAFETY: `raw` is a buffer of exactly the size the first call asked
    // for, and the call writes at most its length.
    let written = unsafe { GetSystemFirmwareTable(RSMB, 0, Some(&mut raw)) };
    if written == 0 || written as usize > raw.len() {
        return Err(crate::HwError::Access(
            "the firmware's SMBIOS table could not be read".to_owned(),
        ));
    }
    raw.truncate(written as usize);
    Ok(raw)
}

/// Not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn read() -> Result<Vec<Module>, crate::HwError> {
    Err(crate::HwError::Unsupported(
        "SMBIOS on Windows only".to_owned(),
    ))
}

/// Not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn read_board() -> Result<Option<Board>, crate::HwError> {
    Err(crate::HwError::Unsupported(
        "SMBIOS on Windows only".to_owned(),
    ))
}

/// Not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn raw_table() -> Result<Vec<u8>, crate::HwError> {
    Err(crate::HwError::Unsupported(
        "SMBIOS on Windows only".to_owned(),
    ))
}

/// Not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn read_board_and_firmware() -> Result<(Option<Board>, Option<String>), crate::HwError> {
    Err(crate::HwError::Unsupported(
        "SMBIOS on Windows only".to_owned(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The register dump of the notebook: its hex lines, without the comment
    /// lines over them.
    fn notebook() -> Vec<u8> {
        include_str!(
            "../../../../docs/03-hardware/register-dumps/smbios-memory-asus-vivobook-s16-s5606ma-2026-10-15.txt"
        )
        .lines()
        .filter(|line| !line.starts_with('#'))
        .flat_map(str::split_whitespace)
        .map(|byte| u8::from_str_radix(byte, 16).expect("a hex byte"))
        .collect()
    }

    #[test]
    fn the_notebook_has_eight_soldered_channels_of_two_gibibytes() {
        let modules = modules(&notebook());
        assert_eq!(modules.len(), 8);
        for module in &modules {
            assert_eq!(module.bytes, Some(2 << 30));
            assert_eq!(module.form, Some("row_of_chips"));
            assert_eq!(module.kind, Some("LPDDR5"));
            assert_eq!(module.speed, Some(7467));
            assert_eq!(module.configured, Some(7467));
            assert_eq!(module.maker.as_deref(), Some("Samsung"));
            // Trailing blanks the firmware pads with are not part of it.
            assert_eq!(module.part.as_deref(), Some("K3KL8L80CM-MGCT"));
        }
        assert_eq!(modules[0].place.as_deref(), Some("Controller0-ChannelA"));
        assert_eq!(modules[0].bank.as_deref(), Some("BANK 0"));
        assert_eq!(modules[7].place.as_deref(), Some("Controller1-ChannelD"));
    }

    /// The test machine's capture of 2026-10-19: its board and two DDR3
    /// sticks, from a SMBIOS 2.7 table.
    fn test_machine() -> Vec<u8> {
        include_str!(
            "../../../../docs/03-hardware/register-dumps/smbios-asus-p8z77-i-deluxe-2026-10-19.txt"
        )
        .lines()
        .filter(|line| !line.starts_with('#'))
        .flat_map(str::split_whitespace)
        .map(|byte| u8::from_str_radix(byte, 16).expect("a hex byte"))
        .collect()
    }

    #[test]
    fn the_test_machine_has_two_sticks_of_g_skill_ddr3() {
        let raw = test_machine();
        let board = board(&raw).expect("a baseboard");
        assert_eq!(board.maker.as_deref(), Some("ASUSTeK COMPUTER INC."));
        assert_eq!(board.product.as_deref(), Some("P8Z77-I DELUXE"));

        let modules = modules(&raw);
        assert_eq!(modules.len(), 2);
        for module in &modules {
            assert_eq!(module.bytes, Some(8 << 30));
            assert_eq!(module.form, Some("dimm"));
            assert_eq!(module.kind, Some("DDR3"));
            assert_eq!(module.speed, Some(2400));
            assert_eq!(module.maker.as_deref(), Some("G.Skill"));
            assert_eq!(module.maker_code.as_deref(), Some("04CD"));
            assert_eq!(module.part.as_deref(), Some("F3-2400C11-8GAB"));
        }
        assert_eq!(modules[0].place.as_deref(), Some("ChannelA-DIMM0"));
        assert_eq!(modules[1].place.as_deref(), Some("ChannelB-DIMM0"));
    }

    #[test]
    fn the_size_field_says_kilobytes_megabytes_nothing_or_the_extended_one() {
        assert_eq!(size_of(0, None), Some(0), "no device in the socket");
        assert_eq!(size_of(0xFFFF, None), None, "unknown");
        assert_eq!(size_of(0x8100, None), Some(256 << 10), "bit 15: kilobytes");
        assert_eq!(size_of(0x0100, None), Some(256 << 20), "megabytes");
        assert_eq!(
            size_of(0x7FFF, Some(0x0001_0000)),
            Some(64 << 30),
            "the extended field, in megabytes"
        );
        assert_eq!(
            size_of(0x7FFF, Some(0x8001_0000)),
            Some(64 << 30),
            "bit 31 of the extended field is reserved"
        );
        assert_eq!(
            size_of(0x7FFF, None),
            Some(0x7FFF << 20),
            "too short for it"
        );
    }

    /// A Memory Device of the given formatted part and strings, in a table
    /// with its header and the end-of-table structure.
    fn table_of(formatted: &[u8], strings: &[&str]) -> Vec<u8> {
        let mut body = formatted.to_vec();
        for string in strings {
            body.extend_from_slice(string.as_bytes());
            body.push(0);
        }
        if strings.is_empty() {
            body.push(0);
        }
        body.push(0);
        body.extend_from_slice(&[127, 4, 0, 0, 0, 0]);
        let mut raw = vec![0, 3, 6, 0];
        raw.extend_from_slice(&u32::try_from(body.len()).expect("small").to_le_bytes());
        raw.extend_from_slice(&body);
        raw
    }

    /// ADR-0168: the test machine's firmware writes the JEDEC code of its
    /// modules' memory for the maker, and the module carries the maker's
    /// name with the code beside it; a name stays a name.
    #[test]
    fn a_maker_written_as_its_jedec_code_is_named() {
        let mut formatted = vec![0u8; 0x1B];
        formatted[0] = 17;
        formatted[1] = 0x1B;
        formatted[0x17] = 1;
        formatted[0x1A] = 2;
        let modules = modules(&table_of(&formatted, &["04CD", "F3-2400C11-8GAB"]));
        let module = modules.first().expect("one module");
        assert_eq!(module.maker.as_deref(), Some("G.Skill"));
        assert_eq!(module.maker_code.as_deref(), Some("04CD"));
        assert_eq!(module.part.as_deref(), Some("F3-2400C11-8GAB"));

        let named = modules_named("Kingston");
        assert_eq!(named.maker.as_deref(), Some("Kingston"));
        assert_eq!(named.maker_code, None);
    }

    /// One module whose maker the firmware wrote as `maker`.
    fn modules_named(maker: &str) -> Module {
        let mut formatted = vec![0u8; 0x1B];
        formatted[0] = 17;
        formatted[1] = 0x1B;
        formatted[0x17] = 1;
        modules(&table_of(&formatted, &[maker]))
            .into_iter()
            .next()
            .expect("one module")
    }

    #[test]
    fn a_short_structure_gives_what_it_holds_and_no_more() {
        // An SMBIOS 2.1 structure: 15h bytes, up to the memory type. An empty
        // DIMM socket of DDR3, named "DIMM_B1".
        let mut formatted = vec![0u8; 0x15];
        formatted[0] = 17;
        formatted[1] = 0x15;
        formatted[0x0E] = 0x09;
        formatted[0x10] = 1;
        formatted[0x12] = 0x18;
        let modules = modules(&table_of(&formatted, &["DIMM_B1"]));
        assert_eq!(
            modules,
            vec![Module {
                place: Some("DIMM_B1".to_owned()),
                bank: None,
                bytes: Some(0),
                form: Some("dimm"),
                kind: Some("DDR3"),
                speed: None,
                configured: None,
                maker: None,
                maker_code: None,
                maker_from_part: false,
                part: None,
            }]
        );
    }

    /// The Ryzen machine's capture of 2026-10-21: its board and four
    /// sockets, two of them with Corsair sticks whose maker the firmware
    /// writes as "Unknown".
    fn ryzen_machine() -> Vec<u8> {
        include_str!(
            "../../../../docs/03-hardware/register-dumps/smbios-gigabyte-b550i-aorus-pro-ax-2026-10-21.txt"
        )
        .lines()
        .filter(|line| !line.starts_with('#'))
        .flat_map(str::split_whitespace)
        .map(|byte| u8::from_str_radix(byte, 16).expect("a hex byte"))
        .collect()
    }

    /// The firmware's "Unknown" is no maker and no part number; the sticks'
    /// maker is Corsair, from the part number, and the empty sockets have
    /// none.
    #[test]
    fn the_ryzen_machine_s_sticks_are_corsair_s_by_their_part_number() {
        let raw = ryzen_machine();
        let board = board(&raw).expect("a baseboard");
        assert_eq!(board.product.as_deref(), Some("B550I AORUS PRO AX"));

        let modules = modules(&raw);
        assert_eq!(modules.len(), 4);
        let (empty, fitted): (Vec<_>, Vec<_>) =
            modules.iter().partition(|module| module.bytes == Some(0));
        assert_eq!(empty.len(), 2);
        assert_eq!(fitted.len(), 2);
        for module in empty {
            assert_eq!(module.maker, None);
            assert!(!module.maker_from_part);
            assert_eq!(module.part, None, "\"Unknown\" is no part number");
        }
        for module in fitted {
            assert_eq!(module.bytes, Some(8 << 30));
            assert_eq!(module.kind, Some("DDR4"));
            assert_eq!(module.speed, Some(3200));
            assert_eq!(module.configured, Some(3200));
            assert_eq!(module.maker.as_deref(), Some("Corsair"));
            assert_eq!(module.maker_code, None);
            assert!(module.maker_from_part);
            assert_eq!(module.part.as_deref(), Some("CMK16GX4M2B3200C16"));
        }
        assert_eq!(modules[1].place.as_deref(), Some("DIMM 1"));
        assert_eq!(modules[1].bank.as_deref(), Some("P0 CHANNEL A"));
    }

    #[test]
    fn a_placeholder_is_no_maker() {
        for said in [
            "",
            "   ",
            "Unknown",
            " unknown  ",
            "UNKNOWN",
            "Undefined",
            "Not Specified",
            "Not Available",
            "To Be Filled By O.E.M.",
            "Default string",
            "None",
            "N/A",
            "Manufacturer",
            "Manufacturer00",
            "Manufacturer07",
            "manufacturer 3",
            "0000",
            "00000000",
        ] {
            assert!(placeholder(said), "{said:?} is a placeholder");
        }
        for said in [
            "Kingston",
            "04CD",
            "0198",
            "Samsung",
            "Manufacturer of things",
        ] {
            assert!(!placeholder(said), "{said:?} is no placeholder");
        }
    }

    /// One module whose maker field and part number the firmware wrote as
    /// given; `None` leaves the field's string number at nought.
    fn module_of(maker: Option<&str>, part: &str) -> Module {
        let mut formatted = vec![0u8; 0x1B];
        formatted[0] = 17;
        formatted[1] = 0x1B;
        let mut strings = Vec::new();
        if let Some(maker) = maker {
            strings.push(maker);
            formatted[0x17] = 1;
        }
        strings.push(part);
        formatted[0x1A] = u8::try_from(strings.len()).expect("small");
        modules(&table_of(&formatted, &strings))
            .into_iter()
            .next()
            .expect("one module")
    }

    #[test]
    fn each_maker_is_known_by_its_part_numbers_prefix() {
        for (part, maker) in [
            ("CMK16GX4M2B3200C16", "Corsair"),
            ("cmw32gx4m2e3200c16", "Corsair"),
            ("F3-2400C11-8GAB", "G.Skill"),
            ("F4-3600C16-8GVKC", "G.Skill"),
            ("F5-6000J3038F16G", "G.Skill"),
            ("KF432C16BB/8", "Kingston"),
            ("KHX1600C10D3/8G", "Kingston"),
            ("KVR26N19S8/8", "Kingston"),
            ("KCP426NS8/8", "Kingston"),
            ("KSM32ED8/16HD", "Kingston"),
            ("CT8G4DFS8266.C8FJ", "Crucial"),
            ("BL8G32C16U4B.M8FE1", "Crucial"),
            ("MTA8ATF1G64AZ-2G6E1", "Micron"),
            ("M378A1K43CB2-CTD", "Samsung"),
            ("M471A1K43DB1-CWE", "Samsung"),
            ("M391A2K43BB1-CTD", "Samsung"),
            ("M393A2K40DB3-CWE", "Samsung"),
            ("M474A1K43DB1-CTD", "Samsung"),
            ("M425R1GB4BB0-CQK", "Samsung"),
            ("M321R4GA3BB6-CQK", "Samsung"),
            ("M323R2GA3BB0-CQK", "Samsung"),
            ("HMA81GU6CJR8N-VK", "SK hynix"),
            ("HMT451U6BFR8C-PB", "SK hynix"),
            ("HMCG78AGBUA081N", "SK hynix"),
            ("AD4U32008G22-SGN", "ADATA"),
            ("AX4U32008G16A-SB10", "ADATA"),
            ("AD5U48008G-S", "ADATA"),
            ("AX5U6000C3016G-B", "ADATA"),
        ] {
            let module = module_of(Some("Unknown"), part);
            assert_eq!(module.maker.as_deref(), Some(maker), "{part}");
            assert!(module.maker_from_part, "{part}");
            assert_eq!(module.maker_code, None, "{part}");
        }
        // Without a maker field at all, the same.
        let module = module_of(None, "  CMK16GX4M2B3200C16  ");
        assert_eq!(module.maker.as_deref(), Some("Corsair"));
        assert!(module.maker_from_part);
    }

    #[test]
    fn a_part_number_with_no_known_prefix_leaves_the_maker_absent() {
        for part in [
            "99U5471-020.A00LF",
            "TEAMGROUP-UD4-3200",
            "C",
            "F4",
            "K3KL8L80CM-MGCT",
        ] {
            let module = module_of(Some("Unknown"), part);
            assert_eq!(module.maker, None, "{part}");
            assert!(!module.maker_from_part, "{part}");
            assert_eq!(module.part.as_deref(), Some(part));
        }
    }

    /// The prefix is the last word: a JEDEC code or a name in the maker
    /// field wins over it, even where the two disagree.
    #[test]
    fn the_firmware_s_maker_wins_over_the_part_number() {
        let coded = module_of(Some("04CD"), "CMK16GX4M2B3200C16");
        assert_eq!(coded.maker.as_deref(), Some("G.Skill"));
        assert_eq!(coded.maker_code.as_deref(), Some("04CD"));
        assert!(!coded.maker_from_part);

        let named = module_of(Some("Kingston"), "CMK16GX4M2B3200C16");
        assert_eq!(named.maker.as_deref(), Some("Kingston"));
        assert!(!named.maker_from_part);
    }

    /// The test machine's board as a Baseboard structure names it: maker
    /// and product, and the serial number beside them left unread.
    #[test]
    fn the_board_is_named_by_its_baseboard_structure() {
        // Type 2, 0Fh bytes; strings 1 to 4: maker, product, version, serial.
        let mut formatted = vec![0u8; 0x0F];
        formatted[0] = 2;
        formatted[1] = 0x0F;
        formatted[0x04] = 1;
        formatted[0x05] = 2;
        formatted[0x06] = 3;
        formatted[0x07] = 4;
        let raw = table_of(
            &formatted,
            &[
                "ASUSTeK COMPUTER INC.",
                "P8Z77-I DELUXE",
                "Rev X.0x",
                "SERIAL",
            ],
        );
        assert_eq!(
            board(&raw),
            Some(Board {
                maker: Some("ASUSTeK COMPUTER INC.".to_owned()),
                product: Some("P8Z77-I DELUXE".to_owned()),
            })
        );
        assert!(modules(&raw).is_empty(), "no memory device in it");
        // A table with a memory device and no Baseboard names no board.
        assert_eq!(board(&table_of(&[17, 4, 0, 0], &[])), None);
    }

    /// The firmware's version from its BIOS Information structure: the
    /// string at 05h, the vendor at 04h beside it left aside.
    #[test]
    fn the_firmware_version_is_the_bios_information_s_string() {
        // Type 0, 12h bytes; strings 1 to 3: vendor, version, release date.
        let mut formatted = vec![0u8; 0x12];
        formatted[0] = 0;
        formatted[1] = 0x12;
        formatted[0x04] = 1;
        formatted[0x05] = 2;
        formatted[0x08] = 3;
        let raw = table_of(
            &formatted,
            &[
                "American Megatrends International, LLC.",
                "S5606MA.318",
                "07/01/2026",
            ],
        );
        assert_eq!(firmware_version(&raw).as_deref(), Some("S5606MA.318"));
        // No string number, no version; no structure, no version.
        formatted[0x05] = 0;
        assert_eq!(firmware_version(&table_of(&formatted, &["Vendor"])), None);
        assert_eq!(firmware_version(&table_of(&[17, 4, 0, 0], &[])), None);
    }

    #[test]
    fn a_table_that_breaks_off_ends_the_walk_without_a_panic() {
        let whole = notebook();
        for cut in [0, 3, 8, 9, 20, 40, whole.len() / 2] {
            let _ = modules(&whole[..cut]);
        }
        // A table that says it is longer than it is gives what it holds.
        let mut lying = whole.clone();
        lying[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(modules(&lying).len(), 8);
        // A structure shorter than its own header ends it.
        assert_eq!(
            modules(&[0, 3, 6, 0, 4, 0, 0, 0, 17, 2, 0, 0]),
            [] as [Module; 0]
        );
    }

    /// A Processor Information structure of a SMBIOS 3.x table, 30h long,
    /// with the processor upgrade at 19h.
    fn processor_structure(upgrade: u8) -> Vec<u8> {
        let mut formatted = vec![0u8; 0x30];
        formatted[0] = 4;
        formatted[1] = 0x30;
        formatted[0x04] = 1;
        formatted[0x19] = upgrade;
        formatted
    }

    /// ADR-0285: the socket from the upgrade byte, and from no string - the
    /// socket designation at 04h is the board's label, not the socket.
    #[test]
    fn the_processor_s_socket_is_its_upgrade_byte() {
        let socket =
            |upgrade| processor_socket(&table_of(&processor_structure(upgrade), &["CPU1"]));
        assert_eq!(socket(0x31), Some("AM4"));
        assert_eq!(socket(0x24), Some("LGA1155"));
        // Where the template's enumeration and the specification part: 3Ah
        // is BGA1392, and what follows it stands one later than there.
        assert_eq!(socket(0x39), Some("LGA2066"));
        assert_eq!(socket(0x3A), Some("BGA1392"));
        assert_eq!(socket(0x3B), Some("BGA1510"));
        assert_eq!(socket(0x3D), Some("LGA4189"));
        assert_eq!(socket(0x3E), Some("LGA1200"));
        assert_eq!(socket(0x40), Some("LGA1700"));
        assert_eq!(socket(0x41), Some("BGA1744"));
        assert_eq!(socket(0x49), Some("AM5"));
        assert_eq!(socket(0x55), Some("LGA1851"));
        // The last the table names, and the first it does not.
        assert_eq!(socket(0x57), Some("BGA2833"));
        assert_eq!(socket(0x58), None);
    }

    #[test]
    fn other_unknown_and_a_kind_of_mounting_are_no_socket() {
        let socket =
            |upgrade| processor_socket(&table_of(&processor_structure(upgrade), &["CPU1"]));
        assert_eq!(socket(0x01), None, "other");
        assert_eq!(socket(0x02), None, "unknown");
        assert_eq!(socket(0x04), None, "a ZIF socket is no name");
        assert_eq!(socket(0x06), None, "none");
        assert_eq!(socket(0xF0), None, "a value no table names");
    }

    /// A structure too short to hold the byte names nothing, and neither
    /// does a table without the structure.
    #[test]
    fn a_short_processor_structure_names_no_socket() {
        let mut short = processor_structure(0x31);
        short.truncate(0x19);
        short[1] = 0x19;
        assert_eq!(processor_socket(&table_of(&short, &["CPU1"])), None);
        assert_eq!(processor_socket(&table_of(&[17, 4, 0, 0], &[])), None);
        assert_eq!(
            processor_socket(&notebook()),
            None,
            "its dump keeps no type 4"
        );
    }

    #[test]
    fn other_and_unknown_are_no_kind_and_no_form() {
        assert_eq!(kind_of(0x01), None);
        assert_eq!(kind_of(0x02), None);
        assert_eq!(kind_of(0x16), None, "reserved");
        assert_eq!(form_of(0x01), None);
        assert_eq!(form_of(0x02), None);
    }

    /// The machine the tests run on: its table reads, and every entry it
    /// names has a place.
    #[test]
    #[cfg(windows)]
    fn this_machine_s_table_reads() {
        let modules = read().expect("the firmware's table");
        assert!(
            modules
                .iter()
                .all(|module| module.place.is_some() || module.bank.is_some())
        );
    }
}
