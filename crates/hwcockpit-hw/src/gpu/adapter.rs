// SPDX-License-Identifier: MPL-2.0
//
// This file contains logic ported from LibreHardwareMonitor and therefore stays
// under the Mozilla Public License 2.0 (ADR-0003).
// Copyright (C) LibreHardwareMonitor and Contributors.
// Partial Copyright (C) Michael Möller <mmoeller@openhardwaremonitor.org> and Contributors.
//
// Source:  LibreHardwareMonitor, commit dc51e75bd97b15ce17ded0885e67bad47be0765b
//          LibreHardwareMonitorLib/Hardware/Gpu/IntelIntegratedGpu.cs
//            - constructor, lines 36-110: an engine a sensor each, memory
//            - Update(), lines 112-180: load as running time over elapsed
//              time, memory resident
//          LibreHardwareMonitor 0.9.6
//          LibreHardwareMonitorLib/Hardware/Gpu/NvidiaGpu.cs
//            - lines 487-499 and 588-603: the same engines and memory for an
//              NVIDIA card, read through D3D beside NVAPI
//
//! One adapter as Windows' graphics kernel counts it: its engines, their load,
//! its memory (ADR-0024; for a card, ADR-0161). And a neural processing unit's
//! load, counted the same way ([`Npu`], ADR-0215).
//!
//! Whatever the vendor: [`d3dkmt`] asks the same questions of every adapter
//! with a WDDM driver. The graphics in an Intel processor are read through
//! this ([`super::IntelGraphics`]), and an NVIDIA card's engines and memory
//! beside what NVAPI says (`crates/hwcockpitd/src/nvidia.rs`).

use std::collections::HashMap;

use super::d3dkmt;
use crate::HwError;

/// One engine, as a sensor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Engine {
    /// The last part of its sensor's identifier: `3d`, `video-decode-2`,
    /// `node-4`.
    pub slug: String,
    /// What it is called.
    pub name: String,
    /// Its node number.
    pub node: u32,
}

/// One reading of the kernel's statistics.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Load {
    /// The load of each engine in percent, in the order of
    /// [`Adapter::engines`]; `None` for the first reading.
    pub engines: Vec<Option<f32>>,
    /// The highest of them (ADR-0024).
    pub total: Option<f32>,
    /// System memory resident for the adapter, in bytes.
    pub shared_used: u64,
    /// System memory it may use, in bytes; `None` where it reports no limit.
    pub shared_total: Option<u64>,
    /// Memory of its own resident, in bytes - where it has any.
    pub dedicated_used: Option<u64>,
}

/// An adapter, with the statistics it was last read at.
#[derive(Debug)]
pub struct Adapter {
    description: d3dkmt::Description,
    engines: Vec<Engine>,
    last: Option<d3dkmt::Statistics>,
}

impl Adapter {
    /// The adapter a description is of.
    #[must_use]
    pub fn new(description: d3dkmt::Description) -> Self {
        let engines = engines(&description.engines);
        Self {
            description,
            engines,
            last: None,
        }
    }

    /// Every adapter of one PCI vendor that can be described.
    ///
    /// # Errors
    ///
    /// [`HwError`] when the kernel cannot be asked for its adapters at all.
    pub fn of_vendor(vendor: u16) -> Result<Vec<Self>, HwError> {
        Ok(d3dkmt::adapters()?
            .iter()
            .filter_map(|interface| d3dkmt::describe(interface).ok().flatten())
            .filter(|description| description.vendor_id == Some(vendor))
            .map(Self::new)
            .collect())
    }

    /// What the kernel says the adapter is.
    #[must_use]
    pub fn description(&self) -> &d3dkmt::Description {
        &self.description
    }

    /// Its engines, each a load sensor.
    #[must_use]
    pub fn engines(&self) -> &[Engine] {
        &self.engines
    }

    /// Reads the statistics once. The loads are over the time since the
    /// reading before, so the first reading has none.
    ///
    /// # Errors
    ///
    /// [`HwError`] when the adapter cannot be asked.
    pub fn read(&mut self) -> Result<Load, HwError> {
        let now = d3dkmt::statistics(&self.description.interface)?;
        let engines: Vec<Option<f32>> = self
            .engines
            .iter()
            .map(|engine| {
                self.last
                    .as_ref()
                    .and_then(|last| d3dkmt::load(last, &now, engine.node as usize))
            })
            .collect();
        let total = engines.iter().flatten().copied().reduce(f32::max);
        let load = Load {
            engines,
            total,
            shared_used: now.shared_used,
            shared_total: (now.shared_limit > 0).then_some(now.shared_limit),
            dedicated_used: self.description.dedicated.then_some(now.dedicated_used),
        };
        self.last = Some(now);
        Ok(load)
    }
}

/// A neural processing unit, with the statistics it was last read at
/// (ADR-0215).
///
/// Its load is the busiest of its engines - on the notebook's NPU there is
/// one, "Compute" -, computed as a graphics engine's is: on the notebook
/// 34.4 % where the Task Manager showed 35 % (`docs/03-hardware/cpu.md`,
/// section "The neural processing unit").
#[derive(Debug)]
pub struct Npu {
    compute: d3dkmt::Compute,
    last: Option<d3dkmt::Statistics>,
}

impl Npu {
    /// The unit a compute-only adapter is.
    #[must_use]
    pub fn new(compute: d3dkmt::Compute) -> Self {
        Self {
            compute,
            last: None,
        }
    }

    /// What the kernel says of it.
    #[must_use]
    pub fn compute(&self) -> &d3dkmt::Compute {
        &self.compute
    }

    /// Reads it once: the load since the reading before, `None` for the
    /// first.
    ///
    /// # Errors
    ///
    /// [`HwError`] when the kernel answers no statistics for it.
    pub fn read(&mut self) -> Result<Option<f32>, HwError> {
        let now = d3dkmt::compute_statistics(&self.compute)?;
        let load = self.last.as_ref().and_then(|last| busiest(last, &now));
        self.last = Some(now);
        Ok(load)
    }
}

/// The highest load of any engine between two readings; `None` where none
/// can be compared.
fn busiest(before: &d3dkmt::Statistics, after: &d3dkmt::Statistics) -> Option<f32> {
    (0..after.running.len())
        .filter_map(|node| d3dkmt::load(before, after, node))
        .reduce(f32::max)
}

/// The engines as sensors: a slug each, unique, and a name.
///
/// Named by what the driver says they are. One the driver names nothing
/// gets its node number; a second of the same kind gets a number after it,
/// so `video-decode` and `video-decode-2`.
#[must_use]
pub fn engines(engines: &[d3dkmt::Engine]) -> Vec<Engine> {
    let mut named: Vec<Engine> = Vec::with_capacity(engines.len());
    let mut seen: HashMap<String, u32> = HashMap::new();
    for engine in engines {
        let (base_slug, base_name) = match &engine.kind {
            d3dkmt::EngineKind::Other(name) if slug(name).is_empty() => (
                format!("node-{}", engine.node),
                format!("Engine {}", engine.node),
            ),
            kind => (slug(kind.name()), kind.name().to_owned()),
        };
        let count = seen.entry(base_slug.clone()).or_default();
        *count += 1;
        let (slug, name) = if *count == 1 {
            (base_slug, base_name)
        } else {
            (
                format!("{base_slug}-{count}"),
                format!("{base_name} {count}"),
            )
        };
        named.push(Engine {
            slug,
            name,
            node: engine.node,
        });
    }
    named
}

/// Lower case letters and digits, the rest a single dash.
fn slug(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use d3dkmt::{Engine as Node, EngineKind};

    fn node(node: u32, kind: EngineKind) -> Node {
        Node { node, kind }
    }

    fn statistics(at: std::time::Instant, running: Vec<i64>) -> d3dkmt::Statistics {
        d3dkmt::Statistics {
            at,
            running,
            shared_limit: 0,
            shared_used: 0,
            dedicated_used: 0,
        }
    }

    /// An NPU's load is its busiest engine's; a counter that ran backwards
    /// leaves that engine out, and no engine compared is no load.
    #[test]
    fn an_npu_s_load_is_its_busiest_engine() {
        let start = std::time::Instant::now();
        let later = start + std::time::Duration::from_secs(1);
        let before = statistics(start, vec![0, 1_000_000]);
        // A second of wall time is ten million units: 34.4 % and 10 %.
        let after = statistics(later, vec![3_440_000, 2_000_000]);
        assert_eq!(busiest(&before, &after), Some(34.4));
        let backwards = statistics(later, vec![3_440_000, 0]);
        assert_eq!(busiest(&before, &backwards), Some(34.4));
        assert_eq!(busiest(&before, &statistics(later, Vec::new())), None);
    }

    /// As on the notebook: five unnamed engines, then the named ones, two
    /// of them video decoders.
    #[test]
    fn engines_get_a_slug_each_and_no_two_the_same() {
        let named = engines(&[
            node(0, EngineKind::Other(String::new())),
            node(1, EngineKind::ThreeD),
            node(2, EngineKind::Other("GSC".to_owned())),
            node(3, EngineKind::VideoDecode),
            node(4, EngineKind::VideoDecode),
            node(5, EngineKind::Copy),
        ]);
        let slugs: Vec<&str> = named.iter().map(|engine| engine.slug.as_str()).collect();
        assert_eq!(
            slugs,
            vec![
                "node-0",
                "3d",
                "gsc",
                "video-decode",
                "video-decode-2",
                "copy"
            ]
        );
        assert_eq!(named[0].name, "Engine 0");
        assert_eq!(named[4].name, "Video Decode 2");
    }

    /// As the test machine's GT 1030 reports them (`probe-nvapi`,
    /// 2026-10-17): the security engine by its driver's name, the second
    /// copy engine numbered.
    #[test]
    fn a_card_s_engines_are_named_alike() {
        let named = engines(&[
            node(0, EngineKind::ThreeD),
            node(1, EngineKind::Overlay),
            node(2, EngineKind::VideoDecode),
            node(3, EngineKind::Other("Security".to_owned())),
            node(4, EngineKind::Copy),
            node(5, EngineKind::Copy),
        ]);
        let slugs: Vec<&str> = named.iter().map(|engine| engine.slug.as_str()).collect();
        assert_eq!(
            slugs,
            vec![
                "3d",
                "overlay",
                "video-decode",
                "security",
                "copy",
                "copy-2"
            ]
        );
    }
}
