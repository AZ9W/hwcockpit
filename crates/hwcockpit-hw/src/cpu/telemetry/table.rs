// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Facts taken from Intel's PMT repository (https://github.com/intel/Intel-PMT,
// Apache-2.0), commit 38dcf4fb465fd22d5f1de757b03dcf447553660d, read on
// 2026-10-20: per GUID where a sample sits - its container, its bits - and
// what its datatype counts in. No description text is taken. The files and
// lines are at each row.
//
//! Where the samples ADR-0184 takes lie in each telemetry region Intel
//! describes, keyed on the GUID the region reports (never on the
//! processor's model).
//!
//! # How a row is read off Intel's XML
//!
//! An aggregator's `*_aggregator.xml` lists its samples in containers of 64
//! bits, `TELEM:SampleGroup` with a `sampleID` counted from nought; container
//! `n` lies `8 * n` bytes into the region. Each sample names its bits in the
//! container (`TELC:lsb`, `TELC:msb`) and a datatype, defined in the set's
//! `*_common.xml`. A row here is that: the byte offset of the container, the
//! two bit positions, the datatype, and the line of `<TELC:sample` in the
//! file named by the layout.
//!
//! # Which samples
//!
//! The decided quantities of ADR-0184, where the
//! GUID's description has them: the temperatures of the PCH, the DRAM, the
//! system agent, the IPU, the display engine, the VPU and the media engine,
//! the graphics die's minimum and maximum; the energy of the package and of
//! the IA and GT regulators; the memory's total read and write bandwidth,
//! and the I/O's. And per pair of regions the crystal clock count `XTAL` of
//! the fixed one, as a heartbeat. Nothing else: no residency, no limit, no
//! ratio.
//!
//! # The units, as ADR-0184 decided them
//!
//! - **Temperatures:** `ttemperature`, format `S8.7.0` - a signed byte in
//!   degrees Celsius ([`Datatype::Temperature`]).
//! - **The package's energy** in the unit of `MSR_RAPL_POWER_UNIT`, whatever
//!   the description's transform says ([`Datatype::PackageEnergy`]): on
//!   Meteor Lake that transform (1/1048576 J) does not fit the notebook's
//!   counter, which moves as the MSR's does.
//! - **The regulators' energy** in 1/16384 J a count on every platform
//!   ([`Datatype::RegulatorEnergy16384`]): where the datatype says joules,
//!   its transform divides by 16384; on Meteor Lake the datatype names 10 nJ
//!   (`mtl_common.xml`, lines 210-216), which made the notebook's IA
//!   regulator 2.7 mW beside a package of 22 W - in 1/16384 J the same counts
//!   are 16.4 W. Decided on 2026-10-20, under ADR-0184's clause that the
//!   regulators follow Intel's unit "until a load step ... says otherwise"
//!   (`docs/03-hardware/cpu.md`, section "The processor's telemetry").
//! - **Bandwidth:** `tbw_32B` counts 32 bytes a step, `tbw_B` one byte
//!   ([`Datatype::Bytes32`], [`Datatype::Bytes`]) - but Meteor Lake's memory
//!   bandwidth counts 16 bytes a step ([`Datatype::Bytes16`]): at 32 the
//!   notebook's load run read more than its memory can carry. Decided on
//!   2026-10-20 (`docs/03-hardware/cpu.md`, section "The processor's
//!   telemetry", "The load run";
//!   `docs/03-hardware/register-dumps/load-core-ultra-7-155h-2026-10-20.txt`).
//!
//! # What is unproven
//!
//! ADR-0184 marks every energy and bandwidth "from tables" until a record
//! shows it right, and every temperature of a GUID that rests on its
//! description alone ([`Layout::unproven`]). The temperatures of the two
//! Meteor Lake regions were laid over the notebook's readings
//! ([`Layout::measured`]); its three energies were set beside the
//! processor's own energy counters in the load run and matched them
//! ([`Layout::proven`]). Its memory bandwidth stays unproven until a second
//! machine confirms the 16 bytes, its I/O bandwidth was not judged, and
//! every other GUID rests on its description alone.

/// The commit of Intel's repository the table was read at.
pub const COMMIT: &str = "38dcf4fb465fd22d5f1de757b03dcf447553660d";

/// What a sample measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Quantity {
    /// `PCH_TEMP`.
    PchTemperature,
    /// `DRAM_TEMP`.
    DramTemperature,
    /// `SA_TEMP`: the system agent.
    SystemAgentTemperature,
    /// `IPU_TEMP`: the image processing unit (the camera's).
    IpuTemperature,
    /// `DE_TEMP`: the display engine.
    DisplayTemperature,
    /// `VPU_TEMP`: the neural processing unit.
    VpuTemperature,
    /// `Media_TEMP`: the media engine.
    MediaTemperature,
    /// The graphics die's coolest point: `GCD_MIN` on Meteor Lake, `GT_MIN`
    /// later.
    GraphicsMinimum,
    /// The graphics die's hottest point: `GCD_MAX`, `GT_MAX`.
    GraphicsMaximum,
    /// `PACKAGE_ENERGY`.
    PackageEnergy,
    /// `VCCIA_ENERGY`: the cores' regulator.
    IaEnergy,
    /// `VCCGT_ENERGY`: the graphics' regulator.
    GtEnergy,
    /// `TOTAL_READ_BANDWIDTH`: the memory's.
    MemoryRead,
    /// `TOTAL_WRITE_BANDWIDTH`.
    MemoryWrite,
    /// `IO_TOTAL_READ_BANDWIDTH`.
    IoRead,
    /// `IO_TOTAL_WRITE_BANDWIDTH`.
    IoWrite,
    /// `XTAL`: the crystal clock's count, the heartbeat of a pair of regions.
    Crystal,
}

/// What a quantity becomes as a reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Measure {
    /// Degrees Celsius.
    Temperature,
    /// Watts, from an energy counter's difference over time.
    Power,
    /// Bytes a second, from a byte counter's difference over time.
    Throughput,
    /// No reading: the heartbeat.
    Heartbeat,
}

impl Quantity {
    /// Every quantity read as a sensor, in the order they are offered.
    pub const SENSORS: [Self; 16] = [
        Self::PchTemperature,
        Self::SystemAgentTemperature,
        Self::IpuTemperature,
        Self::DisplayTemperature,
        Self::VpuTemperature,
        Self::MediaTemperature,
        Self::DramTemperature,
        Self::GraphicsMinimum,
        Self::GraphicsMaximum,
        Self::PackageEnergy,
        Self::IaEnergy,
        Self::GtEnergy,
        Self::MemoryRead,
        Self::MemoryWrite,
        Self::IoRead,
        Self::IoWrite,
    ];

    /// What it becomes as a reading.
    #[must_use]
    pub fn measure(self) -> Measure {
        match self {
            Self::PchTemperature
            | Self::DramTemperature
            | Self::SystemAgentTemperature
            | Self::IpuTemperature
            | Self::DisplayTemperature
            | Self::VpuTemperature
            | Self::MediaTemperature
            | Self::GraphicsMinimum
            | Self::GraphicsMaximum => Measure::Temperature,
            Self::PackageEnergy | Self::IaEnergy | Self::GtEnergy => Measure::Power,
            Self::MemoryRead | Self::MemoryWrite | Self::IoRead | Self::IoWrite => {
                Measure::Throughput
            }
            Self::Crystal => Measure::Heartbeat,
        }
    }

    /// A language-neutral slug, for the log and `system.info`.
    #[must_use]
    pub fn slug(self) -> &'static str {
        match self {
            Self::PchTemperature => "pch",
            Self::DramTemperature => "dram",
            Self::SystemAgentTemperature => "system_agent",
            Self::IpuTemperature => "ipu",
            Self::DisplayTemperature => "display",
            Self::VpuTemperature => "vpu",
            Self::MediaTemperature => "media",
            Self::GraphicsMinimum => "graphics_min",
            Self::GraphicsMaximum => "graphics_max",
            Self::PackageEnergy => "package_power",
            Self::IaEnergy => "ia_power",
            Self::GtEnergy => "gt_power",
            Self::MemoryRead => "memory_read",
            Self::MemoryWrite => "memory_write",
            Self::IoRead => "io_read",
            Self::IoWrite => "io_write",
            Self::Crystal => "crystal",
        }
    }
}

/// What a sample's bits count in: the datatype of Intel's description, with
/// the unit ADR-0184 decided for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Datatype {
    /// `ttemperature`, format `S8.7.0`: a signed byte, degrees Celsius.
    Temperature,
    /// `tenergy_J` of `PACKAGE_ENERGY`: counted in the unit of
    /// `MSR_RAPL_POWER_UNIT` (ADR-0184), which the caller supplies.
    PackageEnergy,
    /// `tvr_energy` where its datatype names joules and its transform
    /// divides by 16384: 1/16384 J a count.
    RegulatorEnergy16384,
    /// `tbw_32B`: 32 bytes a count.
    Bytes32,
    /// `tbw_32B` where a record showed it counting 16 bytes, not the 32 its
    /// name says: Meteor Lake's memory bandwidth (decided on 2026-10-20).
    Bytes16,
    /// `tbw_B`: a byte a count.
    Bytes,
    /// `txtal_time` or `tgeneric_counter` of `XTAL`: a count, read only to
    /// see that it moves.
    Count,
}

impl Datatype {
    /// Joules or bytes a count, for a counter whose unit is fixed; `None`
    /// for a temperature, a heartbeat and the package's energy, whose unit
    /// comes from the processor.
    #[must_use]
    pub fn per_count(self) -> Option<f64> {
        match self {
            Self::RegulatorEnergy16384 => Some(1.0 / 16384.0),
            Self::Bytes32 => Some(32.0),
            Self::Bytes16 => Some(16.0),
            Self::Bytes => Some(1.0),
            Self::Temperature | Self::PackageEnergy | Self::Count => None,
        }
    }
}

/// One sample of a region.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sample {
    /// What it measures.
    pub quantity: Quantity,
    /// The byte offset of its 64-bit container in the region: eight times
    /// the container's `sampleID`.
    pub offset: u16,
    /// Its lowest bit in the container.
    pub lsb: u8,
    /// Its highest bit in the container.
    pub msb: u8,
    /// What its bits count in.
    pub datatype: Datatype,
    /// The line of its `<TELC:sample` in the layout's file.
    pub line: u32,
}

impl Sample {
    /// Its value out of the 64-bit container `word`.
    #[must_use]
    pub fn bits(&self, word: u64) -> u64 {
        let width = u32::from(self.msb.saturating_sub(self.lsb)) + 1;
        let shifted = word >> self.lsb.min(63);
        if width >= 64 {
            shifted
        } else {
            shifted & ((1u64 << width) - 1)
        }
    }

    /// How many bits it has.
    #[must_use]
    pub fn width(&self) -> u32 {
        u32::from(self.msb.saturating_sub(self.lsb)) + 1
    }
}

/// One region Intel describes, by its GUID.
#[derive(Debug, PartialEq, Eq)]
pub struct Layout {
    /// The GUID its discovery entry reports.
    pub guid: u32,
    /// Its size in bytes, as Intel's index `xml/pmt.xml` gives it
    /// (`<mapping guid=… size=…>`): where its end lies.
    pub bytes: u32,
    /// The line of that `<mapping` in `xml/pmt.xml`.
    pub index_line: u32,
    /// The file its samples are read from, under `xml/`.
    pub file: &'static str,
    /// Whether its temperatures were laid over a reading of real hardware:
    /// the two Meteor Lake regions, on the notebook (ADR-0184). Every other
    /// is from Intel's description alone - "from tables".
    pub measured: bool,
    /// The counters a record of real hardware showed in the unit the table
    /// gives them, each against a counter of known unit: Meteor Lake's three
    /// energies, beside the processor's own energy counters in the
    /// notebook's load run. Every counter not here is unproven.
    pub proven: &'static [Quantity],
    /// The samples in scope.
    pub samples: &'static [Sample],
}

impl Layout {
    /// Whether a reading of `quantity` from this region is marked "from
    /// tables" (ADR-0184): a temperature where the region was not laid over
    /// a reading, an energy or a bandwidth where no record proved it.
    #[must_use]
    pub fn unproven(&self, quantity: Quantity) -> bool {
        match quantity.measure() {
            Measure::Temperature | Measure::Heartbeat => !self.measured,
            Measure::Power | Measure::Throughput => !self.proven.contains(&quantity),
        }
    }
}

/// A processor's pair of regions: the "normal" one with the samples, and
/// the "fixed" one whose crystal count is their heartbeat (ADR-0184).
#[derive(Debug, PartialEq, Eq)]
pub struct Family {
    /// A language-neutral slug: `meteor_lake`, …
    pub slug: &'static str,
    /// The region with the samples.
    pub normal: &'static Layout,
    /// The region with the crystal count.
    pub fixed: &'static Layout,
}

const fn sample(
    quantity: Quantity,
    container: u16,
    (lsb, msb): (u8, u8),
    datatype: Datatype,
    line: u32,
) -> Sample {
    Sample {
        quantity,
        offset: container * 8,
        lsb,
        msb,
        datatype,
        line,
    }
}

use Datatype::{Bytes, Bytes16, Bytes32, Count, PackageEnergy, RegulatorEnergy16384, Temperature};
use Quantity as Q;

/// Meteor Lake, Punit, normal telemetry: `xml/MTL/0/mtl_aggregator.xml`.
pub const MTL_NORMAL: Layout = Layout {
    guid: 0x1306_70B2,
    bytes: 3336,
    index_line: 160,
    file: "MTL/0/mtl_aggregator.xml",
    measured: true,
    // The notebook's load run: the package's power equals MSR 0x611's, the
    // regulators' PP0's (0x639) and PP1's (0x641), in every phase
    // (`docs/03-hardware/register-dumps/load-core-ultra-7-155h-2026-10-20.txt`).
    proven: &[Q::PackageEnergy, Q::IaEnergy, Q::GtEnergy],
    samples: &[
        // Container 19, `SOC_TEMPERATURES`.
        sample(Q::PchTemperature, 19, (0, 7), Temperature, 736),
        sample(Q::DramTemperature, 19, (8, 15), Temperature, 744),
        sample(Q::SystemAgentTemperature, 19, (16, 23), Temperature, 752),
        sample(Q::IpuTemperature, 19, (24, 31), Temperature, 760),
        sample(Q::DisplayTemperature, 19, (32, 39), Temperature, 768),
        sample(Q::VpuTemperature, 19, (40, 47), Temperature, 776),
        sample(Q::MediaTemperature, 19, (48, 55), Temperature, 784),
        // Container 20, `DIELET_TEMPERATURES`: the graphics compute die. The
        // ADM die's two (bits 31:16) read nought - Meteor Lake has none.
        sample(Q::GraphicsMinimum, 20, (0, 7), Temperature, 804),
        sample(Q::GraphicsMaximum, 20, (8, 15), Temperature, 812),
        sample(Q::PackageEnergy, 194, (0, 63), PackageEnergy, 3092),
        sample(Q::IaEnergy, 195, (0, 63), RegulatorEnergy16384, 3104),
        sample(Q::GtEnergy, 196, (0, 63), RegulatorEnergy16384, 3116),
        sample(Q::IoRead, 209, (0, 63), Bytes, 3272),
        sample(Q::IoWrite, 210, (0, 63), Bytes, 3284),
        // `tbw_32B`, counted at 16 bytes (decided on 2026-10-20): in the
        // notebook's load run
        // (`docs/03-hardware/register-dumps/load-core-ultra-7-155h-2026-10-20.txt`)
        // 32 bytes made the read phase 181 GB/s, more than its LPDDR5-7467 on
        // 128 bits can carry (119 GB/s); 16 make it 90 GB/s, the probe's own
        // 82 and the rest of the machine's, within 1 % of the memory
        // controller's read CAS count at 128 bytes. Why Intel's 32 is twice
        // that is open, so it stays unproven until a second machine agrees.
        sample(Q::MemoryWrite, 251, (0, 63), Bytes16, 3888),
        sample(Q::MemoryRead, 252, (0, 63), Bytes16, 3900),
    ],
};

/// Meteor Lake, Punit, fixed telemetry: `xml/MTL/1/mtl_aggregator.xml`.
pub const MTL_FIXED: Layout = Layout {
    guid: 0x1306_71B2,
    bytes: 704,
    index_line: 172,
    file: "MTL/1/mtl_aggregator.xml",
    measured: true,
    proven: &[],
    samples: &[sample(Q::Crystal, 1, (0, 63), Count, 32)],
};

/// Lunar Lake, aggregator 0: `xml/LNL/0/lnla0_0r5_aggregator.xml`. No DRAM
/// temperature and no I/O bandwidth in its description.
pub const LNL_NORMAL: Layout = Layout {
    guid: 0x0307_2005,
    bytes: 3352,
    index_line: 220,
    file: "LNL/0/lnla0_0r5_aggregator.xml",
    measured: false,
    proven: &[],
    samples: &[
        // Container 14, `SOC_TEMPERATURES`; bits 15:8 are not described.
        sample(Q::PchTemperature, 14, (0, 7), Temperature, 996),
        sample(Q::SystemAgentTemperature, 14, (16, 23), Temperature, 1004),
        sample(Q::IpuTemperature, 14, (24, 31), Temperature, 1012),
        sample(Q::DisplayTemperature, 14, (32, 39), Temperature, 1020),
        sample(Q::VpuTemperature, 14, (40, 47), Temperature, 1028),
        sample(Q::MediaTemperature, 14, (48, 55), Temperature, 1036),
        // Container 16, `COMPUTE_TEMPERATURE`.
        sample(Q::GraphicsMinimum, 16, (48, 55), Temperature, 1164),
        sample(Q::GraphicsMaximum, 16, (56, 63), Temperature, 1172),
        sample(Q::PackageEnergy, 183, (0, 63), PackageEnergy, 3656),
        sample(Q::IaEnergy, 184, (0, 63), RegulatorEnergy16384, 3668),
        sample(Q::GtEnergy, 185, (0, 63), RegulatorEnergy16384, 3680),
        sample(Q::MemoryWrite, 238, (0, 63), Bytes32, 4372),
        sample(Q::MemoryRead, 239, (0, 63), Bytes32, 4384),
    ],
};

/// Lunar Lake, aggregator 1: `xml/LNL/1/lnla0_1r5_aggregator.xml`.
pub const LNL_FIXED: Layout = Layout {
    guid: 0x0307_2105,
    bytes: 744,
    index_line: 232,
    file: "LNL/1/lnla0_1r5_aggregator.xml",
    measured: false,
    proven: &[],
    samples: &[sample(Q::Crystal, 0, (0, 63), Count, 20)],
};

/// Panther Lake, Punit, normal telemetry: `xml/PTL/0/ptl_aggregator.xml`.
pub const PTL_NORMAL: Layout = Layout {
    guid: 0x0308_6000,
    bytes: 3352,
    index_line: 328,
    file: "PTL/0/ptl_aggregator.xml",
    measured: false,
    proven: &[],
    samples: &[
        // Container 15.
        sample(Q::PchTemperature, 15, (0, 7), Temperature, 1072),
        sample(Q::SystemAgentTemperature, 15, (8, 15), Temperature, 1080),
        sample(Q::IpuTemperature, 15, (16, 23), Temperature, 1088),
        sample(Q::DisplayTemperature, 15, (24, 31), Temperature, 1096),
        sample(Q::VpuTemperature, 15, (32, 39), Temperature, 1104),
        sample(Q::MediaTemperature, 15, (40, 47), Temperature, 1112),
        sample(Q::GraphicsMinimum, 15, (48, 55), Temperature, 1120),
        sample(Q::GraphicsMaximum, 15, (56, 63), Temperature, 1128),
        sample(Q::PackageEnergy, 203, (0, 63), PackageEnergy, 4168),
        sample(Q::IaEnergy, 204, (0, 63), RegulatorEnergy16384, 4180),
        sample(Q::GtEnergy, 205, (0, 63), RegulatorEnergy16384, 4192),
        sample(Q::MemoryWrite, 258, (0, 63), Bytes32, 4908),
        sample(Q::MemoryRead, 259, (0, 63), Bytes32, 4920),
    ],
};

/// Panther Lake, Punit, fixed telemetry: `xml/PTL/1/ptl_aggregator.xml`.
pub const PTL_FIXED: Layout = Layout {
    guid: 0x0308_6100,
    bytes: 744,
    index_line: 340,
    file: "PTL/1/ptl_aggregator.xml",
    measured: false,
    proven: &[],
    samples: &[sample(Q::Crystal, 0, (0, 63), Count, 20)],
};

/// Wildcat Lake, Punit, normal telemetry: `xml/WCL/1/wcl_aggregator.xml` -
/// the index puts the normal region in `WCL/1` and the fixed in `WCL/0`.
pub const WCL_NORMAL: Layout = Layout {
    guid: 0x0308_D000,
    bytes: 3352,
    index_line: 364,
    file: "WCL/1/wcl_aggregator.xml",
    measured: false,
    proven: &[],
    samples: &[
        // Container 15, `SOC_TEMPERATURES`.
        sample(Q::PchTemperature, 15, (0, 7), Temperature, 1024),
        sample(Q::SystemAgentTemperature, 15, (8, 15), Temperature, 1032),
        sample(Q::IpuTemperature, 15, (16, 23), Temperature, 1040),
        sample(Q::DisplayTemperature, 15, (24, 31), Temperature, 1048),
        sample(Q::VpuTemperature, 15, (32, 39), Temperature, 1056),
        sample(Q::MediaTemperature, 15, (40, 47), Temperature, 1064),
        sample(Q::GraphicsMinimum, 15, (48, 55), Temperature, 1072),
        sample(Q::GraphicsMaximum, 15, (56, 63), Temperature, 1080),
        sample(Q::PackageEnergy, 203, (0, 63), PackageEnergy, 4120),
        sample(Q::IaEnergy, 204, (0, 63), RegulatorEnergy16384, 4132),
        sample(Q::GtEnergy, 205, (0, 63), RegulatorEnergy16384, 4144),
        sample(Q::MemoryWrite, 258, (0, 63), Bytes32, 4860),
        sample(Q::MemoryRead, 259, (0, 63), Bytes32, 4872),
    ],
};

/// Wildcat Lake, Punit, fixed telemetry: `xml/WCL/0/wcl_aggregator.xml`.
pub const WCL_FIXED: Layout = Layout {
    guid: 0x0308_D100,
    bytes: 744,
    index_line: 352,
    file: "WCL/0/wcl_aggregator.xml",
    measured: false,
    proven: &[],
    samples: &[sample(Q::Crystal, 0, (0, 63), Count, 20)],
};

/// Nova Lake, Punit, normal telemetry: `xml/NVL/PUNIT_DMU/0/nvl_0_aggregator.xml`.
/// Its description has none of the temperatures in scope - the regulators'
/// and the platform's are another kind - so energy and bandwidth alone.
pub const NVL_NORMAL: Layout = Layout {
    guid: 0x1300_0001,
    bytes: 4032,
    index_line: 376,
    file: "NVL/PUNIT_DMU/0/nvl_0_aggregator.xml",
    measured: false,
    proven: &[],
    samples: &[
        sample(Q::PackageEnergy, 186, (0, 63), PackageEnergy, 3228),
        sample(Q::IaEnergy, 187, (0, 63), RegulatorEnergy16384, 3240),
        sample(Q::GtEnergy, 188, (0, 63), RegulatorEnergy16384, 3252),
        sample(Q::MemoryWrite, 274, (0, 63), Bytes32, 4284),
        sample(Q::MemoryRead, 275, (0, 63), Bytes32, 4296),
    ],
};

/// Nova Lake, Punit, fixed telemetry: `xml/NVL/PUNIT_DMU/1/nvl_1_aggregator.xml`.
pub const NVL_FIXED: Layout = Layout {
    guid: 0x1300_0101,
    bytes: 960,
    index_line: 388,
    file: "NVL/PUNIT_DMU/1/nvl_1_aggregator.xml",
    measured: false,
    proven: &[],
    samples: &[sample(Q::Crystal, 0, (0, 63), Count, 20)],
};

/// Every pair Intel describes for the processors the module loads on
/// (ADR-0184). Arrow Lake has none in the index.
pub const FAMILIES: [Family; 5] = [
    Family {
        slug: "meteor_lake",
        normal: &MTL_NORMAL,
        fixed: &MTL_FIXED,
    },
    Family {
        slug: "lunar_lake",
        normal: &LNL_NORMAL,
        fixed: &LNL_FIXED,
    },
    Family {
        slug: "panther_lake",
        normal: &PTL_NORMAL,
        fixed: &PTL_FIXED,
    },
    Family {
        slug: "wildcat_lake",
        normal: &WCL_NORMAL,
        fixed: &WCL_FIXED,
    },
    Family {
        slug: "nova_lake",
        normal: &NVL_NORMAL,
        fixed: &NVL_FIXED,
    },
];

/// The layout of a region that reports `guid`, where the table has one.
#[must_use]
pub fn layout(guid: u32) -> Option<&'static Layout> {
    FAMILIES
        .iter()
        .flat_map(|family| [family.normal, family.fixed])
        .find(|layout| layout.guid == guid)
}

/// The family of the slug `slug`: `meteor_lake`, …
#[must_use]
pub fn family(slug: &str) -> Option<&'static Family> {
    FAMILIES.iter().find(|family| family.slug == slug)
}

/// The family whose normal region reports `guid`.
#[must_use]
pub fn family_of_normal(guid: u32) -> Option<&'static Family> {
    FAMILIES.iter().find(|family| family.normal.guid == guid)
}

/// A temperature of format `S8.7.0`: the low byte, signed (the transform
/// `S8.7.0` of each `*_aggregator_interface.xml`, e.g. `MTL/0`, lines
/// 83-89).
#[must_use]
pub fn celsius(raw: u64) -> i16 {
    i16::from(i8::from_le_bytes([u8::try_from(raw & 0xFF).unwrap_or(0)]))
}

/// The lowest and highest temperature taken as a reading (ADR-0184): one
/// outside is shown as missing.
pub const TEMPERATURE_BOUNDS: (i16, i16) = (1, 125);

/// A temperature within [`TEMPERATURE_BOUNDS`], or none.
#[must_use]
pub fn bounded(celsius: i16) -> Option<f64> {
    (TEMPERATURE_BOUNDS.0..=TEMPERATURE_BOUNDS.1)
        .contains(&celsius)
        .then(|| f64::from(celsius))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn every_layout() -> impl Iterator<Item = &'static Layout> {
        FAMILIES
            .iter()
            .flat_map(|family| [family.normal, family.fixed])
    }

    /// Every row's bits lie within its 64-bit container, low before high,
    /// and its container within the region's size from Intel's index.
    #[test]
    fn every_row_lies_within_its_word_and_its_region() {
        for layout in every_layout() {
            for sample in layout.samples {
                assert!(sample.lsb <= sample.msb, "{layout:?} {sample:?}");
                assert!(sample.msb <= 63, "{sample:?}");
                assert!(sample.offset.is_multiple_of(8), "{sample:?}");
                assert!(
                    u32::from(sample.offset) + 8 <= layout.bytes,
                    "{:#x}: {sample:?}",
                    layout.guid
                );
            }
        }
    }

    /// Each datatype has the width its unit needs: a temperature a byte, a
    /// counter the whole word.
    #[test]
    fn the_units_fit_the_widths() {
        for layout in every_layout() {
            for sample in layout.samples {
                match sample.datatype {
                    Temperature => assert_eq!(sample.width(), 8, "{sample:?}"),
                    _ => assert_eq!(sample.width(), 64, "{sample:?}"),
                }
                let expected = match sample.quantity.measure() {
                    Measure::Temperature => vec![Temperature],
                    Measure::Power => vec![PackageEnergy, RegulatorEnergy16384],
                    Measure::Throughput => {
                        vec![Bytes32, Bytes16, Bytes]
                    }
                    Measure::Heartbeat => vec![Count],
                };
                assert!(expected.contains(&sample.datatype), "{sample:?}");
                if sample.quantity == Quantity::PackageEnergy {
                    assert_eq!(sample.datatype, PackageEnergy);
                }
            }
        }
        assert_eq!(Bytes32.per_count(), Some(32.0));
        assert_eq!(Bytes16.per_count(), Some(16.0));
        assert_eq!(Bytes.per_count(), Some(1.0));
        assert_eq!(RegulatorEnergy16384.per_count(), Some(1.0 / 16384.0));
        assert_eq!(PackageEnergy.per_count(), None);
    }

    /// The regulators count 1/16384 J on every platform - on Meteor Lake
    /// too, where the datatype's 10 nJ made the notebook's IA regulator
    /// 2.7 mW beside a package of 22 W.
    #[test]
    fn the_regulators_count_in_their_description_s_unit() {
        for family in &FAMILIES {
            for sample in family.normal.samples {
                if matches!(sample.quantity, Quantity::IaEnergy | Quantity::GtEnergy) {
                    assert_eq!(sample.datatype, RegulatorEnergy16384, "{}", family.slug);
                }
            }
        }
    }

    /// The memory's bandwidth counts 16 bytes on Meteor Lake, where the
    /// notebook's load run read 181 GB/s at 32 - more than its memory can
    /// carry -, and Intel's 32 everywhere else; the I/O's a byte.
    #[test]
    fn the_memory_bandwidth_counts_16_bytes_on_meteor_lake_alone() {
        for family in &FAMILIES {
            for sample in family.normal.samples {
                let expected = match sample.quantity {
                    Quantity::MemoryRead | Quantity::MemoryWrite
                        if family.slug == "meteor_lake" =>
                    {
                        Bytes16
                    }
                    Quantity::MemoryRead | Quantity::MemoryWrite => Bytes32,
                    Quantity::IoRead | Quantity::IoWrite => Bytes,
                    _ => continue,
                };
                assert_eq!(sample.datatype, expected, "{} {sample:?}", family.slug);
            }
        }
        // The load run's read phase: 5 644.23 M counts a second.
        let read = 5_644.23e6 * Bytes16.per_count().unwrap_or(0.0);
        assert!((read - 90.3e9).abs() < 0.1e9, "{read}");
    }

    /// What is unproven, per platform: on Meteor Lake its memory and I/O
    /// bandwidth alone - its temperatures were laid over a reading, its
    /// energies matched the processor's own counters -; on every other
    /// platform every reading.
    #[test]
    fn meteor_lake_s_temperatures_and_energies_alone_are_proven() {
        for family in &FAMILIES {
            let unproven: Vec<Quantity> = family
                .normal
                .samples
                .iter()
                .map(|sample| sample.quantity)
                .filter(|quantity| family.normal.unproven(*quantity))
                .collect();
            if family.slug == "meteor_lake" {
                assert_eq!(
                    unproven,
                    [
                        Quantity::IoRead,
                        Quantity::IoWrite,
                        Quantity::MemoryWrite,
                        Quantity::MemoryRead,
                    ]
                );
            } else {
                assert_eq!(
                    unproven.len(),
                    family.normal.samples.len(),
                    "{}",
                    family.slug
                );
                assert!(family.normal.proven.is_empty(), "{}", family.slug);
            }
            assert!(family.fixed.proven.is_empty(), "{}", family.slug);
        }
    }

    /// No two samples of a region share a bit, and no quantity is there
    /// twice.
    #[test]
    fn no_two_rows_overlap() {
        for layout in every_layout() {
            for (index, one) in layout.samples.iter().enumerate() {
                for other in &layout.samples[index + 1..] {
                    assert_ne!(one.quantity, other.quantity, "{:#x}", layout.guid);
                    if one.offset == other.offset {
                        assert!(
                            one.msb < other.lsb || other.msb < one.lsb,
                            "{one:?} {other:?}"
                        );
                    }
                }
            }
        }
    }

    /// Each fixed region has its heartbeat and nothing else; each normal one
    /// no heartbeat. Only the two Meteor Lake regions are measured.
    #[test]
    fn the_pairs_are_intel_s() {
        let guids: Vec<(u32, u32)> = FAMILIES
            .iter()
            .map(|family| (family.normal.guid, family.fixed.guid))
            .collect();
        assert_eq!(
            guids,
            [
                (0x1306_70B2, 0x1306_71B2),
                (0x0307_2005, 0x0307_2105),
                (0x0308_6000, 0x0308_6100),
                (0x0308_D000, 0x0308_D100),
                (0x1300_0001, 0x1300_0101),
            ]
        );
        for family in &FAMILIES {
            assert_eq!(family.fixed.samples.len(), 1);
            assert_eq!(family.fixed.samples[0].quantity, Quantity::Crystal);
            assert!(
                family
                    .normal
                    .samples
                    .iter()
                    .all(|sample| sample.quantity != Quantity::Crystal)
            );
            assert_eq!(family.normal.measured, family.slug == "meteor_lake");
            assert_eq!(family.fixed.measured, family.slug == "meteor_lake");
        }
        assert_eq!(layout(0x1306_71B2), Some(&MTL_FIXED));
        assert_eq!(layout(0x1A06_7002), None, "the DMU's is not in scope");
        assert_eq!(
            family_of_normal(0x1306_70B2).map(|f| f.slug),
            Some("meteor_lake")
        );
        assert_eq!(family_of_normal(0x1306_71B2), None);
        assert_eq!(
            family("lunar_lake").map(|f| f.normal.guid),
            Some(0x0307_2005)
        );
        assert_eq!(family("arrow_lake"), None);
    }

    /// The notebook's temperature word (BAR0 `0x6380`, container 19 of
    /// `0x130670B2`) decodes to what was laid over it on 2026-10-20
    /// (`docs/03-hardware/cpu.md`, section "The processor's telemetry"):
    /// PCH 59, DRAM 62, system agent 62, the IPU, display, VPU and media 60.
    #[test]
    fn the_notebook_s_temperature_words_decode_as_laid_over() {
        let soc: u64 = 0x003C_3C3C_3C3E_3E3B;
        let dies: u64 = 0x3A37;
        let got: Vec<(Quantity, i16)> = MTL_NORMAL
            .samples
            .iter()
            .filter(|sample| sample.datatype == Temperature)
            .map(|sample| {
                let word = if sample.offset == 19 * 8 { soc } else { dies };
                (sample.quantity, celsius(sample.bits(word)))
            })
            .collect();
        assert_eq!(
            got,
            [
                (Quantity::PchTemperature, 59),
                (Quantity::DramTemperature, 62),
                (Quantity::SystemAgentTemperature, 62),
                (Quantity::IpuTemperature, 60),
                (Quantity::DisplayTemperature, 60),
                (Quantity::VpuTemperature, 60),
                (Quantity::MediaTemperature, 60),
                (Quantity::GraphicsMinimum, 55),
                (Quantity::GraphicsMaximum, 58),
            ]
        );
    }

    /// `S8.7.0` is a signed byte; the bounds take 1 to 125 °C.
    #[test]
    fn a_temperature_is_a_signed_byte_held_to_its_bounds() {
        assert_eq!(celsius(0x3B), 59);
        assert_eq!(celsius(0xFF), -1);
        assert_eq!(celsius(0x80), -128);
        assert_eq!(celsius(0x7F), 127);
        assert_eq!(celsius(0x1_23), 0x23, "only the low byte");
        assert_eq!(bounded(0), None);
        assert_eq!(bounded(1), Some(1.0));
        assert_eq!(bounded(125), Some(125.0));
        assert_eq!(bounded(126), None);
        assert_eq!(bounded(-5), None);
    }

    #[test]
    fn bits_are_cut_from_the_container() {
        let byte = sample(Quantity::IpuTemperature, 0, (24, 31), Temperature, 1);
        assert_eq!(byte.bits(0x1234_5678_9ABC_DEF0), 0x9A);
        let whole = sample(Quantity::MemoryRead, 0, (0, 63), Bytes32, 1);
        assert_eq!(whole.bits(u64::MAX), u64::MAX);
        let top = sample(Quantity::GraphicsMaximum, 0, (56, 63), Temperature, 1);
        assert_eq!(top.bits(0xAB00_0000_0000_0000), 0xAB);
    }
}
