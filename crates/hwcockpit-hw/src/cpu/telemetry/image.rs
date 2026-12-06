// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A made-up 00:0A.0 and its BAR0, for the tests: laid out as the
//! notebook's dump shows it (seen on 2026-10-20), built from the values
//! decoded from it - not from the dump itself, which stays outside the tree.
//!
//! Three Intel DVSECs at 100h, 110h and 120h (telemetry, watcher, crash
//! log), with the telemetry's table of four entries at BAR0 `0x9000`; Meteor
//! Lake's normal region at `0x62E8` and its fixed one at `0x6000`, with the
//! temperatures, counters and crystal count of the first of the notebook's
//! two readings ([`notebook`]), or of the second, 1.034 s later
//! ([`notebook_later`]). Every other word reads `0xDEADBEEF`, as the
//! notebook's unused rows did.

use super::discovery::{self, AGGREGATOR, Discovery};
use super::{Words, capabilities};
use crate::HwError;

/// The configuration words and BAR0, word by word.
pub(crate) struct Image {
    pub(crate) config: Vec<(u16, u32)>,
    pub(crate) bar: Vec<u32>,
}

impl Image {
    pub(crate) fn config(&self, at: u16) -> u32 {
        self.config
            .iter()
            .find(|(offset, _)| *offset == at)
            .map_or(0, |(_, word)| *word)
    }

    pub(crate) fn bar(&self, at: u32) -> Result<u32, HwError> {
        let index = usize::try_from(at / 4).expect("an index");
        self.bar
            .get(index)
            .copied()
            .ok_or_else(|| HwError::Implausible(format!("{at:#x} past the image")))
    }

    pub(crate) fn put(&mut self, at: u32, word: u32) {
        let index = usize::try_from(at / 4).expect("an index");
        self.bar[index] = word;
    }

    pub(crate) fn put_u64(&mut self, at: u32, word: u64) {
        self.put(at, u32::try_from(word & 0xFFFF_FFFF).expect("low"));
        self.put(at + 4, u32::try_from(word >> 32).expect("high"));
    }

    /// Sets the configuration word at `at`.
    pub(crate) fn set_config(&mut self, at: u16, word: u32) {
        self.config.retain(|(offset, _)| *offset != at);
        self.config.push((at, word));
    }
}

impl Words for Image {
    fn word(&self, offset: u32) -> Result<u32, HwError> {
        self.bar(offset)
    }
}

/// A DVSEC at `at`: the capability header pointing to `next`, Intel's
/// vendor header of length 10h, the discovery word and the table word.
fn dvsec(at: u16, next: u16, id: u16, entries: u8, table: u32) -> Vec<(u16, u32)> {
    vec![
        (at, (u32::from(next) << 20) | (1 << 16) | 0x0023),
        (at + 4, (0x10 << 20) | (1 << 16) | 0x8086),
        (
            at + 8,
            (4 << 24) | (u32::from(entries) << 16) | u32::from(id),
        ),
        (at + 0xC, table),
    ]
}

/// An entry's first DWORD: access type, telemetry type, version 0, record
/// count, record size nought - as the notebook's read.
pub(crate) fn header(access: u32, kind: u32, records: u32) -> u32 {
    (records << 12) | (kind << 4) | access
}

/// Where Meteor Lake's two regions lie in the notebook's BAR0.
pub(crate) const NORMAL: u32 = 0x62E8;
pub(crate) const FIXED: u32 = 0x6000;

/// One of the notebook's readings, as decoded from its dump.
pub(crate) struct Reading {
    /// PCH, DRAM, system agent, IPU, display, VPU, media, in °C.
    pub(crate) soc: [u8; 7],
    /// The graphics die's minimum and maximum, in °C.
    pub(crate) graphics: [u8; 2],
    pub(crate) package: u64,
    pub(crate) ia: u64,
    pub(crate) gt: u64,
    pub(crate) io_read: u64,
    pub(crate) io_write: u64,
    pub(crate) memory_write: u64,
    pub(crate) memory_read: u64,
    pub(crate) crystal: u64,
}

/// The first reading.
pub(crate) const FIRST: Reading = Reading {
    soc: [59, 62, 62, 60, 60, 60, 60],
    graphics: [55, 58],
    package: 0x7579_506D,
    ia: 0x9D6D_1F5A,
    gt: 0x03D9_BECF,
    io_read: 0x4FF_3904_D062,
    io_write: 0x1A0_6C78_E034,
    memory_write: 0x396_AC3E_53A0,
    memory_read: 0x1877_F48B_AF68,
    crystal: 0x150_A305_37E1,
};

/// The second, 1.034 s later: each counter moved as far as the notebook's
/// did - the package by 375 304 counts, the IA regulator by 278 057, the GT
/// regulator by 1 145, the memory read by 431 766 746 steps (first reckoned
/// at 32 bytes; the table counts 16 on Meteor Lake), the write by
/// 30 890 436, the I/O by 135 573 788 and 53 491 498 bytes, the crystal by
/// 39 701 424.
pub(crate) const SECOND: Reading = Reading {
    soc: [58, 62, 62, 60, 60, 60, 60],
    graphics: [55, 57],
    package: 0x7579_506D + 375_304,
    ia: 0x9D6D_1F5A + 278_057,
    gt: 0x03D9_BECF + 1_145,
    io_read: 0x4FF_3904_D062 + 135_573_788,
    io_write: 0x1A0_6C78_E034 + 53_491_498,
    memory_write: 0x396_AC3E_53A0 + 30_890_436,
    memory_read: 0x1877_F48B_AF68 + 431_766_746,
    crystal: 0x150_A305_37E1 + 39_701_424,
};

/// The notebook's device with `reading` in its regions.
pub(crate) fn with(reading: &Reading) -> Image {
    let mut config = Vec::new();
    config.extend(dvsec(0x100, 0x110, AGGREGATOR, 4, 0x9000));
    config.extend(dvsec(0x110, 0x120, 0x3, 2, 0x9050));
    config.extend(dvsec(0x120, 0x000, 0x4, 6, 0x1F70));
    let mut image = Image {
        config,
        bar: vec![0xDEAD_BEEF; 0x1_0000 / 4],
    };
    for (index, (guid, offset, kind, records)) in [
        (0x1306_70B2_u32, NORMAL, 0, 838),
        (0x1A06_7002, 0x1_60C8, 0, 304),
        (0x1306_71B2, FIXED, 2, 149),
        (0x1A06_7102, 0x1_6000, 2, 33),
    ]
    .into_iter()
    .enumerate()
    {
        let at = 0x9000 + u32::try_from(index).expect("small") * 16;
        image.put(at, header(2, kind, records));
        image.put(at + 4, guid);
        image.put(at + 8, offset);
        image.put(at + 12, 0);
    }
    image.put_u64(FIXED + 8, reading.crystal);
    let soc = reading
        .soc
        .iter()
        .enumerate()
        .fold(0u64, |word, (index, celsius)| {
            word | (u64::from(*celsius) << (8 * index))
        });
    image.put_u64(NORMAL + 19 * 8, soc);
    image.put_u64(
        NORMAL + 20 * 8,
        u64::from(reading.graphics[0]) | (u64::from(reading.graphics[1]) << 8),
    );
    image.put_u64(NORMAL + 194 * 8, reading.package);
    image.put_u64(NORMAL + 195 * 8, reading.ia);
    image.put_u64(NORMAL + 196 * 8, reading.gt);
    image.put_u64(NORMAL + 209 * 8, reading.io_read);
    image.put_u64(NORMAL + 210 * 8, reading.io_write);
    image.put_u64(NORMAL + 251 * 8, reading.memory_write);
    image.put_u64(NORMAL + 252 * 8, reading.memory_read);
    image
}

/// The notebook at its first reading.
pub(crate) fn notebook() -> Image {
    with(&FIRST)
}

/// The notebook at its second reading.
pub(crate) fn notebook_later() -> Image {
    with(&SECOND)
}

/// The discovery of `image`, the module's window being 64 KiB.
pub(crate) fn discovered(image: &Image) -> Discovery {
    let chain = capabilities(|at| Ok(image.config(at))).expect("a chain");
    discovery::discover(
        &chain,
        |at| Ok(image.config(at)),
        |at| image.bar(at),
        0x1_0000,
    )
    .expect("walked")
}
