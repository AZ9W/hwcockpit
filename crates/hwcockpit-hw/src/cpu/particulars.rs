// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What the processor is, as far as the machine itself says it (ADR-0285).
//!
//! Looked up once and never a reading: the stepping, how many threads the
//! cores have together, the caches, and the instruction sets. Nothing here
//! needs the driver or a right, and nothing is taken from a table of
//! models - a particular the machine does not say is absent (ADR-0285).
//!
//! # Where the facts come from
//!
//! - **The stepping** is bits 0 to 3 of `CPUID.01H:EAX`, beside the family
//!   and model [`super::Processor`] takes from the same word. The template
//!   reads the same bits (`LibreHardwareMonitorLib/Hardware/Cpu/CpuId.cs`,
//!   line 151: `Stepping = Data[1, 0] & 0x0F`).
//! - **The threads** are the bits of the masks in the records `cores.rs`
//!   already walks.
//! - **The caches** are Windows' own (ADR-0285):
//!   `GetLogicalProcessorInformationEx` with `RelationCache` returns one
//!   record per cache, a `CACHE_RELATIONSHIP` with its level, associativity,
//!   size and kind (Microsoft Learn, "CACHE_RELATIONSHIP structure"). Alike
//!   records are counted: twelve first-level data caches of 32 KiB are one
//!   entry with the count twelve. The template takes the caches from the
//!   firmware's table instead, which gives one total per level.
//! - **The instruction sets** are feature bits of CPUID, each named where it
//!   is tested ([`instruction_sets`]). The template lists none; the bits are
//!   those of the vendors' descriptions of the instruction (Intel 64 and
//!   IA-32 Architectures Software Developer's Manual, volume 2A, "CPUID";
//!   AMD64 Architecture Programmer's Manual, volume 3, appendix E). They say
//!   what the processor implements, not what the operating system has
//!   switched on. The virtualisation extensions are not among them (decided
//!   on 2026-11-28): under a hypervisor, which Windows runs under wherever
//!   one of its features needs one, their bits are not passed on to a
//!   program, and the list would say a processor lacks what it has.
//!
//! The socket is not here: the firmware names it
//! (`memory::firmware::processor_socket`).

use windows::Win32::System::SystemInformation::RelationCache;

use super::cores;

/// What a cache holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CacheKind {
    /// Data alone.
    Data,
    /// Instructions alone.
    Instruction,
    /// Both.
    Unified,
    /// Decoded instructions.
    Trace,
}

impl CacheKind {
    /// The language-neutral code: `data`, `instruction`, `unified`, `trace`.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Data => "data",
            Self::Instruction => "instruction",
            Self::Unified => "unified",
            Self::Trace => "trace",
        }
    }
}

/// How many ways a cache has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Ways {
    /// Windows says nought: not told.
    Unknown,
    /// So many.
    Count(u8),
    /// Fully associative (`CACHE_FULLY_ASSOCIATIVE`, FFh).
    Full,
}

/// The caches of one level, kind, size and associativity, counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Cache {
    /// The level, from one.
    pub level: u8,
    /// What it holds.
    pub kind: CacheKind,
    /// The size of one such cache in bytes.
    pub bytes: u32,
    /// Its associativity.
    pub ways: Ways,
    /// How many of them the machine has.
    pub count: u32,
}

/// The particulars of the processor this program runs on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Particulars {
    /// The stepping, `CPUID.01H:EAX` bits 0 to 3.
    pub stepping: u32,
    /// How many threads its cores have together; `None` where the topology
    /// could not be read.
    pub threads: Option<u32>,
    /// Its caches, by level and then kind; empty where Windows names none.
    pub caches: Vec<Cache>,
    /// The instruction sets it implements, as language-neutral codes in the
    /// order of [`instruction_sets`].
    pub instruction_sets: Vec<&'static str>,
}

impl Particulars {
    /// Reads them: CPUID and two calls to Windows.
    #[must_use]
    pub fn this_one() -> Self {
        let leaf = |number: u32| -> [u32; 4] {
            let result = super::cpuid(number);
            [result.0, result.1, result.2, result.3]
        };
        let one = leaf(1);
        let seven = (leaf(0)[0] >= 7).then(|| leaf(7));
        let extended = (leaf(0x8000_0000)[0] >= 0x8000_0001).then(|| leaf(0x8000_0001));
        let all = cores::all();
        Self {
            stepping: stepping_of(one[0]),
            threads: (!all.is_empty()).then(|| all.iter().map(cores::Core::thread_count).sum()),
            caches: cores::topology(RelationCache)
                .map(|buffer| caches_of(&buffer))
                .unwrap_or_default(),
            instruction_sets: instruction_sets(one, seven, extended),
        }
    }
}

/// The stepping in the signature `CPUID.01H:EAX`: its lowest four bits.
#[must_use]
pub const fn stepping_of(signature: u32) -> u32 {
    signature & 0xF
}

/// The instruction sets the feature words name, as language-neutral codes.
///
/// `one` is leaf 1, `seven` leaf 7 sub-leaf 0 and `extended` leaf
/// 8000_0001h, each as EAX, EBX, ECX, EDX; the two that a processor may
/// lack are `None` where it lacks them. In a fixed order, oldest first, so
/// that two processors' lists read alike.
#[must_use]
pub fn instruction_sets(
    one: [u32; 4],
    seven: Option<[u32; 4]>,
    extended: Option<[u32; 4]>,
) -> Vec<&'static str> {
    const EBX: usize = 1;
    const ECX: usize = 2;
    const EDX: usize = 3;
    let bit = |word: u32, bit: u32| word & (1 << bit) != 0;
    let seven = seven.unwrap_or_default();
    let extended = extended.unwrap_or_default();
    [
        // CPUID.01H:EDX bit 23, 25, 26.
        ("mmx", bit(one[EDX], 23)),
        ("sse", bit(one[EDX], 25)),
        ("sse2", bit(one[EDX], 26)),
        // CPUID.01H:ECX bit 0, 9, 19, 20.
        ("sse3", bit(one[ECX], 0)),
        ("ssse3", bit(one[ECX], 9)),
        ("sse4_1", bit(one[ECX], 19)),
        ("sse4_2", bit(one[ECX], 20)),
        // CPUID.8000_0001H:ECX bit 6 (AMD).
        ("sse4a", bit(extended[ECX], 6)),
        // CPUID.8000_0001H:EDX bit 29: long mode.
        ("x86_64", bit(extended[EDX], 29)),
        // CPUID.01H:ECX bit 25, 28, 12.
        ("aes", bit(one[ECX], 25)),
        ("avx", bit(one[ECX], 28)),
        // CPUID.(EAX=07H,ECX=0):EBX bit 5, 16.
        ("avx2", bit(seven[EBX], 5)),
        ("avx512f", bit(seven[EBX], 16)),
        ("fma3", bit(one[ECX], 12)),
        // CPUID.(EAX=07H,ECX=0):EBX bit 29.
        ("sha", bit(seven[EBX], 29)),
    ]
    .into_iter()
    .filter_map(|(slug, has)| has.then_some(slug))
    .collect()
}

/// Where the fields of a `CACHE_RELATIONSHIP` lie in its record, after the
/// record's relationship and size (two `u32`): level, associativity, line
/// size (`u16`), cache size (`u32`), type (`u32`). Held to the structure's
/// own layout by a test.
const RECORD_HEAD: usize = 8;
const LEVEL_AT: usize = RECORD_HEAD;
const WAYS_AT: usize = RECORD_HEAD + 1;
const SIZE_AT: usize = RECORD_HEAD + 4;
const KIND_AT: usize = RECORD_HEAD + 8;
/// The shortest record that holds them all.
const RECORD_LEAST: usize = KIND_AT + 4;

/// The caches in the answer Windows gave for `RelationCache`: alike records
/// counted, by level and then kind.
///
/// A record that is too short for its fields, of a level of nought or of a
/// kind this does not know is left out; a buffer that stops in the middle
/// ends the walk with what was read.
#[must_use]
pub fn caches_of(buffer: &[u8]) -> Vec<Cache> {
    let mut found: Vec<Cache> = Vec::new();
    let mut at = 0usize;
    while at + RECORD_HEAD <= buffer.len() {
        let relationship = cores::u32_at(buffer, at);
        let size = cores::u32_at(buffer, at + 4) as usize;
        if size == 0 || at + size > buffer.len() {
            break;
        }
        if relationship == RelationCache.0 as u32 && size >= RECORD_LEAST {
            let level = buffer.get(at + LEVEL_AT).copied().unwrap_or(0);
            let ways = match buffer.get(at + WAYS_AT).copied().unwrap_or(0) {
                0 => Ways::Unknown,
                0xFF => Ways::Full,
                count => Ways::Count(count),
            };
            // PROCESSOR_CACHE_TYPE: unified 0, instruction 1, data 2, trace 3.
            let kind = match cores::u32_at(buffer, at + KIND_AT) {
                0 => Some(CacheKind::Unified),
                1 => Some(CacheKind::Instruction),
                2 => Some(CacheKind::Data),
                3 => Some(CacheKind::Trace),
                _ => None,
            };
            let bytes = cores::u32_at(buffer, at + SIZE_AT);
            if let (Some(kind), true) = (kind, level != 0) {
                let alike = found.iter_mut().find(|cache| {
                    cache.level == level
                        && cache.kind == kind
                        && cache.bytes == bytes
                        && cache.ways == ways
                });
                match alike {
                    Some(cache) => cache.count += 1,
                    None => found.push(Cache {
                        level,
                        kind,
                        bytes,
                        ways,
                        count: 1,
                    }),
                }
            }
        }
        at += size;
    }
    found.sort_unstable();
    found
}

#[cfg(test)]
mod tests {
    use std::mem::offset_of;

    use windows::Win32::System::SystemInformation::{
        CACHE_RELATIONSHIP, CacheData, CacheInstruction, CacheTrace, CacheUnified,
    };

    use super::*;

    /// One `CACHE_RELATIONSHIP` record with one group, as Windows writes it:
    /// relationship, size, level, associativity, line size, cache size,
    /// type, eighteen reserved bytes, the group count and a `GROUP_AFFINITY`.
    fn record(level: u8, ways: u8, bytes: u32, kind: u32) -> Vec<u8> {
        let mut record = Vec::new();
        record.extend_from_slice(&(RelationCache.0 as u32).to_le_bytes());
        record.extend_from_slice(&56u32.to_le_bytes());
        record.push(level);
        record.push(ways);
        record.extend_from_slice(&64u16.to_le_bytes());
        record.extend_from_slice(&bytes.to_le_bytes());
        record.extend_from_slice(&kind.to_le_bytes());
        record.extend_from_slice(&[0u8; 18]);
        record.extend_from_slice(&1u16.to_le_bytes());
        record.extend_from_slice(&[0u8; 16]);
        assert_eq!(record.len(), 56, "the record must say its own length");
        record
    }

    /// The offsets this file reads at are the structure's own, and the kinds
    /// the numbers Windows gives them.
    #[test]
    fn the_fields_are_read_where_the_structure_has_them() {
        assert_eq!(
            LEVEL_AT,
            RECORD_HEAD + offset_of!(CACHE_RELATIONSHIP, Level)
        );
        assert_eq!(
            WAYS_AT,
            RECORD_HEAD + offset_of!(CACHE_RELATIONSHIP, Associativity)
        );
        assert_eq!(
            SIZE_AT,
            RECORD_HEAD + offset_of!(CACHE_RELATIONSHIP, CacheSize)
        );
        assert_eq!(KIND_AT, RECORD_HEAD + offset_of!(CACHE_RELATIONSHIP, Type));
        assert_eq!(
            (
                CacheUnified.0,
                CacheInstruction.0,
                CacheData.0,
                CacheTrace.0
            ),
            (0, 1, 2, 3)
        );
    }

    /// A processor of twelve cores in four groups of three: twelve caches of
    /// each kind at the first level, twelve at the second, four at the third.
    #[test]
    fn alike_caches_are_counted_and_stand_by_level_and_kind() {
        let mut buffer = Vec::new();
        for _ in 0..4 {
            buffer.extend(record(3, 16, 16 << 20, 0));
        }
        for _ in 0..12 {
            buffer.extend(record(1, 8, 32 << 10, 1));
            buffer.extend(record(2, 8, 512 << 10, 0));
            buffer.extend(record(1, 8, 32 << 10, 2));
        }
        let cache = |level, kind, bytes, ways, count| Cache {
            level,
            kind,
            bytes,
            ways: Ways::Count(ways),
            count,
        };
        assert_eq!(
            caches_of(&buffer),
            [
                cache(1, CacheKind::Data, 32 << 10, 8, 12),
                cache(1, CacheKind::Instruction, 32 << 10, 8, 12),
                cache(2, CacheKind::Unified, 512 << 10, 8, 12),
                cache(3, CacheKind::Unified, 16 << 20, 16, 4),
            ]
        );
    }

    /// Cores of two sizes, as a processor with ranked cores has: two entries
    /// of one level and kind, not one with a made-up size.
    #[test]
    fn caches_of_two_sizes_stay_two_entries() {
        let mut buffer = record(1, 12, 48 << 10, 2);
        buffer.extend(record(1, 8, 32 << 10, 2));
        buffer.extend(record(1, 8, 32 << 10, 2));
        let found = caches_of(&buffer);
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!((found[0].bytes, found[0].count), (32 << 10, 2));
        assert_eq!((found[1].bytes, found[1].count), (48 << 10, 1));
    }

    #[test]
    fn the_associativity_says_unknown_a_count_or_full() {
        let mut buffer = record(1, 0, 1024, 2);
        buffer.extend(record(2, 0xFF, 2048, 0));
        let found = caches_of(&buffer);
        assert_eq!(found[0].ways, Ways::Unknown);
        assert_eq!(found[1].ways, Ways::Full);
    }

    /// A record of another relation, one too short, one of an unknown kind
    /// and one cut off are no cache.
    #[test]
    fn what_is_not_a_whole_cache_record_is_left_out() {
        let mut other = record(1, 8, 1024, 2);
        other[0..4].copy_from_slice(&0u32.to_le_bytes());
        let mut short = record(1, 8, 1024, 2);
        short[4..8].copy_from_slice(&16u32.to_le_bytes());
        short.truncate(16);
        let strange = record(1, 8, 1024, 9);
        let nought = record(0, 8, 1024, 2);
        let whole = record(2, 4, 4096, 0);

        let mut buffer = other;
        buffer.extend(short);
        buffer.extend(strange);
        buffer.extend(nought);
        buffer.extend(&whole);
        buffer.extend(&whole[..40]);
        let found = caches_of(&buffer);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!((found[0].level, found[0].count), (2, 1));
    }

    #[test]
    fn the_stepping_is_the_signatures_lowest_four_bits() {
        // Family 17h model 71h stepping 0, and family 6 model AAh stepping 4.
        assert_eq!(stepping_of(0x0087_0F10), 0);
        assert_eq!(stepping_of(0x000A_06A4), 4);
    }

    /// The virtualisation extensions' bits name nothing: `CPUID.01H:ECX` bit
    /// 5 and `CPUID.8000_0001H:ECX` bit 2 are left out, since a hypervisor
    /// hides them.
    #[test]
    fn the_virtualisation_extensions_are_not_listed() {
        let found = instruction_sets([0, 0, 1 << 5, 0], Some([0; 4]), Some([0, 0, 1 << 2, 0]));
        assert_eq!(found, [] as [&str; 0]);
    }

    /// Each instruction set from its own bit, and from no other.
    #[test]
    fn each_instruction_set_is_named_by_its_own_bit() {
        let none = instruction_sets([0; 4], Some([0; 4]), Some([0; 4]));
        assert!(none.is_empty(), "{none:?}");

        let cases: [(&str, usize, usize, u32); 15] = [
            ("mmx", 0, 3, 23),
            ("sse", 0, 3, 25),
            ("sse2", 0, 3, 26),
            ("sse3", 0, 2, 0),
            ("ssse3", 0, 2, 9),
            ("sse4_1", 0, 2, 19),
            ("sse4_2", 0, 2, 20),
            ("sse4a", 2, 2, 6),
            ("x86_64", 2, 3, 29),
            ("aes", 0, 2, 25),
            ("avx", 0, 2, 28),
            ("avx2", 1, 1, 5),
            ("avx512f", 1, 1, 16),
            ("fma3", 0, 2, 12),
            ("sha", 1, 1, 29),
        ];
        for (slug, leaf, register, bit) in cases {
            let mut leaves = [[0u32; 4]; 3];
            leaves[leaf][register] = 1 << bit;
            assert_eq!(
                instruction_sets(leaves[0], Some(leaves[1]), Some(leaves[2])),
                [slug],
                "{slug}"
            );
        }
    }

    /// A processor without leaf 7 or the extended leaf has none of theirs.
    #[test]
    fn a_missing_leaf_names_nothing() {
        let found = instruction_sets([0, 0, 1, 1 << 25], None, None);
        assert_eq!(found, ["sse", "sse3"]);
    }

    /// This machine: a 64-bit processor with SSE2, threads no fewer than
    /// cores, and a first-level cache.
    #[test]
    fn this_machine_says_its_particulars() {
        let found = Particulars::this_one();
        assert!(found.instruction_sets.contains(&"sse2"), "{found:?}");
        assert!(found.instruction_sets.contains(&"x86_64"), "{found:?}");
        assert!(found.threads.is_some_and(|threads| threads >= 1));
        assert!(
            found.caches.iter().any(|cache| cache.level == 1),
            "{found:?}"
        );
    }
}
